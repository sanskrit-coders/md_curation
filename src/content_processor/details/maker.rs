//! Port of `md_curation.content_processor.details.maker`.

use std::collections::HashMap;
use std::path::Path;

use fancy_regex::Regex as FancyRegex;
use indexmap::IndexMap;
use regex::Regex;

use crate::charmap::CharMap;
use crate::content_processor::details::common::{self, DetailBlock};
use crate::content_processor::details::model::Detail;
use crate::content_processor::details::transformer;
use crate::content_processor::{self, section_helper};
use crate::error::{MdError, Result};
use crate::file::{MdFile, Metadata};
use crate::sanskrit_text;
use crate::transliteration;
use crate::utils::patterns;

fn slice_chars(content: &str, map: &CharMap, s: usize, e: usize) -> String {
  content[map.byte_index(s)..map.byte_index(e)].to_string()
}

/// `_remap_source_matches` equivalent over string-valued maps.
fn remap_source_matches(
  source_map: &IndexMap<i64, String>,
  dest_matches: &[(String, String)], // (full, group1)
) -> IndexMap<i64, String> {
  if dest_matches.len() != source_map.len() {
    return source_map.clone();
  }
  let mut new_map: IndexMap<i64, String> = IndexMap::new();
  let mut successful = 0usize;
  for (dest_match, source_full) in dest_matches.iter().zip(source_map.values()) {
    let detected = sanscript::detect(&dest_match.1).as_str();
    let index_str = transliteration::transliterate(&dest_match.1, detected, "iast").unwrap_or_default();
    if index_str.is_empty() || !index_str.chars().all(|c| c.is_ascii_digit()) {
      continue;
    }
    if let Ok(index) = index_str.parse::<i64>() {
      new_map.insert(index, source_full.clone());
      successful += 1;
    }
  }
  if successful != source_map.len() {
    return source_map.clone();
  }
  new_map
}

/// How the source for `interleave_from_file` is located.
pub enum SourceSpec {
  Path(String),
  Callable(Box<dyn Fn(&str) -> Option<String>>),
}

/// Port of `interleave_from_file` (callers resolve a directory target to
/// an explicit file list via `library::get_md_files_from_path` first).
#[allow(clippy::too_many_arguments)]
pub fn interleave_from_file(
  md_files: Vec<MdFile>,
  source_file: SourceSpec,
  dest_pattern: &str,
  source_pattern: &str,
  detail_title: Option<&str>,
  use_dest_number: bool,
  overwrite: bool,
  dry_run: bool,
  dest_title_id_pattern: Option<&str>,
  source_title_id_pattern: Option<&str>,
) -> Result<()> {
  fn load_source(
    path: &str,
    source_pattern: &str,
    source_title_id_pattern: Option<&str>,
    use_dest_number: bool,
  ) -> Result<Option<(MdFile, String, IndexMap<i64, String>)>> {
    if !Path::new(path).exists() {
      return Ok(None);
    }
    let mut source_md = MdFile::new(path.to_string(), None);
    let (_, source_content) = source_md.read()?;
    let map: IndexMap<i64, String> = if let Some(pat) = source_title_id_pattern {
      common::get_detail_int_map(&source_content, pat, use_dest_number, false)?
        .into_iter()
        .map(|(k, v)| (k, v.block.raw))
        .collect()
    } else {
      content_processor::get_quasi_section_int_map(&source_content, source_pattern, use_dest_number)?
        .into_iter()
        .map(|(k, v)| (k, v.full))
        .collect()
    };
    Ok(Some((source_md, source_content, map)))
  }

  let mut missing_dest_indices: HashMap<i64, String> = HashMap::new();
  let source_is_callable = matches!(source_file, SourceSpec::Callable(_));
  let mut initial: Option<(MdFile, String, IndexMap<i64, String>)> = None;
  let mut cur_source_file = String::new();
  if !source_is_callable {
    if let SourceSpec::Path(p) = &source_file {
      cur_source_file = p.clone();
      initial = load_source(p, source_pattern, source_title_id_pattern, use_dest_number)?;
    }
  }
  for md_file in &md_files {
    let mut md_file = md_file.clone();
    let (mut source_md, mut source_content, mut source_match_map) = if source_is_callable {
      let callable = match &source_file {
        SourceSpec::Callable(f) => f,
        _ => unreachable!(),
      };
      let Some(cur) = callable(&md_file.file_path) else { continue };
      cur_source_file = cur.clone();
      match load_source(&cur, source_pattern, source_title_id_pattern, use_dest_number)? {
        Some(v) => v,
        None => continue,
      }
    } else {
      match &initial {
        Some((m, c, map)) => (m.clone(), c.clone(), map.clone()),
        None => {
          return Err(MdError::msg(format!(
            "source file does not exist: {cur_source_file}"
          )))
        }
      }
    };
    let (_, dest_content0) = md_file.read()?;
    let mut dest_content = dest_content0;
    // Destination matches as (full, group1) pairs.
    let dest_matches: Vec<(String, String)> = if let Some(pat) = dest_title_id_pattern {
      common::find_detail_captures_by_title_id(&dest_content, pat, false)?
        .into_iter()
        .map(|c| (c.block.raw, c.key))
        .collect()
    } else {
      let re = FancyRegex::new(dest_pattern)?;
      let mut out = Vec::new();
      let mut pos = 0usize;
      while pos < dest_content.len() {
        let Some(m) = re.find_from_pos(&dest_content, pos)? else { break };
        let caps = re.captures_from_pos(&dest_content, m.start())?.unwrap();
        let g1 = caps.get(1).map(|g| g.as_str().to_string()).unwrap_or_default();
        out.push((m.as_str().to_string(), g1));
        pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
      }
      out
    };
    if use_dest_number {
      source_match_map = remap_source_matches(&source_match_map, &dest_matches);
    }
    for (dest_full, dest_g1) in &dest_matches {
      let detected = sanscript::detect(dest_g1).as_str();
      let index_str = transliteration::transliterate(dest_g1, detected, "iast").unwrap_or_default();
      if index_str.is_empty() || !index_str.chars().all(|c| c.is_ascii_digit()) {
        continue;
      }
      let Ok(index) = index_str.parse::<i64>() else { continue };
      let Some(source_text) = source_match_map.get(&index).cloned() else {
        missing_dest_indices.insert(index, dest_full.clone());
        continue;
      };
      let inserted_html = match detail_title {
        Some(title) => {
          let detail_params = if title == "विश्वास-प्रसुतिः" { " open" } else { "" };
          format!("\n<details{detail_params}><summary>{title} - {dest_g1}</summary>\n\n{source_text}\n</details>\n")
        }
        None => source_text.trim().to_string(),
      };
      if !overwrite {
        dest_content = dest_content.replace(dest_full.as_str(), &format!("{dest_full}\n\n{inserted_html}"));
      } else {
        dest_content = dest_content.replace(dest_full.as_str(), &inserted_html);
      }
      dest_content = common::normalize_spaces(&dest_content);
      source_content = source_content.replace(&source_text, "");
      source_content = common::normalize_spaces(&source_content);
    }
    md_file.replace_content_metadata(Some(&dest_content), None, dry_run, false)?;
    if source_content.trim().is_empty() && !dest_content.trim().is_empty() {
      if !dry_run {
        std::fs::remove_file(&cur_source_file)?;
      }
    } else {
      source_md.replace_content_metadata(Some(&source_content), None, dry_run, false)?;
    }
  }
  let _ = missing_dest_indices;
  Ok(())
}

