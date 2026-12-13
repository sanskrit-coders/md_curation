//! Port of `md_curation.content_processor.include.fixer`.

use std::collections::HashSet;
use std::path::Path;

use fancy_regex::Regex as FancyRegex;
use indexmap::IndexMap;
use regex::Regex;

use crate::charmap::CharMap;
use crate::content_processor::details::common::{self, slice_chars};
use crate::content_processor::include::seeker::{
  self, JsIncludeBlock,
};
use crate::content_processor::include::transformer::{self, EffectiveH1, H1Offset, UrlFilter};
use crate::error::Result;

pub const DEFAULT_SARVA_TITLE: &str = "सर्वाष् टीकाः";
pub const DEFAULT_VP_TITLE: &str = "विश्वास-प्रस्तुतिः";
pub const DEFAULT_SARVA_SEGMENT: &str = "/sarvASh_TIkAH/";
pub const DEFAULT_VP_SEGMENT: &str = "/vishvAsa-prastutiH/";
pub const DEFAULT_SARVA_HOST_SEGMENT: &str = "/sarva-prastutiH/";
pub const DEFAULT_SARVA_TITLE_ALIASES: &[&str] = &["सर्वाः टीकाः", "सर्वाष्टीकाः", "सर्वाः टीकाः।", "सर्वाष् टीकाः।"];
pub const DEFAULT_VP_TITLE_ALIASES: &[&str] = &["विश्वासप्रस्तुतिः", "विश्वासः प्रस्तुतिः"];

const VP_ID_TOKEN_PATTERN: &str = r"[०-९0-9]+[अ-हa-z]?(?:[._-][०-९0-9]+[अ-हa-z]?)*";

fn vp_strict_title_re(vp_title: &str) -> FancyRegex {
  FancyRegex::new(&format!(r"^{}(?:\s*-\s*{VP_ID_TOKEN_PATTERN})?$", regex::escape(vp_title))).unwrap()
}

fn vp_title_with_id_prefix_re(vp_title: &str) -> FancyRegex {
  FancyRegex::new(&format!(
    r"^{}\s*-\s*([०-९0-9]+[अ-हa-z]?(?:[._-]\s*[०-९0-9]+[अ-हa-z]?)*)(?:\s+.*)?$",
    regex::escape(vp_title)
  ))
  .unwrap()
}

fn normalize_vp_id(raw_id: &str) -> String {
  let mut cleaned = Regex::new(r"\s+").unwrap().replace_all(raw_id.trim(), "").into_owned();
  cleaned = cleaned.replace('_', ".");
  cleaned = Regex::new(r"\.{2,}").unwrap().replace_all(&cleaned, ".").into_owned();
  cleaned = cleaned.trim_matches(['.', '_', '-']).to_string();
  cleaned
    .chars()
    .map(|c| match c {
      '0'..='9' => char::from_u32(0x0966 + (c as u32 - '0' as u32)).unwrap(),
      other => other,
    })
    .collect()
}

fn loading_suffix_re() -> Regex {
  Regex::new(r"\s*(?:\.\.\.|…)\{Loading\}(?:\.\.\.|…)\s*$").unwrap()
}

fn leading_loading_heading_re() -> FancyRegex {
  FancyRegex::new(r"\A\s*(#{1,6})\s+([^\n]*?(?:\.\.\.|…)\{Loading\}(?:\.\.\.|…))\s*(?:\n+|$)").unwrap()
}

fn extract_vp_include_id(title: Option<&str>, body: &str, url: &str, vp_title: &str) -> Option<String> {
  if let Some(title) = title {
    if !title.is_empty() {
      if let Ok(Some(caps)) = vp_title_with_id_prefix_re(vp_title).captures(title.trim()) {
        if let Some(m) = caps.get(0) {
          if m.start() == 0 && m.end() == title.trim().len() {
            return Some(normalize_vp_id(caps.get(1).unwrap().as_str()));
          }
        }
      }
    }
  }
  if let Some((_lvl, raw_sum, _inner)) = match_wrapper_details(body, &[]) {
    let re = FancyRegex::new(r"^([०-९0-9]+[अ-हa-z]?(?:[._-]\s*[०-९0-9]+[अ-हa-z]?)*)(?:\s|$)").unwrap();
    if let Ok(Some(caps)) = re.captures(&raw_sum) {
      return Some(normalize_vp_id(caps.get(1).unwrap().as_str()));
    }
  }
  if let Ok(Some(caps)) = leading_loading_heading_re().captures(body) {
    let raw_h = loading_suffix_re().replace_all(caps.get(2).unwrap().as_str(), "").trim().to_string();
    let re = FancyRegex::new(r"^([०-९0-9]+[अ-हa-z]?(?:[._-]\s*[०-९0-9]+[अ-हa-z]?)*)(?:\s|$)").unwrap();
    if let Ok(Some(c2)) = re.captures(&raw_h) {
      return Some(normalize_vp_id(c2.get(1).unwrap().as_str()));
    }
  }
  let clean_url = url.split('#').next().unwrap_or("").split('?').next().unwrap_or("").trim_end_matches('/');
  let mut bn = Path::new(clean_url).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
  if bn.ends_with(".md") {
    bn.truncate(bn.len() - 3);
  }
  let re = FancyRegex::new(r"^(\d+[a-z]?(?:[_.-]\s*\d+[a-z]?)*)(?:_|$)").unwrap();
  if let Ok(Some(caps)) = re.captures(&bn) {
    return Some(normalize_vp_id(caps.get(1).unwrap().as_str()));
  }
  None
}

