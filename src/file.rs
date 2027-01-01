//! Port of `md_curation.file` — frontmatter parsing/formatting and `MdFile`.

use std::collections::HashSet;
use std::fs;
use std::io::Write as _;
use std::path::Path;

use regex::Regex;
use serde_json::{Map, Value as JsonValue};
use unicode_normalization::UnicodeNormalization;

use crate::content_processor::include::model::{Include, IncludeTitle};
use crate::content_processor::section_helper;
use crate::error::{MdError, Result};
use crate::transliteration;
use crate::utils::text_utils;

pub type Metadata = Map<String, JsonValue>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrontmatterType {
  Yaml,
  Toml,
}

impl FrontmatterType {
  pub fn as_str(&self) -> &'static str {
    match self {
      FrontmatterType::Yaml => "yaml",
      FrontmatterType::Toml => "toml",
    }
  }
  pub fn from_str(s: &str) -> Option<Self> {
    match s {
      "yaml" => Some(FrontmatterType::Yaml),
      "toml" => Some(FrontmatterType::Toml),
      _ => None,
    }
  }
}

fn toml_to_json(v: &toml::Value) -> JsonValue {
  match v {
    toml::Value::String(s) => JsonValue::String(s.clone()),
    toml::Value::Integer(i) => JsonValue::Number((*i).into()),
    toml::Value::Float(f) => serde_json::Number::from_f64(*f)
      .map(JsonValue::Number)
      .unwrap_or_else(|| JsonValue::String(py_float_str(*f))),
    toml::Value::Boolean(b) => JsonValue::Bool(*b),
    toml::Value::Datetime(dt) => JsonValue::String(dt.to_string()),
    toml::Value::Array(arr) => JsonValue::Array(arr.iter().map(toml_to_json).collect()),
    toml::Value::Table(table) => {
      let mut map = Map::new();
      for (k, val) in table {
        map.insert(k.clone(), toml_to_json(val));
      }
      JsonValue::Object(map)
    }
  }
}

/// Python `str(float)` for metadata scalar conversion.
pub fn py_float_str(f: f64) -> String {
  if f.is_nan() {
    return "nan".to_string();
  }
  if f.is_infinite() {
    return if f > 0.0 { "inf".to_string() } else { "-inf".to_string() };
  }
  if f == f.trunc() && f.abs() < 1e16 {
    format!("{f:.1}")
  } else {
    format!("{f}")
  }
}

/// Python `str(value)` for scalar metadata values.
pub fn py_str_value(v: &JsonValue) -> String {
  match v {
    JsonValue::String(s) => s.clone(),
    JsonValue::Number(n) => {
      if let Some(i) = n.as_i64() {
        i.to_string()
      } else if let Some(u) = n.as_u64() {
        u.to_string()
      } else if let Some(f) = n.as_f64() {
        py_float_str(f)
      } else {
        n.to_string()
      }
    }
    JsonValue::Bool(b) => {
      if *b { "True".to_string() } else { "False".to_string() }
    }
    JsonValue::Null => "None".to_string(),
    other => other.to_string(),
  }
}

fn json_to_toml(v: &JsonValue) -> Result<toml::Value> {
  Ok(match v {
    JsonValue::Null => {
      return Err(MdError::msg("cannot represent null in TOML (toml.dumps would fail)"))
    }
    JsonValue::Bool(b) => toml::Value::Boolean(*b),
    JsonValue::Number(n) => {
      if let Some(i) = n.as_i64() {
        toml::Value::Integer(i)
      } else if let Some(u) = n.as_u64() {
        toml::Value::Integer(u as i64)
      } else if let Some(f) = n.as_f64() {
        toml::Value::Float(f)
      } else {
        return Err(MdError::msg("invalid number"));
      }
    }
    JsonValue::String(s) => toml::Value::String(s.clone()),
    JsonValue::Array(arr) => toml::Value::Array(arr.iter().map(json_to_toml).collect::<Result<Vec<_>>>()?),
    JsonValue::Object(map) => {
      let mut table = toml::map::Map::new();
      for (k, val) in map {
        table.insert(k.clone(), json_to_toml(val)?);
      }
      toml::Value::Table(table)
    }
  })
}

fn yaml_to_json(v: &serde_yaml::Value) -> JsonValue {
  match v {
    serde_yaml::Value::Null => JsonValue::Null,
    serde_yaml::Value::Bool(b) => JsonValue::Bool(*b),
    serde_yaml::Value::Number(n) => {
      if let Some(i) = n.as_i64() {
        JsonValue::Number(i.into())
      } else if let Some(u) = n.as_u64() {
        JsonValue::Number(u.into())
      } else if let Some(f) = n.as_f64() {
        serde_json::Number::from_f64(f).map(JsonValue::Number).unwrap_or(JsonValue::Null)
      } else {
        JsonValue::Null
      }
    }
    serde_yaml::Value::String(s) => JsonValue::String(s.clone()),
    serde_yaml::Value::Sequence(seq) => JsonValue::Array(seq.iter().map(yaml_to_json).collect()),
    serde_yaml::Value::Mapping(map) => {
      let mut out = Map::new();
      for (k, val) in map {
        let key = match k {
          serde_yaml::Value::String(s) => s.clone(),
          other => yaml_scalar_key(other),
        };
        out.insert(key, yaml_to_json(val));
      }
      JsonValue::Object(out)
    }
    serde_yaml::Value::Tagged(tagged) => yaml_to_json(&tagged.value),
  }
}