fn split_frontmatter(content: &str) -> (String, String) {
  let re = FancyRegex::new(r"\A(?:\+\+\+.*?\n\+\+\+|---.*?\n---)(?:\r?\n)*").unwrap();
  // DOTALL needed: enable via (?s) prefix — rebuild pattern with flag.
  let re = FancyRegex::new(r"(?s)\A(?:\+\+\+.*?\n\+\+\+|---.*?\n---)(?:\r?\n)*").unwrap();
  let _ = re.clone();
  match FancyRegex::new(r"(?s)\A(?:\+\+\+.*?\n\+\+\+|---.*?\n---)(?:\r?\n)*").unwrap().find(content) {
    Ok(Some(m)) if m.start() == 0 => {
      (content[..m.end()].to_string(), content[m.end()..].to_string())
    }
    _ => (String::new(), content.to_string()),
  }
}

/// Port of `pattern_to_details`.
pub fn pattern_to_details(
  content: &str,
  title: &str,
  pattern: &str,
  content_group: usize,
  title_suffix_group: Option<usize>,
  attributes_str: Option<&str>,
  skip_existing_details: bool,
  skip_js_includes: bool,
  merge_adjacent: bool,
) -> Result<String> {
  let (fm, body) = split_frontmatter(content);
  let re = FancyRegex::new(pattern)?;
  let body = common::transform_outside_spans(
    &body,
    &|gap: &str| -> String {
      let mut out = String::new();
      let mut last = 0usize;
      let mut pos = 0usize;
      while pos < gap.len() {
        let Ok(Some(m)) = re.find_from_pos(gap, pos) else { break };
        let caps = match re.captures_from_pos(gap, m.start()) {
          Ok(Some(c)) => c,
          _ => break,
        };
        let mut local_title = title.to_string();
        if let Some(sg) = title_suffix_group {
          let suffix = caps.get(sg).map(|g| g.as_str()).unwrap_or("");
          local_title = format!("{title} - {suffix}");
        }
        let body_text = caps
          .get(content_group)
          .map(|g| g.as_str().trim().to_string())
          .unwrap_or_default();
        let detail = Detail::new(Some(local_title), body_text);
        out.push_str(&gap[last..m.start()]);
        match detail.to_md_html(attributes_str) {
          Ok(html) => {
            out.push_str(&html);
            out.push_str("\n\n");
          }
          Err(_) => out.push_str(m.as_str()),
        }
        last = m.end();
        pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
      }
      out.push_str(&gap[last..]);
      out
    },
    skip_existing_details,
    skip_js_includes,
  );
  let mut out = format!("{fm}{body}");
  if merge_adjacent {
    out = transformer::merge_successive(&out, ".*", true)?;
  }
  Ok(out)
}

