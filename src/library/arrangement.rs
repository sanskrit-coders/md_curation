//! Port of `md_curation.library.arrangement` (tree renames/migrations).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use fancy_regex::Regex as FancyRegex;
use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value as JsonValue;

use crate::content_processor::include::model::{Include, IncludeTitle};
use crate::content_processor::include::seeker::normpath;
use crate::error::{MdError, Result};
use crate::file::{FrontmatterType, MdFile};
use crate::library::metadata_helper;
use crate::transliteration;

/// Walk up from `md_file` looking for the containing `_index.md`.
pub fn get_parent_md(md_file: &MdFile) -> Option<MdFile> {
  let path = Path::new(&md_file.file_path);
  let basename = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
  let parent_dir = if basename == "_index.md" {
    path.parent().and_then(|p| p.parent()).map(|p| p.to_path_buf())
  } else {
    path.parent().map(|p| p.to_path_buf())
  }?;
  let candidate = parent_dir.join("_index.md");
  if candidate.exists() {
    Some(MdFile::new(candidate.to_string_lossy().into_owned(), None))
  } else {
    None
  }
}

fn listdir_sorted(dir: &str) -> Result<Vec<String>> {
  let mut names: Vec<String> = Vec::new();
  for entry in std::fs::read_dir(dir)? {
    names.push(entry?.file_name().to_string_lossy().into_owned());
  }
  names.sort();
  Ok(names)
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

/// Python negative-index semantics for `s[-n]` (n=0 gives s[0]).
fn py_index_from_end(s: &[char], n: usize) -> Option<char> {
  if n == 0 {
    s.first().copied()
  } else if n <= s.len() {
    Some(s[s.len() - n])
  } else {
    None
  }
}

fn py_slice(s: &str, start: Option<i64>, end: Option<i64>) -> String {
  let chars: Vec<char> = s.chars().collect();
  let len = chars.len() as i64;
  let norm = |idx: i64, default: i64| -> usize {
    let v = if idx < 0 { len + idx } else { idx };
    v.clamp(0, len) as usize
  };
  let st = start.map(|i| norm(i, 0)).unwrap_or(0);
  let en = end.map(|i| norm(i, len)).unwrap_or(chars.len());
  if st >= en {
    String::new()
  } else {
    chars[st..en].iter().collect()
  }
}

/// Port of `defolderify_single_md_dirs`.
pub fn defolderify_single_md_dirs(dir_path: &str, dry_run: bool) -> Result<()> {
  let dir_path_trimmed = dir_path.trim_end_matches('/').to_string();
  let contents = listdir_sorted(&dir_path_trimmed)?;
  for name in &contents {
    let subpath = join(&dir_path_trimmed, name);
    if Path::new(&subpath).is_dir() {
      defolderify_single_md_dirs(&subpath, dry_run)?;
    }
  }
  if contents.len() != 1 {
    return Ok(());
  }
  if contents[0] != "_index.md" {
    return Ok(());
  }
  let index_file_path = join(&dir_path_trimmed, &contents[0]);
  let dest_file_path = format!("{dir_path_trimmed}.md");
  if !dry_run {
    std::fs::rename(&index_file_path, &dest_file_path)?;
    let mut md_file = MdFile::new(dest_file_path.clone(), None);
    let (metadata, _) = md_file.read()?;
    let title_value = metadata
      .get("title")
      .ok_or_else(|| MdError::msg("KeyError: 'title'"))?
      .clone();
    let title = match &title_value {
      JsonValue::String(s) => s.clone(),
      other => crate::file::py_str_value(other),
    };
    let title = title.strip_prefix('+').map(|t| t.to_string()).unwrap_or(title);
    md_file.set_title(&title, true, false)?;
    std::fs::remove_dir(&dir_path_trimmed)?;
  }
  Ok(())
}

/// Index (first `_`-segment) -> MdFile map for a directory. NOTE: mirrors
/// the Python (which always uses index_position=0 internally).
pub fn get_index_to_md(dir_path: &str) -> Result<IndexMap<i64, MdFile>> {
  let names = listdir_sorted(dir_path)?;
  let files: Vec<String> = names
    .into_iter()
    .filter(|x| x != "_index.md" && x.ends_with(".md"))
    .map(|x| join(dir_path, &x))
    .collect();
  let mut map: IndexMap<i64, MdFile> = IndexMap::new();
  for file_path in files {
    let md_file = MdFile::new(file_path, None);
    let (index, _) = md_file.get_index_basename(0)?;
    if let Some(index) = index {
      map.insert(index, md_file);
    }
  }
  Ok(map)
}

/// Port of `shift_contents`.
pub fn shift_contents<F>(
  dir_path: &str,
  substitute_content_offset: i64,
  start_index: Option<i64>,
  end_index: Option<i64>,
  index_position: usize,
  replacer: &F,
) -> Result<()>
where
  F: Fn(&mut MdFile, &str) -> Result<()>,
{
  let _ = index_position;
  let index_to_md_file = get_index_to_md(dir_path)?;
  let mut index_to_content_original: IndexMap<i64, String> = IndexMap::new();
  for (index, md_file) in index_to_md_file.iter() {
    let mut mf = md_file.clone();
    let (_, content) = mf.read()?;
    index_to_content_original.insert(*index, content);
  }
  if index_to_content_original.is_empty() {
    return Err(MdError::msg("min() arg is an empty sequence"));
  }
  let min_index = *index_to_content_original.keys().min().unwrap();
  let max_index = *index_to_content_original.keys().max().unwrap();
  let start_index = start_index.unwrap_or(min_index);
  let end_index = end_index.unwrap_or(max_index);
  for (index, _) in index_to_content_original.iter() {
    if start_index <= *index && end_index >= *index {
      let offset_index = index + substitute_content_offset;
      if let Some(content) = index_to_content_original.get(&offset_index).cloned() {
        let mut md_file = index_to_md_file.get(index).unwrap().clone();
        replacer(&mut md_file, &content)?;
      }
    }
  }
  Ok(())
}

/// Port of `shift_details`.
pub fn shift_details(
  dir_path: &str,
  substitute_content_offset: i64,
  detail_title: &str,
  start_index: Option<i64>,
  end_index: Option<i64>,
  index_position: usize,
  dry_run: bool,
) -> Result<()> {
  let detail_title_owned = detail_title.to_string();
  shift_contents(
    dir_path,
    substitute_content_offset,
    start_index,
    end_index,
    index_position,
    &move |md_file: &mut MdFile, content: &str| -> Result<()> {
      // Source detail (first matching, seeker semantics: regex.match).
      let source_detail = find_first_detail_by_match(content, &detail_title_owned)?;
      let Some((_source_block, source_detail)) = source_detail else {
        return Err(MdError::msg("'NoneType' object has no attribute 'content'"));
      };
      let (_, target_content) = md_file.read()?;
      let Some((target_block, _target_detail)) = find_first_detail_by_match(&target_content, &detail_title_owned)? else {
        return Err(MdError::msg("'NoneType' object has no attribute 'content'"));
      };
      let map = crate::charmap::CharMap::new(&target_content);
      let head = &target_content[..map.byte_index(target_block.body_start)];
      let close = &target_content[map.byte_index(target_block.close_start)..map.byte_index(target_block.end)];
      let new_content = format!("{head}\n\n{}\n{close}", source_detail.content);
      md_file.replace_content_metadata(Some(&new_content), None, dry_run, false)
    },
  )
}

fn find_first_detail_by_match(
  content: &str,
  title_pattern: &str,
) -> Result<Option<(crate::content_processor::details::common::DetailBlock, crate::content_processor::details::model::Detail)>> {
  let re = FancyRegex::new(title_pattern)?;
  for block in crate::content_processor::details::common::parse_details(content, None, false, true, false, false)? {
    let Some(detail) = crate::content_processor::details::transformer::detail_from_block(&block) else { continue };
    let t = detail.title.clone().unwrap_or_default();
    if re.find(&t).ok().flatten().map(|m| m.start() == 0).unwrap_or(false) {
      return Ok(Some((block, detail)));
    }
  }
  Ok(None)
}

/// Port of `shift_indices`.
pub fn shift_indices(
  dir_path: &str,
  new_index_offset: i64,
  start_index: i64,
  end_index: i64,
  index_position: usize,
  dry_run: bool,
) -> Result<()> {
  let index_to_md_file = get_index_to_md(dir_path)?;
  for (index, md_file) in index_to_md_file.iter() {
    if start_index <= *index && end_index >= *index {
      let new_index = index + new_index_offset;
      let basename = Path::new(&md_file.file_path)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
      let stem = basename.split('.').next().unwrap_or("");
      let mut name_parts: Vec<String> = stem.split('_').map(|s| s.to_string()).collect();
      let width = name_parts.get(index_position).map(|s| s.chars().count()).unwrap_or(1);
      if index_position < name_parts.len() {
        name_parts[index_position] = format!("{new_index:0width$}", width = width);
      }
      let new_file_path = format!(
        "{}/{}_tmp.md",
        Path::new(&md_file.file_path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        name_parts.join("_")
      );
      if !dry_run {
        std::fs::rename(&md_file.file_path, &new_file_path)?;
      }
    }
  }
  let index_to_md_file = get_index_to_md(dir_path)?;
  for (_index, md_file) in index_to_md_file.iter() {
    if md_file.file_path.ends_with("_tmp.md") && !dry_run {
      let new_file_path = format!(
        "{}/{}",
        Path::new(&md_file.file_path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        Path::new(&md_file.file_path).file_name().unwrap().to_string_lossy().replace("_tmp.md", ".md")
      );
      std::fs::rename(&md_file.file_path, &new_file_path)?;
      let mut mf = MdFile::new(new_file_path, None);
      metadata_helper::set_index_from_filename(&mut mf, Some("devanagari"), true, false)?;
    }
  }
  Ok(())
}

/// Port of `remove_file_by_index`.
pub fn remove_file_by_index(dir_path: &str, indices: &[i64], index_position: usize) -> Result<()> {
  let _ = index_position;
  let map = get_index_to_md(dir_path)?;
  for (index, md_file) in map.iter() {
    if indices.contains(index) {
      std::fs::remove_file(&md_file.file_path)?;
    }
  }
  Ok(())
}

const DEFAULT_BASENAME_ID_PATTERN: &str = r"(.+?)(?=[_\.]|$)";

/// Port of `get_sub_path_id`.
pub fn get_sub_path_id(sub_path: &str) -> Result<Option<String>> {
  get_sub_path_id_with_pattern(sub_path, DEFAULT_BASENAME_ID_PATTERN)
}

pub fn get_sub_path_id_with_pattern(sub_path: &str, basename_id_pattern: &str) -> Result<Option<String>> {
  let re = FancyRegex::new(basename_id_pattern)?;
  let mut id_parts: Vec<String> = Vec::new();
  for name in sub_path.split('/') {
    if name.is_empty() {
      continue;
    }
    if name == "_index.md" {
      continue;
    }
    let Some(m) = re.find(name)? else {
      return Err(MdError::msg(format!("No match in {sub_path}")));
    };
    let caps = re.captures_from_pos(name, m.start())?.unwrap();
    id_parts.push(caps.get(1).map(|g| g.as_str().to_string()).unwrap_or_default());
  }
  Ok(Some(id_parts.join("/")))
}

/// Port of `get_sub_path_to_reference_map`.
pub fn get_sub_path_to_reference_map(
  ref_dir: &str,
  sub_path_id_maker: Option<&dyn Fn(&str) -> Option<String>>,
) -> Result<IndexMap<String, MdFile>> {
  let ref_md_files = crate::library::get_md_files_from_path(ref_dir, "**/*.md", None)?;
  let default_maker = |path: &str| -> Option<String> {
    get_sub_path_id(&path.replace(ref_dir, "")).ok().flatten()
  };
  let maker: &dyn Fn(&str) -> Option<String> = match sub_path_id_maker {
    Some(f) => f,
    None => &default_maker,
  };
  let mut map: IndexMap<String, MdFile> = IndexMap::new();
  for md_file in ref_md_files {
    if let Some(id) = maker(&md_file.file_path) {
      map.insert(id, md_file);
    }
  }
  Ok(map)
}

/// Port of `get_md_level`.
pub fn get_md_level(md_path: &str, base_dir: Option<&str>) -> Result<usize> {
  let mut path = md_path.to_string();
  if let Some(base) = base_dir {
    path = path.replace(base, "");
  }
  let parts: Vec<&str> = path.split('/').filter(|x| !x.is_empty()).collect();
  let last = parts.last().ok_or_else(|| MdError::msg("list index out of range"))?;
  if *last == "_index.md" {
    Ok(parts.len() - 1)
  } else {
    Ok(parts.len())
  }
}

/// Port of `migrate`.
pub fn migrate<F>(files: &[String], location_computer: &F, dry_run: bool) -> Result<()>
where
  F: Fn(&str) -> Option<String>,
{
  for f in files {
    if let Some(new_path) = location_computer(f) {
      if !dry_run {
        if let Some(parent) = Path::new(&new_path).parent() {
          if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
          }
        }
        std::fs::rename(f, &new_path)?;
      }
    }
  }
  Ok(())
}

/// Port of `make_include_files`.
pub fn make_include_files(
  dest_dir: &str,
  source_dir: &str,
  start_index: Option<i64>,
  end_index: Option<i64>,
  dry_run: bool,
) -> Result<()> {
  let index_to_md_file = get_index_to_md(source_dir)?;
  let index_to_md_file_dest = get_index_to_md(dest_dir)?;
  let start_index_dest = index_to_md_file_dest.keys().copied().max().unwrap_or(0) + 1;
  for (index, md_file) in index_to_md_file.iter() {
    if (start_index.is_none() || start_index.unwrap() <= *index)
      && (end_index.is_none() || end_index.unwrap() >= *index)
    {
      let dest_index = index - start_index.unwrap_or(0) + start_index_dest;
      let (_, basename) = md_file.get_index_basename(0)?;
      let mut base_name_dest = format!("{dest_index:02}");
      if !basename.is_empty() {
        base_name_dest = format!("{base_name_dest}_{basename}");
      } else {
        base_name_dest = format!("{base_name_dest}.md");
      }
      let mut dest_md = MdFile::new(join(dest_dir, &base_name_dest), None);
      let mut md_mut = md_file.clone();
      let (mut metadata, content) = md_mut.read()?;
      let index_str = transliteration::transliterate_digits(&format!("{dest_index:02}"), "devanagari");
      let title_existing = md_mut.get_title(false, true, None)?.unwrap_or_default();
      metadata.insert(
        "title".to_string(),
        JsonValue::String(format!("{index_str} {title_existing}").trim().to_string()),
      );
      let url = md_file
        .file_path
        .replace("/home/vvasuki/gitland/vishvAsa/", "/")
        .replace("/static/", "/")
        .replace("/content/", "/")
        .replace("_index.md", "")
        .replace(".md", "");
      let md = Include {
        url,
        h1_level: Some(crate::content_processor::include::model::IncludeH1Level::Int(1)),
        include_title: Some(IncludeTitle::Bool(true)),
        body: Some(format!("\n\n{content}\n")),
        ..Default::default()
      }
      .to_html_str();
      dest_md.dump_to_file(&metadata, &md, dry_run, false)?;
    }
  }
  Ok(())
}

/// Port of `fix_index_files`.
pub fn fix_index_files(
  dir_path: &str,
  frontmatter_type: FrontmatterType,
  transliteration_target: Option<&str>,
  overwrite: bool,
  dry_run: bool,
) -> Result<()> {
  // Collect dirs (os.walk order: top-down, arbitrary sibling order —
  // sorted here for determinism; only existence/title effects matter).
  fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    out.push(dir.to_path_buf());
    if let Ok(entries) = std::fs::read_dir(dir) {
      let mut subdirs: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
      subdirs.sort();
      for sub in subdirs {
        if sub.to_string_lossy().contains("/.") {
          continue;
        }
        collect(&sub, out);
      }
    }
  }
  let mut dirs: Vec<PathBuf> = Vec::new();
  collect(Path::new(dir_path), &mut dirs);
  for dir in dirs {
    let mut index_file = MdFile::new(join(&dir.to_string_lossy(), "_index.md"), Some(frontmatter_type));
    if !Path::new(&index_file.file_path).exists() {
      index_file.dump_to_file(&serde_json::Map::new(), "", dry_run, false)?;
      metadata_helper::set_title_from_filename(&mut index_file, transliteration_target, true, dry_run, None)?;
    } else if overwrite {
      metadata_helper::set_title_from_filename(&mut index_file, transliteration_target, true, dry_run, None)?;
    }
  }
  Ok(())
}

/// Port of `migrate_and_include`.
pub fn migrate_and_include<F, G>(
  files: &[String],
  location_computer: &F,
  new_url_computer: &G,
  dry_run: bool,
) -> Result<()>
where
  F: Fn(&str) -> Option<String>,
  G: Fn(&str) -> String,
{
  // Python calls migrate() without dry_run (always moves).
  migrate(files, location_computer, false)?;
  for f in files {
    let mut md_file = MdFile::new(f.clone(), None);
    let (metadata, _) = md_file.read()?;
    let md = Include {
      url: new_url_computer(f),
      h1_level: Some(crate::content_processor::include::model::IncludeH1Level::Int(1)),
      include_title: Some(IncludeTitle::Bool(true)),
      ..Default::default()
    }
    .to_html_str();
    md_file.dump_to_file(&metadata, &md, dry_run, false)?;
  }
  Ok(())
}

/// Port of `fix_mistaken_nines`.
pub fn fix_mistaken_nines(dir_path: &str, digit_from_last: usize, iterations: usize) -> Result<()> {
  for _ in 0..iterations {
    let mut files = listdir_sorted(dir_path)?;
    files.sort();
    for i in 1..files.len().saturating_sub(1) {
      let curr_file = files[i].clone();
      let next_file = files[i + 1].clone();
      let curr_base = curr_file.rsplit_once('.').map(|(a, _)| a.to_string()).unwrap_or_else(|| curr_file.clone());
      let next_base = next_file.rsplit_once('.').map(|(a, _)| a.to_string()).unwrap_or_else(|| next_file.clone());
      let curr_chars: Vec<char> = curr_base.chars().collect();
      let next_chars: Vec<char> = next_base.chars().collect();
      let Some(digit) = py_index_from_end(&curr_chars, digit_from_last) else { continue };
      if digit == '6' {
        let Some(next_digit) = py_index_from_end(&next_chars, digit_from_last) else { continue };
        if next_digit == '0' || next_digit == '9' {
          let df = digit_from_last as i64;
          let prefix = py_slice(&curr_base, None, if df == 0 { Some(0) } else { Some(-df) });
          let suffix = py_slice(&curr_base, Some(-(df - 1)), None);
          let ext = curr_file.rsplit_once('.').map(|(_, e)| format!(".{e}")).unwrap_or_default();
          let new_file = format!("{prefix}9{suffix}{ext}");
          std::fs::rename(join(dir_path, &curr_file), join(dir_path, &new_file))?;
        }
      }
    }
  }
  Ok(())
}

/// Port of `highlight_out_of_order_files`.
pub fn highlight_out_of_order_files(
  dir_path: &str,
  id_pattern: &str,
  fix_sequence: &str,
) -> Result<Vec<String>> {
  let mut files = listdir_sorted(dir_path)?;
  files.sort();
  let re = FancyRegex::new(id_pattern)?;
  let mut out_of_order: Vec<String> = Vec::new();
  for i in 1..files.len() {
    let curr_file = files[i].clone();
    let prev_file = files[i - 1].clone();
    let extract = |name: &str| -> Option<i64> {
      let caps = re.captures(name).ok()??;
      caps.get(1).and_then(|g| g.as_str().trim().parse::<i64>().ok())
    };
    if let (Some(curr_id), Some(prev_id)) = (extract(&curr_file), extract(&prev_file)) {
      if curr_id < prev_id {
        out_of_order.push(curr_file.clone());
        if fix_sequence != "No" {
          let new_file = format!("{}_{prev_id}.md", curr_file.split('_').next().unwrap_or(""));
          if fix_sequence != "dry_run" {
            std::fs::rename(join(dir_path, &curr_file), join(dir_path, &new_file))?;
          }
        }
      }
    }
  }
  Ok(out_of_order)
}

/// Port of `stage_md_files`.
pub fn stage_md_files(source_dir: &str, tmp_path: &Path) -> Result<()> {
  let mut files: Vec<PathBuf> = Vec::new();
  fn visit(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(entries) = std::fs::read_dir(dir) {
      for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
          visit(&p, out);
        } else if p.extension().map(|e| e == "md").unwrap_or(false) {
          out.push(p);
        }
      }
    }
  }
  visit(Path::new(source_dir), &mut files);
  files.sort();
  for f in files {
    let rel = f.strip_prefix(source_dir).unwrap_or(&f).to_path_buf();
    let dest = tmp_path.join(&rel);
    if let Some(parent) = dest.parent() {
      std::fs::create_dir_all(parent)?;
    }
    let text = std::fs::read_to_string(&f)?;
    std::fs::write(&dest, text)?;
  }
  Ok(())
}

