//! Port of `md_curation.content_processor.include.heading_fixer`.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::content_processor::include::seeker::{self, JsIncludeBlock};
use crate::content_processor::include::transformer::{self, UrlFilter};
use crate::content_processor::section_helper::{self, HeadingMatch};
use crate::error::Result;

#[derive(Debug, Clone, PartialEq)]
pub struct IncludeHeadingIssue {
  pub file_path: String,
  pub line_number: usize,
  pub url: String,
  pub enclosing_heading_level: usize,
  pub current_new_level: Option<String>,
  pub suggested_new_level: String,
  pub reason: String,
  pub has_title_heading: bool,
  pub target_min_heading_level: Option<usize>,
  pub target_max_heading_level: Option<usize>,
  pub target_heading_count: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IncludeHeadingChange {
  pub file_path: String,
  pub line_number: usize,
  pub url: String,
  pub old_new_level: Option<String>,
  pub new_new_level: String,
  pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct IncludeHeadingFixReport {
  pub scanned_files: usize,
  pub changed_files: Vec<String>,
  pub changes: Vec<IncludeHeadingChange>,
  pub propagated_files: Vec<String>,
  pub issues: Vec<IncludeHeadingIssue>,
}

#[derive(Debug, Clone)]
pub struct HeadingFixOptions {
  pub fix_deep: bool,
  pub fix_shallow_titles: bool,
  pub fix_top_h1_mirrors: bool,
  pub sync_prefill: bool,
}

impl Default for HeadingFixOptions {
  fn default() -> Self {
    Self {
      fix_deep: true,
      fix_shallow_titles: true,
      fix_top_h1_mirrors: false,
      sync_prefill: true,
    }
  }
}

#[derive(Default)]
pub struct HeadingCaches {
  pub resolve_cache: HashMap<(String, String), Option<String>>,
  pub text_cache: HashMap<String, String>,
  pub heading_cache: HashMap<(String, String, String, String), Vec<HeadingMatch>>,
}

fn intra_sukta_path_re() -> FancyRegex {
  FancyRegex::new(r"(?i)(?:/vedAH_Rk/|/saMhitA/|sUkta|anuvAk|/sUtra-pAThaH/vishvAsa-prastutiH/|/brAhmaNam/(?!.*paniShat)|/AraNyakam/(?!.*paniShat))").unwrap()
}

fn structural_chapter_path_re() -> Regex {
  Regex::new(r"(?i)(?:paniShat|viShaya-vibhAgaH|/karmANi/|/angAni/|dharma-sUtram|paddhatiH|paravastu-sAma/devaH)").unwrap()
}

/// True iff the include attributes cause Hugo JS to render an `<hN>` title.
pub fn include_emits_heading_title(attrs: &seeker::Attrs) -> bool {
  let inc_title = seeker::get_tag_attr(attrs, "includetitle");
  let title_attr = seeker::get_tag_attr(attrs, "title");
  let add_title = match &inc_title {
    Some(v) if !v.trim().is_empty() => Some(v.clone()),
    _ => title_attr,
  };
  let Some(add_title) = add_title else { return false };
  if add_title.trim().is_empty() {
    return false;
  }
  !matches!(add_title.trim().to_lowercase().as_str(), "false" | "plain")
}

pub fn default_b_bracket_predicate(
  url: &str,
  target_fp: Option<&str>,
  target_headings: &[HeadingMatch],
  attrs: &seeker::Attrs,
  _enc_lvl: usize,
) -> bool {
  if target_headings.is_empty() || include_emits_heading_title(attrs) {
    return false;
  }
  let probe = format!("{} {}", url, target_fp.unwrap_or(""));
  if structural_chapter_path_re().is_match(&probe) {
    return false;
  }
  intra_sukta_path_re().is_match(&probe).unwrap_or(false)
}

pub type BracketPredicate<'a> =
  &'a dyn Fn(&str, Option<&str>, &[HeadingMatch], &seeker::Attrs, usize) -> bool;

fn resolve_target_cached(
  clean_url: &str,
  current_file_path: &str,
  hugo_base_dir: &str,
  caches: &mut HeadingCaches,
) -> Option<String> {
  let base_dir = if clean_url.starts_with('/') {
    String::new()
  } else {
    Path::new(current_file_path)
      .parent()
      .map(|p| {
        let abs = if p.is_absolute() {
          p.to_path_buf()
        } else {
          std::env::current_dir().unwrap_or_default().join(p)
        };
        seeker::normpath(&abs.to_string_lossy())
      })
      .unwrap_or_default()
  };
  let key = (clean_url.to_string(), base_dir);
  if let Some(cached) = caches.resolve_cache.get(&key) {
    return cached.clone();
  }
  let fp = seeker::resolve_include_file_path(clean_url, hugo_base_dir, Some(current_file_path))
    .filter(|p| Path::new(p).is_file());
  caches.resolve_cache.insert(key, fp.clone());
  fp
}

fn get_filtered_target_headings(
  target_fp: Option<&str>,
  attrs: &seeker::Attrs,
  caches: &mut HeadingCaches,
) -> Result<Vec<HeadingMatch>> {
  let Some(target_fp) = target_fp else { return Ok(Vec::new()) };
  let dp = seeker::get_tag_attr(attrs, "detailspattern").unwrap_or_default();
  let dcp = seeker::get_tag_attr(attrs, "detailcontentpattern").unwrap_or_default();
  let raw_inherited = seeker::get_tag_attr(attrs, "data-inherited-filters").unwrap_or_default();
  let cache_key = (
    target_fp.to_string(),
    dp.clone(),
    dcp.clone(),
    raw_inherited.clone(),
  );
  if let Some(cached) = caches.heading_cache.get(&cache_key) {
    return Ok(cached.clone());
  }
  if !caches.text_cache.contains_key(target_fp) {
    let text = std::fs::read(target_fp)
      .map(|b| String::from_utf8_lossy(&b).into_owned())
      .unwrap_or_default();
    caches.text_cache.insert(target_fp.to_string(), text);
  }
  let mut filtered = caches.text_cache.get(target_fp).unwrap().clone();
  let trivial = |a: &str, b: &str| {
    (a.trim().is_empty() || a.trim() == ".*") && (b.trim().is_empty() || b.trim() == ".*")
  };
  if !trivial(&dp, &dcp) {
    if filtered.contains("<details") || filtered.contains("js_include") {
      filtered = transformer::filter_markdown_with_includes(
        &filtered,
        if dp.is_empty() { None } else { Some(dp.as_str()) },
        if dcp.is_empty() { None } else { Some(dcp.as_str()) },
        "",
        None,
      )?;
    } else {
      filtered = String::new();
    }
  }
  for flt in transformer::parse_inherited_filters_attr(Some(&raw_inherited)) {
    if filtered.trim().is_empty() {
      break;
    }
    if trivial(&flt.details_pattern, &flt.detail_content_pattern) {
      continue;
    }
    if filtered.contains("<details") || filtered.contains("js_include") {
      filtered = transformer::filter_markdown_with_includes(
        &filtered,
        Some(&flt.details_pattern),
        Some(&flt.detail_content_pattern),
        &flt.summary_prefix,
        None,
      )?;
    } else {
      filtered = String::new();
    }
  }
  let headings = section_helper::find_headings(&filtered, 1, 6, false, true, true, true, true)?;
  caches.heading_cache.insert(cache_key, headings.clone());
  Ok(headings)
}

fn compute_suggested_level(
  enc_lvl: usize,
  has_title: bool,
  min_tgt: Option<usize>,
  max_tgt: Option<usize>,
  prefer_b: bool,
) -> String {
  let desired_start = if enc_lvl > 0 { enc_lvl + 1 } else { 2 };
  if desired_start > 6 {
    return "b[]".to_string();
  }
  if prefer_b {
    return "b[]".to_string();
  }
  let Some(min_tgt) = min_tgt else {
    return desired_start.to_string();
  };
  let nl_fit = if has_title {
    desired_start
  } else {
    (desired_start + 1).saturating_sub(min_tgt).max(1)
  };
  if let Some(max_tgt) = max_tgt {
    if (nl_fit as i64 - 1) + max_tgt as i64 > 6 {
      return "b[]".to_string();
    }
  }
  nl_fit.min(6).to_string()
}

#[allow(clippy::too_many_arguments)]
fn evaluate_include_block(
  inc: &JsIncludeBlock,
  content: &str,
  file_path: &str,
  enc_lvl: usize,
  hugo_base_dir: &str,
  opts: &HeadingFixOptions,
  predicate: BracketPredicate<'_>,
  caches: &mut HeadingCaches,
) -> Result<Option<IncludeHeadingIssue>> {
  let attrs = seeker::parse_open_tag_attrs(&inc.open_tag);
  let url = seeker::get_tag_attr(&attrs, "url").unwrap_or_default().trim().to_string();
  if url.is_empty() {
    return Ok(None);
  }
  let clean_url = url.split('#').next().unwrap_or("").split('?').next().unwrap_or("").to_string();
  let target_fp = resolve_target_cached(&clean_url, file_path, hugo_base_dir, caches);
  let tgt_headings = get_filtered_target_headings(target_fp.as_deref(), &attrs, caches)?;
  let has_title = include_emits_heading_title(&attrs);
  if tgt_headings.is_empty() && !has_title {
    return Ok(None);
  }
  let nl_raw = seeker::get_tag_attr(&attrs, "newLevelForH1");
  let nl_clean = nl_raw.as_ref().map(|s| s.trim().to_string());
  if nl_clean.as_deref() == Some("b[]") {
    return Ok(None);
  }
  let min_tgt = tgt_headings.iter().map(|h| h.level).min();
  let max_tgt = tgt_headings.iter().map(|h| h.level).max();
  let prefer_b = predicate(&url, target_fp.as_deref(), &tgt_headings, &attrs, enc_lvl);
  let suggested = compute_suggested_level(enc_lvl, has_title, min_tgt, max_tgt, prefer_b);
  let line_no = content[..content.char_indices().nth(inc.start).map(|(i, _)| i).unwrap_or(content.len())]
    .matches('\n')
    .count()
    + 1;
  let make_issue = |reason: &str| IncludeHeadingIssue {
    file_path: file_path.to_string(),
    line_number: line_no,
    url: url.clone(),
    enclosing_heading_level: enc_lvl,
    current_new_level: nl_raw.clone(),
    suggested_new_level: suggested.clone(),
    reason: reason.to_string(),
    has_title_heading: has_title,
    target_min_heading_level: min_tgt,
    target_max_heading_level: max_tgt,
    target_heading_count: tgt_headings.len(),
  };
  let nl_cur: i64 = match &nl_clean {
    Some(clean) => {
      if clean.is_empty() || !clean.chars().all(|c| c.is_ascii_digit()) {
        return Ok(Some(make_issue("invalid_new_level")));
      }
      let n: i64 = clean.parse().unwrap_or(0);
      if !(1..=6).contains(&n) {
        return Ok(Some(make_issue("invalid_new_level")));
      }
      n
    }
    None => 1,
  };
  let mut eff_candidates: Vec<i64> = Vec::new();
  if has_title {
    eff_candidates.push(nl_cur);
  }
  if let Some(min_t) = min_tgt {
    eff_candidates.push(((nl_cur - 1) + min_t as i64).min(6));
  }
  let eff_min = *eff_candidates.iter().min().unwrap_or(&0);
  let is_top_h1_mirror = enc_lvl == 0 && has_title && nl_cur == 1 && min_tgt.map(|m| m >= 2).unwrap_or(true);
  if enc_lvl > 0 && eff_min <= enc_lvl as i64 {
    if min_tgt.is_none() {
      if opts.fix_shallow_titles {
        return Ok(Some(make_issue("shallow_title")));
      }
      return Ok(None);
    }
    return Ok(Some(make_issue("shallow_target_headings")));
  }
  if enc_lvl == 0 && eff_min <= 1 && !(is_top_h1_mirror && !opts.fix_top_h1_mirrors) {
    if min_tgt.is_none() {
      return Ok(Some(make_issue("shallow_title")).filter(|_| opts.fix_shallow_titles));
    }
    return Ok(Some(make_issue("shallow_target_headings")));
  }
  if let Some(min_t) = min_tgt {
    let desired_start = if enc_lvl > 0 { enc_lvl + 1 } else { 2 };
    if let Some(max_t) = max_tgt {
      if (nl_cur - 1) + max_t as i64 > 6 && suggested != nl_cur.to_string() {
        return Ok(Some(make_issue("clamped_target_headings")));
      }
    }
    if opts.fix_deep && eff_min > (desired_start as i64).max(min_t as i64) && suggested != nl_cur.to_string() {
      return Ok(Some(make_issue("deep_target_headings")));
    }
    let _ = min_t;
  }
  Ok(None)
}

/// Port of `audit_include_heading_levels_in_content`.
pub fn audit_include_heading_levels_in_content(
  content: &str,
  file_path: &str,
  hugo_base_dir: &str,
  opts: &HeadingFixOptions,
  predicate: Option<BracketPredicate<'_>>,
  caches: &mut HeadingCaches,
) -> Result<Vec<IncludeHeadingIssue>> {
  if !content.contains("js_include") {
    return Ok(Vec::new());
  }
  let predicate: BracketPredicate<'_> = predicate.unwrap_or(&default_b_bracket_predicate);
  let host_headings = section_helper::find_headings(content, 1, 6, false, true, true, true, true)?;
  let mut h_idx = 0usize;
  let mut enc_lvl = 0usize;
  let mut issues = Vec::new();
  for inc in seeker::parse_js_includes(content, false, None, None, true, true)? {
    while h_idx < host_headings.len() && host_headings[h_idx].start < inc.start {
      enc_lvl = host_headings[h_idx].level;
      h_idx += 1;
    }
    if let Some(issue) = evaluate_include_block(&inc, content, file_path, enc_lvl, hugo_base_dir, opts, predicate, caches)? {
      issues.push(issue);
    }
  }
  Ok(issues)
}

/// Port of `fix_include_heading_levels_in_content`.
pub fn fix_include_heading_levels_in_content(
  content: &str,
  file_path: &str,
  hugo_base_dir: &str,
  opts: &HeadingFixOptions,
  predicate: Option<BracketPredicate<'_>>,
  caches: &mut HeadingCaches,
) -> Result<(String, Vec<IncludeHeadingChange>)> {
  if !content.contains("js_include") {
    return Ok((content.to_string(), Vec::new()));
  }
  let predicate: BracketPredicate<'_> = predicate.unwrap_or(&default_b_bracket_predicate);
  let host_headings = section_helper::find_headings(content, 1, 6, false, true, true, true, true)?;
  let mut h_idx = 0usize;
  let mut enc_lvl = 0usize;
  let mut edits: Vec<(usize, usize, String)> = Vec::new();
  let mut changes: Vec<IncludeHeadingChange> = Vec::new();
  for inc in seeker::parse_js_includes(content, false, None, None, true, true)? {
    while h_idx < host_headings.len() && host_headings[h_idx].start < inc.start {
      enc_lvl = host_headings[h_idx].level;
      h_idx += 1;
    }
    let Some(issue) = evaluate_include_block(&inc, content, file_path, enc_lvl, hugo_base_dir, opts, predicate, caches)? else {
      continue;
    };
    let attrs = seeker::parse_open_tag_attrs(&inc.open_tag);
    let new_attrs = seeker::set_tag_attr(&attrs, "newlevelforh1", Some(&issue.suggested_new_level));
    let new_open_tag = seeker::format_open_tag(&new_attrs);
    if new_open_tag != inc.open_tag {
      edits.push((inc.start, inc.open_end, new_open_tag));
      changes.push(IncludeHeadingChange {
        file_path: file_path.to_string(),
        line_number: issue.line_number,
        url: issue.url.clone(),
        old_new_level: issue.current_new_level.clone(),
        new_new_level: issue.suggested_new_level.clone(),
        reason: issue.reason.clone(),
      });
    }
  }
  if edits.is_empty() {
    return Ok((content.to_string(), Vec::new()));
  }
  let mut chars: Vec<char> = content.chars().collect();
  let mut sorted_edits = edits.clone();
  sorted_edits.sort_by(|a, b| b.0.cmp(&a.0));
  for (s, e, rep) in &sorted_edits {
    let tail: Vec<char> = chars.drain(*e..).collect();
    chars.truncate(*s);
    chars.extend(rep.chars());
    chars.extend(tail);
  }
  let mut updated: String = chars.into_iter().collect();
  if opts.sync_prefill {
    updated = transformer::surgical_prefill_content(&updated, file_path, None, hugo_base_dir, true, false, true)?.0;
  }
  Ok((updated, changes))
}

fn is_excluded_path(fp: &str, exclude_path_substrings: &[&str]) -> bool {
  exclude_path_substrings.iter().any(|sub| fp.contains(sub))
}

fn read_file_bytes(fp: &str) -> Option<Vec<u8>> {
  std::fs::read(fp).ok()
}

/// Port of `audit_include_heading_levels` (directory driver).
pub fn audit_include_heading_levels(
  dir_paths: &[String],
  hugo_base_dir: &str,
  exclude_dir_names: &[&str],
  exclude_dir_prefixes: &[&str],
  exclude_path_substrings: &[&str],
  opts: &HeadingFixOptions,
  predicate: Option<BracketPredicate<'_>>,
) -> Result<Vec<IncludeHeadingIssue>> {
  let mut caches = HeadingCaches::default();
  let mut issues = Vec::new();
  let exclude_names: HashSet<String> = exclude_dir_names.iter().map(|s| s.to_string()).collect();
  let files = seeker::iter_markdown_files_pub(dir_paths, &exclude_names, exclude_dir_prefixes);
  for fp in &files {
    if is_excluded_path(fp, exclude_path_substrings) {
      continue;
    }
    let Some(raw) = read_file_bytes(fp) else { continue };
    if !raw.windows(10).any(|w| w == b"js_include") {
      continue;
    }
    let text = match String::from_utf8(raw) {
      Ok(t) => t,
      Err(_) => continue,
    };
    issues.extend(audit_include_heading_levels_in_content(
      &text,
      fp,
      hugo_base_dir,
      opts,
      predicate,
      &mut caches,
    )?);
  }
  Ok(issues)
}

/// Port of `fix_include_heading_levels` (directory driver).
pub fn fix_include_heading_levels(
  dir_paths: &[String],
  hugo_base_dir: &str,
  dry_run: bool,
  propagate_transitive: bool,
  exclude_dir_names: &[&str],
  exclude_dir_prefixes: &[&str],
  exclude_path_substrings: &[&str],
  opts: &HeadingFixOptions,
  predicate: Option<BracketPredicate<'_>>,
) -> Result<IncludeHeadingFixReport> {
  let mut caches = HeadingCaches::default();
  let mut scanned = 0usize;
  let mut changed_files: Vec<String> = Vec::new();
  let mut all_changes: Vec<IncludeHeadingChange> = Vec::new();
  let mut all_issues: Vec<IncludeHeadingIssue> = Vec::new();
  let exclude_names: HashSet<String> = exclude_dir_names.iter().map(|s| s.to_string()).collect();
  let files = seeker::iter_markdown_files_pub(dir_paths, &exclude_names, exclude_dir_prefixes);
  for fp in &files {
    if is_excluded_path(fp, exclude_path_substrings) {
      continue;
    }
    scanned += 1;
    let Some(raw) = read_file_bytes(fp) else { continue };
    if !raw.windows(10).any(|w| w == b"js_include") {
      continue;
    }
    let orig = match String::from_utf8(raw) {
      Ok(t) => t,
      Err(_) => continue,
    };
    if dry_run {
      let issues = audit_include_heading_levels_in_content(
        &orig,
        fp,
        hugo_base_dir,
        opts,
        predicate,
        &mut caches,
      )?;
      if !issues.is_empty() {
        all_issues.extend(issues.iter().cloned());
        changed_files.push(fp.clone());
        all_changes.extend(issues.iter().map(|i| IncludeHeadingChange {
          file_path: i.file_path.clone(),
          line_number: i.line_number,
          url: i.url.clone(),
          old_new_level: i.current_new_level.clone(),
          new_new_level: i.suggested_new_level.clone(),
          reason: i.reason.clone(),
        }));
      }
      continue;
    }
    let (updated, file_changes) =
      fix_include_heading_levels_in_content(&orig, fp, hugo_base_dir, opts, predicate, &mut caches)?;
    if !file_changes.is_empty() && updated != orig {
      std::fs::write(fp, &updated)?;
      changed_files.push(fp.clone());
      all_changes.extend(file_changes);
    }
  }
  let mut propagated_files: Vec<String> = Vec::new();
  if !dry_run && propagate_transitive && !changed_files.is_empty() {
    let touched = transformer::surgical_prefill_transitive(
      dir_paths,
      &changed_files,
      hugo_base_dir,
      exclude_path_substrings,
      true,
      true,
      true,
      6,
      false,
    )?;
    let changed_set: HashSet<&str> = changed_files.iter().map(|s| s.as_str()).collect();
    propagated_files = touched.into_iter().filter(|p| !changed_set.contains(p.as_str())).collect();
    propagated_files.sort();
  }
  Ok(IncludeHeadingFixReport {
    scanned_files: scanned,
    changed_files,
    changes: all_changes,
    propagated_files,
    issues: all_issues,
  })
}

#[allow(dead_code)]
fn _refs(_f: &UrlFilter<'_>) {}

#[allow(dead_code)]
fn _fancy() -> FancyRegex {
  FancyRegex::new("").unwrap()
}
