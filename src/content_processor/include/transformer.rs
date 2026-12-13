//! Port of `md_curation.content_processor.include.transformer`.
//!
//! Span-based reimplementations of the prefill/deinclude machinery
//! (matching the Python `surgical_prefill_*` string-slicing semantics),
//! plus the shared helpers used by `fixer`/`heading_fixer`.
//! `transform_includes_with_soup` (BeautifulSoup tag callbacks) remains
//! in the Python shell.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use fancy_regex::Regex as FancyRegex;
use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value as JsonValue;

use crate::charmap::CharMap;
use crate::content_processor::details::common::{self, slice_chars, DetailBlock};
use crate::content_processor::details::transformer::apply_edits_desc;
use crate::content_processor::include::model::IncludeH1Level;
use crate::content_processor::include::seeker::{
  self, JsIncludeBlock,
};
use crate::content_processor::section_helper;
use crate::error::{MdError, Result};
use crate::file::{py_str_value, MdFile, Metadata};

pub type AttrsDict = IndexMap<String, String>;

pub fn attrs_to_map(attrs: &seeker::Attrs) -> AttrsDict {
  let mut map = IndexMap::new();
  for (k, v, _) in attrs {
    map.insert(k.to_lowercase(), v.clone().unwrap_or_default());
  }
  map
}

pub fn attrs_dict_get<'a>(attrs: &'a AttrsDict, name: &str) -> Option<&'a str> {
  attrs.get(&name.to_lowercase()).map(|s| s.as_str())
}

/// Replace/remove balanced js_include blocks via `replacer(block) -> Option<String>`.
pub fn replace_js_includes(
  content: &str,
  replacer: &dyn Fn(&JsIncludeBlock) -> Option<String>,
  recursive: bool,
  url_pattern: Option<&str>,
  title_pattern: Option<&str>,
  require_url: bool,
  collapse_blank_lines: bool,
  skip_fenced_code: bool,
) -> Result<String> {
  if content.is_empty() || !content.to_lowercase().contains("js_include") {
    return Ok(content.to_string());
  }
  let all_blocks = seeker::parse_js_includes(content, recursive, None, None, require_url, skip_fenced_code)?;
  if all_blocks.is_empty() {
    return Ok(content.to_string());
  }
  let url_rx = match url_pattern {
    Some(p) => Some(FancyRegex::new(p)?),
    None => None,
  };
  let title_rx = match title_pattern {
    Some(p) => Some(FancyRegex::new(p)?),
    None => None,
  };
  let matches = |blk: &JsIncludeBlock| -> bool {
    if let Some(rx) = &url_rx {
      if rx.find(&blk.url).ok().flatten().is_none() {
        return false;
      }
    }
    if let Some(rx) = &title_rx {
      if rx.find(blk.title.as_deref().unwrap_or("")).ok().flatten().is_none() {
        return false;
      }
    }
    true
  };
  let result = if !recursive {
    let targets: Vec<&JsIncludeBlock> = all_blocks.iter().filter(|b| matches(b)).collect();
    if targets.is_empty() {
      return Ok(content.to_string());
    }
    let map = CharMap::new(content);
    let mut out = String::new();
    let mut pos_c = 0usize;
    for blk in targets {
      if blk.start > pos_c {
        out.push_str(&slice_chars(content, &map, pos_c, blk.start));
      }
      if let Some(rep) = replacer(blk) {
        out.push_str(&rep);
      }
      pos_c = blk.end;
    }
    if pos_c < map.char_len() {
      out.push_str(&slice_chars(content, &map, pos_c, map.char_len()));
    }
    out
  } else {
    fn render_range(
      content: &str,
      range_start: usize,
      range_end: usize,
      cand_indices: &[usize],
      all_blocks: &[JsIncludeBlock],
      replacer: &dyn Fn(&JsIncludeBlock) -> Option<String>,
      matches: &dyn Fn(&JsIncludeBlock) -> bool,
    ) -> String {
      let map = CharMap::new(content);
      let mut out_parts: Vec<String> = Vec::new();
      let mut cursor = range_start;
      let mut i = 0usize;
      while i < cand_indices.len() {
        let blk = &all_blocks[cand_indices[i]];
        let mut child_indices: Vec<usize> = Vec::new();
        let mut j = i + 1;
        while j < cand_indices.len() && all_blocks[cand_indices[j]].end <= blk.end {
          child_indices.push(cand_indices[j]);
          j += 1;
        }
        if blk.start > cursor {
          out_parts.push(slice_chars(content, &map, cursor, blk.start));
        }
        let cur_blk: JsIncludeBlock = if !child_indices.is_empty() {
          let new_body_raw = render_range(
            content,
            blk.open_end,
            blk.close_start,
            &child_indices,
            all_blocks,
            replacer,
            matches,
          );
          let cur_raw = format!("{}{new_body_raw}</div>", blk.open_tag);
          JsIncludeBlock {
            start: blk.start,
            open_end: blk.open_end,
            close_start: blk.open_end + new_body_raw.chars().count(),
            end: blk.open_end + new_body_raw.chars().count() + "</div>".chars().count(),
            open_tag: blk.open_tag.clone(),
            raw: cur_raw,
            body_raw: new_body_raw,
            url: blk.url.clone(),
            title: blk.title.clone(),
            h1_level: blk.h1_level.clone(),
            collapsed: blk.collapsed,
            depth: blk.depth,
            has_nested_includes: blk.has_nested_includes,
          }
        } else {
          blk.clone()
        };
        if matches(&cur_blk) {
          if let Some(rep) = replacer(&cur_blk) {
            out_parts.push(rep);
          }
        } else {
          out_parts.push(cur_blk.raw.clone());
        }
        cursor = blk.end;
        i = j;
      }
      if cursor < range_end {
        out_parts.push(slice_chars(content, &map, cursor, range_end));
      }
      out_parts.concat()
    }
    let content_chars = content.chars().count();
    render_range(content, 0, content_chars, &(0..all_blocks.len()).collect::<Vec<_>>(), &all_blocks, replacer, &matches)
  };
  if collapse_blank_lines {
    Ok(Regex::new(r"\n{3,}").unwrap().replace_all(&result, "\n\n").into_owned())
  } else {
    Ok(result)
  }
}


/// Remove matching js_include blocks.
pub fn strip_js_includes(
  content: &str,
  url_pattern: Option<&str>,
  title_pattern: Option<&str>,
  recursive: bool,
  require_url: bool,
  collapse_blank_lines: bool,
  skip_fenced_code: bool,
) -> Result<String> {
  replace_js_includes(
    content,
    &|_blk: &JsIncludeBlock| Some(String::new()),
    recursive,
    url_pattern,
    title_pattern,
    require_url,
    collapse_blank_lines,
    skip_fenced_code,
  )
}

/// File driver behind `transform_include_lines`.
pub fn transform_include_lines<F>(md_file: &mut MdFile, transformer: &F, dry_run: bool) -> Result<()>
where
  F: Fn(&JsIncludeBlock) -> Option<String>,
{
  let (_, content) = md_file.read()?;
  let new_content = replace_js_includes(&content, transformer, false, None, None, false, false, true)?;
  md_file.replace_content_metadata(Some(&new_content), None, dry_run, false)
}

fn served_dir(file_path: &str, is_md_raw: bool) -> String {
  let norm_path = file_path;
  if norm_path.contains("/static/") {
    let served = norm_path.replacen("/static/", "/", 1);
    if is_md_raw || served.ends_with("_index.md") {
      dirname_of(&served)
    } else {
      format!("{served}/")
    }
  } else if norm_path.contains("/content/") {
    let served = norm_path.replacen("/content/", "/", 1);
    if served.ends_with("_index.md") {
      dirname_of(&served)
    } else {
      format!("{served}/")
    }
  } else if norm_path.ends_with("_index.md") {
    dirname_of(norm_path)
  } else {
    format!("{norm_path}/")
  }
}

fn dirname_of(p: &str) -> String {
  Path::new(p).parent().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Lexical relative path (os.path.relpath equivalent for same-kind paths).
pub fn relpath_posix(path: &str, start: &str) -> Result<String> {
  let path_abs = path.starts_with('/');
  let start_abs = start.starts_with('/');
  if path_abs != start_abs {
    return Err(MdError::msg(format!(
      "Can't mix absolute and relative paths (start={start}, path={path})."
    )));
  }
  let norm_path = seeker::normpath(path);
  let norm_start = seeker::normpath(start);
  let path_parts: Vec<&str> = norm_path.split('/').filter(|s| !s.is_empty() && *s != ".").collect();
  let start_parts: Vec<&str> = norm_start.split('/').filter(|s| !s.is_empty() && *s != ".").collect();
  let mut common = 0usize;
  while common < path_parts.len()
    && common < start_parts.len()
    && path_parts[common] == start_parts[common]
    && path_parts[common] != ".."
  {
    common += 1;
  }
  let mut out: Vec<String> = Vec::new();
  for _ in common..start_parts.len() {
    out.push("..".to_string());
  }
  for p in &path_parts[common..] {
    out.push(p.to_string());
  }
  if out.is_empty() {
    Ok(".".to_string())
  } else {
    Ok(out.join("/"))
  }
}

fn is_scheme_url(url: &str) -> bool {
  Regex::new(r"^[a-zA-Z][a-zA-Z0-9+.\-]*:").unwrap().is_match(url)
}

/// Port of `fix_rel_urls`.
pub fn fix_rel_urls(content: &str, from_path: &str, to_path: &str) -> Result<String> {
  let src_folder = served_dir(
    from_path,
    from_path.ends_with(".md") && from_path.contains("/static/"),
  );
  let dest_folder = served_dir(to_path, false);
  let relativize = |orig_url: &str| -> String {
    if is_scheme_url(orig_url) || orig_url.starts_with('#') || orig_url.starts_with('/') {
      return orig_url.to_string();
    }
    let resolved = seeker::normpath(&format!("{src_folder}{orig_url}"));
    relpath_posix(&resolved, &dest_folder).unwrap_or_else(|_| orig_url.to_string())
  };
  let re = Regex::new(r"(!?\[.*?\]\()([^\)\s]+)(\))").unwrap();
  Ok(re
    .replace_all(content, |caps: &regex::Captures<'_>| {
      format!("{}{}{}", caps.get(1).unwrap().as_str(), relativize(caps.get(2).unwrap().as_str()), caps.get(3).unwrap().as_str())
    })
    .into_owned())
}

// ---------- inherited filters ----------

#[derive(Debug, Clone, PartialEq)]
pub struct InheritedFilter {
  pub details_pattern: String,
  pub detail_content_pattern: String,
  pub summary_prefix: String,
}

pub fn parse_inherited_filters_attr(raw: Option<&str>) -> Vec<InheritedFilter> {
  let Some(raw) = raw else { return Vec::new() };
  let unescaped = crate::content_processor::footnote::helper::html_unescape(raw);
  let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&unescaped) else {
    return Vec::new();
  };
  let Some(arr) = parsed.as_array() else { return Vec::new() };
  let mut out = Vec::new();
  for item in arr {
    if item.is_object() {
      let get_str = |k: &str, default: &str| -> String {
        item
          .get(k)
          .and_then(|v| {
            if v.is_null() {
              None
            } else if let Some(s) = v.as_str() {
              Some(s.to_string())
            } else {
              Some(py_str_value(v))
            }
          })
          .unwrap_or_else(|| default.to_string())
      };
      out.push(InheritedFilter {
        details_pattern: get_str("detailsPattern", ".*"),
        detail_content_pattern: get_str("detailContentPattern", ".*"),
        summary_prefix: get_str("summaryPrefix", ""),
      });
    }
  }
  out
}

