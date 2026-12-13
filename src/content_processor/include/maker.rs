//! Port of `md_curation.content_processor.include.maker`.

use std::path::Path;

use fancy_regex::Regex as FancyRegex;

use crate::content_processor::include::model::{Include, IncludeH1Level};
use crate::error::Result;
use crate::file::MdFile;
use crate::library::metadata_helper as md_helper;
use crate::transliteration;

/// Port of `static_include_path_maker`.
pub fn static_include_path_maker(
  title: &str,
  original_path: &str,
  path_replacements: &[(String, String)],
  use_preexisting_file_with_prefix: bool,
) -> Result<String> {
  let mut include_path = original_path.to_string();
  for (key, value) in path_replacements {
    let re = FancyRegex::new(key)?;
    let repl = crate::content_processor::footnote::helper::convert_py_replacement(value);
    include_path = re.replace_all(&include_path, repl.as_str()).into_owned();
  }
  if include_path.ends_with(".md") {
    return Ok(include_path);
  }
  let mut dest_basename = curation_utils::file_helper::get_storage_name(title, None, Some(50), "yes", true)?;
  if use_preexisting_file_with_prefix && Path::new(&include_path).exists() {
    let mut similar: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(&include_path)? {
      let name = entry?.file_name().to_string_lossy().into_owned();
      if name.starts_with(&dest_basename) {
        similar.push(name);
      }
    }
    if !similar.is_empty() {
      dest_basename = similar[0].replace(".md", "");
    }
  }
  Ok(format!("{include_path}/{dest_basename}.md"))
}

/// Port of `vishvAsa_include_maker` (None when the file does not exist).
pub fn vishvAsa_include_maker(
  file_path: &str,
  h1_level: Option<IncludeH1Level>,
  classes: Option<Vec<String>>,
  title: Option<&str>,
  extra_attributes: Option<&str>,
) -> Option<String> {
  if !Path::new(file_path).exists() {
    return None;
  }
  let url = file_path
    .replace("/home/vvasuki/gitland/vishvAsa/", "/")
    .replace("/static/", "/");
  Some(
    Include {
      url,
      h1_level,
      classes,
      title: title.map(|s| s.to_string()),
      extra_attributes: extra_attributes.unwrap_or("").to_string(),
      ..Default::default()
    }
    .to_html_str(),
  )
}

/// Port of `init_word_title_maker`.
pub fn init_word_title_maker(text_matched: &str, index: usize, _file_title: &str) -> Result<Option<String>> {
  md_helper::title_from_text(text_matched, 2, None, Some(&format!("{:02}", index + 1)), true, Some("devanagari"))
}

/// Callbacks for `migrate_and_replace_texts`.
pub struct MigrateCallbacks<'a> {
  pub replacement_maker: &'a dyn Fn(&str, Option<&str>) -> String,
  pub migrated_text_processor: Option<&'a dyn Fn(&str) -> String>,
  pub destination_path_maker: &'a dyn Fn(&str, &str) -> Option<String>,
  pub title_maker: &'a dyn Fn(&str, usize, &str) -> Result<String>,
}

/// Port of `migrate_and_replace_texts`.
pub fn migrate_and_replace_texts(
  md_file: &mut MdFile,
  text_patterns: &[String],
  callbacks: &MigrateCallbacks<'_>,
  migration_mode: &str,
  dry_run: bool,
) -> Result<()> {
  let (metadata, content0) = md_file.read()?;
  let file_title = match metadata.get("title") {
    Some(v) => crate::file::py_str_value(v),
    None => return Err(crate::MdError::msg("KeyError: 'title'")),
  };
  let mut content = format!("\n{content0}");
  // Collect matches per pattern (in pattern order), like the Python.
  let mut matches: Vec<String> = Vec::new();
  for pattern in text_patterns {
    let re = FancyRegex::new(pattern)?;
    let mut pos = 0usize;
    while pos < content.len() {
      let Some(m) = re.find_from_pos(&content, pos)? else { break };
      matches.push(m.as_str().to_string());
      pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
    }
  }
  for (index, text_matched) in matches.iter().enumerate() {
    let mut text = text_matched.trim().to_string();
    if let Some(processor) = callbacks.migrated_text_processor {
      text = processor(&text);
    }
    let title = (callbacks.title_maker)(text_matched, index, &file_title)?;
    let text_path = (callbacks.destination_path_maker)(&title, &md_file.file_path.clone());
    if let Some(text_path) = &text_path {
      let mut dest = MdFile::new(text_path.clone(), None);
      if Path::new(&dest.file_path).exists() {
        if migration_mode == "append" {
          let existing = dest.read()?.1;
          let new_content = format!("{existing}\n\n{text}");
          dest.replace_content_metadata(Some(&new_content), None, dry_run, false)?;
        } else {
          dest.replace_content_metadata(Some(&text), None, dry_run, false)?;
        }
      } else {
        let mut meta = serde_json::Map::new();
        meta.insert("title".to_string(), serde_json::Value::String(title.clone()));
        dest.dump_to_file(&meta, &text, dry_run, false)?;
      }
    }
    let include_text = (callbacks.replacement_maker)(text_matched, text_path.as_deref());
    let needle = text_matched.trim();
    if let Some(pos) = content.find(needle) {
      content = format!(
        "{}{}\n{}",
        &content[..pos],
        include_text,
        &content[pos + needle.len()..]
      );
    }
  }
  md_file.replace_content_metadata(Some(&content), None, dry_run, false)
}

/// Port of `make_alt_include` returning the div HTML (the Python returns
/// a BeautifulSoup tag; the shell wraps this string into a tag).
pub fn make_alt_include_html(
  url: &str,
  file_path: &str,
  target_dir: &str,
  h1_level: Option<IncludeH1Level>,
  source_dir: &str,
  classes: Option<Vec<String>>,
  title: Option<&str>,
) -> Result<Option<String>> {
  let alt_file_path = file_path.replace(source_dir, target_dir);
  let alt_url = url.replace(source_dir, target_dir);
  let mut title_owned: Option<String> = title.map(|s| s.to_string());
  if title_owned.is_none() {
    let pattern = format!("{target_dir}/.+");
    let re = FancyRegex::new(&pattern)?;
    let index_file_path = re
      .replace(&alt_file_path, format!("{target_dir}/_index.md").as_str())
      .into_owned();
    if Path::new(&index_file_path).exists() {
      let mut mf = MdFile::new(index_file_path, None);
      title_owned = mf.get_title(false, true, None)?;
    }
    if title_owned.is_none() {
      title_owned = Some(transliteration::transliterate(target_dir, "optitrans", "devanagari")?);
    }
  }
  if Path::new(&alt_file_path).exists() {
    let html = Include {
      url: alt_url,
      h1_level,
      classes,
      title: title_owned,
      ..Default::default()
    }
    .to_html_str();
    Ok(Some(format!("<body>{html}</body>")))
  } else {
    Ok(None)
  }
}
