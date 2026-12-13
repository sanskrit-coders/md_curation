//! Port of `md_curation.content_processor.details.transformer`.
//!
//! NOTE on approach: the Python originals drive BeautifulSoup and
//! serialise back through `_make_content_from_soup`. These Rust versions
//! operate on balanced spans (`details::common`) and preserve the
//! original bytes outside edited regions. For well-formed Markdown the
//! results match; bs4-specific serialisation normalisations (attribute
//! re-quoting, entity re-escaping) are not reproduced.
//!
//! `transform_detail_tags_with_soup` (tag callbacks) and the helpers that
//! operate directly on bs4 tags (`detail_content_replacer_soup`,
//! `adjascent_inserter`, `open_attribute_fixer`) remain in the Python
//! shell, where the tag objects live.

use std::collections::{HashMap, HashSet};

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::charmap::CharMap;
use crate::content_processor::details::common::{self, DetailBlock};
use crate::content_processor::details::model::Detail;
use crate::content_processor::section_helper;
use crate::error::{MdError, Result};
use crate::transliteration;
use crate::utils::text_utils;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DetailsCss {
  TopLevel,
  All,
  NotOpen,
}

impl DetailsCss {
  pub fn parse(css: &str) -> Result<Self> {
    Ok(match css {
      "body>details" => DetailsCss::TopLevel,
      "details" => DetailsCss::All,
      "details:not([open])" => DetailsCss::NotOpen,
      other => return Err(MdError::msg(format!("unsupported details_css selector: {other}"))),
    })
  }
}

/// Approximate BeautifulSoup `.text` / `get_text()`: strip comments and
/// tags, unescape entities.
pub fn soup_text(html: &str) -> String {
  let no_comments = Regex::new(r"(?s)<!--.*?-->").unwrap().replace_all(html, "");
  let stripped = Regex::new(r"<[^>]+>").unwrap().replace_all(&no_comments, "");
  crate::content_processor::footnote::helper::html_unescape(&stripped)
}

/// `Detail.from_soup_tag` equivalent for a parsed block.
pub fn detail_from_block(block: &DetailBlock) -> Option<Detail> {
  if !block.has_summary {
    return None;
  }
  let title = soup_text(&block.title_raw).trim().to_string();
  Some(Detail::new(Some(title), soup_text(&block.body_raw).trim().to_string()))
}

fn has_open_attr(block: &DetailBlock) -> bool {
  block
    .attrs
    .split_whitespace()
    .any(|t| t == "open" || t.starts_with("open="))
}

fn stray_lt_guard(content: &str) -> bool {
  // _soup_from_content returns None when a '<' not starting a plausible
  // tag is found: regex <(?! *[/dsiahfu!])
  FancyRegex::new(r"<(?! *[/dsiahfu!])").unwrap().find(content).ok().flatten().is_some()
}

fn slice_chars(content: &str, map: &CharMap, s: usize, e: usize) -> String {
  content[map.byte_index(s)..map.byte_index(e)].to_string()
}

/// Apply (start, end, replacement) char edits right-to-left.
pub fn apply_edits_desc(content: &str, mut edits: Vec<(usize, usize, String)>) -> String {
  let map = CharMap::new(content);
  edits.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
  let mut chars: Vec<char> = content.chars().collect();
  let _ = &map;
  for (s, e, rep) in edits {
    let tail: Vec<char> = chars.drain(e..).collect();
    chars.truncate(s);
    chars.extend(rep.chars());
    chars.extend(tail);
  }
  chars.into_iter().collect()
}

fn fullmatch(re: &FancyRegex, text: &str) -> bool {
  match re.captures(text) {
    Ok(Some(caps)) => caps.get(0).map(|m| m.start() == 0 && m.end() == text.len()).unwrap_or(false),
    _ => false,
  }
}

/// Split body HTML into (is_tag, chunk) segments at tag boundaries.
fn body_segments(body: &str) -> Vec<(bool, String)> {
  let mut segments = Vec::new();
  let tag_re = Regex::new(r"<!--.*?-->|<[^>]+>").unwrap();
  let mut last = 0usize;
  for m in tag_re.find_iter(body) {
    if m.start() > last {
      segments.push((false, body[last..m.start()].to_string()));
    }
    segments.push((true, m.as_str().to_string()));
    last = m.end();
  }
  if last < body.len() {
    segments.push((false, body[last..].to_string()));
  }
  segments
}

/// Transform text-node segments of a body (outside <summary>), mirroring
/// bs4's find_all(string=True) walk.
fn transform_body_text_nodes<F: ?Sized>(body: &str, f: &F) -> String
where
  F: Fn(&str) -> String,
{
  let mut out = String::new();
  let mut in_summary_depth = 0usize;
  for (is_tag, chunk) in body_segments(body) {
    if is_tag {
      let lower = chunk.to_lowercase();
      if lower.starts_with("<summary") && !lower.starts_with("</") {
        in_summary_depth += 1;
      } else if lower.starts_with("</summary") {
        in_summary_depth = in_summary_depth.saturating_sub(1);
      }
      out.push_str(&chunk);
    } else if in_summary_depth > 0 || chunk.trim().is_empty() || chunk.starts_with("<!--") {
      out.push_str(&chunk);
    } else {
      out.push_str(&f(&chunk));
    }
  }
  out
}