pub fn encode_inherited_filters_attr(filters: &[InheritedFilter]) -> String {
  let mut compact: Vec<serde_json::Map<String, JsonValue>> = Vec::new();
  for flt in filters {
    let dp = if flt.details_pattern.is_empty() { ".*" } else { &flt.details_pattern };
    let dcp = if flt.detail_content_pattern.is_empty() { ".*" } else { &flt.detail_content_pattern };
    let sp = flt.summary_prefix.as_str();
    let mut entry = serde_json::Map::new();
    if dp != ".*" || (dcp == ".*" && sp.is_empty()) {
      entry.insert("detailsPattern".to_string(), JsonValue::String(dp.to_string()));
    }
    if dcp != ".*" {
      entry.insert("detailContentPattern".to_string(), JsonValue::String(dcp.to_string()));
    }
    if !sp.is_empty() {
      entry.insert("summaryPrefix".to_string(), JsonValue::String(sp.to_string()));
    }
    compact.push(entry);
  }
  let raw_json = serde_json::to_string(&JsonValue::Array(
    compact.into_iter().map(JsonValue::Object).collect(),
  ))
  .unwrap_or_default();
  raw_json
    .replace('\'', "\\u0027")
    .replace('<', "\\u003c")
    .replace('>', "\\u003e")
    .replace('&', "\\u0026")
}

pub fn append_inherited_filter_to_open_tag(
  open_tag: &str,
  flt_spec: &InheritedFilter,
  suppress_title: bool,
) -> String {
  let mut tag_attrs = seeker::parse_open_tag_attrs(open_tag);
  let mut existing = parse_inherited_filters_attr(
    seeker::get_tag_attr(&tag_attrs, "data-inherited-filters").as_deref(),
  );
  existing.push(flt_spec.clone());
  tag_attrs = seeker::set_tag_attr(
    &tag_attrs,
    "data-inherited-filters",
    Some(&encode_inherited_filters_attr(&existing)),
  );
  if suppress_title {
    tag_attrs = seeker::set_tag_attr(&tag_attrs, "title", None);
    tag_attrs = seeker::set_tag_attr(&tag_attrs, "includetitle", Some("false"));
  }
  seeker::format_open_tag(&tag_attrs)
}

pub fn normalize_open_tag_inherited_filters(attrs: &seeker::Attrs) -> seeker::Attrs {
  let Some(raw) = seeker::get_tag_attr(attrs, "data-inherited-filters") else {
    return attrs.clone();
  };
  let parsed = parse_inherited_filters_attr(Some(&raw));
  if parsed.is_empty() {
    return attrs.clone();
  }
  seeker::set_tag_attr(attrs, "data-inherited-filters", Some(&encode_inherited_filters_attr(&parsed)))
}

fn get_explicit_include_title(attrs: &AttrsDict) -> String {
  if let Some(it) = attrs.get("includetitle") {
    if it.trim().to_lowercase() == "false" {
      return String::new();
    }
  }
  attrs.get("title").map(|s| s.trim().to_string()).unwrap_or_default()
}

/// Markdown-to-visible-text approximation of markdown-it rendering
/// (see module docs): used for detailContentPattern matching.
pub fn extract_detail_content_text(body_raw: &str) -> String {
  let normalized = Regex::new(r"</?(?:details|summary)\b[^>]*>")
    .unwrap()
    .replace_all(body_raw, "\n\n")
    .trim()
    .to_string();
  if normalized.is_empty() {
    return String::new();
  }
  md_to_text(&normalized)
}

fn md_to_text(md: &str) -> String {
  let mut out_lines: Vec<String> = Vec::new();
  let mut in_fence = false;
  for line in md.lines() {
    let trimmed = line.trim();
    if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
      in_fence = !in_fence;
      continue;
    }
    if in_fence {
      out_lines.push(line.to_string());
      continue;
    }
    let mut s = line.to_string();
    // Heading markers.
    if let Some(rest) = strip_heading_marker(&s) {
      s = rest;
    }
    // Blockquote markers.
    while let Some(rest) = s.trim_start().strip_prefix('>') {
      s = rest.trim_start().to_string();
    }
    // List markers.
    for marker in ["- ", "* ", "+ "] {
      if let Some(rest) = s.trim_start().strip_prefix(marker) {
        s = rest.to_string();
        break;
      }
    }
    if let Some(caps) = Regex::new(r"^\d+[.)] ").unwrap().captures(&s) {
      s = s[caps.get(0).unwrap().end()..].to_string();
    }
    out_lines.push(s);
  }
  let text = out_lines.join("\n");
  // Images vanish entirely (renderer emits <img> whose tag is stripped);
  // links keep their text.
  let text = Regex::new(r"!\[[^\]]*\]\([^)]*\)").unwrap().replace_all(&text, "");
  let text = Regex::new(r"\[([^\]]*)\]\([^)]*\)").unwrap().replace_all(&text, "$1");
  let text = Regex::new(r"<[^>]+>").unwrap().replace_all(&text, "");
  let text = crate::content_processor::footnote::helper::html_unescape(&text);
  // Inline emphasis/code markers.
  let text = Regex::new(r"`+").unwrap().replace_all(&text, "");
  let text = text.replace("**", "").replace("__", "");
  text.trim().to_string()
}

fn strip_heading_marker(line: &str) -> Option<String> {
  let trimmed = line.trim_start();
  let hashes = trimmed.chars().take_while(|c| *c == '#').count();
  if (1..=6).contains(&hashes) && trimmed.chars().nth(hashes) == Some(' ') {
    Some(trimmed[hashes + 1..].to_string())
  } else {
    None
  }
}

fn compile_optional_detail_pattern(pattern: Option<&str>) -> Result<Option<FancyRegex>> {
  match pattern {
    None => Ok(None),
    Some(p) if p.trim().is_empty() || p.trim() == ".*" => Ok(None),
    Some(p) => Ok(Some(FancyRegex::new(&format!("(?s:{p})"))?)),
  }
}

fn is_trivial_detail_filter(details_pattern: Option<&str>, detail_content_pattern: Option<&str>) -> bool {
  let trivial = |p: Option<&str>| matches!(p, None) || p.map(|s| s.trim() == ".*").unwrap_or(true);
  trivial(details_pattern) && trivial(detail_content_pattern)
}

fn fm_matches(re: &FancyRegex, text: &str) -> bool {
  re.find(text).ok().flatten().is_some()
}

fn parse_top_level_details_and_includes(
  text: &str,
) -> Result<Vec<(bool, DetailBlock, Option<JsIncludeBlock>)>> {
  // (is_details, block, include_block?) — for includes the DetailBlock is a
  // dummy carrying spans; callers use the JsIncludeBlock.
  let details_blocks = common::parse_details(text, None, false, false, false, false)?;
  let detail_spans: Vec<(usize, usize)> = details_blocks.iter().map(|b| (b.start, b.end)).collect();
  let inc_blocks: Vec<JsIncludeBlock> = seeker::parse_js_includes(text, false, None, None, false, true)?
    .into_iter()
    .filter(|ib| !detail_spans.iter().any(|(ds, de)| *ds <= ib.start && ib.end <= *de))
    .collect();
  let mut items: Vec<(bool, DetailBlock, Option<JsIncludeBlock>)> = Vec::new();
  for b in &details_blocks {
    items.push((true, b.clone(), None));
  }
  for ib in inc_blocks {
    items.push((
      false,
      DetailBlock {
        start: ib.start,
        end: ib.end,
        attrs: ib.open_tag.clone(),
        title: ib.title.clone().unwrap_or_default(),
        body: ib.body_raw.trim().to_string(),
        body_start: ib.open_end,
        close_start: ib.close_start,
        raw: ib.raw.clone(),
        title_raw: String::new(),
        body_raw: ib.body_raw.clone(),
        open_end: ib.open_end,
        depth: ib.depth,
        has_children: ib.has_nested_includes,
        has_summary: true,
      },
      Some(ib),
    ));
  }
  items.sort_by_key(|(_, b, _)| b.start);
  Ok(items)
}

/// Port of `_filter_markdown_with_includes` (resolve_include_fn=None path
/// plus the resolver-callback path used by _render_included_markdown).
pub fn filter_markdown_with_includes(
  content: &str,
  details_pattern: Option<&str>,
  detail_content_pattern: Option<&str>,
  summary_prefix: &str,
  resolve_include_fn: Option<&dyn Fn(&JsIncludeBlock, &AttrsDict, &InheritedFilter) -> Option<String>>,
) -> Result<String> {
  let details_pat = match compile_optional_detail_pattern(details_pattern) {
    Ok(p) => p,
    Err(_) => return Ok(content.to_string()),
  };
  let content_pat = match compile_optional_detail_pattern(detail_content_pattern) {
    Ok(p) => p,
    Err(_) => return Ok(content.to_string()),
  };
  if details_pat.is_none() && content_pat.is_none() {
    return Ok(content.to_string());
  }
  let use_summary_path = details_pat.is_some() && details_pattern.map(|p| p.contains('/')).unwrap_or(false);
  let norm_dp = details_pattern.unwrap_or(".*").to_string();
  let norm_dcp = detail_content_pattern.unwrap_or(".*").to_string();
  fn collect(
    text: &str,
    out: &mut Vec<String>,
    cur_prefix: &str,
    inside_rejected_details: bool,
    details_pat: &Option<FancyRegex>,
    content_pat: &Option<FancyRegex>,
    use_summary_path: bool,
    norm_dp: &str,
    norm_dcp: &str,
    resolve_include_fn: Option<&dyn Fn(&JsIncludeBlock, &AttrsDict, &InheritedFilter) -> Option<String>>,
  ) -> Result<()> {
    for (is_details, item, inc) in parse_top_level_details_and_includes(text)? {
      if is_details {
        let summary_text: String = Regex::new(r"<[^>]+>").unwrap().replace_all(&item.title_raw, "").trim().to_string();
        let summary_path = if !cur_prefix.is_empty() {
          if summary_text.is_empty() { cur_prefix.to_string() } else { format!("{cur_prefix}/{summary_text}") }
        } else {
          summary_text.clone()
        };
        let summary_matches = details_pat.is_none()
          || fm_matches(details_pat.as_ref().unwrap(), &summary_text)
          || (use_summary_path && fm_matches(details_pat.as_ref().unwrap(), &summary_path));
        let content_matches = if !summary_matches || content_pat.is_none() {
          true
        } else {
          fm_matches(content_pat.as_ref().unwrap(), &extract_detail_content_text(&item.body_raw))
        };
        if summary_matches && content_matches {
          out.push(item.raw.clone());
        } else if !item.body_raw.is_empty() {
          collect(
            &item.body_raw,
            out,
            &summary_path,
            true,
            details_pat,
            content_pat,
            use_summary_path,
            norm_dp,
            norm_dcp,
            resolve_include_fn,
          )?;
        }
      } else {
        let inc = inc.unwrap();
        let inc_attrs = attrs_to_map(&seeker::parse_open_tag_attrs(&inc.open_tag));
        let inc_title = get_explicit_include_title(&inc_attrs);
        let inc_path = if !cur_prefix.is_empty() {
          if inc_title.is_empty() { cur_prefix.to_string() } else { format!("{cur_prefix}/{inc_title}") }
        } else {
          inc_title.clone()
        };
        if inside_rejected_details {
          if details_pat.is_none() || inc_title.is_empty() {
            continue;
          }
          let re = details_pat.as_ref().unwrap();
          if !fm_matches(re, &inc_title) && !(use_summary_path && fm_matches(re, &inc_path)) {
            continue;
          }
        }
        let flt_spec = InheritedFilter {
          details_pattern: norm_dp.to_string(),
          detail_content_pattern: norm_dcp.to_string(),
          summary_prefix: cur_prefix.to_string(),
        };
        if let Some(resolver) = resolve_include_fn {
          if let Some(resolved) = resolver(&inc, &inc_attrs, &flt_spec) {
            if !resolved.trim().is_empty() {
              out.push(resolved.trim().to_string());
            }
          }
        } else {
          let (inner_body, existing_summary, _, _) = extract_existing_wrapper(&inc.body_raw, 0);
          let eff_title = if !inc_title.is_empty() { inc_title.clone() } else { existing_summary };
          let eff_path = if !cur_prefix.is_empty() {
            if eff_title.is_empty() { cur_prefix.to_string() } else { format!("{cur_prefix}/{eff_title}") }
          } else {
            eff_title.clone()
          };
          let title_matches = !eff_title.is_empty()
            && (details_pat.is_none()
              || fm_matches(details_pat.as_ref().unwrap(), &eff_title)
              || (use_summary_path && fm_matches(details_pat.as_ref().unwrap(), &eff_path)));
          let content_matches = title_matches
            && (content_pat.is_none()
              || fm_matches(content_pat.as_ref().unwrap(), &extract_detail_content_text(&inner_body)));
          if title_matches && content_matches {
            out.push(inc.raw.clone());
          } else if !inner_body.is_empty() {
            let next_prefix = if !eff_title.is_empty() { &eff_path } else { cur_prefix };
            collect(
              &inner_body,
              out,
              next_prefix,
              false,
              details_pat,
              content_pat,
              use_summary_path,
              norm_dp,
              norm_dcp,
              resolve_include_fn,
            )?;
          }
        }
      }
    }
    Ok(())
  }
  let mut matched: Vec<String> = Vec::new();
  collect(
    content,
    &mut matched,
    summary_prefix,
    false,
    &details_pat,
    &content_pat,
    use_summary_path,
    &norm_dp,
    &norm_dcp,
    resolve_include_fn,
  )?;
  Ok(matched.join("\n\n"))
}

