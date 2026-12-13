//! Port of `md_curation.content_processor.commentary.helper`.

use std::collections::HashMap;
use std::path::Path;

use fancy_regex::Regex as FancyRegex;
use indexmap::IndexMap;
use regex::Regex;

use crate::charmap::CharMap;
use crate::content_processor::details::common::{self, DetailBlock};
use crate::content_processor::details::model::Detail;
use crate::content_processor::footnote::helper::convert_py_replacement;
use crate::error::{MdError, Result};
use crate::file::MdFile;
use crate::library::arrangement;
use crate::library::metadata_helper;
use crate::transliteration;
use crate::utils::patterns;

pub const DEFAULT_AVATARIKA_PATTERNS: &[&str] = &[
  r"अवतारिका",
  r"विनियोग(?!सङ्ग्रह|संग्रह)",
  r"प्रस्तावः",
  r"भूमिका",
  r"^विषयः$",
  r"^त्रिभुवनः\s*-\s*Note$",
];

pub const DEFAULT_LEADING_COMPATIBLE_PATTERNS: &[&str] = &[
  r"^मूलम्\s*[\(\-]\s*संयुक्तम्",
  r"^संयुक्त-मूलम्$",
  r"विस्तारः",
  r"^विश्वास-टिप्पनी(?:\s*-\s*.*)?$",
];

fn mula_or_pada_re() -> FancyRegex {
  FancyRegex::new(r"^(?:मूलम्(?:\s*$|\s*-\s*(?!संयुक्तम्))|पद-?पाठः)").unwrap()
}

fn frontmatter_re() -> FancyRegex {
  FancyRegex::new(r"(?sm)\A(?:\+\+\+.*?^\+\+\+|---.*?^---)\s*").unwrap()
}

fn slice_chars(content: &str, map: &CharMap, s: usize, e: usize) -> String {
  content[map.byte_index(s)..map.byte_index(e)].to_string()
}

/// Port of `separate_parts`.
pub fn separate_parts(content: &str, exclusion_pattern: &str, inclusion_pattern: &str, replacement: &str) -> Result<String> {
  let pattern = format!(r"({exclusion_pattern})\s*({inclusion_pattern}[\s\S]+?)\s*(?={exclusion_pattern})");
  let re = FancyRegex::new(&pattern)?;
  let repl = convert_py_replacement(replacement);
  Ok(re.replace_all(content, repl.as_str()).into_owned())
}

pub const DEFAULT_SEPARATE_REPLACEMENT: &str = "\\1\n\n<details><summary>मूलम्</summary>\n\n\\2\n</details>\n\n";

fn sub_first_paren_group(pattern: &str, replacement: &str) -> String {
  // regex.sub(r"\(.+?\)", replacement, pattern) — replace all non-nested
  // parenthesised groups in the pattern STRING with the literal text.
  let re = Regex::new(r"\(.+?\)").unwrap();
  re.replace_all(pattern, replacement).into_owned()
}

/// Port of `transliterate_init_ids`.
pub fn transliterate_init_ids(
  content: &str,
  id_pattern: &str,
  source_script: &str,
  dest_script: &str,
) -> Result<String> {
  let re = FancyRegex::new(id_pattern)?;
  let mut ids: Vec<String> = Vec::new();
  let mut pos = 0usize;
  while pos < content.len() {
    let Some(m) = re.find_from_pos(content, pos)? else { break };
    let caps = re.captures_from_pos(content, m.start())?.unwrap();
    ids.push(caps.get(1).map(|g| g.as_str().to_string()).unwrap_or_default());
    pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
  }
  let mut id_counts: IndexMap<String, usize> = IndexMap::new();
  for id in &ids {
    *id_counts.entry(id.clone()).or_insert(0) += 1;
  }
  let mut content = content.to_string();
  for (id, count) in &id_counts {
    if *count != 2 {
      continue;
    }
    let particular = sub_first_paren_group(id_pattern, id);
    let transliterated = transliteration::transliterate(id, source_script, dest_script)?;
    let replacement_pat = sub_first_paren_group(id_pattern, &transliterated).replace(" *", "");
    let re2 = FancyRegex::new(&particular)?;
    if let Some(m) = re2.find(&content)? {
      let mut new_content = String::with_capacity(content.len());
      new_content.push_str(&content[..m.start()]);
      // The replacement string is a regex pattern itself in the Python
      // (it reuses pattern text like ॥ numbers ॥); insert it literally.
      new_content.push_str(&replacement_pat);
      new_content.push_str(&content[m.end()..]);
      content = new_content;
    }
  }
  Ok(content)
}

fn compile_patterns(patterns_seq: &[String]) -> Result<Vec<FancyRegex>> {
  patterns_seq.iter().map(|p| FancyRegex::new(p).map_err(MdError::from)).collect()
}

fn classify_run_for_wrappers(
  run_items: &[(usize, usize, String)],
  left_kind: &str,
  right_kind: &str,
  block_name: &str,
  avatarika_block_name: Option<&str>,
  avatarika_res: &[FancyRegex],
  leading_res: &[FancyRegex],
) -> Vec<String> {
  let Some(avatarika_block_name) = avatarika_block_name else {
    return vec![block_name.to_string(); run_items.len()];
  };
  let k = run_items.len();
  let raw_kinds: Vec<&str> = run_items
    .iter()
    .map(|(_, _, title)| {
      if avatarika_res.iter().any(|p| p.find(title).ok().flatten().is_some()) {
        "AV"
      } else if leading_res.iter().any(|p| p.find(title).ok().flatten().is_some()) {
        "LEAD"
      } else {
        "TIKA"
      }
    })
    .collect();
  if left_kind == "START"
    && (right_kind == "VP" || right_kind == "INC_VP")
    && raw_kinds.iter().any(|k| *k == "AV")
    && !run_items.iter().any(|(_, _, t)| mula_or_pada_re().find(t).ok().flatten().is_some())
  {
    return vec![avatarika_block_name.to_string(); k];
  }
  let mut labels: Vec<Option<String>> = raw_kinds
    .iter()
    .map(|rk| {
      if *rk == "TIKA" {
        Some(block_name.to_string())
      } else {
        None
      }
    })
    .collect();
  if right_kind == "VP" || right_kind == "INC_VP" {
    let mut idx = k as i64 - 1;
    while idx >= 0 && (raw_kinds[idx as usize] == "AV" || raw_kinds[idx as usize] == "LEAD") {
      labels[idx as usize] = Some(avatarika_block_name.to_string());
      idx -= 1;
    }
  }
  if left_kind == "START" {
    let mut idx = 0usize;
    while idx < k && (raw_kinds[idx] == "AV" || raw_kinds[idx] == "LEAD") {
      labels[idx] = Some(avatarika_block_name.to_string());
      idx += 1;
    }
  }
  for idx in (0..k.saturating_sub(1)).rev() {
    if labels[idx].is_none() && labels[idx + 1].as_deref() == Some(avatarika_block_name) {
      labels[idx] = Some(avatarika_block_name.to_string());
    }
  }
  labels
    .into_iter()
    .map(|l| l.unwrap_or_else(|| block_name.to_string()))
    .collect()
}

