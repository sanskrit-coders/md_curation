//! Crate-wide error type.

use std::io;

#[derive(Debug, thiserror::Error)]
pub enum MdError {
  #[error(transparent)]
  Io(#[from] io::Error),
  #[error(transparent)]
  CurationUtils(#[from] curation_utils::file_helper::FileHelperError),
  #[error(transparent)]
  Transliteration(#[from] curation_utils::transliteration::TransliterationError),
  #[error("{0}")]
  Message(String),
  #[error("Unterminated TOML frontmatter block (missing closing '+++').")]
  UnterminatedFrontmatter,
}

impl MdError {
  pub fn msg(s: impl Into<String>) -> Self {
    MdError::Message(s.into())
  }
}

pub type Result<T> = std::result::Result<T, MdError>;

impl From<toml::de::Error> for MdError {
  fn from(e: toml::de::Error) -> Self {
    MdError::Message(e.to_string())
  }
}

impl From<toml::ser::Error> for MdError {
  fn from(e: toml::ser::Error) -> Self {
    MdError::Message(e.to_string())
  }
}

impl From<serde_yaml::Error> for MdError {
  fn from(e: serde_yaml::Error) -> Self {
    MdError::Message(e.to_string())
  }
}

impl From<regex::Error> for MdError {
  fn from(e: regex::Error) -> Self {
    MdError::Message(e.to_string())
  }
}

impl From<fancy_regex::Error> for MdError {
  fn from(e: fancy_regex::Error) -> Self {
    MdError::Message(e.to_string())
  }
}