/// Port of `paragraphs_to_details`.
#[allow(clippy::too_many_arguments)]
pub fn paragraphs_to_details(
  content: &str,
  paragraph_predicate: &dyn Fn(&str) -> bool,
  title: &str,
  heading_predicate: Option<&dyn Fn(&str) -> bool>,
  include_preceding_heading: bool,
  exclude_blockquotes: bool,
  skip_existing_details: bool,
  skip_js_includes: bool,
  merge_adjacent: bool,
  attributes_str: Option<&str>,
) -> Result<String> {
  let (fm, body) = split_frontmatter(content);
  let h_pred: &dyn Fn(&str) -> bool = heading_predicate.unwrap_or(paragraph_predicate);
  let wrap_gap = |gap: &str| -> String {
    if gap.trim().is_empty() {
      return gap.to_string();
    }
    let lead_ws_len = gap.len() - gap.trim_start_matches(['\r', '\n']).len();
    let trail_ws_len = gap.len() - gap.trim_end_matches(['\r', '\n']).len();
    let lead_ws = &gap[..lead_ws_len];
    let trail_ws = &gap[gap.len() - trail_ws_len..];
    let core = &gap[lead_ws_len..gap.len() - trail_ws_len];
    if core.is_empty() {
      return gap.to_string();
    }
    // Split keeping separators: chunks at even indices are paras.
    let split_re = Regex::new(r"(\n{2,})").unwrap();
    let mut paras: Vec<String> = Vec::new();
    let mut seps: Vec<String> = Vec::new();
    let mut last = 0usize;
    for caps in split_re.captures_iter(core) {
      let m = caps.get(0).unwrap();
      paras.push(core[last..m.start()].to_string());
      seps.push(core[m.start()..m.end()].to_string());
      last = m.end();
    }
    paras.push(core[last..].to_string());
    let is_heading: Vec<bool> = paras
      .iter()
      .map(|p| {
        !p.trim().is_empty()
          && p.lines()
            .next()
            .map(|first| {
              section_helper::find_headings(
                first,
                1,
                6,
                true,
                false,
                false,
                false,
                true,
              )
              .map(|hs| !hs.is_empty())
              .unwrap_or(false)
            })
            .unwrap_or(false)
      })
      .collect();
    let is_quote: Vec<bool> = paras.iter().map(|p| exclude_blockquotes && p.trim_start().starts_with('>')).collect();
    let mut matches: Vec<bool> = vec![false; paras.len()];
    for idx in 0..paras.len() {
      if is_quote[idx] || is_heading[idx] {
        continue;
      }
      matches[idx] = paragraph_predicate(&paras[idx]);
    }
    if include_preceding_heading {
      for idx in (0..paras.len().saturating_sub(1)).rev() {
        if is_heading[idx] && !is_quote[idx] && matches[idx + 1] && h_pred(&paras[idx]) {
          matches[idx] = true;
        }
      }
    }
    if !matches.iter().any(|m| *m) {
      return gap.to_string();
    }
    let mut out_chunks: Vec<String> = Vec::new();
    let mut idx = 0usize;
    while idx < paras.len() {
      if !matches[idx] {
        out_chunks.push(paras[idx].clone());
        if idx < seps.len() {
          out_chunks.push(seps[idx].clone());
        }
        idx += 1;
        continue;
      }
      let mut run: Vec<String> = vec![paras[idx].clone()];
      while idx + 1 < paras.len() && matches[idx + 1] {
        idx += 1;
        run.push(paras[idx].clone());
      }
      let joined = run.iter().map(|p| p.trim()).collect::<Vec<_>>().join("\n\n");
      let detail = Detail::new(Some(title.to_string()), joined);
      match detail.to_md_html(attributes_str) {
        Ok(html) => out_chunks.push(html),
        Err(_) => out_chunks.push(run.join("\n\n")),
      }
      if idx < seps.len() {
        out_chunks.push(seps[idx].clone());
      }
      idx += 1;
    }
    format!("{lead_ws}{}{trail_ws}", out_chunks.concat())
  };
  let body = common::transform_outside_spans(&body, &wrap_gap, skip_existing_details, skip_js_includes);
  let mut out = format!("{fm}{body}");
  if merge_adjacent {
    out = transformer::merge_successive(&out, &regex::escape(title), true)?;
  }
  Ok(out)
}

/// Port of `sections_to_details`.
pub fn sections_to_details(content: &str, pattern: &str) -> Result<String> {
  let re = FancyRegex::new(pattern)?;
  let mut out = String::new();
  let mut last = 0usize;
  let mut pos = 0usize;
  while pos < content.len() {
    let Some(m) = re.find_from_pos(content, pos)? else { break };
    let caps = re.captures_from_pos(content, m.start())?.unwrap();
    let t = caps.get(1).map(|g| g.as_str().to_string()).unwrap_or_default();
    let body = caps.get(2).map(|g| g.as_str().trim().to_string()).unwrap_or_default();
    out.push_str(&content[last..m.start()]);
    match Detail::new(Some(t), body).to_md_html(None) {
      Ok(html) => {
        out.push_str(&html);
        out.push_str("\n\n");
      }
      Err(_) => out.push_str(m.as_str()),
    }
    last = m.end();
    pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
  }
  out.push_str(&content[last..]);
  Ok(out)
}