/// Span-based port of `transform_details_with_soup`.
#[allow(clippy::too_many_arguments)]
pub fn transform_details_with_soup(
  content: &str,
  content_str_transformer: Option<&dyn Fn(&str) -> String>,
  title_transformer: Option<&dyn Fn(&str) -> String>,
  title_pattern: Option<&str>,
  start_string: Option<&str>,
  css: DetailsCss,
) -> Result<String> {
  if !content.to_lowercase().contains("<details") {
    return Ok(content.to_string());
  }
  if stray_lt_guard(content) {
    return Ok(content.to_string());
  }
  let title_re = match title_pattern {
    Some(p) => Some(FancyRegex::new(p)?),
    None => None,
  };
  let recursive = css != DetailsCss::TopLevel;
  let mut text = content.to_string();
  // Sequential per-block processing (re-parse each round), mirroring the
  // bs4 document-order walk where ancestors transform descendant text
  // nodes before the descendants themselves are visited.
  let total = common::parse_details(&text, None, false, recursive, false, false)?.len();
  let mut started = start_string.is_none();
  for idx in 0..total {
    let blocks = common::parse_details(&text, None, false, recursive, false, false)?;
    let Some(block) = blocks.get(idx).cloned() else { break };
    if !started {
      let full_text = soup_text(&block.raw);
      if full_text.contains(start_string.unwrap_or("")) {
        started = true;
      } else {
        continue;
      }
    }
    if block.has_summary {
      if let Some(re) = &title_re {
        let summary_text = soup_text(&block.title_raw);
        if !fullmatch(re, &summary_text) {
          continue;
        }
      }
    }
    let map = CharMap::new(&text);
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    // Title transform: replace summary inner text.
    if block.has_summary {
      if let Some(tt) = title_transformer {
        let summary_text = soup_text(&block.title_raw);
        let new_title = tt(&summary_text);
        // summary inner span: from end of <summary...> to </summary>
        let raw_slice = slice_chars(&text, &map, block.open_end, block.body_start);
        if let Some(inner) = summary_inner_span(&raw_slice) {
          let (s_b, e_b) = inner;
          let base = map.byte_index(block.open_end);
          let s_c = map.char_index(base + s_b);
          let e_c = map.char_index(base + e_b);
          edits.push((s_c, e_c, new_title));
        }
      }
    }
    if let Some(ct) = content_str_transformer {
      let new_body = transform_body_text_nodes(&block.body_raw, ct);
      if new_body != block.body_raw {
        edits.push((block.body_start, block.close_start, new_body));
      }
    }
    // Insert "\n" after the block unless the next text node is exactly "\n".
    let after_start = block.end;
    let after_text = slice_chars(&text, &map, after_start, map.char_len());
    let next_node_len = after_text.find('<').unwrap_or(after_text.len());
    let next_node = &after_text[..next_node_len];
    if next_node != "\n" {
      edits.push((after_start, after_start, "\n".to_string()));
    }
    text = apply_edits_desc(&text, edits);
  }
  Ok(text)
}

fn summary_inner_span(slice: &str) -> Option<(usize, usize)> {
  // slice starts right after <details...>; find <summary ...> ... </summary>
  let open_end = Regex::new(r"(?is)<summary\b[^>]*>").unwrap().find(slice)?.end();
  let close_start = Regex::new(r"(?is)</summary\s*>").unwrap().find(&slice[open_end..])?.start() + open_end;
  Some((open_end, close_start))
}

/// Span-based `detail_remover`.
pub fn detail_remover(content: &str, title_pattern: Option<&str>, css: DetailsCss) -> Result<String> {
  if !content.contains("details") {
    return Ok(content.to_string());
  }
  if stray_lt_guard(content) {
    return Ok(content.to_string());
  }
  let title_re = match title_pattern {
    Some(p) => Some(FancyRegex::new(p)?),
    None => None,
  };
  fn matches(block: &DetailBlock, css: DetailsCss, title_re: &Option<FancyRegex>) -> bool {
    if css == DetailsCss::NotOpen && has_open_attr(block) {
      return false;
    }
    match title_re {
      None => true,
      Some(re) => {
        let detail = detail_from_block(block);
        match detail {
          Some(d) => fullmatch(re, d.title.as_deref().unwrap_or("")),
          None => false,
        }
      }
    }
  }
  fn rebuild(
    content: &str,
    css: DetailsCss,
    title_re: &Option<FancyRegex>,
    recursive: bool,
  ) -> Result<String> {
    let blocks = common::parse_details(content, None, false, false, false, false)?;
    if blocks.is_empty() {
      return Ok(content.to_string());
    }
    let map = CharMap::new(content);
    let mut out = String::new();
    let mut pos_c = 0usize;
    for block in &blocks {
      out.push_str(&slice_chars(content, &map, pos_c, block.start));
      if matches(block, css, title_re) {
        // drop block entirely
      } else {
        let mut piece = block.raw.clone();
        if recursive && block.has_children {
          let new_body = rebuild(&block.body_raw, css, title_re, recursive)?;
          if new_body != block.body_raw {
            let prefix: String = block.raw[..block.raw.len() - block.body_raw.len() - (block.raw.len() - {
              // compute close tag from raw tail
              let close_len = block.raw.chars().count() - block.close_start;
              close_len
            })].to_string();
            let _ = prefix;
            let head = slice_chars(content, &map, block.start, block.body_start);
            let close = slice_chars(content, &map, block.close_start, block.end);
            piece = format!("{head}{new_body}{close}");
          }
        }
        out.push_str(&piece);
      }
      pos_c = block.end;
    }
    out.push_str(&slice_chars(content, &map, pos_c, map.char_len()));
    Ok(out)
  }
  let recursive = css != DetailsCss::TopLevel;
  rebuild(content, css, &title_re, recursive)
}

