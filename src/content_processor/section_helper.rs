//! Port of `md_curation.content_processor.section_helper`.

use std::collections::HashMap;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::charmap::CharMap;
use crate::content_processor::details::common;
use crate::error::Result;
use crate::transliteration;
use crate::utils::text_utils;

/// Python `repr()` of a string (approximation sufficient for audit messages).
pub fn py_repr_str(s: &str) -> String {
  let quote = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
  let mut out = String::new();
  out.push(quote);
  for c in s.chars() {
    match c {
      '\\' => out.push_str("\\\\"),
      '\n' => out.push_str("\\n"),
      '\r' => out.push_str("\\r"),
      '\t' => out.push_str("\\t"),
      c if c == quote => {
        out.push('\\');
        out.push(c);
      }
      c if (c as u32) < 0x20 || (c as u32) == 0x7f => {
        out.push_str(&format!("\\x{:02x}", c as u32));
      }
      c => out.push(c),
    }
  }
  out.push(quote);
  out
}

/// Split lines into (lines_till_section, remaining) at the first line
/// starting with `#`.
pub fn get_lines_till_section(lines_in: &[String]) -> (Vec<String>, Vec<String>) {
  let idx = lines_in.iter().position(|l| l.starts_with('#')).unwrap_or(lines_in.len());
  (lines_in[..idx].to_vec(), lines_in[idx..].to_vec())
}

/// Remove `hashes_to_reduce` leading chars from `#`-lines.
pub fn reduce_section_depth(lines_in: &[String], hashes_to_reduce: &str) -> Vec<String> {
  let n = hashes_to_reduce.chars().count();
  lines_in
    .iter()
    .map(|line| {
      if line.starts_with('#') {
        line.chars().skip(n).collect()
      } else {
        line.clone()
      }
    })
    .collect()
}

/// Convert `=====`/`-----` divider headings into Markdown headings.
pub fn convert_heading_style(text: &str, dash: &str, equals: &str) -> String {
  fn pass(text: &str, marker_char: char, heading: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
      if i + 1 < lines.len() {
        let next = lines[i + 1];
        let trimmed = next.trim_end_matches([' ', '\t']);
        if !lines[i].is_empty()
          && trimmed.len() >= 5
          && trimmed.chars().all(|c| c == marker_char)
          && trimmed == next.trim_end_matches([' ', '\t'])
        {
          out.push(format!("{heading} {}", lines[i]));
          i += 2;
          continue;
        }
      }
      out.push(lines[i].to_string());
      i += 1;
    }
    out.join("\n")
  }
  let text = text.replace('\r', "\n");
  let text = pass(&text, '=', equals);
  let text = pass(&text, '-', dash);
  // ^[-=]+ at string start only (no MULTILINE in the original).
  let stripped: String = text.trim_start_matches(['-', '=']).to_string();
  if stripped.len() != text.len() {
    format!("________{stripped}")
  } else {
    text
  }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
  pub title: Option<String>,
  pub header_prefix: String,
  pub lines: Vec<String>,
}

impl Section {
  pub fn new(title: Option<String>, header_prefix: String, lines: Vec<String>) -> Self {
    Self { title, header_prefix, lines }
  }
  pub fn repr(&self) -> String {
    let title = self.title.as_deref().unwrap_or("");
    format!("{} {} ({})", self.header_prefix, title.trim(), self.lines.len())
  }
  pub fn to_md(&self) -> String {
    let title = self.title.as_deref().unwrap_or("");
    format!("\n\n{} {}\n{}", self.header_prefix, title.trim(), self.lines.join("\n"))
  }
}

fn is_section_start(line: &str, header_prefix: &str) -> bool {
  let mut probe = line.trim().to_string();
  probe.push(' ');
  probe.starts_with(header_prefix)
}

/// Port of `get_section`: (section?, remaining lines).
pub fn get_section(lines_in: &[String]) -> (Option<Section>, Vec<String>) {
  if lines_in.is_empty() {
    return (None, Vec::new());
  }
  let (header_prefix, title) = if !lines_in[0].starts_with('#') {
    ("# ".to_string(), None)
  } else {
    let first = lines_in[0].split_whitespace().next().unwrap_or("");
    (format!("{first} "), get_section_title(&lines_in[0]))
  };
  let mut section = Section {
    title,
    header_prefix: header_prefix.clone(),
    lines: Vec::new(),
  };
  let mut remaining = Vec::new();
  if lines_in.len() > 1 {
    let rest = &lines_in[1..];
    let split_at = rest
      .iter()
      .position(|l| is_section_start(l, &header_prefix))
      .unwrap_or(rest.len());
    section.lines = rest[..split_at].to_vec();
    remaining = rest[split_at..].to_vec();
  }
  (Some(section), remaining)
}

/// Port of `split_to_sections`.
pub fn split_to_sections(lines_in: &[String]) -> Vec<Section> {
  let mut sections = Vec::new();
  let mut remaining: Vec<String> = lines_in.to_vec();
  while !remaining.is_empty() {
    let (section, rest) = get_section(&remaining);
    if let Some(s) = section {
      sections.push(s);
    }
    remaining = rest;
  }
  sections
}

/// `(lines_till_section, sections)` for string content.
pub fn get_sections(content: &str) -> (Vec<String>, Vec<Section>) {
  let lines: Vec<String> = content.lines().map(|s| s.to_string()).collect();
  let (till, remaining) = get_lines_till_section(&lines);
  (till, split_to_sections(&remaining))
}

