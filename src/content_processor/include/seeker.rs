//! Port of `md_curation.content_processor.include.seeker`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::charmap::CharMap;
use crate::content_processor::details::common;
use crate::error::Result;

fn div_tag_re() -> Regex {
  Regex::new(r"(?i)<div\b[^>]*>|</div>").unwrap()
}

/// The `_OPEN_DIV_RE` pattern (`<div\b[^>]*>`, DOTALL+case-insensitive).
pub fn open_div_re_public() -> Regex {
  Regex::new(r"(?is)<div\b[^>]*>").unwrap()
}
fn open_div_re() -> Regex {
  Regex::new(r"(?is)<div\b[^>]*>").unwrap()
}
fn tag_balance_re() -> Regex {
  Regex::new(r"(?is)<(/?)(details|div)\b[^>]*>").unwrap()
}
fn external_url_re() -> Regex {
  Regex::new(r"(?i)^(?:https?:|mailto:|javascript:|#)").unwrap()
}
fn open_tag_attr_re() -> Regex {
  Regex::new(r#"([A-Za-z_:][A-Za-z0-9_.:-]*)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+)))?"#).unwrap()
}
fn fenced_code_re() -> FancyRegex {
  FancyRegex::new(r"(?ms)^[ \t]*(?P<fence>\x60{3,}|~{3,})[^\n]*\r?\n.*?(?:^[ \t]*(?P=fence)(?:\x60|~)*[ \t]*(?:\r?\n|\z)|\z)").unwrap()
}
fn inline_code_re() -> FancyRegex {
  FancyRegex::new(r"(?s)(?P<ticks>\x60+)(?![\x60])(?:(?!\r?\n[ \t]*\r?\n).)*?(?<![\x60])(?P=ticks)(?![\x60])").unwrap()
}
fn html_code_re() -> FancyRegex {
  FancyRegex::new(r"(?is)<(pre|code)\b[^>]*>.*?</\1>").unwrap()
}

/// Code spans (fenced, inline, HTML) in BYTE offsets (internal).
fn get_code_spans_bytes(content: &str) -> Vec<(usize, usize)> {
  if content.is_empty() || (!content.contains('`') && !content.contains('~') && !content.contains('<')) {
    return Vec::new();
  }
  let mut spans: Vec<(usize, usize)> = Vec::new();
  if content.contains('`') || content.contains('~') {
    let re = fenced_code_re();
    let mut pos = 0usize;
    while pos < content.len() {
      match re.find_from_pos(content, pos) {
        Ok(Some(m)) => {
          spans.push((m.start(), m.end()));
          pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
        }
        _ => break,
      }
    }
  }
  if content.contains('<') {
    let re = html_code_re();
    let mut pos = 0usize;
    while pos < content.len() {
      match re.find_from_pos(content, pos) {
        Ok(Some(m)) => {
          spans.push((m.start(), m.end()));
          pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
        }
        _ => break,
      }
    }
  }
  if content.contains('`') {
    let re = inline_code_re();
    let mut pos = 0usize;
    while pos < content.len() {
      match re.find_from_pos(content, pos) {
        Ok(Some(m)) => {
          spans.push((m.start(), m.end()));
          pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
        }
        _ => break,
      }
    }
  }
  if spans.is_empty() {
    return Vec::new();
  }
  spans.sort();
  let mut merged: Vec<(usize, usize)> = vec![spans[0]];
  for (s, e) in spans.into_iter().skip(1) {
    let last = merged.last_mut().unwrap();
    if s <= last.1 {
      last.1 = last.1.max(e);
    } else {
      merged.push((s, e));
    }
  }
  merged
}

/// Code spans in char offsets (Python-compatible).
pub fn get_code_spans(content: &str) -> Vec<(usize, usize)> {
  let map = CharMap::new(content);
  get_code_spans_bytes(content)
    .into_iter()
    .map(|(s, e)| (map.char_index(s), map.char_index(e)))
    .collect()
}

pub type Attrs = Vec<(String, Option<String>, String)>;

/// Parse attributes of an opening tag preserving case and quotes.
pub fn parse_open_tag_attrs(open_tag: &str) -> Attrs {
  let mut inner = open_tag.trim().to_string();
  if inner.starts_with('<') {
    if let Some(m) = Regex::new(r"^<\s*\w+\b").unwrap().find(&inner) {
      inner = inner[m.end()..].to_string();
    }
  }
  if inner.ends_with('>') {
    inner.pop();
    inner = inner.trim_end_matches('/').to_string();
  }
  inner = inner.trim().to_string();
  let mut attrs = Vec::new();
  for caps in open_tag_attr_re().captures_iter(&inner) {
    let key = caps.get(1).unwrap().as_str().to_string();
    if let Some(v) = caps.get(2) {
      attrs.push((key, Some(v.as_str().to_string()), "\"".to_string()));
    } else if let Some(v) = caps.get(3) {
      attrs.push((key, Some(v.as_str().to_string()), "'".to_string()));
    } else if let Some(v) = caps.get(4) {
      attrs.push((key, Some(v.as_str().to_string()), String::new()));
    } else {
      attrs.push((key, None, String::new()));
    }
  }
  attrs
}

fn pick_attr_quote(value: &str, preferred: &str) -> String {
  let q = if preferred.is_empty() { "\"" } else { preferred };
  if value.contains(q) {
    let alt = if q == "\"" { "'" } else { "\"" };
    if !value.contains(alt) {
      return alt.to_string();
    }
  }
  q.to_string()
}

/// Serialise parsed attributes into an opening `<div ...>` tag.
pub fn format_open_tag(attrs: &Attrs) -> String {
  let mut parts: Vec<String> = vec!["<div".to_string()];
  for (key, val, quote) in attrs {
    match val {
      None => parts.push(key.clone()),
      Some(v) => {
        let q = if quote.is_empty() { pick_attr_quote(v, "\"") } else { quote.clone() };
        parts.push(format!("{key}={q}{v}{q}"));
      }
    }
  }
  format!("{}>", parts.join(" "))
}

pub fn get_tag_attr(attrs: &Attrs, name: &str) -> Option<String> {
  let lname = name.to_lowercase();
  for (key, val, _) in attrs {
    if key.to_lowercase() == lname {
      return val.clone();
    }
  }
  None
}

/// String-input variant of `get_tag_attr` (parses the tag first).
pub fn get_tag_attr_from_tag(open_tag: &str, name: &str) -> Option<String> {
  get_tag_attr(&parse_open_tag_attrs(open_tag), name)
}

/// Set/delete an attribute in parsed tuples (see Python for the exact rules).
pub fn set_tag_attr(attrs: &Attrs, name: &str, value: Option<&str>) -> Attrs {
  let lname = name.to_lowercase();
  let mut found = false;
  let mut out: Attrs = Vec::new();
  for (key, val, quote) in attrs {
    if key.to_lowercase() == lname {
      found = true;
      if let Some(v) = value {
        let new_key = if ["title", "includetitle", "class"].contains(&key.to_lowercase().as_str()) {
          name.to_string()
        } else {
          key.clone()
        };
        out.push((new_key, Some(v.to_string()), pick_attr_quote(v, quote)));
      }
    } else {
      out.push((key.clone(), val.clone(), quote.clone()));
    }
  }
  if found || value.is_none() {
    return out;
  }
  let value = value.unwrap();
  let attr_quote = pick_attr_quote(value, "\"");
  let mut ordered: Attrs = Vec::new();
  let mut inserted = false;
  for item in out {
    if !inserted && (item.0.to_lowercase() == "unfilled" || item.0.to_lowercase() == "url") {
      ordered.push((name.to_string(), Some(value.to_string()), attr_quote.clone()));
      inserted = true;
    }
    ordered.push(item);
  }
  if !inserted {
    ordered.push((name.to_string(), Some(value.to_string()), attr_quote));
  }
  ordered
}

/// Add/remove the `collapsed` class token.
pub fn set_collapsed_class(attrs: &Attrs, collapsed: bool) -> Attrs {
  let cls_val = get_tag_attr(attrs, "class").unwrap_or_else(|| "js_include".to_string());
  let mut tokens: Vec<&str> = cls_val.split_whitespace().collect();
  if collapsed {
    if !tokens.contains(&"collapsed") {
      tokens.push("collapsed");
    }
  } else {
    tokens.retain(|t| *t != "collapsed");
  }
  set_tag_attr(attrs, "class", Some(&tokens.join(" ")))
}

/// Lowercase-keyed attribute dict (valueless flags map to "").
pub fn attrs_to_dict(open_tag: &str) -> Vec<(String, String)> {
  parse_open_tag_attrs(open_tag)
    .into_iter()
    .map(|(k, v, _)| (k.to_lowercase(), v.unwrap_or_default()))
    .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct JsIncludeBlock {
  pub start: usize,
  pub open_end: usize,
  pub close_start: usize,
  pub end: usize,
  pub open_tag: String,
  pub raw: String,
  pub body_raw: String,
  pub url: String,
  pub title: Option<String>,
  pub h1_level: Option<String>,
  pub collapsed: bool,
  pub depth: usize,
  pub has_nested_includes: bool,
}

impl JsIncludeBlock {
  pub fn body_start(&self) -> usize {
    self.open_end
  }
  pub fn body_end(&self) -> usize {
    self.close_start
  }
  pub fn body(&self) -> String {
    self.body_raw.trim().to_string()
  }
  pub fn attrs_dict(&self) -> Vec<(String, String)> {
    attrs_to_dict(&self.open_tag)
  }
  pub fn get_attr(&self, name: &str, default: Option<&str>) -> Option<String> {
    get_tag_attr_from_tag(&self.open_tag, name).or_else(|| default.map(|s| s.to_string()))
  }
}

/// Extract the url attribute from an open tag string.
pub fn extract_include_url_from_tag(open_tag: &str) -> Option<String> {
  get_tag_attr_from_tag(open_tag, "url").filter(|s| !s.is_empty())
}

struct Frame {
  start: usize,
  open_end: usize,
  open_tok: String,
  is_js: bool,
  my_js_depth: usize,
  has_nested: bool,
}

/// Parse balanced js_include blocks (char offsets).
pub fn parse_js_includes(
  content: &str,
  recursive: bool,
  url_pattern: Option<&str>,
  title_pattern: Option<&str>,
  require_url: bool,
  skip_fenced_code: bool,
) -> Result<Vec<JsIncludeBlock>> {
  if content.is_empty() || !content.to_lowercase().contains("js_include") {
    return Ok(Vec::new());
  }
  let url_rx = match url_pattern {
    Some(p) => Some(FancyRegex::new(p)?),
    None => None,
  };
  let title_rx = match title_pattern {
    Some(p) => Some(FancyRegex::new(p)?),
    None => None,
  };
  let code_spans_b: Vec<(usize, usize)> = if skip_fenced_code {
    get_code_spans_bytes(content)
  } else {
    Vec::new()
  };
  let map = CharMap::new(content);
  let mut code_idx = 0usize;
  let mut stack: Vec<Frame> = Vec::new();
  let mut js_depth = 0usize;
  let mut blocks: Vec<JsIncludeBlock> = Vec::new();
  for m in div_tag_re().find_iter(content) {
    let pos = m.start();
    while code_idx < code_spans_b.len() && code_spans_b[code_idx].1 <= pos {
      code_idx += 1;
    }
    if code_idx < code_spans_b.len() && code_spans_b[code_idx].0 <= pos && pos < code_spans_b[code_idx].1 {
      continue;
    }
    let tok = m.as_str();
    if !tok.to_lowercase().starts_with("</") {
      let is_js = common::is_js_include_open_tag(tok);
      let my_js_depth = js_depth;
      if is_js {
        if js_depth > 0 {
          for frame in stack.iter_mut().rev() {
            if frame.is_js {
              frame.has_nested = true;
              break;
            }
          }
        }
        js_depth += 1;
      }
      stack.push(Frame {
        start: m.start(),
        open_end: m.end(),
        open_tok: tok.to_string(),
        is_js,
        my_js_depth,
        has_nested: false,
      });
    } else if let Some(frame) = stack.pop() {
      if frame.is_js {
        js_depth -= 1;
        if !recursive && frame.my_js_depth > 0 {
          continue;
        }
        let parsed_attrs = parse_open_tag_attrs(&frame.open_tok);
        let url = get_tag_attr(&parsed_attrs, "url").unwrap_or_default();
        if require_url && url.is_empty() {
          continue;
        }
        if let Some(rx) = &url_rx {
          if rx.find(&url).ok().flatten().is_none() {
            continue;
          }
        }
        let title = get_tag_attr(&parsed_attrs, "title");
        if let Some(rx) = &title_rx {
          if rx.find(title.as_deref().unwrap_or("")).ok().flatten().is_none() {
            continue;
          }
        }
        let cls_tokens: Vec<String> = get_tag_attr(&parsed_attrs, "class")
          .map(|c| c.split_whitespace().map(|s| s.to_string()).collect())
          .unwrap_or_default();
        blocks.push(JsIncludeBlock {
          start: map.char_index(frame.start),
          open_end: map.char_index(frame.open_end),
          close_start: map.char_index(m.start()),
          end: map.char_index(m.end()),
          open_tag: frame.open_tok.clone(),
          raw: content[frame.start..m.end()].to_string(),
          body_raw: content[frame.open_end..m.start()].to_string(),
          url,
          title,
          h1_level: get_tag_attr(&parsed_attrs, "newlevelforh1"),
          collapsed: cls_tokens.iter().any(|t| t == "collapsed"),
          depth: frame.my_js_depth,
          has_nested_includes: frame.has_nested,
        });
      }
    }
  }
  blocks.sort_by_key(|b| b.start);
  Ok(blocks)
}

/// Balanced js_include spans (char offsets).
pub fn get_js_include_spans(
  content: &str,
  recursive: bool,
  url_pattern: Option<&str>,
  title_pattern: Option<&str>,
  skip_fenced_code: bool,
) -> Result<Vec<(usize, usize)>> {
  Ok(parse_js_includes(content, recursive, url_pattern, title_pattern, false, skip_fenced_code)?
    .into_iter()
    .map(|b| (b.start, b.end))
    .collect())
}

/// Innermost block enclosing char position `pos`.
pub fn innermost_js_include<'a>(pos: usize, includes: &'a [JsIncludeBlock]) -> Option<&'a JsIncludeBlock> {
  let mut best: Option<&JsIncludeBlock> = None;
  for blk in includes {
    if blk.start <= pos && pos < blk.end {
      let replace = match best {
        None => true,
        Some(b) => blk.depth > b.depth || (blk.depth == b.depth && blk.start > b.start),
      };
      if replace {
        best = Some(blk);
      }
    }
  }
  best
}