/// Port of `natural_sort_key`: (dirname, prefixed basename).
pub fn natural_sort_key(s: &str) -> (String, String) {
  let base = Path::new(s).file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
  let base = if base == "_index.md" {
    format!("00__{base}")
  } else {
    format!("01__{base}")
  };
  let dirname = Path::new(s).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
  (dirname, base)
}

/// Rename subfolders per ref_map (see Python docstring).
pub fn rename_subfolders(
  ref_map_in: &RefMap,
  dest_path_in: &str,
  dry_run: bool,
  ref_map_mode: Option<&str>,
) -> Result<()> {
  let dest_path_abs = {
    let p = Path::new(dest_path_in);
    let abs = if p.is_absolute() {
      p.to_path_buf()
    } else {
      std::env::current_dir()?.join(p)
    };
    format!("{}/", normpath(&abs.to_string_lossy()))
  };
  let ref_map: IndexMap<String, String> = match ref_map_in {
    RefMap::Path(p) => {
      let p_owned = if p.ends_with('/') { p.clone() } else { format!("{p}/") };
      let mut dirs: Vec<PathBuf> = Vec::new();
      fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
        out.push(dir.to_path_buf());
        if let Ok(entries) = std::fs::read_dir(dir) {
          for e in entries.flatten() {
            let path = e.path();
            if path.is_dir() {
              collect(&path, out);
            }
          }
        }
      }
      collect(Path::new(&p_owned), &mut dirs);
      let mut map = IndexMap::new();
      for d in dirs {
          let ds = d.to_string_lossy().into_owned();
          if ds.contains("/.") {
            continue;
          }
          let rel = ds.replace(&p_owned, "");
          if let Ok(Some(id)) = get_sub_path_id(&rel) {
            map.insert(id, rel);
          }
      }
      map
    }
    RefMap::Map(m) => m.clone(),
  };
  // Bottom-up walk of dest_path.
  let mut all_dirs: Vec<PathBuf> = Vec::new();
  fn collect_all(dir: &Path, out: &mut Vec<PathBuf>) {
    out.push(dir.to_path_buf());
    if let Ok(entries) = std::fs::read_dir(dir) {
      for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
          collect_all(&p, out);
        }
      }
    }
  }
  collect_all(Path::new(&dest_path_abs), &mut all_dirs);
  all_dirs.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
  for dirpath_buf in &all_dirs {
    let dirpath = dirpath_buf.to_string_lossy().into_owned();
    let sub_path = dirpath.replace(&dest_path_abs, "");
    let Some(id) = get_sub_path_id(&sub_path)? else { continue };
    let Some(target_subpath) = ref_map.get(&id) else { continue };
    let target_path = if ref_map_mode == Some("basedir") {
      let base = Path::new(target_subpath).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
      join(Path::new(&dirpath).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default().as_str(), &base)
    } else {
      format!("{dest_path_abs}{target_subpath}")
    };
    if dirpath != target_path {
      if !dry_run {
        std::fs::rename(&dirpath, &target_path)?;
        let md_path = format!("{target_path}/_index.md");
        if Path::new(&md_path).exists() {
          let mut md_file = MdFile::new(md_path, None);
          metadata_helper::set_title_from_filename(&mut md_file, Some("devanagari"), true, false, None)?;
        }
      }
    }
  }
  Ok(())
}

pub enum RefMap {
  Path(String),
  Map(IndexMap<String, String>),
}

#[allow(dead_code)]
fn _unused_names() -> HashSet<String> {
  HashSet::new()
}