fn shloka_id_for(pattern: &str, caps: &fancy_regex::Captures<'_>, id_position: i64) -> String {
  if pattern.contains("shloka_id") {
    let id = caps.name("shloka_id").map(|g| g.as_str().to_string()).unwrap_or_default();
    let id = Regex::new(r"[\.,]$").unwrap().replace_all(&id, "").into_owned();
    format!(" - {id}")
  } else if pattern != patterns::PATTERN_2LINE_SHLOKA_NO_NUM
    && pattern != patterns::PATTERN_BOLDED_QUOTED_SHLOKA
  {
    let idx = if id_position < 0 {
      (caps.len() as i64 - 1 + id_position) as usize
    } else {
      id_position as usize
    };
    let g = caps.get(idx).map(|x| x.as_str().trim().to_string()).unwrap_or_default();
    if id_position < 0 {
      // shlokas_to_details (default -1 semantics via groups()[-1])
      format!(" - {g}")
    } else if g.is_empty() {
      String::new()
    } else {
      format!(" - {g}")
    }
  } else {
    String::new()
  }
}

/// Port of `shlokas_to_details`.
pub fn shlokas_to_details(content: &str, pattern: Option<&str>, title_base: &str) -> Result<String> {
  if content.contains(&format!(">{title_base}")) {
    return Ok(content.to_string());
  }
  let content = sanskrit_text::seperate_uvaacha(content);
  let pattern = pattern.unwrap_or(patterns::PATTERN_2LINE_SHLOKA);
  let re = FancyRegex::new(pattern)?;
  let mut out = String::new();
  let mut last = 0usize;
  let mut pos = 0usize;
  while pos < content.len() {
    let Some(m) = re.find_from_pos(&content, pos)? else { break };
    let caps = re.captures_from_pos(&content, m.start())?.unwrap();
    let mut shloka = m.as_str().to_string();
    if pattern == patterns::PATTERN_BOLDED_QUOTED_SHLOKA {
      shloka = shloka.replace("**", "");
      shloka = Regex::new("\n> *").unwrap().replace_all(&shloka, "\n").into_owned();
    }
    let shloka_id = shloka_id_for(pattern, &caps, -1);
    let detail = Detail::new(Some(format!("{title_base}{shloka_id}")), shloka);
    out.push_str(&content[last..m.start()]);
    match detail.to_md_html(None) {
      Ok(html) => out.push_str(&format!("\n{html}\n")),
      Err(_) => out.push_str(m.as_str()),
    }
    last = m.end();
    pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
  }
  out.push_str(&content[last..]);
  Ok(common::normalize_spaces(&out))
}

/// Port of `shlokas_to_muula_viprastuti_details`.
pub fn shlokas_to_muula_viprastuti_details(
  content: &str,
  shloka_processor: &dyn Fn(&str) -> String,
  pattern: Option<&str>,
  id_position: i64,
) -> Result<String> {
  if content.contains("विश्वास-प्रस्तुतिः") {
    let wrap_gap = |gap: &str| -> String {
      let stripped = gap.trim();
      if stripped.is_empty() {
        return gap.to_string();
      }
      let lead_len = gap.len() - gap.trim_start().len();
      let trail_len = gap.len() - gap.trim_end().len();
      let lead = &gap[..lead_len];
      let trail = &gap[gap.len() - trail_len..];
      match shlokas_to_muula_viprastuti_details(stripped, shloka_processor, pattern, id_position) {
        Ok(inner) => format!("{lead}{inner}{trail}"),
        Err(_) => gap.to_string(),
      }
    };
    return Ok(common::transform_outside_spans(content, &wrap_gap, true, true));
  }
  let content = sanskrit_text::seperate_uvaacha(content);
  let pattern_owned;
  let pattern = match pattern {
    Some(p) => p,
    None => {
      pattern_owned = patterns::PATTERN_2LINE_SHLOKA;
      pattern_owned
    }
  };
  let re = FancyRegex::new(pattern)?;
  let mut out = String::new();
  let mut last = 0usize;
  let mut pos = 0usize;
  while pos < content.len() {
    let Some(m) = re.find_from_pos(&content, pos)? else { break };
    let caps = re.captures_from_pos(&content, m.start())?.unwrap();
    let mut shloka = m.as_str().to_string();
    if pattern == patterns::PATTERN_BOLDED_QUOTED_SHLOKA {
      shloka = shloka.replace("**", "");
      shloka = Regex::new("\n> *").unwrap().replace_all(&shloka, "\n").into_owned();
    }
    let shloka_id = shloka_id_for(pattern, &caps, id_position);
    shloka = shloka.replace("**", "");
    shloka = shloka_processor(&shloka);
    let vishvaasa = Detail::new(Some(format!("विश्वास-प्रस्तुतिः{shloka_id}")), shloka.clone());
    let muula = Detail::new(Some(format!("मूलम्{shloka_id}")), shloka);
    out.push_str(&content[last..m.start()]);
    match (vishvaasa.to_md_html(None), muula.to_md_html(None)) {
      (Ok(v), Ok(mu)) => out.push_str(&format!("\n{v}\n\n{mu}")),
      _ => out.push_str(m.as_str()),
    }
    last = m.end();
    pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
  }
  out.push_str(&content[last..]);
  Ok(out)
}