fn yaml_scalar_key(v: &serde_yaml::Value) -> String {
  match v {
    serde_yaml::Value::String(s) => s.clone(),
    serde_yaml::Value::Bool(b) => b.to_string(),
    serde_yaml::Value::Number(n) => n.to_string(),
    serde_yaml::Value::Null => "null".to_string(),
    _ => format!("{v:?}"),
  }
}

fn json_to_yaml_value(v: &JsonValue) -> serde_yaml::Value {
  match v {
    JsonValue::Null => serde_yaml::Value::Null,
    JsonValue::Bool(b) => serde_yaml::Value::Bool(*b),
    JsonValue::Number(n) => {
      if let Some(i) = n.as_i64() {
        serde_yaml::Value::Number(serde_yaml::Number::from(i))
      } else if let Some(u) = n.as_u64() {
        serde_yaml::Value::Number(serde_yaml::Number::from(u))
      } else if let Some(f) = n.as_f64() {
        serde_yaml::Value::Number(serde_yaml::Number::from(f))
      } else {
        serde_yaml::Value::Null
      }
    }
    JsonValue::String(s) => serde_yaml::Value::String(s.clone()),
    JsonValue::Array(arr) => serde_yaml::Value::Sequence(arr.iter().map(json_to_yaml_value).collect()),
    JsonValue::Object(map) => {
      let mut out = serde_yaml::Mapping::new();
      for (k, val) in map {
        out.insert(serde_yaml::Value::String(k.clone()), json_to_yaml_value(val));
      }
      serde_yaml::Value::Mapping(out)
    }
  }
}

fn sort_json_keys(v: &JsonValue) -> JsonValue {
  match v {
    JsonValue::Object(map) => {
      let mut keys: Vec<&String> = map.keys().collect();
      keys.sort();
      let mut out = Map::new();
      for k in keys {
        out.insert(k.clone(), sort_json_keys(&map[k]));
      }
      JsonValue::Object(out)
    }
    JsonValue::Array(arr) => JsonValue::Array(arr.iter().map(sort_json_keys).collect()),
    other => other.clone(),
  }
}

/// Put "title" first, scalar/plain-array fields next, and [table] /
/// [[array_of_tables]] last; drop `_file_path`.
pub fn order_metadata(metadata: &Metadata) -> Metadata {
  let mut ordered = Map::new();
  let mut remaining: Vec<(&String, &JsonValue)> =
    metadata.iter().filter(|(k, _)| k.as_str() != "_file_path").collect();
  if let Some(pos) = remaining.iter().position(|(k, _)| k.as_str() == "title") {
    let (k, v) = remaining.remove(pos);
    ordered.insert(k.clone(), v.clone());
  }
  let mut table_items: Vec<(&String, &JsonValue)> = Vec::new();
  for (k, v) in remaining {
    let is_table = v.is_object()
      || (v.as_array().map(|a| !a.is_empty()).unwrap_or(false)
        && v.as_array().unwrap().iter().all(|x| x.is_object()));
    if is_table {
      table_items.push((k, v));
    } else {
      ordered.insert(k.clone(), v.clone());
    }
  }
  for (k, v) in table_items {
    ordered.insert(k.clone(), v.clone());
  }
  ordered
}

/// Has a closing `+++` line after an opening `+++\n`?
pub fn has_toml_frontmatter(raw_text: &str) -> bool {
  let normalized = raw_text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
  if !normalized.starts_with("+++\n") {
    return false;
  }
  normalized.split('\n').skip(1).any(|l| l.trim() == "+++")
}

fn loads_toml(toml_text: &str) -> Result<Metadata> {
  if toml_text.trim().is_empty() {
    return Ok(Map::new());
  }
  let value: toml::Value = toml_text.parse().map_err(|e: toml::de::Error| MdError::msg(e.to_string()))?;
  match toml_to_json(&value) {
    JsonValue::Object(map) => Ok(map),
    _ => Ok(Map::new()),
  }
}

