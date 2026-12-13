//! Port of `md_curation.library` core functions (bulk file listing and
//! related helpers). `apply_function` itself lives in the Python shell
//! (it introspects Python callables); see `md_curation/library/__init__.py`.

pub mod arrangement;
pub mod combination;
pub mod content_helper;
pub mod metadata_helper;

use std::path::{Path, PathBuf};

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::error::{MdError, Result};
use crate::file::MdFile;
use crate::transliteration;

/// Sorted MdFiles under `dir_path` matching `file_pattern` (glob),
/// optionally filtered (the filter receives each candidate path).
pub fn get_md_files_from_path(
  dir_path: &str,
  file_pattern: &str,
  file_name_filter: Option<&dyn Fn(&Path) -> bool>,
) -> Result<Vec<MdFile>> {
  let mut paths = curation_utils::file_helper::glob_paths(Path::new(dir_path), file_pattern)
    .map_err(MdError::from)?;
  if let Some(filter) = file_name_filter {
    paths.retain(|p| filter(p));
  }
  paths.sort();
  paths.retain(|p| p.is_file());
  Ok(paths.into_iter().map(|p| MdFile::new(p.to_string_lossy().into_owned(), None)).collect())
}

/// Audio embed URLs from the given files (frontmatter-stripped content).
pub fn get_audio_file_urls(md_files: &mut [MdFile]) -> Result<Vec<String>> {
  let re = Regex::new(r#"<div class="audioEmbed".+ src="([^"]+)""#).unwrap();
  let mut out = Vec::new();
  for md_file in md_files.iter_mut() {
    let (_, content) = md_file.read()?;
    if let Some(caps) = re.captures(&content) {
      let m = caps.get(0).unwrap();
      if m.start() == 0 {
        out.push(caps.get(1).unwrap().as_str().to_string());
      }
    }
  }
  Ok(out)
}

/// Relative paths of files under `dir_path` whose content matches.
pub fn list_matching_files(
  dir_path: &str,
  content_condition: Option<&dyn Fn(&str) -> bool>,
  file_pattern: &str,
  file_name_filter: Option<&dyn Fn(&Path) -> bool>,
) -> Result<Vec<String>> {
  let md_files = get_md_files_from_path(dir_path, file_pattern, file_name_filter)?;
  let mut matches = Vec::new();
  for md_file in &md_files {
    let mut mf = md_file.clone();
    let (_, content) = mf.read()?;
    if content_condition.map(|f| f(&content)).unwrap_or(true) {
      matches.push(md_file.file_path.replace(dir_path, ""));
    }
  }
  Ok(matches)
}

/// (path, detail count) for files whose matching-detail count differs
/// from `expected_detail_count` (skips `_index.md` files).
pub fn list_files_with_missing_details(
  src_dir: &str,
  detail_title: &str,
  expected_detail_count: usize,
) -> Result<Vec<(String, usize)>> {
  let src_md_files = get_md_files_from_path(src_dir, "**/*.md", None)?;
  let re = FancyRegex::new(detail_title)?;
  let mut files = Vec::new();
  for src_md_file in &src_md_files {
    if src_md_file.file_path.ends_with("_index.md") {
      continue;
    }
    let mut mf = src_md_file.clone();
    let (_, content) = mf.read()?;
    let mut count = 0usize;
    for block in crate::content_processor::details::common::parse_details(&content, None, false, true, false, false)? {
      let Some(detail) = crate::content_processor::details::transformer::detail_from_block(&block) else { continue };
      let t = detail.title.unwrap_or_default();
      if re.find(&t).ok().flatten().map(|m| m.start() == 0).unwrap_or(false) {
        count += 1;
      }
    }
    if count != expected_detail_count {
      files.push((src_md_file.file_path.clone(), count));
    }
  }
  files.sort();
  Ok(files)
}

/// Port of `make_per_src_folder_content_files` (with the upstream
/// `transliteration_target` kwarg bug fixed to `dest_script`).
pub fn make_per_src_folder_content_files(
  dest_path: &str,
  main_source_path: &str,
  aux_source_list: &[String],
  source_script: &str,
  h1_level: i64,
  dry_run: bool,
) -> Result<()> {
  let md_files = get_md_files_from_path(main_source_path, "**/*.md", None)?;
  let mut dest_file_path_to_source_paths: indexmap::IndexMap<String, Vec<String>> = indexmap::IndexMap::new();
  for md_file in &md_files {
    let dir = Path::new(&md_file.file_path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let dest_file_path = format!("{}.md", dir.replace(main_source_path, dest_path));
    dest_file_path_to_source_paths.entry(dest_file_path).or_default().push(md_file.file_path.clone());
  }
  let main_source_dir = Path::new(main_source_path).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
  for (dest_file_path, main_source_paths) in dest_file_path_to_source_paths.iter() {
    let mut md_file = MdFile::new(dest_file_path.clone(), None);
    let mut content = String::new();
    for main_source in main_source_paths {
      if let Some(include_line) = super::content_processor::include::maker::vishvAsa_include_maker(
        main_source,
        Some(crate::content_processor::include::model::IncludeH1Level::Int(h1_level)),
        None,
        Some("FILE_TITLE"),
        None,
      ) {
        content = format!("{content}\n\n{include_line}");
      }
      for aux_source in aux_source_list {
        let aux_path = crate::content_processor::include::seeker::normpath(&main_source.replace(&main_source_dir, aux_source));
        if Path::new(&aux_path).exists() {
          let title = transliteration::transliterate(aux_source, "optitrans", source_script)?;
          if let Some(include_line) = super::content_processor::include::maker::vishvAsa_include_maker(
            &aux_path,
            Some(crate::content_processor::include::model::IncludeH1Level::Int(h1_level + 1)),
            Some(vec!["collapsed".to_string()]),
            Some(&title),
            None,
          ) {
            content = format!("{content}\n{include_line}");
          }
        }
      }
      let title = metadata_helper::get_title_from_filename(dest_file_path, Some(source_script), None)?;
      let mut metadata = serde_json::Map::new();
      metadata.insert("title".to_string(), serde_json::Value::String(title));
      md_file.dump_to_file(&metadata, &content, dry_run, false)?;
    }
  }
  arrangement::fix_index_files(dest_path, crate::file::FrontmatterType::Toml, Some(source_script), false, dry_run)
}

/// Port of `import_md_recursive` (via the `pandoc` binary; the Python
/// original called a nonexistent `MdFile.import_with_pandoc`).
pub fn import_md_recursive(
  source_dir: &str,
  file_extension: &str,
  source_format: Option<&str>,
  dry_run: bool,
) -> Result<()> {
  let source_format = source_format.unwrap_or(file_extension);
  let pattern = format!("**/*.{file_extension}");
  let mut source_paths = curation_utils::file_helper::glob_paths(Path::new(source_dir), &pattern)
    .map_err(MdError::from)?;
  source_paths.sort();
  for source_path in source_paths {
    let source_str = source_path.to_string_lossy().into_owned();
    let md_path_raw = source_str.replace(&format!(".{file_extension}"), ".md");
    let md_path = curation_utils::file_helper::clean_file_path(&md_path_raw);
    if Path::new(&md_path).exists() {
      continue;
    }
    let mut md_file = MdFile::new(md_path.clone(), Some(crate::file::FrontmatterType::Toml));
    if dry_run {
      continue;
    }
    let output = std::process::Command::new("pandoc")
      .arg("--from")
      .arg(source_format)
      .arg("--to")
      .arg("markdown")
      .arg(&source_str)
      .output()
      .map_err(|e| MdError::msg(format!("pandoc invocation failed: {e}")))?;
    if !output.status.success() {
      return Err(MdError::msg(format!(
        "pandoc failed for {source_str}: {}",
        String::from_utf8_lossy(&output.stderr)
      )));
    }
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    md_file.dump_to_file(&serde_json::Map::new(), &text, dry_run, false)?;
  }
  Ok(())
}

#[allow(dead_code)]
fn _paths_ref(_p: &PathBuf) {}