/// Port of `translation_details`.
pub fn translation_details(
  translation: &str,
  notes: Option<&str>,
  translation_title: &str,
  notes_title: &str,
) -> Result<String> {
  let translation = translation.trim();
  let mut parts = vec![
    Detail::new(Some(translation_title.to_string()), translation.to_string()).to_md_html(None)?,
  ];
  if let Some(notes) = notes {
    if !notes.trim().is_empty() {
      parts.push(Detail::new(Some(notes_title.to_string()), notes.trim().to_string()).to_md_html(None)?);
    }
  }
  Ok(parts.join("\n\n"))
}

/// US-accent conversion shim (replaced by sanscript::accent once the
/// sanscript crate port lands; see sanskrit_text module note).
fn to_us_accents_shim(text: &str, pauses: &str) -> String {
  sanscript::accent::to_us_accents(
    text,
    &sanscript::accent::UsAccentParams {
      pauses: pauses.to_string(),
      ..Default::default()
    },
  )
}

/// Port of `generic_sanskrit_vipra_mUla`.
#[allow(clippy::too_many_arguments)]
pub fn generic_sanskrit_vipra_mula(
  content: &str,
  start_text: Option<&str>,
  vishvaasa_title: &str,
  muula_title: &str,
  split_sentences: bool,
  to_us_accents: bool,
  unaccented_vishvaasa_title: Option<&str>,
  vishvaasa_preprocessor: Option<&dyn Fn(&str) -> String>,
) -> Result<String> {
  let (head, rest) = if let Some(start) = start_text {
    let escaped = regex::escape(start);
    let re = FancyRegex::new(&escaped).unwrap();
    let mut last_start: Option<usize> = None;
    let mut pos = 0usize;
    while pos < content.len() {
      let Some(m) = re.find_from_pos(content, pos)? else { break };
      last_start = Some(m.start());
      pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
    }
    let Some(start_pos) = last_start else {
      return Err(MdError::msg(format!("start_text {start:?} not found in content.")));
    };
    let cut = match content[start_pos..].find('\n') {
      Some(off) => start_pos + off + 1,
      None => content.len(),
    };
    (content[..cut].to_string(), content[cut..].to_string())
  } else {
    let fm_re = FancyRegex::new(r"\A(?:\+\+\+.*?^\+\+\+|---.*?^---)[ \t]*\n?").unwrap();
    // DOTALL+MULTILINE version:
    let fm_re = FancyRegex::new(r"(?sm)\A(?:\+\+\+.*?^\+\+\+|---.*?^---)[ \t]*\n?").unwrap();
    match fm_re.find(content)? {
      Some(m) if m.start() == 0 => (
        content[..m.end()].to_string(),
        content[m.end()..].to_string(),
      ),
      _ => (String::new(), content.to_string()),
    }
  };
  // Segments: alternating (is_detail, text) from top-level detail spans.
  let spans = common::get_top_level_detail_spans(&rest, false);
  let map = CharMap::new(&rest);
  let mut segments: Vec<(bool, String)> = Vec::new();
  let mut pos_c = 0usize;
  for (s, e) in spans {
    if s > pos_c {
      segments.push((false, slice_chars(&rest, &map, pos_c, s)));
    }
    segments.push((true, slice_chars(&rest, &map, s, e)));
    pos_c = e;
  }
  if pos_c < map.char_len() {
    segments.push((false, slice_chars(&rest, &map, pos_c, map.char_len())));
  }
  let devanagari_re = Regex::new(r"[\u0900-\u097F]").unwrap();
  let mut out = String::new();
  for (is_detail, seg) in segments {
    if is_detail {
      out.push_str(&seg);
      continue;
    }
    // Split into chunks at blank-line separators (kept).
    let sep_re = Regex::new(r"(\n\s*\n)").unwrap();
    let mut toks: Vec<String> = Vec::new();
    let mut last_b = 0usize;
    for m in sep_re.find_iter(&seg) {
      toks.push(seg[last_b..m.start()].to_string());
      toks.push(m.as_str().to_string());
      last_b = m.end();
    }
    toks.push(seg[last_b..].to_string());
    let mut chunks: Vec<String> = Vec::new();
    for tok in toks {
      if tok.trim().is_empty() || sep_re.is_match(&tok) && tok.chars().all(|c| c == '\n' || c.is_whitespace()) && Regex::new(r"\n\s*\n").unwrap().is_match(&tok) && tok.trim().is_empty() {
        chunks.push(tok);
        continue;
      }
      if tok.trim().is_empty() {
        chunks.push(tok);
        continue;
      }
      let all_blank_or_heading = tok
        .lines()
        .all(|line| line.trim().is_empty() || line.trim().starts_with('#'));
      if all_blank_or_heading || !devanagari_re.is_match(&tok) {
        chunks.push(tok);
        continue;
      }
      // Line-level runs: `--`/`#` lines pass through verbatim.
      let mut runs: Vec<(bool, String)> = Vec::new(); // (is_raw, text)
      let mut cur: Vec<String> = Vec::new();
      for line in tok.split('\n') {
        if line.trim().starts_with("--") || line.trim().starts_with('#') {
          if !cur.is_empty() {
            runs.push((false, cur.join("\n")));
            cur = Vec::new();
          }
          runs.push((true, line.to_string()));
        } else {
          cur.push(line.to_string());
        }
      }
      if !cur.is_empty() {
        runs.push((false, cur.join("\n")));
      }
      let mut parts: Vec<String> = Vec::new();
      for (is_raw, chunk) in runs {
        if is_raw || !devanagari_re.is_match(&chunk) {
          parts.push(chunk);
          continue;
        }
        let units: Vec<String> = if split_sentences {
          sanskrit_text::split_to_sentences(&chunk, true)?
            .into_iter()
            .filter(|x| !x.trim().is_empty())
            .collect()
        } else {
          vec![chunk.trim().to_string()]
        };
        let mut groups: Vec<String> = Vec::new();
        for muula_text in &units {
          let mut vishvaasa_text = match vishvaasa_preprocessor {
            Some(f) => f(muula_text),
            None => muula_text.clone(),
          };
          let has_accents = vishvaasa_text
            .chars()
            .any(|c| ('\u{0951}'..='\u{0954}').contains(&c) || ('\u{1cd0}'..='\u{1cff}').contains(&c));
          let vishvaasa_detail = if !has_accents {
            if let Some(unaccented_title) = unaccented_vishvaasa_title {
              Detail::new(Some(unaccented_title.to_string()), vishvaasa_text.clone())
                .to_md_html(Some("open"))?
            } else {
              if to_us_accents && has_accents {
                vishvaasa_text = to_us_accents_shim(&vishvaasa_text, r"[।॥,;]+");
              }
              Detail::new(Some(vishvaasa_title.to_string()), vishvaasa_text.clone()).to_md_html(None)?
            }
          } else {
            if to_us_accents {
              vishvaasa_text = to_us_accents_shim(&vishvaasa_text, r"[।॥,;]+");
            }
            Detail::new(Some(vishvaasa_title.to_string()), vishvaasa_text.clone()).to_md_html(None)?
          };
          let muula_detail = Detail::new(Some(muula_title.to_string()), muula_text.clone()).to_md_html(None)?;
          groups.push(format!("{vishvaasa_detail}\n\n{muula_detail}"));
        }
        parts.push(if groups.is_empty() { chunk } else { groups.join("\n\n") });
      }
      chunks.push(parts.join("\n"));
    }
    out.push_str(&chunks.concat());
  }
  Ok(format!("{head}{out}"))
}