/// Port of `filter_details_by_pattern`.
pub fn filter_details_by_pattern(
  content: &str,
  details_pattern: Option<&str>,
  detail_content_pattern: Option<&str>,
  summary_prefix: &str,
) -> Result<String> {
  filter_markdown_with_includes(content, details_pattern, detail_content_pattern, summary_prefix, None)
}

fn format_metadata_detail(metadata: &Metadata, detail_name: &str) -> String {
  let clean: serde_json::Map<String, JsonValue> = metadata
    .iter()
    .filter(|(k, _)| !k.starts_with('_'))
    .map(|(k, v)| (k.clone(), v.clone()))
    .collect();
  let meta_json = serde_json::to_string_pretty(&JsonValue::Object(clean)).unwrap_or_default();
  let meta_md = Regex::new(r"(\s*[\{\[\]\}])").unwrap().replace_all(&meta_json, "");
  let meta_md = Regex::new(r"(\n +)").unwrap().replace_all(&meta_md, "$1- ").trim().to_string();
  format!("<details><summary>{detail_name}</summary>\n\n{meta_md}\n</details>")
}

fn apply_md_frontmatter_options(
  inc_meta: &Metadata,
  inc_content: &str,
  attrs: &AttrsDict,
  url: &str,
) -> Result<String> {
  let clean_url = url.split('#').next().unwrap_or("").split('?').next().unwrap_or("");
  if !clean_url.ends_with(".md") {
    return Ok(inc_content.to_string());
  }
  let mut out = inc_content.to_string();
  if let Some(raw_name) = attrs.get("metadatadetailname") {
    let raw_name = raw_name.trim();
    if raw_name.to_lowercase() != "false" {
      let detail_name = if raw_name.is_empty() { "Metadata" } else { raw_name };
      out = format!("{}\n\n{out}", format_metadata_detail(inc_meta, detail_name));
    }
  }
  let field_names = attrs.get("fieldnames").map(|s| s.trim()).unwrap_or("");
  if !field_names.is_empty() {
    let clean_meta: HashMap<String, &JsonValue> = inc_meta
      .iter()
      .filter(|(k, _)| !k.starts_with('_'))
      .map(|(k, v)| (k.clone(), v))
      .collect();
    let mut parts: Vec<String> = Vec::new();
    for raw_field in field_names.split(',') {
      let fn_name = raw_field.trim();
      match clean_meta.get(fn_name) {
        Some(v) if !v.is_null() => parts.push(format!("{fn_name} : {}", py_str_value(v))),
        _ => parts.push(String::new()),
      }
    }
    out = format!("{}\n\n{out}", parts.join("\n\n"));
  }
  Ok(out)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EffectiveH1 {
  Level(i64),
  BoldBracket,
}

impl EffectiveH1 {
  pub fn as_str(&self) -> String {
    match self {
      EffectiveH1::Level(n) => n.to_string(),
      EffectiveH1::BoldBracket => "b[]".to_string(),
    }
  }
  pub fn as_int(&self) -> Option<i64> {
    match self {
      EffectiveH1::Level(n) => Some(*n),
      EffectiveH1::BoldBracket => None,
    }
  }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum H1Offset {
  Int(i64),
  BoldBracket,
}

/// Port of `_effective_h1_level`.
pub fn effective_h1_level(
  raw_new_level: Option<&str>,
  h1_level_offset: H1Offset,
  default_level: i64,
) -> EffectiveH1 {
  if h1_level_offset == H1Offset::BoldBracket || raw_new_level == Some("b[]") {
    return EffectiveH1::BoldBracket;
  }
  let own = match raw_new_level {
    Some(raw) if !raw.trim().is_empty() && raw.trim().chars().all(|c| c.is_ascii_digit()) => {
      let n: i64 = raw.trim().parse().unwrap_or(default_level);
      if n < 1 || n > 6 { 6 } else { n }
    }
    _ => default_level,
  };
  if let H1Offset::Int(off) = h1_level_offset {
    if off > 0 {
      return EffectiveH1::Level((own - 1 + off).min(6));
    }
  }
  EffectiveH1::Level(own.clamp(1, 6))
}

fn resolve_title_from_attrs(
  attrs: &AttrsDict,
  inc_meta: &Metadata,
  fallback_title: &str,
) -> (String, bool) {
  let inc_title_attr = attrs.get("includetitle").cloned();
  let title_attr = attrs.get("title").map(|s| s.trim().to_string()).unwrap_or_default();
  let add_title: Option<String> = match inc_title_attr {
    Some(v) => Some(v),
    None => {
      if title_attr.is_empty() { None } else { Some(title_attr.clone()) }
    }
  };
  let Some(add_title) = add_title else { return (String::new(), false) };
  if add_title.trim().to_lowercase() == "false" {
    return (String::new(), false);
  }
  let resolved = if !title_attr.is_empty() {
    title_attr.clone()
  } else {
    let meta_title = inc_meta.get("title").map(|v| py_str_value(v)).unwrap_or_else(|| fallback_title.to_string());
    meta_title.trim().to_string()
  };
  let is_plain = add_title.trim().to_lowercase() == "plain";
  (resolved, is_plain)
}

fn set_summary_heading_level(text: &str, target: EffectiveH1) -> String {
  let re = FancyRegex::new(r"(<summary\b[^>]*>\s*)<h(\d+)(\b[^>]*)>(.*?)</h\2>(\s*</summary>)").unwrap();
  re.replace_all(text, |caps: &fancy_regex::Captures<'_>| {
    let prefix = caps.get(1).unwrap().as_str();
    let attr_tail = caps.get(3).unwrap().as_str();
    let inner = caps.get(4).unwrap().as_str();
    let suffix = caps.get(5).unwrap().as_str();
    match target {
      EffectiveH1::BoldBracket => format!("{prefix}{inner}{suffix}"),
      EffectiveH1::Level(lvl) => {
        let lvl = lvl.clamp(1, 6);
        format!("{prefix}<h{lvl}{attr_tail}>{inner}</h{lvl}>{suffix}")
      }
    }
  })
  .into_owned()
}

fn shift_summary_headings(text: &str, parent_h1_level: Option<EffectiveH1>) -> String {
  let Some(parent) = parent_h1_level else { return text.to_string() };
  if parent == EffectiveH1::BoldBracket {
    return set_summary_heading_level(text, EffectiveH1::BoldBracket);
  }
  let parent_int = parent.as_int().unwrap_or(0);
  if parent_int <= 0 {
    return text.to_string();
  }
  let re = FancyRegex::new(r"(<summary\b[^>]*>\s*)<h([1-6])(\b[^>]*)>(.*?)</h\2>(\s*</summary>)").unwrap();
  re.replace_all(text, |caps: &fancy_regex::Captures<'_>| {
    let prefix = caps.get(1).unwrap().as_str();
    let lvl_str = caps.get(2).unwrap().as_str();
    let attr_tail = caps.get(3).unwrap().as_str();
    let inner = caps.get(4).unwrap().as_str();
    let suffix = caps.get(5).unwrap().as_str();
    let shifted = effective_h1_level(Some(lvl_str), H1Offset::Int(parent_int), 2);
    let lvl = shifted.as_int().unwrap_or(6);
    format!("{prefix}<h{lvl}{attr_tail}>{inner}</h{lvl}>{suffix}")
  })
  .into_owned()
}

fn relativize_html_attrs(
  content: &str,
  from_path: &str,
  to_path: &str,
  parent_h1_level: Option<EffectiveH1>,
) -> Result<String> {
  let content = fix_rel_urls(content, from_path, to_path)?;
  let src_folder = served_dir(from_path, from_path.ends_with(".md") && from_path.contains("/static/"));
  let dest_folder = served_dir(to_path, false);
  let relativize = |orig_url: &str| -> String {
    if orig_url.is_empty() || is_scheme_url(orig_url) || orig_url.starts_with('#') || orig_url.starts_with('/') {
      return orig_url.to_string();
    }
    let resolved = seeker::normpath(&format!("{src_folder}{orig_url}"));
    relpath_posix(&resolved, &dest_folder).unwrap_or_else(|_| orig_url.to_string())
  };
  let content = Regex::new(r#"(?i)(<(?:img|source|div)\b[^>]*?\bsrc=["'])([^"']+)(["'])"#)
    .unwrap()
    .replace_all(&content, |caps: &regex::Captures<'_>| {
      format!(
        "{}{}{}",
        caps.get(1).unwrap().as_str(),
        relativize(caps.get(2).unwrap().as_str()),
        caps.get(3).unwrap().as_str()
      )
    })
    .into_owned();
  let content = seeker::open_div_re_public().replace_all(&content, |caps: &regex::Captures<'_>| {
    let tag = caps.get(0).unwrap().as_str();
    if !common::is_js_include_open_tag(tag) {
      return tag.to_string();
    }
    let mut attrs = seeker::parse_open_tag_attrs(tag);
    if let Some(orig_url) = seeker::get_tag_attr(&attrs, "url") {
      let new_url = relativize(&orig_url);
      attrs = seeker::set_tag_attr(&attrs, "url", Some(&new_url));
    }
    match parent_h1_level {
      Some(EffectiveH1::BoldBracket) => {
        if seeker::get_tag_attr(&attrs, "newLevelForH1").is_some() {
          attrs = seeker::set_tag_attr(&attrs, "newLevelForH1", Some("b[]"));
        }
      }
      Some(EffectiveH1::Level(parent_int)) if parent_int > 0 => {
        if let Some(raw_nl) = seeker::get_tag_attr(&attrs, "newLevelForH1") {
          if !raw_nl.trim().is_empty() && raw_nl.trim().chars().all(|c| c.is_ascii_digit()) {
            let n: i64 = raw_nl.trim().parse().unwrap_or(0);
            let shifted = (n - 1 + parent_int).min(6);
            attrs = seeker::set_tag_attr(&attrs, "newLevelForH1", Some(&shifted.to_string()));
          }
        }
      }
      _ => {}
    }
    attrs = normalize_open_tag_inherited_filters(&attrs);
    seeker::format_open_tag(&attrs)
  });
  Ok(shift_summary_headings(&content, parent_h1_level))
}