/// Parse frontmatter + body from a Markdown string (no `_file_path` injected).
pub fn parse_frontmatter_and_body(
  raw_text: &str,
  frontmatter_type: Option<FrontmatterType>,
) -> Result<(Metadata, String)> {
  let normalized = raw_text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
  let lines: Vec<&str> = normalized.split('\n').collect();
  let first_line = lines
    .first()
    .map(|l| curation_utils::file_helper::clear_bad_chars(l).trim().to_string())
    .unwrap_or_default();
  let is_toml = frontmatter_type == Some(FrontmatterType::Toml)
    || (frontmatter_type.is_none() && first_line == "+++");
  if is_toml {
    if first_line != "+++" {
      return Ok((Map::new(), normalized));
    }
    let clean_lines: Vec<String> =
      lines.iter().map(|l| curation_utils::file_helper::clear_bad_chars(l)).collect();
    let end_idx = clean_lines.iter().skip(1).position(|l| l.trim() == "+++").map(|p| p + 1);
    let Some(end_idx) = end_idx else {
      return Err(MdError::UnterminatedFrontmatter);
    };
    let fm_text = clean_lines[1..end_idx].join("\n");
    let metadata = loads_toml(&fm_text)?;
    let body = clean_lines[end_idx + 1..].join("\n");
    return Ok((metadata, body));
  }
  let is_yaml = frontmatter_type == Some(FrontmatterType::Yaml)
    || (frontmatter_type.is_none() && first_line == "---");
  if is_yaml {
    if first_line != "---" {
      return Ok((Map::new(), normalized));
    }
    // Normalize delimiter lines with trailing spaces (Python regex subs),
    // globally for "\n--- *\n".
    let mut full = normalized.clone();
    if let Some(rest) = full.strip_prefix("---") {
      let trimmed = rest.trim_start_matches(' ');
      if let Some(after_nl) = trimmed.strip_prefix('\n') {
        full = format!("---\n{after_nl}");
      }
    }
    full = Regex::new(r"\n--- *\n").unwrap().replace_all(&full, "\n---\n").into_owned();
    let flines: Vec<&str> = full.split('\n').collect();
    let close_idx = flines.iter().skip(1).position(|l| *l == "---").map(|p| p + 1);
    match close_idx {
      Some(close_idx) => {
        let fm_text = flines[1..close_idx].join("\n");
        let metadata = parse_yaml_metadata(&fm_text)?;
        // yamldown drops a single trailing newline from the content.
        let mut body = flines[close_idx + 1..].join("\n");
        if body.ends_with('\n') && !body.ends_with("\n\n") {
          body.pop();
        }
        Ok((metadata, body))
      }
      None => {
        let fm_text = flines[1..].join("\n");
        let metadata = parse_yaml_metadata(&fm_text)?;
        Ok((metadata, String::new()))
      }
    }
  } else {
    Ok((Map::new(), normalized))
  }
}

fn parse_yaml_metadata(fm_text: &str) -> Result<Metadata> {
  if fm_text.trim().is_empty() {
    return Ok(Map::new());
  }
  let value: serde_yaml::Value =
    serde_yaml::from_str(fm_text).map_err(|e| MdError::msg(e.to_string()))?;
  match yaml_to_json(&value) {
    JsonValue::Object(map) => Ok(map),
    JsonValue::Null => Ok(Map::new()),
    other => Err(MdError::msg(format!("YAML frontmatter is not a mapping: {other}"))),
  }
}

/// Format YAML frontmatter + body (PyYAML-style: sorted keys).
pub fn format_yaml_md(metadata: &Metadata, content: &str) -> Result<String> {
  if metadata.is_empty() {
    return Ok(format!("---\n\n---\n{content}"));
  }
  let sorted = sort_json_keys(&JsonValue::Object(metadata.clone()));
  // Round-trip through JSON like the Python (drops non-JSON values).
  let json_text = serde_json::to_string(&sorted).map_err(|e| MdError::msg(e.to_string()))?;
  let parsed: JsonValue = serde_json::from_str(&json_text).map_err(|e| MdError::msg(e.to_string()))?;
  let yaml_value = json_to_yaml_value(&parsed);
  let yaml_out = serde_yaml::to_string(&yaml_value).map_err(|e| MdError::msg(e.to_string()))?;
  // serde_yaml may emit a trailing "...\n" document-end marker in some
  // versions; PyYAML does not. Strip a lone trailing "..." line.
  let yaml_out = strip_yaml_doc_end(&yaml_out);
  Ok(format!("---\n{yaml_out}\n---\n{content}"))
}

fn strip_yaml_doc_end(s: &str) -> String {
  let trimmed = s.trim_end_matches('\n');
  if let Some(stripped) = trimmed.strip_suffix("\n...") {
    format!("{stripped}\n")
  } else if trimmed == "..." {
    String::new()
  } else {
    s.to_string()
  }
}