fn is_valid_vp_include_title(title: Option<&str>, vp_title: &str) -> bool {
  let Some(title) = title else { return false };
  if title.is_empty() {
    return false;
  }
  let t = title.trim();
  match vp_strict_title_re(vp_title).captures(t) {
    Ok(Some(caps)) => caps.get(0).map(|m| m.start() == 0 && m.end() == t.len()).unwrap_or(false),
    _ => false,
  }
}

#[derive(Debug, Clone, PartialEq)]
pub struct VpIncludeTitleViolation {
  pub file_path: String,
  pub url: String,
  pub reason: String,
  pub title: Option<String>,
  pub includetitle: Option<String>,
  pub suggested_title: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct VpIncludeTitleAuditReport {
  pub violations: Vec<VpIncludeTitleViolation>,
  pub scanned_files: usize,
  pub checked_includes: usize,
  pub skipped_in_details_or_quoted: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IncludeTitleChange {
  pub file_path: String,
  pub url: String,
  pub reason: String,
  pub old_title: Option<String>,
  pub new_title: Option<String>,
  pub old_includetitle: Option<String>,
  pub new_includetitle: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct IncludeTitleFixReport {
  pub changed_files: Vec<String>,
  pub changes: Vec<IncludeTitleChange>,
  pub propagated_files: Vec<String>,
  pub scanned_files: usize,
}

#[derive(Debug, Clone)]
pub struct FixerOptions {
  pub sarva_title: String,
  pub vp_title: String,
  pub sarva_segment: String,
  pub vp_segment: String,
  pub sarva_title_aliases: Vec<String>,
  pub vp_title_aliases: Vec<String>,
  pub extra_wrong_sarva_titles: Vec<String>,
  pub fix_sarva_includetitle_true: bool,
  pub fix_sarva_includetitle_false: bool,
  pub fix_missing_sarva_title: bool,
  pub overwrite_custom_sarva_titles: bool,
  pub collapse_sarva_leaves: bool,
  pub ensure_sarva_collapsed: bool,
  pub fix_missing_vp_title: bool,
  pub enforce_sarva_vp_title_id_only: bool,
  pub sarva_host_segment: String,
  pub fix_nested_vp_missing_includetitle: bool,
  pub fix_nested_vp_includetitle_true: bool,
  pub unwrap_nested_vp_details: bool,
  pub update_prefill_wrappers: bool,
  pub require_balanced_tags: bool,
}

impl Default for FixerOptions {
  fn default() -> Self {
    Self {
      sarva_title: DEFAULT_SARVA_TITLE.to_string(),
      vp_title: DEFAULT_VP_TITLE.to_string(),
      sarva_segment: DEFAULT_SARVA_SEGMENT.to_string(),
      vp_segment: DEFAULT_VP_SEGMENT.to_string(),
      sarva_title_aliases: DEFAULT_SARVA_TITLE_ALIASES.iter().map(|s| s.to_string()).collect(),
      vp_title_aliases: DEFAULT_VP_TITLE_ALIASES.iter().map(|s| s.to_string()).collect(),
      extra_wrong_sarva_titles: Vec::new(),
      fix_sarva_includetitle_true: true,
      fix_sarva_includetitle_false: false,
      fix_missing_sarva_title: true,
      overwrite_custom_sarva_titles: false,
      collapse_sarva_leaves: true,
      ensure_sarva_collapsed: false,
      fix_missing_vp_title: false,
      enforce_sarva_vp_title_id_only: false,
      sarva_host_segment: DEFAULT_SARVA_HOST_SEGMENT.to_string(),
      fix_nested_vp_missing_includetitle: true,
      fix_nested_vp_includetitle_true: false,
      unwrap_nested_vp_details: true,
      update_prefill_wrappers: true,
      require_balanced_tags: true,
    }
  }
}

type Attrs = seeker::Attrs;

fn get_attr(attrs: &Attrs, name: &str) -> Option<String> {
  seeker::get_tag_attr(attrs, name)
}

fn match_wrapper_details(
  body: &str,
  known_heading_titles: &[String],
) -> Option<(Option<String>, String, String)> {
  if let Some((blk, h_lvl, inner_title)) = transformer::match_loading_details_wrapper(body) {
    let raw_sum = loading_suffix_re()
      .replace_all(&Regex::new(r"<[^>]+>").unwrap().replace_all(&inner_title, "").into_owned(), "")
      .trim()
      .to_string();
    return Some((h_lvl, raw_sum, blk.body_raw));
  }
  if !known_heading_titles.is_empty() {
    if let Some(blk) = transformer::parse_single_outer_details(body) {
      let (h_lvl, inner_title) = transformer::extract_heading_from_summary(&blk.title_raw);
      if h_lvl.is_some() {
        let raw_title = loading_suffix_re()
          .replace_all(&Regex::new(r"<[^>]+>").unwrap().replace_all(&inner_title, "").into_owned(), "")
          .trim()
          .to_string();
        if known_heading_titles.contains(&raw_title) {
          return Some((h_lvl, raw_title, blk.body_raw));
        }
      }
    }
  }
  None
}

fn unwrap_outer_details(body: &str, known_heading_titles: &[String]) -> String {
  match match_wrapper_details(body, known_heading_titles) {
    None => body.to_string(),
    Some((_, _, inner)) => {
      let inner = inner.trim();
      if inner.is_empty() {
        "\n".to_string()
      } else {
        format!("\n{inner}\n")
      }
    }
  }
}

fn wrap_or_update_details_wrapper(
  body: &str,
  title: &str,
  nl_str: Option<&str>,
  collapsed: bool,
  known_heading_titles: &[String],
  wrap_plain_body: bool,
) -> String {
  if body.trim().is_empty() {
    return body.to_string();
  }
  let eff = transformer::effective_h1_level(nl_str, H1Offset::Int(0), 4);
  let fallback_lvl = match eff {
    EffectiveH1::Level(n) => n.to_string(),
    EffectiveH1::BoldBracket => "4".to_string(),
  };
  let open_attr = if collapsed { "" } else { " open" };
  if let Some((h_lvl_orig, _raw_sum, inner)) = match_wrapper_details(body, known_heading_titles) {
    let h_lvl = h_lvl_orig.unwrap_or_else(|| fallback_lvl.clone());
    let lead_len = inner.len() - inner.trim_start().len();
    let lead_ws = if lead_len > 0 { &inner[..lead_len] } else { "\n\n" };
    let trail_ws_raw = &inner[inner.trim_end().len()..];
    let trail_ws = if trail_ws_raw.is_empty() { "\n" } else { trail_ws_raw };
    return format!(
      "\n<details{open_attr}><summary><h{h_lvl}>{title} …{{Loading}}…</h{h_lvl}></summary>{lead_ws}{}{trail_ws}</details>\n",
      inner.trim()
    );
  }
  if !wrap_plain_body {
    return body.to_string();
  }
  if let Ok(Some(caps)) = leading_loading_heading_re().captures(body) {
    let h_lvl = caps.get(1).unwrap().as_str().chars().count().to_string();
    let inner_s = body[caps.get(0).unwrap().end()..].trim();
    let sep = if inner_s.starts_with("<details") { "\n" } else { "\n\n" };
    return format!(
      "\n<details{open_attr}><summary><h{h_lvl}>{title} …{{Loading}}…</h{h_lvl}></summary>{sep}{inner_s}\n</details>\n"
    );
  }
  let inner_s = body.trim();
  let sep = if inner_s.starts_with("<details") { "\n" } else { "\n\n" };
  format!(
    "\n<details{open_attr}><summary><h{fallback_lvl}>{title} …{{Loading}}…</h{fallback_lvl}></summary>{sep}{inner_s}\n</details>\n"
  )
}

#[allow(clippy::too_many_arguments)]
fn fix_nested_vp_div(
  attrs: &Attrs,
  body: &str,
  opts: &FixerOptions,
) -> (Option<String>, Attrs, String) {
  let title = get_attr(attrs, "title");
  let it = get_attr(attrs, "includetitle");
  let it_low = it.as_ref().map(|s| s.trim().to_lowercase());
  let cls_tokens: Vec<String> = get_attr(attrs, "class")
    .unwrap_or_else(|| "js_include".to_string())
    .split_whitespace()
    .map(|s| s.to_string())
    .collect();
  let mut vp_heading_titles: HashSet<String> = HashSet::new();
  vp_heading_titles.insert(opts.vp_title.clone());
  vp_heading_titles.extend(opts.vp_title_aliases.iter().cloned());
  vp_heading_titles.insert(opts.sarva_title.clone());
  vp_heading_titles.extend(opts.sarva_title_aliases.iter().cloned());
  let vh_list: Vec<String> = vp_heading_titles.iter().cloned().collect();
  let mut reason: Option<String> = None;
  let mut new_attrs = attrs.clone();
  let mut new_body = body.to_string();
  if title.as_ref().map(|t| vp_heading_titles.contains(t)).unwrap_or(false) || title.as_deref() == Some("") {
    new_attrs = seeker::set_tag_attr(&new_attrs, "title", None);
    new_attrs = seeker::set_tag_attr(&new_attrs, "includetitle", Some("false"));
    new_attrs = seeker::set_collapsed_class(&new_attrs, false);
    reason = Some("NESTED_VP_STRIP_TITLE".to_string());
  } else if title.is_none() && it.is_none() && opts.fix_nested_vp_missing_includetitle {
    new_attrs = seeker::set_tag_attr(&new_attrs, "includetitle", Some("false"));
    new_attrs = seeker::set_collapsed_class(&new_attrs, false);
    reason = Some("NESTED_VP_SET_FALSE".to_string());
  } else if title.is_none() && it_low.as_deref() == Some("true") && opts.fix_nested_vp_includetitle_true {
    new_attrs = seeker::set_tag_attr(&new_attrs, "includetitle", Some("false"));
    new_attrs = seeker::set_collapsed_class(&new_attrs, false);
    reason = Some("NESTED_VP_IT_TRUE_TO_FALSE".to_string());
  } else if title.is_none() && it_low.as_deref() == Some("false") {
    let mut changed_cleanup = false;
    if it.as_deref() != Some("false") {
      new_attrs = seeker::set_tag_attr(&new_attrs, "includetitle", Some("false"));
      changed_cleanup = true;
    }
    if cls_tokens.iter().any(|t| t == "collapsed") {
      new_attrs = seeker::set_collapsed_class(&new_attrs, false);
      changed_cleanup = true;
    }
    if opts.update_prefill_wrappers && opts.unwrap_nested_vp_details {
      if let Some((_, raw_sum, _)) = match_wrapper_details(body, &vh_list) {
        if vp_heading_titles.contains(&raw_sum) {
          let unwrapped = unwrap_outer_details(body, &vh_list);
          if unwrapped != body {
            new_body = unwrapped;
            changed_cleanup = true;
          }
        }
      }
    }
    if changed_cleanup {
      return (Some("NESTED_VP_CLEANUP".to_string()), new_attrs, new_body);
    }
    return (None, attrs.clone(), body.to_string());
  } else {
    return (None, attrs.clone(), body.to_string());
  }
  if opts.update_prefill_wrappers && opts.unwrap_nested_vp_details {
    new_body = unwrap_outer_details(body, &vh_list);
  }
  (reason, new_attrs, new_body)
}

#[allow(clippy::too_many_arguments)]
fn fix_host_vp_div(
  attrs: &Attrs,
  body: &str,
  clean_url: &str,
  opts: &FixerOptions,
  in_sarva_host: bool,
  in_details: bool,
) -> (Option<String>, Attrs, String) {
  let title = get_attr(attrs, "title");
  let it = get_attr(attrs, "includetitle");
  let it_low = it.as_ref().map(|s| s.trim().to_lowercase());
  let nl = get_attr(attrs, "newlevelforh1");
  let quote_lvl = transformer::parse_quote_level(get_attr(attrs, "quote").as_deref());
  let wrong_titles: HashSet<String> = {
    let mut s: HashSet<String> = HashSet::new();
    s.insert(opts.sarva_title.clone());
    s.extend(opts.sarva_title_aliases.iter().cloned());
    s.extend(opts.vp_title_aliases.iter().cloned());
    s
  };
  let wrong_list: Vec<String> = wrong_titles.iter().cloned().collect();
  if title.as_ref().map(|t| wrong_titles.contains(t)).unwrap_or(false) {
    let mut new_attrs = seeker::set_tag_attr(attrs, "title", Some(&opts.vp_title));
    new_attrs = seeker::set_tag_attr(&new_attrs, "includetitle", None);
    new_attrs = seeker::set_collapsed_class(&new_attrs, false);
    let new_body = if opts.update_prefill_wrappers {
      wrap_or_update_details_wrapper(body, &opts.vp_title, nl.as_deref(), false, &wrong_list, true)
    } else {
      body.to_string()
    };
    return (Some("HOST_VP_FIX_TITLE".to_string()), new_attrs, new_body);
  }
  if opts.enforce_sarva_vp_title_id_only && in_sarva_host && !in_details && quote_lvl == 0 {
    if is_valid_vp_include_title(title.as_deref(), &opts.vp_title) && it.is_none() {
      return (None, attrs.clone(), body.to_string());
    }
    if let Some(t) = &title {
      if !t.trim().is_empty() {
        if let Ok(Some(caps)) = vp_title_with_id_prefix_re(&opts.vp_title).captures(t.trim()) {
          let m = caps.get(0).unwrap();
          if m.start() == 0 && m.end() == t.trim().len() {
            let unit_id = normalize_vp_id(caps.get(1).unwrap().as_str());
            let target_title = format!("{} - {unit_id}", opts.vp_title);
            if target_title != *t || it.is_some() {
              let mut new_attrs = seeker::set_tag_attr(attrs, "title", Some(&target_title));
              new_attrs = seeker::set_tag_attr(&new_attrs, "includetitle", None);
              new_attrs = seeker::set_collapsed_class(&new_attrs, false);
              let mut known = wrong_list.clone();
              known.push(t.clone());
              let new_body = if opts.update_prefill_wrappers {
                wrap_or_update_details_wrapper(body, &target_title, nl.as_deref(), false, &known, true)
              } else {
                body.to_string()
              };
              return (Some("SARVA_VP_STRIP_INCIPIT".to_string()), new_attrs, new_body);
            }
          }
        }
        return (None, attrs.clone(), body.to_string());
      }
    }
    let unit_id = extract_vp_include_id(title.as_deref(), body, clean_url, &opts.vp_title);
    let target_title = match &unit_id {
      Some(id) => format!("{} - {id}", opts.vp_title),
      None => opts.vp_title.clone(),
    };
    let mut new_attrs = seeker::set_tag_attr(attrs, "title", Some(&target_title));
    new_attrs = seeker::set_tag_attr(&new_attrs, "includetitle", None);
    new_attrs = seeker::set_collapsed_class(&new_attrs, false);
    let new_body = if opts.update_prefill_wrappers {
      wrap_or_update_details_wrapper(body, &target_title, nl.as_deref(), false, &wrong_list, true)
    } else {
      body.to_string()
    };
    let reason = if it.is_some() { "SARVA_VP_SET_TITLE_FROM_IT" } else { "SARVA_VP_ADD_TITLE" };
    return (Some(reason.to_string()), new_attrs, new_body);
  }
  if title.as_deref() == Some("") {
    let mut new_attrs = seeker::set_tag_attr(attrs, "title", None);
    if it.is_none() {
      new_attrs = seeker::set_tag_attr(&new_attrs, "includetitle", Some("false"));
    } else if let Some(low) = &it_low {
      if it.as_deref().unwrap_or("") != low.as_str() && ["true", "false", "plain"].contains(&low.as_str()) {
        new_attrs = seeker::set_tag_attr(&new_attrs, "includetitle", Some(low));
      }
    }
    return (Some("HOST_VP_EMPTY_TITLE".to_string()), new_attrs, body.to_string());
  }
  if title.is_none() && it.is_none() && opts.fix_missing_vp_title {
    let mut new_attrs = seeker::set_tag_attr(attrs, "title", Some(&opts.vp_title));
    new_attrs = seeker::set_collapsed_class(&new_attrs, false);
    let new_body = if opts.update_prefill_wrappers {
      wrap_or_update_details_wrapper(body, &opts.vp_title, nl.as_deref(), false, &wrong_list, true)
    } else {
      body.to_string()
    };
    return (Some("HOST_VP_ADD_TITLE".to_string()), new_attrs, new_body);
  }
  if let (Some(itv), Some(low)) = (&it, &it_low) {
    if ["true", "false", "plain"].contains(&low.as_str()) && itv != low {
      return (
        Some("HOST_VP_LOWER_IT".to_string()),
        seeker::set_tag_attr(attrs, "includetitle", Some(low)),
        body.to_string(),
      );
    }
  }
  if title.as_deref() == Some(opts.vp_title.as_str()) && it.is_none() && opts.update_prefill_wrappers {
    if let Some((_, raw_sum, _)) = match_wrapper_details(body, &wrong_list) {
      if wrong_titles.contains(&raw_sum) {
        let new_body = wrap_or_update_details_wrapper(body, &opts.vp_title, nl.as_deref(), false, &wrong_list, true);
        if new_body != body {
          return (Some("HOST_VP_FIX_WRAPPER".to_string()), attrs.clone(), new_body);
        }
      }
    }
  }
  (None, attrs.clone(), body.to_string())
}

#[allow(clippy::too_many_arguments)]
fn fix_sarva_div(
  attrs: &Attrs,
  body: &str,
  clean_url: &str,
  opts: &FixerOptions,
) -> (Option<String>, Attrs, String) {
  let title = get_attr(attrs, "title");
  let it = get_attr(attrs, "includetitle");
  let it_low = it.as_ref().map(|s| s.trim().to_lowercase());
  let dp = get_attr(attrs, "detailspattern").unwrap_or_default().trim().to_string();
  let dcp = get_attr(attrs, "detailcontentpattern").unwrap_or_default().trim().to_string();
  let has_custom_filter = (!dp.is_empty() && dp != ".*") || (!dcp.is_empty() && dcp != ".*");
  let nl = get_attr(attrs, "newlevelforh1");
  let cls_tokens: Vec<String> = get_attr(attrs, "class")
    .unwrap_or_else(|| "js_include".to_string())
    .split_whitespace()
    .map(|s| s.to_string())
    .collect();
  let is_idx = clean_url.trim_end_matches('/').ends_with("/_index.md") || clean_url.ends_with('/');
  let want_collapsed = if is_idx { false } else { opts.collapse_sarva_leaves };
  let mut wrong_titles: HashSet<String> = HashSet::new();
  wrong_titles.insert(opts.vp_title.clone());
  wrong_titles.extend(opts.vp_title_aliases.iter().cloned());
  wrong_titles.extend(opts.sarva_title_aliases.iter().cloned());
  wrong_titles.extend(opts.extra_wrong_sarva_titles.iter().cloned());
  wrong_titles.insert(String::new());
  if has_custom_filter {
    if title.as_ref().map(|t| opts.sarva_title_aliases.contains(t)).unwrap_or(false) {
      let new_attrs = seeker::set_tag_attr(attrs, "title", Some(&opts.sarva_title));
      let new_body = if opts.update_prefill_wrappers {
        wrap_or_update_details_wrapper(
          body,
          &opts.sarva_title,
          nl.as_deref(),
          cls_tokens.iter().any(|t| t == "collapsed"),
          &opts.sarva_title_aliases,
          true,
        )
      } else {
        body.to_string()
      };
      return (Some("SARVA_ALIAS_TITLE".to_string()), new_attrs, new_body);
    }
    return (None, attrs.clone(), body.to_string());
  }
  let reason: Option<String> = if title.as_ref().map(|t| opts.sarva_title_aliases.contains(t)).unwrap_or(false) {
    Some("SARVA_ALIAS_TITLE".to_string())
  } else if title.as_ref().map(|t| wrong_titles.contains(t)).unwrap_or(false) {
    Some("SARVA_WRONG_TITLE".to_string())
  } else if title.is_none() && it.is_none() && opts.fix_missing_sarva_title {
    Some("SARVA_MISSING_TITLE".to_string())
  } else if matches!(it_low.as_deref(), Some("true") | Some("plain")) && opts.fix_sarva_includetitle_true {
    Some("SARVA_BAD_IT".to_string())
  } else if title.is_none() && it_low.as_deref() == Some("false") && opts.fix_sarva_includetitle_false {
    Some("SARVA_IT_FALSE".to_string())
  } else if title.is_some() && title.as_deref() != Some(opts.sarva_title.as_str()) && opts.overwrite_custom_sarva_titles {
    Some("SARVA_CUSTOM_OVERWRITE".to_string())
  } else {
    None
  };
  if let Some(reason) = reason {
    let target_collapsed = want_collapsed || (cls_tokens.iter().any(|t| t == "collapsed") && !is_idx);
    let mut new_attrs = seeker::set_tag_attr(attrs, "title", Some(&opts.sarva_title));
    new_attrs = seeker::set_tag_attr(&new_attrs, "includetitle", None);
    new_attrs = seeker::set_collapsed_class(&new_attrs, target_collapsed);
    let mut known: Vec<String> = wrong_titles.iter().cloned().collect();
    known.push(opts.sarva_title.clone());
    let new_body = if opts.update_prefill_wrappers {
      wrap_or_update_details_wrapper(body, &opts.sarva_title, nl.as_deref(), target_collapsed, &known, true)
    } else {
      body.to_string()
    };
    return (Some(reason), new_attrs, new_body);
  }
  if title.as_deref() == Some(opts.sarva_title.as_str()) && it.is_none() {
    if opts.ensure_sarva_collapsed && cls_tokens.iter().any(|t| t == "collapsed") != want_collapsed {
      let new_attrs = seeker::set_collapsed_class(attrs, want_collapsed);
      let mut known: Vec<String> = wrong_titles.iter().cloned().collect();
      known.push(opts.sarva_title.clone());
      let new_body = if opts.update_prefill_wrappers {
        wrap_or_update_details_wrapper(body, &opts.sarva_title, nl.as_deref(), want_collapsed, &known, false)
      } else {
        body.to_string()
      };
      return (Some("SARVA_COLLAPSED_SYNC".to_string()), new_attrs, new_body);
    }
    if opts.update_prefill_wrappers {
      let wrong_list: Vec<String> = wrong_titles.iter().cloned().collect();
      if let Some((_, raw_sum, _)) = match_wrapper_details(body, &wrong_list) {
        if wrong_titles.contains(&raw_sum) {
          let cur_collapsed = cls_tokens.iter().any(|t| t == "collapsed");
          let new_body = wrap_or_update_details_wrapper(
            body,
            &opts.sarva_title,
            nl.as_deref(),
            cur_collapsed,
            &wrong_list,
            false,
          );
          if new_body != body {
            return (Some("SARVA_FIX_WRAPPER".to_string()), attrs.clone(), new_body);
          }
        }
      }
    }
  }
  (None, attrs.clone(), body.to_string())
}

fn outermost_js_include_divs(content: &str) -> Result<Vec<JsIncludeBlock>> {
  seeker::parse_js_includes(content, false, None, None, false, true)
}

/// Port of `fix_include_titles_in_content`.
pub fn fix_include_titles_in_content(
  content: &str,
  file_path: &str,
  opts: &FixerOptions,
  url_filter: Option<&UrlFilter<'_>>,
) -> Result<(String, Vec<IncludeTitleChange>)> {
  if !content.contains("js_include") {
    return Ok((content.to_string(), Vec::new()));
  }
  let outer_divs = outermost_js_include_divs(content)?;
  if outer_divs.is_empty() {
    return Ok((content.to_string(), Vec::new()));
  }
  let norm_path = file_path.replace('\\', "/");
  let in_vp_file = !opts.vp_segment.is_empty() && norm_path.contains(&opts.vp_segment);
  let in_sarva_file = !opts.sarva_segment.is_empty() && norm_path.contains(&opts.sarva_segment);
  let in_sarva_host = !opts.sarva_host_segment.is_empty() && norm_path.contains(&opts.sarva_host_segment);
  let det_spans: Vec<(usize, usize)> = if opts.enforce_sarva_vp_title_id_only && in_sarva_host {
    common::get_top_level_detail_spans(content, true)
  } else {
    Vec::new()
  };
  let map = CharMap::new(content);
  let mut edits: Vec<(usize, usize, String)> = Vec::new();
  let mut changes: Vec<IncludeTitleChange> = Vec::new();
  for blk in &outer_divs {
    let attrs = seeker::parse_open_tag_attrs(&blk.open_tag);
    let url = get_attr(&attrs, "url").unwrap_or_default();
    if url.is_empty() {
      continue;
    }
    if let Some(filter) = url_filter {
      if !filter.matches(&url)? {
        continue;
      }
    }
    let clean_url = url.split('#').next().unwrap_or("").split('?').next().unwrap_or("").to_string();
    let raw_body = slice_chars(content, &map, blk.open_end, blk.close_start);
    let (unquoted_body, stripped_levels) = transformer::strip_leading_blockquote(&raw_body, None);
    let body = if stripped_levels > 0 { unquoted_body.clone() } else { raw_body.clone() };
    let (reason, new_attrs, mut new_body) = if !opts.vp_segment.is_empty() && clean_url.contains(&opts.vp_segment) {
      if in_vp_file {
        fix_nested_vp_div(&attrs, &body, opts)
      } else {
        let in_details = det_spans.iter().any(|(ds, de)| *ds <= blk.start && blk.end <= *de);
        fix_host_vp_div(&attrs, &body, &clean_url, opts, in_sarva_host, in_details)
      }
    } else if !opts.sarva_segment.is_empty() && clean_url.contains(&opts.sarva_segment) && !in_sarva_file {
      fix_sarva_div(&attrs, &body, &clean_url, opts)
    } else {
      (None, attrs.clone(), body.clone())
    };
    let Some(reason) = reason else { continue };
    let eff_quote = {
      let q = transformer::parse_quote_level(get_attr(&new_attrs, "quote").as_deref());
      if q > 0 { q } else { stripped_levels as i64 }
    };
    if eff_quote > 0 && !new_body.trim().is_empty() {
      new_body = format!("\n\n{}\n\n", transformer::quote_markdown(new_body.trim_matches('\n'), eff_quote));
    } else if stripped_levels > 0 && new_body != body && !new_body.trim().is_empty() {
      new_body = format!("\n{}\n", new_body.trim_matches('\n'));
    }
    let new_open = seeker::format_open_tag(&new_attrs);
    let new_block = format!("{new_open}{new_body}</div>");
    let old_block = slice_chars(content, &map, blk.start, blk.end);
    if new_block == old_block {
      continue;
    }
    if opts.require_balanced_tags
      && seeker::check_tag_balance(&old_block, file_path, true).is_none()
      && seeker::check_tag_balance(&new_block, file_path, true).is_some()
    {
      continue;
    }
    edits.push((blk.start, blk.end, new_block));
    changes.push(IncludeTitleChange {
      file_path: file_path.to_string(),
      url: url.clone(),
      reason,
      old_title: get_attr(&attrs, "title"),
      new_title: get_attr(&new_attrs, "title"),
      old_includetitle: get_attr(&attrs, "includetitle"),
      new_includetitle: get_attr(&new_attrs, "includetitle"),
    });
  }
  if edits.is_empty() {
    return Ok((content.to_string(), Vec::new()));
  }
  let out_chars: Vec<char> = content.chars().collect();
  let mut out: Vec<char> = out_chars.clone();
  let mut sorted_edits = edits.clone();
  sorted_edits.sort_by(|a, b| b.0.cmp(&a.0));
  for (s, e, rep) in &sorted_edits {
    let tail: Vec<char> = out.drain(*e..).collect();
    out.truncate(*s);
    out.extend(rep.chars());
    out.extend(tail);
  }
  let out: String = out.into_iter().collect();
  if opts.require_balanced_tags
    && seeker::check_tag_balance(content, file_path, true).is_none()
    && seeker::check_tag_balance(&out, file_path, true).is_some()
  {
    return Ok((content.to_string(), Vec::new()));
  }
  Ok((out, changes))
}

/// Port of `fix_include_titles` (directory driver).
pub fn fix_include_titles(
  dir_paths: &[String],
  dry_run: bool,
  file_name_filter: Option<&UrlFilter<'_>>,
  propagate_transitive: bool,
  hugo_base_dir: &str,
  transitive_roots: Option<&[String]>,
  exclude_dir_names: &[&str],
  exclude_dir_prefixes: &[&str],
  opts: &FixerOptions,
) -> Result<IncludeTitleFixReport> {
  let mut changed_files: Vec<String> = Vec::new();
  let mut all_changes: Vec<IncludeTitleChange> = Vec::new();
  let mut scanned = 0usize;
  let exclude_names: HashSet<String> = exclude_dir_names.iter().map(|s| s.to_string()).collect();
  let files = seeker::iter_markdown_files_pub(dir_paths, &exclude_names, exclude_dir_prefixes);
  for fp in &files {
    if let Some(filter) = file_name_filter {
      if !filter.matches(fp)? {
        continue;
      }
    }
    scanned += 1;
    let orig = match std::fs::read_to_string(fp) {
      Ok(t) => t,
      Err(e) if e.kind() == std::io::ErrorKind::InvalidData => continue,
      Err(e) => return Err(e.into()),
    };
    if !orig.contains("js_include") {
      continue;
    }
    let (updated, file_changes) = fix_include_titles_in_content(&orig, fp, opts, None)?;
    if file_changes.is_empty() || updated == orig {
      continue;
    }
    if !dry_run {
      std::fs::write(fp, &updated)?;
    }
    changed_files.push(fp.clone());
    all_changes.extend(file_changes);
  }
  let mut propagated: Vec<String> = Vec::new();
  if propagate_transitive && !changed_files.is_empty() && !dry_run {
    let roots: Vec<String> = match transitive_roots {
      Some(r) => r.to_vec(),
      None => dir_paths.to_vec(),
    };
    let touched = transformer::surgical_prefill_transitive(
      &roots,
      &changed_files,
      hugo_base_dir,
      &[],
      true,
      false,
      true,
      6,
      false,
    )?;
    propagated = touched.into_iter().collect();
    propagated.sort();
  }
  Ok(IncludeTitleFixReport {
    changed_files,
    changes: all_changes,
    propagated_files: propagated,
    scanned_files: scanned,
  })
}

/// Port of `audit_vp_include_titles_in_content`.
pub fn audit_vp_include_titles_in_content(
  content: &str,
  file_path: &str,
  vp_title: &str,
  vp_segment: &str,
  sarva_host_segment: &str,
) -> Result<(Vec<VpIncludeTitleViolation>, usize, usize)> {
  let norm_path = file_path.replace('\\', "/");
  if (!sarva_host_segment.is_empty() && !norm_path.contains(sarva_host_segment)) || !content.contains("js_include") {
    return Ok((Vec::new(), 0, 0));
  }
  let outer_divs = outermost_js_include_divs(content)?;
  if outer_divs.is_empty() {
    return Ok((Vec::new(), 0, 0));
  }
  let det_spans = common::get_top_level_detail_spans(content, true);
  let map = CharMap::new(content);
  let mut violations = Vec::new();
  let (mut checked, mut skipped) = (0usize, 0usize);
  for blk in &outer_divs {
    let attrs = seeker::parse_open_tag_attrs(&blk.open_tag);
    let url = get_attr(&attrs, "url").unwrap_or_default();
    let clean_url = url.split('#').next().unwrap_or("").split('?').next().unwrap_or("").to_string();
    if vp_segment.is_empty() || !clean_url.contains(vp_segment) {
      continue;
    }
    let in_details = det_spans.iter().any(|(ds, de)| *ds <= blk.start && blk.end <= *de);
    let quote_lvl = transformer::parse_quote_level(get_attr(&attrs, "quote").as_deref());
    if in_details || quote_lvl > 0 {
      skipped += 1;
      continue;
    }
    checked += 1;
    let title = get_attr(&attrs, "title");
    let it = get_attr(&attrs, "includetitle");
    if is_valid_vp_include_title(title.as_deref(), vp_title) && it.is_none() {
      continue;
    }
    let body = slice_chars(content, &map, blk.open_end, blk.close_start);
    let unit_id = extract_vp_include_id(title.as_deref(), &body, &clean_url, vp_title);
    let suggested = match &unit_id {
      Some(id) => format!("{vp_title} - {id}"),
      None => vp_title.to_string(),
    };
    let reason = if title.is_none() || title.as_deref() == Some("") {
      format!("MISSING_TITLE_IT_{}", it.as_deref().unwrap_or("NONE").to_uppercase())
    } else if it.is_some() {
      "HAS_INCLUDETITLE_ATTR".to_string()
    } else if let Some(t) = &title {
      let trimmed = t.trim();
      let has_id = vp_title_with_id_prefix_re(vp_title)
        .captures(trimmed)
        .ok()
        .flatten()
        .map(|caps| caps.get(0).map(|m| m.start() == 0 && m.end() == trimmed.len()).unwrap_or(false))
        .unwrap_or(false);
      if has_id {
        "VP_TITLE_HAS_INCIPIT".to_string()
      } else {
        "VP_TITLE_NON_STANDARD".to_string()
      }
    } else {
      "VP_TITLE_NON_STANDARD".to_string()
    };
    violations.push(VpIncludeTitleViolation {
      file_path: file_path.to_string(),
      url,
      reason,
      title,
      includetitle: it,
      suggested_title: suggested,
    });
  }
  Ok((violations, checked, skipped))
}

/// Port of `audit_vp_include_titles` (directory driver).
pub fn audit_vp_include_titles(
  dir_paths: &[String],
  file_name_filter: Option<&UrlFilter<'_>>,
  exclude_dir_names: &[&str],
  exclude_dir_prefixes: &[&str],
  vp_title: &str,
  vp_segment: &str,
  sarva_host_segment: &str,
) -> Result<VpIncludeTitleAuditReport> {
  let exclude_names: HashSet<String> = exclude_dir_names.iter().map(|s| s.to_string()).collect();
  let files = seeker::iter_markdown_files_pub(dir_paths, &exclude_names, exclude_dir_prefixes);
  let mut violations = Vec::new();
  let mut scanned = 0usize;
  let (mut checked_total, mut skipped_total) = (0usize, 0usize);
  for fp in &files {
    let norm_fp = fp.replace('\\', "/");
    if !sarva_host_segment.is_empty() && !norm_fp.contains(sarva_host_segment) {
      continue;
    }
    if let Some(filter) = file_name_filter {
      if !filter.matches(fp)? {
        continue;
      }
    }
    scanned += 1;
    let text = match std::fs::read_to_string(fp) {
      Ok(t) => t,
      Err(e) if e.kind() == std::io::ErrorKind::InvalidData => continue,
      Err(e) => return Err(e.into()),
    };
    if !text.contains("js_include") {
      continue;
    }
    let (v, c, s) = audit_vp_include_titles_in_content(&text, fp, vp_title, vp_segment, sarva_host_segment)?;
    violations.extend(v);
    checked_total += c;
    skipped_total += s;
  }
  Ok(VpIncludeTitleAuditReport {
    violations,
    scanned_files: scanned,
    checked_includes: checked_total,
    skipped_in_details_or_quoted: skipped_total,
  })
}
