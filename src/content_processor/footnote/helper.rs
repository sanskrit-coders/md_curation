//! Port of `md_curation.content_processor.footnote.helper`.

use std::collections::HashSet;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::error::Result;

pub const REF_PATTERN: &str = r"\[\^([^\]\n]+?) *\]";

/// One definition block (groups: 1=ref `[^id]`, 2=id, 3=content).
pub const DEFINITION_PATTERN: &str = concat!(
  r"(?m)^(?P<ref>\[\^(?P<id>[^\]\n]+?) *\]):",
  r"(?P<content>[^\n]*",
  r"(?:\n(?![ \t]*\n)(?!\[\^)(?!#)(?!<)[^\n]*)*",
  r"(?:(?:\n[ \t]*)+\n(?: {3,}|\t)[^\n]*",
  r"(?:\n(?![ \t]*\n)(?!\[\^)(?!#)(?!<)[^\n]*)*)*)"
);

#[derive(Debug, Clone, PartialEq)]
pub struct Footnote {
  pub id_str: String,
  pub content: String,
}

impl Footnote {
  pub fn new(id_str: impl Into<String>, content: &str) -> Self {
    Self { id_str: id_str.into(), content: content.trim().to_string() }
  }
  pub fn get_reference(&self) -> String {
    format!("[^{}]", self.id_str)
  }
  pub fn to_single_line_definition(&self) -> String {
    format!("\n{}: {}\n", self.get_reference(), self.content)
  }
  pub fn to_multi_line_definition(&self) -> String {
    let content = self.content.trim();
    let indented = content
      .lines()
      .map(|l| format!("    {l}"))
      .collect::<Vec<_>>()
      .join("\n");
    format!("\n{}:\n\n{indented}\n\n", self.get_reference())
  }
  pub fn to_definition(&self) -> String {
    if self.content.contains('\n') {
      self.to_multi_line_definition()
    } else {
      self.to_single_line_definition()
    }
  }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DefinitionMatch {
  pub full: String,
  /// group(1): the `[^id]` reference text.
  pub reference: String,
  /// group(2): the id.
  pub id: String,
  /// group(3): content.
  pub content: String,
  pub start: usize,
  pub end: usize,
}

fn definition_re() -> FancyRegex {
  FancyRegex::new(DEFINITION_PATTERN).unwrap()
}

/// Find all definition matches (deduped by full text, order preserved).
pub fn find_definitions(content: &str) -> Result<Vec<DefinitionMatch>> {
  let re = definition_re();
  let mut seen: HashSet<String> = HashSet::new();
  let mut defs = Vec::new();
  let mut pos = 0usize;
  while pos < content.len() {
    let Some(m) = re.find_from_pos(content, pos)? else { break };
    let caps = re.captures_from_pos(content, m.start())?.unwrap();
    let full = m.as_str().to_string();
    if seen.insert(full.clone()) {
      defs.push(DefinitionMatch {
        full,
        reference: caps.get(1).unwrap().as_str().to_string(),
        id: caps.get(2).unwrap().as_str().to_string(),
        content: caps.get(3).map(|g| g.as_str().to_string()).unwrap_or_default(),
        start: content[..m.start()].chars().count(),
        end: content[..m.end()].chars().count(),
      });
    }
    pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
  }
  Ok(defs)
}

/// Extract definitions: returns (content_without_defs, matches).
pub fn extract_definitions(content: &str) -> Result<(String, Vec<DefinitionMatch>)> {
  let defs = find_definitions(content)?;
  let stripped = definition_re().replace_all(content, "").into_owned();
  Ok((stripped, defs))
}

/// Insert each definition right after the paragraph referencing it.
pub fn insert_definitions_near_use(content: &str, definitions: &[DefinitionMatch]) -> Result<String> {
  let mut defs: Vec<&DefinitionMatch> = definitions.iter().collect();
  defs.reverse();
  let mut content = content.to_string();
  for definition in defs {
    let pattern = format!(r"({}[\s\S]*?\n)(\n|</details|#)", regex::escape(&definition.reference));
    let re = FancyRegex::new(&pattern)?;
    let old_content = content.clone();
    if let Some(m) = re.find(&content)? {
      let caps = re.captures_from_pos(&content, m.start())?.unwrap();
      let g1 = caps.get(1).unwrap().as_str();
      let g2 = caps.get(2).unwrap().as_str();
      let after_sep = if g2 == "#" { "\n\n" } else { "\n" };
      let replacement = format!("{g1}\n{}{after_sep}{g2}", definition.full);
      // Count=1 with group1 being a prefix of the match: replace whole match.
      let mut new_content = String::with_capacity(content.len());
      new_content.push_str(&content[..m.start()]);
      new_content.push_str(&replacement);
      new_content.push_str(&content[m.end()..]);
      content = new_content;
    }
    if old_content == content {
      content = format!("{content}\n\n{}", definition.full);
    }
  }
  Ok(Regex::new("\n\n\n+").unwrap().replace_all(&content, "\n\n").into_owned())
}

/// Make ids unique per distinct definition text.
pub fn make_ids_unique_per_def(content: &str) -> Result<String> {
  let (mut content, definitions) = extract_definitions(content)?;
  let mut def_map: std::collections::HashMap<String, String> = std::collections::HashMap::new();
  // Insertion-ordered keys not needed (map lookup only).
  let mut filtered: Vec<DefinitionMatch> = Vec::new();
  for definition in definitions {
    let key = definition.content.trim().to_string();
    if let Some(existing_ref) = def_map.get(&key) {
      content = content.replace(&definition.reference, existing_ref);
    } else {
      def_map.insert(key, definition.reference.clone());
      filtered.push(definition);
    }
  }
  insert_definitions_near_use(&content, &filtered)
}

/// Move footnote definitions immediately below referencing paragraphs.
pub fn define_footnotes_near_use(content: &str, preserve_ids: bool) -> Result<String> {
  let wrapped = format!("\n{}\n\n", content.trim());
  let (content, definitions) = extract_definitions(&wrapped)?;
  let mut content = insert_definitions_near_use(&content, &definitions)?;
  if !preserve_ids {
    content = make_ids_unique_per_def(&content)?;
  }
  if let Some(rest) = content.strip_prefix('\n') {
    content = rest.to_string();
  }
  if content.ends_with("\n\n") {
    while content.ends_with('\n') {
      content.pop();
    }
  }
  Ok(content)
}

/// Replace `[^ref]` with `\footnote{content}`.
pub fn to_latex_footnotes(content: &str) -> Result<String> {
  let (mut content, definitions) = extract_definitions(content)?;
  for definition in &definitions {
    let replacement = format!("\\footnote{{{}}}", definition.content.trim());
    content = content.replace(&definition.reference, &replacement);
  }
  Ok(content)
}

/// `(\[\^[\d-]+?\])([^:\[\s]+)` -> `$2$1`.
pub fn fix_intra_word_footnotes(content: &str) -> String {
  Regex::new(r"(\[\^[\d-]+?\])([^:\[\s]+)")
    .unwrap()
    .replace_all(content, "$2$1")
    .into_owned()
}

/// Convert a Python `regex`-module replacement string (`\1`, `\g<name>`, `\\`)
/// to fancy-regex `$1` syntax.
pub fn convert_py_replacement(replacement: &str) -> String {
  let mut out = String::new();
  let mut chars = replacement.chars().peekable();
  while let Some(c) = chars.next() {
    if c != '\\' {
      out.push(c);
      continue;
    }
    match chars.next() {
      Some(d) if d.is_ascii_digit() && d != '0' => {
        out.push('$');
        out.push(d);
      }
      Some('n') => out.push('\n'),
      Some('t') => out.push('\t'),
      Some('r') => out.push('\r'),
      Some('g') => {
        // \g<name> or \g<number>
        if chars.next() == Some('<') {
          let mut name = String::new();
          for nc in chars.by_ref() {
            if nc == '>' {
              break;
            }
            name.push(nc);
          }
          out.push_str(&format!("${name}"));
        }
      }
      Some('\\') => out.push('\\'),
      Some(other) => {
        out.push('\\');
        out.push(other);
      }
      None => out.push('\\'),
    }
  }
  out
}

/// Port of `fix_plain_footnotes` with caller-supplied patterns.
pub fn fix_plain_footnotes(
  content: &str,
  def_pattern: Option<&str>,
  def_replacement_pattern: &str,
  ref_pattern: Option<&str>,
) -> Result<String> {
  let mut content = content.to_string();
  if let Some(pat) = def_pattern {
    let re = FancyRegex::new(pat)?;
    let repl = convert_py_replacement(def_replacement_pattern);
    content = re.replace_all(&content, repl.as_str()).into_owned();
  }
  if let Some(pat) = ref_pattern {
    let re = FancyRegex::new(pat)?;
    content = re.replace_all(&content, "[^$1]").into_owned();
  }
  Ok(content)
}

pub fn to_plain_footnotes(content: &str) -> String {
  let content = content.replace("[^", "[#");
  FancyRegex::new(r"(?<=\n)\[([^\]]+)\]:")
    .unwrap()
    .replace_all(&content, "- $1 : ")
    .into_owned()
}

/// HTML entity unescaping (subset of Python `html.unescape`: named basics
/// plus decimal/hex numeric references).
pub fn html_unescape(text: &str) -> String {
  fn named(name: &str) -> Option<&'static str> {
    Some(match name {
      "amp" => "&",
      "lt" => "<",
      "gt" => ">",
      "quot" => "\"",
      "apos" => "'",
      "nbsp" => "\u{a0}",
      "copy" => "©",
      "reg" => "®",
      "trade" => "™",
      "hellip" => "…",
      "mdash" => "—",
      "ndash" => "–",
      "lsquo" => "‘",
      "rsquo" => "’",
      "ldquo" => "“",
      "rdquo" => "”",
      _ => return None,
    })
  }
  let mut out = String::new();
  let mut rest = text;
  while let Some(pos) = rest.find('&') {
    out.push_str(&rest[..pos]);
    rest = &rest[pos..];
    let Some(semi) = rest.find(';') else {
      out.push_str(rest);
      rest = "";
      break;
    };
    let entity = &rest[1..semi];
    let replacement: Option<String> = if let Some(hex) = entity.strip_prefix("#x").or_else(|| entity.strip_prefix("#X")) {
      u32::from_str_radix(hex, 16).ok().and_then(char::from_u32).map(|c| c.to_string())
    } else if let Some(dec) = entity.strip_prefix('#') {
      dec.parse::<u32>().ok().and_then(char::from_u32).map(|c| c.to_string())
    } else {
      named(entity).map(|s| s.to_string())
    };
    match replacement {
      Some(r) => {
        out.push_str(&r);
        rest = &rest[semi + 1..];
      }
      None => {
        out.push('&');
        rest = &rest[1..];
      }
    }
  }
  out.push_str(rest);
  out
}