/// Port of `repeat_sections_to_bold`.
pub fn repeat_sections_to_bold(content: &str) -> String {
  let (lines_till_section, sections) = get_sections(content);
  let mut new_sections: Vec<Section> = Vec::new();
  for section in sections {
    let section_title = section.title.as_deref().unwrap_or("").trim().to_string();
    let prev_title = new_sections
      .last()
      .map(|s: &Section| s.title.as_deref().unwrap_or("").trim().to_string());
    if prev_title.as_deref() != Some(section_title.as_str()) {
      new_sections.push(section);
    } else {
      let last = new_sections.last_mut().unwrap();
      last.lines.push("\n".to_string());
      last.lines.push(format!("**{section_title}**"));
      last.lines.push("\n".to_string());
      last.lines.extend(section.lines.clone());
    }
  }
  let mut new_content = lines_till_section.join("\n");
  for section in &new_sections {
    new_content.push_str(&section.to_md());
  }
  new_content
}

/// NOTE: the Python original compares `section == section.title`
/// (a Section to a str), which is always False, so this always
/// returns None. Reproduced faithfully.
pub fn get_section_lines(_lines_in: &[String], _section_title: &str) -> Option<Vec<String>> {
  None
}

/// Extract a title from a heading line.
pub fn get_section_title(title_line: &str) -> Option<String> {
  let splits: Vec<&str> = title_line.split_whitespace().collect();
  if splits.len() == 1 {
    return None;
  }
  if splits.is_empty() {
    // Python: " ".join([][1:]) == "" then subs -> "" -> strip -> ""
    return Some(String::new());
  }
  let joined = splits[1..].join(" ");
  let joined = Regex::new(r"[।॥. ]+").unwrap().replace_all(&joined, " ").into_owned();
  let joined = Regex::new(r"\s+").unwrap().replace_all(&joined, " ").into_owned();
  Some(joined.trim().to_string())
}

/// First non-empty content lines (recursive into first section).
pub fn get_init_content_lines(lines_in: &[String]) -> Vec<String> {
  if lines_in.is_empty() {
    return Vec::new();
  }
  let (lines_till_section, remaining) = get_lines_till_section(lines_in);
  let filtered: Vec<String> = lines_till_section
    .into_iter()
    .filter(|l| !l.trim().is_empty())
    .collect();
  if !filtered.is_empty() {
    filtered
  } else {
    let sections = split_to_sections(&remaining);
    if !sections.is_empty() {
      get_init_content_lines(&sections[0].lines)
    } else {
      Vec::new()
    }
  }
}

/// Content transform behind `drop_sections` (returns None when there are
/// no sections, as in the Python).
pub fn drop_sections_content(content: &str, title_condition: &dyn Fn(Option<&str>) -> bool) -> Option<String> {
  let lines: Vec<String> = content.lines().map(|s| s.to_string()).collect();
  let (lines_till_section, remaining) = get_lines_till_section(&lines);
  let sections = split_to_sections(&remaining);
  if sections.is_empty() {
    return None;
  }
  let sections: Vec<Section> = sections
    .into_iter()
    .filter(|s| !title_condition(s.title.as_deref()))
    .collect();
  let mut lines_out: Vec<String> = lines_till_section;
  for section in &sections {
    lines_out.push(format!("\n## {}", section.title.as_deref().unwrap_or("")));
    lines_out.extend(section.lines.clone());
  }
  Some(lines_out.join("\n"))
}

fn roman_to_int(s: &str) -> Option<i64> {
  // Validate canonical Roman numerals (the `roman` package's fromRoman
  // rejects non-canonical forms; this matches for the common cases).
  let up = s.to_uppercase();
  let valid = Regex::new(r"^M{0,4}(CM|CD|D?C{0,3})(XC|XL|L?X{0,3})(IX|IV|V?I{0,3})$").unwrap();
  if up.is_empty() || !valid.is_match(&up) {
    return None;
  }
  let vals: std::collections::HashMap<char, i64> = [
    ('I', 1), ('V', 5), ('X', 10), ('L', 50), ('C', 100), ('D', 500), ('M', 1000),
  ]
  .into_iter()
  .collect();
  let chars: Vec<char> = up.chars().collect();
  let mut total = 0i64;
  for i in 0..chars.len() {
    let v = vals[&chars[i]];
    if i + 1 < chars.len() && vals[&chars[i + 1]] > v {
      total -= v;
    } else {
      total += v;
    }
  }
  Some(total)
}

/// Port of `deromanize_section_numbers`.
pub fn deromanize_section_numbers(content: &str) -> String {
  let re = FancyRegex::new(r"^(#+(?: +[^\d#\s]+)*?) +([MCDLXIVmcdlxiv]+)(?:[\.\s]+(.+)| *$)").unwrap();
  let mut outlines = Vec::new();
  for line in content.lines() {
    let deromanized = match re.captures(line) {
      Ok(Some(caps)) => {
        let prefix = caps.get(1).unwrap().as_str();
        let rom = caps.get(2).unwrap().as_str();
        let rest = caps.get(3).map(|m| m.as_str());
        let prefix_is_hashes = Regex::new(r"#+\s*").unwrap().is_match(prefix) && {
          // fullmatch check
          let m = Regex::new(r"#+\s*").unwrap().find(prefix);
          m.map(|mm| mm.start() == 0 && mm.end() == prefix.len()).unwrap_or(false)
        };
        if !prefix_is_hashes && !rom.chars().all(|c| c.is_uppercase()) {
          line.to_string()
        } else {
          match roman_to_int(&rom.to_uppercase()) {
            None => line.to_string(),
            Some(number) => {
              let suffix = match rest {
                Some(r) if !r.is_empty() => format!(" {r}"),
                _ => String::new(),
              };
              format!("{prefix} {number:02}{suffix}")
            }
          }
        }
      }
      _ => line.to_string(),
    };
    outlines.push(deromanized);
  }
  outlines.join("\n")
}

/// Port of `denumerify_section_titles`.
pub fn denumerify_section_titles(content: &str) -> String {
  FancyRegex::new(r"(?<=^|\n)(#+) *([\d०-९೦-೯]+)")
    .unwrap()
    .replace_all(content, "$1")
    .into_owned()
}