pub fn parse_quote_level(raw_quote: Option<&str>) -> i64 {
  let raw = raw_quote.unwrap_or("").trim();
  if raw.is_empty() {
    return 0;
  }
  match raw.parse::<i64>() {
    Ok(n) if n > 0 => n,
    _ => 0,
  }
}

pub fn quote_markdown(text: &str, quote_level: i64) -> String {
  if quote_level <= 0 || text.is_empty() {
    return text.to_string();
  }
  let prefix = ">".repeat(quote_level as usize);
  text
    .trim_matches('\n')
    .lines()
    .map(|ln| if ln.is_empty() { prefix.clone() } else { format!("{prefix} {ln}") })
    .collect::<Vec<_>>()
    .join("\n")
}

/// Strip uniform leading blockquote markers; returns (text, levels).
pub fn strip_leading_blockquote(text: &str, max_levels: Option<usize>) -> (String, usize) {
  let stripped = text.trim_matches('\n');
  if stripped.is_empty() {
    return (text.to_string(), 0);
  }
  let mut lines: Vec<String> = stripped.lines().map(|s| s.to_string()).collect();
  let mut levels = 0usize;
  while max_levels.map(|m| levels < m).unwrap_or(true) {
    let non_empty: Vec<&String> = lines.iter().filter(|l| !l.trim().is_empty()).collect();
    if non_empty.is_empty() || !non_empty.iter().all(|ln| ln.trim_start().starts_with('>')) {
      break;
    }
    lines = lines
      .iter()
      .map(|ln| {
        if ln.trim().is_empty() {
          String::new()
        } else {
          let t = ln.trim_start();
          let t = t.strip_prefix('>').unwrap_or(t);
          t.strip_prefix(' ').unwrap_or(t).to_string()
        }
      })
      .collect();
    levels += 1;
  }
  if levels == 0 {
    (text.to_string(), 0)
  } else {
    (lines.join("\n"), levels)
  }
}

const HASH_LOADING_PATTERN: &str = r"^(\s*(#+)\s+[^\n]*?(?:\.\.\.|…)\{Loading\}(?:\.\.\.|…)\s*\n)(.*)$";

fn hash_loading_re() -> FancyRegex {
  FancyRegex::new(&format!("(?s:{HASH_LOADING_PATTERN})")).unwrap()
}

/// Port of `_has_balanced_details`.
pub fn has_balanced_details(text: &str) -> bool {
  common::has_balanced_details(text, false)
}

/// Port of `_extract_heading_from_summary`.
pub fn extract_heading_from_summary(title_raw: &str) -> (Option<String>, String) {
  let re = FancyRegex::new(r"(?is)^\s*<h(\d+)\b[^>]*>(.*?)</h\1>\s*$").unwrap();
  if let Ok(Some(caps)) = re.captures(title_raw) {
    return (
      caps.get(1).map(|g| g.as_str().to_string()),
      caps.get(2).map(|g| g.as_str().to_string()).unwrap_or_default(),
    );
  }
  (None, title_raw.to_string())
}

/// Sole outer detail block of `text`, if any.
pub fn parse_single_outer_details(text: &str) -> Option<DetailBlock> {
  let blocks = common::parse_details(text, None, false, false, false, true).ok()?;
  if blocks.len() != 1 {
    return None;
  }
  let blk = &blocks[0];
  let map = CharMap::new(text);
  let before = slice_chars(text, &map, 0, blk.start);
  let after = slice_chars(text, &map, blk.end, map.char_len());
  if !before.trim().is_empty() || !after.trim().is_empty() {
    return None;
  }
  if !common::has_balanced_details(&blk.body_raw, false) {
    return None;
  }
  Some(blk.clone())
}

/// `{Loading}` wrapper match: (block, h_level, inner_title).
pub fn match_loading_details_wrapper(text: &str) -> Option<(DetailBlock, Option<String>, String)> {
  let blk = parse_single_outer_details(text)?;
  let (h_lvl, inner_title) = extract_heading_from_summary(&blk.title_raw);
  if !Regex::new(r"(?:\.\.\.|…)\{Loading\}(?:\.\.\.|…)").unwrap().is_match(&blk.title_raw) {
    return None;
  }
  Some((blk, h_lvl, inner_title))
}

fn clean_loading_title(raw_title: &str) -> String {
  let cleaned = Regex::new(r"</?h\d+>").unwrap().replace_all(raw_title, "");
  let cleaned = Regex::new(r"\s*(?:\.\.\.|…)\{Loading\}(?:\.\.\.|…)\s*").unwrap().replace_all(&cleaned, "");
  cleaned.trim().to_string()
}

/// Port of `_extract_existing_wrapper`.
pub fn extract_existing_wrapper(
  cur_body: &str,
  max_quote_levels: usize,
) -> (String, String, Option<i64>, Option<bool>) {
  let (unquoted_body, stripped_levels) = strip_leading_blockquote(cur_body, None);
  let candidate = if stripped_levels > 0 { unquoted_body.clone() } else { cur_body.to_string() };
  if let Some(blk) = parse_single_outer_details(&candidate) {
    if Regex::new(r"(?:\.\.\.|…)\{Loading\}(?:\.\.\.|…)").unwrap().is_match(&blk.title_raw) {
      let (_lvl, inner_title) = extract_heading_from_summary(&blk.title_raw);
      let summary_title = clean_loading_title(&inner_title);
      let h1_level = match _lvl {
        Some(ref s) => s.parse::<i64>().ok(),
        None => None,
      };
      let open_attrs = seeker::parse_open_tag_attrs(&slice_chars(&candidate, &CharMap::new(&candidate), blk.start, blk.open_end));
      let is_open = seeker::get_tag_attr(&open_attrs, "open").is_some()
        || open_attrs.iter().any(|(k, _, _)| k.eq_ignore_ascii_case("open"));
      return (blk.body_raw.trim().to_string(), summary_title, h1_level, Some(is_open));
    }
  }
  if let Ok(Some(caps)) = hash_loading_re().captures(&candidate) {
    let wrap_head = caps.get(1).unwrap().as_str();
    let hashes = caps.get(2).unwrap().as_str();
    let old_inner = caps.get(3).unwrap().as_str();
    let raw_title = Regex::new(r"^\s*#+\s*").unwrap().replace_all(wrap_head, "").trim().to_string();
    return (
      old_inner.trim().to_string(),
      clean_loading_title(&raw_title),
      Some(hashes.chars().count() as i64),
      Some(true),
    );
  }
  if max_quote_levels > 0 {
    let (stripped_body, n_stripped) = strip_leading_blockquote(cur_body, Some(max_quote_levels));
    if n_stripped > 0 {
      return (stripped_body.trim().to_string(), String::new(), None, None);
    }
  }
  (cur_body.trim().to_string(), String::new(), None, None)
}

fn wrap_child_include_block(
  inc_blk: &JsIncludeBlock,
  inc_attrs: &AttrsDict,
  child_meta: &Metadata,
  child_body: &str,
  child_h1_level: EffectiveH1,
  suppress_wrapper: bool,
  flt_spec: &InheritedFilter,
  dynamic_loading: bool,
) -> Result<String> {
  if child_body.trim().is_empty() {
    return Ok(String::new());
  }
  let child_quote_level = parse_quote_level(inc_attrs.get("quote").map(|s| s.as_str()));
  if suppress_wrapper {
    let (had_title, _) = {
      let (t, p) = resolve_title_from_attrs(inc_attrs, child_meta, "");
      (t, p)
    };
    let had_title = !had_title.is_empty();
    let new_open_tag = append_inherited_filter_to_open_tag(&inc_blk.open_tag, flt_spec, had_title);
    let mut inner = child_body.trim().to_string();
    if child_quote_level > 0 {
      inner = quote_markdown(&inner, child_quote_level);
    }
    return Ok(format!("{new_open_tag}\n{inner}\n</div>"));
  }
  let (unquoted_prev, _stripped) = strip_leading_blockquote(&inc_blk.body_raw, None);
  let loading_match = match_loading_details_wrapper(&unquoted_prev);
  let map_prev = CharMap::new(&unquoted_prev);
  let wrapped: String = if let Some((blk, _lvl, _inner)) = &loading_match {
    let head_src = slice_chars(&unquoted_prev, &map_prev, 0, blk.body_start);
    let wrap_head = set_summary_heading_level(&head_src, child_h1_level);
    let old_inner = &blk.body_raw;
    let wrap_tail = slice_chars(&unquoted_prev, &map_prev, blk.close_start, map_prev.char_len());
    let lead_ws_len = old_inner.len() - old_inner.trim_start().len();
    let lead_ws = if lead_ws_len > 0 { &old_inner[..lead_ws_len] } else { "\n\n" };
    let trail_ws_raw = &old_inner[old_inner.trim_end().len()..];
    let trail_ws = if trail_ws_raw.is_empty() { "\n" } else { trail_ws_raw };
    format!("{wrap_head}{lead_ws}{}{trail_ws}{wrap_tail}", child_body.trim())
  } else if let Ok(Some(caps)) = hash_loading_re().captures(&unquoted_prev) {
    let wrap_head = caps.get(1).unwrap().as_str();
    let old_inner = caps.get(3).unwrap().as_str();
    let lead_ws_len = old_inner.len() - old_inner.trim_start().len();
    let lead_ws = if lead_ws_len > 0 { &old_inner[..lead_ws_len] } else { "\n" };
    let trail_ws_raw = &old_inner[old_inner.trim_end().len()..];
    let trail_ws = if trail_ws_raw.is_empty() { "\n\n" } else { trail_ws_raw };
    format!("{wrap_head}{lead_ws}{}{trail_ws}", child_body.trim())
  } else {
    let (child_title, is_plain) = resolve_title_from_attrs(inc_attrs, child_meta, "");
    if !child_title.is_empty() {
      let disp_title = if dynamic_loading {
        format!("{child_title} …{{Loading}}…")
      } else {
        child_title.clone()
      };
      let summary_html = if is_plain || child_h1_level == EffectiveH1::BoldBracket {
        disp_title
      } else {
        format!("<h{}>{disp_title}</h{}>", child_h1_level.as_int().unwrap_or(2), child_h1_level.as_int().unwrap_or(2))
      };
      let classes: Vec<&str> = inc_attrs.get("class").map(|c| c.split_whitespace().collect()).unwrap_or_default();
      let open_attr = if classes.contains(&"collapsed") { "" } else { " open" };
      format!("<details{open_attr}><summary>{summary_html}</summary>\n\n{}\n</details>", child_body.trim())
    } else {
      child_body.trim().to_string()
    }
  };
  let wrapped = if child_quote_level > 0 {
    quote_markdown(wrapped.trim_matches('\n'), child_quote_level)
  } else {
    wrapped
  };
  Ok(format!("{}\n{}\n</div>", inc_blk.open_tag, wrapped.trim()))
}

