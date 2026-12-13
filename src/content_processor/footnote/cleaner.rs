//! Port of `md_curation.content_processor.footnote.cleaner`: sequential
//! matching of dangling footnote definitions with references.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use indexmap::IndexMap;
use regex::Regex;

use crate::charmap::CharMap;
use crate::content_processor::details::common;
use crate::error::{MdError, Result};

fn def_line_re() -> Regex {
  Regex::new(r"^(\[\^?[^\]\n:]+\]):(.*)$").unwrap()
}
fn bracket_ref_re() -> Regex {
  // Python: r"\[(\^?[^\]\n:]+?)\](?!:)" — lookahead emulated by a
  // post-filter at the call site (Rust `regex` has no look-around).
  Regex::new(r"\[(\^?[^\]\n:]+?)\]").unwrap()
}
fn plain_num_re() -> Regex {
  Regex::new(r"[०-९\d]+(?:\s*,\s*[०-९\d]+)*").unwrap()
}
fn verse_num_re() -> Regex {
  Regex::new(r"॥[^॥\n]*॥").unwrap()
}
fn inline_def_re() -> Regex {
  Regex::new(r"\[(\^?[^\]\n:]+)\]:").unwrap()
}
fn star_bare_re() -> Regex {
  Regex::new(r"^\* (\S.*)$").unwrap()
}
fn list_marker_re() -> Regex {
  Regex::new(r"^(\* |\- |\+ |\d+[.)] )").unwrap()
}

pub fn key_of(raw_id: &str) -> String {
  raw_id.trim_start_matches('^').trim().to_string()
}

#[derive(Debug, Clone, PartialEq)]
pub struct BlockInfo {
  pub open: usize,
  pub inner: usize,
  pub close: usize,
  pub close_end: usize,
  pub summary: String,
}

pub fn parse_details(text: &str) -> Result<Vec<BlockInfo>> {
  Ok(common::parse_details(text, None, false, true, false, false)?
    .into_iter()
    .map(|b| BlockInfo {
      open: b.start,
      inner: b.body_start,
      close: b.close_start,
      close_end: b.end,
      summary: b.title,
    })
    .collect())
}

struct LineInfo {
  /// String including trailing '\n' when present.
  text: String,
  /// Char offset of line start.
  char_start: usize,
}

fn split_lines_keepends(text: &str) -> Vec<LineInfo> {
  let mut lines = Vec::new();
  let mut start_byte = 0usize;
  let mut char_off = 0usize;
  for part in text.split_inclusive('\n') {
    lines.push(LineInfo {
      text: part.to_string(),
      char_start: char_off,
    });
    char_off += part.chars().count();
    start_byte += part.len();
    let _ = start_byte;
  }
  lines
}

fn line_no_nl(line: &str) -> &str {
  line.strip_suffix('\n').unwrap_or(line)
}

fn bisect_right(sorted: &[usize], x: usize) -> usize {
  match sorted.binary_search(&x) {
    Ok(i) => {
      let mut j = i + 1;
      while j < sorted.len() && sorted[j] == x {
        j += 1;
      }
      j
    }
    Err(i) => i,
  }
}

pub fn line_depths(text: &str, blocks: &[BlockInfo]) -> Vec<usize> {
  let mut opens: Vec<usize> = blocks.iter().map(|b| b.open).collect();
  let mut closes: Vec<usize> = blocks.iter().map(|b| b.close).collect();
  opens.sort();
  closes.sort();
  split_lines_keepends(text)
    .iter()
    .map(|l| {
      let off = l.char_start;
      let d = bisect_right(&opens, off) as i64 - bisect_right(&closes, off) as i64;
      d.max(0) as usize
    })
    .collect()
}

pub fn innermost_block(blocks: &[BlockInfo], pos: usize) -> Option<usize> {
  let mut best: Option<usize> = None;
  let mut best_span = usize::MAX;
  for (i, b) in blocks.iter().enumerate() {
    if b.open <= pos && pos < b.close_end {
      let span = b.close_end - b.open;
      if span < best_span {
        best_span = span;
        best = Some(i);
      }
    }
  }
  best
}

/// (start, end) char offsets of the paragraph containing `pos`.
pub fn own_para(chars: &[char], pos: usize) -> (usize, usize) {
  let text: String = chars.iter().collect();
  let byte_pos = text.char_indices().nth(pos).map(|(i, _)| i).unwrap_or(text.len());
  let mut s_byte = text[..byte_pos].rfind("\n\n").map(|i| i + 2).unwrap_or(0);
  if s_byte < 2 && !text.starts_with("\n\n") {
    s_byte = 0;
  }
  let e_byte = text[byte_pos..]
    .find("\n\n")
    .map(|i| byte_pos + i)
    .unwrap_or(text.len());
  let mut s = text[..s_byte].chars().count();
  let mut e = text[..e_byte].chars().count();
  while s < e && chars[s] == '\n' {
    s += 1;
  }
  while e > s && chars[e - 1] == '\n' {
    e -= 1;
  }
  (s, e)
}

fn masked_chars(text: &str) -> Vec<char> {
  let mut masked: Vec<char> = text.chars().collect();
  for m in verse_num_re().find_iter(text) {
    let start_c = text[..m.start()].chars().count();
    let len_c = m.as_str().chars().count();
    for c in masked.iter_mut().skip(start_c).take(len_c) {
      *c = ' ';
    }
  }
  masked
}