/// Port of `merge_adjacent_detail_wrappers`.
pub fn merge_adjacent_detail_wrappers(
  content: &str,
  wrapper_names: &[&str],
  skip_js_includes: bool,
) -> Result<String> {
  if content.is_empty() || !content.contains("<details") {
    return Ok(content.to_string());
  }
  let names: std::collections::HashSet<&str> = wrapper_names.iter().copied().collect();
  let mut content = content.to_string();
  loop {
    let det_blocks = common::parse_details(&content, None, skip_js_includes, false, false, false)?;
    let inc_spans = if skip_js_includes {
      common::get_js_include_spans(&content)
    } else {
      Vec::new()
    };
    let map = CharMap::new(&content);
    let mut changed = false;
    for i in 0..det_blocks.len().saturating_sub(1) {
      let (b1, b2) = (&det_blocks[i], &det_blocks[i + 1]);
      let t1 = b1.title.trim();
      let t2 = b2.title.trim();
      if !names.contains(t1) || t1 != t2 {
        continue;
      }
      let gap = slice_chars(&content, &map, b1.end, b2.start);
      if !gap.trim().is_empty() {
        continue;
      }
      if inc_spans.iter().any(|(s, e)| b1.end <= *s && *e <= b2.start) {
        continue;
      }
      let merged_inner = [b1.body_raw.trim(), b2.body_raw.trim()]
        .into_iter()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
      let attrs_part = if b1.attrs.is_empty() { String::new() } else { format!(" {}", b1.attrs) };
      let open_tag = format!("<details{attrs_part}><summary>{}</summary>", b1.title);
      let merged_blk = format!("{open_tag}\n\n{merged_inner}\n</details>");
      content = format!(
        "{}{}{}",
        slice_chars(&content, &map, 0, b1.start),
        merged_blk,
        slice_chars(&content, &map, b2.end, map.char_len())
      );
      changed = true;
      break;
    }
    if !changed {
      break;
    }
  }
  Ok(content)
}

#[derive(Debug, Clone)]
pub struct WrapOptions {
  pub block_name: String,
  pub exclude: Vec<String>,
  pub avatarika_block_name: Option<String>,
  pub avatarika_patterns: Vec<String>,
  pub leading_compatible_patterns: Vec<String>,
  pub skip_js_includes: bool,
  pub exclude_open_patterns: Vec<String>,
  pub vp_pattern: String,
  pub merge_adjacent_wrappers: bool,
}

impl Default for WrapOptions {
  fn default() -> Self {
    Self {
      block_name: "सर्वाष् टीकाः".to_string(),
      exclude: vec!["विश्वास-प्रस्तुतिः".to_string()],
      avatarika_block_name: None,
      avatarika_patterns: DEFAULT_AVATARIKA_PATTERNS.iter().map(|s| s.to_string()).collect(),
      leading_compatible_patterns: DEFAULT_LEADING_COMPATIBLE_PATTERNS.iter().map(|s| s.to_string()).collect(),
      skip_js_includes: true,
      exclude_open_patterns: Vec::new(),
      vp_pattern: "विश्वास-प्रस्तुति".to_string(),
      merge_adjacent_wrappers: false,
    }
  }
}