/// Port of `fix_sup_footnotes`.
pub fn fix_sup_footnotes(content: &str) -> String {
  let content = html_unescape(content);
  let content = Regex::new(r"(?i)<sup>\s*(\d+)\s*</sup>").unwrap().replace_all(&content, "[^$1]").into_owned();
  let content = Regex::new(r"(?is)<em[^>]*>(.*?)</em>").unwrap().replace_all(&content, "*$1*").into_owned();
  let lines: Vec<String> = content.lines().map(|s| s.to_string()).collect();
  let mut footnotes: Vec<String> = Vec::new();
  let mut body: Vec<String> = Vec::new();
  let mut i = 0usize;
  let start_re = Regex::new(r"^\s*>\s*(\d+)\s+(.*)$").unwrap();
  let next_re = Regex::new(r"^\s*>\s*\d+\s+").unwrap();
  let digits_re = Regex::new(r"\d+").unwrap();
  while i < lines.len() {
    let line = &lines[i];
    let Some(caps) = start_re.captures(line) else {
      body.push(line.clone());
      i += 1;
      continue;
    };
    let num = caps.get(1).unwrap().as_str().to_string();
    let mut fn_content: Vec<String> = vec![caps.get(2).unwrap().as_str().trim().to_string()];
    i += 1;
    while i < lines.len() {
      let nxt = &lines[i];
      if next_re.is_match(nxt) {
        break;
      }
      let trimmed = nxt.trim();
      if !trimmed.is_empty() && !(digits_re.is_match(trimmed) && {
        let m = digits_re.find(trimmed).unwrap();
        m.start() == 0 && m.end() == trimmed.len()
      }) {
        fn_content.push(trimmed.to_string());
      }
      i += 1;
    }
    footnotes.push(format!("[^{num}]: {}", fn_content.join(" ")));
  }
  let mut result = body.join("\n");
  result = Regex::new(r"\n\s*\d{1,4}\s*\n").unwrap().replace_all(&result, "\n").into_owned();
  if !footnotes.is_empty() {
    result.push_str(&format!("\n\n---\n\n{}", footnotes.join("\n\n")));
  }
  result
}

