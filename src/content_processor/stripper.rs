//! Port of `md_curation.content_processor.stripper`.

use regex::Regex;

use crate::brahmic;
use crate::content_processor::details::common;
use crate::utils::{patterns, text_utils};
use crate::Result;

/// Remove markup/footnotes/headings/comments, leaving comparison text.
pub fn remove_non_content_text(content: &str, remove_parenthized_text: bool) -> Result<String> {
  let mut content = format!("\n{content}\n\n");
  content = common::transform_top_level_details(
    &content,
    None,
    Some(&|_t: &str| String::new()),
    None,
    false,
    true,
  )?;
  content = Regex::new(r"<[^>\n]+?>").unwrap().replace_all(&content, "").into_owned();
  content = fancy_regex::Regex::new(patterns::FOOTNOTE_DEFINITION)
    .unwrap()
    .replace_all(&content, "")
    .into_owned();
  content = Regex::new(r"\[\^.+?\]").unwrap().replace_all(&content, "").into_owned();
  content = Regex::new(r"\n#.+?\n").unwrap().replace_all(&content, "\n").into_owned();
  content = Regex::new(r"\n> +").unwrap().replace_all(&content, "\n").into_owned();
  content = Regex::new(patterns::JS_COMMENTS).unwrap().replace_all(&content, "").into_owned();
  if remove_parenthized_text {
    content = Regex::new(r"\(.+?\)").unwrap().replace_all(&content, "").into_owned();
  }
  content = Regex::new(r"[\d०-९]+\s*$").unwrap().replace_all(&content, "").into_owned();
  content = Regex::new(r"^\n").unwrap().replace_all(&content, "").into_owned();
  content = Regex::new(r"\n\n$").unwrap().replace_all(&content, "").into_owned();
  Ok(content)
}

/// Comparison text: numerals removed, markup stripped (via the
/// metadata_helper.title_from_text pipeline), reduced to a long title.
pub fn get_comparison_text(text: &str) -> Result<String> {
  let text = brahmic::remove_numerals(text, "devanagari");
  // metadata_helper.title_from_text first runs remove_non_content_text.
  let text = remove_non_content_text(&text, true)?;
  let title = text_utils::title_from_text(&text, 40, Some(1000), true, None, Some("devanagari"))?;
  Ok(title.unwrap_or_default().trim().to_string())
}