fn title_digits_transliterate(index_str: &str, dest_script: &str) -> Result<String> {
  transliteration::transliterate(index_str, "iast", dest_script)
}

/// Port of `autonumber_section_lines`.
pub fn autonumber_section_lines(
  lines: &[String],
  dest_script: Option<&str>,
  recursive: bool,
  overwrite_numbers: bool,
  init_index: i64,
) -> Result<Vec<String>> {
  let (lines_till_section, remaining) = get_lines_till_section(lines);
  let sections = split_to_sections(&remaining);
  let mut lines_out: Vec<String> = lines_till_section;
  let width = sections.len().to_string().len();
  let index_pattern = format!("%0{width}d");
  for (section_index, mut section) in sections.into_iter().enumerate() {
    let mut title = section.title.clone().unwrap_or_default();
    let mut transliterated_index: String;
    if overwrite_numbers {
      transliterated_index = format_index(&index_pattern, (section_index as i64) + init_index);
    } else {
      let stripped = title.trim();
      let existing = leading_digits(stripped);
      if !existing.is_empty() {
        transliterated_index = existing.to_string();
      } else {
        transliterated_index = format_index(&index_pattern, (section_index as i64) + init_index);
      }
    }
    title = strip_leading_digits(title.trim());
    if let Some(dest) = dest_script {
      transliterated_index = title_digits_transliterate(&transliterated_index, dest)?;
    }
    title = format!("{transliterated_index} {title}");
    lines_out.push(format!("\n{}{}", section.header_prefix, title));
    if recursive {
      section.lines =
        autonumber_section_lines(&section.lines, dest_script, recursive, overwrite_numbers, 1)?;
    }
    lines_out.extend(section.lines.clone());
  }
  Ok(lines_out)
}

fn format_index(pattern: &str, value: i64) -> String {
  // pattern like "%03d"
  let width: usize = pattern
    .trim_start_matches('%')
    .trim_end_matches('d')
    .trim_start_matches('0')
    .parse()
    .unwrap_or(1);
  format!("{value:0width$}", width = width)
}

fn is_title_digit(c: char) -> bool {
  c.is_ascii_digit() || ('०'..='९').contains(&c) || ('೦'..='೯').contains(&c)
}

fn leading_digits(s: &str) -> &str {
  let mut end = 0;
  for (i, c) in s.char_indices() {
    if is_title_digit(c) {
      end = i + c.len_utf8();
    } else {
      break;
    }
  }
  &s[..end]
}

fn strip_leading_digits(s: &str) -> String {
  s[leading_digits(s).len()..].to_string()
}

/// Content transform behind `create_sections_from_terminal_digits`.
pub fn create_sections_from_terminal_digits_content(
  content: &str,
  digit_pattern: &str,
  section_mark: &str,
) -> Result<String> {
  let pattern = format!(r"\n[\s\S]+?{digit_pattern} *\n");
  let re = FancyRegex::new(&pattern)?;
  let mut out = String::new();
  let mut last = 0usize;
  for m in re.find_iter(content) {
    let m = m?;
    let caps = re.captures_from_pos(content, m.start())?.unwrap();
    let g1 = caps.get(1).map(|g| g.as_str()).unwrap_or("");
    out.push_str(&content[last..m.start()]);
    out.push_str(&format!(
      "\n{section_mark} {g1}\n{}\n\n",
      content[m.start()..m.end()].trim()
    ));
    last = m.end();
  }
  out.push_str(&content[last..]);
  Ok(out)
}

/// First integer in a section title, or 999999.
pub fn section_hash_by_index(title: &str) -> i64 {
  match Regex::new(r"\d+").unwrap().find(title) {
    Some(m) => m.as_str().parse().unwrap_or(999999),
    None => 999999,
  }
}

/// Port of `headings_to_bold`.
pub fn headings_to_bold(content: &str, suffix: &str) -> String {
  let re = Regex::new(r"(?m)^(#+) +(.+?)[ ]*$").unwrap();
  re.replace_all(content, |caps: &regex::Captures<'_>| {
    let mut text = caps.get(2).unwrap().as_str().trim().to_string();
    if !suffix.is_empty() {
      text = text.trim_end_matches(['॥', ' ']).to_string();
    }
    if text.starts_with("**") && text.ends_with("**") && text.len() > 4 {
      text = text[2..text.len() - 2].trim().to_string();
    }
    format!("**{text}{suffix}**")
  })
  .into_owned()
}

/// Port of `fix_headers`. `h1_level` is the string form ("b[]" or an int).
pub fn fix_headers(content: &str, h1_level: &str) -> Result<String> {
  if h1_level == "b[]" {
    let re = FancyRegex::new(r"(?<=\n|^)#+ ([^\n]+?) *(?=\n|$)").unwrap();
    return Ok(re.replace_all(content, "**$1**").into_owned());
  }
  let int_level: i64 = h1_level
    .trim()
    .parse()
    .map_err(|_| crate::MdError::msg(format!("invalid literal for int(): {h1_level:?}")))?;
  let int_level = int_level.clamp(1, 6);
  let mut out = content.to_string();
  if int_level > 1 {
    let hashes = "#".repeat(int_level as usize);
    out = FancyRegex::new(r"(?<=\n|^)#")
      .unwrap()
      .replace_all(&out, hashes.as_str())
      .into_owned();
  }
  out = FancyRegex::new(r"(?<=\n|^)#######+")
    .unwrap()
    .replace_all(&out, "######")
    .into_owned();
  Ok(out)
}

// ---------- outline blocks / audit / apply_heading_outline ----------