/// Max numeric footnote index in content (REF_PATTERN, digit ids).
pub fn get_max_index(content: &str) -> i64 {
  let mut max = 0i64;
  for caps in Regex::new(REF_PATTERN).unwrap().captures_iter(content) {
    let g1 = caps.get(1).unwrap().as_str();
    if let Some(n) = parse_unicode_int(g1) {
      max = max.max(n);
    }
  }
  max
}

fn parse_unicode_int(s: &str) -> Option<i64> {
  // Python int() accepts Unicode decimal digits (Devanagari, Kannada...).
  let mut value: i64 = 0;
  let mut any = false;
  for c in s.chars() {
    let d = if c.is_ascii_digit() {
      c as u32 - '0' as u32
    } else if ('०'..='९').contains(&c) {
      c as u32 - '०' as u32
    } else if ('೦'..='೯').contains(&c) {
      c as u32 - '೦' as u32
    } else {
      return None;
    };
    any = true;
    value = value * 10 + d as i64;
  }
  if any { Some(value) } else { None }
}

/// Convert `pattern`-matched inline comments to footnotes.
pub fn inline_comments_to_footnotes(content: &str, pattern: &str) -> Result<String> {
  let re = FancyRegex::new(pattern)?;
  let mut matches: Vec<(usize, usize, String)> = Vec::new(); // byte start, byte end, group1
  let mut pos = 0usize;
  while pos < content.len() {
    let Some(m) = re.find_from_pos(content, pos)? else { break };
    let caps = re.captures_from_pos(content, m.start())?.unwrap();
    let g1 = caps
      .get(1)
      .map(|g| g.as_str().to_string())
      .ok_or_else(|| crate::MdError::msg("inline comment match without group(1)"))?;
    matches.push((m.start(), m.end(), g1));
    pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
  }
  if matches.is_empty() {
    return Ok(content.to_string());
  }
  let max_index = get_max_index(content);
  let mut result = String::new();
  let mut last = 0usize;
  let mut footnotes: Vec<Footnote> = Vec::new();
  for (idx, (s, e, g1)) in matches.iter().enumerate() {
    let footnote = Footnote::new(format!("{}", max_index + idx as i64 + 1), g1);
    result.push_str(&content[last..*s]);
    result.push_str(&footnote.get_reference());
    last = *e;
    footnotes.push(footnote);
  }
  result.push_str(&content[last..]);
  for footnote in &footnotes {
    result.push_str(&footnote.to_definition());
  }
  Ok(result)
}