/// Port of `wrap_into_detail`.
pub fn wrap_into_detail(content: &str, title: &str, attributes_str: Option<&str>) -> Result<String> {
  if content.trim().is_empty() {
    return Ok(content.to_string());
  }
  Detail::new(Some(title.to_string()), content.trim().to_string()).to_md_html(attributes_str)
}

/// Port of `non_detail_parts_to_detail`.
pub fn non_detail_parts_to_detail(content: &str, title: &str, attributes_str: &str) -> Result<String> {
  let mut attributes_str = attributes_str.to_string();
  if (title == "विश्वास-प्रस्तुतिः" || title == "मूलम् (वचनम्)") && !attributes_str.contains("open") {
    attributes_str = " open".to_string();
  }
  let wrap_non_details = |slice_text: &str| -> String {
    let parts = split_keep(capture_split(slice_text, r"((?:^|\n)#+[^\n]*)"));
    let mut out = String::new();
    let heading_re = Regex::new(r"^(?:\n)?#+[^\n]*$").unwrap();
    for part in parts {
      if heading_re.is_match(&part) {
        out.push_str(&part);
      } else if !part.trim().is_empty() {
        out.push_str(&format!(
          "\n\n<details{attributes_str}><summary>{title}</summary>\n\n{}\n</details>\n\n",
          part.trim()
        ));
      } else {
        out.push_str(&part);
      }
    }
    out
  };
  let content = common::transform_outside_spans(content, &wrap_non_details, true, true);
  Ok(common::normalize_spaces(&content))
}

fn capture_split(text: &str, pattern: &str) -> Vec<String> {
  let re = FancyRegex::new(pattern).unwrap();
  let mut parts = Vec::new();
  let mut last = 0usize;
  let mut pos = 0usize;
  while pos < text.len() {
    let m_opt = match re.find_from_pos(text, pos) {
      Ok(Some(m)) => Some(m),
      _ => None,
    };
    let Some(m) = m_opt else { break };
    if m.start() > last {
      parts.push(text[last..m.start()].to_string());
    }
    parts.push(m.as_str().to_string());
    last = m.end();
    pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
  }
  parts.push(text[last..].to_string());
  parts
}

fn split_keep(parts: Vec<String>) -> Vec<String> {
  parts
}

/// `_check_details_balanced` equivalent (raises on imbalance).
pub fn ensure_details_balanced(text: &str, label: &str) -> Result<()> {
  let (opens, closes) = common::count_details_tags(text, false);
  if opens != closes {
    return Err(MdError::msg(format!(
      "Unbalanced <details> tags in {label}: {opens} open vs {closes} close."
    )));
  }
  Ok(())
}

