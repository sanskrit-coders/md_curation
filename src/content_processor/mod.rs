pub mod ambuda_helper;
pub mod commentary;
pub mod details;
pub mod embed_helper;
pub mod footnote;
pub mod include;
pub mod ocr_helper;
pub mod quote_helper;
pub mod section_helper;
pub mod space_helper;
pub mod stripper;
pub mod vp_helper;

use std::collections::HashMap;

use fancy_regex::Regex as FancyRegex;
use indexmap::IndexMap;
use regex::Regex;

use crate::brahmic;
use crate::content_processor::details::common;
use crate::error::Result;
use crate::transliteration;
use crate::utils::text_utils;

/// Port of `md_curation.content_processor.transliterate`.
pub fn transliterate(text: &str, source_script: &str, dest_script: &str) -> Result<String> {
  let source_lower = source_script.to_lowercase();
  if source_lower.starts_with("tamil") {
    if source_script == "tamil_subscripted" || source_lower == "tamil_sub" {
      // TamilScheme.transliterate_subscripted — approximated via vidyut-lipi
      // Tamil mapping (see crate::transliteration).
      return transliteration::transliterate(text, "tamil", dest_script);
    }
    if dest_script == "optitrans" {
      let deva = transliteration::transliterate(text, "tamil", "devanagari")?;
      return Ok(curation_utils::transliteration::devanagari_to_optitrans(&deva, false));
    }
    return transliteration::transliterate(text, "tamil", &dest_script.to_lowercase());
  }
  // Protect +++(...)+++ glosses and leading > blockquote markers.
  let text = FancyRegex::new(r"(?<=\+\+\+\()(.+?)(?=\)\+\+\+)")
    .unwrap()
    .replace_all(text, "{{$1}}")
    .into_owned();
  let text = FancyRegex::new(r"(?<=\n|^)>").unwrap().replace_all(&text, "≫").into_owned();
  let is_roman = curation_utils::transliteration::ALL_ROMAN_SCHEME_IDS.contains(&source_lower.as_str());
  let text = if is_roman {
    common::replace_detail_blocks(
      &text,
      &|block: &common::DetailBlock| {
        let open_len_c = block.open_end - block.start;
        let open_tag: String = block.raw.chars().take(open_len_c).collect();
        let close_tag: String = block.raw.chars().skip(block.close_start - block.start).collect();
        format!(
          "{open_tag}<summary>{{{{{}}}}}</summary>{{{{{}}}}}{close_tag}",
          block.title_raw, block.body_raw
        )
      },
      Some(".*Eng.*"),
      false,
      true,
      false,
    )?
  } else {
    text
  };
  let mut c = transliteration::transliterate_suspended(text.as_str(), source_script, dest_script, &["<", "{{"], &[">", "}}"])?;
  let dest_is_roman = curation_utils::transliteration::ALL_ROMAN_SCHEME_IDS.contains(&dest_script.to_lowercase().as_str());
  if !dest_is_roman {
    c = brahmic::dot_for_numeric_ids(&c, dest_script);
  }
  c = c.replace("{{", "").replace("}}", "");
  c = c.replace("≫", ">");
  if dest_script == "devanagari" {
    c = FancyRegex::new(r"(?<=[ँ-ॿ]):").unwrap().replace_all(&c, "-").into_owned();
    c = Regex::new(r"\\?[\|।] *\\?[\|।]").unwrap().replace_all(&c, "॥").into_owned();
    c = Regex::new(r"\\?[\|।]").unwrap().replace_all(&c, "।").into_owned();
  }
  Ok(c)
}

/// Port of `separate_tamil`.
pub fn separate_tamil(text: &str) -> String {
  FancyRegex::new(r"(?<=[^ஂ-௺\s\*])([ஂ-௺]+ *)+")
    .unwrap()
    .replace_all(text, " ($1) ")
    .into_owned()
}

/// Content transform behind `replace_texts` (file wrapper in the shell).
pub fn replace_texts_content(content: &str, patterns: &[String], replacement: &str) -> Result<String> {
  let mut content = content.to_string();
  let repl = crate::content_processor::footnote::helper::convert_py_replacement(replacement);
  for pattern in patterns {
    let re = FancyRegex::new(pattern)?;
    content = re.replace_all(&content, repl.as_str()).into_owned();
  }
  Ok(content)
}