pub fn comments_to_footnotes(content: &str) -> Result<String> {
  inline_comments_to_footnotes(content, r"\+\+\+\(([\s\S]+?)\)\+\+\+")
}

/// `split_clean_definition_group` with caller-supplied patterns.
pub fn split_clean_definition_group(
  content: &str,
  def_group_pattern: &str,
  def_pattern: &str,
  def_replacement_pattern: &str,
) -> Result<String> {
  let re = FancyRegex::new(def_group_pattern)?;
  let mut out = String::new();
  let mut last = 0usize;
  let mut pos = 0usize;
  while pos < content.len() {
    let Some(m) = re.find_from_pos(content, pos)? else { break };
    out.push_str(&content[last..m.start()]);
    let fixed = fix_plain_footnotes(m.as_str(), Some(def_pattern), def_replacement_pattern, None)?;
    out.push_str(&fixed);
    last = m.end();
    pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
  }
  out.push_str(&content[last..]);
  Ok(out)
}

pub fn fix_ambuda_footnote_definition_groups(content: &str) -> Result<String> {
  split_clean_definition_group(
    content,
    r"(?<=\n|^)\s*\[\^.+?(?=\n|$)",
    r"(\[\^.+?\])[\.\s:]*",
    "\\n\\n\\1: ",
  )
}

