//! Port of `md_curation.library.metadata_helper`.

use std::path::Path;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;
use serde_json::Value as JsonValue;

use crate::content_processor::stripper;
use crate::error::{MdError, Result};
use crate::file::{py_str_value, FrontmatterType, MdFile, Metadata};
use crate::transliteration;
use crate::utils::text_utils;

fn list_md_files_sorted(dir_path: &str) -> Result<Vec<String>> {
  let mut files: Vec<String> = Vec::new();
  for entry in std::fs::read_dir(dir_path)? {
    let entry = entry?;
    let name = entry.file_name().to_string_lossy().into_owned();
    if name != "_index.md" && name.ends_with(".md") {
      files.push(format!("{dir_path}/{name}"));
    }
  }
  files.sort();
  Ok(files)
}

fn format_index_value(format_str: &str, value: i64) -> String {
  // "%0Nd" style with literal %% handling, as in Python % formatting.
  let mut out = String::new();
  let chars: Vec<char> = format_str.chars().collect();
  let mut i = 0;
  while i < chars.len() {
    if chars[i] == '%' && i + 1 < chars.len() {
      if chars[i + 1] == '%' {
        out.push('%');
        i += 2;
        continue;
      }
      // parse %0Nd
      let mut j = i + 1;
      let mut zero_pad = false;
      if j < chars.len() && chars[j] == '0' {
        zero_pad = true;
        j += 1;
      }
      let mut width = 0usize;
      while j < chars.len() && chars[j].is_ascii_digit() {
        width = width * 10 + chars[j].to_digit(10).unwrap() as usize;
        j += 1;
      }
      if j < chars.len() && chars[j] == 'd' {
        let num = value.to_string();
        if zero_pad && width > num.len() {
          out.push_str(&"0".repeat(width - num.len()));
        }
        out.push_str(&num);
        i = j + 1;
        continue;
      }
    }
    out.push(chars[i]);
    i += 1;
  }
  out
}

/// Port of `ensure_ordinal_in_title`.
pub fn ensure_ordinal_in_title(
  dir_path: &str,
  dest_script: Option<&str>,
  first_file_index: i64,
  dry_run: bool,
  recursive: bool,
  format: Option<String>,
) -> Result<()> {
  let mut format = format;
  let files = list_md_files_sorted(dir_path)?;
  for (index, file) in files.iter().enumerate() {
    let mut md_file = MdFile::new(file.clone(), None);
    let Some(title) = md_file.get_title(false, true, None)? else { continue };
    let title = Regex::new(r"(^[\d०-९೦-೯ ]+ )").unwrap().replace_all(&title, "").into_owned();
    if format.is_none() {
      format = Some(format!("%0{}d", files.len().to_string().len()));
    }
    let mut index_str = format_index_value(format.as_deref().unwrap(), index as i64 + first_file_index);
    if let Some(dest) = dest_script {
      index_str = transliteration::transliterate_digits(&index_str, dest);
    }
    let title = format!("{index_str} {title}");
    md_file.set_title(&title, true, dry_run)?;
    set_filename_from_title(&mut md_file, dest_script, true, 50, dry_run, true, "yes", false)?;
  }
  if recursive {
    let mut dirs: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(dir_path)? {
      let entry = entry?;
      if entry.path().is_dir() {
        dirs.push(entry.path().to_string_lossy().into_owned());
      }
    }
    for dir in dirs {
      ensure_ordinal_in_title(&dir, dest_script, first_file_index, dry_run, true, format.clone())?;
    }
  }
  Ok(())
}

/// Port of `pad_title_numbering`.
pub fn pad_title_numbering(dir_path: &str, dry_run: bool) -> Result<()> {
  let files = list_md_files_sorted(dir_path)?;
  // list_md_files_sorted returns joined paths; python joins again (no-op
  // for absolute second components in os.path.join) — basename-equivalent.
  for file in &files {
    let mut md_file = MdFile::new(file.clone(), None);
    let Some(title) = md_file.get_title(false, true, None)? else { continue };
    let new_title = Regex::new(r"(^[०-९][^०-९])").unwrap().replace_all(&title, "०$1").into_owned();
    if title != new_title {
      md_file.set_title(&new_title, true, dry_run)?;
    }
  }
  Ok(())
}

