//! Markdown curation toolkit (Rust implementation).
//!
//! The Python package of the same name is (for the ported modules) a thin
//! shell over this crate via the PyO3 bindings in the `python/` workspace
//! member. Transliteration is provided by the companion `sanscript` crate
//! (via `curation_utils` for OPTITRANS emission and script detection).
//!
//! Phase 2 (still Python in the repo): the commentary aligners/mergers
//! under `content_processor/commentary` other than `helper`.

pub mod brahmic;
pub mod charmap;
pub mod content_processor;
pub mod error;
pub mod file;
pub mod library;
pub mod sanskrit_text;
pub mod table_to_spreadsheet;
pub mod transliteration;
pub mod utils;

pub use error::{MdError, Result};

/// Port of `md_curation.markdownify_plain_text`.
pub fn markdownify_plain_text(text_in: &str) -> String {
  use fancy_regex::Regex as FR;
  let text = text_in.trim();
  let text = FR::new(r"(?<=\S) *\n").unwrap().replace_all(text, "  \n").into_owned();
  let text = FR::new(r"(?m)^ +").unwrap().replace_all(&text, "").into_owned();
  let text = FR::new(r"(?m)^ +$").unwrap().replace_all(&text, "").into_owned();
  text
}

/// Port of `md_curation.unmarkdownify_linebreaks`.
pub fn unmarkdownify_linebreaks(text_in: &str) -> String {
  let lines = text_in.replace("\r\n", "\n");
  let trimmed = lines.trim();
  trimmed.lines().map(|l| l.trim_end()).collect::<Vec<_>>().join("\n")
}
