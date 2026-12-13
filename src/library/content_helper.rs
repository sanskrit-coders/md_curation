//! Port of `md_curation.library.content_helper`.

use std::path::Path;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::error::{MdError, Result};
use crate::file::MdFile;
use crate::utils::text_utils;

/// Port of `copy_contents`. `detail_title` extraction uses the first
/// detail whose title matches (seeker `regex.match` semantics).
pub fn copy_contents(
  src_dir: &str,
  dest_dir: &str,
  detail_title: Option<&str>,
  dest_content_condition: Option<&dyn Fn(&str) -> bool>,
  create_missing_files: bool,
  dry_run: bool,
) -> Result<()> {
  let sub_path_to_reference = crate::library::arrangement::get_sub_path_to_reference_map(src_dir, None)?;
  let _ = sub_path_to_reference;
  let src_md_files = crate::library::get_md_files_from_path(src_dir, "**/*.md", None)?;
  let mut skipped_files: Vec<(String, String)> = Vec::new();
  let mut replaced_count = 0usize;
  for src_md_file in &src_md_files {
    let suffix_re = FancyRegex::new(&format!(r"{src_dir}/*(.+)")).unwrap();
    let path_suffix = suffix_re
      .captures(&src_md_file.file_path)?
      .and_then(|c| c.get(1).map(|g| g.as_str().to_string()))
      .unwrap_or_default();
    let mut dest_md_file = MdFile::new(format!("{dest_dir}/{path_suffix}"), None);
    let mut src_mut = src_md_file.clone();
    let (metadata_src, content_src) = src_mut.read()?;
    if !Path::new(&dest_md_file.file_path).exists() {
      if !create_missing_files {
        continue;
      }
      dest_md_file.dump_to_file(&metadata_src, "", dry_run, false)?;
    }
    let (_metadata_dest, content_dest) = dest_md_file.read()?;
    let score = text_utils::normalized_edit_distance(&content_dest, &content_src, false);
    if score == 0.0 {
      continue;
    }
    if let Some(cond) = dest_content_condition {
      if !cond(&content_dest) {
        let reg = |x: &str| x.replace('\n', " ");
        skipped_files.push((
          path_suffix.clone(),
          format!("{score}\n{}\n{}", reg(&content_src), reg(&content_dest)),
        ));
        continue;
      }
    }
    let new_content = match detail_title {
      Some(title) => {
        let detail = find_first_detail(&content_src, title)?;
        let Some(detail) = detail else {
          return Err(MdError::msg("'NoneType' object has no attribute 'content'"));
        };
        detail.content
      }
      None => content_src.clone(),
    };
    dest_md_file.replace_content_metadata(Some(&new_content), None, dry_run, false)?;
    replaced_count += 1;
  }
  let _ = (skipped_files.len(), replaced_count);
  Ok(())
}

fn find_first_detail(
  content: &str,
  title_pattern: &str,
) -> Result<Option<crate::content_processor::details::model::Detail>> {
  let re = FancyRegex::new(title_pattern)?;
  for block in crate::content_processor::details::common::parse_details(content, None, false, true, false, false)? {
    let Some(detail) = crate::content_processor::details::transformer::detail_from_block(&block) else { continue };
    let t = detail.title.clone().unwrap_or_default();
    if re.find(&t).ok().flatten().map(|m| m.start() == 0).unwrap_or(false) {
      return Ok(Some(detail));
    }
  }
  let _ = Regex::new("").unwrap();
  Ok(None)
}