#[allow(clippy::too_many_arguments)]
fn render_included_markdown(
  inc_meta: &Metadata,
  inc_content: &str,
  attrs: &AttrsDict,
  url: &str,
  target_fp: &str,
  container_fp: &str,
  h1_level: EffectiveH1,
  inherited_filters: &[InheritedFilter],
  strip_rel_url_shift: bool,
  prefill_nested: bool,
  hugo_base_dir: &str,
  visited_paths: &HashSet<String>,
  dynamic_loading: bool,
) -> Result<(String, bool)> {
  let mut rendered = apply_md_frontmatter_options(inc_meta, inc_content, attrs, url)?;
  let own_dp = attrs.get("detailspattern").map(|s| s.as_str());
  let own_dcp = attrs.get("detailcontentpattern").map(|s| s.as_str());
  let mut all_inherited: Vec<InheritedFilter> = parse_inherited_filters_attr(attrs.get("data-inherited-filters").map(|s| s.as_str()));
  all_inherited.extend(inherited_filters.iter().cloned());
  let abs_target = abspath_of(target_fp);
  let mut next_visited: HashSet<String> = visited_paths.clone();
  next_visited.insert(abs_target.clone());

  // Child resolver (captures environment by reference through a struct).
  struct Ctx<'a> {
    target_fp: &'a str,
    hugo_base_dir: &'a str,
    prefill_nested: bool,
    dynamic_loading: bool,
    next_visited: HashSet<String>,
  }
  fn resolve_child(
    ctx: &Ctx<'_>,
    inc_blk: &JsIncludeBlock,
    inc_attrs: &AttrsDict,
    flt_spec: &InheritedFilter,
  ) -> Option<String> {
    let child_url = inc_attrs.get("url").cloned().unwrap_or_default();
    let clean_child_url = child_url.split('#').next().unwrap_or("").split('?').next().unwrap_or("").to_string();
    let child_fp = if clean_child_url.is_empty() {
      None
    } else {
      seeker::resolve_include_file_path(&clean_child_url, ctx.hugo_base_dir, Some(ctx.target_fp))
    };
    let resolve_ok = match &child_fp {
      Some(fp) => Path::new(fp).is_file() && !ctx.next_visited.contains(&abspath_of(fp)),
      None => false,
    };
    if !resolve_ok {
      return filter_markdown_with_includes(
        &inc_blk.raw,
        Some(&flt_spec.details_pattern),
        Some(&flt_spec.detail_content_pattern),
        &flt_spec.summary_prefix,
        None,
      )
      .ok();
    }
    let child_fp = child_fp.unwrap();
    let mut child_md = MdFile::new(child_fp.clone(), None);
    let (child_meta, child_content) = match child_md.read() {
      Ok(v) => v,
      Err(_) => return None,
    };
    let child_h1 = effective_h1_level(
      inc_attrs.get("newlevelforh1").map(|s| s.as_str()),
      H1Offset::Int(0),
      2,
    );
    let (child_body, child_suppress) = match render_included_markdown(
      &child_meta,
      &child_content,
      inc_attrs,
      &child_url,
      &child_fp,
      ctx.target_fp,
      child_h1,
      &[flt_spec.clone()],
      false,
      ctx.prefill_nested,
      ctx.hugo_base_dir,
      &ctx.next_visited,
      ctx.dynamic_loading,
    ) {
      Ok(v) => v,
      Err(_) => return None,
    };
    wrap_child_include_block(
      inc_blk,
      inc_attrs,
      &child_meta,
      &child_body,
      child_h1,
      child_suppress,
      flt_spec,
      ctx.dynamic_loading,
    )
    .ok()
  }
  let ctx = Ctx {
    target_fp,
    hugo_base_dir,
    prefill_nested,
    dynamic_loading,
    next_visited: next_visited.clone(),
  };
  let child_resolver = |blk: &JsIncludeBlock, a: &AttrsDict, f: &InheritedFilter| -> Option<String> {
    resolve_child(&ctx, blk, a, f)
  };

  if !is_trivial_detail_filter(own_dp, own_dcp) {
    rendered = filter_markdown_with_includes(&rendered, own_dp, own_dcp, "", Some(&child_resolver))?;
  }
  let (own_title, _) = resolve_title_from_attrs(attrs, inc_meta, "");
  let mut suppress_wrapper = false;
  for flt in &all_inherited {
    if rendered.trim().is_empty() {
      suppress_wrapper = true;
      break;
    }
    let f_dp = if flt.details_pattern.is_empty() { ".*" } else { flt.details_pattern.as_str() };
    let f_dcp = if flt.detail_content_pattern.is_empty() { ".*" } else { flt.detail_content_pattern.as_str() };
    let f_prefix = flt.summary_prefix.as_str();
    let f_details_pat = compile_optional_detail_pattern(Some(f_dp))?;
    let f_content_pat = compile_optional_detail_pattern(Some(f_dcp))?;
    if f_details_pat.is_none() && f_content_pat.is_none() {
      continue;
    }
    let f_use_path = f_details_pat.is_some() && f_dp.contains('/');
    let own_path = if !f_prefix.is_empty() {
      if own_title.is_empty() { f_prefix.to_string() } else { format!("{f_prefix}/{own_title}") }
    } else {
      own_title.clone()
    };
    let title_matches = !suppress_wrapper
      && !own_title.is_empty()
      && (f_details_pat.is_none()
        || fm_matches(f_details_pat.as_ref().unwrap(), &own_title)
        || (f_use_path && fm_matches(f_details_pat.as_ref().unwrap(), &own_path)));
    let content_matches = title_matches
      && (f_content_pat.is_none()
        || fm_matches(f_content_pat.as_ref().unwrap(), &extract_detail_content_text(&rendered)));
    if title_matches && content_matches {
      continue;
    }
    let next_prefix = if !suppress_wrapper && !own_title.is_empty() { own_path.clone() } else { f_prefix.to_string() };
    suppress_wrapper = true;
    rendered = filter_markdown_with_includes(&rendered, Some(f_dp), Some(f_dcp), &next_prefix, Some(&child_resolver))?;
  }
  if rendered.trim().is_empty() {
    return Ok((String::new(), suppress_wrapper || !all_inherited.is_empty()));
  }
  if prefill_nested && rendered.contains("js_include") {
    rendered = surgical_prefill_content(&rendered, target_fp, None, hugo_base_dir, false, false, true)?.0;
  }
  rendered = section_helper::fix_headers(&rendered, &h1_level.as_str())?;
  if abspath_of(target_fp) != abspath_of(container_fp) {
    let parent = if strip_rel_url_shift { None } else { Some(h1_level) };
    rendered = relativize_html_attrs(&rendered, target_fp, container_fp, parent)?;
  }
  Ok((rendered, suppress_wrapper))
}

fn abspath_of(p: &str) -> String {
  if p.starts_with('/') {
    seeker::normpath(p)
  } else {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    seeker::normpath(&format!("{}/{}", cwd.to_string_lossy(), p))
  }
}

#[allow(clippy::too_many_arguments)]
fn prepare_included_content(
  inc_meta: &Metadata,
  inc_content: &str,
  attrs: &AttrsDict,
  url: &str,
  target_fp: &str,
  container_fp: &str,
  h1_level: EffectiveH1,
  strip_rel_url_shift: bool,
  prefill_nested: bool,
  hugo_base_dir: &str,
) -> Result<String> {
  Ok(render_included_markdown(
    inc_meta,
    inc_content,
    attrs,
    url,
    target_fp,
    container_fp,
    h1_level,
    &[],
    strip_rel_url_shift,
    prefill_nested,
    hugo_base_dir,
    &HashSet::new(),
    true,
  )?
  .0)
}

// ---------- prefill (span-based) ----------

fn offset_from_effective(h: EffectiveH1) -> H1Offset {
  match h {
    EffectiveH1::Level(n) => H1Offset::Int(n),
    EffectiveH1::BoldBracket => H1Offset::BoldBracket,
  }
}

/// Prefill one js_include block; returns replacement block HTML, or None
/// when the block should be left untouched (only on hard failures that
/// the Python would also leave — resolution failures empty the div,
/// mirroring the bs4 empty_tag-first behaviour).
#[allow(clippy::too_many_arguments)]
pub fn prefill_js_include_block(
  block: &JsIncludeBlock,
  container_file_path: &str,
  h1_level_offset: H1Offset,
  hugo_base_dir: &str,
  dynamic_loading: bool,
  hash_title_flag: bool,
) -> Result<Option<String>> {
  let mut attrs_list = seeker::parse_open_tag_attrs(&block.open_tag);
  let attrs = attrs_to_map(&attrs_list);
  let url = attrs.get("url").cloned().unwrap_or_default();
  let clean_url = url.split('#').next().unwrap_or("").split('?').next().unwrap_or("").to_string();
  let empty_div = |attrs_list: &seeker::Attrs| -> String {
    format!("{}</div>", seeker::format_open_tag(attrs_list))
  };
  let mut file_path = seeker::file_path_from_url(&clean_url, hugo_base_dir, Some(container_file_path));
  let mut url_owned = url.clone();
  if file_path.is_none() {
    let new_url = if clean_url.ends_with(".md") {
      clean_url[..clean_url.len() - 3].to_string()
    } else if clean_url.ends_with(".md/") {
      clean_url[..clean_url.len() - 1].to_string()
    } else {
      format!("{}.md", clean_url.trim_end_matches('/'))
    };
    let new_url = new_url
      .replace("/content/", "/")
      .replace("/static/", "/")
      .replace("//", "/");
    file_path = seeker::file_path_from_url(&new_url, hugo_base_dir, Some(container_file_path));
    match &file_path {
      None => {
        let attrs_list = seeker::set_tag_attr(&attrs_list, "unfilled", None);
        return Ok(Some(empty_div(&attrs_list)));
      }
      Some(_) => {
        url_owned = new_url;
        attrs_list = seeker::set_tag_attr(&attrs_list, "url", Some(&url_owned));
      }
    }
  }
  let file_path = file_path.unwrap();
  attrs_list = seeker::set_tag_attr(&attrs_list, "unfilled", None);
  let open_tag_clean = seeker::format_open_tag(&attrs_list);
  let mut md_file = MdFile::new(file_path.clone(), None);
  let (metadata, content_raw) = md_file.read()?;
  let h1_level = effective_h1_level(
    attrs.get("newlevelforh1").map(|s| s.as_str()),
    h1_level_offset,
    2,
  );
  if file_path == container_file_path {
    return Ok(Some(empty_div(&attrs_list)));
  }
  let attrs_map = attrs_to_map(&seeker::parse_open_tag_attrs(&block.open_tag));
  let has_filters = !is_trivial_detail_filter(
    attrs_map.get("detailspattern").map(|s| s.as_str()),
    attrs_map.get("detailcontentpattern").map(|s| s.as_str()),
  ) || !parse_inherited_filters_attr(attrs_map.get("data-inherited-filters").map(|s| s.as_str())).is_empty();
  let mut suppress_wrapper = false;
  let mut rendered: String;
  if has_filters {
    let (r, suppress) = render_included_markdown(
      &metadata,
      &content_raw,
      &attrs_map,
      &url_owned,
      &file_path,
      &file_path,
      h1_level,
      &[],
      true,
      false,
      hugo_base_dir,
      &HashSet::new(),
      dynamic_loading,
    )?;
    rendered = r;
    suppress_wrapper = suppress;
    if suppress_wrapper && rendered.trim().is_empty() {
      return Ok(Some(String::new()));
    }
    if rendered.contains("js_include") {
      rendered = prefill_all_includes_span(&rendered, &file_path, offset_from_effective(h1_level), hugo_base_dir, dynamic_loading)?;
    }
    rendered = relativize_html_attrs(&rendered, &file_path, container_file_path, None)?;
  } else {
    rendered = apply_md_frontmatter_options(&metadata, &content_raw, &attrs_map, &url_owned)?;
    rendered = section_helper::fix_headers(&rendered, &h1_level.as_str())?;
    if rendered.contains("js_include") {
      rendered = prefill_all_includes_span(&rendered, &file_path, offset_from_effective(h1_level), hugo_base_dir, dynamic_loading)?;
    }
    rendered = relativize_html_attrs(&rendered, &file_path, container_file_path, None)?;
  }
  let (mut title, is_plain) = resolve_title_from_attrs(&attrs_map, &metadata, "UNKNOWN_TITLE");
  if suppress_wrapper {
    title = String::new();
  }
  if title != "UNKNOWN_TITLE" && dynamic_loading && !title.is_empty() {
    title = format!("{title} …{{Loading}}…");
  }
  let title = title.trim().to_string();
  let hash_title = hash_title_flag
    || Path::new(container_file_path).file_name().map(|s| s.to_string_lossy().into_owned()) == Some("full.md".to_string());
  let classes: Vec<&str> = attrs_map.get("class").map(|c| c.split_whitespace().collect()).unwrap_or_default();
  let quote_level = parse_quote_level(attrs_map.get("quote").map(|s| s.as_str()));
  let is_hash_branch = !classes.contains(&"collapsed") && hash_title;
  let raw_block: String = if !title.is_empty() {
    if is_hash_branch {
      let title_line = if h1_level != EffectiveH1::BoldBracket && !is_plain {
        let lvl = h1_level.as_int().unwrap_or(2);
        format!("{} {title}", "#".repeat(lvl as usize))
      } else {
        format!("**{title}**")
      };
      format!("{title_line}\n\n{rendered}")
    } else {
      let summary_html = if is_plain || h1_level == EffectiveH1::BoldBracket {
        title.clone()
      } else {
        let lvl = h1_level.as_int().unwrap_or(2);
        format!("<h{lvl}>{title}</h{lvl}>")
      };
      let open_attr = if classes.contains(&"collapsed") { "" } else { " open" };
      format!("<details{open_attr}><summary>{summary_html}</summary>\n\n{rendered}\n</details>")
    }
  } else {
    rendered.clone()
  };
  let raw_block = if quote_level > 0 {
    quote_markdown(&raw_block, quote_level)
  } else {
    raw_block
  };
  if title.is_empty() && rendered.trim().is_empty() {
    return Ok(Some(empty_div(&attrs_list)));
  }
  if dynamic_loading {
    Ok(Some(format!("{open_tag_clean}\n\n{raw_block}\n\n</div>")))
  } else {
    Ok(Some(raw_block))
  }
}