pub fn fix_special_tags(content: &str) -> String {
  let content = Regex::new(r#"<span style="text-decoration:underline;">([\s\S]+?)</span>"#)
    .unwrap()
    .replace_all(content, "<u>$1</u>")
    .into_owned();
  let content = Regex::new(r#"<p style="text-align: right">([\s\S]+?)</p>"#)
    .unwrap()
    .replace_all(&content, "$1")
    .into_owned();
  Regex::new(r"<strong>([\s\S]+?)</strong>").unwrap().replace_all(&content, "**$1**").into_owned()
}

pub fn remove_links(content: &str) -> String {
  Regex::new(r"\[(.+?)\]\(.+?\)").unwrap().replace_all(content, "$1").into_owned()
}

fn fix_markup_uniform(content: &str, toggler_pattern: &str, uniform_markup: &str) -> String {
  let re = FancyRegex::new(toggler_pattern).unwrap();
  let replaced = re.replace_all(content, "≼").into_owned();
  let mut out = String::new();
  let mut markup_status = false;
  for c in replaced.chars() {
    if c == '≼' {
      if !markup_status {
        markup_status = true;
        out.push('≼');
      } else {
        markup_status = false;
        out.push('≽');
      }
    } else {
      out.push(c);
    }
  }
  let out = Regex::new(r"(\s*)≽").unwrap().replace_all(&out, format!("{uniform_markup}$1").as_str()).into_owned();
  Regex::new(r"≼(\s*)").unwrap().replace_all(&out, format!("$1{uniform_markup}").as_str()).into_owned()
}

pub fn fix_bold_italics(content: &str) -> String {
  let content = fix_markup_uniform(content, r"\*\*|__", "**");
  let content = FancyRegex::new(r"(?<=^|\n)\* ").unwrap().replace_all(&content, "- ").into_owned();
  fix_markup_uniform(&content, r"(?<=[^\*_]|^)(\*|_)(?=[^\*_]|$)", "_")
}

pub fn fix_private_use_roman(content: &str) -> String {
  let mut out = String::new();
  for c in content.chars() {
    let cp = c as u32;
    if (0xF761..=0xF761 + 25).contains(&cp) {
      out.push(char::from_u32('A' as u32 + (cp - 0xF761)).unwrap());
    } else {
      out.push(c);
    }
  }
  out
}

/// One regex match as returned by `get_quasi_section_int_map` values
/// (full text + capture groups, 1-based groups only).
#[derive(Debug, Clone, PartialEq)]
pub struct QuasiMatch {
  pub full: String,
  pub groups: Vec<String>,
  pub start: usize,
  pub end: usize,
}

impl QuasiMatch {
  pub fn group(&self, idx: usize) -> String {
    if idx == 0 {
      self.full.clone()
    } else {
      self.groups.get(idx - 1).cloned().unwrap_or_default()
    }
  }
}

/// Port of `get_quasi_section_int_map`: map int index -> match.
pub fn get_quasi_section_int_map(
  content: &str,
  pattern: &str,
  use_ordinal: bool,
) -> Result<IndexMap<i64, QuasiMatch>> {
  let re = FancyRegex::new(pattern)?;
  let mut map: IndexMap<i64, QuasiMatch> = IndexMap::new();
  let mut pos = 0usize;
  let mut ordinal = 0i64;
  while pos < content.len() {
    let Some(m) = re.find_from_pos(content, pos)? else { break };
    let caps = re.captures_from_pos(content, m.start())?.unwrap();
    let groups: Vec<String> = (1..caps.len())
      .map(|i| caps.get(i).map(|g| g.as_str().to_string()).unwrap_or_default())
      .collect();
    let qm = QuasiMatch {
      full: m.as_str().to_string(),
      groups: groups.clone(),
      start: content[..m.start()].chars().count(),
      end: content[..m.end()].chars().count(),
    };
    if use_ordinal {
      ordinal += 1;
      map.insert(ordinal, qm);
    } else {
      let last = groups.last().cloned().unwrap_or_default();
      let detected = sanscript::detect(&last).as_str();
      let index_str = transliteration::transliterate(&last, detected, "iast")?;
      if !index_str.is_empty() && index_str.chars().all(|c| c.is_ascii_digit()) {
        if let Ok(n) = index_str.parse::<i64>() {
          map.insert(n, qm);
        }
      }
    }
    pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
  }
  Ok(map)
}

/// Port of `extract_codeblock` (markdown-it fence tokens in order).
pub fn extract_codeblock(text: &str, index: usize) -> Result<String> {
  let blocks = fenced_code_blocks(text);
  match blocks.get(index) {
    Some(b) => Ok(b.clone()),
    None => Err(crate::MdError::msg(format!(
      "Only {} code block(s) found; index {index} is out of range",
      blocks.len()
    ))),
  }
}

fn fenced_code_blocks(text: &str) -> Vec<String> {
  let mut blocks = Vec::new();
  let lines: Vec<&str> = text.lines().collect();
  let mut i = 0usize;
  while i < lines.len() {
    let stripped = lines[i].trim_start();
    let fence_char = if stripped.starts_with("```") {
      Some('`')
    } else if stripped.starts_with("~~~") {
      Some('~')
    } else {
      None
    };
    if let Some(fc) = fence_char {
      let run_len = stripped.chars().take_while(|c| *c == fc).count();
      let mut j = i + 1;
      let mut content_lines: Vec<String> = Vec::new();
      let mut closed = false;
      while j < lines.len() {
        let l = lines[j].trim_start();
        let close_run = l.chars().take_while(|c| *c == fc).count();
        if close_run >= run_len && l.chars().skip(close_run).all(|c| c.is_whitespace()) && close_run >= 3 {
          closed = true;
          break;
        }
        j += 1;
      }
      let end = if closed { j } else { lines.len() };
      for k in (i + 1)..end {
        content_lines.push(format!("{}\n", lines[k]));
      }
      // markdown-it keeps the final newline of the last content line too
      // (each line token content ends with \n except possibly at EOF).
      blocks.push(content_lines.concat());
      i = if closed { j + 1 } else { lines.len() };
      continue;
    }
    i += 1;
  }
  blocks
}

#[allow(dead_code)]
fn _refs() {
  let _ = HashMap::<String, String>::new();
  let _ = text_utils::word_count("");
}