const BRAHMIC_SCHEME_IDS: &[&str] = &[
  "ahom", "assamese", "balinese", "bengali", "bhaiksuki", "brahmi", "brahmi_tamil", "cham", "devanagari",
  "dogra", "gondi_gunjala", "gondi_masaram", "grantha", "grantha_pandya", "gujarati", "gurmukhi", "javanese",
  "kaithi", "kannada", "kharoshthi", "khmer", "khom_thai", "khudawai", "lao", "lao_pali", "lepcha", "malayalam",
  "manipuri", "marchen", "modi", "mon", "mro", "nandinagari", "newa", "ol_chiki", "oriya", "phags_pa", "ranjana",
  "rohingya", "saurashtra", "shan", "sharada", "siddham", "sinhala", "sora_sompeng", "soyombo", "tai_le", "tai_tham",
  "takri", "tamil", "tamil_extended", "tamil_subscripted", "tamil_superscripted", "telugu", "thai", "tibetan",
  "tirhuta_maithili", "urdu", "vattelutu", "wancho", "warang_citi", "zanbazar_square",
];

/// Port of `set_filename_from_title`.
#[allow(clippy::too_many_arguments)]
pub fn set_filename_from_title(
  md_file: &mut MdFile,
  source_script: Option<&str>,
  mixed_languages_in_titles: bool,
  max_title_length: usize,
  dry_run: bool,
  skip_dirs: bool,
  maybe_use_dravidian_variant: &str,
  overwrite: bool,
) -> Result<()> {
  if skip_dirs && md_file.file_path.ends_with("_index.md") {
    return Ok(());
  }
  let Some(title) = md_file.get_title(false, true, None)? else { return Ok(()) };
  let mut source_script_owned: Option<String> = source_script.map(|s| s.to_string());
  if source_script_owned.is_none() {
    let deduced = sanscript::detect(&title).as_str();
    if BRAHMIC_SCHEME_IDS.contains(&deduced) {
      source_script_owned = Some(deduced.to_string());
    }
  }
  let title_in_file_name = match &source_script_owned {
    Some(script) => curation_utils::file_helper::get_storage_name(
      &title,
      Some(script),
      Some(max_title_length),
      maybe_use_dravidian_variant,
      mixed_languages_in_titles,
    )?,
    None => title.clone(),
  };
  let current_file_name_raw = if md_file.file_path.ends_with("_index.md") {
    Path::new(&md_file.file_path)
      .parent()
      .and_then(|p| p.file_name())
      .map(|s| s.to_string_lossy().into_owned())
      .unwrap_or_default()
  } else {
    Path::new(&md_file.file_path)
      .file_name()
      .map(|s| s.to_string_lossy().into_owned())
      .unwrap_or_default()
      .replace(".md", "")
  };
  let current_file_name =
    Regex::new(r"^[\d\.]+_*").unwrap().replace_all(&current_file_name_raw, "").into_owned();
  if !overwrite && !current_file_name.is_empty() {
    return Ok(());
  }
  move_file(md_file, &title_in_file_name, dry_run)
}