/// Port of `add_detail_footnotes` (span-based).
pub fn add_detail_footnotes(content: &str, remove_detail: bool) -> Result<String> {
  if stray_lt_guard(content) {
    return Ok(content.to_string());
  }
  let all = common::parse_details(content, None, false, true, false, false)?;
  let mut edits: Vec<(usize, usize, String)> = Vec::new();
  for block in &all {
    if has_open_attr(block) {
      continue;
    }
    let Some(detail) = detail_from_block(block) else { continue };
    let title = detail.title.clone().unwrap_or_default();
    let prev_count = all.iter().filter(|b| b.start < block.start).count();
    let prefix3: String = title.chars().take(3).collect();
    let footnote = crate::content_processor::footnote::helper::Footnote::new(
      format!("fn_det_{prefix3}_{prev_count}"),
      &detail.content,
    );
    edits.push((
      block.end,
      block.end,
      format!("\n\n({title}{})\n\n{}\n\n", footnote.get_reference(), footnote.to_definition()),
    ));
  }
  let mut out = apply_edits_desc(content, edits);
  if remove_detail {
    out = detail_remover(&out, None, DetailsCss::NotOpen)?;
  }
  Ok(out)
}

/// Plain-text content of a block with inner details replaced recursively
/// (for details_to_latex nesting semantics).
fn latex_expand_block(content: &str, block: &DetailBlock) -> String {
  let body = &block.body_raw;
  let kids = common::parse_details(body, None, false, false, false, false).unwrap_or_default();
  let map = CharMap::new(body);
  let mut expanded = String::new();
  let mut pos_c = 0usize;
  for kid in &kids {
    expanded.push_str(&slice_chars(body, &map, pos_c, kid.start));
    expanded.push_str(&latex_expand_block(body, kid));
    pos_c = kid.end;
  }
  expanded.push_str(&slice_chars(body, &map, pos_c, map.char_len()));
  let title = detail_from_block(block).and_then(|d| d.title).unwrap_or_default();
  let text = soup_text(&expanded);
  format!("\\begin{{tcolorbox}}[title={{{title}}}]\n{text}\n\\end{{tcolorbox}}\n")
}

/// Port of `details_to_latex` (span-based).
pub fn details_to_latex(content: &str) -> Result<String> {
  if stray_lt_guard(content) {
    return Ok(content.to_string());
  }
  let blocks = common::parse_details(content, None, false, false, false, false)?;
  let map = CharMap::new(content);
  let mut edits = Vec::new();
  for block in &blocks {
    edits.push((block.start, block.end, latex_expand_block(content, block)));
  }
  Ok(apply_edits_desc(content, edits))
}

/// Port of `dedetailsify` (span-based).
pub fn dedetailsify(
  content: &str,
  title_pattern: Option<&str>,
  title_maker: &dyn Fn(&str) -> String,
) -> Result<String> {
  if stray_lt_guard(content) {
    return Ok(content.to_string());
  }
  let title_re = match title_pattern {
    Some(p) => Some(FancyRegex::new(p)?),
    None => None,
  };
  fn matches(block: &DetailBlock, title_re: &Option<FancyRegex>) -> bool {
    match title_re {
      None => block.has_summary,
      Some(re) => match detail_from_block(block) {
        Some(d) => fullmatch(re, d.title.as_deref().unwrap_or("")),
        None => false,
      },
    }
  }
  fn rebuild(
    content: &str,
    title_re: &Option<FancyRegex>,
    title_maker: &dyn Fn(&str) -> String,
  ) -> Result<String> {
    let blocks = common::parse_details(content, None, false, false, false, false)?;
    let map = CharMap::new(content);
    let mut out = String::new();
    let mut pos_c = 0usize;
    for block in &blocks {
      out.push_str(&slice_chars(content, &map, pos_c, block.start));
      if matches(block, title_re) {
        let detail = detail_from_block(block).unwrap();
        let title = detail.title.unwrap_or_default();
        // Recurse into body first (deepest-first in the Python).
        let new_body = rebuild(&block.body_raw, title_re, title_maker)?;
        let body_stripped = new_body.trim_start().to_string();
        // If body starts with a tag, Python prepends the title node without
        // stripping; if it starts with text, the first text node is lstripped.
        let starts_with_tag = body_stripped.starts_with('<');
        if starts_with_tag {
          out.push_str(&title_maker(&title));
          out.push_str(&new_body);
        } else {
          out.push_str(&title_maker(&title));
          out.push_str(&body_stripped);
        }
      } else if block.has_children {
        let new_body = rebuild(&block.body_raw, title_re, title_maker)?;
        if new_body != block.body_raw {
          out.push_str(&slice_chars(content, &map, block.start, block.body_start));
          out.push_str(&new_body);
          out.push_str(&slice_chars(content, &map, block.close_start, block.end));
        } else {
          out.push_str(&block.raw);
        }
      } else {
        out.push_str(&block.raw);
      }
      pos_c = block.end;
    }
    out.push_str(&slice_chars(content, &map, pos_c, map.char_len()));
    Ok(out)
  }
  rebuild(content, &title_re, title_maker)
}

/// Port of `transliterate_details` (span-based, top-level only like the
/// Python default css).
pub fn transliterate_details(
  content: &str,
  source_script: &str,
  dest_script: &str,
  title: Option<&str>,
) -> Result<String> {
  transform_details_with_soup(
    content,
    Some(&|text: &str| {
      transliteration::transliterate(text, source_script, dest_script).unwrap_or_else(|_| text.to_string())
    }),
    None,
    title,
    None,
    DetailsCss::TopLevel,
  )
}

