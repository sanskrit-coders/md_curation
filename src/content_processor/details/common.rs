//! Port of `md_curation.content_processor.details.common`: balanced
//! `<details>` / `js_include` scanners with Python code-point spans.

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::charmap::CharMap;
use crate::error::Result;
use crate::transliteration;
use crate::utils::patterns;

#[derive(Debug, Clone, PartialEq)]
pub struct DetailBlock {
  pub start: usize,
  pub end: usize,
  pub attrs: String,
  pub title: String,
  pub body: String,
  pub body_start: usize,
  pub close_start: usize,
  pub raw: String,
  pub title_raw: String,
  pub body_raw: String,
  pub open_end: usize,
  pub depth: usize,
  pub has_children: bool,
  pub has_summary: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DetailTitleCapture {
  pub block: DetailBlock,
  pub key: String,
}

impl DetailTitleCapture {
  pub fn start(&self) -> usize {
    self.block.start
  }
  pub fn end(&self) -> usize {
    self.block.end
  }
  pub fn group(&self, idx: usize) -> String {
    if idx == 1 {
      self.key.clone()
    } else {
      self.block.raw.clone()
    }
  }
}

fn detail_tag_re() -> Regex {
  Regex::new(r"(?i)</details\s*>|<details\b([^>]*)>").unwrap()
}

fn div_tag_re() -> Regex {
  Regex::new(r"(?i)<div\b[^>]*>|</div>").unwrap()
}

fn js_include_class_re() -> Regex {
  Regex::new(r#"(?i)\bclass=(?:"[^"]*\bjs_include\b[^"]*"|'[^']*\bjs_include\b[^']*'|js_include\b)"#).unwrap()
}

fn summary_re() -> Regex {
  Regex::new(r"(?is)<summary\b[^>]*>(.*?)</summary\s*>").unwrap()
}

fn open_detail_tag_re() -> Regex {
  Regex::new(r"(?i)<details\b").unwrap()
}

/// Port of `is_js_include_open_tag`.
pub fn is_js_include_open_tag(open_tag: &str) -> bool {
  let stripped = open_tag.trim_start();
  stripped.len() >= 4 && stripped[..4].eq_ignore_ascii_case("<div") && js_include_class_re().is_match(stripped)
}

struct RawNode {
  start: usize,       // bytes
  open_end: usize,    // bytes
  close_start: usize, // bytes
  end: usize,         // bytes
  attrs: String,
  depth: usize,
  has_children: bool,
}

/// Balanced `<details>` node scan (byte offsets), port of
/// `_iter_balanced_detail_nodes`.
fn iter_balanced_detail_nodes(content: &str, skip_js_includes: bool) -> Vec<RawNode> {
  if content.is_empty() {
    return Vec::new();
  }
  let inc_spans: Vec<(usize, usize)> = if skip_js_includes {
    get_js_include_spans_bytes(content)
  } else {
    Vec::new()
  };
  let mut inc_idx = 0usize;
  let mut stack: Vec<(usize, usize, String, bool)> = Vec::new(); // start, open_end, attrs, has_children
  let mut nodes: Vec<RawNode> = Vec::new();
  for caps in detail_tag_re().captures_iter(content) {
    let m = caps.get(0).unwrap();
    let pos = m.start();
    while inc_idx < inc_spans.len() && inc_spans[inc_idx].1 <= pos {
      inc_idx += 1;
    }
    if inc_idx < inc_spans.len() && inc_spans[inc_idx].0 <= pos && pos < inc_spans[inc_idx].1 {
      continue;
    }
    let tok = m.as_str();
    if tok.to_lowercase().starts_with("</") {
      if let Some((start, open_end, attrs, has_children)) = stack.pop() {
        nodes.push(RawNode {
          start,
          open_end,
          close_start: pos,
          end: m.end(),
          attrs,
          depth: stack.len(),
          has_children,
        });
      }
    } else {
      if let Some(top) = stack.last_mut() {
        top.3 = true;
      }
      let attrs = caps.get(1).map(|g| g.as_str()).unwrap_or("").trim().to_string();
      stack.push((pos, m.end(), attrs, false));
    }
  }
  nodes.sort_by_key(|n| n.start);
  nodes
}

fn scan_detail_tag_balance(content: &str, skip_js_includes: bool) -> (usize, usize, bool) {
  if content.is_empty() {
    return (0, 0, true);
  }
  let inc_spans: Vec<(usize, usize)> = if skip_js_includes {
    get_js_include_spans_bytes(content)
  } else {
    Vec::new()
  };
  let mut inc_idx = 0usize;
  let (mut opens, mut closes, mut depth) = (0usize, 0usize, 0i64);
  let mut underflow = false;
  for caps in detail_tag_re().captures_iter(content) {
    let m = caps.get(0).unwrap();
    let pos = m.start();
    while inc_idx < inc_spans.len() && inc_spans[inc_idx].1 <= pos {
      inc_idx += 1;
    }
    if inc_idx < inc_spans.len() && inc_spans[inc_idx].0 <= pos && pos < inc_spans[inc_idx].1 {
      continue;
    }
    if m.as_str().to_lowercase().starts_with("</") {
      closes += 1;
      depth -= 1;
      if depth < 0 {
        underflow = true;
      }
    } else {
      opens += 1;
      depth += 1;
    }
  }
  (opens, closes, !underflow && depth == 0)
}

/// `(open_count, close_count)` for `<details>` tags.
pub fn count_details_tags(content: &str, skip_js_includes: bool) -> (usize, usize) {
  let (opens, closes, _) = scan_detail_tag_balance(content, skip_js_includes);
  (opens, closes)
}

/// True iff every `<details>`/`</details>` nests cleanly.
pub fn has_balanced_details(content: &str, skip_js_includes: bool) -> bool {
  scan_detail_tag_balance(content, skip_js_includes).2
}

/// Warn-style check: False iff counts differ.
pub fn check_details_balanced(content: &str, _label: &str, skip_js_includes: bool) -> bool {
  let (opens, closes) = count_details_tags(content, skip_js_includes);
  opens == closes
}

/// Balanced `(start, end)` char spans of top-level js_include divs.
///
/// NOTE: these are BYTE offsets internally in the Python there are char
/// offsets; callers in this crate convert at use sites via CharMap where
/// a span crosses to Python. To keep one convention inside the crate,
/// this function returns char spans (converted here).
pub fn get_js_include_spans(content: &str) -> Vec<(usize, usize)> {
  let byte_spans = get_js_include_spans_bytes(content);
  let map = CharMap::new(content);
  byte_spans
    .into_iter()
    .map(|(s, e)| (map.char_index(s), map.char_index(e)))
    .collect()
}

fn get_js_include_spans_bytes(content: &str) -> Vec<(usize, usize)> {
  let mut spans = Vec::new();
  let mut depth = 0usize;
  let mut start: Option<usize> = None;
  for m in div_tag_re().find_iter(content) {
    let tok = m.as_str();
    if tok.to_lowercase().starts_with("</") {
      if depth > 0 {
        depth -= 1;
        if depth == 0 {
          if let Some(s) = start.take() {
            spans.push((s, m.end()));
          }
        }
      }
    } else if depth == 0 {
      if js_include_class_re().is_match(tok) {
        start = Some(m.start());
        depth = 1;
      }
    } else {
      depth += 1;
    }
  }
  spans
}

/// Top-level `<details>` spans (char offsets).
pub fn get_top_level_detail_spans(content: &str, skip_js_includes: bool) -> Vec<(usize, usize)> {
  let map = CharMap::new(content);
  iter_balanced_detail_nodes(content, skip_js_includes)
    .into_iter()
    .filter(|n| n.depth == 0)
    .map(|n| (map.char_index(n.start), map.char_index(n.end)))
    .collect()
}

fn find_own_summary(content: &str, open_end: usize, close_start: usize) -> Option<(usize, usize, usize, usize)> {
  // (match_start, match_end, group1_start, group1_end) byte offsets
  let slice = &content[open_end..close_start];
  let caps = summary_re().captures(slice)?;
  let m = caps.get(0).unwrap();
  if open_detail_tag_re().is_match(&slice[..m.start()]) {
    return None;
  }
  let g = caps.get(1).unwrap();
  Some((open_end + m.start(), open_end + m.end(), open_end + g.start(), open_end + g.end()))
}

/// Parse balanced `DetailBlock`s (char offsets, Python-compatible).
pub fn parse_details(
  content: &str,
  title_pattern: Option<&str>,
  skip_js_includes: bool,
  recursive: bool,
  leaves_only: bool,
  require_summary: bool,
) -> Result<Vec<DetailBlock>> {
  if content.is_empty() {
    return Ok(Vec::new());
  }
  let map = CharMap::new(content);
  let title_re = match title_pattern {
    Some(p) => Some(FancyRegex::new(p)?),
    None => None,
  };
  let mut blocks = Vec::new();
  for node in iter_balanced_detail_nodes(content, skip_js_includes) {
    if leaves_only {
      if node.has_children {
        continue;
      }
    } else if !recursive && node.depth != 0 {
      continue;
    }
    let summary = find_own_summary(content, node.open_end, node.close_start);
    let (title_raw, title, body_start_b) = match &summary {
      None => {
        if require_summary {
          continue;
        }
        (String::new(), String::new(), node.open_end)
      }
      Some((_, mend, gs, ge)) => {
        let title_raw = content[*gs..*ge].to_string();
        let title = title_raw.trim().to_string();
        (title_raw, title, *mend)
      }
    };
    if let Some(re) = &title_re {
      let is_match = re.captures(&title).ok().flatten().is_some_and(|caps| {
        caps.get(0).map(|m| m.start() == 0 && m.end() == title.len()).unwrap_or(false)
      });
      if !is_match {
        continue;
      }
    }
    let body_raw = content[body_start_b..node.close_start].to_string();
    blocks.push(DetailBlock {
      start: map.char_index(node.start),
      end: map.char_index(node.end),
      attrs: node.attrs,
      title,
      body: body_raw.trim().to_string(),
      body_start: map.char_index(body_start_b),
      close_start: map.char_index(node.close_start),
      raw: content[node.start..node.end].to_string(),
      title_raw,
      body_raw,
      open_end: map.char_index(node.open_end),
      depth: node.depth,
      has_children: node.has_children,
      has_summary: summary.is_some(),
    });
  }
  Ok(blocks)
}

fn fullmatch(re: &FancyRegex, text: &str) -> bool {
  match re.captures(text) {
    Ok(Some(caps)) => caps
      .get(0)
      .map(|m| m.start() == 0 && m.end() == text.len())
      .unwrap_or(false),
    _ => false,
  }
}

/// `[(start, end, title, body)]` for top-level blocks requiring summary.
pub fn parse_top_level_details(content: &str, skip_js_includes: bool) -> Result<Vec<(usize, usize, String, String)>> {
  Ok(parse_details(content, None, skip_js_includes, false, false, true)?
    .into_iter()
    .map(|b| (b.start, b.end, b.title, b.body))
    .collect())
}

/// Split into alternating `(block?, slice)` segments at top level.
pub fn split_details_and_gaps(
  content: &str,
  skip_js_includes: bool,
  require_summary: bool,
) -> Result<Vec<(Option<DetailBlock>, String)>> {
  if content.is_empty() {
    return Ok(Vec::new());
  }
  let blocks = parse_details(content, None, skip_js_includes, false, false, require_summary)?;
  let map = CharMap::new(content);
  let mut segments = Vec::new();
  let mut pos_c = 0usize;
  for block in blocks {
    if block.start > pos_c {
      segments.push((None, slice_chars(content, &map, pos_c, block.start)));
    }
    segments.push((Some(block.clone()), block.raw.clone()));
    pos_c = block.end;
  }
  if pos_c < map.char_len() {
    segments.push((None, slice_chars(content, &map, pos_c, map.char_len())));
  }
  Ok(segments)
}

pub fn slice_chars(content: &str, map: &CharMap, start_c: usize, end_c: usize) -> String {
  content[map.byte_index(start_c)..map.byte_index(end_c)].to_string()
}

/// Replace balanced blocks matching `title_pattern` via `replacer`.
pub fn replace_detail_blocks(
  content: &str,
  replacer: &dyn Fn(&DetailBlock) -> String,
  title_pattern: Option<&str>,
  skip_js_includes: bool,
  recursive: bool,
  require_summary: bool,
) -> Result<String> {
  if content.is_empty() {
    return Ok(content.to_string());
  }
  let blocks = parse_details(content, None, skip_js_includes, false, false, false)?;
  if blocks.is_empty() {
    return Ok(content.to_string());
  }
  let map = CharMap::new(content);
  let title_re = match title_pattern {
    Some(p) => Some(FancyRegex::new(p)?),
    None => None,
  };
  let mut out = String::new();
  let mut pos_c = 0usize;
  for block in blocks {
    out.push_str(&slice_chars(content, &map, pos_c, block.start));
    let mut cur_block = block.clone();
    if recursive && block.has_children {
      let new_body_raw = replace_detail_blocks(
        &block.body_raw,
        replacer,
        title_pattern,
        skip_js_includes,
        true,
        require_summary,
      )?;
      if new_body_raw != block.body_raw {
        let prefix = slice_chars(content, &map, block.start, block.body_start);
        let close_tag = slice_chars(content, &map, block.close_start, block.end);
        let new_raw = format!("{prefix}{new_body_raw}{close_tag}");
        cur_block.end = block.start + new_raw.chars().count();
        cur_block.body = new_body_raw.trim().to_string();
        cur_block.body_raw = new_body_raw.clone();
        cur_block.close_start = block.body_start + new_body_raw.chars().count();
        cur_block.raw = new_raw;
      }
    }
    let matches_summary = !require_summary || cur_block.has_summary;
    let matches_title = match &title_re {
      None => true,
      Some(re) => cur_block.has_summary && fullmatch(re, &cur_block.title),
    };
    if matches_summary && matches_title {
      out.push_str(&replacer(&cur_block));
    } else {
      out.push_str(&cur_block.raw);
    }
    pos_c = block.end;
  }
  out.push_str(&slice_chars(content, &map, pos_c, map.char_len()));
  Ok(out)
}

/// Remove balanced blocks (all, or those matching `title_pattern`).
pub fn remove_details(
  content: &str,
  title_pattern: Option<&str>,
  skip_js_includes: bool,
  recursive: bool,
  clean_newlines: bool,
) -> Result<String> {
  let updated = replace_detail_blocks(
    content,
    &|_block: &DetailBlock| String::new(),
    title_pattern,
    skip_js_includes,
    recursive,
    title_pattern.is_some(),
  )?;
  if clean_newlines && updated != content {
    let collapsed = Regex::new(r"\n{3,}").unwrap().replace_all(&updated, "\n\n").into_owned();
    return Ok(collapsed.trim().to_string());
  }
  Ok(updated)
}

/// Sorted non-overlapping char spans to leave untouched.
pub fn get_disjoint_protected_spans(
  content: &str,
  skip_details: bool,
  skip_js_includes: bool,
) -> Vec<(usize, usize)> {
  let mut spans: Vec<(usize, usize)> = Vec::new();
  if skip_js_includes {
    spans.extend(get_js_include_spans(content));
  }
  if skip_details {
    spans.extend(get_top_level_detail_spans(content, skip_js_includes));
  }
  spans.sort();
  let mut disjoint: Vec<(usize, usize)> = Vec::new();
  for (s, e) in spans {
    if let Some(last) = disjoint.last() {
      if s < last.1 {
        continue;
      }
    }
    disjoint.push((s, e));
  }
  disjoint
}

/// Apply `gap_transformer` only outside protected spans (char slices).
pub fn transform_outside_spans(
  content: &str,
  gap_transformer: &dyn Fn(&str) -> String,
  skip_details: bool,
  skip_js_includes: bool,
) -> String {
  let protected = get_disjoint_protected_spans(content, skip_details, skip_js_includes);
  if protected.is_empty() {
    return gap_transformer(content);
  }
  let map = CharMap::new(content);
  let mut parts = String::new();
  let mut pos_c = 0usize;
  for (s, e) in protected {
    if s > pos_c {
      parts.push_str(&gap_transformer(&slice_chars(content, &map, pos_c, s)));
    }
    parts.push_str(&slice_chars(content, &map, s, e));
    pos_c = e;
  }
  if pos_c < map.char_len() {
    parts.push_str(&gap_transformer(&slice_chars(content, &map, pos_c, map.char_len())));
  }
  parts
}

fn lead_ws(s: &str) -> &str {
  let end = s.len() - s.trim_start().len();
  &s[..end]
}

fn trail_ws(s: &str) -> &str {
  &s[s.trim_end().len()..]
}

/// Transform top-level (optionally nested) detail blocks.
pub fn transform_top_level_details(
  content: &str,
  body_transformer: Option<&dyn Fn(&str) -> String>,
  title_transformer: Option<&dyn Fn(&str) -> String>,
  title_pattern: Option<&str>,
  skip_js_includes: bool,
  recursive: bool,
) -> Result<String> {
  let blocks = parse_details(content, None, skip_js_includes, false, false, false)?;
  if blocks.is_empty() {
    return Ok(content.to_string());
  }
  let map = CharMap::new(content);
  let title_re = match title_pattern {
    Some(p) => Some(FancyRegex::new(p)?),
    None => None,
  };
  let mut out = String::new();
  let mut pos_c = 0usize;
  for block in blocks {
    out.push_str(&slice_chars(content, &map, pos_c, block.start));
    if !block.has_summary {
      if recursive && block.has_children {
        let new_body_raw = transform_top_level_details(
          &block.body_raw,
          body_transformer,
          title_transformer,
          title_pattern,
          skip_js_includes,
          true,
        )?;
        if new_body_raw != block.body_raw {
          out.push_str(&slice_chars(content, &map, block.start, block.body_start));
          out.push_str(&new_body_raw);
          out.push_str(&slice_chars(content, &map, block.close_start, block.end));
        } else {
          out.push_str(&block.raw);
        }
      } else {
        out.push_str(&block.raw);
      }
      pos_c = block.end;
      continue;
    }
    let matches_title = match &title_re {
      None => true,
      Some(re) => fullmatch(re, &block.title),
    };
    let inner = block.body_raw.clone();
    let mut new_inner = inner.clone();
    if recursive && block.has_children {
      new_inner = transform_top_level_details(
        &new_inner,
        body_transformer,
        title_transformer,
        title_pattern,
        skip_js_includes,
        true,
      )?;
    }
    let header = slice_chars(content, &map, block.start, block.body_start);
    let mut new_header = header.clone();
    if matches_title {
      if let Some(tt) = title_transformer {
        let orig_title = &block.title_raw;
        let transformed_title = tt(&block.title);
        let lead_t = lead_ws(orig_title);
        let trail_t = trail_ws(orig_title);
        let new_title = format!("{lead_t}{transformed_title}{trail_t}");
        // Locate the summary element within the header region.
        let open_b = map.byte_index(block.open_end);
        let body_b = map.byte_index(block.body_start);
        let header_slice = &content[open_b..body_b];
        let prefix_to_summary = match summary_re().find(header_slice) {
          Some(sm) => slice_chars(content, &map, block.start, map.char_index(open_b + sm.start())),
          None => slice_chars(content, &map, block.start, block.open_end),
        };
        new_header = format!("{prefix_to_summary}<summary>{new_title}</summary>");
      }
    }
    if matches_title {
      if let Some(bt) = body_transformer {
        let lead_b = lead_ws(&new_inner).to_string();
        let trail_b = trail_ws(&new_inner).to_string();
        let core_start = lead_b.len();
        let core_end = if trail_b.is_empty() {
          new_inner.len()
        } else {
          new_inner.len() - trail_b.len()
        };
        let core = if core_start <= core_end { &new_inner[core_start..core_end] } else { "" };
        if !core.is_empty() {
          let new_core = transform_outside_spans(core, bt, true, skip_js_includes);
          let lead = if lead_b.is_empty() { "\n\n".to_string() } else { lead_b };
          let trail = if trail_b.is_empty() { "\n".to_string() } else { trail_b };
          new_inner = format!("{lead}{new_core}{trail}");
        }
      }
    }
    if new_header == header && new_inner == inner {
      out.push_str(&block.raw);
    } else {
      out.push_str(&new_header);
      out.push_str(&new_inner);
      out.push_str(&slice_chars(content, &map, block.close_start, block.end));
    }
    pos_c = block.end;
  }
  out.push_str(&slice_chars(content, &map, pos_c, map.char_len()));
  Ok(out)
}

/// Port of `normalize_details_spacing`.
pub fn normalize_details_spacing(content: &str) -> String {
  let mut content = Regex::new(r"([^\n])[ \t]*(</details>)")
    .unwrap()
    .replace_all(content, "$1\n$2")
    .into_owned();
  content = Regex::new(r"([^\n])\n(<details\b)")
    .unwrap()
    .replace_all(&content, "$1\n\n$2")
    .into_owned();
  content = Regex::new(r"(</details>)\n([^\n])")
    .unwrap()
    .replace_all(&content, "$1\n\n$2")
    .into_owned();
  content
}

/// Leaf blocks whose title full-matches `title_id_pattern` (one group).
pub fn find_detail_captures_by_title_id(
  content: &str,
  title_id_pattern: &str,
  skip_js_includes: bool,
) -> Result<Vec<DetailTitleCapture>> {
  let pat = FancyRegex::new(title_id_pattern)?;
  let mut captures = Vec::new();
  for blk in parse_details(content, None, skip_js_includes, false, true, true)? {
    if let Ok(Some(caps)) = pat.captures(&blk.title) {
      if let Some(m0) = caps.get(0) {
        if m0.start() == 0 && m0.end() == blk.title.len() {
          let key = caps.get(1).map(|m| m.as_str().to_string()).unwrap_or_default();
          captures.push(DetailTitleCapture { block: blk, key });
        }
      }
    }
  }
  Ok(captures)
}

/// Map integer ID (or ordinal) from detail titles to captures.
pub fn get_detail_int_map(
  content: &str,
  title_id_pattern: &str,
  use_ordinal: bool,
  skip_js_includes: bool,
) -> Result<std::collections::HashMap<i64, DetailTitleCapture>> {
  let matches = find_detail_captures_by_title_id(content, title_id_pattern, skip_js_includes)?;
  let mut int_map = std::collections::HashMap::new();
  for (i, m) in matches.into_iter().enumerate() {
    if use_ordinal {
      int_map.insert((i + 1) as i64, m);
    } else {
      let detected = sanscript::detect(&m.key).as_str();
      let id_str = transliteration::transliterate(&m.key, detected, "iast")?;
      if id_str.is_empty() || !id_str.chars().all(|c| c.is_ascii_digit()) {
        continue;
      }
      if let Ok(n) = id_str.parse::<i64>() {
        int_map.insert(n, m);
      }
    }
  }
  Ok(int_map)
}

/// `_denumerify`: strip all digit chars and trailing `[ -]`.
pub fn denumerify(title: &str) -> String {
  let digits = crate::brahmic::numerals_for_script("devanagari");
  let mut out: String = title
    .chars()
    .filter(|c| !c.is_ascii_digit() && !digits.contains(c))
    .collect();
  // Kannada digits also in ALL_DIGITS pattern
  out.retain(|c| !('೦'..='೯').contains(&c));
  while out.ends_with(' ') || out.ends_with('-') {
    out.pop();
  }
  out
}

/// `_get_number`: last run of digit chars in the title, if any.
pub fn get_number(title: &str) -> Option<String> {
  let digits = crate::brahmic::numerals_for_script("devanagari");
  let is_digit = |c: &char| c.is_ascii_digit() || digits.contains(c) || ('೦'..='೯').contains(c);
  let mut last: Option<String> = None;
  let mut cur = String::new();
  for c in title.chars() {
    if is_digit(&c) {
      cur.push(c);
    } else {
      if !cur.is_empty() {
        last = Some(std::mem::take(&mut cur));
      }
    }
  }
  if !cur.is_empty() {
    last = Some(cur);
  }
  last
}

/// `_normalize_spaces` helper.
pub fn normalize_spaces(content: &str) -> String {
  let content = FancyRegex::new(r"(?<=\n)(<\w+)")
    .unwrap()
    .replace_all(content, "\n\n$1")
    .into_owned();
  Regex::new(r"\n *\n *\s+").unwrap().replace_all(&content, "\n\n").into_owned()
}

/// JS include spans in bytes (for internal scanners sharing this module).
pub fn js_include_spans_bytes(content: &str) -> Vec<(usize, usize)> {
  get_js_include_spans_bytes(content)
}

/// Is the byte position inside any span?
pub fn pos_in_spans(spans: &[(usize, usize)], pos: usize) -> bool {
  spans.iter().any(|(s, e)| *s <= pos && pos < *e)
}

#[allow(dead_code)]
fn _patterns_ref() -> &'static str {
  patterns::ALL_DIGITS
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FastDetailBlock {
  pub start: usize,
  pub end: usize,
  pub title: String,
  pub body_start: usize,
  pub body_end: usize,
}

fn starts_with_ignore_ascii(haystack: &[u8], needle: &[u8]) -> bool {
  haystack.len() >= needle.len() && haystack[..needle.len()].eq_ignore_ascii_case(needle)
}

fn find_js_include_div_spans_fast(s: &str) -> Vec<(usize, usize)> {
  let mut spans = Vec::new();
  let bytes = s.as_bytes();
  let mut pos = 0usize;
  let mut depth = 0usize;
  let mut start = 0usize;
  while pos < bytes.len() {
    let Some(rel) = s[pos..].find('<') else { break };
    let i = pos + rel;
    let rest_b = &bytes[i..];
    if starts_with_ignore_ascii(rest_b, b"<div")
      && rest_b.get(4).map_or(true, |&c| c == b'>' || c.is_ascii_whitespace())
    {
      if let Some(gt) = s[i..].find('>') {
        let tag = &s[i..i + gt + 1];
        if depth == 0 {
          if js_include_class_re().is_match(tag) {
            depth = 1;
            start = i;
          }
        } else {
          depth += 1;
        }
        pos = i + gt + 1;
        continue;
      }
    } else if starts_with_ignore_ascii(rest_b, b"</div")
      && rest_b.get(5).map_or(true, |&c| c == b'>' || c.is_ascii_whitespace())
    {
      if let Some(gt) = s[i..].find('>') {
        if depth > 0 {
          depth -= 1;
          if depth == 0 {
            spans.push((start, i + gt + 1));
          }
        }
        pos = i + gt + 1;
        continue;
      }
    }
    pos = i + 1;
  }
  spans
}

/// Fast byte-offset scanner for top-level `<details>` blocks and gaps.
/// Avoids `CharMap` and `fancy_regex` overhead on large multi-MB corpora.
pub fn fast_top_level_details(s: &str, skip_js_includes: bool) -> Vec<(Option<FastDetailBlock>, usize, usize)> {
  let inc_spans = if skip_js_includes {
    find_js_include_div_spans_fast(s)
  } else {
    Vec::new()
  };
  let bytes = s.as_bytes();
  let mut inc_idx = 0usize;
  let mut blocks: Vec<FastDetailBlock> = Vec::new();
  let mut stack: Vec<(usize, usize)> = Vec::new();
  let mut pos = 0usize;

  while pos < s.len() {
    let Some(rel) = s[pos..].find('<') else { break };
    let i = pos + rel;
    while inc_idx < inc_spans.len() && inc_spans[inc_idx].1 <= i {
      inc_idx += 1;
    }
    if inc_idx < inc_spans.len() && inc_spans[inc_idx].0 <= i && i < inc_spans[inc_idx].1 {
      pos = inc_spans[inc_idx].1;
      continue;
    }
    let rest_b = &bytes[i..];
    if starts_with_ignore_ascii(rest_b, b"<details")
      && rest_b.get(8).map_or(false, |&c| c == b'>' || c.is_ascii_whitespace())
    {
      if let Some(gt) = s[i..].find('>') {
        stack.push((i, i + gt + 1));
        pos = i + gt + 1;
        continue;
      }
    } else if starts_with_ignore_ascii(rest_b, b"</details")
      && rest_b.get(9).map_or(false, |&c| c == b'>' || c.is_ascii_whitespace())
    {
      if let Some(gt) = s[i..].find('>') {
        if let Some((b_start, open_end)) = stack.pop() {
          if stack.is_empty() {
            let inner = &s[open_end..i];
            let mut title = String::new();
            let mut body_start = open_end;
            if let Some(s_off) = inner.find("<summary") {
              if let Some(s_gt) = inner[s_off..].find('>') {
                let t_start = s_off + s_gt + 1;
                if let Some(s_end) = inner[t_start..].find("</summary>") {
                  title = inner[t_start..t_start + s_end].trim().to_string();
                  body_start = open_end + t_start + s_end + "</summary>".len();
                }
              }
            }
            blocks.push(FastDetailBlock {
              start: b_start,
              end: i + gt + 1,
              title,
              body_start,
              body_end: i,
            });
          }
        }
        pos = i + gt + 1;
        continue;
      }
    }
    pos = i + 1;
  }

  let mut out = Vec::new();
  let mut cur = 0usize;
  for b in blocks {
    if b.start > cur {
      out.push((None, cur, b.start));
    }
    let (bs, be) = (b.start, b.end);
    out.push((Some(b), bs, be));
    cur = be;
  }
  if cur < s.len() {
    out.push((None, cur, s.len()));
  }
  out
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn test_fast_top_level_details_skips_js_include_and_nested() {
    let md = "intro\n\n<div class=\"js_include\" title=\"विश्वास-प्रस्तुतिः\">\n<details open><summary><h2>विश्वास-प्रस्तुतिः</h2></summary>\nधर्मक्षेत्रे\n</details>\n</div>\n\n<details><summary>सर्वाष् टीकाः</summary>\n<details><summary>मूलम्</summary>\nअत्र\n</details>\n</details>\n";
    let segs = fast_top_level_details(md, true);
    assert_eq!(segs.len(), 3);
    assert!(segs[0].0.is_none());
    assert!(md[segs[0].1..segs[0].2].contains("js_include"));
    let blk = segs[1].0.as_ref().unwrap();
    assert_eq!(blk.title, "सर्वाष् टीकाः");
    assert!(md[blk.body_start..blk.body_end].contains("<summary>मूलम्</summary>"));
    assert!(segs[2].0.is_none());
  }
}