/// Port of `move_file`.
pub fn move_file(md_file: &MdFile, new_file_name: &str, dry_run: bool) -> Result<()> {
  let (current_path, extension) = if Path::new(&md_file.file_path).file_name().map(|s| s.to_string_lossy().into_owned()) == Some("_index.md".to_string()) {
    (
      Path::new(&md_file.file_path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
      "",
    )
  } else {
    (md_file.file_path.clone(), ".md")
  };
  let file_name = curation_utils::file_helper::clean_file_path(&format!("{new_file_name}{extension}"));
  let file_path = if file_name.starts_with('/') {
    file_name.clone()
  } else {
    let parent = Path::new(&current_path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    if parent.is_empty() { file_name.clone() } else { format!("{parent}/{file_name}") }
  };
  if current_path != file_path && !dry_run {
    if let Some(parent) = Path::new(&file_path).parent() {
      if !parent.as_os_str().is_empty() {
        std::fs::create_dir_all(parent)?;
      }
    }
    std::fs::rename(&current_path, &file_path)?;
  }
  Ok(())
}

/// Port of `truncate_file_name`.
pub fn truncate_file_name(md_file: &mut MdFile, max_length: usize, dry_run: bool) -> Result<()> {
  let base = Path::new(&md_file.file_path)
    .file_name()
    .map(|s| s.to_string_lossy().into_owned())
    .unwrap_or_default()
    .replace(".md", "");
  let new_base: String = format!("{}.md", base.chars().take(max_length).collect::<String>());
  let parent = Path::new(&md_file.file_path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
  let new_path = if parent.is_empty() { new_base } else { format!("{parent}/{new_base}") };
  if md_file.file_path != new_path {
    if !dry_run {
      std::fs::rename(&md_file.file_path, &new_path)?;
      md_file.file_path = new_path;
    }
  }
  Ok(())
}

fn py_capitalize(s: &str) -> String {
  let mut chars = s.chars();
  match chars.next() {
    None => String::new(),
    Some(first) => {
      let mut out: String = first.to_uppercase().collect();
      out.push_str(&chars.as_str().to_lowercase());
      out
    }
  }
}

/// Port of `get_title_from_filename`.
pub fn get_title_from_filename(
  file_path: &str,
  dest_script: Option<&str>,
  _maybe_use_dravidian_variant: Option<&str>,
) -> Result<String> {
  let title_optitrans = if Path::new(file_path).file_name().map(|s| s.to_string_lossy().into_owned()) == Some("_index.md".to_string()) {
    let dir_name = Path::new(file_path)
      .parent()
      .and_then(|p| p.file_name())
      .map(|s| s.to_string_lossy().into_owned())
      .unwrap_or_default()
      .replace(".md", "");
    format!("+{dir_name}")
  } else {
    Path::new(file_path)
      .file_name()
      .map(|s| s.to_string_lossy().into_owned())
      .unwrap_or_default()
      .replace(".md", "")
  };
  let mut title = title_optitrans.replace('_', " ");
  if let Some(dest) = dest_script {
    title = title.replace("-dhyAyaH", ".adhyAyaH");
    title = transliteration::transliterate(&title, "optitrans", dest)?;
  } else {
    title = py_capitalize(&title);
  }
  Ok(title)
}

/// Port of `get_index_from_filename`.
pub fn get_index_from_filename(file_path: &str, dest_script: Option<&str>) -> Result<String> {
  let title = get_title_from_filename(file_path, dest_script, None)?;
  Ok(title.split(' ').next().unwrap_or("").to_string())
}

/// Port of `set_title_from_filename`.
pub fn set_title_from_filename(
  md_file: &mut MdFile,
  dest_script: Option<&str>,
  overwrite: bool,
  dry_run: bool,
  maybe_use_dravidian_variant: Option<&str>,
) -> Result<()> {
  let title = get_title_from_filename(&md_file.file_path.clone(), dest_script, maybe_use_dravidian_variant)?;
  md_file.set_title(&title, overwrite, dry_run)
}

/// Port of `set_index_from_filename`.
pub fn set_index_from_filename(
  md_file: &mut MdFile,
  dest_script: Option<&str>,
  overwrite: bool,
  dry_run: bool,
) -> Result<()> {
  let index = get_index_from_filename(&md_file.file_path.clone(), dest_script)?;
  let title = md_file.get_title(true, true, None)?.unwrap_or_default();
  md_file.set_title(&format!("{index} {title}"), overwrite, dry_run)
}

/// Port of `prepend_file_index_to_title`.
pub fn prepend_file_index_to_title(md_file: &mut MdFile, dest_script: &str, dry_run: bool) -> Result<()> {
  let base_name = if Path::new(&md_file.file_path).file_name().map(|s| s.to_string_lossy().into_owned()) == Some("_index.md".to_string()) {
    Path::new(&md_file.file_path).parent().and_then(|p| p.file_name()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
  } else {
    Path::new(&md_file.file_path).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
  }
  .replace(".md", "");
  let index = Regex::new(r"_.+").unwrap().replace_all(&base_name, "").into_owned();
  let index = transliteration::transliterate(&index, "iast", dest_script)?;
  let title = md_file.get_title(true, true, None)?.unwrap_or_default();
  md_file.set_title(&format!("{index} {title}"), true, dry_run)
}

/// Port of `strip_index_from_title`.
pub fn strip_index_from_title(md_file: &mut MdFile, dry_run: bool) -> Result<()> {
  let Some(mut title) = md_file.get_title(true, true, None)? else { return Ok(()) };
  if Path::new(&md_file.file_path).file_name().map(|s| s.to_string_lossy().into_owned()) == Some("_index.md".to_string()) {
    title = format!("+{title}");
  }
  md_file.set_title(&title, true, dry_run)
}

/// Port of `add_init_words_to_title`.
pub fn add_init_words_to_title(
  md_file: &mut MdFile,
  num_words: usize,
  target_title_length: Option<usize>,
  script: &str,
  replace_non_index_text: bool,
  dry_run: bool,
) -> Result<()> {
  let (metadata, content) = md_file.read()?;
  let title_value = metadata
    .get("title")
    .ok_or_else(|| MdError::msg("KeyError: 'title'"))?
    .clone();
  let mut title = match &title_value {
    JsonValue::String(s) => s.clone(),
    _ => return Err(MdError::msg("expected string title")),
  };
  if replace_non_index_text {
    title = FancyRegex::new(r"(?<=^[0-9०-९೦-೯_-]+) +.+")
      .unwrap()
      .replace_all(&title, "")
      .into_owned();
  }
  let extra = title_from_text(&content, num_words, target_title_length, None, true, Some(script))?;
  if let Some(extra) = extra {
    title = format!("{} {extra}", title.trim());
  }
  md_file.set_title(&title, true, dry_run)
}

/// Port of `transliterate_title`.
pub fn transliterate_title(md_file: &mut MdFile, dest_script: &str, dry_run: bool) -> Result<()> {
  let Some(title) = md_file.get_title(false, false, None)? else { return Ok(()) };
  let title_fixed = transliteration::transliterate(&title, "optitrans", dest_script)?;
  md_file.set_title(&title_fixed, true, dry_run)
}

/// Port of `remove_post_numeric_title_text`.
pub fn remove_post_numeric_title_text(
  md_file: &mut MdFile,
  removal_allower: &dyn Fn(&str) -> bool,
  rename: bool,
  set_in_content: bool,
  dry_run: bool,
) -> Result<()> {
  let Some(title) = md_file.get_title(false, true, None)? else { return Ok(()) };
  let re = FancyRegex::new(r"([\d०-९೦-೯-]+) +(\S.+)")?;
  let Some(caps) = re.captures(&title)? else { return Ok(()) };
  let whole = caps.get(0).unwrap();
  if whole.start() != 0 || whole.end() != title.len() {
    return Ok(());
  }
  let title_numeric = caps.get(1).unwrap().as_str().to_string();
  let title_remainder = caps.get(2).unwrap().as_str().to_string();
  if !removal_allower(&title_remainder) {
    return Ok(());
  }
  let (mut metadata, mut content) = md_file.read()?;
  if md_file.file_path.ends_with("_index.md") {
    metadata.insert("title".to_string(), JsonValue::String(format!("+{title_numeric}")));
  } else {
    metadata.insert("title".to_string(), JsonValue::String(title_numeric.clone()));
  }
  if set_in_content {
    content = format!("[{title_remainder}]\n\n{content}");
  }
  md_file.dump_to_file(&metadata, &content, dry_run, false)?;
  if rename {
    set_filename_from_title(md_file, None, true, 50, dry_run, false, "yes", false)?;
  }
  Ok(())
}

/// Port of `remove_adhyaaya_word_from_title`.
pub fn remove_adhyaaya_word_from_title(
  md_file: &mut MdFile,
  adhyaaya_pattern: &str,
  rename: bool,
  set_in_content: bool,
  dry_run: bool,
) -> Result<()> {
  let re = FancyRegex::new(adhyaaya_pattern)?;
  remove_post_numeric_title_text(
    md_file,
    &move |x: &str| re.find(x).ok().flatten().is_some(),
    rename,
    set_in_content,
    dry_run,
  )
}

/// Port of `set_title_from_content`.
pub fn set_title_from_content(
  md_file: &mut MdFile,
  title_extractor: &dyn Fn(&str) -> Option<String>,
  rename: bool,
  dry_run: bool,
) -> Result<()> {
  let (metadata, content) = md_file.read()?;
  let title_value = metadata
    .get("title")
    .ok_or_else(|| MdError::msg("KeyError: 'title'"))?
    .clone();
  let title = match &title_value {
    JsonValue::String(s) => s.clone(),
    _ => return Err(MdError::msg("expected string title")),
  };
  if FancyRegex::new(r"[\d०-९೦-೯\- ]+").unwrap().captures(&title).ok().flatten().is_some_and(|c| {
    let m = c.get(0).unwrap();
    m.start() == 0 && m.end() == title.len()
  }) {
    if let Some(extracted) = title_extractor(&content) {
      md_file.set_title(&format!("{} {extracted}", title.trim()), true, dry_run)?;
    }
  }
  if rename {
    set_filename_from_title(md_file, None, true, 50, dry_run, false, "yes", false)?;
  }
  Ok(())
}

/// Port of `fix_field_values` with an injected value resolver (the
/// Google Sheets lookup stays in the Python shell / PyO3 layer).
pub fn fix_field_values_with(
  md_files: &mut [MdFile],
  resolver: &dyn Fn(&MdFile) -> Result<Option<JsonValue>>,
  md_frontmatter_field_name: &str,
  dry_run: bool,
) -> Result<()> {
  for md_file in md_files.iter_mut() {
    if let Some(value) = resolver(md_file)? {
      md_file.set_frontmatter_field_value(md_frontmatter_field_name, &value, true, dry_run)?;
    }
  }
  Ok(())
}

/// Port of `get_metadata_field_values` (materialised; shell may yield).
pub fn get_metadata_field_values(md_files: &mut [MdFile], field_name: &str) -> Result<Vec<JsonValue>> {
  let mut out = Vec::new();
  for md_file in md_files.iter_mut() {
    let (metadata, _) = md_file.read()?;
    let value = metadata
      .get(field_name)
      .ok_or_else(|| MdError::msg(format!("KeyError: {field_name:?}")))?
      .clone();
    out.push(value);
  }
  Ok(out)
}

/// Port of `shloka_title_maker`.
pub fn shloka_title_maker(text: &str) -> Result<Option<String>> {
  let re1 = FancyRegex::new(r"॥\s*([०-९\d\.]+)\s*॥")?;
  let caps = re1
    .captures(text)?
    .ok_or_else(|| MdError::msg("'NoneType' object has no attribute 'group'"))?;
  let id_group = caps.get(1).unwrap().as_str();
  let id_optitrans = transliteration::transliterate(id_group, "devanagari", "optitrans")?;
  let re2 = Regex::new(r"\.?\s*(\d+)\s*$").unwrap();
  let caps2 = re2
    .captures(&id_optitrans)
    .ok_or_else(|| MdError::msg("'NoneType' object has no attribute 'group'"))?;
  let n: i64 = caps2
    .get(1)
    .unwrap()
    .as_str()
    .parse()
    .map_err(|_| MdError::msg("invalid literal for int()"))?;
  let title_id = format!("{n:03}");
  title_from_text(text, 2, None, Some(&title_id), true, Some("devanagari"))
}

/// Port of `copy_metadata_and_filename`.
pub fn copy_metadata_and_filename(
  dest_dir: &str,
  ref_dir: &str,
  insert_missing_ref_files: bool,
  sub_path_id_maker: Option<&dyn Fn(&str) -> Option<String>>,
  dry_run: bool,
) -> Result<()> {
  use crate::library::arrangement;
  let default_maker = |path: &str| -> Option<String> {
    arrangement::get_sub_path_id(&path.replace(ref_dir, "")).ok().flatten()
  };
  let maker: &dyn Fn(&str) -> Option<String> = match sub_path_id_maker {
    Some(f) => f,
    None => &default_maker,
  };
  let sub_path_to_reference = arrangement::get_sub_path_to_reference_map(ref_dir, Some(maker))?;
  let mut dest_md_files = crate::library::get_md_files_from_path(dest_dir, "**/*.md", None)?;
  for md_file in dest_md_files.iter_mut() {
    let Some(sub_path_id) = maker(&md_file.file_path) else { continue };
    if !sub_path_to_reference.contains_key(&sub_path_id) {
      if sub_path_id.ends_with("_index.md") {
        continue;
      }
      if insert_missing_ref_files {
        let target_path = format!("{ref_dir}/{sub_path_id}.md");
        if !dry_run {
          std::fs::copy(&md_file.file_path, &target_path)?;
        }
        continue;
      } else {
        continue;
      }
    }
    let ref_md = sub_path_to_reference.get(&sub_path_id).unwrap().clone();
    let sub_file_path_ref = ref_md
      .file_path
      .replace(ref_dir, "")
      .replace("_index.md", "")
      .replace(".md", "");
    let mut ref_md_mut = ref_md;
    let (ref_metadata, _) = ref_md_mut.read()?;
    md_file.replace_content_metadata(None, Some(&ref_metadata), dry_run, true)?;
    let target_path = crate::content_processor::include::seeker::normpath(&format!(
      "{dest_dir}/{sub_file_path_ref}"
    ));
    move_file(md_file, &target_path, dry_run)?;
  }
  arrangement::fix_index_files(dest_dir, FrontmatterType::Toml, Some("devanagari"), false, false)
}

/// Port of `add_value_to_field`.
pub fn add_value_to_field(metadata: &mut Metadata, field: &str, value: JsonValue) {
  metadata.insert(field.to_string(), value);
}

/// Port of `iti_naama_title_extractor`.
pub fn iti_naama_title_extractor(text: &str, conclusion_pattern: &str) -> Result<Option<String>> {
  let re = FancyRegex::new(conclusion_pattern)?;
  let mut last_match: Option<String> = None;
  let mut pos = 0usize;
  while pos < text.len() {
    let Some(m) = re.find_from_pos(text, pos)? else { break };
    last_match = Some(m.as_str().to_string());
    pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
  }
  let Some(final_line_raw) = last_match else { return Ok(None) };
  let mut final_line = final_line_raw.replace('\n', " ");
  final_line = final_line.replace("न्नाम", "ं नाम");
  final_line = FancyRegex::new(r"(?<=ो|र्)नाम(?=.+ध्यायः)")
    .unwrap()
    .replace_all(&final_line, " नाम")
    .into_owned();
  let re2 = FancyRegex::new(r".+ +(\S+)( *)(?=नाम)")?;
  let mut title: Option<String> = None;
  let mut pos = 0usize;
  while pos < final_line.len() {
    let Some(m) = re2.find_from_pos(&final_line, pos)? else { break };
    let caps = re2.captures_from_pos(&final_line, m.start())?.unwrap();
    title = caps.get(1).map(|g| g.as_str().to_string());
    pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
  }
  let Some(title) = title else { return Ok(None) };
  let title = Regex::new("ं$").unwrap().replace_all(&title, "म्").into_owned();
  let title = Regex::new("ो$").unwrap().replace_all(&title, "ः").into_owned();
  let title = Regex::new("र्$").unwrap().replace_all(&title, "ः").into_owned();
  Ok(Some(title))
}

/// Port of `iti_saptamii_title_extractor`.
pub fn iti_saptamii_title_extractor(text: &str, conclusion_pattern: &str) -> Result<Option<String>> {
  let re = FancyRegex::new(conclusion_pattern)?;
  let mut last_match: Option<String> = None;
  let mut pos = 0usize;
  while pos < text.len() {
    let Some(m) = re.find_from_pos(text, pos)? else { break };
    last_match = Some(m.as_str().to_string());
    pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
  }
  let Some(final_line_raw) = last_match else { return Ok(None) };
  let mut final_line = final_line_raw.replace('\n', " ");
  final_line = Regex::new(r" (च|तु) ").unwrap().replace_all(&final_line, " ").into_owned();
  let re2 = FancyRegex::new(r".+ +(\S+)(?= \S+ *ऽ?ध्यायः)")?;
  let mut title: Option<String> = None;
  let mut pos = 0usize;
  while pos < final_line.len() {
    let Some(m) = re2.find_from_pos(&final_line, pos)? else { break };
    let caps = re2.captures_from_pos(&final_line, m.start())?.unwrap();
    title = caps.get(1).map(|g| g.as_str().to_string());
    pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
  }
  let Some(title) = title else { return Ok(None) };
  Ok(Some(Regex::new("ं$").unwrap().replace_all(&title, "म्").into_owned()))
}

/// Port of `standardize_metadata`.
pub fn standardize_metadata(metadata: &Metadata) -> Result<Metadata> {
  let mut out = serde_json::Map::new();
  for (key, value) in metadata {
    let key = if key == "url" { "source_url".to_string() } else { key.clone() };
    let key = key.trim().to_lowercase();
    let value_str = match value {
      JsonValue::String(s) => s.trim().to_string(),
      other => py_str_value(other).trim().to_string(),
    };
    out.insert(key, JsonValue::String(value_str));
  }
  Ok(out)
}

/// Port of metadata_helper's `title_from_text` (strips markup first).
pub fn title_from_text(
  text: &str,
  num_words: usize,
  target_title_length: Option<usize>,
  title_id: Option<&str>,
  depunctuate: bool,
  script: Option<&str>,
) -> Result<Option<String>> {
  let text = stripper::remove_non_content_text(text, true)?;
  text_utils::title_from_text(text.as_str(), num_words, target_title_length, depunctuate, title_id, script)
}

#[allow(dead_code)]
fn _unused(_m: &Metadata) {}