/// Format TOML frontmatter + body (ordered metadata, NFC, trailing newline).
pub fn format_toml_md(metadata: &Metadata, content: &str) -> Result<String> {
  let ordered = order_metadata(metadata);
  let toml_value = json_to_toml(&JsonValue::Object(ordered))?;
  let body = match toml_value {
    toml::Value::Table(t) => toml::to_string(&t).map_err(|e| MdError::msg(e.to_string()))?,
    _ => unreachable!(),
  };
  let mut dump = format!("+++\n{body}+++\n{content}");
  dump = dump.nfc().collect();
  if !dump.ends_with('\n') {
    dump.push('\n');
  }
  Ok(dump)
}

#[derive(Debug, Clone)]
pub struct MdFile {
  pub file_path: String,
  pub frontmatter_type: Option<FrontmatterType>,
}

impl MdFile {
  pub const YAML: &'static str = "yaml";
  pub const TOML: &'static str = "toml";

  pub fn new(file_path: impl Into<String>, frontmatter_type: Option<FrontmatterType>) -> Self {
    Self { file_path: file_path.into(), frontmatter_type }
  }

  pub fn from_string(
    raw_text: &str,
    frontmatter_type: Option<FrontmatterType>,
  ) -> Result<(Metadata, String)> {
    parse_frontmatter_and_body(raw_text, frontmatter_type)
  }

  pub fn format_yaml_md(metadata: &Metadata, content: &str) -> Result<String> {
    format_yaml_md(metadata, content)
  }

  pub fn format_toml_md(metadata: &Metadata, content: &str) -> Result<String> {
    format_toml_md(metadata, content)
  }

  pub fn get_frontmatter_type(&self) -> Result<Option<FrontmatterType>> {
    let text = fs::read_to_string(&self.file_path)?;
    let first = text.lines().next().unwrap_or("");
    Ok(match first.trim() {
      "---" => Some(FrontmatterType::Yaml),
      "+++" => Some(FrontmatterType::Toml),
      _ => None,
    })
  }

  fn read_with_type(&mut self, forced: FrontmatterType) -> (Metadata, String) {
    // Mirrors _read_yml_md_file/_read_toml_md_file: parse errors are
    // swallowed (metadata={}, content=""), _file_path always injected.
    let mut metadata = Map::new();
    let mut content = String::new();
    if Path::new(&self.file_path).exists() {
      if let Ok(raw) = fs::read_to_string(&self.file_path) {
        match parse_frontmatter_and_body(&raw, Some(forced)) {
          Ok((m, c)) => {
            metadata = m;
            content = c;
          }
          Err(_) => {}
        }
      }
    }
    metadata.insert("_file_path".to_string(), JsonValue::String(self.file_path.clone()));
    (metadata, content)
  }

  /// Read (metadata, content); cleans bad chars in place when changed and
  /// maintains `frontmatter_type` exactly like the Python.
  pub fn read(&mut self) -> Result<(Metadata, String)> {
    let raw_result = fs::read_to_string(&self.file_path);
    let cleaned_raw = match raw_result {
      Ok(raw) => {
        let clean = curation_utils::file_helper::clear_bad_chars(&raw);
        if clean != raw {
          fs::write(&self.file_path, &clean)?;
        }
        clean
      }
      Err(_) => {
        curation_utils::file_helper::clear_bad_chars_in_file(Path::new(&self.file_path), false)
          .map_err(MdError::from)?;
        fs::read_to_string(&self.file_path)?
      }
    };
    let actual = self.get_frontmatter_type()?;
    if self.frontmatter_type.is_none() {
      self.frontmatter_type = actual;
    }
    match actual {
      Some(FrontmatterType::Yaml) => Ok(self.read_with_type(FrontmatterType::Yaml)),
      Some(FrontmatterType::Toml) => Ok(self.read_with_type(FrontmatterType::Toml)),
      None => {
        self.frontmatter_type = Some(FrontmatterType::Toml);
        Ok((Map::new(), cleaned_raw))
      }
    }
  }

  pub fn get_title(
    &mut self,
    omit_chapter_id: bool,
    omit_plus: bool,
    ref_dir_for_ancestral_title: Option<&str>,
  ) -> Result<Option<String>> {
    let (metadata, _content) = self.read()?;
    let title_value = match metadata.get("title") {
      Some(v) => v.clone(),
      None => return Ok(None),
    };
    if title_value.is_null() {
      return Ok(None);
    }
    let mut title = py_str_value(&title_value);
    if let Some(ref_dir) = ref_dir_for_ancestral_title {
      let ref_dir_trimmed = ref_dir.trim_end_matches('/');
      if let Some(mut parent_md) = crate::library::arrangement::get_parent_md(self) {
        let parent_dir = Path::new(&parent_md.file_path)
          .parent()
          .map(|p| p.to_string_lossy().into_owned())
          .unwrap_or_default();
        if parent_dir != ref_dir_trimmed {
          if let Some(parent_title) = parent_md.get_title(omit_chapter_id, omit_plus, Some(ref_dir))? {
            title = format!("{parent_title} - {title}");
            title = strip_plus_after_space_or_start(&title);
          }
        }
      }
    }
    if omit_plus && title.starts_with('+') {
      title = title[1..].to_string();
    }
    if omit_chapter_id {
      title = strip_chapter_id(&title);
    }
    Ok(Some(title))
  }