/// Port of `restore_mUla` (span-based).
pub fn restore_mula(content: &str, title_pattern: &str, start_text: Option<&str>) -> Result<String> {
  if !content.contains("<details") {
    return Ok(content.to_string());
  }
  if stray_lt_guard(content) {
    return Ok(content.to_string());
  }
  let blocks = common::parse_details(content, None, false, false, false, true)?;
  let map = CharMap::new(content);
  let mut started = start_text.is_none();
  let mut edits: Vec<(usize, usize, String)> = Vec::new();
  for (i, block) in blocks.iter().enumerate() {
    if !block.has_summary {
      continue;
    }
    if !started {
      if soup_text(&block.raw).contains(start_text.unwrap_or("")) {
        started = true;
      } else {
        continue;
      }
    }
    let title_plain = soup_text(&block.title_raw).trim().to_string();
    if title_plain != title_pattern {
      continue;
    }
    let mut mula_block: Option<&DetailBlock> = None;
    for nxt in blocks.iter().skip(i + 1) {
      if !nxt.has_summary {
        continue;
      }
      let nxt_title = soup_text(&nxt.title_raw).trim().to_string();
      if nxt_title == "मूलम्" {
        mula_block = Some(nxt);
        break;
      }
      if nxt_title == title_pattern {
        break;
      }
    }
    let Some(mula) = mula_block else { continue };
    let mula_content = soup_text(&mula.body_raw).trim().to_string();
    let head = slice_chars(content, &map, block.start, block.body_start);
    let close = slice_chars(content, &map, block.close_start, block.end);
    edits.push((block.start, block.end, format!("{head}\n\n{mula_content}\n{close}")));
  }
  Ok(apply_edits_desc(content, edits))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Inserter {
  Before,
  After,
}

/// Port of `insert_duplicate_adjascent` (span-based).
pub fn insert_duplicate_adjascent(
  content: &str,
  old_title_pattern: &str,
  new_title_replacement: &str,
  inserter: Inserter,
  content_transformer: &dyn Fn(&str) -> String,
) -> Result<String> {
  if content.contains(new_title_replacement) {
    return Ok(content.to_string());
  }
  if stray_lt_guard(content) {
    return Ok(content.to_string());
  }
  let title_re = FancyRegex::new(old_title_pattern)?;
  let blocks = common::parse_details(content, None, false, false, false, false)?;
  let mut edits: Vec<(usize, usize, String)> = Vec::new();
  for block in &blocks {
    let Some(detail) = detail_from_block(block) else { continue };
    let title = detail.title.clone().unwrap_or_default();
    if !fullmatch(&title_re, &title) {
      continue;
    }
    let repl = crate::content_processor::footnote::helper::convert_py_replacement(new_title_replacement);
    let new_title = title_re.replace(&title, repl.as_str()).into_owned();
    let new_content = content_transformer(&detail.content);
    let attribute_str = if new_title_replacement.starts_with("विश्वास-प्रस्तुतिः") {
      Some("open")
    } else {
      None
    };
    let new_detail = Detail::new(Some(new_title), new_content).to_md_html(attribute_str)?;
    match inserter {
      Inserter::Before => edits.push((block.start, block.start, format!("\n\n{new_detail}\n\n"))),
      Inserter::After => edits.push((block.end, block.end, format!("\n\n{new_detail}\n\n"))),
    }
    if has_open_attr(block) && old_title_pattern.contains("मूलम्") {
      // Remove the `open` attribute from the original open tag.
      let map = CharMap::new(content);
      let open_tag = slice_chars(content, &map, block.start, block.open_end);
      let attrs_without_open: Vec<&str> = block
        .attrs
        .split_whitespace()
        .filter(|t| !(*t == "open" || t.starts_with("open=")))
        .collect();
      let new_open = if attrs_without_open.is_empty() {
        "<details>".to_string()
      } else {
        format!("<details {}>", attrs_without_open.join(" "))
      };
      edits.push((block.start, block.open_end, new_open));
      let _ = open_tag;
    }
  }
  Ok(apply_edits_desc(content, edits))
}

/// New element for `insert_adjascent_element` (string HTML or a Detail).
pub enum AdjacentElement {
  Html(String),
  Detail(Detail),
}

impl AdjacentElement {
  fn to_html(&self) -> Result<String> {
    match self {
      AdjacentElement::Html(s) => Ok(s.clone()),
      AdjacentElement::Detail(d) => d.to_md_html(None),
    }
  }
}

/// Port of `insert_adjascent_element` (span-based; inserter is Before/After).
pub fn insert_adjascent_element(
  content: &str,
  title: Option<&str>,
  new_element: &AdjacentElement,
  inserter: Inserter,
) -> Result<String> {
  let element_html = new_element.to_html()?;
  match title {
    None => Ok(format!("{content}{element_html}")),
    Some(title_pattern) => {
      if !content.contains("details") || FancyRegex::new(title_pattern)?.find(content)?.is_none() {
        return Ok(content.to_string());
      }
      if stray_lt_guard(content) {
        return Ok(content.to_string());
      }
      let title_re = FancyRegex::new(title_pattern)?;
      let blocks = common::parse_details(content, None, false, true, false, false)?;
      let mut edits: Vec<(usize, usize, String)> = Vec::new();
      for block in &blocks {
        let Some(detail) = detail_from_block(block) else { continue };
        let t = detail.title.unwrap_or_default().trim().to_string();
        if fullmatch(&title_re, &t) {
          match inserter {
            Inserter::After => {
              edits.push((block.end, block.end, format!("\n\n{element_html}\n\n")))
            }
            Inserter::Before => {
              edits.push((block.start, block.start, format!("\n\n{element_html}\n\n")))
            }
          }
        }
      }
      Ok(apply_edits_desc(content, edits))
    }
  }
}

/// Port of `remove_adjascent_duplicates` (span-based in the Python too).
pub fn remove_adjascent_duplicates(content: &str) -> Result<String> {
  let segments = common::split_details_and_gaps(content, false, true)?;
  if segments.is_empty() {
    return Ok(content.to_string());
  }
  let mut out = String::new();
  let mut prev_raw: Option<String> = None;
  let mut pending_ws = String::new();
  for (block, seg) in segments {
    match block {
      None => {
        if prev_raw.is_some() && seg.trim_matches('\n').is_empty() {
          pending_ws.push_str(&seg);
        } else {
          if !pending_ws.is_empty() {
            out.push_str(&pending_ws);
            pending_ws = String::new();
          }
          prev_raw = None;
          out.push_str(&seg);
        }
      }
      Some(block) => {
        if prev_raw.is_some() && pending_ws.contains('\n') && prev_raw.as_deref() == Some(block.raw.as_str()) {
          pending_ws = String::new();
        } else {
          if !pending_ws.is_empty() {
            out.push_str(&pending_ws);
            pending_ws = String::new();
          }
          out.push_str(&seg);
          prev_raw = Some(block.raw);
        }
      }
    }
  }
  if !pending_ws.is_empty() {
    out.push_str(&pending_ws);
  }
  Ok(out)
}

fn shift_block(block: &DetailBlock, offset: usize) -> DetailBlock {
  let mut b = block.clone();
  b.start += offset;
  b.end += offset;
  b.body_start += offset;
  b.close_start += offset;
  b.open_end += offset;
  b
}

/// Port of `merge_details` (span-based in the Python too).
pub fn merge_details(content: &str, titles_in: &[String]) -> Result<String> {
  if !content.contains("details") || titles_in.is_empty() {
    return Ok(content.to_string());
  }
  let titles: Vec<String> = if titles_in.len() == 1 && titles_in[0].contains('\n') == false && titles_in.len() == 1 {
    titles_in.to_vec()
  } else {
    titles_in.to_vec()
  };
  let target_title = titles[0].trim().to_string();
  let source_titles: HashSet<String> = titles[1..].iter().map(|t| t.trim().to_string()).collect();
  if source_titles.is_empty() {
    return Ok(content.to_string());
  }
  // Flat unit-flow sequence, descending into wrappers (one level).
  let mut seq: Vec<DetailBlock> = Vec::new();
  for blk in common::parse_details(content, None, false, false, false, true)? {
    let t = blk.title.trim();
    if !t.is_empty() && !source_titles.contains(t) && t != target_title {
      let kids: Vec<DetailBlock> = common::parse_details(&blk.body_raw, None, false, false, false, true)?
        .into_iter()
        .filter(|k| !k.title.trim().is_empty())
        .collect();
      if !kids.is_empty() && kids.iter().all(|k| k.title.trim() != "विश्वास-प्रस्तुतिः") {
        for k in kids {
          seq.push(shift_block(&k, blk.body_start));
        }
        continue;
      }
    }
    seq.push(blk);
  }
  // Units split at विश्वास-प्रस्तुतिः.
  let mut units: Vec<Vec<DetailBlock>> = Vec::new();
  let mut cur: Vec<DetailBlock> = Vec::new();
  for blk in seq {
    if blk.title.trim() == "विश्वास-प्रस्तुतिः" {
      if !cur.is_empty() {
        units.push(std::mem::take(&mut cur));
      }
    } else {
      cur.push(blk);
    }
  }
  if !cur.is_empty() {
    units.push(cur);
  }
  let mut merges: Vec<(usize, usize)> = Vec::new(); // (target seq index into a flat clone list...) — we instead store block pairs directly below
  let mut merge_pairs: Vec<(DetailBlock, DetailBlock)> = Vec::new();
  for u in &units {
    let targets: Vec<usize> = u
      .iter()
      .enumerate()
      .filter(|(_, x)| x.title.trim() == target_title)
      .map(|(i, _)| i)
      .collect();
    if targets.is_empty() {
      continue;
    }
    for (i, x) in u.iter().enumerate() {
      if !source_titles.contains(x.title.trim()) {
        continue;
      }
      let prev: Vec<usize> = targets.iter().copied().filter(|t| *t < i).collect();
      let tgt_idx = if !prev.is_empty() {
        *prev.last().unwrap()
      } else {
        *targets.iter().filter(|t| **t > i).min().unwrap()
      };
      merges.push((tgt_idx, i));
      merge_pairs.push((u[tgt_idx].clone(), x.clone()));
    }
  }
  if merge_pairs.is_empty() {
    return Ok(content.to_string());
  }
  let map = CharMap::new(content);
  let mut by_target: Vec<(DetailBlock, Vec<DetailBlock>)> = Vec::new();
  let mut target_index: HashMap<(usize, usize), usize> = HashMap::new();
  for (tgt, src) in &merge_pairs {
    let key = (tgt.start, tgt.end);
    match target_index.get(&key) {
      Some(&ix) => by_target[ix].1.push(src.clone()),
      None => {
        target_index.insert(key, by_target.len());
        by_target.push((tgt.clone(), vec![src.clone()]));
      }
    }
  }
  let mut edits: Vec<(usize, usize, String)> = Vec::new();
  for (tgt, srcs) in &by_target {
    let head = slice_chars(content, &map, tgt.start, tgt.body_start);
    let mut body = tgt.body_raw.trim_end().to_string();
    for src in srcs {
      if !src.body.is_empty() {
        body = format!("{body}\n\n{}", src.body);
      }
    }
    edits.push((tgt.start, tgt.end, format!("{head}{body}\n</details>")));
    for src in srcs {
      edits.push((src.start, src.end, String::new()));
    }
  }
  let out = apply_edits_desc(content, edits);
  Ok(common::normalize_spaces(&out))
}

/// Port of `lift_details_out_of_wrapper` (span-based in the Python too).
pub fn lift_details_out_of_wrapper(
  content: &str,
  titles_in: &[String],
  wrapper_title: &str,
) -> Result<String> {
  if !content.contains("<details") || titles_in.is_empty() {
    return Ok(content.to_string());
  }
  let wanted: HashSet<String> = titles_in.iter().map(|t| t.trim().to_string()).collect();
  let map = CharMap::new(content);
  let mut edits: Vec<(usize, usize, String)> = Vec::new();
  for blk in common::parse_details(content, None, false, false, false, true)? {
    if blk.title.trim() != wrapper_title {
      continue;
    }
    let kids: Vec<DetailBlock> = common::parse_details(&blk.body_raw, None, false, false, false, true)?
      .into_iter()
      .filter(|k| !k.title.trim().is_empty())
      .collect();
    if kids.is_empty() {
      continue;
    }
    let lifts: Vec<&DetailBlock> = kids.iter().filter(|k| wanted.contains(k.title.trim())).collect();
    if lifts.is_empty() {
      continue;
    }
    let keeps: Vec<&DetailBlock> = kids.iter().filter(|k| !wanted.contains(k.title.trim())).collect();
    let mut rest = blk.body_raw.clone();
    let mut kids_desc: Vec<&DetailBlock> = kids.iter().collect();
    kids_desc.sort_by(|a, b| b.start.cmp(&a.start));
    for k in kids_desc {
      let kmap = CharMap::new(&rest);
      let s = kmap.byte_index(k.start);
      let e = kmap.byte_index(k.end);
      rest = format!("{}{}", &rest[..s], &rest[e..]);
    }
    let lifted: String = lifts.iter().map(|k| k.raw.clone()).collect::<Vec<_>>().join("\n\n");
    if !keeps.is_empty() || !rest.trim().is_empty() {
      let kept: String = keeps.iter().map(|k| k.raw.clone()).collect::<Vec<_>>().join("\n\n");
      let body = if rest.trim().is_empty() {
        kept
      } else {
        format!("{kept}\n\n{}", rest.trim())
      };
      let head = slice_chars(content, &map, blk.start, blk.body_start);
      let new_wrapper = format!("{head}\n\n{body}\n</details>");
      edits.push((blk.start, blk.end, format!("{lifted}\n\n{new_wrapper}")));
    } else {
      edits.push((blk.start, blk.end, lifted));
    }
  }
  if edits.is_empty() {
    return Ok(content.to_string());
  }
  let out = apply_edits_desc(content, edits);
  Ok(common::normalize_spaces(&out))
}

/// Port of `merge_successive` (span-based).
pub fn merge_successive(content: &str, title_filter: &str, top_level_only: bool) -> Result<String> {
  if !content.contains("details") {
    return Ok(content.to_string());
  }
  if stray_lt_guard(content) {
    return Ok(content.to_string());
  }
  let title_re = FancyRegex::new(title_filter)?;
  fn process_level(
    content: &str,
    title_re: &FancyRegex,
    top_level_only: bool,
  ) -> Result<String> {
    let blocks = common::parse_details(content, None, false, false, false, false)?;
    if blocks.is_empty() {
      return Ok(content.to_string());
    }
    let map = CharMap::new(content);
    let mut out = String::new();
    let mut pos_c = 0usize;
    let mut prev: Option<(String, usize, usize)> = None; // (denumerified title, block index in out-so-far ends, close_start in ORIGINAL coords) — simpler: track merged output segments directly
    // We rebuild sequentially: maintain `out` (transformed prefix) and the
    // previous kept block's info within `out` coordinates.
    let mut prev_info: Option<PrevKept> = None;
    for block in &blocks {
      let gap = slice_chars(content, &map, pos_c, block.start);
      let detail = detail_from_block(block);
      let title_den = detail
        .as_ref()
        .and_then(|d| d.title.clone())
        .map(|t| common::denumerify(&t))
        .unwrap_or_default();
      let mut merged = false;
      if let Some(prev) = &prev_info {
        if detail.is_some()
          && title_den == prev.title_den
          && fullmatch(title_re, &prev.title_den)
          && is_blank_gap(&gap)
        {
          // Append "\n{content}\n" inside the previous kept block: in `out`
          // coordinates the previous block ends at prev.out_end (its close
          // tag start). Insert before its close tag.
          let content_text = detail.as_ref().unwrap().content.clone();
          let insertion = format!("\n{content_text}\n");
          let insert_at = prev.out_close_start;
          out = format!("{}{}{}", &out[..byte_of_char(&out, insert_at)], insertion, &out[byte_of_char(&out, insert_at)..]);
          prev_info.as_mut().unwrap().out_close_start += insertion.chars().count();
          prev_info.as_mut().unwrap().out_end += insertion.chars().count();
          merged = true;
        }
      }
      if merged {
        // gap is dropped (it was whitespace between prev and this block;
        // bs4 decompose removes the tag but gap text nodes remain —
        // however the tag's preceding whitespace sibling remains too.
        // To mirror: keep the gap.
        out.push_str(&gap);
        pos_c = block.end;
        continue;
      }
      out.push_str(&gap);
      let block_start_in_out = out.chars().count();
      // Recurse into children when not top-level-only.
      let piece = if top_level_only || !block.has_children {
        block.raw.clone()
      } else {
        let new_body = process_level(&block.body_raw, title_re, top_level_only)?;
        if new_body != block.body_raw {
          let head = slice_chars(content, &map, block.start, block.body_start);
          let close = slice_chars(content, &map, block.close_start, block.end);
          format!("{head}{new_body}{close}")
        } else {
          block.raw.clone()
        }
      };
      out.push_str(&piece);
      let out_end = out.chars().count();
      let close_start_in_piece = piece.chars().count() - count_chars(&slice_chars(content, &map, block.close_start, block.end));
      prev_info = Some(PrevKept {
        title_den,
        out_end,
        out_close_start: block_start_in_out + close_start_in_piece,
      });
      let _ = prev;
      pos_c = block.end;
    }
    out.push_str(&slice_chars(content, &map, pos_c, map.char_len()));
    Ok(out)
  }
  struct PrevKept {
    title_den: String,
    out_end: usize,
    out_close_start: usize,
  }
  fn is_blank_gap(gap: &str) -> bool {
    gap.trim().is_empty()
  }
  fn byte_of_char(s: &str, char_idx: usize) -> usize {
    s.char_indices().nth(char_idx).map(|(i, _)| i).unwrap_or(s.len())
  }
  fn count_chars(s: &str) -> usize {
    s.chars().count()
  }
  let out = process_level(content, &title_re, top_level_only)?;
  Ok(common::normalize_spaces(&out))
}

/// Port of `bold_detail_headings`.
pub fn bold_detail_headings(
  content: &str,
  title_pattern: Option<&str>,
  suffix: &str,
  skip_js_includes: bool,
  recursive: bool,
) -> Result<String> {
  let suffix_owned = suffix.to_string();
  common::transform_top_level_details(
    content,
    Some(&move |body: &str| section_helper::headings_to_bold(body, &suffix_owned)),
    None,
    title_pattern,
    skip_js_includes,
    recursive,
  )
}

/// Port of `set_id_from_neighbor` (span-based, top-level blocks).
pub fn set_id_from_neighbor(
  content: &str,
  target_title_pattern: &str,
  ref_title_pattern: &str,
  seek_before: bool,
) -> Result<String> {
  if stray_lt_guard(content) {
    return Ok(content.to_string());
  }
  let target_re = FancyRegex::new(target_title_pattern)?;
  let ref_re = FancyRegex::new(ref_title_pattern)?;
  let blocks = common::parse_details(content, None, false, false, false, false)?;
  let map = CharMap::new(content);
  let mut edits: Vec<(usize, usize, String)> = Vec::new();
  let plain_title = |b: &DetailBlock| -> String {
    detail_from_block(b).and_then(|d| d.title).unwrap_or_default()
  };
  for (i, block) in blocks.iter().enumerate() {
    let title = plain_title(block);
    if !fullmatch(&target_re, &title) {
      continue;
    }
    // Walk neighbors in seek direction among top-level blocks.
    let mut found: Option<String> = None;
    if seek_before {
      let mut j = i;
      while j > 0 {
        j -= 1;
        let t = plain_title(&blocks[j]);
        if fullmatch(&ref_re, &t) {
          found = Some(t);
          break;
        }
      }
    } else {
      let mut j = i + 1;
      while j < blocks.len() {
        let t = plain_title(&blocks[j]);
        if fullmatch(&ref_re, &t) {
          found = Some(t);
          break;
        }
        j += 1;
      }
    }
    let Some(ref_title) = found else { continue };
    let base_title = title.split(" - ").next().unwrap_or("").to_string();
    let ref_parts: Vec<&str> = ref_title.split(" - ").collect();
    let mut new_title = base_title.clone();
    for part in ref_parts.iter().skip(1) {
      new_title.push_str(&format!(" - {part}"));
    }
    // Replace summary inner span (whole inner content) with new_title.
    let raw_slice = slice_chars(content, &map, block.open_end, block.body_start);
    if let Some((s_b, e_b)) = summary_inner_span(&raw_slice) {
      let base = map.byte_index(block.open_end);
      let s_c = map.char_index(base + s_b);
      let e_c = map.char_index(base + e_b);
      edits.push((s_c, e_c, new_title));
    }
  }
  Ok(apply_edits_desc(content, edits))
}

/// Port of `autonumber_details` (span-based).
pub fn autonumber_details(
  content: &str,
  title_filter: &str,
  number_pattern: Option<&str>,
  script: &str,
) -> Result<String> {
  if !content.contains("details") {
    return Ok(content.to_string());
  }
  if stray_lt_guard(content) {
    return Ok(content.to_string());
  }
  let _ = title_filter;
  let number_re = match number_pattern {
    Some(p) => Some(FancyRegex::new(p)?),
    None => None,
  };
  let blocks = common::parse_details(content, None, false, true, false, false)?;
  let map = CharMap::new(content);
  let mut counts: HashMap<String, i64> = HashMap::new();
  let mut edits: Vec<(usize, usize, String)> = Vec::new();
  for block in &blocks {
    let Some(detail) = detail_from_block(block) else { continue };
    let raw_title = detail.title.clone().unwrap_or_default();
    let title = common::denumerify(&raw_title);
    let mut title_index: Option<i64> = Some(counts.get(&title).copied().unwrap_or(0) + 1);
    counts.insert(title.clone(), title_index.unwrap());
    if let Some(re) = &number_re {
      let mut last_group: Option<String> = None;
      let mut pos = 0usize;
      let body_text = &detail.content;
      while pos < body_text.len() {
        let Some(m) = re.find_from_pos(body_text, pos)? else { break };
        let caps = re.captures_from_pos(body_text, m.start())?.unwrap();
        last_group = caps.get(1).map(|g| g.as_str().to_string());
        pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
      }
      title_index = match last_group {
        None => None,
        Some(g) => {
          let detected = sanscript::detect(&g).as_str();
          let iast = transliteration::transliterate(&g, detected, "iast")?;
          Some(iast.trim().parse::<i64>().map_err(|_| MdError::msg(format!("invalid literal for int(): {iast:?}")))?)
        }
      };
    }
    if let Some(mut idx) = title_index {
      let _ = &mut idx;
      let index_str_raw = format!("{idx:02}");
      let index_str = transliteration::transliterate_digits(&index_str_raw, script);
      let raw_slice = slice_chars(content, &map, block.open_end, block.body_start);
      if let Some((s_b, e_b)) = summary_inner_span(&raw_slice) {
        let base = map.byte_index(block.open_end);
        let s_c = map.char_index(base + s_b);
        let e_c = map.char_index(base + e_b);
        edits.push((s_c, e_c, format!("{title} - {index_str}")));
      }
    }
  }
  let out = apply_edits_desc(content, edits);
  Ok(common::normalize_spaces(&out))
}

/// Port of `rearrange_details` (adjacent mode faithful; main mode slot
/// approximation — the Python original is marked UNTESTED and buggy).
pub fn rearrange_details(
  content: &str,
  titles: &[String],
  if_adjacent: bool,
) -> Result<String> {
  if !content.contains("details") {
    return Ok(content.to_string());
  }
  if stray_lt_guard(content) {
    return Ok(content.to_string());
  }
  let blocks = common::parse_details(content, None, false, false, false, false)?;
  let map = CharMap::new(content);
  let plain_title = |b: &DetailBlock| -> String {
    if b.has_summary {
      soup_text(&b.title_raw).trim().to_string()
    } else {
      String::new()
    }
  };
  if if_adjacent {
    // Partition into runs of adjacent (blank-gap) details with titles in `titles`.
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut run: Vec<usize> = Vec::new();
    let mut runs: Vec<Vec<usize>> = Vec::new();
    for (i, block) in blocks.iter().enumerate() {
      let t = plain_title(block);
      if titles.contains(&t) && !run.is_empty() {
        let prev = &blocks[run[run.len() - 1]];
        let gap = slice_chars(content, &map, prev.end, block.start);
        if gap.trim().is_empty() {
          run.push(i);
          continue;
        }
      }
      if titles.contains(&t) {
        if !run.is_empty() {
          runs.push(std::mem::take(&mut run));
        }
        run.push(i);
      } else if !run.is_empty() {
        runs.push(std::mem::take(&mut run));
      }
    }
    if !run.is_empty() {
      runs.push(run);
    }
    for run in &runs {
      let mut ordered: Vec<usize> = run.clone();
      ordered.sort_by_key(|&i| {
        titles.iter().position(|t| *t == plain_title(&blocks[i])).unwrap_or(usize::MAX)
      });
      if ordered == *run {
        continue;
      }
      let first = &blocks[run[0]];
      let last = &blocks[run[run.len() - 1]];
      // Gaps stay in place (concat), ordered raws follow — mirroring bs4
      // extract + insert_before(nxt) semantics.
      let mut replacement = String::new();
      let mut pos_c = first.start;
      for &bi in run.iter() {
        replacement.push_str(&slice_chars(content, &map, pos_c, blocks[bi].start));
        pos_c = blocks[bi].end;
      }
      for &bi in &ordered {
        replacement.push_str(&blocks[bi].raw);
      }
      edits.push((first.start, last.end, replacement));
    }
    if edits.is_empty() {
      return Ok(content.to_string());
    }
    let out = apply_edits_desc(content, edits);
    return Ok(common::normalize_spaces(&out));
  }
  // Main mode (approximation of the buggy UNTESTED original): group
  // top-level blocks by denumerified title/number and slot-reorder.
  let mut title_to_detail: HashMap<String, HashMap<Option<String>, Vec<usize>>> = HashMap::new();
  let mut title_order: Vec<String> = Vec::new();
  let mut ensure = |map: &mut HashMap<String, HashMap<Option<String>, Vec<usize>>>, order: &mut Vec<String>, key: &str| {
    if !map.contains_key(key) {
      map.insert(key.to_string(), HashMap::new());
      order.push(key.to_string());
    }
  };
  for (i, block) in blocks.iter().enumerate() {
    let title = if block.has_summary { soup_text(&block.title_raw) } else { String::new() };
    let number = common::get_number(&title);
    let den = common::denumerify(&title);
    if titles.contains(&title) {
      ensure(&mut title_to_detail, &mut title_order, &den);
      title_to_detail.get_mut(&den).unwrap().entry(number).or_default().push(i);
    } else {
      ensure(&mut title_to_detail, &mut title_order, "unarranged");
      title_to_detail.get_mut("unarranged").unwrap().entry(number).or_default().push(i);
    }
  }
  let mut final_order: Vec<usize> = Vec::new();
  let mut seen: HashSet<usize> = HashSet::new();
  let all_titles: Vec<String> = titles.iter().cloned().chain(std::iter::once("unarranged".to_string())).collect();
  for t in &all_titles {
    let Some(groups) = title_to_detail.get(t) else { continue };
    // dict keys order: HashMap loses it; use first-seen order from blocks.
    let mut ids_in_order: Vec<Option<String>> = Vec::new();
    for block in &blocks {
      let title = if block.has_summary { soup_text(&block.title_raw) } else { String::new() };
      let den = common::denumerify(&title);
      let num = common::get_number(&title);
      let bucket = if titles.contains(&title) { den } else { "unarranged".to_string() };
      if bucket == *t && groups.contains_key(&num) && !ids_in_order.contains(&num) {
        ids_in_order.push(num);
      }
    }
    for id in ids_in_order {
      for title2 in titles.iter().chain(std::iter::once(&"unarranged".to_string())) {
        if let Some(list) = title_to_detail.get(title2).and_then(|g| g.get(&id)) {
          for &bi in list {
            if seen.insert(bi) {
              final_order.push(bi);
            }
          }
        }
      }
      if let Some(list) = title_to_detail.get("unarranged").and_then(|g| g.get(&id)) {
        for &bi in list {
          if seen.insert(bi) {
            final_order.push(bi);
          }
        }
      }
    }
  }
  if final_order.is_empty() {
    return Err(MdError::msg("list index out of range (rearrange_details: no details)"));
  }
  // Slot substitution: block raws in final order into original slots.
  let mut edits: Vec<(usize, usize, String)> = Vec::new();
  for (slot_block, &src_idx) in blocks.iter().zip(final_order.iter()) {
    if src_idx != slot_block_index(&blocks, slot_block) {
      edits.push((slot_block.start, slot_block.end, blocks[src_idx].raw.clone()));
    }
  }
  Ok(apply_edits_desc(content, edits))
}

fn slot_block_index(blocks: &[DetailBlock], target: &DetailBlock) -> usize {
  blocks.iter().position(|b| b.start == target.start).unwrap_or(0)
}

#[allow(dead_code)]
fn _text_utils_ref() {
  let _ = text_utils::word_count("");
}