#[derive(Debug, Clone, PartialEq)]
pub struct OutlineItem {
  pub block_idx: usize,
  pub p_idx: i64,
  pub is_heading: bool,
  pub level: usize,
  pub text: String,
}

fn split_blocks_and_footnotes(text: &str) -> (Vec<OutlineItem>, Vec<String>) {
  let blocks: Vec<String> = if text.trim().is_empty() {
    Vec::new()
  } else {
    Regex::new(r"\n{2,}")
      .unwrap()
      .split(text.trim())
      .map(|s| s.to_string())
      .collect()
  };
  let mut items = Vec::new();
  let mut fn_defs: Vec<String> = Vec::new();
  let mut in_fn_def = false;
  let mut p_idx: i64 = 0;
  for (b_idx, blk) in blocks.iter().enumerate() {
    let stripped = blk.trim();
    if Regex::new(r"^\[\^[^\]\n]+\]:").unwrap().is_match(stripped) {
      in_fn_def = true;
      fn_defs.push(blk.trim_end().to_string());
      continue;
    }
    if in_fn_def && (blk.starts_with("    ") || blk.starts_with('\t')) {
      if let Some(last) = fn_defs.last_mut() {
        *last = format!("{last}\n\n{}", blk.trim_end());
      }
      continue;
    }
    in_fn_def = false;
    let hm = Regex::new(r"^(#{1,6})\s+").unwrap().captures(stripped);
    let is_h = hm.as_ref().map(|c| !stripped.contains('\n')).unwrap_or(false);
    let level = if is_h { hm.unwrap().get(1).unwrap().as_str().len() } else { 0 };
    items.push(OutlineItem {
      block_idx: b_idx,
      p_idx: if is_h { -1 } else { p_idx },
      is_heading: is_h,
      level,
      text: stripped.to_string(),
    });
    if !is_h {
      p_idx += 1;
    }
  }
  (items, fn_defs)
}

/// Port of `parse_outline_blocks`.
pub fn parse_outline_blocks(text: &str) -> Vec<OutlineItem> {
  split_blocks_and_footnotes(text).0
}

/// Port of `prose_tokens_without_headings`.
pub fn prose_tokens_without_headings(text: &str) -> Vec<String> {
  parse_outline_blocks(text)
    .iter()
    .filter(|b| !b.is_heading)
    .flat_map(|b| b.text.split_whitespace().map(|s| s.to_string()))
    .collect()
}

/// Port of `audit_headings`.
pub fn audit_headings(text: &str) -> Vec<String> {
  let mut issues = Vec::new();
  let mut in_fence = false;
  let mut prev_nonempty = String::new();
  let heading_re = Regex::new(r"^#{1,6}\s+").unwrap();
  for (idx, raw_line) in text.lines().enumerate() {
    let line_no = idx + 1;
    let s = raw_line.trim().to_string();
    if s.starts_with("```") {
      in_fence = !in_fence;
      prev_nonempty = s;
      continue;
    }
    if !in_fence && heading_re.is_match(&s) && !prev_nonempty.is_empty() && !heading_re.is_match(&prev_nonempty) {
      issues.push(format!(
        "UNSPACED_HEADING at L{line_no}: {} after {}",
        py_repr_str(&s),
        py_repr_str(&prev_nonempty.chars().take(40).collect::<String>())
      ));
    }
    prev_nonempty = s;
  }
  let blocks: Vec<String> = if text.trim().is_empty() {
    Vec::new()
  } else {
    Regex::new(r"\n{2,}").unwrap().split(text.trim()).map(|s| s.to_string()).collect()
  };
  let mut prev_level = 0usize;
  let heading_cap_re = Regex::new(r"^(#{1,6})\s+").unwrap();
  for (idx, blk) in blocks.iter().enumerate() {
    let s = blk.trim();
    if !s.starts_with('#') {
      continue;
    }
    let hm = heading_cap_re.captures(s);
    let Some(hm) = hm else { continue };
    if s.contains('\n') {
      continue;
    }
    let lvl = hm.get(1).unwrap().as_str().len();
    if prev_level > 0 && lvl > prev_level + 1 {
      issues.push(format!("LEVEL_JUMP: H{prev_level} -> H{lvl} at {}", py_repr_str(s)));
    }
    prev_level = lvl;
    if idx + 1 >= blocks.len() {
      continue;
    }
    let nxt = blocks[idx + 1].trim();
    if heading_re.is_match(nxt) {
      continue;
    }
    if let Some(m) = Regex::new(r"^\[\^([^\]\n]+)\]:").unwrap().captures(nxt) {
      let id = m.get(1).unwrap().as_str();
      if !s.contains(&format!("[^{id}]")) {
        issues.push(format!(
          "HEADING_BEFORE_FOOTNOTE_DEF: {} -> {}",
          py_repr_str(s),
          py_repr_str(&nxt.chars().take(50).collect::<String>())
        ));
      }
    } else if Regex::new(r"^[a-zāīūṛṝḷḹēōṁḥṅñṭḍṇśṣ]").unwrap().is_match(nxt) {
      issues.push(format!(
        "HEADING_BEFORE_LOWERCASE: {} -> {}",
        py_repr_str(s),
        py_repr_str(&nxt.chars().take(50).collect::<String>())
      ));
    } else if nxt.to_lowercase().starts_with("[first published:") {
      issues.push(format!(
        "HEADING_BEFORE_ATTRIBUTION: {} -> {}",
        py_repr_str(s),
        py_repr_str(&nxt.chars().take(50).collect::<String>())
      ));
    }
  }
  issues
}

#[derive(Debug, Clone)]
pub struct HeadingSpec {
  pub para_idx: i64,
  pub level: i64,
  pub title: String,
  pub split_before: String,
  /// Python repr of the original dict, for error messages.
  pub repr: String,
}