fn find_empty_leaf_heading_ends(content: &str, detail_spans: &[(usize, usize)]) -> Result<Vec<usize>> {
  let headings: Vec<(usize, usize, usize)> = section_helper::find_headings(
    content,
    1,
    6,
    true,
    true,
    false,
    false,
    true,
  )?
  .into_iter()
  .filter(|h| !detail_spans.iter().any(|(s, e)| *s <= h.start && h.start < *e))
  .map(|h| (h.start, h.end, h.level))
  .collect();
  let chars: Vec<char> = content.chars().collect();
  let total = chars.len();
  let mut empty_ends = Vec::new();
  for (idx, &(_, h_end, level)) in headings.iter().enumerate() {
    let mut limit = total;
    for j in (idx + 1)..headings.len() {
      if headings[j].2 <= level {
        limit = headings[j].0;
        break;
      }
    }
    if detail_spans.iter().any(|(s, e)| !(*e <= h_end || *s >= limit)) {
      continue;
    }
    let between: String = chars[h_end..limit].iter().collect();
    if between.trim().is_empty() {
      empty_ends.push(h_end);
    }
  }
  Ok(empty_ends)
}

fn remove_spans_preserving_spacing(text: &str, spans: &[(usize, usize)]) -> String {
  if spans.is_empty() {
    return text.to_string();
  }
  let chars: Vec<char> = text.chars().collect();
  let mut sorted: Vec<(usize, usize)> = spans.to_vec();
  sorted.sort();
  let mut out = String::new();
  let mut pos = 0usize;
  for (s, e) in sorted {
    if s > pos {
      out.push_str(&chars[pos..s].iter().collect::<String>());
    }
    pos = pos.max(e);
  }
  if pos < chars.len() {
    out.push_str(&chars[pos..].iter().collect::<String>());
  }
  let cleaned = Regex::new(r"\n{3,}").unwrap().replace_all(&out, "\n\n").trim().to_string();
  if cleaned.is_empty() {
    String::new()
  } else {
    format!("{cleaned}\n")
  }
}

/// A top-level detail as (start, end, title, body).
pub type TopLevelDetail = (usize, usize, String, String);

/// Port of `extract_paired_details`.
pub fn extract_paired_details(
  source_content: &str,
  mula_title: &str,
  commentary_title: &str,
  require_commentary: bool,
) -> Result<Vec<(TopLevelDetail, Option<TopLevelDetail>)>> {
  ensure_details_balanced(source_content, "source_content")?;
  let details = common::parse_top_level_details(source_content, false)?;
  let mut pairs = Vec::new();
  let mut i = 0usize;
  while i < details.len() {
    let cur = details[i].clone();
    if cur.2 == mula_title {
      if i + 1 < details.len() && details[i + 1].2 == commentary_title {
        pairs.push((cur, Some(details[i + 1].clone())));
        i += 2;
      } else {
        if !require_commentary {
          pairs.push((cur, None));
        }
        i += 1;
      }
    } else if cur.2 == commentary_title {
      return Err(MdError::msg(format!(
        "Unexpected commentary block {commentary_title:?} without preceding {mula_title:?}."
      )));
    } else {
      i += 1;
    }
  }
  Ok(pairs)
}