/// Port of `wrap_commentaries_in_details`.
pub fn wrap_commentaries_in_details(content: &str, opts: &WrapOptions) -> Result<String> {
  if content.is_empty() || !content.contains("<details") {
    return Ok(content.to_string());
  }
  let exclude_res = compile_patterns(&opts.exclude)?;
  let exclude_open_res = compile_patterns(&opts.exclude_open_patterns)?;
  let (avatarika_res, leading_res) = if opts.avatarika_block_name.is_some() {
    (
      compile_patterns(&opts.avatarika_patterns)?,
      compile_patterns(&opts.leading_compatible_patterns)?,
    )
  } else {
    (Vec::new(), Vec::new())
  };
  let vp_re = FancyRegex::new(&opts.vp_pattern)?;
  let map = CharMap::new(content);
  let inc_spans = if opts.skip_js_includes {
    common::get_js_include_spans(content)
  } else {
    Vec::new()
  };
  let det_blocks = common::parse_details(content, None, opts.skip_js_includes, false, false, false)?;
  if det_blocks.is_empty() {
    return Ok(content.to_string());
  }
  let det_spans: Vec<(usize, usize)> = det_blocks.iter().map(|b| (b.start, b.end)).collect();
  let body_start = match frontmatter_re().find(content)? {
    Some(m) if m.start() == 0 => content[..m.end()].chars().count(),
    _ => 0,
  };
  let mut wrapper_names: std::collections::HashSet<String> = std::collections::HashSet::new();
  wrapper_names.insert(opts.block_name.clone());
  if let Some(av) = &opts.avatarika_block_name {
    wrapper_names.insert(av.clone());
  }
  let top_inc_spans: Vec<(usize, usize)> = inc_spans
    .into_iter()
    .filter(|(s, e)| !det_spans.iter().any(|(ds, de)| *ds <= *s && *e <= *de))
    .collect();
  // items: (start, end, kind, title)
  let mut items: Vec<(usize, usize, String, String)> = Vec::new();
  for (s, e) in &top_inc_spans {
    let slice = slice_chars(content, &map, *s, *e);
    let open_tag_end = slice.find('>').map(|i| i + 1).unwrap_or_else(|| slice.len());
    let open_tag = &slice[..open_tag_end];
    let is_vp_inc = vp_re.find(open_tag).ok().flatten().is_some()
      || open_tag.contains("vishvAsa-prastutiH/")
      || open_tag.contains("sarva-prastutiH/");
    items.push((*s, *e, if is_vp_inc { "INC_VP" } else { "INC_OTHER" }.to_string(), String::new()));
  }
  for blk in &det_blocks {
    let title = blk.title.clone();
    let is_open = blk.attrs.to_lowercase().split_whitespace().any(|t| t == "open");
    let contains_vp = opts.avatarika_block_name.is_some()
      && (common::parse_details(&blk.body_raw, None, false, true, false, false)?
        .iter()
        .any(|child| child.title.contains("विश्वास-प्रस्तुति"))
        || Regex::new(r#"title=["'][^"']*विश्वास-प्रस्तुति"#).unwrap().is_match(&blk.body_raw));
    let is_excluded = wrapper_names.contains(&title)
      || exclude_res.iter().any(|p| p.find(&title).ok().flatten().is_some())
      || (is_open && exclude_open_res.iter().any(|p| p.find(&title).ok().flatten().is_some()))
      || contains_vp;
    let kind = if is_excluded {
      if vp_re.find(&title).ok().flatten().is_some() || contains_vp {
        "VP"
      } else {
        "EXCL"
      }
    } else {
      "DET"
    };
    items.push((blk.start, blk.end, kind.to_string(), title));
  }
  items.sort_by_key(|x| x.0);
  let n = items.len();
  let mut parts: Vec<String> = Vec::new();
  let mut pos_c = 0usize;
  let mut i = 0usize;
  while i < n {
    if items[i].2 != "DET" {
      parts.push(slice_chars(content, &map, pos_c, items[i].1));
      pos_c = items[i].1;
      i += 1;
      continue;
    }
    let mut j = i;
    while j + 1 < n
      && items[j + 1].2 == "DET"
      && slice_chars(content, &map, items[j].1, items[j + 1].0).trim().is_empty()
    {
      j += 1;
    }
    let left_kind: String = if i == 0 {
      if slice_chars(content, &map, body_start, items[i].0).trim().is_empty() {
        "START".to_string()
      } else {
        "SEP".to_string()
      }
    } else if !slice_chars(content, &map, items[i - 1].1, items[i].0).trim().is_empty() {
      "SEP".to_string()
    } else {
      items[i - 1].2.clone()
    };
    let right_kind: String = if j + 1 == n {
      if slice_chars(content, &map, items[j].1, map.char_len()).trim().is_empty() {
        "END".to_string()
      } else {
        "SEP".to_string()
      }
    } else if !slice_chars(content, &map, items[j].1, items[j + 1].0).trim().is_empty() {
      "SEP".to_string()
    } else {
      items[j + 1].2.clone()
    };
    let run_items: Vec<(usize, usize, String)> = (i..=j).map(|k| (items[k].0, items[k].1, items[k].3.clone())).collect();
    let labels = classify_run_for_wrappers(
      &run_items,
      &left_kind,
      &right_kind,
      &opts.block_name,
      opts.avatarika_block_name.as_deref(),
      &avatarika_res,
      &leading_res,
    );
    let mut wrapped_chunks: Vec<String> = Vec::new();
    let mut sub_start = 0usize;
    while sub_start < run_items.len() {
      let sub_label = &labels[sub_start];
      let mut sub_end = sub_start;
      while sub_end + 1 < run_items.len() && &labels[sub_end + 1] == sub_label {
        sub_end += 1;
      }
      let inner: Vec<String> = (sub_start..=sub_end)
        .map(|k| slice_chars(content, &map, run_items[k].0, run_items[k].1))
        .collect();
      wrapped_chunks.push(format!(
        "<details><summary>{sub_label}</summary>\n\n{}\n</details>",
        inner.join("\n\n")
      ));
      sub_start = sub_end + 1;
    }
    parts.push(slice_chars(content, &map, pos_c, items[i].0));
    parts.push(wrapped_chunks.join("\n\n"));
    pos_c = items[j].1;
    i = j + 1;
  }
  parts.push(slice_chars(content, &map, pos_c, map.char_len()));
  let mut result = parts.concat();
  if opts.merge_adjacent_wrappers {
    let names: Vec<&str> = wrapper_names.iter().map(|s| s.as_str()).collect();
    result = merge_adjacent_detail_wrappers(&result, &names, opts.skip_js_includes)?;
  }
  Ok(result)
}

/// Port of `wrap_vedic_details`.
pub fn wrap_vedic_details(content: &str) -> Result<String> {
  let opts = WrapOptions {
    block_name: "सर्वाष् टीकाः".to_string(),
    exclude: vec![
      "विश्वास-प्रस्तुति".to_string(),
      "^विनियोगसङ्ग्रहः$".to_string(),
      "^Summary\\b".to_string(),
    ],
    avatarika_block_name: Some("सर्वा अवतारिकाः".to_string()),
    skip_js_includes: true,
    exclude_open_patterns: vec!["^विश्वास-टिप्पनी".to_string()],
    ..Default::default()
  };
  wrap_commentaries_in_details(content, &opts)
}

/// Port of `collapse_details_to_end`.
pub fn collapse_details_to_end(
  content: &str,
  title: &str,
  title_pattern: Option<&str>,
  separator: &str,
) -> Result<String> {
  if !content.contains("<details") {
    return Ok(content.to_string());
  }
  let pattern_owned;
  let pattern = match title_pattern {
    Some(p) => p,
    None => {
      pattern_owned = regex::escape(title);
      &pattern_owned
    }
  };
  let re = FancyRegex::new(pattern)?;
  let map = CharMap::new(content);
  let mut matched_spans: Vec<(usize, usize)> = Vec::new();
  let mut bodies: Vec<String> = Vec::new();
  for (start, end, detail_title, body) in common::parse_top_level_details(content, false)? {
    let is_match = re
      .captures(&detail_title)?
      .map(|caps| caps.get(0).map(|m| m.start() == 0 && m.end() == detail_title.len()).unwrap_or(false))
      .unwrap_or(false);
    if !is_match {
      continue;
    }
    bodies.push(body);
    matched_spans.push((start, end));
  }
  if matched_spans.is_empty() {
    return Ok(content.to_string());
  }
  if matched_spans.len() == 1
    && slice_chars(content, &map, matched_spans[0].1, map.char_len()).trim().is_empty()
  {
    return Ok(content.to_string());
  }
  let mut segments: Vec<String> = Vec::new();
  let mut pos_c = 0usize;
  for (start, end) in &matched_spans {
    segments.push(slice_chars(content, &map, pos_c, *start));
    pos_c = *end;
  }
  segments.push(slice_chars(content, &map, pos_c, map.char_len()));
  let segments: Vec<String> = segments
    .iter()
    .map(|s| s.trim_matches('\n').to_string())
    .filter(|s| !s.trim().is_empty())
    .collect();
  let merged = Detail::new(
    Some(title.to_string()),
    bodies.iter().filter(|b| !b.is_empty()).cloned().collect::<Vec<_>>().join(separator),
  )
  .to_md_html(None)?;
  let new_content = segments.join(separator);
  if !new_content.trim().is_empty() {
    Ok(format!("{new_content}{separator}{merged}\n"))
  } else {
    Ok(format!("{merged}\n"))
  }
}

/// Port of `extract_prastuti_incipit`.
pub fn extract_prastuti_incipit(
  body: &str,
  num_words: usize,
  target_title_length: usize,
  strip_svaras: bool,
) -> Result<String> {
  let gloss_re = Regex::new(r"\+\+\+\((?:[^()]|\([^()]*\))*?\)\+\+\+").unwrap();
  let mut cleaned = gloss_re.replace_all(body, "").into_owned();
  if strip_svaras {
    cleaned = Regex::new(r"\[\[[^\]|]*\|([^\]]*)\]\]").unwrap().replace_all(&cleaned, "$1").into_owned();
    cleaned = Regex::new(r"(?s)\+\+\+.*?\+\+\+").unwrap().replace_all(&cleaned, "").into_owned();
    cleaned = Regex::new(r"<[^>]+>").unwrap().replace_all(&cleaned, " ").into_owned();
    cleaned = crate::brahmic::remove_svaras(&cleaned);
    cleaned = Regex::new(r"[\u1CD0-\u1CFF\u0951-\u0954\uA8E0-\uA8FF\u093C]+")
      .unwrap()
      .replace_all(&cleaned, "")
      .into_owned();
  }
  let incipit = metadata_helper::title_from_text(&cleaned, num_words, Some(target_title_length), None, true, Some("devanagari"))?
    .unwrap_or_default();
  if strip_svaras {
    return Ok(incipit.replace(['[', ']'], "").trim().to_string());
  }
  Ok(incipit)
}

fn dev_digits_translate(s: &str) -> String {
  transliteration::transliterate_digits(s, "devanagari")
}

/// Port of `add_verse_ids_to_prastuti`.
#[allow(clippy::too_many_arguments)]
pub fn add_verse_ids_to_prastuti(
  content: &str,
  base_title: &str,
  num_words: usize,
  target_title_length: usize,
  include_incipit: bool,
  replace_existing: bool,
  sequential_ids: bool,
  strip_svaras: bool,
  preserve_paren_pattern: Option<&str>,
) -> Result<String> {
  if content.is_empty() || !content.contains(base_title) {
    return Ok(content.to_string());
  }
  let verse_num_re = FancyRegex::new(concat!(
    r"(?:॥[ \t]*॥[ \t]*([०-९0-9]+(?:[,।\.][०-९0-9]+)*)(?:च्द्|एफ़|एफ्|एf|cd|ef)[।॥]?|",
    r"॥[ \t]*((?:[\u0905-\u0939]\.[ \t]*)?[०-९0-9](?:[०-९0-9]|[\.:।\- \t]+(?=[०-९0-9]))*[:?]?)(?:[ \t]*-)?[ \t]*(?:॥|।|$|\([^)\n]*\)|\+\+\+|ॐ)|",
    r"(?:[।]|[ \t])[ \t]*([०-९0-9](?:[०-९0-9]|[\.:।\-]+(?=[०-९0-9]))*[:?]?)[ \t]*॥)"
  ))?;
  let preserve_re = match preserve_paren_pattern {
    Some(p) => Some(FancyRegex::new(p)?),
    None => None,
  };
  let escaped_base = regex::escape(base_title);
  let any_vp_re = FancyRegex::new(&format!(r"^{}(?:\s*-\s*.*|\s+\([^)]*\))?$", escaped_base)).unwrap();
  let existing_re = if replace_existing {
    FancyRegex::new(&format!(r"^{}(?:\s*-\s*.*|\s+\([^)]*\))?$", escaped_base)).unwrap()
  } else if sequential_ids || preserve_re.is_some() {
    FancyRegex::new(&format!(r"^{}(?:\s+\([^)]*\))?$", escaped_base)).unwrap()
  } else {
    FancyRegex::new(&format!(r"^{}$", escaped_base)).unwrap()
  };
  let fullmatch = |re: &FancyRegex, text: &str| -> bool {
    re.captures(text)
      .ok()
      .flatten()
      .map(|caps| caps.get(0).map(|m| m.start() == 0 && m.end() == text.len()).unwrap_or(false))
      .unwrap_or(false)
  };
  let spans = common::parse_details(content, None, true, false, false, true)?;
  if spans.is_empty() {
    return Ok(content.to_string());
  }
  let matching_indices: Vec<usize> = spans
    .iter()
    .enumerate()
    .filter(|(_, blk)| fullmatch(&any_vp_re, &blk.title))
    .map(|(i, _)| i)
    .collect();
  let mut seq_pos_by_span: HashMap<usize, usize> = HashMap::new();
  for (ord_idx, span_idx) in matching_indices.iter().enumerate() {
    seq_pos_by_span.insert(*span_idx, ord_idx);
  }
  let width = if matching_indices.len() >= 100 { 3 } else { 2 };
  let map = CharMap::new(content);
  let mut parts: Vec<String> = Vec::new();
  let mut pos_c = 0usize;
  for (span_idx, blk) in spans.iter().enumerate() {
    parts.push(slice_chars(content, &map, pos_c, blk.start));
    let mut block = blk.raw.clone();
    let stripped_title = blk.title.clone();
    if fullmatch(&existing_re, &stripped_title) {
      let mut vid: Option<String> = None;
      if sequential_ids {
        let n = seq_pos_by_span[&span_idx] + 1;
        vid = Some(dev_digits_translate(&format!("{n:0width$}", width = width)));
      } else {
        // verse numbers from body: last match's first non-empty group
        let mut nums: Vec<String> = Vec::new();
        let mut pos = 0usize;
        while pos < blk.body.len() {
          let Some(m) = verse_num_re.find_from_pos(&blk.body, pos)? else { break };
          let caps = verse_num_re.captures_from_pos(&blk.body, m.start())?.unwrap();
          let g = |i: usize| caps.get(i).map(|x| x.as_str().to_string()).unwrap_or_default();
          let chosen = {
            let a = g(1);
            let b = g(2);
            let c = g(3);
            if !a.is_empty() { a } else if !b.is_empty() { b } else { c }
          };
          nums.push(chosen);
          pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
        }
        if let Some(last) = nums.last() {
          let mut v = Regex::new(r"\s+").unwrap().replace_all(last, "").into_owned();
          v = v.replace('।', ".").replace(',', ".").replace('-', ".");
          v = v.trim_end_matches('.').to_string();
          v = dev_digits_translate(&v);
          if v.ends_with(':') {
            v = format!("{}.१", &v[..v.len() - 1]);
          }
          vid = Some(v);
        }
      }
      if let Some(vid) = vid {
        if !vid.is_empty() {
          let mut suffix = vid.clone();
          if include_incipit {
            let incipit = extract_prastuti_incipit(&blk.body, num_words, target_title_length, strip_svaras)?;
            if !incipit.is_empty() {
              suffix = format!("{vid} {incipit}");
            }
          }
          if let Some(pre) = &preserve_re {
            let mut extras: Vec<String> = Vec::new();
            {
              let mut pos = 0usize;
              while pos < stripped_title.len() {
                let next = pre.captures_from_pos(&stripped_title, pos);
                let caps = match next {
                  Ok(Some(c)) => c,
                  _ => break,
                };
                let value = if caps.len() > 1 {
                  caps.get(1).map(|g| g.as_str().to_string())
                } else {
                  caps.get(0).map(|g| g.as_str().to_string())
                };
                if let Some(v) = value {
                  extras.push(v);
                }
                let m0 = caps.get(0).unwrap();
                pos = if m0.end() > m0.start() { m0.end() } else { m0.start() + 1 };
              }
            }
            let extra = extras.join(" ");
            if !extra.is_empty() {
              suffix = format!("{suffix} {extra}");
            }
          }
          let new_summary = format!("{base_title} - {suffix}");
          let sum_hdr = slice_chars(content, &map, blk.open_end, blk.body_start);
          let (new_hdr) = match (sum_hdr.find('>'), sum_hdr.rfind("</")) {
            (Some(gt), Some(lt)) => format!("{}{new_summary}{}", &sum_hdr[..=gt], &sum_hdr[lt..]),
            _ => format!("<summary>{new_summary}</summary>"),
          };
          block = format!(
            "{}{}{}{}",
            slice_chars(content, &map, blk.start, blk.open_end),
            new_hdr,
            blk.body_raw,
            slice_chars(content, &map, blk.close_start, blk.end)
          );
        }
      }
    }
    parts.push(block);
    pos_c = blk.end;
  }
  parts.push(slice_chars(content, &map, pos_c, map.char_len()));
  Ok(parts.concat())
}

#[derive(Debug, Clone, PartialEq)]
pub struct PrastutiItem {
  pub kind: String, // INLINE_VP | EXT_VP
  pub start: usize,
  pub end: usize,
  pub title: String,
  pub url: String,
  pub body: String,
  pub inline_idx: Option<usize>,
  pub top_idx: usize,
}

/// Port of `iter_prastuti_sequence`.
pub fn iter_prastuti_sequence(
  content: &str,
  base_title: &str,
  include_url_substrings: &[&str],
) -> Result<Vec<PrastutiItem>> {
  if content.is_empty() {
    return Ok(Vec::new());
  }
  let escaped_base = regex::escape(base_title);
  let vp_title_re = FancyRegex::new(&format!(r"^{}(?:\s*-\s*.*|\s+\([^)]*\))?$", escaped_base)).unwrap();
  let title_attr_re = FancyRegex::new(r#"(?i)\btitle=(["'])(.*?)\1"#).unwrap();
  let url_attr_re = FancyRegex::new(r#"(?i)\burl=(["'])(.*?)\1"#).unwrap();
  let det_spans = common::parse_top_level_details(content, true)?;
  let raw_inc_spans = common::get_js_include_spans(content);
  let top_inc_spans: Vec<(usize, usize)> = raw_inc_spans
    .into_iter()
    .filter(|(s, e)| !det_spans.iter().any(|(ds, de, _, _)| *ds <= *s && *e <= *de))
    .collect();
  let map = CharMap::new(content);
  let mut raw_items: Vec<(usize, usize, String, String, String, String)> = Vec::new();
  for (s, e, title, body) in &det_spans {
    let st = title.trim().to_string();
    let is_match = vp_title_re
      .captures(&st)?
      .map(|caps| caps.get(0).map(|m| m.start() == 0 && m.end() == st.len()).unwrap_or(false))
      .unwrap_or(false);
    if is_match {
      raw_items.push((*s, *e, "INLINE_VP".to_string(), st, String::new(), body.clone()));
    }
  }
  for (s, e) in &top_inc_spans {
    let slice = slice_chars(content, &map, *s, *e);
    let open_tag_end = slice.find('>').map(|i| i + 1).unwrap_or(slice.len());
    let open_tag = &slice[..open_tag_end];
    let t_attr = title_attr_re.captures(open_tag).ok().flatten().and_then(|c| c.get(2)).map(|g| g.as_str().trim().to_string()).unwrap_or_default();
    let u_attr = url_attr_re.captures(open_tag).ok().flatten().and_then(|c| c.get(2)).map(|g| g.as_str().trim().to_string()).unwrap_or_default();
    let is_tika_or_av = t_attr.contains("सर्वाष् टीकाः")
      || t_attr.contains("सर्वा अवतारिकाः")
      || u_attr.contains("/sarvASh_TIkAH/");
    if is_tika_or_av {
      continue;
    }
    if t_attr.contains(base_title) || include_url_substrings.iter().any(|sub| u_attr.contains(sub)) {
      let title = if t_attr.is_empty() { base_title.to_string() } else { t_attr };
      raw_items.push((*s, *e, "EXT_VP".to_string(), title, u_attr, String::new()));
    }
  }
  raw_items.sort_by_key(|x| x.0);
  let mut items: Vec<PrastutiItem> = Vec::new();
  let mut inline_idx = 0usize;
  for (top_idx, (s, e, kind, title, url, body)) in raw_items.into_iter().enumerate() {
    if kind == "INLINE_VP" {
      items.push(PrastutiItem {
        kind,
        start: s,
        end: e,
        title,
        url,
        body,
        inline_idx: Some(inline_idx),
        top_idx,
      });
      inline_idx += 1;
    } else {
      items.push(PrastutiItem {
        kind,
        start: s,
        end: e,
        title,
        url,
        body,
        inline_idx: None,
        top_idx,
      });
    }
  }
  Ok(items)
}

/// Port of `find_interleaved_includes_in_vp_span`.
pub fn find_interleaved_includes_in_vp_span(
  content: &str,
  start_inline_idx: i64,
  end_inline_idx: i64,
  base_title: &str,
  include_url_substrings: &[&str],
) -> Result<Vec<PrastutiItem>> {
  if start_inline_idx > end_inline_idx {
    return Err(MdError::msg(format!(
      "start_inline_idx ({start_inline_idx}) > end_inline_idx ({end_inline_idx})"
    )));
  }
  let seq = iter_prastuti_sequence(content, base_title, include_url_substrings)?;
  let inline_items: Vec<&PrastutiItem> = seq.iter().filter(|it| it.kind == "INLINE_VP").collect();
  if start_inline_idx < 0 || end_inline_idx as usize >= inline_items.len() {
    return Err(MdError::msg(format!(
      "Inline VP range {start_inline_idx}..{end_inline_idx} out of bounds (count={})",
      inline_items.len()
    )));
  }
  let lo = inline_items[start_inline_idx as usize].top_idx;
  let hi = inline_items[end_inline_idx as usize].top_idx;
  Ok(seq
    .into_iter()
    .filter(|it| it.kind == "EXT_VP" && lo < it.top_idx && it.top_idx < hi)
    .collect())
}

pub enum VpSegment {
  InlineRun(usize, usize),
  Ext(PrastutiItem),
}

/// Port of `split_vp_span_by_ext_includes`.
pub fn split_vp_span_by_ext_includes(
  content: &str,
  start_inline_idx: i64,
  end_inline_idx: i64,
  base_title: &str,
  include_url_substrings: &[&str],
) -> Result<Vec<VpSegment>> {
  if start_inline_idx > end_inline_idx {
    return Err(MdError::msg(format!(
      "start_inline_idx ({start_inline_idx}) > end_inline_idx ({end_inline_idx})"
    )));
  }
  let seq = iter_prastuti_sequence(content, base_title, include_url_substrings)?;
  let inline_items: Vec<&PrastutiItem> = seq.iter().filter(|it| it.kind == "INLINE_VP").collect();
  if start_inline_idx < 0 || end_inline_idx as usize >= inline_items.len() {
    return Err(MdError::msg(format!(
      "Inline VP range {start_inline_idx}..{end_inline_idx} out of bounds (count={})",
      inline_items.len()
    )));
  }
  let lo = inline_items[start_inline_idx as usize].top_idx;
  let hi = inline_items[end_inline_idx as usize].top_idx;
  let mut segments: Vec<VpSegment> = Vec::new();
  let mut run_start: Option<usize> = None;
  let mut run_end: Option<usize> = None;
  for it in &seq[lo..=hi] {
    if it.kind == "INLINE_VP" {
      let idx = it.inline_idx.unwrap();
      if run_start.is_none() {
        run_start = Some(idx);
      }
      run_end = Some(idx);
    } else {
      if let (Some(rs), Some(re)) = (run_start, run_end) {
        segments.push(VpSegment::InlineRun(rs, re));
        run_start = None;
        run_end = None;
      }
      segments.push(VpSegment::Ext(it.clone()));
    }
  }
  if let (Some(rs), Some(re)) = (run_start, run_end) {
    segments.push(VpSegment::InlineRun(rs, re));
  }
  Ok(segments)
}

fn parse_unicode_int(s: &str) -> Option<i64> {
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

/// Port of `move_detail_to_matching_file`.
#[allow(clippy::too_many_arguments)]
pub fn move_detail_to_matching_file(
  dest_dir: &str,
  source_file: &str,
  dest_id_maker: Option<&dyn Fn(&MdFile) -> Option<String>>,
  dest_pattern: Option<&str>,
  dest_title_pattern: &str,
  source_pattern: &str,
  overwrite_pattern: Option<&str>,
  overwrite_mode: Option<&str>,
  dry_run: bool,
  source_title_id_pattern: Option<&str>,
  dest_body_pattern: Option<&str>,
) -> Result<()> {
  let mut source_md = MdFile::new(source_file.to_string(), None);
  let (_, mut source_content) = source_md.read()?;
  let source_match_map: IndexMap<i64, String> = if let Some(pat) = source_title_id_pattern {
    common::get_detail_int_map(&source_content, pat, false, false)?
      .into_iter()
      .map(|(k, v)| (k, v.block.raw))
      .collect()
  } else {
    crate::content_processor::get_quasi_section_int_map(&source_content, source_pattern, false)?
      .into_iter()
      .map(|(k, v)| (k, v.full))
      .collect()
  };
  let dest_md_files = crate::library::get_md_files_from_path(dest_dir, "**/*.md", None)?;
  let default_maker = |md_file: &MdFile| -> Option<String> {
    arrangement::get_sub_path_id(&md_file.file_path.replace(dest_dir, "")).ok().flatten()
  };
  for md_file in &dest_md_files {
    let mut md_file = md_file.clone();
    let index_str_owned;
    let index_str: &str = match dest_id_maker {
      Some(f) => match f(&md_file) {
        Some(s) => {
          index_str_owned = s;
          &index_str_owned
        }
        None => continue,
      },
      None => match default_maker(&md_file) {
        Some(s) => {
          index_str_owned = s;
          &index_str_owned
        }
        None => continue,
      },
    };
    let Some(index) = parse_unicode_int(index_str) else { continue };
    let Some(inserted_html) = source_match_map.get(&index).cloned() else { continue };
    let (_, mut dest_content) = md_file.read()?;
    if let Some(overwrite_pat) = overwrite_pattern {
      let re = FancyRegex::new(overwrite_pat)?;
      let matches: Vec<String> = {
        let mut v = Vec::new();
        let mut pos = 0usize;
        while pos < dest_content.len() {
          let Some(m) = re.find_from_pos(&dest_content, pos)? else { break };
          v.push(m.as_str().to_string());
          pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
        }
        v
      };
      if !matches.is_empty() {
        match overwrite_mode {
          None => continue,
          Some("overwrite") => {
            dest_content = dest_content.replace(&matches[0], &inserted_html);
          }
          Some("append") => {
            dest_content = dest_content.replace(&matches[0], &format!("{}\n\n{}", matches[0], inserted_html));
          }
          _ => {}
        }
      }
    } else if dest_pattern.is_none() {
      let body_re = match dest_body_pattern {
        Some(p) => Some(FancyRegex::new(p)?),
        None => None,
      };
      let anchor_blocks: Vec<DetailBlock> = common::parse_details(&dest_content, Some(dest_title_pattern), false, false, true, false)?
        .into_iter()
        .filter(|b| match &body_re {
          None => true,
          Some(re) => re.find(&b.body).ok().flatten().is_some(),
        })
        .collect();
      let Some(anchor) = anchor_blocks.last() else { continue };
      let map = CharMap::new(&dest_content);
      dest_content = format!(
        "{}{}{}",
        slice_chars(&dest_content, &map, 0, anchor.end),
        format!("\n\n{inserted_html}"),
        slice_chars(&dest_content, &map, anchor.end, map.char_len())
      );
    } else {
      let re = FancyRegex::new(dest_pattern.unwrap())?;
      let mut last_match: Option<String> = None;
      let mut pos = 0usize;
      while pos < dest_content.len() {
        let Some(m) = re.find_from_pos(&dest_content, pos)? else { break };
        last_match = Some(m.as_str().to_string());
        pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
      }
      let Some(dest_match) = last_match else { continue };
      dest_content = dest_content.replace(&dest_match, &format!("{dest_match}\n\n{inserted_html}"));
    }
    md_file.replace_content_metadata(Some(&dest_content), None, dry_run, false)?;
    source_content = source_content.replace(&inserted_html, "");
  }
  source_md.replace_content_metadata(Some(&source_content), None, dry_run, false)
}

/// Port of `upsert_detail_before_anchor`.
pub fn upsert_detail_before_anchor(
  md_text: &str,
  summary_title: &str,
  body_text: &str,
  anchor_title: &str,
  fallback_position: &str,
) -> Result<String> {
  if fallback_position != "start" && fallback_position != "end" {
    return Err(MdError::msg(format!("Unsupported fallback_position: {fallback_position:?}")));
  }
  let (fm, body) = match frontmatter_re().find(md_text)? {
    Some(m) if m.start() == 0 => (
      md_text[..m.end()].to_string(),
      md_text[m.end()..].to_string(),
    ),
    _ => (String::new(), md_text.to_string()),
  };
  let map = CharMap::new(&body);
  let mut kept_parts: Vec<String> = Vec::new();
  let mut pos_c = 0usize;
  for (b_start, b_end, b_title, _body) in common::parse_top_level_details(&body, false)? {
    kept_parts.push(slice_chars(&body, &map, pos_c, b_start));
    if b_title.trim() == summary_title {
      let mut trail = b_end;
      let body_chars: Vec<char> = body.chars().collect();
      while trail < body_chars.len() && matches!(body_chars[trail], ' ' | '\t' | '\n' | '\r') {
        trail += 1;
      }
      pos_c = trail;
    } else {
      kept_parts.push(slice_chars(&body, &map, b_start, b_end));
      pos_c = b_end;
    }
  }
  kept_parts.push(slice_chars(&body, &map, pos_c, map.char_len()));
  let cleaned_body = kept_parts.concat().trim_matches('\n').to_string();
  let body_s = body_text.trim();
  let new_body: String = if body_s.is_empty() {
    cleaned_body.clone()
  } else {
    let new_blk = format!("<details><summary>{summary_title}</summary>\n\n{body_s}\n</details>");
    let blocks_after = common::parse_top_level_details(&cleaned_body, false)?;
    let anchor_pos = blocks_after.iter().find(|(_, _, t, _)| t.trim() == anchor_title).map(|(s, _, _, _)| *s);
    let cleaned_map = CharMap::new(&cleaned_body);
    if let Some(anchor_pos) = anchor_pos {
      let prefix = slice_chars(&cleaned_body, &cleaned_map, 0, anchor_pos);
      let suffix = slice_chars(&cleaned_body, &cleaned_map, anchor_pos, cleaned_map.char_len());
      let prefix_part = if prefix.trim().is_empty() {
        String::new()
      } else {
        format!("{}\n\n", prefix.trim_end_matches('\n'))
      };
      format!("{prefix_part}{new_blk}\n\n{}", suffix.trim_start_matches('\n'))
    } else if fallback_position == "start" {
      if let Some((first_s, _, _, _)) = blocks_after.first() {
        let prefix = slice_chars(&cleaned_body, &cleaned_map, 0, *first_s);
        let suffix = slice_chars(&cleaned_body, &cleaned_map, *first_s, cleaned_map.char_len());
        let prefix_part = if prefix.trim().is_empty() {
          String::new()
        } else {
          format!("{}\n\n", prefix.trim_end_matches('\n'))
        };
        format!("{prefix_part}{new_blk}\n\n{}", suffix.trim_start_matches('\n'))
      } else if !cleaned_body.trim().is_empty() {
        format!("{new_blk}\n\n{}", cleaned_body.trim_start_matches('\n'))
      } else {
        new_blk
      }
    } else if !cleaned_body.trim().is_empty() {
      format!("{}\n\n{new_blk}", cleaned_body.trim_end_matches('\n'))
    } else {
      new_blk
    }
  };
  if !fm.is_empty() {
    if !new_body.trim().is_empty() {
      return Ok(format!("{}\n\n{}\n", fm.trim_end(), new_body.trim()));
    }
    return Ok(format!("{}\n", fm.trim_end()));
  }
  if new_body.trim().is_empty() {
    return Ok(String::new());
  }
  let trailing = if md_text.ends_with('\n') { "\n" } else { "" };
  Ok(format!("{}{trailing}", new_body.trim()))
}

/// Port of `reorder_cluster_details_before_anchor`.
pub fn reorder_cluster_details_before_anchor(
  body_text: &str,
  titles_before: &[&str],
  anchor_title: &str,
  cluster_boundary_prefix: &str,
  wrapper_title: &str,
) -> Result<String> {
  let move_set: std::collections::HashSet<&str> = titles_before.iter().copied().collect();
  fn reorder_sequence(seq_items: &[(String, String)], anchor_title: &str, move_set: &std::collections::HashSet<&str>) -> String {
    let anchor_idx = seq_items.iter().position(|(t, _)| t == anchor_title);
    let Some(anchor_idx) = anchor_idx else {
      return seq_items.iter().map(|(_, r)| r.as_str()).collect::<Vec<_>>().join("\n\n");
    };
    let moved: Vec<String> = seq_items
      .iter()
      .enumerate()
      .filter(|(idx, (t, _))| move_set.contains(t.as_str()) && *idx > anchor_idx)
      .map(|(_, (_, r))| r.clone())
      .collect();
    if moved.is_empty() {
      return seq_items.iter().map(|(_, r)| r.as_str()).collect::<Vec<_>>().join("\n\n");
    }
    let mut rebuilt: Vec<String> = Vec::new();
    for (idx, (t, raw)) in seq_items.iter().enumerate() {
      if move_set.contains(t.as_str()) && idx > anchor_idx {
        continue;
      }
      if idx == anchor_idx {
        rebuilt.extend(moved.iter().cloned());
      }
      rebuilt.push(raw.clone());
    }
    rebuilt.join("\n\n")
  }
  fn reorder_wrapped(
    blk: &DetailBlock,
    anchor_title: &str,
    move_set: &std::collections::HashSet<&str>,
  ) -> Result<String> {
    let inner_items = common::split_details_and_gaps(&blk.body, false, false)?;
    if inner_items.iter().any(|(b, seg)| b.is_none() && !seg.trim().is_empty()) {
      return Ok(blk.raw.trim().to_string());
    }
    let child_seq: Vec<(String, String)> = inner_items
      .iter()
      .filter_map(|(b, _)| b.as_ref().map(|b| (b.title.clone(), b.raw.trim().to_string())))
      .collect();
    let rebuilt_body = reorder_sequence(&child_seq, anchor_title, move_set);
    if rebuilt_body == blk.body.trim() {
      return Ok(blk.raw.trim().to_string());
    }
    let header: String = blk.raw.chars().take(blk.body_start - blk.start).collect();
    Ok(format!("{header}\n\n{rebuilt_body}\n</details>"))
  }
  let items = common::split_details_and_gaps(body_text, false, false)?;
  let mut out: Vec<String> = Vec::new();
  let mut cluster: Vec<(String, String)> = Vec::new();
  let mut flush = |cluster: &mut Vec<(String, String)>, out: &mut Vec<String>| {
    if !cluster.is_empty() {
      out.push(reorder_sequence(cluster, anchor_title, &move_set));
      cluster.clear();
    }
  };
  for (blk_opt, seg) in &items {
    match blk_opt {
      None => {
        if !seg.trim().is_empty() {
          flush(&mut cluster, &mut out);
          out.push(seg.trim().to_string());
        }
      }
      Some(blk) => {
        if blk.title.starts_with(cluster_boundary_prefix) {
          flush(&mut cluster, &mut out);
          out.push(blk.raw.trim().to_string());
        } else if blk.title == wrapper_title {
          flush(&mut cluster, &mut out);
          out.push(reorder_wrapped(blk, anchor_title, &move_set)?);
        } else {
          cluster.push((blk.title.clone(), blk.raw.trim().to_string()));
        }
      }
    }
  }
  flush(&mut cluster, &mut out);
  Ok(out.into_iter().filter(|x| !x.trim().is_empty()).collect::<Vec<_>>().join("\n\n"))
}

#[allow(dead_code)]
fn _patterns_ref() -> &'static str {
  patterns::DEVANAGARI
}