#[derive(Debug, Clone, PartialEq)]
pub struct RefInfo {
  pub pos: usize,
  pub id: String,
  pub key: String,
  pub kind: RefKind,
  pub para: (usize, usize),
  pub block: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RefKind {
  Bracket,
  Plain,
}

impl RefKind {
  pub fn as_str(&self) -> &'static str {
    match self {
      RefKind::Bracket => "bracket",
      RefKind::Plain => "plain",
    }
  }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DefInfo {
  pub pos: usize,
  pub end: usize,
  pub id: String,
  pub key: String,
  pub text: String,
  pub block: Option<usize>,
}

/// Port of `collect_refs` (bare/inside span lists are always empty in the
/// Python and are returned for signature parity).
pub fn collect_refs(
  text: &str,
  blocks: &[BlockInfo],
  _depths: &[usize],
  misc_summaries: &[&str],
) -> Vec<RefInfo> {
  let chars: Vec<char> = text.chars().collect();
  let masked = masked_chars(text);
  let masked_text: String = masked.iter().collect();
  let lines = split_lines_keepends(text);
  let mut refs: Vec<RefInfo> = Vec::new();
  for line in &lines {
    let ls = line.char_start;
    let ln_no_nl = line_no_nl(&line.text);
    if def_line_re().is_match(ln_no_nl) {
      continue;
    }
    let line_len_c = ln_no_nl.chars().count();
    let masked_line: String = masked[ls..ls + line_len_c].iter().collect();
    for m in bracket_ref_re().captures_iter(&masked_line) {
      let g = m.get(0).unwrap();
      // Emulate the Python `(?!:)` lookahead.
      if masked_line[g.end()..].starts_with(':') {
        continue;
      }
      let p = ls + masked_line[..g.start()].chars().count();
      let blk = innermost_block(blocks, p);
      let para = own_para(&chars, p);
      let id = m.get(1).unwrap().as_str().to_string();
      refs.push(RefInfo {
        pos: p,
        key: key_of(&id),
        id,
        kind: RefKind::Bracket,
        para,
        block: blk,
      });
    }
    let blk_here = innermost_block(blocks, ls);
    if let Some(bi) = blk_here {
      let summary = &blocks[bi].summary;
      if misc_summaries.iter().any(|s| summary.contains(s)) {
        for m in plain_num_re().find_iter(&masked_line) {
          let a = ls + masked_line[..m.start()].chars().count();
          let b = ls + masked_line[..m.end()].chars().count();
          if a > 0 && masked[a - 1] == '[' {
            continue;
          }
          if b < masked.len() && masked[b] == ']' {
            continue;
          }
          let before: String = masked[a.saturating_sub(2)..a].iter().collect();
          let after = if b < masked.len() { masked[b] } else { '\0' };
          if !before.contains('_') && after != '_' {
            continue;
          }
          let para = own_para(&chars, a);
          for num in Regex::new(r"\s*,\s*").unwrap().split(m.as_str()) {
            if num.is_empty() {
              continue;
            }
            refs.push(RefInfo {
              pos: a,
              key: key_of(num),
              id: num.to_string(),
              kind: RefKind::Plain,
              para,
              block: Some(bi),
            });
          }
        }
      }
    }
  }
  refs.sort_by_key(|r| r.pos);
  refs
}

pub fn is_star_key(key: &str) -> bool {
  key == "*"
}

fn split_inline_defs(line_start: usize, line_text: &str) -> Option<Vec<(usize, String, String)>> {
  let line_no_nl = line_no_nl(line_text);
  let marks: Vec<(usize, usize, String)> = inline_def_re()
    .captures_iter(line_no_nl)
    .map(|caps| {
      let m = caps.get(0).unwrap();
      (
        line_no_nl[..m.start()].chars().count(),
        line_no_nl[..m.end()].chars().count(),
        caps.get(1).unwrap().as_str().to_string(),
      )
    })
    .collect();
  if marks.len() < 2 {
    return None;
  }
  let line_chars: Vec<char> = line_no_nl.chars().collect();
  let strip_re = Regex::new(r"[\s\-–—:;,.\|]+").unwrap();
  let mut parts = Vec::new();
  for (k, (ms, me, id)) in marks.iter().enumerate() {
    let end = if k + 1 < marks.len() { marks[k + 1].0 } else { line_chars.len() };
    let body: String = line_chars[*me..end].iter().collect::<String>().trim().to_string();
    if strip_re.replace_all(&body, "").chars().count() < 4 {
      return None;
    }
    parts.push((line_start + *ms, id.clone(), body));
  }
  Some(parts)
}

fn solitary_star(lines: &[LineInfo], i: usize) -> bool {
  let ln = line_no_nl(&lines[i].text);
  let Some(caps) = star_bare_re().captures(ln) else { return false };
  let body = caps.get(1).unwrap().as_str();
  if Regex::new(r"\s+").unwrap().replace_all(body, "").chars().count() < 8 {
    return false;
  }
  let mut j = i;
  while j > 0 {
    j -= 1;
    if !line_no_nl(&lines[j].text).trim().is_empty() {
      if list_marker_re().is_match(lines[j].text.trim_start()) {
        return false;
      }
      break;
    }
  }
  let mut j = i + 1;
  while j < lines.len() {
    if !line_no_nl(&lines[j].text).trim().is_empty() {
      if list_marker_re().is_match(lines[j].text.trim_start()) {
        return false;
      }
      break;
    }
    j += 1;
  }
  true
}

fn is_wrapper_gap(blocks: &[BlockInfo], pos: usize) -> bool {
  match innermost_block(blocks, pos) {
    Some(bi) => blocks[bi].summary.contains("सर्वाष्"),
    None => false,
  }
}

#[derive(Clone, Copy, PartialEq)]
enum Pool {
  Bare,
  Gap,
}

fn def_start(
  lines: &[LineInfo],
  i: usize,
  depths: &[usize],
  blocks: Option<&[BlockInfo]>,
  pool: Pool,
) -> Option<String> {
  let ln = line_no_nl(&lines[i].text);
  let prev_blank = i == 0 || line_no_nl(&lines[i - 1].text).trim().is_empty();
  if let Some(caps) = def_line_re().captures(ln) {
    if prev_blank {
      let in_pool = match pool {
        Pool::Bare => depths.get(i).copied().unwrap_or(0) == 0,
        Pool::Gap => {
          depths.get(i).copied().unwrap_or(0) >= 1
            && blocks.map(|b| is_wrapper_gap(b, lines[i].char_start)).unwrap_or(false)
        }
      };
      if in_pool {
        let g1 = caps.get(1).unwrap().as_str();
        let inner: String = g1.chars().skip(1).take(g1.chars().count().saturating_sub(2)).collect();
        return Some(inner);
      }
      return None;
    }
    return None;
  }
  if prev_blank && star_bare_re().is_match(ln) && solitary_star(lines, i) {
    let in_pool = match pool {
      Pool::Bare => depths.get(i).copied().unwrap_or(0) == 0,
      Pool::Gap => {
        depths.get(i).copied().unwrap_or(0) >= 1
          && blocks.map(|b| is_wrapper_gap(b, lines[i].char_start)).unwrap_or(false)
      }
    };
    if in_pool {
      return Some("*".to_string());
    }
  }
  None
}

fn collect_pool_defs(
  text: &str,
  blocks: Option<&[BlockInfo]>,
  depths: &[usize],
  pool: Pool,
) -> Vec<DefInfo> {
  let chars: Vec<char> = text.chars().collect();
  let lines = split_lines_keepends(text);
  let n = lines.len();
  let mut defs = Vec::new();
  let mut i = 0usize;
  while i < n {
    let Some(did) = def_start(&lines, i, depths, blocks, pool) else {
      i += 1;
      continue;
    };
    let start = lines[i].char_start;
    let mut j = i + 1;
    while j < n {
      let ln = &lines[j].text;
      if line_no_nl(ln).trim().is_empty() {
        j += 1;
        continue;
      }
      let s = ln.trim_start();
      if def_line_re().is_match(line_no_nl(ln)) || star_bare_re().is_match(line_no_nl(ln)) {
        break;
      }
      if s.starts_with('<') || s.starts_with('#') || s.starts_with("---") || s.starts_with("+++") {
        break;
      }
      while j < n && !line_no_nl(&lines[j].text).trim().is_empty() {
        j += 1;
      }
      break;
    }
    let end = if j < n { lines[j].char_start } else { chars.len() };
    if let Some(split) = split_inline_defs(start, &lines[i].text) {
      for (k, (ppos, pid, _pbody)) in split.iter().enumerate() {
        let (pend, ptext) = if k + 1 < split.len() {
          let pend = split[k + 1].0;
          (pend, slice_trim(&chars, *ppos, pend))
        } else {
          (end, slice_trim_nl(&chars, *ppos, end))
        };
        defs.push(DefInfo {
          pos: *ppos,
          end: pend,
          key: key_of(pid),
          id: pid.clone(),
          text: ptext,
          block: None,
        });
      }
      i = j;
      continue;
    }
    defs.push(DefInfo {
      pos: start,
      end,
      key: key_of(&did),
      id: did,
      text: slice_trim_nl(&chars, start, end),
      block: None,
    });
    i = j;
  }
  defs
}

fn slice_trim(chars: &[char], s: usize, e: usize) -> String {
  chars[s..e].iter().collect::<String>().trim().to_string()
}

fn slice_trim_nl(chars: &[char], s: usize, e: usize) -> String {
  chars[s..e].iter().collect::<String>().trim_matches('\n').to_string()
}

pub fn collect_bare_defs(text: &str, depths: &[usize]) -> Vec<DefInfo> {
  collect_pool_defs(text, None, depths, Pool::Bare)
}

pub fn collect_gap_defs(text: &str, blocks: &[BlockInfo], depths: &[usize]) -> Vec<DefInfo> {
  collect_pool_defs(text, Some(blocks), depths, Pool::Gap)
}

pub fn collect_inside_defs(text: &str, blocks: &[BlockInfo], depths: &[usize]) -> Vec<DefInfo> {
  let chars: Vec<char> = text.chars().collect();
  let lines = split_lines_keepends(text);
  let mut defs = Vec::new();
  for (i, line) in lines.iter().enumerate() {
    let ln = line_no_nl(&line.text);
    let Some(caps) = def_line_re().captures(ln) else { continue };
    if !(depths.get(i).copied().unwrap_or(0) >= 1 && (i == 0 || line_no_nl(&lines[i - 1].text).trim().is_empty())) {
      continue;
    }
    if is_wrapper_gap(blocks, line.char_start) {
      continue;
    }
    let (mut ps, mut pe) = own_para(&chars, line.char_start);
    let blk = innermost_block(blocks, line.char_start);
    if let Some(bi) = blk {
      if pe > blocks[bi].close {
        pe = blocks[bi].close;
        while pe > ps && chars[pe - 1] == '\n' {
          pe -= 1;
        }
      }
    }
    let g1 = caps.get(1).unwrap().as_str();
    let id: String = g1.chars().skip(1).take(g1.chars().count().saturating_sub(2)).collect();
    defs.push(DefInfo {
      pos: line.char_start,
      end: pe,
      key: key_of(&id),
      id,
      text: chars[ps..pe].iter().collect(),
      block: blk,
    });
    let _ = (&mut ps, &mut pe);
  }
  defs
}

/// Max-cardinality non-crossing same-key pairing; ties -> min displacement.
pub fn monotone_match(refs: &[RefInfo], defs: &[DefInfo]) -> Vec<(usize, usize)> {
  let (m, n) = (refs.len(), defs.len());
  let mut dp = vec![vec![(0i64, 0i64); n + 1]; m + 1];
  for i in (0..m).rev() {
    for j in (0..n).rev() {
      let mut best = if dp[i + 1][j] >= dp[i][j + 1] { dp[i + 1][j] } else { dp[i][j + 1] };
      if refs[i].key == defs[j].key {
        let (c, negd) = dp[i + 1][j + 1];
        let pair = (c + 1, negd - (refs[i].pos as i64 - defs[j].pos as i64).abs());
        if pair >= best {
          best = pair;
        }
      }
      dp[i][j] = best;
    }
  }
  let mut pairs = Vec::new();
  let (mut i, mut j) = (0usize, 0usize);
  while i < m && j < n {
    if refs[i].key == defs[j].key {
      let (c, negd) = dp[i + 1][j + 1];
      let pair = (c + 1, negd - (refs[i].pos as i64 - defs[j].pos as i64).abs());
      if pair == dp[i][j] {
        pairs.push((i, j));
        i += 1;
        j += 1;
        continue;
      }
    }
    if dp[i + 1][j] >= dp[i][j + 1] {
      i += 1;
    } else {
      j += 1;
    }
  }
  pairs
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CleanReport {
  pub placed: Vec<String>,
  pub relocated: Vec<String>,
  pub duplicates_dropped: Vec<String>,
  pub shared: Vec<String>,
  pub unmatched_refs: Vec<String>,
  pub unmatched_defs: Vec<String>,
  pub notes: Vec<String>,
}

impl CleanReport {
  fn prepend(&mut self, other: &CleanReport) {
    let mut prepend = |dst: &mut Vec<String>, src: &Vec<String>| {
      let mut merged = src.clone();
      merged.extend(dst.iter().cloned());
      *dst = merged;
    };
    prepend(&mut self.placed, &other.placed);
    prepend(&mut self.relocated, &other.relocated);
    prepend(&mut self.duplicates_dropped, &other.duplicates_dropped);
    prepend(&mut self.shared, &other.shared);
    prepend(&mut self.unmatched_refs, &other.unmatched_refs);
    prepend(&mut self.unmatched_defs, &other.unmatched_defs);
    prepend(&mut self.notes, &other.notes);
  }
}

fn apply_edits(content: &str, edits: &[(usize, usize, String)]) -> Result<String> {
  let chars: Vec<char> = content.chars().collect();
  let mut out = String::new();
  let mut cur = 0usize;
  let mut sorted: Vec<&(usize, usize, String)> = edits.iter().collect();
  sorted.sort();
  for (s, e, rep) in sorted {
    out.push_str(&chars[cur..*s].iter().collect::<String>());
    out.push_str(rep);
    cur = cur.max(*e);
  }
  out.push_str(&chars[cur..].iter().collect::<String>());
  Ok(Regex::new(r"\n\n\n+").unwrap().replace_all(&out, "\n\n").into_owned())
}

/// Port of `match_dangling_footnotes_sequentially`.
pub fn match_dangling_footnotes_sequentially(
  content: &str,
  misc_summaries: &[&str],
  allow_relocate: bool,
  skip_bare: &[usize],
) -> Result<(String, CleanReport)> {
  let (mid, rep_star) = match_dangling_star_footnotes(content)?;
  let (new_content, mut report) = match_once(&mid, misc_summaries, allow_relocate, skip_bare)?;
  report.prepend(&rep_star);
  if new_content == content {
    if !report.placed.is_empty() {
      report.notes.push(format!(
        "{} defs already adjacent to use; left as-is",
        report.placed.len()
      ));
      report.placed = Vec::new();
    }
    return Ok((new_content, report));
  }
  let (sim1, _) = match_dangling_star_footnotes(&new_content)?;
  let (check, _) = match_once(&sim1, misc_summaries, allow_relocate, &[])?;
  if check != new_content {
    report.notes.push(
      "unstable landscape: leftovers would keep shoehorning onto starving refs on re-runs; left untouched"
        .to_string(),
    );
    return Ok((content.to_string(), report));
  }
  Ok((new_content, report))
}

fn match_once(
  content: &str,
  misc_summaries: &[&str],
  allow_relocate: bool,
  skip_bare: &[usize],
) -> Result<(String, CleanReport)> {
  let mut report = CleanReport::default();
  let blocks = parse_details(content)?;
  let depths = line_depths(content, &blocks);
  let mut refs = collect_refs(content, &blocks, &depths, misc_summaries);
  let mut bare_all = collect_bare_defs(content, &depths);
  bare_all.extend(collect_gap_defs(content, &blocks, &depths));
  bare_all.sort_by_key(|d| d.pos);
  let bare: Vec<DefInfo> = bare_all
    .iter()
    .filter(|d| !is_star_key(&d.key) && !skip_bare.contains(&d.pos))
    .cloned()
    .collect();
  let skipped: Vec<DefInfo> = bare_all
    .iter()
    .filter(|d| !is_star_key(&d.key) && skip_bare.contains(&d.pos))
    .cloned()
    .collect();
  if bare.is_empty() {
    return Ok((content.to_string(), report));
  }
  let inside = collect_inside_defs(content, &blocks, &depths);
  let def_spans: Vec<(usize, usize)> = bare_all
    .iter()
    .chain(inside.iter())
    .map(|d| (d.pos, d.end))
    .collect();
  refs.retain(|r| {
    !is_star_key(&r.key) && !def_spans.iter().any(|(s, e)| *s <= r.pos && r.pos < *e)
  });
  if refs.is_empty() {
    report.notes.push("no references found; bare defs left untouched".to_string());
    for d in &bare {
      report.unmatched_defs.push(d.id.clone());
    }
    return Ok((content.to_string(), report));
  }
  // inside_by_block_id: (block_idx, key) -> [inside indices]
  let mut inside_by_block_id: HashMap<(usize, String), Vec<usize>> = HashMap::new();
  for (idx, d) in inside.iter().enumerate() {
    if let Some(bi) = d.block {
      inside_by_block_id.entry((bi, d.key.clone())).or_default().push(idx);
    }
  }
  let pairs = monotone_match(&refs, &bare);
  let mut matched_refs: HashSet<usize> = pairs.iter().map(|(ri, _)| *ri).collect();
  let mut matched_bare: HashSet<usize> = pairs.iter().map(|(_, di)| *di).collect();
  // moves: (ri, di, Option<inside_idx>)
  let mut moves: Vec<(usize, usize, Option<usize>)> = Vec::new();
  let mut dropped: Vec<usize> = Vec::new(); // bare indices
  for &(ri, di) in &pairs {
    let r = &refs[ri];
    let d = &bare[di];
    let rivals: Vec<usize> = match r.block {
      Some(bi) => inside_by_block_id.get(&(bi, r.key.clone())).cloned().unwrap_or_default(),
      None => Vec::new(),
    };
    if !rivals.is_empty() {
      let same = rivals.iter().any(|&ix| inside[ix].text.trim() == d.text.trim());
      if same {
        report.duplicates_dropped.push(format!("{} @{}", d.id, d.pos));
        dropped.push(di);
        continue;
      }
      moves.push((ri, di, Some(rivals[0])));
    } else {
      moves.push((ri, di, None));
    }
  }
  // ref_home: unmatched refs whose block has no inside def with same key.
  let mut ref_home: HashMap<String, Vec<usize>> = HashMap::new();
  for (ri, r) in refs.iter().enumerate() {
    if matched_refs.contains(&ri) {
      continue;
    }
    let has_rivals = match r.block {
      Some(bi) => inside_by_block_id.contains_key(&(bi, r.key.clone())),
      None => false,
    };
    if !has_rivals {
      ref_home.entry(r.key.clone()).or_default().push(ri);
    }
  }
  let mut final_moves: Vec<(usize, usize)> = Vec::new();
  let mut evicted_ok: Vec<(usize, usize)> = Vec::new(); // (inside_idx, home_ref_idx) insertion-ordered
  let mut evicted_set: HashSet<usize> = HashSet::new();
  for &(ri, di, ev) in &moves {
    let (r, d) = (&refs[ri], &bare[di]);
    if let Some(ev_idx) = ev {
      if !allow_relocate {
        report.notes.push(format!(
          "collision: bare {} @{} vs placed same-id @{}; both left",
          d.id, d.pos, inside[ev_idx].pos
        ));
        matched_refs.remove(&ri);
        matched_bare.remove(&di);
        continue;
      }
      let homes = ref_home.get_mut(&inside[ev_idx].key);
      match homes {
        Some(h) if !h.is_empty() => {
          let hri = h.remove(0);
          matched_refs.insert(hri);
          if evicted_set.insert(ev_idx) {
            evicted_ok.push((ev_idx, hri));
          }
        }
        _ => {
          let ev_def = &inside[ev_idx];
          report.notes.push(format!(
            "keep misplaced {} in place (no sequential home); bare {} @{} left",
            ev_def.id, d.id, d.pos
          ));
          matched_refs.remove(&ri);
          matched_bare.remove(&di);
          continue;
        }
      }
    }
    final_moves.push((ri, di));
  }
  for &(ev_idx, hri) in &evicted_ok {
    let ev = &inside[ev_idx];
    let hr = &refs[hri];
    report
      .relocated
      .push(format!("{} -> ref @{} ({})", ev.id, hr.pos, hr.kind.as_str()));
  }
  let mut placed_blocks: HashSet<(Option<usize>, String)> = HashSet::new();
  for &(ri, di) in &final_moves {
    let (r, d) = (&refs[ri], &bare[di]);
    placed_blocks.insert((r.block, r.key.clone()));
    report
      .placed
      .push(format!("{} @{} -> ref @{} ({})", d.id, d.pos, r.pos, r.kind.as_str()));
  }
  for (ri, r) in refs.iter().enumerate() {
    if !matched_refs.contains(&ri) {
      let key = (r.block, r.key.clone());
      let in_inside = match r.block {
        Some(bi) => inside_by_block_id.contains_key(&(bi, r.key.clone())),
        None => false,
      };
      if in_inside || placed_blocks.contains(&key) {
        report.shared.push(format!("{} @{}", r.id, r.pos));
      } else {
        report
          .unmatched_refs
          .push(format!("{} @{} ({})", r.id, r.pos, r.kind.as_str()));
      }
    }
  }
  let mut consumed_bare: HashSet<usize> = final_moves.iter().map(|(_, di)| *di).collect();
  consumed_bare.extend(dropped.iter().copied());
  for (di, d) in bare.iter().enumerate() {
    if !consumed_bare.contains(&di) {
      report.unmatched_defs.push(format!("{} @{}", d.id, d.pos));
    }
    let _ = di;
  }
  for d in &skipped {
    report.unmatched_defs.push(format!("{} @{} (skipped)", d.id, d.pos));
  }
  if final_moves.is_empty() && evicted_ok.is_empty() && dropped.is_empty() {
    return Ok((content.to_string(), report));
  }
  let chars: Vec<char> = content.chars().collect();
  let mut edits: Vec<(usize, usize, String)> = Vec::new();
  for &di in &dropped {
    edits.push((bare[di].pos, bare[di].end, String::new()));
  }
  for &(ri, di) in &final_moves {
    let (r, d) = (&refs[ri], &bare[di]);
    edits.push((d.pos, d.end, String::new()));
    insert_edit(&mut edits, &blocks, r, &d.text);
  }
  for &(ev_idx, hri) in &evicted_ok {
    let (ev, hr) = (&inside[ev_idx], &refs[hri]);
    edits.push((ev.pos, ev.end, String::new()));
    insert_edit(&mut edits, &blocks, hr, &ev.text);
  }
  let _ = chars;
  edits.sort();
  for k in 0..edits.len().saturating_sub(1) {
    if edits[k].1 > edits[k + 1].0 {
      return Err(MdError::msg(format!(
        "overlapping edits: {:?} {:?}",
        edits[k], edits[k + 1]
      )));
    }
  }
  Ok((apply_edits(content, &edits)?, report))
}

fn insert_edit(edits: &mut Vec<(usize, usize, String)>, blocks: &[BlockInfo], r: &RefInfo, text: &str) {
  if let Some(bi) = r.block {
    let ce = blocks[bi].close;
    edits.push((ce, ce, format!("\n\n{text}\n")));
  } else {
    let pe = r.para.1;
    edits.push((pe, pe, format!("\n\n{text}")));
  }
}

fn star_marker(ref_id: &str) -> &'static str {
  if ref_id.starts_with('^') { "[^*]" } else { "[*]" }
}

fn star_normalize(def_text: &str, ref_id: &str) -> String {
  let marker = format!("{}:", star_marker(ref_id));
  let re = Regex::new(r"^\[[^\]\n]*\]:").unwrap();
  let out = re.replace(def_text, marker.as_str());
  if out == def_text {
    let re2 = Regex::new(r"^\* ").unwrap();
    return re2.replace(def_text, format!("{marker} ").as_str()).into_owned();
  }
  out.into_owned()
}

fn star_body(def_text: &str) -> String {
  let out = Regex::new(r"^\[[^\]\n]*\]:").unwrap().replace(def_text, "").trim().to_string();
  if out == def_text.trim() {
    return Regex::new(r"^\* ").unwrap().replace(def_text, "").trim().to_string();
  }
  out
}

/// Port of `match_dangling_star_footnotes`.
pub fn match_dangling_star_footnotes(content: &str) -> Result<(String, CleanReport)> {
  let (new_content, report) = star_once(content)?;
  if new_content == content {
    return Ok((new_content, report));
  }
  let (check, _) = star_once(&new_content)?;
  if check != new_content {
    let mut report = report;
    report.notes.push("unstable star landscape; left untouched".to_string());
    return Ok((content.to_string(), report));
  }
  Ok((new_content, report))
}

fn star_once(content: &str) -> Result<(String, CleanReport)> {
  let mut report = CleanReport::default();
  let blocks = parse_details(content)?;
  let depths = line_depths(content, &blocks);
  let mut refs = collect_refs(content, &blocks, &depths, &["Misc"]);
  let mut bare = collect_bare_defs(content, &depths);
  bare.extend(collect_gap_defs(content, &blocks, &depths));
  bare.sort_by_key(|d| d.pos);
  let inside = collect_inside_defs(content, &blocks, &depths);
  let def_spans: Vec<(usize, usize)> = bare.iter().chain(inside.iter()).map(|d| (d.pos, d.end)).collect();
  refs.retain(|r| {
    is_star_key(&r.key) && !def_spans.iter().any(|(s, e)| *s <= r.pos && r.pos < *e)
  });
  let bare: Vec<DefInfo> = bare.into_iter().filter(|d| is_star_key(&d.key)).collect();
  let inside: Vec<DefInfo> = inside.into_iter().filter(|d| is_star_key(&d.key)).collect();
  if bare.is_empty() {
    return Ok((content.to_string(), report));
  }
  let mut inside_by_block: HashMap<usize, Vec<usize>> = HashMap::new();
  for (idx, d) in inside.iter().enumerate() {
    if let Some(bi) = d.block {
      inside_by_block.entry(bi).or_default().push(idx);
    }
  }
  let mut moves: Vec<(usize, usize, String)> = Vec::new(); // (bare_idx, ref_idx, place_text)
  let mut dropped: Vec<usize> = Vec::new();
  let n_pairs = refs.len().min(bare.len());
  for k in 0..n_pairs {
    let r = &refs[k];
    let d = &bare[k];
    let rivals: Vec<usize> = match r.block {
      Some(bi) => inside_by_block.get(&bi).cloned().unwrap_or_default(),
      None => Vec::new(),
    };
    if !rivals.is_empty() && rivals.iter().any(|&ix| star_body(&inside[ix].text) == star_body(&d.text)) {
      report.duplicates_dropped.push(format!("* @{}", d.pos));
      report.shared.push(format!("* @{}", r.pos));
      dropped.push(k);
      continue;
    }
    if !rivals.is_empty() {
      report.notes.push(format!(
        "collision: bare * @{} vs placed same-mark @{}; both left",
        d.pos, inside[rivals[0]].pos
      ));
      report.shared.push(format!("* @{}", r.pos));
      continue;
    }
    let place_text = star_normalize(&d.text, &r.id);
    moves.push((k, k, place_text));
    report
      .placed
      .push(format!("* @{} -> ref @{} ({})", d.pos, r.pos, r.kind.as_str()));
  }
  for r in refs.iter().skip(n_pairs) {
    report.unmatched_refs.push(format!("* @{} ({})", r.pos, r.kind.as_str()));
  }
  let mut consumed: HashSet<usize> = moves.iter().map(|(di, _, _)| *di).collect();
  consumed.extend(dropped.iter().copied());
  for (di, d) in bare.iter().enumerate() {
    if !consumed.contains(&di) {
      report.unmatched_defs.push(format!("* @{}", d.pos));
    }
  }
  if moves.is_empty() && dropped.is_empty() {
    return Ok((content.to_string(), report));
  }
  let mut edits: Vec<(usize, usize, String)> = Vec::new();
  for &di in &dropped {
    edits.push((bare[di].pos, bare[di].end, String::new()));
  }
  for (di, ri, place_text) in &moves {
    let d = &bare[*di];
    let r = &refs[*ri];
    edits.push((d.pos, d.end, String::new()));
    insert_edit(&mut edits, &blocks, r, place_text);
  }
  Ok((apply_edits(content, &edits)?, report))
}

fn lone_items(
  content: &str,
  misc_summaries: &[&str],
) -> Result<(Vec<BlockInfo>, Vec<RefInfo>, Vec<DefInfo>, Vec<DefInfo>, Vec<RefInfo>, Vec<DefInfo>)> {
  let blocks = parse_details(content)?;
  let depths = line_depths(content, &blocks);
  let mut refs = collect_refs(content, &blocks, &depths, misc_summaries);
  let mut bare = collect_bare_defs(content, &depths);
  bare.extend(collect_gap_defs(content, &blocks, &depths));
  bare.sort_by_key(|d| d.pos);
  let inside = collect_inside_defs(content, &blocks, &depths);
  let def_spans: Vec<(usize, usize)> = bare.iter().chain(inside.iter()).map(|d| (d.pos, d.end)).collect();
  refs.retain(|r| !def_spans.iter().any(|(s, e)| *s <= r.pos && r.pos < *e));
  let pairs = monotone_match(&refs, &bare);
  let matched_r: HashSet<usize> = pairs.iter().map(|(ri, _)| *ri).collect();
  let matched_b: HashSet<usize> = pairs.iter().map(|(_, di)| *di).collect();
  let satisfied: HashSet<(usize, String)> = inside
    .iter()
    .filter_map(|d| d.block.map(|bi| (bi, d.key.clone())))
    .collect();
  let lone_refs: Vec<RefInfo> = refs
    .iter()
    .enumerate()
    .filter(|(i, r)| {
      !matched_r.contains(i)
        && !(r.block.map(|bi| satisfied.contains(&(bi, r.key.clone()))).unwrap_or(false))
    })
    .map(|(_, r)| r.clone())
    .collect();
  let lone_defs: Vec<DefInfo> = bare
    .iter()
    .enumerate()
    .filter(|(j, _)| !matched_b.contains(j))
    .map(|(_, d)| d.clone())
    .collect();
  Ok((blocks, refs, bare, inside, lone_refs, lone_defs))
}

/// Port of `match_cross_file_footnotes`.
pub fn match_cross_file_footnotes(
  prev_content: &str,
  curr_content: &str,
  misc_summaries: &[&str],
) -> Result<(String, String, CleanReport)> {
  let mut report = CleanReport::default();
  let (p_blocks, _, _, _, p_refs, p_defs) = lone_items(prev_content, misc_summaries)?;
  let (c_blocks, _, _, _, c_refs, c_defs) = lone_items(curr_content, misc_summaries)?;
  // moves: (def from curr?, def, ref from prev?)
  let mut moves: Vec<(DefInfo, RefInfo, bool)> = Vec::new();
  for (ri, di) in monotone_match(&p_refs, &c_defs) {
    moves.push((c_defs[di].clone(), p_refs[ri].clone(), true));
  }
  for (ri, di) in monotone_match(&c_refs, &p_defs) {
    moves.push((p_defs[di].clone(), c_refs[ri].clone(), false));
  }
  if moves.is_empty() {
    return Ok((prev_content.to_string(), curr_content.to_string(), report));
  }
  let mut p_edits: Vec<(usize, usize, String)> = Vec::new();
  let mut c_edits: Vec<(usize, usize, String)> = Vec::new();
  for (d, r, from_curr) in &moves {
    let (tgt_blocks, tgt_edits, src_edits) = if *from_curr {
      (&p_blocks, &mut p_edits, &mut c_edits)
    } else {
      (&c_blocks, &mut c_edits, &mut p_edits)
    };
    src_edits.push((d.pos, d.end, String::new()));
    insert_edit(tgt_edits, tgt_blocks, r, &d.text);
    report.placed.push(format!(
      "{} {}@{} -> {}-ref @{} ({})",
      d.id,
      if *from_curr { "curr" } else { "prev" },
      d.pos,
      if *from_curr { "prev" } else { "curr" },
      r.pos,
      r.kind.as_str()
    ));
  }
  Ok((
    apply_edits(prev_content, &p_edits)?,
    apply_edits(curr_content, &c_edits)?,
    report,
  ))
}

/// Port of `match_lone_footnotes_in_directory`.
pub fn match_lone_footnotes_in_directory(
  dir_path: &Path,
  write: bool,
  misc_summaries: &[&str],
) -> Result<IndexMap<String, CleanReport>> {
  let mut names: Vec<String> = Vec::new();
  for entry in std::fs::read_dir(dir_path)? {
    let entry = entry?;
    let name = entry.file_name().to_string_lossy().into_owned();
    if name.ends_with(".md") {
      names.push(name);
    }
  }
  names.sort();
  let mut texts: IndexMap<String, String> = IndexMap::new();
  for n in &names {
    texts.insert(n.clone(), std::fs::read_to_string(dir_path.join(n))?);
  }
  let mut owned: IndexMap<String, CleanReport> = IndexMap::new();
  for w in names.windows(2) {
    let (a, b) = (&w[0], &w[1]);
    let (new_a, new_b, rep) = match_cross_file_footnotes(&texts[a], &texts[b], misc_summaries)?;
    if new_a != texts[a] || new_b != texts[b] {
      texts.insert(a.clone(), new_a);
      texts.insert(b.clone(), new_b);
      for target in [a, b] {
        let entry = owned.entry(target.clone()).or_default();
        entry.placed.extend(rep.placed.iter().cloned());
        entry.relocated.extend(rep.relocated.iter().cloned());
        entry.duplicates_dropped.extend(rep.duplicates_dropped.iter().cloned());
        entry.shared.extend(rep.shared.iter().cloned());
        entry.unmatched_refs.extend(rep.unmatched_refs.iter().cloned());
        entry.unmatched_defs.extend(rep.unmatched_defs.iter().cloned());
        entry.notes.extend(rep.notes.iter().cloned());
      }
    }
  }
  let mut reports: IndexMap<String, CleanReport> = IndexMap::new();
  for n in &names {
    reports.insert(n.clone(), owned.shift_remove(n).unwrap_or_default());
  }
  if write {
    for n in &names {
      std::fs::write(dir_path.join(n), &texts[n])?;
    }
  }
  Ok(reports)
}

/// Port of `process_file`.
pub fn process_file(
  path: &Path,
  write: bool,
  misc_summaries: &[&str],
  allow_relocate: bool,
  skip_bare: &[usize],
) -> Result<(bool, CleanReport)> {
  let content = std::fs::read_to_string(path)?;
  let (new_content, report) =
    match_dangling_footnotes_sequentially(&content, misc_summaries, allow_relocate, skip_bare)?;
  let changed = new_content != content;
  if write && changed {
    std::fs::write(path, &new_content)?;
  }
  Ok((changed, report))
}

#[allow(dead_code)]
fn _charmap_ref(map: &CharMap) -> usize {
  map.char_len()
}
