//! Port of `md_curation.content_processor.details.model` (legacy `Detail`).
//!
//! `to_soup` / `from_soup_tag` operate on BeautifulSoup tags and live in
//! the Python shell; the pure string logic is here.

use crate::error::{MdError, Result};

#[derive(Debug, Clone, PartialEq)]
pub struct Detail {
  pub title: Option<String>,
  pub content: String,
}

impl Detail {
  pub fn new(title: Option<String>, content: String) -> Self {
    Self { title, content }
  }

  pub fn to_md_html(&self, attributes_str: Option<&str>) -> Result<String> {
    let title = match &self.title {
      None => "Misc Detail",
      Some(t) => t.as_str(),
    };
    let attrs = match attributes_str {
      Some(a) => a.to_string(),
      None => {
        // Python: self.title == "मूलम् (वचनम्)" or self.title.startswith("विश्वास-प्रस्तुतिः")
        // (raises AttributeError when title is None.)
        match &self.title {
          None => {
            return Err(MdError::msg(
              "'NoneType' object has no attribute 'startswith'".to_string(),
            ))
          }
          Some(t) if t == "मूलम् (वचनम्)" || t.starts_with("विश्वास-प्रस्तुतिः") => "open".to_string(),
          _ => String::new(),
        }
      }
    };
    let attrs_part = if attrs.trim() != "" { format!(" {attrs}") } else { String::new() };
    Ok(format!(
      "<details{attrs_part}><summary>{title}</summary>\n\n{}\n</details>",
      self.content.trim()
    ))
  }
}

impl std::fmt::Display for Detail {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    write!(f, "{}: {}", self.title.as_deref().unwrap_or("None"), self.content)
  }
}