/// Prefill every top-level js_include in `content` (span-based equivalent
/// of transform_includes_with_soup + prefill_include).
pub fn prefill_all_includes_span(
  content: &str,
  container_file_path: &str,
  h1_level_offset: H1Offset,
  hugo_base_dir: &str,
  dynamic_loading: bool,
) -> Result<String> {
  if !content.contains("js_include") {
    return Ok(content.to_string());
  }
  // List-item guard from the Python impl.
  let content_pre = FancyRegex::new(r"(?=\n|^)( *[-*] .+)<div")
    .unwrap()
    .replace_all(content, "$1\n\n<div")
    .into_owned();
  let blocks = seeker::parse_js_includes(&content_pre, false, None, None, false, true)?;
  if blocks.is_empty() {
    return Ok(content_pre);
  }
  let map = CharMap::new(&content_pre);
  let mut edits: Vec<(usize, usize, String)> = Vec::new();
  for block in &blocks {
    if let Some(replacement) = prefill_js_include_block(
      block,
      container_file_path,
      h1_level_offset,
      hugo_base_dir,
      dynamic_loading,
      false,
    )? {
      edits.push((block.start, block.end, replacement));
    }
  }
  Ok(apply_edits_desc(&content_pre, edits))
}

/// Port of `prefill_includes` (directory driver).
pub fn prefill_includes(
  dir_path: &str,
  file_name_filter: Option<&dyn Fn(&Path) -> bool>,
  dry_run: bool,
  hugo_base_dir: &str,
  dynamic_loading: bool,
  h1_level_offset: i64,
) -> Result<()> {
  let md_files = crate::library::get_md_files_from_path(dir_path, "**/*.md", file_name_filter)?;
  for md_file in &md_files {
    let mut mf = md_file.clone();
    let (metadata, content) = mf.read()?;
    let container = metadata
      .get("_file_path")
      .and_then(|v| v.as_str())
      .unwrap_or(&mf.file_path)
      .to_string();
    let new_content = prefill_all_includes_span(
      &content,
      &container,
      H1Offset::Int(h1_level_offset),
      hugo_base_dir,
      dynamic_loading,
    )?;
    mf.replace_content_metadata(Some(&new_content), None, dry_run, false)?;
  }
  Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub struct JsDiv {
  pub start: usize,
  pub open_end: usize,
  pub body_start: usize,
  pub body_end: usize,
  pub end: usize,
  pub open_tag: String,
}

/// Port of `find_js_include_divs`.
pub fn find_js_include_divs(content: &str, skip_fenced_code: bool) -> Result<Vec<JsDiv>> {
  Ok(seeker::parse_js_includes(content, true, None, None, false, skip_fenced_code)?
    .into_iter()
    .map(|b| JsDiv {
      start: b.start,
      open_end: b.open_end,
      body_start: b.open_end,
      body_end: b.close_start,
      end: b.end,
      open_tag: b.open_tag,
    })
    .collect())
}

pub enum UrlFilter<'a> {
  Pattern(&'a str),
  Callable(&'a dyn Fn(&str) -> bool),
}

impl<'a> UrlFilter<'a> {
  pub fn matches(&self, url: &str) -> Result<bool> {
    Ok(match self {
      UrlFilter::Pattern(p) => FancyRegex::new(p)?.find(url)?.is_some(),
      UrlFilter::Callable(f) => f(url),
    })
  }
}

/// Port of `surgical_prefill_content`.
pub fn surgical_prefill_content(
  content: &str,
  container_file_path: &str,
  url_filter: Option<&UrlFilter<'_>>,
  hugo_base_dir: &str,
  only_if_prefilled: bool,
  only_if_empty: bool,
  skip_fenced_code: bool,
) -> Result<(String, usize)> {
  if only_if_prefilled && only_if_empty {
    return Err(MdError::msg("Cannot specify both only_if_prefilled and only_if_empty"));
  }
  if !content.contains("js_include") {
    return Ok((content.to_string(), 0));
  }
  let all_divs = find_js_include_divs(content, skip_fenced_code)?;
  let map = CharMap::new(content);
  let mut sorted_divs: Vec<&JsDiv> = all_divs.iter().collect();
  sorted_divs.sort_by(|a, b| a.start.cmp(&b.start).then((b.end - b.start).cmp(&(a.end - a.start))));
  let mut target_divs: Vec<(JsDiv, String, AttrsDict, String)> = Vec::new();
  let mut covered: Vec<(usize, usize)> = Vec::new();
  for d in sorted_divs {
    if covered.iter().any(|(a, b)| *a <= d.start && d.end <= *b) {
      continue;
    }
    let attrs = attrs_to_map(&seeker::parse_open_tag_attrs(&d.open_tag));
    let url = attrs.get("url").cloned().unwrap_or_default();
    if url.is_empty() {
      continue;
    }
    if let Some(filter) = url_filter {
      if !filter.matches(&url)? {
        continue;
      }
    }
    let body_text = slice_chars(content, &map, d.body_start, d.body_end);
    if only_if_empty && !body_text.trim().is_empty() {
      covered.push((d.start, d.end));
      continue;
    }
    let clean_url = url.split('#').next().unwrap_or("").split('?').next().unwrap_or("").to_string();
    let file_path = seeker::resolve_include_file_path(&clean_url, hugo_base_dir, Some(container_file_path));
    let Some(file_path) = file_path else { continue };
    if file_path == container_file_path || !Path::new(&file_path).is_file() {
      continue;
    }
    if only_if_prefilled && body_text.trim().is_empty() {
      continue;
    }
    target_divs.push((d.clone(), url, attrs, file_path));
    covered.push((d.start, d.end));
  }
  let mut edits: Vec<(usize, usize, String)> = Vec::new();
  for (d, url, attrs, target_fp) in &target_divs {
    if attrs.contains_key("data-inherited-filters") {
      let norm_attrs = normalize_open_tag_inherited_filters(&seeker::parse_open_tag_attrs(&d.open_tag));
      let norm_open_tok = seeker::format_open_tag(&norm_attrs);
      if norm_open_tok != d.open_tag {
        edits.push((d.start, d.open_end, norm_open_tok));
      }
    }
    let mut target_md = MdFile::new(target_fp.clone(), None);
    let (inc_meta, inc_content) = target_md.read()?;
    let cur_body = slice_chars(content, &map, d.body_start, d.body_end);
    let (unquoted_body, stripped_levels) = strip_leading_blockquote(&cur_body, None);
    let body_for_match = if stripped_levels > 0 { unquoted_body.clone() } else { cur_body.clone() };
    let loading_match = match_loading_details_wrapper(&body_for_match);
    let hash_match = if loading_match.is_some() {
      None
    } else {
      hash_loading_re().captures(&body_for_match).ok().flatten()
    };
    let new_body: String = if let Some((blk, h_lvl_str, _)) = &loading_match {
      let map_bfm = CharMap::new(&body_for_match);
      let wrap_tail = slice_chars(&body_for_match, &map_bfm, blk.close_start, map_bfm.char_len());
      let raw_nl: Option<String> = attrs
        .get("newlevelforh1")
        .cloned()
        .or_else(|| h_lvl_str.clone());
      let h1_level = effective_h1_level(raw_nl.as_deref(), H1Offset::Int(0), 2);
      let head_src = slice_chars(&body_for_match, &map_bfm, 0, blk.body_start);
      let wrap_head = set_summary_heading_level(&head_src, h1_level);
      let rendered = prepare_included_content(
        &inc_meta,
        &inc_content,
        attrs,
        url,
        target_fp,
        container_file_path,
        h1_level,
        false,
        false,
        hugo_base_dir,
      )?;
      let old_inner = &blk.body_raw;
      let lead_ws_len = old_inner.len() - old_inner.trim_start().len();
      let lead_ws = if lead_ws_len > 0 { &old_inner[..lead_ws_len] } else { "\n\n" };
      let trail_ws_raw = &old_inner[old_inner.trim_end().len()..];
      let trail_ws = if trail_ws_raw.is_empty() { "\n" } else { trail_ws_raw };
      format!("{wrap_head}{lead_ws}{}{trail_ws}{wrap_tail}", rendered.trim())
    } else if let Some(caps) = &hash_match {
      let wrap_head_raw = caps.get(1).unwrap().as_str();
      let hashes = caps.get(2).unwrap().as_str();
      let old_inner = caps.get(3).unwrap().as_str();
      let raw_nl: Option<String> = attrs
        .get("newlevelforh1")
        .cloned()
        .or_else(|| Some(hashes.chars().count().to_string()));
      let h1_level = effective_h1_level(raw_nl.as_deref(), H1Offset::Int(0), 2);
      let wrap_head = match h1_level {
        EffectiveH1::Level(lvl) if lvl as usize != hashes.chars().count() => {
          Regex::new(r"^(#+)(\s+)")
            .unwrap()
            .replace(wrap_head_raw, format!("{}{}", "#".repeat(lvl as usize), "$2").as_str())
            .into_owned()
        }
        EffectiveH1::BoldBracket => Regex::new(r"^#+\s+(.+?)\s*$")
          .unwrap()
          .replace(wrap_head_raw, "**$1**\n")
          .into_owned(),
        _ => wrap_head_raw.to_string(),
      };
      let rendered = prepare_included_content(
        &inc_meta,
        &inc_content,
        attrs,
        url,
        target_fp,
        container_file_path,
        h1_level,
        false,
        false,
        hugo_base_dir,
      )?;
      let lead_ws_len = old_inner.len() - old_inner.trim_start().len();
      let lead_ws = if lead_ws_len > 0 { &old_inner[..lead_ws_len] } else { "\n" };
      let trail_ws_raw = &old_inner[old_inner.trim_end().len()..];
      let trail_ws = if trail_ws_raw.is_empty() { "\n\n" } else { trail_ws_raw };
      format!("{wrap_head}{lead_ws}{}{trail_ws}", rendered.trim())
    } else {
      let h1_level = effective_h1_level(attrs.get("newlevelforh1").map(|s| s.as_str()), H1Offset::Int(0), 2);
      let rendered = prepare_included_content(
        &inc_meta,
        &inc_content,
        attrs,
        url,
        target_fp,
        container_file_path,
        h1_level,
        false,
        false,
        hugo_base_dir,
      )?;
      format!("\n{}\n", rendered.trim())
    };
    let quote_level = parse_quote_level(attrs.get("quote").map(|s| s.as_str()));
    let mut new_body = new_body;
    if quote_level > 0 {
      let quoted = quote_markdown(new_body.trim_matches('\n'), quote_level);
      new_body = if quoted.is_empty() {
        "\n".to_string()
      } else {
        format!("\n\n{quoted}\n\n")
      };
    } else if stripped_levels > 0 && (loading_match.is_some() || hash_match.is_some()) {
      new_body = format!("\n{}\n", new_body.trim_matches('\n'));
    }
    if new_body != cur_body {
      edits.push((d.body_start, d.body_end, new_body));
    }
  }
  if edits.is_empty() {
    return Ok((content.to_string(), 0));
  }
  let n_edits = edits.len();
  Ok((apply_edits_desc(content, edits), n_edits))
}

/// Port of `surgical_prefill_includes` (directory driver).
pub fn surgical_prefill_includes(
  dir_path: &str,
  url_filter: Option<&UrlFilter<'_>>,
  file_name_filter: Option<&dyn Fn(&Path) -> bool>,
  hugo_base_dir: &str,
  only_if_prefilled: bool,
  only_if_empty: bool,
  dry_run: bool,
) -> Result<()> {
  let md_files = crate::library::get_md_files_from_path(dir_path, "**/*.md", file_name_filter)?;
  for md_file in &md_files {
    let mut mf = md_file.clone();
    let (metadata, content) = mf.read()?;
    let container = metadata
      .get("_file_path")
      .and_then(|v| v.as_str())
      .unwrap_or(&mf.file_path)
      .to_string();
    let (new_content, _n) =
      surgical_prefill_content(&content, &container, url_filter, hugo_base_dir, only_if_prefilled, only_if_empty, true)?;
    mf.replace_content_metadata(Some(&new_content), None, dry_run, false)?;
  }
  Ok(())
}

/// Port of `surgical_prefill_transitive`.
pub fn surgical_prefill_transitive(
  dir_paths: &[String],
  changed_file_paths: &[String],
  hugo_base_dir: &str,
  exclude_path_substrings: &[&str],
  skip_sources_with_empty_includes: bool,
  only_if_prefilled: bool,
  require_balanced_tags: bool,
  max_passes: usize,
  dry_run: bool,
) -> Result<HashSet<String>> {
  let mut abs_url_cache: HashMap<String, Option<String>> = HashMap::new();
  let mut rev_deps: HashMap<String, HashSet<String>> = HashMap::new();
  fn resolve_abs(
    url: &str,
    container_fp: &str,
    hugo_base_dir: &str,
    cache: &mut HashMap<String, Option<String>>,
  ) -> Option<String> {
    if url.starts_with('/') {
      if let Some(cached) = cache.get(url) {
        return cached.clone();
      }
      let tgt = seeker::resolve_include_file_path(url, hugo_base_dir, Some(container_fp));
      let res = tgt.map(|t| abspath_of(&t));
      cache.insert(url.to_string(), res.clone());
      return res;
    }
    seeker::resolve_include_file_path(url, hugo_base_dir, Some(container_fp)).map(|t| abspath_of(&t))
  }
  fn index_host_urls(
    fp: &str,
    txt: &str,
    hugo_base_dir: &str,
    cache: &mut HashMap<String, Option<String>>,
    rev_deps: &mut HashMap<String, HashSet<String>>,
  ) -> Result<()> {
    for blk in seeker::parse_js_includes(txt, true, None, None, true, true)? {
      if let Some(tgt_abs) = resolve_abs(&blk.url, fp, hugo_base_dir, cache) {
        rev_deps.entry(tgt_abs).or_default().insert(fp.to_string());
      }
    }
    Ok(())
  }
  let excluded = |p: &str| exclude_path_substrings.iter().any(|ex| p.contains(ex));
  let mut seen_cands: HashSet<String> = HashSet::new();
  let mut in_memory_texts: HashMap<String, String> = HashMap::new();
  for root in dir_paths {
    if !Path::new(root).exists() {
      continue;
    }
    let mut stack: Vec<PathBuf> = vec![PathBuf::from(root)];
    while let Some(dir) = stack.pop() {
      let read = match std::fs::read_dir(&dir) {
        Ok(r) => r,
        Err(_) => continue,
      };
      let mut entries: Vec<_> = read.flatten().collect();
      entries.sort_by_key(|e| e.file_name());
      for entry in &entries {
        let path = entry.path();
        if path.is_dir() {
          let name = entry.file_name().to_string_lossy().into_owned();
          if name != ".git" && !excluded(&name) {
            stack.push(path);
          }
        } else if path.extension().map(|e| e == "md").unwrap_or(false) {
          let fp = abspath_of(&path.to_string_lossy());
          if seen_cands.contains(&fp) || excluded(&fp) {
            continue;
          }
          let txt = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => continue,
            Err(e) => return Err(e.into()),
          };
          if txt.contains("js_include") {
            seen_cands.insert(fp.clone());
            index_host_urls(&fp, &txt, hugo_base_dir, &mut abs_url_cache, &mut rev_deps)?;
          }
        }
      }
    }
  }
  let mut unfilled_cache: HashMap<String, bool> = HashMap::new();
  fn has_empty_nested_include(
    fp: &str,
    in_memory_texts: &HashMap<String, String>,
    unfilled_cache: &mut HashMap<String, bool>,
  ) -> Result<bool> {
    if let Some(v) = unfilled_cache.get(fp) {
      return Ok(*v);
    }
    let txt = match in_memory_texts.get(fp) {
      Some(t) => t.clone(),
      None => match std::fs::read_to_string(fp) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
          unfilled_cache.insert(fp.to_string(), false);
          return Ok(false);
        }
        Err(e) => return Err(e.into()),
      },
    };
    if !txt.contains("js_include") {
      unfilled_cache.insert(fp.to_string(), false);
      return Ok(false);
    }
    let divs = find_js_include_divs(&txt, true)?;
    let map = CharMap::new(&txt);
    let res = divs.iter().any(|d| {
      txt[map.byte_index(d.body_start)..map.byte_index(d.body_end)].trim().is_empty()
    });
    unfilled_cache.insert(fp.to_string(), res);
    Ok(res)
  }
  let mut frontier: HashSet<String> = changed_file_paths
    .iter()
    .filter(|p| !p.is_empty())
    .map(|p| abspath_of(p))
    .collect();
  let mut expanded_sources: HashSet<String> = HashSet::new();
  let mut touched_files: HashSet<String> = HashSet::new();
  let mut pass_num = 0usize;
  while !frontier.is_empty() && pass_num < max_passes {
    pass_num += 1;
    expanded_sources.extend(frontier.iter().cloned());
    let wave_candidates: Vec<String> = {
      let mut s: Vec<String> = frontier
        .iter()
        .flat_map(|src| rev_deps.get(src).map(|v| v.iter().cloned().collect::<Vec<_>>()).unwrap_or_default())
        .collect();
      s.sort();
      s.dedup();
      s
    };
    let frontier_snapshot = frontier.clone();
    let mut newly_changed: HashSet<String> = HashSet::new();
    for fp in &wave_candidates {
      let orig = match in_memory_texts.get(fp) {
        Some(t) => t.clone(),
        None => std::fs::read_to_string(fp)?,
      };
      let fp_owned = fp.clone();
      let front_snapshot = frontier_snapshot.clone();
      let url_match = |url: &str| -> bool {
        let Some(tgt_abs) = resolve_abs(url, &fp_owned, hugo_base_dir, &mut HashMap::new()) else {
          return false;
        };
        if !front_snapshot.contains(&tgt_abs) {
          return false;
        }
        if skip_sources_with_empty_includes {
          let mut cache = HashMap::new();
          let has_empty = has_empty_nested_include(&tgt_abs, &in_memory_texts, &mut cache)
            .unwrap_or(false);
          if has_empty {
            return false;
          }
        }
        true
      };
      let (updated, n_divs) = surgical_prefill_content(
        &orig,
        fp,
        Some(&UrlFilter::Callable(&url_match)),
        hugo_base_dir,
        only_if_prefilled,
        false,
        true,
      )?;
      if n_divs > 0 && updated != orig {
        if require_balanced_tags
          && seeker::has_balanced_tags(&orig, false, true)
          && !seeker::has_balanced_tags(&updated, false, true)
        {
          continue;
        }
        if dry_run {
          in_memory_texts.insert(fp.clone(), updated.clone());
        } else {
          std::fs::write(fp, &updated)?;
        }
        touched_files.insert(fp.clone());
        unfilled_cache.remove(fp);
        index_host_urls(fp, &updated, hugo_base_dir, &mut abs_url_cache, &mut rev_deps)?;
        if !expanded_sources.contains(fp) {
          newly_changed.insert(fp.clone());
        }
      }
    }
    frontier = newly_changed;
  }
  Ok(touched_files)
}

