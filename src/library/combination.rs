//! Port of `md_curation.library.combination` (own functions; the
//! multi_merger re-exports live in the Python shell against the
//! still-Python commentary.multi_merger module, phase 2).

use std::collections::HashMap;
use std::path::Path;

use fancy_regex::Regex as FancyRegex;
use indexmap::IndexMap;
use regex::Regex;

use crate::content_processor::details::model::Detail;
use crate::content_processor::include::model::{Include, IncludeTitle};
use crate::error::Result;
use crate::file::MdFile;
use crate::library::metadata_helper;
use crate::transliteration;

fn dirname_of(path: &str) -> String {
  Path::new(path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

fn basename_of(path: &str) -> String {
  Path::new(path).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

fn join(dir: &str, name: &str) -> String {
  if name.starts_with('/') {
    name.to_string()
  } else if dir.is_empty() {
    name.to_string()
  } else {
    format!("{}/{}", dir.trim_end_matches('/'), name)
  }
}

pub enum SourceFnames {
  List(Vec<String>),
  Pattern(String),
}

/// Port of `combine_select_files_in_dir`.
pub fn combine_select_files_in_dir(
  md_file: &mut MdFile,
  source_fnames: &SourceFnames,
  title_format: &str,
  dry_run: bool,
) -> Result<()> {
  let dir_path = dirname_of(&md_file.file_path);
  let listdir: Vec<String> = std::fs::read_dir(&dir_path)?
    .flatten()
    .map(|e| e.file_name().to_string_lossy().into_owned())
    .collect();
  let source_mds: Vec<MdFile> = match source_fnames {
    SourceFnames::List(names) => names
      .iter()
      .filter(|x| listdir.contains(x))
      .map(|x| MdFile::new(join(&dir_path, x), None))
      .collect(),
    SourceFnames::Pattern(pat) => {
      let re = FancyRegex::new(pat)?;
      listdir
        .iter()
        .filter(|x| {
          re.captures(x)
            .ok()
            .flatten()
            .map(|c| {
              let m = c.get(0).unwrap();
              m.start() == 0 && m.end() == x.chars().count()
            })
            .unwrap_or(false)
        })
        .map(|x| MdFile::new(join(&dir_path, x), None))
        .collect()
    }
  };
  let mut last = source_mds.last().cloned().ok_or_else(|| crate::MdError::msg("list index out of range"))?;
  let mut title = last.get_title(false, true, None)?.unwrap_or_default();
  title = Regex::new("[Pp]art.+$").unwrap().replace_all(&title, "").into_owned();
  // Python calls set_title without dry_run (always writes).
  md_file.set_title(&title, true, false)?;
  md_file.append_content_from_mds(&source_mds, title_format, dry_run)?;
  if !dry_run {
    for source_md in &source_mds {
      std::fs::remove_file(&source_md.file_path)?;
    }
  }
  let _ = &mut last;
  Ok(())
}

/// Port of `combine_parts`.
pub fn combine_parts(dir_path: &str, pattern: &str, dry_run: bool) -> Result<()> {
  let re = FancyRegex::new(pattern)?;
  let mut file_to_parts: IndexMap<String, HashMap<i64, String>> = IndexMap::new();
  for entry in std::fs::read_dir(dir_path)? {
    let fname = entry?.file_name().to_string_lossy().into_owned();
    if let Some(caps) = re.captures(&fname)? {
      let name = caps.name("name").map(|g| g.as_str().to_string()).unwrap_or_default();
      let part_id: i64 = caps
        .name("part_id")
        .map(|g| g.as_str().trim().parse().unwrap_or(0))
        .unwrap_or(0);
      file_to_parts.entry(name).or_default().insert(part_id, fname);
    }
  }
  for (base_fname, part_dict) in file_to_parts.iter() {
    let mut keys: Vec<i64> = part_dict.keys().copied().collect();
    keys.sort();
    let fnames: Vec<String> = keys.iter().map(|k| part_dict[k].clone()).collect();
    let mut md_file = MdFile::new(join(dir_path, &format!("{base_fname}.md")), None);
    combine_select_files_in_dir(&mut md_file, &SourceFnames::List(fnames), "## %s\n", dry_run)?;
  }
  Ok(())
}

/// Port of `combine_files_in_dir`.
pub fn combine_files_in_dir(md_file: &mut MdFile, title_format: &str, dry_run: bool) -> Result<()> {
  let dir_path = dirname_of(&md_file.file_path);
  let mut names: Vec<String> = std::fs::read_dir(&dir_path)?
    .flatten()
    .map(|e| e.file_name().to_string_lossy().into_owned())
    .collect();
  names.sort();
  let self_base = basename_of(&md_file.file_path);
  let source_mds: Vec<MdFile> = names
    .into_iter()
    .filter(|x| {
      x.ends_with(".md") && x != &self_base && Path::new(&join(&dir_path, x)).is_file()
    })
    .map(|x| MdFile::new(join(&dir_path, &x), None))
    .collect();
  md_file.append_content_from_mds(&source_mds, title_format, dry_run)?;
  if !dry_run {
    for source_md in &source_mds {
      std::fs::remove_file(&source_md.file_path)?;
    }
  }
  Ok(())
}

/// Port of `combine_to_details`.
#[allow(clippy::too_many_arguments)]
pub fn combine_to_details(
  source_paths_or_content: &[String],
  dest_path: &str,
  source_path_to_title: Option<&HashMap<String, String>>,
  mode: &str,
  default_script: &str,
  dravidian_titles: bool,
  dry_run: bool,
) -> Result<()> {
  let mut final_content_map: IndexMap<String, String> = IndexMap::new();
  let mut final_metadata_map: IndexMap<String, serde_json::Map<String, serde_json::Value>> = IndexMap::new();
  let mut ready_content: Option<String> = None;
  for source_path in source_paths_or_content {
    if let Some(rest) = source_path.strip_prefix("CONTENT:") {
      ready_content = Some(rest.to_string());
      continue;
    }
    let index_md_path = join(source_path, "_index.md");
    let title: String = if Path::new(&index_md_path).exists() {
      let mut mf = MdFile::new(index_md_path, None);
      let (metadata, _) = mf.read()?;
      let t = match metadata.get("title") {
        Some(v) => crate::file::py_str_value(v),
        None => return Err(crate::MdError::msg("KeyError: 'title'")),
      };
      t.strip_prefix('+').map(|s| s.to_string()).unwrap_or(t)
    } else if let Some(map) = source_path_to_title {
      match map.get(source_path) {
        Some(t) => t.clone(),
        None => transliteration::transliterate(&basename_of(source_path), "optitrans", default_script)?,
      }
    } else {
      let _ = dravidian_titles;
      transliteration::transliterate(&basename_of(source_path), "optitrans", default_script)?
    };
    let md_files = crate::library::get_md_files_from_path(source_path, "**/*.md", None)?;
    for md_file in &md_files {
      let mut subpath = md_file.file_path.replace(source_path, "");
      if let Some(rest) = subpath.strip_prefix('/') {
        subpath = rest.to_string();
      }
      let mut mf = md_file.clone();
      let (metadata, content) = mf.read()?;
      if !content.trim().is_empty() {
        if let Some(rc) = &ready_content {
          final_content_map.entry(subpath.clone()).or_default().push_str(&format!("\n{rc}\n"));
        }
        let detail = Detail::new(Some(title.clone()), content.clone());
        let html = detail.to_md_html(None)?;
        final_content_map.entry(subpath.clone()).or_default().push_str(&format!("\n{html}\n"));
      }
      let entry = final_metadata_map.entry(subpath.clone()).or_default();
      for (key, value) in &metadata {
        entry.entry(key.clone()).or_insert_with(|| value.clone());
      }
    }
    ready_content = None;
  }
  let mut subpaths: Vec<String> = final_metadata_map.keys().cloned().collect();
  subpaths.sort();
  for subpath in subpaths {
    let mut md_file = MdFile::new(join(dest_path, &subpath), None);
    let mut metadata = final_metadata_map.get(&subpath).cloned().unwrap_or_default();
    let mut content = final_content_map.get(&subpath).cloned().unwrap_or_default();
    if Path::new(&md_file.file_path).exists() {
      let (mut metadata_init, content_init) = md_file.read()?;
      if mode == "prepend" {
        for (k, v) in std::mem::take(&mut metadata_init) {
          metadata.insert(k, v);
        }
        content = format!("{content}\n\n{content_init}");
      }
    }
    md_file.dump_to_file(&metadata, &content, dry_run, false)?;
  }
  Ok(())
}

/// Port of `make_full_text_md`.
pub fn make_full_text_md(
  source_dir: &str,
  omit_pattern: Option<&str>,
  overwrite: bool,
  dry_run: bool,
) -> Result<Option<String>> {
  let mut content = String::new();
  let mut title = "पूर्णपाठः".to_string();
  let mut rel_url = "../".to_string();
  let mut num_md_files = 0usize;
  let index_md_path = join(source_dir, "_index.md");
  if Path::new(&index_md_path).exists() {
    let mut index_md = MdFile::new(index_md_path, None);
    let (index_meta, _) = index_md.read()?;
    let index_title = match index_meta.get("title") {
      Some(v) => crate::file::py_str_value(v),
      None => return Err(crate::MdError::msg("KeyError: 'title'")),
    };
    title = format!("{index_title} ({title})");
    content = format!(
      "{content}\n\n{}",
      Include {
        url: rel_url.trim().to_string(),
        h1_level: Some(crate::content_processor::include::model::IncludeH1Level::Int(0)),
        include_title: Some(IncludeTitle::Bool(false)),
        ..Default::default()
      }
      .to_html_str()
    );
    num_md_files += 1;
  }
  let omit_re = match omit_pattern {
    Some(p) => Some(FancyRegex::new(p)?),
    None => None,
  };
  let mut subfiles: Vec<String> = std::fs::read_dir(source_dir)?
    .flatten()
    .map(|e| e.file_name().to_string_lossy().into_owned())
    .collect();
  subfiles.sort();
  for subfile in subfiles {
    let subfile_path = join(source_dir, &subfile);
    if let Some(re) = &omit_re {
      if re.find(&subfile_path).ok().flatten().is_some() {
        continue;
      }
    }
    let mut sub_md_file_path: String;
    if Path::new(&subfile_path).is_dir() {
      if !["images", "aMshaH", "aMshAH", "angAni"].contains(&subfile.as_str()) {
        let md_file_path = join(&subfile_path, "full.md");
        sub_md_file_path = join(&subfile, "full.md");
        if overwrite || !Path::new(&md_file_path).exists() {
          make_full_text_md(&subfile_path, omit_pattern, overwrite, dry_run)?;
        }
      } else {
        continue;
      }
    } else {
      if subfile == "full.md" || subfile == "_index.md" || !subfile.ends_with(".md") {
        continue;
      }
      sub_md_file_path = subfile.clone();
    }
    num_md_files += 1;
    rel_url = format!(
      "../{}",
      Regex::new(r"\.md").unwrap().replace_all(&sub_md_file_path, "/")
    );
    content = format!(
      "{content}\n\n{}",
      Include {
        url: rel_url.trim().to_string(),
        h1_level: Some(crate::content_processor::include::model::IncludeH1Level::Int(1)),
        include_title: Some(IncludeTitle::Bool(true)),
        ..Default::default()
      }
      .to_html_str()
    );
  }
  let _ = metadata_helper::title_from_text("", 0, None, None, true, None);
  if num_md_files > 0 {
    let full_md_path = join(source_dir, "full.md");
    let mut full_md = MdFile::new(full_md_path.clone(), None);
    let mut metadata = serde_json::Map::new();
    metadata.insert("title".to_string(), serde_json::Value::String(title));
    full_md.dump_to_file(&metadata, &content, dry_run, false)?;
    let parent_dir = Path::new(&full_md_path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    crate::content_processor::include::transformer::prefill_includes(
      &parent_dir,
      Some(&|p: &Path| {
        p.file_name().map(|n| n.to_string_lossy().into_owned()) != Some("full.md".to_string())
      }),
      dry_run,
      "/home/vvasuki/gitland/vishvAsa",
      true,
      0,
    )?;
    crate::content_processor::include::transformer::prefill_includes(&full_md_path, None, dry_run, "/home/vvasuki/gitland/vishvAsa", false, 0)?;
    let mut full_md2 = MdFile::new(full_md_path.clone(), None);
    let (meta2, content2) = full_md2.read()?;
    let fixed = crate::content_processor::replace_texts_content(&content2, &[r" \(पूर्णपाठः\)".to_string()], "")?;
    full_md2.replace_content_metadata(Some(&fixed), Some(&meta2), dry_run, false)?;
    Ok(Some(full_md_path))
  } else {
    Ok(None)
  }
}