  pub fn has_title(&mut self) -> Result<bool> {
    let (metadata, _) = self.read()?;
    Ok(match metadata.get("title") {
      Some(v) => !py_str_value(v).trim().is_empty(),
      None => false,
    })
  }

  pub fn get_index_basename(&self, index_position: usize) -> Result<(Option<i64>, String)> {
    let base_name = Path::new(&self.file_path)
      .file_name()
      .map(|s| s.to_string_lossy().into_owned())
      .unwrap_or_default();
    let stripped = base_name.replace(".md", "");
    let parts: Vec<&str> = stripped.split('_').collect();
    if index_position >= parts.len() {
      return Err(MdError::msg(format!(
        "list index out of range (index_position={index_position})"
      )));
    }
    match parts[index_position].trim().parse::<i64>() {
      Ok(index) => {
        let mut name_list: Vec<&str> = parts.clone();
        name_list.remove(index_position);
        Ok((Some(index), name_list.join("_")))
      }
      Err(_) => Ok((None, base_name)),
    }
  }

  fn write_file(&self, text: &str, dry_run: bool) -> Result<()> {
    if self.file_path.is_empty()
      || self.file_path.contains(['\n', '\r', '\0'])
      || self.file_path.trim_start().starts_with("<details")
    {
      let preview: String = self.file_path.chars().take(80).collect();
      return Err(MdError::msg(format!(
        "Invalid MdFile file_path (looks like text content rather than a file path): {preview:?}"
      )));
    }
    if dry_run {
      return Ok(());
    }
    if let Some(parent) = Path::new(&self.file_path).parent() {
      if !parent.as_os_str().is_empty() {
        fs::create_dir_all(parent)?;
      }
    }
    let mut f = fs::File::create(&self.file_path)?;
    f.write_all(text.as_bytes())?;
    Ok(())
  }

  fn dump_yaml(&self, metadata: &Metadata, content: &str, dry_run: bool) -> Result<()> {
    if dry_run {
      return Ok(());
    }
    let dump = format_yaml_md(metadata, content)?;
    self.write_file(&dump, false)
  }

  fn dump_toml(&self, metadata: &Metadata, content: &str, dry_run: bool) -> Result<()> {
    if dry_run {
      return Ok(());
    }
    let dump = format_toml_md(metadata, content)?;
    self.write_file(&dump, false)
  }

  pub fn dump_to_file(
    &mut self,
    metadata: &Metadata,
    content: &str,
    dry_run: bool,
    _silent: bool,
  ) -> Result<()> {
    let content = curation_utils::file_helper::clear_bad_chars(content);
    if !metadata.is_empty() {
      let ordered = order_metadata(metadata);
      if self.frontmatter_type.is_none() {
        self.frontmatter_type = Some(FrontmatterType::Toml);
      }
      match self.frontmatter_type {
        Some(FrontmatterType::Yaml) => self.dump_yaml(&ordered, &content, dry_run),
        _ => self.dump_toml(&ordered, &content, dry_run),
      }
    } else if !dry_run {
      self.write_file(&content, false)
    } else {
      Ok(())
    }
  }

  pub fn set_title(&mut self, title: &str, overwrite: bool, dry_run: bool) -> Result<()> {
    let title_owned;
    let title = if self.file_path.ends_with("_index.md") && !title.starts_with('+') {
      title_owned = format!("+{title}");
      &title_owned
    } else {
      title
    };
    self.set_frontmatter_field_value("title", &JsonValue::String(title.to_string()), overwrite, dry_run)
  }

  pub fn set_frontmatter_field_value(
    &mut self,
    field_name: &str,
    value: &JsonValue,
    overwrite: bool,
    dry_run: bool,
  ) -> Result<()> {
    if !Path::new(&self.file_path).exists() {
      if !dry_run {
        let mut meta = Map::new();
        meta.insert(field_name.to_string(), value.clone());
        return self.dump_to_file(&meta, "", dry_run, false);
      }
      return Ok(());
    }
    let (mut metadata, content) = self.read()?;
    if let Some(current) = metadata.get(field_name).cloned() {
      if &current == value {
        return Ok(());
      }
      if field_name == "title" {
        // Python applies the strip regex to the (string) current value;
        // non-string titles would raise TypeError there.
        let cur_str = match &current {
          JsonValue::String(s) => s.clone(),
          other => {
            return Err(MdError::msg(format!(
              "expected string, found {}",
              type_name(other)
            )))
          }
        };
        let _ = strip_one_leading_title_char(&cur_str);
      } else if !current.as_str().map(|s| s.is_empty()).unwrap_or(false) && !overwrite {
        return Ok(());
      }
    }
    if !dry_run {
      metadata.insert(field_name.to_string(), value.clone());
      self.dump_to_file(&metadata, &content, dry_run, false)
    } else {
      Ok(())
    }
  }