#[derive(Debug, Clone, PartialEq)]
pub struct BrokenInclude {
  pub file_path: String,
  pub line_number: usize,
  pub url: String,
  pub reason: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TagBalanceIssue {
  pub file_path: String,
  pub details_delta: i64,
  pub div_delta: i64,
  pub underflow: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IncludeAuditReport {
  pub broken_includes: Vec<BrokenInclude>,
  pub unbalanced_files: Vec<TagBalanceIssue>,
  pub scanned_files: usize,
}

fn strip_url_query_fragment(url: &str) -> String {
  url.split('#').next().unwrap_or("").split('?').next().unwrap_or("").to_string()
}

fn is_ignored_include_url(url: &str) -> bool {
  url.is_empty() || external_url_re().is_match(url.trim())
}

/// Lexical posixpath.normpath.
pub fn normpath(p: &str) -> String {
  let absolute = p.starts_with('/');
  let mut out: Vec<&str> = Vec::new();
  for seg in p.split('/') {
    match seg {
      "" | "." => {}
      ".." => {
        if !out.is_empty() && out[out.len() - 1] != ".." {
          out.pop();
        } else if !absolute {
          out.push("..");
        }
      }
      other => out.push(other),
    }
  }
  let joined = out.join("/");
  if absolute {
    format!("/{joined}")
  } else if joined.is_empty() {
    ".".to_string()
  } else {
    joined
  }
}

fn urljoin_path(base: &str, rel: &str) -> String {
  if rel.starts_with('/') {
    return normpath(rel);
  }
  let base_dir = if base.ends_with('/') {
    base.to_string()
  } else {
    match base.rfind('/') {
      Some(i) => base[..=i].to_string(),
      None => String::new(),
    }
  };
  normpath(&format!("{base_dir}{rel}"))
}

fn path_str(p: &Path) -> String {
  p.to_string_lossy().into_owned()
}

/// Resolve a local Hugo include url to an existing file path.
pub fn file_path_from_url(
  url: &str,
  hugo_base_dir: &str,
  current_file_path: Option<&str>,
) -> Option<String> {
  if is_ignored_include_url(url) {
    return None;
  }
  let clean_url = strip_url_query_fragment(url);
  let mut file_path: Option<String> = None;
  if clean_url.starts_with('/') {
    let trimmed = clean_url.trim_start_matches('/');
    let mut parts = trimmed.splitn(2, '/');
    let site = parts.next().unwrap_or("");
    let raw_rel = match parts.next() {
      Some(r) if !r.trim_matches('/').is_empty() => r.trim_end_matches('/'),
      _ => return None,
    };
    if site.is_empty() {
      return None;
    }
    let rel = normpath(raw_rel);
    if rel == "." || rel.is_empty() || rel.starts_with("..") {
      return None;
    }
    if clean_url.ends_with(".md") {
      file_path = Some(path_str(&Path::new(hugo_base_dir).join(site).join("static").join(&rel)));
    } else {
      let cand = path_str(&Path::new(hugo_base_dir).join(site).join("content").join(format!("{rel}.md")));
      if Path::new(&cand).is_file() {
        file_path = Some(cand);
      } else {
        file_path = Some(path_str(
          &Path::new(hugo_base_dir).join(site).join("content").join(&rel).join("_index.md"),
        ));
      }
    }
  } else {
    let current = current_file_path?;
    let basename = Path::new(current).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let from_containing = basename == "_index.md" || (current.contains("/static/") && current.ends_with(".md"));
    let joined = if from_containing {
      urljoin_path(current, &clean_url)
    } else {
      urljoin_path(&format!("{current}/"), &clean_url)
    };
    let mut fp = joined;
    if fp.ends_with(".md") {
      if fp.contains("/content/") {
        fp = fp.replace("/content/", "/static/");
      }
    } else {
      // (?<=[^/])/*(?=$) -> ".md" : strip trailing slashes (when preceded
      // by a non-slash) and append .md
      let trimmed = fp.trim_end_matches('/');
      if trimmed.len() < fp.len() && !trimmed.is_empty() {
        fp = format!("{trimmed}.md");
      } else if trimmed == fp {
        fp = format!("{fp}.md");
      }
    }
    file_path = Some(fp);
  }
  let file_path = file_path?;
  let normalized = normpath(&Regex::new(r"//+").unwrap().replace_all(&file_path, "/"));
  if !Path::new(&normalized).is_file() && normalized.contains("/content/") {
    if Path::new(&normalized).is_dir() {
      let idx_cand = format!("{normalized}/_index.md");
      if Path::new(&idx_cand).is_file() {
        return Some(idx_cand);
      }
    } else if normalized.ends_with(".md")
      && Path::new(current_file_path.unwrap_or(""))
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        != Some("_index.md".to_string())
    {
      let idx_cand = Regex::new(r"\.md$").unwrap().replace_all(&normalized, "/_index.md").into_owned();
      if Path::new(&idx_cand).is_file() {
        return Some(idx_cand);
      }
    }
  }
  if Path::new(&normalized).is_file() {
    Some(normalized)
  } else {
    None
  }
}

/// Strict Hugo resolution.
pub fn resolve_hugo_include_file_path(
  url: &str,
  hugo_base_dir: &str,
  current_file_path: Option<&str>,
) -> Option<String> {
  file_path_from_url(url, hugo_base_dir, current_file_path)
    .filter(|p| Path::new(p).is_file())
}

/// Permissive resolution with .md/non-.md cross-tree fallback.
pub fn resolve_include_file_path(
  url: &str,
  hugo_base_dir: &str,
  current_file_path: Option<&str>,
) -> Option<String> {
  if let Some(p) = resolve_hugo_include_file_path(url, hugo_base_dir, current_file_path) {
    return Some(p);
  }
  let clean_url = strip_url_query_fragment(url);
  let no_trailing = clean_url.trim_end_matches('/');
  let third = if clean_url.ends_with(".md") {
    clean_url[..clean_url.len() - 3].to_string()
  } else if clean_url.ends_with(".md/") {
    clean_url[..clean_url.len() - 1].to_string()
  } else {
    format!("{no_trailing}.md")
  };
  for cand in [clean_url.clone(), format!("{no_trailing}/_index.md"), third] {
    let alt_url = cand
      .replace("/content/", "/")
      .replace("/static/", "/")
      .replace("//", "/");
    if let Some(p2) = file_path_from_url(&alt_url, hugo_base_dir, current_file_path) {
      if Path::new(&p2).is_file() {
        return Some(p2);
      }
    }
  }
  None
}

/// Machine-readable failure reason, or None if strictly resolvable/ignored.
pub fn diagnose_include_url(
  url: &str,
  hugo_base_dir: &str,
  current_file_path: Option<&str>,
) -> Option<String> {
  if is_ignored_include_url(url) {
    return None;
  }
  if resolve_hugo_include_file_path(url, hugo_base_dir, current_file_path).is_some() {
    return None;
  }
  let clean_url = strip_url_query_fragment(url);
  if let Some(permissive) = resolve_include_file_path(url, hugo_base_dir, current_file_path) {
    if clean_url.ends_with(".md") && permissive.contains("/content/") {
      return Some("dot_md_points_to_content".to_string());
    }
    if !clean_url.ends_with(".md") && permissive.contains("/static/") {
      return Some("non_md_points_to_static".to_string());
    }
    if clean_url.contains("/content/") || clean_url.contains("/static/") {
      return Some("redundant_content_or_static_prefix".to_string());
    }
  }
  Some("missing_target".to_string())
}

/// Tag-balance issue for details/div tags, or None when balanced.
pub fn check_tag_balance(
  content: &str,
  file_path: &str,
  skip_fenced_code: bool,
) -> Option<TagBalanceIssue> {
  let (mut det, mut div) = (0i64, 0i64);
  let mut underflow = false;
  let code_spans_b: Vec<(usize, usize)> = if skip_fenced_code {
    get_code_spans_bytes(content)
  } else {
    Vec::new()
  };
  let mut code_idx = 0usize;
  for caps in tag_balance_re().captures_iter(content) {
    let m = caps.get(0).unwrap();
    let pos = m.start();
    while code_idx < code_spans_b.len() && code_spans_b[code_idx].1 <= pos {
      code_idx += 1;
    }
    if code_idx < code_spans_b.len() && code_spans_b[code_idx].0 <= pos && pos < code_spans_b[code_idx].1 {
      continue;
    }
    let is_close = caps.get(1).unwrap().as_str() == "/";
    if caps.get(2).unwrap().as_str().to_lowercase() == "details" {
      det += if is_close { -1 } else { 1 };
      if det < 0 {
        underflow = true;
      }
    } else {
      div += if is_close { -1 } else { 1 };
      if div < 0 {
        underflow = true;
      }
    }
  }
  if underflow || det != 0 || div != 0 {
    Some(TagBalanceIssue {
      file_path: file_path.to_string(),
      details_delta: det,
      div_delta: div,
      underflow,
    })
  } else {
    None
  }
}

/// True iff every div nests cleanly without underflow.
pub fn has_balanced_divs(content: &str, skip_fenced_code: bool) -> bool {
  let mut depth = 0i64;
  let code_spans_b: Vec<(usize, usize)> = if skip_fenced_code {
    get_code_spans_bytes(content)
  } else {
    Vec::new()
  };
  let mut code_idx = 0usize;
  for m in div_tag_re().find_iter(content) {
    let pos = m.start();
    while code_idx < code_spans_b.len() && code_spans_b[code_idx].1 <= pos {
      code_idx += 1;
    }
    if code_idx < code_spans_b.len() && code_spans_b[code_idx].0 <= pos && pos < code_spans_b[code_idx].1 {
      continue;
    }
    if m.as_str().to_lowercase().starts_with("</") {
      depth -= 1;
      if depth < 0 {
        return false;
      }
    } else {
      depth += 1;
    }
  }
  depth == 0
}

/// True iff details+div tags balance cleanly.
pub fn has_balanced_tags(content: &str, skip_js_includes: bool, skip_fenced_code: bool) -> bool {
  if !skip_js_includes {
    return check_tag_balance(content, "", skip_fenced_code).is_none();
  }
  has_balanced_divs(content, skip_fenced_code) && common::has_balanced_details(content, true)
}

/// Broken includes inside one file's content.
pub fn audit_includes_in_content(
  content: &str,
  container_file_path: &str,
  hugo_base_dir: &str,
  url_prefix: Option<&str>,
  strict: bool,
) -> Vec<BrokenInclude> {
  if !content.contains("js_include") {
    return Vec::new();
  }
  let mut broken = Vec::new();
  for m in open_div_re().find_iter(content) {
    let tok = m.as_str();
    if !common::is_js_include_open_tag(tok) {
      continue;
    }
    let Some(url) = extract_include_url_from_tag(tok) else { continue };
    if is_ignored_include_url(&url) {
      continue;
    }
    if let Some(prefix) = url_prefix {
      if !url.starts_with(prefix) {
        continue;
      }
    }
    let resolved = if strict {
      resolve_hugo_include_file_path(&url, hugo_base_dir, Some(container_file_path))
    } else {
      resolve_include_file_path(&url, hugo_base_dir, Some(container_file_path))
    };
    if resolved.is_none() {
      let line_no = content[..m.start()].matches('\n').count() + 1;
      let reason = diagnose_include_url(&url, hugo_base_dir, Some(container_file_path))
        .unwrap_or_else(|| "missing_target".to_string());
      broken.push(BrokenInclude {
        file_path: container_file_path.to_string(),
        line_number: line_no,
        url,
        reason,
      });
    }
  }
  broken
}

fn abspath(p: &str) -> String {
  if p.starts_with('/') {
    normpath(p)
  } else {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    normpath(&format!("{}/{p}", cwd.to_string_lossy()))
  }
}

/// Port of seeker's `_iter_markdown_files` (public wrapper).
pub fn iter_markdown_files_pub(
  dir_paths: &[String],
  exclude_dir_names: &HashSet<String>,
  exclude_dir_prefixes: &[&str],
) -> Vec<String> {
  let prefixes: Vec<String> = exclude_dir_prefixes.iter().map(|s| s.to_string()).collect();
  iter_markdown_files(dir_paths, exclude_dir_names, &prefixes)
}

fn iter_markdown_files(
  dir_paths: &[String],
  exclude_dir_names: &HashSet<String>,
  exclude_dir_prefixes: &[String],
) -> Vec<String> {
  let mut seen: HashSet<String> = HashSet::new();
  let mut out: Vec<String> = Vec::new();
  for root in dir_paths {
    let root_path = Path::new(root);
    if root_path.is_file() {
      let ap = abspath(root);
      if seen.insert(ap.clone()) {
        out.push(ap);
      }
      continue;
    }
    if !root_path.exists() {
      continue;
    }
    fn visit(
      dir: &Path,
      exclude_names: &HashSet<String>,
      exclude_prefixes: &[String],
      seen: &mut HashSet<String>,
      out: &mut Vec<String>,
    ) {
      let Ok(entries) = std::fs::read_dir(dir) else { return };
      let mut entries: Vec<_> = entries.flatten().collect();
      entries.sort_by_key(|e| e.file_name());
      let mut subdirs: Vec<PathBuf> = Vec::new();
      for entry in entries {
        let path = entry.path();
        if path.is_dir() {
          let name = entry.file_name().to_string_lossy().into_owned();
          if !exclude_names.contains(&name)
            && !exclude_prefixes.iter().any(|p| name.starts_with(p.as_str()))
          {
            subdirs.push(path);
          }
        } else if path.extension().map(|e| e == "md").unwrap_or(false) {
          let ap = abspath(&path.to_string_lossy());
          if !seen.contains(&ap) && path.is_file() {
            seen.insert(ap.clone());
            out.push(ap);
          }
        }
      }
      for sub in subdirs {
        visit(&sub, exclude_names, exclude_prefixes, seen, out);
      }
    }
    visit(root_path, exclude_dir_names, exclude_dir_prefixes, &mut seen, &mut out);
  }
  out
}

/// Audit js_include URLs and tag balance across dir_paths.
pub fn audit_includes(
  dir_paths: &[String],
  hugo_base_dir: &str,
  url_prefix: Option<&str>,
  strict: bool,
  check_tags: bool,
  exclude_dir_names: &[&str],
  exclude_dir_prefixes: &[&str],
) -> Result<IncludeAuditReport> {
  let exclude_names: HashSet<String> = exclude_dir_names.iter().map(|s| s.to_string()).collect();
  let exclude_prefixes: Vec<String> = exclude_dir_prefixes.iter().map(|s| s.to_string()).collect();
  let mut broken: Vec<BrokenInclude> = Vec::new();
  let mut unbalanced: Vec<TagBalanceIssue> = Vec::new();
  let mut scanned = 0usize;
  for fp in iter_markdown_files(dir_paths, &exclude_names, &exclude_prefixes) {
    scanned += 1;
    let text = match std::fs::read_to_string(&fp) {
      Ok(t) => t,
      Err(e) if e.kind() == std::io::ErrorKind::InvalidData => continue,
      Err(e) => return Err(e.into()),
    };
    broken.extend(audit_includes_in_content(&text, &fp, hugo_base_dir, url_prefix, strict));
    if check_tags {
      if let Some(issue) = check_tag_balance(&text, &fp, true) {
        unbalanced.push(issue);
      }
    }
  }
  Ok(IncludeAuditReport {
    broken_includes: broken,
    unbalanced_files: unbalanced,
    scanned_files: scanned,
  })
}