fn emit_paragraph_with_headings(
  blk_text: &str,
  p_idx: i64,
  p_headings: &[HeadingSpec],
  mut cur_level: i64,
  allowed_levels: &[i64],
  errors: &mut Vec<String>,
) -> (Vec<String>, i64) {
  let mut out: Vec<String> = Vec::new();
  let mut non_splits: Vec<&HeadingSpec> = p_headings
    .iter()
    .filter(|h| h.split_before.trim().is_empty())
    .collect();
  non_splits.sort_by_key(|h| h.level);
  let splits: Vec<&HeadingSpec> = p_headings.iter().filter(|h| !h.split_before.trim().is_empty()).collect();
  for i in 1..non_splits.len() {
    if non_splits[i].level != non_splits[i - 1].level + 1 {
      let specs: Vec<String> = non_splits.iter().map(|h| h.repr.clone()).collect();
      errors.push(format!("BAD_STACK_ORDER at p{p_idx}: [{}]", specs.join(", ")));
    }
  }
  for h in &non_splits {
    let lvl = h.level;
    let title = h.title.trim();
    if !allowed_levels.contains(&lvl) {
      errors.push(format!("BAD_LEVEL at p{p_idx}: {}", h.repr));
    }
    if blk_text.contains("[First published:") {
      errors.push(format!("HEADING_ON_ATTRIBUTION at p{p_idx}: {}", py_repr_str(title)));
    }
    if cur_level > 0 && lvl > cur_level + 1 {
      errors.push(format!("LEVEL_JUMP at p{p_idx}: H{cur_level} -> H{lvl} ({})", py_repr_str(title)));
    }
    cur_level = lvl;
    out.push(format!("{} {title}", "#".repeat(lvl as usize)));
  }
  if splits.is_empty() {
    out.push(blk_text.to_string());
    return (out, cur_level);
  }
  let mut positioned: Vec<(usize, &HeadingSpec)> = Vec::new();
  for h in &splits {
    let sb = h.split_before.trim();
    let cnt = blk_text.matches(sb).count();
    if cnt != 1 {
      errors.push(format!("SPLIT_NOT_UNIQUE (cnt={cnt}) at p{p_idx}: {}", py_repr_str(sb)));
      continue;
    }
    let pos = blk_text.find(sb).unwrap();
    if pos == 0 {
      errors.push(format!("SPLIT_AT_ZERO at p{p_idx}: {}", py_repr_str(sb)));
    }
    positioned.push((pos, h));
  }
  positioned.sort_by_key(|(pos, _)| *pos);
  let mut last = 0usize;
  for (pos, h) in positioned {
    let head = blk_text[last..pos].trim();
    if !head.is_empty() {
      out.push(head.to_string());
    }
    let lvl = h.level;
    let title = h.title.trim();
    if !allowed_levels.contains(&lvl) {
      errors.push(format!("BAD_LEVEL at split p{p_idx}: {}", h.repr));
    }
    if cur_level > 0 && lvl > cur_level + 1 {
      errors.push(format!("LEVEL_JUMP at split p{p_idx}: H{cur_level} -> H{lvl} ({})", py_repr_str(title)));
    }
    cur_level = lvl;
    out.push(format!("{} {title}", "#".repeat(lvl as usize)));
    last = pos;
  }
  let tail = blk_text[last..].trim();
  if !tail.is_empty() {
    out.push(tail.to_string());
  }
  (out, cur_level)
}

/// Port of `apply_heading_outline`. `define_footnotes` is injected by the
/// caller (the footnote helper core fn) to avoid a module cycle at the
/// type level; the PyO3 layer passes the real implementation.
pub fn apply_heading_outline_with(
  text: &str,
  headings: &[HeadingSpec],
  allowed_levels: &[i64],
  place_footnotes: bool,
  preserve_footnote_ids: bool,
  define_footnotes: &dyn Fn(&str, bool) -> std::result::Result<String, crate::MdError>,
) -> Result<(String, Vec<String>)> {
  let (items, fn_defs) = split_blocks_and_footnotes(text);
  let prose_count = items.iter().filter(|it| !it.is_heading).count() as i64;
  let mut errors: Vec<String> = Vec::new();
  let mut by_para: HashMap<i64, Vec<HeadingSpec>> = HashMap::new();
  for h in headings {
    if !(0 <= h.para_idx && h.para_idx < prose_count) {
      errors.push(format!("BAD_PARA_IDX: {}", h.repr));
      continue;
    }
    by_para.entry(h.para_idx).or_default().push(h.clone());
  }
  let mut out_blocks: Vec<String> = Vec::new();
  let mut cur_level: i64 = if items.iter().any(|it| it.is_heading) { 0 } else { 1 };
  for it in &items {
    if it.is_heading {
      let lvl = it.level as i64;
      if cur_level > 0 && lvl > cur_level + 1 {
        errors.push(format!("EXISTING_LEVEL_JUMP: H{cur_level} -> H{lvl} at {}", py_repr_str(&it.text)));
      }
      cur_level = lvl;
      out_blocks.push(it.text.clone());
      continue;
    }
    let p_idx = it.p_idx;
    let empty: Vec<HeadingSpec> = Vec::new();
    let hs = by_para.get(&p_idx).unwrap_or(&empty);
    if hs.is_empty() {
      out_blocks.push(it.text.clone());
      continue;
    }
    let (emitted, new_level) = emit_paragraph_with_headings(
      &it.text,
      p_idx,
      hs,
      if cur_level == 0 { 1 } else { cur_level },
      allowed_levels,
      &mut errors,
    );
    cur_level = new_level;
    out_blocks.extend(emitted);
  }
  let mut assembled = out_blocks.join("\n\n");
  if !fn_defs.is_empty() {
    assembled = format!("{assembled}\n\n{}", fn_defs.join("\n\n"));
  }
  if place_footnotes {
    assembled = define_footnotes(&assembled, preserve_footnote_ids)?;
  }
  let result = format!("{}\n", assembled.trim());
  let orig_tokens = prose_tokens_without_headings(text);
  let new_tokens = prose_tokens_without_headings(&result);
  if orig_tokens != new_tokens {
    errors.push(format!(
      "PROSE_PARITY_MISMATCH (orig={}, new={})",
      orig_tokens.len(),
      new_tokens.len()
    ));
  }
  errors.extend(audit_headings(&result));
  Ok((result, errors))
}