  pub fn add_to_frontmatter_list(
    &mut self,
    field_name: &str,
    value: &JsonValue,
    dry_run: bool,
  ) -> Result<()> {
    if !Path::new(&self.file_path).exists() {
      if !dry_run {
        let mut meta = Map::new();
        meta.insert(field_name.to_string(), JsonValue::Array(vec![value.clone()]));
        return self.dump_to_file(&meta, "", dry_run, false);
      }
      return Ok(());
    }
    let (mut metadata, content) = self.read()?;
    let current = metadata.get(field_name).cloned();
    let new_list: JsonValue = match &current {
      None => JsonValue::Array(vec![value.clone()]),
      Some(JsonValue::String(s)) if s.is_empty() => JsonValue::Array(vec![value.clone()]),
      Some(JsonValue::Array(arr)) => {
        if arr.contains(value) {
          return Ok(());
        }
        let mut arr = arr.clone();
        arr.push(value.clone());
        JsonValue::Array(arr)
      }
      Some(other) => {
        if other == value {
          return Ok(());
        }
        JsonValue::Array(vec![other.clone(), value.clone()])
      }
    };
    if Some(&new_list) == current.as_ref() {
      return Ok(());
    }
    if !dry_run {
      metadata.insert(field_name.to_string(), new_list);
      self.dump_to_file(&metadata, &content, dry_run, false)
    } else {
      Ok(())
    }
  }

  pub fn replace_content_metadata(
    &mut self,
    new_content: Option<&str>,
    new_metadata: Option<&Metadata>,
    dry_run: bool,
    silent: bool,
  ) -> Result<()> {
    let (metadata, content) = if Path::new(&self.file_path).exists() {
      self.read()?
    } else {
      let mut m = Map::new();
      m.insert("title".to_string(), JsonValue::String(String::new()));
      (m, String::new())
    };
    let new_metadata_owned;
    let new_metadata: &Metadata = match new_metadata {
      Some(m) => m,
      None => {
        new_metadata_owned = metadata.clone();
        &new_metadata_owned
      }
    };
    let new_content_owned;
    let new_content: &str = match new_content {
      Some(c) => c,
      None => {
        new_content_owned = content.clone();
        &new_content_owned
      }
    };
    if metadata == *new_metadata && content == new_content {
      return Ok(());
    }
    self.dump_to_file(new_metadata, new_content, dry_run, silent)
  }

  /// Append other files' contents under title headings.
  pub fn append_content_from_mds(
    &mut self,
    source_mds: &[MdFile],
    title_format: &str,
    dry_run: bool,
  ) -> Result<()> {
    let mut new_content = if Path::new(&self.file_path).exists() {
      self.read()?.1
    } else {
      String::new()
    };
    let dest_content = new_content.clone();
    for source_md in source_mds {
      let mut src = source_md.clone();
      let (metadata, source_content_raw) = src.read()?;
      let source_content = crate::content_processor::section_helper::fix_headers(&source_content_raw, "2")?;
      let title_value = metadata
        .get("title")
        .ok_or_else(|| MdError::msg("KeyError: 'title'"))?
        .clone();
      let title_str = py_str_value(&title_value);
      let heading = title_format.replace("%%", "\u{1}").replace("%s", &title_str).replace('\u{1}', "%");
      new_content.push_str(&format!("\n\n{heading}{source_content}"));
    }
    if new_content != dest_content {
      self.replace_content_metadata(Some(&new_content), None, dry_run, false)?;
    }
    Ok(())
  }