pub enum DeincludeTitle<'a> {
  Default,
  Fixed(&'a str),
  Callable(&'a dyn Fn(&str, &str, &str) -> Option<String>),
}

/// Port of `deinclude_content`.
pub fn deinclude_content(
  content: &str,
  container_file_path: &str,
  url_filter: Option<&UrlFilter<'_>>,
  prefill: bool,
  title: &DeincludeTitle<'_>,
  preserve_open_state: bool,
  hugo_base_dir: &str,
  skip_fenced_code: bool,
) -> Result<(String, Vec<String>)> {
  if !content.contains("js_include") {
    return Ok((content.to_string(), Vec::new()));
  }
  let all_divs = find_js_include_divs(content, skip_fenced_code)?;
  let map = CharMap::new(content);
  let mut sorted_divs: Vec<&JsDiv> = all_divs.iter().collect();
  sorted_divs.sort_by(|a, b| a.start.cmp(&b.start).then((b.end - b.start).cmp(&(a.end - a.start))));
  let mut target_divs: Vec<(JsDiv, String, AttrsDict, Option<String>)> = Vec::new();
  let mut covered: Vec<(usize, usize)> = Vec::new();
  for d in sorted_divs {
    if covered.iter().any(|(a, b)| *a <= d.start && d.end <= *b) {
      continue;
    }
    let attrs = attrs_to_map(&seeker::parse_open_tag_attrs(&d.open_tag));
    let url = attrs.get("url").cloned().unwrap_or_default();
    if url.is_empty() {
      continue;
    }
    if let Some(filter) = url_filter {
      if !filter.matches(&url)? {
        continue;
      }
    }
    let clean_url = url.split('#').next().unwrap_or("").split('?').next().unwrap_or("").to_string();
    let file_path = seeker::resolve_include_file_path(&clean_url, hugo_base_dir, Some(container_file_path));
    if prefill {
      let bad = match &file_path {
        None => true,
        Some(fp) => fp == container_file_path || !Path::new(fp).is_file(),
      };
      if bad {
        continue;
      }
    }
    target_divs.push((d.clone(), url, attrs, file_path));
    covered.push((d.start, d.end));
  }
  if target_divs.is_empty() {
    return Ok((content.to_string(), Vec::new()));
  }
  let mut edits: Vec<(usize, usize, String)> = Vec::new();
  let mut deincluded_paths: Vec<String> = Vec::new();
  for (d, url, attrs, target_fp) in &target_divs {
    let cur_body = slice_chars(content, &map, d.body_start, d.body_end);
    let quote_level = parse_quote_level(attrs.get("quote").map(|s| s.as_str()));
    let (existing_inner, existing_summary, existing_h1, existing_open) =
      extract_existing_wrapper(&cur_body, quote_level as usize);
    let has_class_attr = attrs.contains_key("class");
    let classes: Vec<&str> = attrs.get("class").map(|c| c.split_whitespace().collect()).unwrap_or_default();
    let is_collapsed = classes.contains(&"collapsed");
    let raw_nl: Option<String> = existing_h1.map(|n| n.to_string()).or_else(|| attrs.get("newlevelforh1").cloned());
    let h1_level = effective_h1_level(raw_nl.as_deref(), H1Offset::Int(0), 2);
    let mut inc_meta = Metadata::new();
    let inner_body: String = if prefill {
      let target = target_fp.clone().unwrap_or_default();
      let mut mf = MdFile::new(target.clone(), None);
      let (meta, inc_content) = mf.read()?;
      inc_meta = meta;
      let rendered = prepare_included_content(
        &inc_meta,
        &inc_content,
        attrs,
        url,
        &target,
        container_file_path,
        h1_level,
        false,
        true,
        hugo_base_dir,
      )?;
      rendered.trim().to_string()
    } else {
      filter_details_by_pattern(
        &existing_inner,
        attrs.get("detailspattern").map(|s| s.as_str()),
        attrs.get("detailcontentpattern").map(|s| s.as_str()),
        "",
      )?
    };
    let (default_title, _) = resolve_title_from_attrs(attrs, &inc_meta, &existing_summary);
    let final_title: String = match title {
      DeincludeTitle::Callable(f) => f(url, &d.open_tag, &default_title).unwrap_or_default(),
      DeincludeTitle::Fixed(s) => s.to_string(),
      DeincludeTitle::Default => default_title,
    };
    let replacement = if !final_title.is_empty() {
      let is_open = if preserve_open_state {
        if has_class_attr {
          !is_collapsed
        } else {
          existing_open.unwrap_or(true)
        }
      } else {
        true
      };
      let open_attr = if is_open { " open" } else { "" };
      let sep = if inner_body.starts_with("<details") { "\n" } else { "\n\n" };
      format!("<details{open_attr}><summary>{final_title}</summary>{sep}{inner_body}\n</details>")
    } else {
      inner_body.clone()
    };
    let replacement = if quote_level > 0 {
      quote_markdown(&replacement, quote_level)
    } else {
      replacement
    };
    edits.push((d.start, d.end, replacement));
    if let Some(fp) = target_fp {
      deincluded_paths.push(abspath_of(fp));
    }
  }
  Ok((apply_edits_desc(content, edits), deincluded_paths))
}

fn find_referenced_paths(
  candidate_paths: &HashSet<String>,
  reference_check_roots: &[String],
  in_memory_texts: &HashMap<String, String>,
  hugo_base_dir: &str,
) -> Result<HashSet<String>> {
  if candidate_paths.is_empty() || reference_check_roots.is_empty() {
    return Ok(HashSet::new());
  }
  let skip_dir_names: HashSet<&str> = [".git", "public", "resources", "node_modules"].into_iter().collect();
  let mut tokens: HashSet<String> = HashSet::new();
  for p in candidate_paths {
    let bn = Path::new(p).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    if bn == "_index.md" {
      tokens.insert(
        Path::new(p)
          .parent()
          .and_then(|x| x.file_name())
          .map(|s| s.to_string_lossy().into_owned())
          .unwrap_or_default(),
      );
    } else if let Some(stripped) = bn.strip_suffix(".md") {
      tokens.insert(stripped.to_string());
    } else {
      tokens.insert(bn);
    }
  }
  let mut all_files: Vec<String> = Vec::new();
  let mut seen: HashSet<String> = HashSet::new();
  for root in reference_check_roots {
    if Path::new(root).is_file() {
      let ap = abspath_of(root);
      if seen.insert(ap.clone()) {
        all_files.push(ap);
      }
      continue;
    }
    if !Path::new(root).exists() {
      continue;
    }
    let mut stack: Vec<PathBuf> = vec![PathBuf::from(root)];
    while let Some(dir) = stack.pop() {
      let Ok(read) = std::fs::read_dir(&dir) else { continue };
      let mut entries: Vec<_> = read.flatten().collect();
      entries.sort_by_key(|e| e.file_name());
      for entry in entries {
        let path = entry.path();
        if path.is_dir() {
          let name = entry.file_name().to_string_lossy().into_owned();
          if !skip_dir_names.contains(name.as_str()) && !name.starts_with("build_") {
            stack.push(path);
          }
        } else if path.extension().map(|e| e == "md").unwrap_or(false) {
          let ap = abspath_of(&path.to_string_lossy());
          if seen.insert(ap.clone()) {
            all_files.push(ap);
          }
        }
      }
    }
  }
  fn url_stem(u: &str) -> String {
    let clean = u.split('#').next().unwrap_or("").split('?').next().unwrap_or("").trim_end_matches('/');
    let bn = Path::new(clean).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    bn.strip_suffix(".md").map(|s| s.to_string()).unwrap_or(bn)
  }
  fn refs_in_file(
    fp: &str,
    tokens: &HashSet<String>,
    candidate_paths: &HashSet<String>,
    in_memory_texts: &HashMap<String, String>,
    hugo_base_dir: &str,
  ) -> Result<HashSet<String>> {
    let txt = match in_memory_texts.get(fp) {
      Some(t) => t.clone(),
      None => match std::fs::read_to_string(fp) {
        Ok(t) => t,
        Err(_) => return Ok(HashSet::new()),
      },
    };
    let has_inc = txt.contains("js_include");
    let has_link = txt.contains("](");
    if !has_inc && !has_link {
      return Ok(HashSet::new());
    }
    let mut hits = HashSet::new();
    let check = |u: &str, hits: &mut HashSet<String>| {
      if !tokens.contains(&url_stem(u)) {
        return;
      }
      if let Some(tgt) = seeker::resolve_include_file_path(u, hugo_base_dir, Some(fp)) {
        let tgt_abs = abspath_of(&tgt);
        if candidate_paths.contains(&tgt_abs) {
          hits.insert(tgt_abs);
        }
      }
    };
    if has_inc {
      for d in find_js_include_divs(&txt, true)? {
        if let Some(u) = seeker::get_tag_attr_from_tag(&d.open_tag, "url") {
          check(&u, &mut hits);
        }
      }
    }
    if has_link {
      for caps in Regex::new(r"\]\(([^)\s]+)\)").unwrap().captures_iter(&txt) {
        check(caps.get(1).unwrap().as_str(), &mut hits);
      }
    }
    Ok(hits)
  }
  let mut retained: HashSet<String> = HashSet::new();
  for fp in &all_files {
    if candidate_paths.contains(fp) {
      continue;
    }
    retained.extend(refs_in_file(fp, &tokens, candidate_paths, in_memory_texts, hugo_base_dir)?);
  }
  let mut checked: HashSet<String> = HashSet::new();
  loop {
    let batch: Vec<String> = retained.difference(&checked).cloned().collect();
    if batch.is_empty() {
      break;
    }
    for fp in batch {
      checked.insert(fp.clone());
      retained.extend(refs_in_file(&fp, &tokens, candidate_paths, in_memory_texts, hugo_base_dir)?);
    }
  }
  Ok(retained)
}

#[derive(Debug, Clone, Default)]
pub struct DeincludeReport {
  pub updated_files: HashSet<String>,
  pub deleted_files: HashSet<String>,
  pub retained_referenced_files: HashSet<String>,
}

/// Port of `deinclude` (directory driver).
#[allow(clippy::too_many_arguments)]
pub fn deinclude(
  dir_path: &str,
  url_filter: Option<&UrlFilter<'_>>,
  file_name_filter: Option<&dyn Fn(&Path) -> bool>,
  file_pattern: &str,
  prefill: bool,
  title: &DeincludeTitle<'_>,
  preserve_open_state: bool,
  delete_included_files: bool,
  reference_check_roots: Option<&[String]>,
  require_balanced_tags: bool,
  hugo_base_dir: &str,
  dry_run: bool,
) -> Result<DeincludeReport> {
  let md_files = crate::library::get_md_files_from_path(dir_path, file_pattern, file_name_filter)?;
  let mut report = DeincludeReport::default();
  let mut in_memory_texts: HashMap<String, String> = HashMap::new();
  let mut candidate_deletes: HashSet<String> = HashSet::new();
  for md_file in &md_files {
    let fp = abspath_of(&md_file.file_path);
    let orig = std::fs::read_to_string(&fp)?;
    if !orig.contains("js_include") {
      continue;
    }
    let (updated, deincluded_paths) = deinclude_content(
      &orig,
      &fp,
      url_filter,
      prefill,
      title,
      preserve_open_state,
      hugo_base_dir,
      true,
    )?;
    if updated == orig {
      continue;
    }
    if require_balanced_tags
      && seeker::has_balanced_tags(&orig, false, true)
      && !seeker::has_balanced_tags(&updated, false, true)
    {
      continue;
    }
    in_memory_texts.insert(fp.clone(), updated.clone());
    report.updated_files.insert(fp.clone());
    candidate_deletes.extend(deincluded_paths);
    if !dry_run {
      std::fs::write(&fp, &updated)?;
    }
  }
  if delete_included_files && !candidate_deletes.is_empty() {
    if let Some(roots) = reference_check_roots {
      report.retained_referenced_files =
        find_referenced_paths(&candidate_deletes, roots, &in_memory_texts, hugo_base_dir)?;
    }
    let mut to_delete: Vec<String> = candidate_deletes
      .difference(&report.retained_referenced_files)
      .cloned()
      .filter(|p| Path::new(p).is_file())
      .collect();
    to_delete.sort();
    for p in to_delete {
      report.deleted_files.insert(p.clone());
      if !dry_run {
        std::fs::remove_file(&p)?;
      }
    }
  }
  Ok(report)
}