// ---------- raw sections / heading spans ----------

#[derive(Debug, Clone, PartialEq)]
pub struct HeadingMatch {
  pub level: usize,
  pub title: String,
  pub line: String,
  pub start: usize,
  pub end: usize,
}

impl HeadingMatch {
  pub fn normalized_title(&self) -> String {
    Regex::new(r"\s+").unwrap().replace_all(&self.title, " ").trim().to_string()
  }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RawSection {
  pub level: usize,
  pub title: String,
  pub heading_line: String,
  pub start: usize,
  pub end: usize,
  pub raw: String,
}

impl RawSection {
  pub fn body(&self) -> String {
    if self.level == 0 {
      return self.raw.clone();
    }
    match self.raw.find('\n') {
      None => String::new(),
      Some(nl) => self.raw[nl + 1..].to_string(),
    }
  }
  pub fn normalized_title(&self) -> String {
    Regex::new(r"\s+").unwrap().replace_all(&self.title, " ").trim().to_string()
  }
  pub fn subsections(
    &self,
    level: Option<usize>,
    exact_level: bool,
    min_level: Option<usize>,
    max_level: Option<usize>,
    skip_details: bool,
    skip_js_includes: bool,
  ) -> Result<(String, Vec<RawSection>)> {
    // Python subsections() always forces skip_frontmatter=False.
    let sub_level = level.unwrap_or(if self.level > 0 { self.level + 1 } else { 2 });
    split_preamble_and_raw_sections(
      &self.body(),
      sub_level,
      min_level,
      max_level,
      exact_level,
      skip_details,
      skip_js_includes,
      false,
    )
  }
}

fn frontmatter_end_offset(content: &str) -> usize {
  // Char offset (as in Python); caller converts to bytes.
  let toml_re = Regex::new(r"\A\+\+\+\r?\n[\s\S]*?\r?\n\+\+\+[ \t]*(?:\r?\n|\z)").unwrap();
  if let Some(m) = toml_re.find(content) {
    return content[..m.end()].chars().count();
  }
  let yaml_re = Regex::new(r"\A---\r?\n[\s\S]*?\r?\n---[ \t]*(?:\r?\n|\z)").unwrap();
  if let Some(m) = yaml_re.find(content) {
    return content[..m.end()].chars().count();
  }
  0
}

fn fenced_code_re() -> FancyRegex {
  FancyRegex::new(r"(?ms)^[ \t]*(?P<fence>```|~~~)[^\n]*\r?\n.*?^[ \t]*(?P=fence)[ \t]*$").unwrap()
}

/// Find ATX headings with char spans.
#[allow(clippy::too_many_arguments)]
pub fn find_headings(
  content: &str,
  min_level: usize,
  max_level: usize,
  allow_leading_whitespace: bool,
  skip_details: bool,
  skip_js_includes: bool,
  skip_frontmatter: bool,
  skip_fenced_code: bool,
) -> Result<Vec<HeadingMatch>> {
  if content.is_empty() || !content.contains('#') {
    return Ok(Vec::new());
  }
  let map = CharMap::new(content);
  let start_pos_c = if skip_frontmatter { frontmatter_end_offset(content) } else { 0 };
  let start_pos_b = map.byte_index(start_pos_c);
  // Protected spans in bytes.
  let mut protected_b: Vec<(usize, usize)> = Vec::new();
  if skip_details || skip_js_includes {
    for (s, e) in common::get_disjoint_protected_spans(content, skip_details, skip_js_includes) {
      protected_b.push((map.byte_index(s), map.byte_index(e)));
    }
  }
  if skip_fenced_code && (content.contains("```") || content.contains("~~~")) {
    let re = fenced_code_re();
    let mut pos = start_pos_b;
    while let Some(m) = re.find_from_pos(content, pos)? {
      protected_b.push((m.start(), m.end()));
      pos = m.end();
      if pos >= content.len() {
        break;
      }
    }
  }
  if protected_b.len() > 1 {
    protected_b.sort();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (s, e) in protected_b {
      if let Some(last) = merged.last_mut() {
        if s <= last.1 {
          last.1 = last.1.max(e);
          continue;
        }
      }
      merged.push((s, e));
    }
    protected_b = merged;
  }
  let pat_str = if allow_leading_whitespace {
    r"(?m)^[ \t]*(?P<hashes>#{1,6})[ \t]+(?P<title>[^\r\n]*?)[ \t]*$"
  } else {
    r"(?m)^(?P<hashes>#{1,6})[ \t]+(?P<title>[^\r\n]*?)[ \t]*$"
  };
  let pat = FancyRegex::new(pat_str)?;
  let mut matches_out = Vec::new();
  let mut p_idx = 0usize;
  let mut pos = start_pos_b;
  while pos < content.len() {
    let Some(m) = pat.find_from_pos(content, pos)? else { break };
    let mpos = m.start();
    while p_idx < protected_b.len() && protected_b[p_idx].1 <= mpos {
      p_idx += 1;
    }
    if p_idx < protected_b.len() && protected_b[p_idx].0 <= mpos && mpos < protected_b[p_idx].1 {
      pos = m.end().max(mpos + 1);
      continue;
    }
    let caps = pat.captures_from_pos(content, mpos)?.unwrap();
    let lvl = caps.get(1).unwrap().as_str().len();
    if (min_level..=max_level).contains(&lvl) {
      matches_out.push(HeadingMatch {
        level: lvl,
        title: caps.get(2).unwrap().as_str().trim().to_string(),
        line: m.as_str().to_string(),
        start: map.char_index(m.start()),
        end: map.char_index(m.end()),
      });
    }
    pos = m.end();
    if pos == mpos {
      pos += 1;
    }
  }
  Ok(matches_out)
}

/// Split into raw sections at the given heading level(s) (char spans).
#[allow(clippy::too_many_arguments)]
pub fn split_raw_sections(
  content: &str,
  level: usize,
  min_level: Option<usize>,
  max_level: Option<usize>,
  exact_level: bool,
  skip_details: bool,
  skip_js_includes: bool,
  skip_frontmatter: bool,
  include_empty_preamble: bool,
) -> Result<Vec<RawSection>> {
  let map = CharMap::new(content);
  let min_lvl = if min_level.is_none() && exact_level {
    level
  } else {
    min_level.unwrap_or(1)
  };
  let max_lvl = max_level.unwrap_or(level);
  let headings = find_headings(
    content,
    min_lvl,
    max_lvl,
    false,
    skip_details,
    skip_js_includes,
    skip_frontmatter,
    true,
  )?;
  if headings.is_empty() {
    if content.is_empty() && !include_empty_preamble {
      return Ok(Vec::new());
    }
    return Ok(vec![RawSection {
      level: 0,
      title: String::new(),
      heading_line: String::new(),
      start: 0,
      end: map.char_len(),
      raw: content.to_string(),
    }]);
  }
  let mut sections = Vec::new();
  let first_start = headings[0].start;
  if first_start > 0 || include_empty_preamble {
    sections.push(RawSection {
      level: 0,
      title: String::new(),
      heading_line: String::new(),
      start: 0,
      end: first_start,
      raw: content[..map.byte_index(first_start)].to_string(),
    });
  }
  for (idx, h) in headings.iter().enumerate() {
    let sec_end_c = if idx + 1 < headings.len() { headings[idx + 1].start } else { map.char_len() };
    sections.push(RawSection {
      level: h.level,
      title: h.title.clone(),
      heading_line: h.line.clone(),
      start: h.start,
      end: sec_end_c,
      raw: content[map.byte_index(h.start)..map.byte_index(sec_end_c)].to_string(),
    });
  }
  Ok(sections)
}

/// `(preamble, sections)` split (char spans).
#[allow(clippy::too_many_arguments)]
pub fn split_preamble_and_raw_sections(
  content: &str,
  level: usize,
  min_level: Option<usize>,
  max_level: Option<usize>,
  exact_level: bool,
  skip_details: bool,
  skip_js_includes: bool,
  skip_frontmatter: bool,
) -> Result<(String, Vec<RawSection>)> {
  let secs = split_raw_sections(
    content,
    level,
    min_level,
    max_level,
    exact_level,
    skip_details,
    skip_js_includes,
    skip_frontmatter,
    true,
  )?;
  if secs.is_empty() {
    return Ok((String::new(), Vec::new()));
  }
  Ok((secs[0].raw.clone(), secs[1..].to_vec()))
}

/// Remove matching heading lines (or only their `#+ ` prefixes).
#[allow(clippy::too_many_arguments)]
pub fn strip_headings(
  content: &str,
  min_level: usize,
  max_level: usize,
  title_pattern: Option<&str>,
  allow_leading_whitespace: bool,
  skip_details: bool,
  skip_js_includes: bool,
  skip_frontmatter: bool,
  remove_prefix_only: bool,
) -> Result<String> {
  if content.is_empty() || !content.contains('#') {
    return Ok(content.to_string());
  }
  let title_rx = match title_pattern {
    Some(p) => Some(FancyRegex::new(p)?),
    None => None,
  };
  let mut headings = find_headings(
    content,
    min_level,
    max_level,
    allow_leading_whitespace,
    skip_details,
    skip_js_includes,
    skip_frontmatter,
    true,
  )?;
  if let Some(re) = &title_rx {
    headings.retain(|h| re.find(&h.title).ok().flatten().is_some());
  }
  if headings.is_empty() {
    return Ok(content.to_string());
  }
  let map = CharMap::new(content);
  let mut out_chars: Vec<char> = content.chars().collect();
  // Work right-to-left on a char vec so earlier spans stay valid.
  for h in headings.iter().rev() {
    if remove_prefix_only {
      // out.find("#", h.start, h.end) then consume #'s and following [ \t]
      let mut prefix_end = h.start;
      while prefix_end < h.end && out_chars[prefix_end] != '#' {
        prefix_end += 1;
      }
      while prefix_end < h.end && out_chars[prefix_end] == '#' {
        prefix_end += 1;
      }
      while prefix_end < h.end && matches!(out_chars[prefix_end], ' ' | '\t') {
        prefix_end += 1;
      }
      out_chars.drain(h.start..prefix_end);
    } else {
      let (mut s, mut e) = (h.start, h.end);
      if e + 1 < out_chars.len() && out_chars[e] == '\r' && out_chars[e + 1] == '\n' {
        e += 2;
      } else if e < out_chars.len() && out_chars[e] == '\n' {
        e += 1;
      } else if s > 0 && out_chars[s - 1] == '\n' {
        s -= 1;
      }
      out_chars.drain(s..e);
    }
    let _ = &map;
  }
  Ok(out_chars.into_iter().collect())
}

/// Convert standalone bold heading lines into ATX headings.
pub fn bold_to_headings(content: &str, level: usize, strip_parens: bool) -> Result<String> {
  let clamped = level.clamp(1, 6);
  let prefix = "#".repeat(clamped);
  if strip_parens {
    let re = Regex::new(r"(?m)^\*\*\((.+?)\)\*\*$").unwrap();
    Ok(re.replace_all(content, format!("{prefix} $1").as_str()).into_owned())
  } else {
    let re = Regex::new(r"(?m)^\*\*(.+?)\*\*$").unwrap();
    Ok(re.replace_all(content, format!("{prefix} $1").as_str()).into_owned())
  }
}

/// Shift ATX heading levels by `delta`, clamped to [1, 6].
#[allow(clippy::too_many_arguments)]
pub fn shift_heading_levels(
  content: &str,
  delta: i64,
  min_level: usize,
  max_level: usize,
  skip_frontmatter: bool,
  skip_fenced_code: bool,
  skip_details: bool,
  skip_js_includes: bool,
) -> Result<String> {
  if content.is_empty() || !content.contains('#') || delta == 0 {
    return Ok(content.to_string());
  }
  let headings = find_headings(
    content,
    min_level,
    max_level,
    false,
    skip_details,
    skip_js_includes,
    skip_frontmatter,
    skip_fenced_code,
  )?;
  if headings.is_empty() {
    return Ok(content.to_string());
  }
  let mut out_chars: Vec<char> = content.chars().collect();
  for h in headings.iter().rev() {
    let new_lvl = ((h.level as i64) + delta).clamp(1, 6) as usize;
    let replacement: Vec<char> = "#".repeat(new_lvl).chars().collect();
    let tail: Vec<char> = out_chars.drain(h.start + h.level..).collect();
    out_chars.truncate(h.start);
    out_chars.extend(replacement);
    out_chars.extend(tail);
  }
  Ok(out_chars.into_iter().collect())
}

/// Parse a Markdown bullet list into item strings.
pub fn parse_bullet_list(text: &str) -> Vec<String> {
  let normalized = text.replace("\r\n", "\n");
  let mut items: Vec<String> = Vec::new();
  let re = Regex::new(r"^[-*]\s+(.*)$").unwrap();
  for line in normalized.lines() {
    let stripped = line.trim();
    if stripped.is_empty() {
      continue;
    }
    if let Some(caps) = re.captures(stripped) {
      items.push(caps.get(1).unwrap().as_str().trim().to_string());
    } else if let Some(last) = items.last_mut() {
      *last = format!("{last}\n{stripped}");
    } else {
      items.push(stripped.to_string());
    }
  }
  items
}

/// Format items as a bullet list (skipping empties).
pub fn format_bullet_list(items: &[String], marker: &str) -> String {
  items
    .iter()
    .filter(|i| !i.trim().is_empty())
    .map(|i| format!("{} {}", marker, i.trim()))
    .collect::<Vec<_>>()
    .join("\n")
}

/// Format an ATX heading section.
pub fn format_section(title: &str, body: &str, level: usize) -> String {
  let hashes = "#".repeat(level.clamp(1, 6));
  let clean_body = body.trim_matches('\n');
  if clean_body.is_empty() {
    format!("{hashes} {}", title.trim())
  } else {
    format!("{hashes} {}\n{}", title.trim(), clean_body)
  }
}

/// Replace standalone `-+` lines (`-`, `--`, `---`, `----`, ...) outside YAML
/// frontmatter and fenced code blocks with `_____` so they are never parsed as
/// Setext H2 faux headings or noisy horizontal rules.
pub fn replace_standalone_dash_lines_with_underscores(text: &str) -> String {
  static STANDALONE_DASH_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
  let dash_re = STANDALONE_DASH_RE.get_or_init(|| Regex::new(r"^[ \t]*-+[ \t]*$").unwrap());
  let lines: Vec<&str> = text.split('\n').collect();
  let mut out: Vec<String> = Vec::with_capacity(lines.len());
  let mut in_yaml_fm = false;
  let mut in_fence: Option<char> = None;

  for (i, raw_line) in lines.iter().enumerate() {
    let has_cr = raw_line.ends_with('\r');
    let line = if has_cr { &raw_line[..raw_line.len() - 1] } else { *raw_line };
    let trimmed = line.trim();

    if i == 0 && trimmed == "---" {
      in_yaml_fm = true;
      out.push((*raw_line).to_string());
      continue;
    }
    if in_yaml_fm {
      if trimmed == "---" {
        in_yaml_fm = false;
      }
      out.push((*raw_line).to_string());
      continue;
    }
    if let Some(fence_ch) = in_fence {
      if (fence_ch == '`' && trimmed.starts_with("```"))
        || (fence_ch == '~' && trimmed.starts_with("~~~"))
      {
        in_fence = None;
      }
      out.push((*raw_line).to_string());
      continue;
    }
    if trimmed.starts_with("```") {
      in_fence = Some('`');
      out.push((*raw_line).to_string());
      continue;
    }
    if trimmed.starts_with("~~~") {
      in_fence = Some('~');
      out.push((*raw_line).to_string());
      continue;
    }
    if dash_re.is_match(line) {
      out.push(if has_cr { "_____\r".to_string() } else { "_____".to_string() });
    } else {
      out.push((*raw_line).to_string());
    }
  }
  out.join("\n")
}

#[cfg(test)]
mod tests {
  use super::replace_standalone_dash_lines_with_underscores;

  #[test]
  fn test_replace_standalone_dash_lines_with_underscores() {
    let input = "---\ntitle: Foo\n---\nhello\n---\nworld\n-\n----  \n- bullet\n| --- |\n```\n---\n```\n";
    let expected = "---\ntitle: Foo\n---\nhello\n_____\nworld\n_____\n_____\n- bullet\n| --- |\n```\n---\n```\n";
    assert_eq!(replace_standalone_dash_lines_with_underscores(input), expected);
  }
}

#[allow(dead_code)]
fn _text_utils_ref() -> &'static str {
  let _ = text_utils::word_count("");
  ""
}