  /// Split into per-section files (port of `MdFile.split_to_bits`).
  #[allow(clippy::too_many_arguments)]
  pub fn split_to_bits(
    &mut self,
    source_script: Option<&str>,
    mixed_languages_in_titles: bool,
    bits_dir_url: Option<&str>,
    maybe_use_dravidian_variant: &str,
    target_frontmatter_type: FrontmatterType,
    add_short_title: bool,
    deromanize: bool,
    start_index: Option<i64>,
    dry_run: bool,
    max_length: usize,
    max_depth: Option<i64>, // None = unlimited
    split_sections_filter: Option<&dyn Fn(&[section_helper::Section], &MdFile) -> bool>,
  ) -> Result<()> {
    let out_dir = if Path::new(&self.file_path).file_name().map(|s| s.to_string_lossy().into_owned()) == Some("_index.md".to_string()) {
      Path::new(&self.file_path)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
    } else {
      let parent = Path::new(&self.file_path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
      let base = Path::new(&self.file_path)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
        .replace(".md", "");
      if parent.is_empty() { base } else { format!("{parent}/{base}") }
    };
    let (mut metadata, content) = self.read()?;
    let lines: Vec<String> = content.lines().map(|s| s.to_string()).collect();
    let (lines_till_section, remaining) = section_helper::get_lines_till_section(&lines);
    let sections = section_helper::split_to_sections(&remaining);
    if sections.is_empty() {
      return Ok(());
    }
    if let Some(filter) = split_sections_filter {
      if !filter(&sections, self) {
        return Ok(());
      }
    }
    let width = sections.len().to_string().len();
    let mut section_md_urls: Vec<String> = Vec::new();
    let mut created_paths: HashSet<String> = HashSet::new();
    let mut created_children: Vec<(MdFile, String)> = Vec::new();
    for (section_index, section) in sections.iter().enumerate() {
      let mut title = section.title.clone().unwrap_or_default();
      if let Some(start) = start_index {
        let mut title_index = format!("{:0width$}", (section_index as i64) + start, width = width);
        if let Some(script) = source_script {
          title_index = transliteration::transliterate_digits(&title_index, script);
        }
        title = format!("{title_index} {title}");
      } else if deromanize {
        title = deromanize_title_prefix(&title);
      }
      title = title.trim().to_string();
      let short_title =
        text_utils::title_from_text(&title, 6, Some(24), true, None, Some("devanagari"))?;
      let mut title_in_file_name: String = title.chars().take(max_length).collect();
      if let Some(script) = source_script {
        let folded: String = title
          .replace(['\u{2013}', '\u{2014}', '\u{2212}', '\u{2011}'], "-");
        title_in_file_name = curation_utils::file_helper::get_storage_name(
          &folded,
          Some(script),
          Some(max_length),
          maybe_use_dravidian_variant,
          mixed_languages_in_titles,
        )?;
        title_in_file_name = title_in_file_name
          .trim_start_matches([' ', '_'])
          .trim_end_matches([' ', '_'])
          .to_string();
      }
      if title_in_file_name.is_empty() {
        return Err(MdError::msg(format!("title: {title_in_file_name}")));
      }
      let mut file_name =
        curation_utils::file_helper::clean_file_path(&format!("{title_in_file_name}.md"));
      let mut file_path = format!("{out_dir}/{file_name}");
      if created_paths.contains(&file_path) {
        let (stem, ext) = split_ext(&file_name);
        let mut suffix_idx = 2;
        loop {
          let cand_name = format!("{stem}__{suffix_idx}{ext}");
          let cand_path = format!("{out_dir}/{cand_name}");
          if !created_paths.contains(&cand_path) {
            file_name = cand_name;
            file_path = cand_path;
            break;
          }
          suffix_idx += 1;
        }
      }
      created_paths.insert(file_path.clone());
      if let Some(bits) = bits_dir_url {
        section_md_urls.push(format!(
          "{}/{}",
          bits.trim_end_matches('/'),
          file_name.replace(".md", "")
        ));
      }
      let mut section_metadata = Map::new();
      section_metadata.insert("title".to_string(), JsonValue::String(title.clone()));
      let header_trimmed = section.header_prefix.trim();
      let hashes_to_reduce: String = header_trimmed.chars().take(header_trimmed.chars().count().saturating_sub(1)).collect();
      let mut section_md = section_helper::reduce_section_depth(&section.lines, &hashes_to_reduce).join("\n");
      if short_title.as_deref() != Some(title.as_str()) && add_short_title {
        section_metadata.insert(
          "short_title".to_string(),
          short_title.clone().map(JsonValue::String).unwrap_or(JsonValue::Null),
        );
        section_md = format!("{title}\n\n{section_md}");
      }
      let mut child = MdFile::new(file_path.clone(), Some(target_frontmatter_type));
      child.dump_to_file(&section_metadata, &section_md, dry_run, true)?;
      created_children.push((child, file_name));
    }
    let remainder_file_path = match bits_dir_url {
      Some(_) => self.file_path.clone(),
      None => format!("{out_dir}/_index.md"),
    };
    let mut content_out = lines_till_section.join("\n");
    if !section_md_urls.is_empty() {
      let includes: Vec<String> = section_md_urls
        .iter()
        .map(|url| {
          Include {
            url: url.clone(),
            h1_level: Some(crate::content_processor::include::model::IncludeH1Level::Int(2)),
            include_title: Some(IncludeTitle::Bool(false)),
            body: Some(" ".to_string()),
            ..Default::default()
          }
          .to_html_str()
        })
        .collect();
      content_out = format!("{content_out}\n{}", includes.join("\n"));
    }
    if !metadata.contains_key("title") {
      metadata.insert("title".to_string(), JsonValue::String("UNK".to_string()));
    }
    {
      let title_val = metadata.get("title").cloned().unwrap_or(JsonValue::Null);
      let title_str = py_str_value(&title_val);
      if !title_str.starts_with('+') {
        metadata.insert("title".to_string(), JsonValue::String(format!("+{title_str}")));
      }
    }
    let mut remainder = MdFile::new(remainder_file_path.clone(), Some(target_frontmatter_type));
    remainder.dump_to_file(&metadata, &content_out, dry_run, false)?;
    if self.file_path != remainder_file_path && !dry_run {
      let _ = fs::remove_file(&self.file_path);
    }
    if !dry_run && (max_depth.is_none() || max_depth.unwrap() > 1) {
      let next_depth = max_depth.map(|d| d - 1);
      for (child, file_name) in &created_children {
        let next_bits = bits_dir_url.map(|bits| {
          format!("{}/{}", bits.trim_end_matches('/'), file_name.replace(".md", ""))
        });
        let mut child_clone = child.clone();
        child_clone.split_to_bits(
          source_script,
          mixed_languages_in_titles,
          next_bits.as_deref(),
          maybe_use_dravidian_variant,
          target_frontmatter_type,
          add_short_title,
          deromanize,
          start_index,
          dry_run,
          max_length,
          next_depth,
          split_sections_filter,
        )?;
      }
    }
    Ok(())
  }
}

fn type_name(v: &JsonValue) -> &'static str {
  match v {
    JsonValue::Null => "NoneType",
    JsonValue::Bool(_) => "bool",
    JsonValue::Number(_) => "number",
    JsonValue::String(_) => "str",
    JsonValue::Array(_) => "list",
    JsonValue::Object(_) => "dict",
  }
}