#[allow(clippy::too_many_arguments)]
pub fn interleave_paired_mula_commentary(
  target_content: &str,
  source_content: &str,
  commentary_title: &str,
  variant_mula_title: Option<&str>,
  source_mula_title: &str,
  source_commentary_title: &str,
  target_mula_title: &str,
  mula_clean_fn: Option<&dyn Fn(&str) -> String>,
  commentary_clean_fn: Option<&dyn Fn(&str) -> String>,
  pair_transform_fn: Option<&dyn Fn(&str, Option<&str>) -> (String, Option<String>)>,
  mula_same_fn: Option<&dyn Fn(&str, &str) -> bool>,
  insert_into_empty_headings: bool,
  commentary_attributes_str: Option<&str>,
) -> Result<(String, String)> {
  ensure_details_balanced(target_content, "target_content")?;
  let pairs = extract_paired_details(source_content, source_mula_title, source_commentary_title, true)?;
  let target_details = common::parse_top_level_details(target_content, false)?;
  let detail_spans: Vec<(usize, usize)> = target_details.iter().map(|(s, e, _, _)| (*s, *e)).collect();
  let mut slots: Vec<(usize, bool, Option<String>)> = Vec::new(); // (pos, is_empty_heading, body)
  for (_, e, title, body) in &target_details {
    if title == target_mula_title {
      slots.push((*e, false, Some(body.clone())));
    }
  }
  if insert_into_empty_headings {
    for h_end in find_empty_leaf_heading_ends(target_content, &detail_spans)? {
      slots.push((h_end, true, None));
    }
  }
  slots.sort_by_key(|s| s.0);
  if slots.len() < pairs.len() {
    return Err(MdError::msg(format!(
      "Target has {} slots but source has {} pairs.",
      slots.len(),
      pairs.len()
    )));
  }
  let mut insertions: Vec<(usize, String)> = Vec::new();
  let mut source_spans_to_remove: Vec<(usize, usize)> = Vec::new();
  for ((m_item, c_item), (ins_pos, is_empty_heading, target_body)) in pairs.iter().zip(slots.iter()) {
    let (m_start, m_end, _, raw_m_body) = m_item;
    let raw_c_body: Option<String> = c_item.as_ref().map(|c| c.3.clone());
    let (clean_m, clean_c): (String, Option<String>) = if let Some(pt) = pair_transform_fn {
      pt(raw_m_body, raw_c_body.as_deref())
    } else {
      let cm = match mula_clean_fn {
        Some(f) => f(raw_m_body),
        None => raw_m_body.clone(),
      };
      let cc = match (commentary_clean_fn, &raw_c_body) {
        (Some(f), Some(rc)) => Some(f(rc)),
        _ => raw_c_body.clone(),
      };
      (cm, cc)
    };
    let mut blocks_to_insert: Vec<String> = Vec::new();
    if *is_empty_heading {
      let m_title = variant_mula_title.unwrap_or(target_mula_title);
      blocks_to_insert.push(Detail::new(Some(m_title.to_string()), clean_m.clone()).to_md_html(None)?);
      source_spans_to_remove.push((*m_start, *m_end));
    } else if let Some(variant_title) = variant_mula_title {
      let target_body_str = target_body.clone().unwrap_or_default();
      let is_same = match mula_same_fn {
        Some(f) => f(&target_body_str, &clean_m),
        None => {
          let ws_re = Regex::new(r"\s+").unwrap();
          ws_re.replace_all(target_body_str.trim(), " ") == ws_re.replace_all(clean_m.trim(), " ")
        }
      };
      if !is_same {
        blocks_to_insert.push(Detail::new(Some(variant_title.to_string()), clean_m.clone()).to_md_html(None)?);
        source_spans_to_remove.push((*m_start, *m_end));
      }
    }
    if let (Some(c), Some(_clean_c_ref)) = (c_item, &clean_c) {
      blocks_to_insert.push(
        Detail::new(Some(commentary_title.to_string()), clean_c.clone().unwrap_or_default())
          .to_md_html(commentary_attributes_str)?,
      );
      source_spans_to_remove.push((c.0, c.1));
    }
    if !blocks_to_insert.is_empty() {
      insertions.push((*ins_pos, blocks_to_insert.join("\n\n")));
    }
  }
  let target_chars: Vec<char> = target_content.chars().collect();
  let mut new_target: Vec<char> = target_chars.clone();
  for (ins_pos, block_text) in insertions.iter().rev() {
    let after: String = new_target[*ins_pos..].iter().collect();
    let replacement = if after.starts_with("\n\n") {
      format!("\n\n{block_text}{after}")
    } else if after.starts_with('\n') {
      format!("\n\n{block_text}\n{after}")
    } else if after.is_empty() {
      format!("\n\n{block_text}\n")
    } else {
      format!("\n\n{block_text}\n\n{after}")
    };
    let mut rebuilt: Vec<char> = new_target[..*ins_pos].to_vec();
    rebuilt.extend(replacement.chars());
    new_target = rebuilt;
  }
  let new_target: String = new_target.into_iter().collect();
  let new_source = remove_spans_preserving_spacing(source_content, &source_spans_to_remove);
  Ok((new_target, new_source))
}

/// File driver behind `interleave_paired_mUla_commentary_file` (source
/// path already resolved by the caller).
#[allow(clippy::too_many_arguments)]
pub fn interleave_paired_mula_commentary_file(
  target_md_file: &mut MdFile,
  cur_source_file: &str,
  commentary_title: &str,
  variant_mula_title: Option<&str>,
  source_mula_title: &str,
  source_commentary_title: &str,
  target_mula_title: &str,
  mula_clean_fn: Option<&dyn Fn(&str) -> String>,
  commentary_clean_fn: Option<&dyn Fn(&str) -> String>,
  pair_transform_fn: Option<&dyn Fn(&str, Option<&str>) -> (String, Option<String>)>,
  mula_same_fn: Option<&dyn Fn(&str, &str) -> bool>,
  insert_into_empty_headings: bool,
  commentary_attributes_str: Option<&str>,
  remove_from_source: bool,
  delete_empty_source: bool,
  dry_run: bool,
) -> Result<Option<(String, String)>> {
  if !Path::new(cur_source_file).exists() {
    return Ok(None);
  }
  let mut source_md_file = MdFile::new(cur_source_file.to_string(), None);
  let (_, target_content) = target_md_file.read()?;
  let (_, source_content) = source_md_file.read()?;
  let (new_target, new_source) = interleave_paired_mula_commentary(
    &target_content,
    &source_content,
    commentary_title,
    variant_mula_title,
    source_mula_title,
    source_commentary_title,
    target_mula_title,
    mula_clean_fn,
    commentary_clean_fn,
    pair_transform_fn,
    mula_same_fn,
    insert_into_empty_headings,
    commentary_attributes_str,
  )?;
  target_md_file.replace_content_metadata(Some(&new_target), None, dry_run, false)?;
  if remove_from_source && !dry_run {
    if new_source.trim().is_empty() && delete_empty_source {
      std::fs::remove_file(cur_source_file)?;
    } else {
      source_md_file.replace_content_metadata(Some(&new_source), None, false, false)?;
    }
  }
  Ok(Some((new_target, new_source)))
}

#[allow(dead_code)]
fn _metadata_ref(_m: &Metadata) {}