pub fn insert_page_breaks(content: &str) -> Result<String> {
  const GROUP_PATTERN: &str = r"\n(\[\^(.+?)\]:.+)\n*(\[\^(.+?)\]:.+|\n|  .+)*(?=\n*[^\[ ])";
  let re = FancyRegex::new(GROUP_PATTERN)?;
  let mut groups: Vec<String> = Vec::new();
  let mut pos = 0usize;
  while pos < content.len() {
    let Some(m) = re.find_from_pos(content, pos)? else { break };
    groups.push(m.as_str().to_string());
    pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
  }
  let mut content = content.to_string();
  for (index, group) in groups.iter().enumerate() {
    let replacement = format!("{group}\n\n<dg {}/>\n\n", index + 1);
    content = content.replace(group.as_str(), &replacement);
  }
  Ok(Regex::new("\n\n+").unwrap().replace_all(&content, "\n\n").into_owned())
}

pub fn add_page_id_to_ref_ids(content: &str, page_pattern: &str) -> Result<String> {
  let mut content = content.to_string();
  let collect_pages = |text: &str| -> Result<Vec<(String, String)>> {
    let re = FancyRegex::new(page_pattern)?;
    let mut pages = Vec::new();
    let mut pos = 0usize;
    while pos < text.len() {
      let Some(m) = re.find_from_pos(text, pos)? else { break };
      let caps = re.captures_from_pos(text, m.start())?.unwrap();
      let page_id = caps.get(1).map(|g| g.as_str().to_string()).unwrap_or_default();
      pages.push((page_id, m.as_str().to_string()));
      pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
    }
    Ok(pages)
  };
  let mut pages = collect_pages(&content)?;
  if pages.is_empty() {
    content = insert_page_breaks(&content)?;
    pages = collect_pages(&content)?;
  }
  let ref_re = Regex::new(REF_PATTERN).unwrap();
  for (page_id, page_text) in &pages {
    let fixed = ref_re.replace_all(page_text, |caps: &regex::Captures<'_>| {
      format!("[^{}_pg{page_id}]", caps.get(1).unwrap().as_str())
    }).into_owned();
    content = content.replace(page_text, &fixed);
  }
  Ok(content)
}

pub fn add_for_links(content: &str, prefix: &str) -> Result<String> {
  let re = Regex::new(r"\[([^\]]+)\]\(([^\)]+)\)").unwrap();
  let matches: Vec<(usize, usize, String)> = re
    .captures_iter(content)
    .map(|caps| {
      let m = caps.get(0).unwrap();
      (m.start(), m.end(), caps.get(2).unwrap().as_str().to_string())
    })
    .collect();
  let mut footnotes: Vec<Footnote> = Vec::new();
  let mut result = String::new();
  let mut last = 0usize;
  for (idx, (s, e, url)) in matches.iter().enumerate() {
    let footnote = Footnote::new(format!("{prefix}_{}", idx + 1), url);
    result.push_str(&content[last..*s]);
    result.push_str(&format!("{} {}", &content[*s..*e], footnote.get_reference()));
    last = *e;
    footnotes.push(footnote);
  }
  result.push_str(&content[last..]);
  for footnote in &footnotes {
    result.push_str(&footnote.to_definition());
  }
  Ok(result)
}

/// Port of `transform_footnote_marks` (callback over the id string).
pub fn transform_footnote_marks<F>(content: &str, transformer: &F) -> String
where
  F: Fn(&str) -> String,
{
  Regex::new(r"\[\^(.+?)\]")
    .unwrap()
    .replace_all(content, |caps: &regex::Captures<'_>| transformer(caps.get(1).unwrap().as_str()))
    .into_owned()
}

/// Port of `transform_definitions` (callback over each match's spans/text).
pub fn transform_definitions<F>(content: &str, transformer: &F) -> Result<String>
where
  F: Fn(&DefinitionMatch) -> String,
{
  let re = definition_re();
  let mut out = String::new();
  let mut last = 0usize;
  let mut pos = 0usize;
  while pos < content.len() {
    let Some(m) = re.find_from_pos(content, pos)? else { break };
    let caps = re.captures_from_pos(content, m.start())?.unwrap();
    let dm = DefinitionMatch {
      full: m.as_str().to_string(),
      reference: caps.get(1).unwrap().as_str().to_string(),
      id: caps.get(2).unwrap().as_str().to_string(),
      content: caps.get(3).map(|g| g.as_str().to_string()).unwrap_or_default(),
      start: content[..m.start()].chars().count(),
      end: content[..m.end()].chars().count(),
    };
    out.push_str(&content[last..m.start()]);
    out.push_str(&transformer(&dm));
    last = m.end();
    pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
  }
  out.push_str(&content[last..]);
  Ok(out)
}