fn strip_one_leading_title_char(s: &str) -> String {
  // regex.sub(r"^\+?[\d ०-९೦-೯]", "", s): optional '+', then one char in class.
  let mut chars: Vec<char> = s.chars().collect();
  if chars.first() == Some(&'+') {
    chars.remove(0);
  }
  if !chars.is_empty() {
    let c = chars[0];
    if c.is_ascii_digit() || c == ' ' || ('०'..='९').contains(&c) || ('೦'..='೯').contains(&c) {
      chars.remove(0);
    }
  }
  chars.into_iter().collect()
}

fn strip_plus_after_space_or_start(title: &str) -> String {
  // regex.sub(r"(?:^| )\+", "", title)
  let chars: Vec<char> = title.chars().collect();
  let mut out = String::new();
  let mut i = 0;
  while i < chars.len() {
    if chars[i] == '+' && (i == 0 || chars[i - 1] == ' ') {
      if i > 0 && chars[i - 1] == ' ' {
        out.pop();
      }
      i += 1;
      continue;
    }
    out.push(chars[i]);
    i += 1;
  }
  out
}

fn strip_chapter_id(title: &str) -> String {
  // regex.sub(r"^[+०-९\d]+ *", "", title)
  let mut chars = title.chars().peekable();
  let mut consumed = false;
  while let Some(c) = chars.peek() {
    if *c == '+' || c.is_ascii_digit() || ('०'..='९').contains(c) {
      chars.next();
      consumed = true;
    } else {
      break;
    }
  }
  if !consumed {
    return title.to_string();
  }
  while chars.peek() == Some(&' ') {
    chars.next();
  }
  chars.collect()
}

fn deromanize_title_prefix(title: &str) -> String {
  let re = Regex::new(r"^([IVX]+)\.?").unwrap();
  if let Some(caps) = re.captures(title) {
    let m = caps.get(0).unwrap();
    let rom = caps.get(1).unwrap().as_str();
    if let Some(n) = roman_simple(rom) {
      let rest = &title[m.end()..];
      return format!("{n}{rest}");
    }
  }
  title.to_string()
}

fn roman_simple(s: &str) -> Option<i64> {
  let up = s.to_uppercase();
  let valid = Regex::new(r"^M{0,4}(CM|CD|D?C{0,3})(XC|XL|L?X{0,3})(IX|IV|V?I{0,3})$").unwrap();
  if up.is_empty() || !valid.is_match(&up) {
    return None;
  }
  let vals: std::collections::HashMap<char, i64> = [('I', 1), ('V', 5), ('X', 10), ('L', 50), ('C', 100), ('D', 500), ('M', 1000)].into_iter().collect();
  let chars: Vec<char> = up.chars().collect();
  let mut total = 0i64;
  for i in 0..chars.len() {
    let v = vals[&chars[i]];
    if i + 1 < chars.len() && vals[&chars[i + 1]] > v {
      total -= v;
    } else {
      total += v;
    }
  }
  Some(total)
}

fn split_ext(file_name: &str) -> (String, String) {
  match file_name.rfind('.') {
    Some(dot) if dot > 0 => (file_name[..dot].to_string(), file_name[dot..].to_string()),
    _ => (file_name.to_string(), String::new()),
  }
}
