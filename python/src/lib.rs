//! PyO3 bindings for the `md_curation` core crate.
//!
//! The Python package is a mere shell over this module
//! (`md_curation._core`); all real logic lives in the Rust crates.
//! Phase-2 modules (commentary aligners) remain Python for now and are
//! not exposed here.

use std::io::Cursor;
use std::path::Path;

use pyo3::create_exception;
use pyo3::exceptions::{PyIOError, PyKeyError, PyRuntimeError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::IntoPyObjectExt;
use pyo3::types::{PyAny, PyBool, PyDict, PyFloat, PyInt, PyList, PyString, PyTuple};

use md_curation::error::MdError;
use md_curation::file::{FrontmatterType, Metadata};
use md_curation::utils::patterns as pat;

create_exception!(_core, MdCurationError, PyRuntimeError, "md_curation core error");

fn to_pyerr(err: MdError) -> PyErr {
  match err {
    MdError::Io(e) => PyIOError::new_err(e.to_string()),
    MdError::Message(msg) => PyValueError::new_err(msg),
    MdError::UnterminatedFrontmatter => {
      PyValueError::new_err("Unterminated TOML frontmatter block (missing closing '+++').")
    }
    other => MdCurationError::new_err(other.to_string()),
  }
}

type PyResult<T> = Result<T, PyErr>;

fn conv<T>(r: md_curation::Result<T>) -> PyResult<T> {
  r.map_err(to_pyerr)
}

// ---------- utils.patterns ----------

fn patterns_module(py: Python<'_>) -> PyResult<Bound<'_, PyModule>> {
  let m = PyModule::new(py, "patterns")?;
  m.add("PATTERN_NUM_SUTRA", pat::PATTERN_NUM_SUTRA)?;
  m.add("PATTERN_SUTRA_DANDA", pat::PATTERN_SUTRA_DANDA)?;
  m.add("PATTERN_SHLOKA", pat::PATTERN_SHLOKA)?;
  m.add("PATTERN_2LINE_SHLOKA", pat::PATTERN_2LINE_SHLOKA)?;
  m.add("PATTERN_2LINE_SHLOKA_NUM_END", pat::PATTERN_2LINE_SHLOKA_NUM_END)?;
  m.add("PATTERN_2LINE_SHLOKA_2LINE_SEP_NUM_END", pat::PATTERN_2LINE_SHLOKA_2LINE_SEP_NUM_END)?;
  m.add("PATTERN_2LINE_SHLOKA_NO_NUM", pat::PATTERN_2LINE_SHLOKA_NO_NUM)?;
  m.add("PATTERN_4LINE_SHLOKA_2LINE_SEP_NUM_END", pat::PATTERN_4LINE_SHLOKA_2LINE_SEP_NUM_END)?;
  m.add("PATTERN_MULTI_LINE_SHLOKA_DOUBLE_DANDA", pat::PATTERN_MULTI_LINE_SHLOKA_DOUBLE_DANDA)?;
  m.add("PATTERN_4LINE_SHLOKA", pat::PATTERN_4LINE_SHLOKA)?;
  m.add("PATTERN_4LINE_SHLOKA_PRENUM", pat::PATTERN_4LINE_SHLOKA_PRENUM)?;
  m.add("PATTERN_MULTI_LINE_SHLOKA", pat::PATTERN_MULTI_LINE_SHLOKA)?;
  m.add("PATTERN_MULTI_LINE_SHLOKA_BOLDED", pat::PATTERN_MULTI_LINE_SHLOKA_BOLDED)?;
  m.add("PATTERN_DANDA_END_SHLOKA", pat::PATTERN_DANDA_END_SHLOKA)?;
  m.add("PATTERN_BOLDED_QUOTED_SHLOKA", pat::PATTERN_BOLDED_QUOTED_SHLOKA)?;
  m.add("PATTERN_BOLD_LINES", pat::PATTERN_BOLD_LINES)?;
  m.add("FOOTNOTE_DEFINITION", pat::FOOTNOTE_DEFINITION)?;
  m.add("JS_COMMENTS", pat::JS_COMMENTS)?;
  m.add("DEVANAGARI", pat::DEVANAGARI)?;
  m.add("DEVANAGARI_OR_LATIN_WORD", pat::DEVANAGARI_OR_LATIN_WORD)?;
  m.add("ALL_DIGITS", pat::ALL_DIGITS)?;
  m.add("LOWER_CASE_ISO", pat::LOWER_CASE_ISO)?;
  m.add("UPPER_CASE_ISO", pat::UPPER_CASE_ISO)?;
  m.add("ACCENTS", pat::ACCENTS)?;
  m.add("NON_DEV_PUNCT", pat::NON_DEV_PUNCT)?;
  m.add("DEVANAGARI_LINE_SYMBOLS", pat::DEVANAGARI_LINE_SYMBOLS)?;
  m.add("DEVANAGARI_BLOCK", pat::DEVANAGARI_BLOCK)?;
  m.add("PUNCT", pat::PUNCT)?;
  m.add("TAMIL", pat::TAMIL)?;
  m.add("TAMIL_ENG_DIGITS", pat::TAMIL_ENG_DIGITS)?;
  m.add("TAMIL_BLOCK", pat::TAMIL_BLOCK)?;
  Ok(m)
}

// ---------- utils.text_utils / brahmic ----------

#[pyfunction]
#[pyo3(signature = (text, script="devanagari", preserve_brackets=false))]
fn fix_lazy_anusvaara(text: &str, script: &str, preserve_brackets: bool) -> PyResult<String> {
  conv(md_curation::utils::text_utils::fix_lazy_anusvaara(text, script, preserve_brackets))
}

#[pyfunction]
fn remove_parenthized_text(text: &str) -> String {
  md_curation::utils::text_utils::remove_parenthized_text(text)
}

#[pyfunction]
fn detect_script(text: &str) -> &'static str {
  md_curation::utils::text_utils::detect_script(text)
}

#[pyfunction]
#[pyo3(signature = (text, num_words=2, target_title_length=24, depunctuate=true, title_id=None, script="devanagari"))]
fn title_from_text(
  text: &str,
  num_words: usize,
  target_title_length: Option<usize>,
  depunctuate: bool,
  title_id: Option<String>,
  script: &str,
) -> PyResult<Option<String>> {
  conv(md_curation::utils::text_utils::title_from_text(
    text,
    num_words,
    target_title_length,
    depunctuate,
    title_id.as_deref(),
    Some(script),
  ))
}

#[pyfunction]
#[pyo3(signature = (a, b, strip_svaras=false))]
fn normalized_edit_distance(a: &str, b: &str, strip_svaras: bool) -> f64 {
  md_curation::utils::text_utils::normalized_edit_distance(a, b, strip_svaras)
}

#[pyfunction]
#[pyo3(signature = (a, b, cutoff=0.001, strip_svaras=true))]
fn edit_distance_match(a: &str, b: &str, cutoff: f64, strip_svaras: bool) -> (bool, f64) {
  md_curation::utils::text_utils::edit_distance_match(a, b, cutoff, strip_svaras)
}

#[pyfunction]
#[pyo3(signature = (content, cutoff=0.001))]
fn detect_vishvaasa_mods(content: &str, cutoff: f64) -> (bool, f64) {
  md_curation::utils::text_utils::detect_vishvaasa_mods(content, cutoff)
}

#[pyfunction]
fn fix_svara_duplicates(text: &str) -> String {
  md_curation::utils::text_utils::fix_svara_duplicates(text)
}

#[pyfunction]
fn svara_post_yogavaaha(text: &str) -> String {
  md_curation::utils::text_utils::svara_post_yogavaaha(text)
}

#[pyfunction]
fn word_count(py: Python<'_>, text: &str) -> PyResult<Py<PyAny>> {
  let counts = md_curation::utils::text_utils::word_count(text);
  let dict = PyDict::new(py);
  for (k, v) in &counts {
    dict.set_item(k, v)?;
  }
  Ok(dict.into_py_any(py).expect("into_py_any"))
}

#[pyfunction]
fn brahmic_remove_svaras(text: &str) -> String {
  md_curation::brahmic::remove_svaras(text)
}

#[pyfunction]
fn brahmic_remove_punctuation(text: &str) -> String {
  md_curation::brahmic::remove_punctuation(text)
}

#[pyfunction]
#[pyo3(signature = (text, script="devanagari"))]
fn brahmic_remove_numerals(text: &str, script: &str) -> String {
  md_curation::brahmic::remove_numerals(text, script)
}

#[pyfunction]
#[pyo3(signature = (text, script="devanagari"))]
fn brahmic_dot_for_numeric_ids(text: &str, script: &str) -> String {
  md_curation::brahmic::dot_for_numeric_ids(text, script)
}

#[pyfunction]
#[pyo3(signature = (text, script="devanagari", omit_sam=false, omit_yrl=false, ignore_padaanta=true))]
fn brahmic_fix_lazy_anusvaara(
  text: &str,
  script: &str,
  omit_sam: bool,
  omit_yrl: bool,
  ignore_padaanta: bool,
) -> PyResult<String> {
  conv(md_curation::brahmic::fix_lazy_anusvaara_full(text, script, omit_sam, omit_yrl, ignore_padaanta))
}

#[pyfunction]
#[pyo3(signature = (text, script="devanagari"))]
fn brahmic_replace_terminal_anusvaara(text: &str, script: &str) -> PyResult<String> {
  conv(md_curation::brahmic::replace_terminal_anusvaara(text, script))
}

#[pyfunction]
fn numerals_for_script(script: &str) -> Vec<char> {
  md_curation::brahmic::numerals_for_script(script)
}

// ---------- table_to_spreadsheet ----------

#[pyclass(get_all)]
struct MarkdownTable {
  header: Vec<String>,
  rows: Vec<Vec<String>>,
}

#[pymethods]
impl MarkdownTable {
  #[new]
  #[pyo3(signature = (header, rows))]
  fn new(header: Vec<String>, rows: Vec<Vec<String>>) -> Self {
    Self { header, rows }
  }

  fn to_toml(&self) -> PyResult<String> {
    let table = md_curation::table_to_spreadsheet::MarkdownTable {
      header: self.header.clone(),
      rows: self.rows.clone(),
    };
    conv(table.to_toml())
  }

  fn __repr__(&self) -> String {
    format!("MarkdownTable(header={:?}, rows={:?})", self.header, self.rows)
  }
}

#[pyfunction]
fn parse_markdown_tables(text: &str) -> Vec<MarkdownTable> {
  md_curation::table_to_spreadsheet::parse_markdown_tables(text)
    .into_iter()
    .map(|t| MarkdownTable { header: t.header, rows: t.rows })
    .collect()
}

#[pyfunction]
#[pyo3(signature = (text, table_index=1))]
fn convert_markdown_tables(text: &str, table_index: usize) -> PyResult<String> {
  conv(md_curation::table_to_spreadsheet::convert_markdown_tables(text, table_index))
}

#[pyfunction]
fn clean_cell(value: &str) -> String {
  md_curation::table_to_spreadsheet::clean_cell(value)
}

#[pyfunction]
#[pyo3(signature = (argv=None))]
fn table_main(py: Python<'_>, argv: Option<Vec<String>>) -> PyResult<i32> {
  let argv: Vec<String> = match argv {
    Some(a) => a,
    None => std::env::args().skip(1).collect(),
  };
  // Buffer stdin (only read for the "-" path) and both output streams so
  // that Python-level captures (capsys, StringIO redirection) observe them.
  let mut stdin_bytes: Vec<u8> = Vec::new();
  if argv.iter().any(|a| a == "-") {
    use std::io::Read as _;
    let sys_stdin = py.import("sys")?.getattr("stdin")?;
    let text: String = sys_stdin.call_method0("read")?.extract()?;
    stdin_bytes = text.into_bytes();
  }
  let mut stdin = Cursor::new(stdin_bytes);
  let mut out_buf: Vec<u8> = Vec::new();
  let mut err_buf: Vec<u8> = Vec::new();
  let code = md_curation::table_to_spreadsheet::main_with_output(&argv, &mut stdin, &mut out_buf, &mut err_buf);
  let sys = py.import("sys")?;
  if !out_buf.is_empty() {
    sys.getattr("stdout")?.call_method1("write", (String::from_utf8_lossy(&out_buf).into_owned(),))?;
  }
  if !err_buf.is_empty() {
    sys.getattr("stderr")?.call_method1("write", (String::from_utf8_lossy(&err_buf).into_owned(),))?;
  }
  Ok(code)
}

// ---------- root helpers ----------

#[pyfunction]
fn markdownify_plain_text(text_in: &str) -> String {
  md_curation::markdownify_plain_text(text_in)
}

#[pyfunction]
fn unmarkdownify_linebreaks(text_in: &str) -> String {
  md_curation::unmarkdownify_linebreaks(text_in)
}

// ---------- JSON <-> Python conversion ----------

fn py_to_json(obj: &Bound<'_, PyAny>) -> PyResult<serde_json::Value> {
  if obj.is_none() {
    return Ok(serde_json::Value::Null);
  }
  if let Ok(b) = obj.cast::<PyBool>() {
    return Ok(serde_json::Value::Bool(b.is_true()));
  }
  if let Ok(i) = obj.extract::<i64>() {
    // Guard: extract::<i64> on a float succeeds via truncation in pyo3?
    // (It goes through PyLong_AsLongLong which rejects floats.) Bool
    // handled above.
    if obj.is_instance_of::<PyInt>() {
      return Ok(serde_json::Value::Number(i.into()));
    }
  }
  if let Ok(u) = obj.extract::<u64>() {
    if obj.is_instance_of::<PyInt>() {
      return Ok(serde_json::Value::Number(u.into()));
    }
  }
  if let Ok(f) = obj.extract::<f64>() {
    if obj.is_instance_of::<PyFloat>() {
      return Ok(serde_json::Number::from_f64(f)
        .map(serde_json::Value::Number)
        .unwrap_or(serde_json::Value::Null));
    }
  }
  if let Ok(s) = obj.extract::<String>() {
    if obj.is_instance_of::<PyString>() {
      return Ok(serde_json::Value::String(s));
    }
  }
  if let Ok(list) = obj.cast::<PyList>() {
    let mut out = Vec::new();
    for item in list.iter() {
      out.push(py_to_json(&item)?);
    }
    return Ok(serde_json::Value::Array(out));
  }
  if let Ok(tuple) = obj.cast::<PyTuple>() {
    let mut out = Vec::new();
    for item in tuple.iter() {
      out.push(py_to_json(&item)?);
    }
    return Ok(serde_json::Value::Array(out));
  }
  if let Ok(dict) = obj.cast::<PyDict>() {
    let mut map = serde_json::Map::new();
    for (k, v) in dict.iter() {
      let key: String = k
        .extract()
        .map_err(|_| PyTypeError::new_err("metadata keys must be strings"))?;
      map.insert(key, py_to_json(&v)?);
    }
    return Ok(serde_json::Value::Object(map));
  }
  Err(PyTypeError::new_err(format!(
    "unsupported metadata value type: {}",
    obj.get_type().name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|_| "unknown".to_string())
  )))
}

fn json_to_py(py: Python<'_>, v: &serde_json::Value) -> PyResult<Py<PyAny>> {
  Ok(match v {
    serde_json::Value::Null => py.None(),
    serde_json::Value::Bool(b) => b.into_py_any(py).expect("into_py_any"),
    serde_json::Value::Number(n) => {
      if let Some(i) = n.as_i64() {
        i.into_py_any(py).expect("into_py_any")
      } else if let Some(u) = n.as_u64() {
        u.into_py_any(py).expect("into_py_any")
      } else {
        n.as_f64().unwrap_or(0.0).into_py_any(py).expect("into_py_any")
      }
    }
    serde_json::Value::String(s) => s.into_py_any(py).expect("into_py_any"),
    serde_json::Value::Array(arr) => {
      let list = PyList::empty(py);
      for item in arr {
        list.append(json_to_py(py, item)?)?;
      }
      list.into_py_any(py).expect("into_py_any")
    }
    serde_json::Value::Object(map) => {
      let dict = PyDict::new(py);
      for (k, val) in map {
        dict.set_item(k, json_to_py(py, val)?)?;
      }
      dict.into_py_any(py).expect("into_py_any")
    }
  })
}

fn py_dict_to_metadata(dict: &Bound<'_, PyDict>) -> PyResult<Metadata> {
  match py_to_json(dict.as_any())? {
    serde_json::Value::Object(map) => Ok(map),
    _ => Err(PyTypeError::new_err("metadata must be a dict")),
  }
}

fn metadata_to_py_dict(py: Python<'_>, metadata: &Metadata) -> PyResult<Py<PyAny>> {
  json_to_py(py, &serde_json::Value::Object(metadata.clone()))
}

fn path_to_string(obj: &Bound<'_, PyAny>) -> String {
  if let Ok(s) = obj.extract::<String>() {
    return s;
  }
  match obj.str() {
    Ok(s) => s.to_string_lossy().into_owned(),
    Err(_) => format!("{obj:?}"),
  }
}

fn fm_from_py(obj: Option<&Bound<'_, PyAny>>) -> PyResult<Option<FrontmatterType>> {
  match obj {
    None => Ok(None),
    Some(o) if o.is_none() => Ok(None),
    Some(o) => {
      let s = path_to_string(o);
      match FrontmatterType::from_str(&s) {
        Some(fm) => Ok(Some(fm)),
        None => Err(PyValueError::new_err(format!(
          "frontmatter_type must be 'yaml', 'toml', or None (got {s:?})"
        ))),
      }
    }
  }
}

fn fm_to_py(fm: Option<FrontmatterType>) -> Option<&'static str> {
  fm.map(|f| f.as_str())
}

// ---------- MdFile ----------

#[pyclass]
struct MdFile {
  inner: md_curation::file::MdFile,
}

#[pymethods]
impl MdFile {
  #[classattr]
  fn YAML() -> &'static str {
    "yaml"
  }

  #[classattr]
  fn TOML() -> &'static str {
    "toml"
  }

  #[new]
  #[pyo3(signature = (file_path, frontmatter_type=None))]
  fn new(file_path: &Bound<'_, PyAny>, frontmatter_type: Option<Bound<'_, PyAny>>) -> PyResult<Self> {
    let fm_ref = frontmatter_type.as_ref();
    Ok(Self {
      inner: md_curation::file::MdFile::new(path_to_string(file_path), fm_from_py(fm_ref)?),
    })
  }

  #[getter]
  fn file_path(&self) -> String {
    self.inner.file_path.clone()
  }

  #[setter]
  fn set_file_path(&mut self, value: &Bound<'_, PyAny>) {
    self.inner.file_path = path_to_string(value);
  }

  #[getter(frontmatter_type)]
  fn get_fm_field(&self) -> Option<&'static str> {
    fm_to_py(self.inner.frontmatter_type)
  }

  #[setter]
  fn set_frontmatter_type(&mut self, value: &Bound<'_, PyAny>) -> PyResult<()> {
    let opt = if value.is_none() { None } else { Some(value.clone()) };
    self.inner.frontmatter_type = fm_from_py(opt.as_ref())?;
    Ok(())
  }

  fn __repr__(&self) -> String {
    self.inner.file_path.clone()
  }

  #[staticmethod]
  #[pyo3(signature = (raw_text, frontmatter_type=None))]
  fn from_string(
    py: Python<'_>,
    raw_text: &str,
    frontmatter_type: Option<Bound<'_, PyAny>>,
  ) -> PyResult<(Py<PyAny>, String)> {
    let fm = fm_from_py(frontmatter_type.as_ref())?;
    let (metadata, body) = conv(md_curation::file::MdFile::from_string(raw_text, fm))?;
    Ok((metadata_to_py_dict(py, &metadata)?, body))
  }

  #[staticmethod]
  fn format_yaml_md(metadata: &Bound<'_, PyDict>, content: &str) -> PyResult<String> {
    let meta = py_dict_to_metadata(metadata)?;
    conv(md_curation::file::MdFile::format_yaml_md(&meta, content))
  }

  #[staticmethod]
  fn format_toml_md(metadata: &Bound<'_, PyDict>, content: &str) -> PyResult<String> {
    let meta = py_dict_to_metadata(metadata)?;
    conv(md_curation::file::MdFile::format_toml_md(&meta, content))
  }

  fn read(&mut self, py: Python<'_>) -> PyResult<(Py<PyAny>, String)> {
    let (metadata, content) = conv(self.inner.read())?;
    Ok((metadata_to_py_dict(py, &metadata)?, content))
  }

  fn get_frontmatter_type(&self) -> PyResult<Option<&'static str>> {
    Ok(conv(self.inner.get_frontmatter_type())?.map(|f| f.as_str()))
  }

  #[pyo3(signature = (omit_chapter_id=false, omit_plus=true, ref_dir_for_ancestral_title=None))]
  fn get_title(
    &mut self,
    omit_chapter_id: bool,
    omit_plus: bool,
    ref_dir_for_ancestral_title: Option<String>,
  ) -> PyResult<Option<String>> {
    conv(self.inner.get_title(omit_chapter_id, omit_plus, ref_dir_for_ancestral_title.as_deref()))
  }

  fn has_title(&mut self) -> PyResult<bool> {
    conv(self.inner.has_title())
  }

  #[pyo3(signature = (index_position=0))]
  fn get_index_basename(&self, index_position: usize) -> PyResult<(Option<i64>, String)> {
    conv(self.inner.get_index_basename(index_position))
  }

  #[pyo3(signature = (metadata, content, dry_run, silent=false))]
  fn dump_to_file(
    &mut self,
    metadata: &Bound<'_, PyDict>,
    content: &str,
    dry_run: bool,
    silent: bool,
  ) -> PyResult<()> {
    let meta = py_dict_to_metadata(metadata)?;
    conv(self.inner.dump_to_file(&meta, content, dry_run, silent))
  }

  #[pyo3(signature = (outpath=None, dry_run=false))]
  fn dump_mediawiki(
    &mut self,
    py: Python<'_>,
    outpath: Option<String>,
    dry_run: bool,
  ) -> PyResult<()> {
    let (_metadata, content) = conv(self.inner.read())?;
    let pypandoc = py.import("pypandoc")?;
    let kwargs = PyDict::new(py);
    kwargs.set_item("format", "md")?;
    let output: String = pypandoc.call_method("convert_text", (content.clone(), "mediawiki"), Some(&kwargs))?.extract()?;
    let outpath = outpath.unwrap_or_else(|| self.inner.file_path.replace(".md", ".wiki"));
    if dry_run {
      return Ok(());
    }
    if let Some(parent) = Path::new(&outpath).parent() {
      if !parent.as_os_str().is_empty() {
        std::fs::create_dir_all(parent)?;
      }
    }
    use std::io::Write as _;
    let mut f = std::fs::File::create(&outpath)?;
    let chars: Vec<char> = output.chars().collect();
    for chunk in chars.chunks(2000) {
      let s: String = chunk.iter().collect();
      f.write_all(s.as_bytes())?;
    }
    Ok(())
  }

  #[pyo3(signature = (title, overwrite=true, dry_run=false))]
  fn set_title(&mut self, title: &str, overwrite: bool, dry_run: bool) -> PyResult<()> {
    conv(self.inner.set_title(title, overwrite, dry_run))
  }

  #[pyo3(signature = (field_name, value, overwrite=true, dry_run=false))]
  fn set_frontmatter_field_value(
    &mut self,
    field_name: &str,
    value: &Bound<'_, PyAny>,
    overwrite: bool,
    dry_run: bool,
  ) -> PyResult<()> {
    let v = py_to_json(value)?;
    conv(self.inner.set_frontmatter_field_value(field_name, &v, overwrite, dry_run))
  }

  #[pyo3(signature = (field_name, value, dry_run=false))]
  fn add_to_frontmatter_list(
    &mut self,
    field_name: &str,
    value: &Bound<'_, PyAny>,
    dry_run: bool,
  ) -> PyResult<()> {
    let v = py_to_json(value)?;
    conv(self.inner.add_to_frontmatter_list(field_name, &v, dry_run))
  }

  #[pyo3(signature = (new_content=None, new_metadata=None, dry_run=false, silent=false))]
  fn replace_content_metadata(
    &mut self,
    py: Python<'_>,
    new_content: Option<Py<PyAny>>,
    new_metadata: Option<Bound<'_, PyDict>>,
    dry_run: bool,
    silent: bool,
  ) -> PyResult<()> {
    let new_meta = match &new_metadata {
      Some(d) => Some(py_dict_to_metadata(d)?),
      None => None,
    };
    if let Some(nc) = &new_content {
      let nc_bound = nc.bind(py);
      if nc_bound.is_callable() {
        let (_meta, content) = if Path::new(&self.inner.file_path).exists() {
          conv(self.inner.read())?
        } else {
          (metadata_with_title(), String::new())
        };
        let result = nc_bound.call1((content,))?;
        if result.is_none() {
          return Err(PyTypeError::new_err("replace_content_metadata callable returned None"));
        }
        let text: String = result.extract()?;
        return conv(self.inner.replace_content_metadata(Some(&text), new_meta.as_ref(), dry_run, silent));
      }
      let text: String = nc_bound.extract().map_err(|_| PyTypeError::new_err("new_content must be str or callable"))?;
      return conv(self.inner.replace_content_metadata(Some(&text), new_meta.as_ref(), dry_run, silent));
    }
    conv(self.inner.replace_content_metadata(None, new_meta.as_ref(), dry_run, silent))
  }

  #[pyo3(signature = (source_mds, title_format="## %s\\n", dry_run=false))]
  fn append_content_from_mds(
    &mut self,
    source_mds: Vec<Bound<'_, PyAny>>,
    title_format: &str,
    dry_run: bool,
  ) -> PyResult<()> {
    let mut sources: Vec<md_curation::file::MdFile> = Vec::new();
    for obj in &source_mds {
      if let Ok(mf) = obj.cast::<MdFile>() {
        sources.push(mf.borrow().inner.clone());
      } else if let Ok(s) = obj.extract::<String>() {
        sources.push(md_curation::file::MdFile::new(s, None));
      } else {
        return Err(PyTypeError::new_err("source_mds must be MdFile objects or paths"));
      }
    }
    conv(self.inner.append_content_from_mds(&sources, title_format, dry_run))
  }

  #[allow(clippy::too_many_arguments)]
  #[pyo3(signature = (source_script="devanagari", mixed_languages_in_titles=true, bits_dir_url=None, maybe_use_dravidian_variant="yes", target_frontmantter_type="toml", add_short_title=false, deromanize=false, start_index=1, dry_run=false, max_length=40, max_depth=1, split_sections_filter=None))]
  fn split_to_bits(
    &mut self,
    py: Python<'_>,
    source_script: Option<&str>,
    mixed_languages_in_titles: bool,
    bits_dir_url: Option<String>,
    maybe_use_dravidian_variant: &str,
    target_frontmantter_type: &str,
    add_short_title: bool,
    deromanize: bool,
    start_index: Option<i64>,
    dry_run: bool,
    max_length: usize,
    max_depth: Option<i64>,
    split_sections_filter: Option<Py<PyAny>>,
  ) -> PyResult<()> {
    let target_fm = FrontmatterType::from_str(target_frontmantter_type)
      .ok_or_else(|| PyValueError::new_err(format!("invalid target_frontmantter_type: {target_frontmantter_type:?}")))?;
    let self_path = self.inner.file_path.clone();
    let self_fm = self.inner.frontmatter_type;
    let filter_fn: Option<Box<dyn Fn(&[md_curation::content_processor::section_helper::Section], &md_curation::file::MdFile) -> bool>> =
      split_sections_filter.as_ref().map(|obj| {
        let obj = obj.clone_ref(py);
        let self_path = self_path.clone();
        let filter: Box<dyn Fn(&[md_curation::content_processor::section_helper::Section], &md_curation::file::MdFile) -> bool> =
          Box::new(move |sections, _md| {
            Python::attach(|py| {
              let py_sections = PyList::empty(py);
              for s in sections {
                let py_sec = Section::from_core(py, s).expect("section conversion");
                let _ = py_sections.append(py_sec);
              }
              let py_md = MdFile {
                inner: md_curation::file::MdFile::new(self_path.clone(), self_fm),
              }
              .into_pyobject(py)
              .expect("mdfile conversion");
              obj.call1(py, (py_sections, py_md))
                .and_then(|r| r.extract::<bool>(py))
                .unwrap_or(false)
            })
          });
        filter
      });
    conv(self.inner.split_to_bits(
      source_script,
      mixed_languages_in_titles,
      bits_dir_url.as_deref(),
      maybe_use_dravidian_variant,
      target_fm,
      add_short_title,
      deromanize,
      start_index,
      dry_run,
      max_length,
      max_depth,
      filter_fn.as_deref(),
    ))
  }

  #[pyo3(signature = (content_transformer=None, metadata_transformer=None, dry_run=false, *args, **kwargs))]
  fn transform(
    &mut self,
    py: Python<'_>,
    content_transformer: Option<Py<PyAny>>,
    metadata_transformer: Option<Py<PyAny>>,
    dry_run: bool,
    args: &Bound<'_, PyTuple>,
    kwargs: Option<&Bound<'_, PyDict>>,
  ) -> PyResult<Option<Py<PyAny>>> {
    let (mut metadata, mut content) = conv(self.inner.read())?;
    metadata.insert(
      "_file_path".to_string(),
      serde_json::Value::String(self.inner.file_path.clone()),
    );
    let mut update_needed = false;
    if let Some(ct) = &content_transformer {
      let meta_py = metadata_to_py_dict(py, &metadata)?;
      let mut call_args: Vec<Py<PyAny>> = vec![content.clone().into_pyobject(py)?.into_any().unbind()];
      // Build (content, metadata=..., *args, **kwargs) call manually.
      let kwargs_dict = kwargs.cloned().unwrap_or_else(|| PyDict::new(py));
      kwargs_dict.set_item("metadata", meta_py.bind(py).clone())?;
      for a in args.iter() {
        call_args.push(a.unbind());
      }
      // Use call with args tuple + kwargs: reconstruct via PyAny call.
      let ct_bound = ct.bind(py);
      let args_tuple = PyTuple::new(py, call_args)?;
      let result = ct_bound.call(args_tuple, Some(&kwargs_dict))?;
      if result.is_none() {
        return Ok(None);
      }
      let content_new: String = result.extract()?;
      update_needed |= content.trim() != content_new.trim();
      content = content_new;
      let _ = meta_py;
    }
    if let Some(mt) = &metadata_transformer {
      let meta_copy = metadata.clone();
      let meta_py = metadata_to_py_dict(py, &meta_copy)?;
      let mut call_args: Vec<Py<PyAny>> = vec![content.clone().into_pyobject(py)?.into_any().unbind(), meta_py.clone_ref(py)];
      for a in args.iter() {
        call_args.push(a.unbind());
      }
      let mt_bound = mt.bind(py);
      let args_tuple = PyTuple::new(py, call_args)?;
      let result = mt_bound.call(args_tuple, kwargs)?;
      let new_meta_obj: Bound<'_, PyDict> = result.cast_into()?;
      let new_metadata = py_dict_to_metadata(&new_meta_obj)?;
      update_needed |= metadata != new_metadata;
      metadata = new_metadata;
    }
    if metadata.contains_key("_file_path") {
      metadata.shift_remove("_file_path");
    } else {
      return Err(PyKeyError::new_err("_file_path"));
    }
    if update_needed {
      conv(self.inner.dump_to_file(&metadata, &content, dry_run, false))?;
    }
    Ok(Some(py.None()))
  }
}

fn metadata_with_title() -> Metadata {
  let mut m = Metadata::new();
  m.insert("title".to_string(), serde_json::Value::String(String::new()));
  m
}

// ---------- Section / HeadingMatch / RawSection ----------

#[pyclass]
struct Section {
  inner: md_curation::content_processor::section_helper::Section,
}

impl Section {
  fn from_core(py: Python<'_>, s: &md_curation::content_processor::section_helper::Section) -> PyResult<Py<PyAny>> {
    Ok(Py::new(
      py,
      Section {
        inner: s.clone(),
      },
    )?
    .into_py_any(py).expect("into_py_any"))
  }
}

#[pymethods]
impl Section {
  #[new]
  #[pyo3(signature = (title=None, header_prefix="# ", lines=None))]
  fn new(title: Option<String>, header_prefix: &str, lines: Option<Vec<String>>) -> Self {
    Self {
      inner: md_curation::content_processor::section_helper::Section::new(
        title,
        header_prefix.to_string(),
        lines.unwrap_or_default(),
      ),
    }
  }

  #[getter]
  fn title(&self) -> Option<String> {
    self.inner.title.clone()
  }
  #[setter]
  fn set_title(&mut self, v: Option<String>) {
    self.inner.title = v;
  }
  #[getter]
  fn header_prefix(&self) -> String {
    self.inner.header_prefix.clone()
  }
  #[setter]
  fn set_header_prefix(&mut self, v: String) {
    self.inner.header_prefix = v;
  }
  #[getter]
  fn lines(&self) -> Vec<String> {
    self.inner.lines.clone()
  }
  #[setter]
  fn set_lines(&mut self, v: Vec<String>) {
    self.inner.lines = v;
  }

  fn __repr__(&self) -> String {
    self.inner.repr()
  }

  fn to_md(&self) -> String {
    self.inner.to_md()
  }
}

#[pyclass(get_all)]
struct HeadingMatch {
  level: usize,
  title: String,
  line: String,
  start: usize,
  end: usize,
}

#[pymethods]
impl HeadingMatch {
  #[new]
  #[pyo3(signature = (level, title, line, start, end))]
  fn new(level: usize, title: String, line: String, start: usize, end: usize) -> Self {
    Self { level, title, line, start, end }
  }

  #[getter]
  fn normalized_title(&self) -> String {
    md_curation::content_processor::section_helper::HeadingMatch {
      level: self.level,
      title: self.title.clone(),
      line: self.line.clone(),
      start: self.start,
      end: self.end,
    }
    .normalized_title()
  }

  fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
    if let Ok(o) = other.extract::<HeadingMatchRef>() {
      o.level == self.level
        && o.title == self.title
        && o.line == self.line
        && o.start == self.start
        && o.end == self.end
    } else {
      false
    }
  }

  fn __repr__(&self) -> String {
    format!(
      "HeadingMatch(level={}, title={}, line={}, start={}, end={})",
      self.level,
      md_curation::content_processor::section_helper::py_repr_str(&self.title),
      md_curation::content_processor::section_helper::py_repr_str(&self.line),
      self.start,
      self.end
    )
  }
}

struct HeadingMatchRef {
  level: usize,
  title: String,
  line: String,
  start: usize,
  end: usize,
}

impl<'a, 'py> FromPyObject<'a, 'py> for HeadingMatchRef {
  type Error = PyErr;
  fn extract(obj: Borrowed<'a, 'py, PyAny>) -> PyResult<Self> {
    let h: PyRef<'py, HeadingMatch> = obj.extract()?;
    Ok(Self {
      level: h.level,
      title: h.title.clone(),
      line: h.line.clone(),
      start: h.start,
      end: h.end,
    })
  }
}

#[pyclass]
struct RawSection {
  inner: md_curation::content_processor::section_helper::RawSection,
}

#[pymethods]
impl RawSection {
  #[new]
  #[pyo3(signature = (level, title, heading_line, start, end, raw))]
  fn new(level: usize, title: String, heading_line: String, start: usize, end: usize, raw: String) -> Self {
    Self {
      inner: md_curation::content_processor::section_helper::RawSection {
        level,
        title,
        heading_line,
        start,
        end,
        raw,
      },
    }
  }

  #[getter]
  fn level(&self) -> usize {
    self.inner.level
  }
  #[getter]
  fn title(&self) -> String {
    self.inner.title.clone()
  }
  #[getter]
  fn heading_line(&self) -> String {
    self.inner.heading_line.clone()
  }
  #[getter]
  fn start(&self) -> usize {
    self.inner.start
  }
  #[getter]
  fn end(&self) -> usize {
    self.inner.end
  }
  #[getter]
  fn raw(&self) -> String {
    self.inner.raw.clone()
  }
  #[getter]
  fn body(&self) -> String {
    self.inner.body()
  }
  #[getter]
  fn normalized_title(&self) -> String {
    self.inner.normalized_title()
  }

  #[pyo3(signature = (level=None, skip_details=false, skip_js_includes=false, exact_level=true, min_level=None, max_level=None))]
  fn subsections(
    &self,
    level: Option<usize>,
    skip_details: bool,
    skip_js_includes: bool,
    exact_level: bool,
    min_level: Option<usize>,
    max_level: Option<usize>,
  ) -> PyResult<(String, Vec<RawSection>)> {
    conv(self.inner.subsections(level, exact_level, min_level, max_level, skip_details, skip_js_includes))
      .map(|(preamble, secs)| {
        (
          preamble,
          secs.into_iter()
            .map(|s| RawSection { inner: s })
            .collect::<Vec<_>>(),
        )
      })
  }

  fn __repr__(&self) -> String {
    format!(
      "RawSection(level={}, title={}, heading_line={}, start={}, end={}, raw={})",
      self.inner.level,
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.title),
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.heading_line),
      self.inner.start,
      self.inner.end,
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.raw)
    )
  }
}

// ---------- Detail / DetailBlock / DetailTitleCapture ----------

#[pyclass(subclass)]
struct Detail {
  inner: md_curation::content_processor::details::model::Detail,
}

#[pymethods]
impl Detail {
  #[new]
  #[pyo3(signature = (title, content))]
  fn new(title: Option<String>, content: String) -> Self {
    Self {
      inner: md_curation::content_processor::details::model::Detail::new(title, content),
    }
  }

  #[getter]
  fn title(&self) -> Option<String> {
    self.inner.title.clone()
  }
  #[setter]
  fn set_title(&mut self, v: Option<String>) {
    self.inner.title = v;
  }
  #[getter]
  fn content(&self) -> String {
    self.inner.content.clone()
  }
  #[setter]
  fn set_content(&mut self, v: String) {
    self.inner.content = v;
  }

  #[pyo3(signature = (attributes_str=None))]
  fn to_md_html(&self, attributes_str: Option<&str>) -> PyResult<String> {
    conv(self.inner.to_md_html(attributes_str))
  }
}

type CoreDetailBlock = md_curation::content_processor::details::common::DetailBlock;

#[pyclass]
struct DetailBlock {
  inner: CoreDetailBlock,
}

impl DetailBlock {
  fn from_core(b: &CoreDetailBlock) -> Self {
    Self { inner: b.clone() }
  }
}

#[pymethods]
impl DetailBlock {
  #[allow(clippy::too_many_arguments)]
  #[new]
  #[pyo3(signature = (start, end, attrs, title, body, body_start, close_start, raw, title_raw="", body_raw="", open_end=0, depth=0, has_children=false, has_summary=true))]
  fn new(
    start: usize,
    end: usize,
    attrs: String,
    title: String,
    body: String,
    body_start: usize,
    close_start: usize,
    raw: String,
    title_raw: &str,
    body_raw: &str,
    open_end: usize,
    depth: usize,
    has_children: bool,
    has_summary: bool,
  ) -> Self {
    Self {
      inner: CoreDetailBlock {
        start,
        end,
        attrs,
        title,
        body,
        body_start,
        close_start,
        raw,
        title_raw: title_raw.to_string(),
        body_raw: body_raw.to_string(),
        open_end,
        depth,
        has_children,
        has_summary,
      },
    }
  }

  #[getter]
  fn start(&self) -> usize { self.inner.start }
  #[getter]
  fn end(&self) -> usize { self.inner.end }
  #[getter]
  fn attrs(&self) -> String { self.inner.attrs.clone() }
  #[getter]
  fn title(&self) -> String { self.inner.title.clone() }
  #[getter]
  fn body(&self) -> String { self.inner.body.clone() }
  #[getter]
  fn body_start(&self) -> usize { self.inner.body_start }
  #[getter]
  fn close_start(&self) -> usize { self.inner.close_start }
  #[getter]
  fn raw(&self) -> String { self.inner.raw.clone() }
  #[getter]
  fn title_raw(&self) -> String { self.inner.title_raw.clone() }
  #[getter]
  fn body_raw(&self) -> String { self.inner.body_raw.clone() }
  #[getter]
  fn open_end(&self) -> usize { self.inner.open_end }
  #[getter]
  fn depth(&self) -> usize { self.inner.depth }
  #[getter]
  fn has_children(&self) -> bool { self.inner.has_children }
  #[getter]
  fn has_summary(&self) -> bool { self.inner.has_summary }

  fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
    if let Ok(o) = other.extract::<PyRef<'_, DetailBlock>>() {
      o.inner == self.inner
    } else {
      false
    }
  }

  fn __repr__(&self) -> String {
    let b = &self.inner;
    format!(
      "DetailBlock(start={}, end={}, attrs={}, title={}, body={}, body_start={}, close_start={}, raw={}, title_raw={}, body_raw={}, open_end={}, depth={}, has_children={}, has_summary={})",
      b.start,
      b.end,
      md_curation::content_processor::section_helper::py_repr_str(&b.attrs),
      md_curation::content_processor::section_helper::py_repr_str(&b.title),
      md_curation::content_processor::section_helper::py_repr_str(&b.body),
      b.body_start,
      b.close_start,
      md_curation::content_processor::section_helper::py_repr_str(&b.raw),
      md_curation::content_processor::section_helper::py_repr_str(&b.title_raw),
      md_curation::content_processor::section_helper::py_repr_str(&b.body_raw),
      b.open_end,
      b.depth,
      b.has_children,
      b.has_summary
    )
  }
}

#[pyclass]
struct DetailTitleCapture {
  inner: md_curation::content_processor::details::common::DetailTitleCapture,
}

#[pymethods]
impl DetailTitleCapture {
  #[new]
  #[pyo3(signature = (block, key))]
  fn new(block: &Bound<'_, PyAny>, key: String) -> PyResult<Self> {
    let block_ref = block.cast::<DetailBlock>()?;
    Ok(Self {
      inner: md_curation::content_processor::details::common::DetailTitleCapture {
        block: block_ref.borrow().inner.clone(),
        key,
      },
    })
  }

  #[getter]
  fn block(&self) -> DetailBlock {
    DetailBlock::from_core(&self.inner.block)
  }
  #[getter]
  fn key(&self) -> String {
    self.inner.key.clone()
  }
  #[getter]
  fn start(&self) -> usize {
    self.inner.start()
  }
  #[getter]
  fn end(&self) -> usize {
    self.inner.end()
  }

  #[pyo3(signature = (idx=0))]
  fn group(&self, idx: usize) -> String {
    self.inner.group(idx)
  }

  fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
    if let Ok(o) = other.extract::<PyRef<'_, DetailTitleCapture>>() {
      o.inner == self.inner
    } else {
      false
    }
  }

  fn __repr__(&self) -> String {
    format!(
      "DetailTitleCapture(block={}, key={})",
      DetailBlock::from_core(&self.inner.block).__repr__(),
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.key)
    )
  }
}

// ---------- JsIncludeBlock / Include ----------

type CoreJsIncludeBlock = md_curation::content_processor::include::seeker::JsIncludeBlock;

#[pyclass]
struct JsIncludeBlock {
  inner: CoreJsIncludeBlock,
}

impl JsIncludeBlock {
  fn from_core(b: &CoreJsIncludeBlock) -> Self {
    Self { inner: b.clone() }
  }
}

#[pymethods]
impl JsIncludeBlock {
  #[allow(clippy::too_many_arguments)]
  #[new]
  #[pyo3(signature = (start, open_end, close_start, end, open_tag, raw, body_raw, url, title, h1_level, collapsed, depth=0, has_nested_includes=false))]
  fn new(
    start: usize,
    open_end: usize,
    close_start: usize,
    end: usize,
    open_tag: String,
    raw: String,
    body_raw: String,
    url: String,
    title: Option<String>,
    h1_level: Option<String>,
    collapsed: bool,
    depth: usize,
    has_nested_includes: bool,
  ) -> Self {
    Self {
      inner: CoreJsIncludeBlock {
        start,
        open_end,
        close_start,
        end,
        open_tag,
        raw,
        body_raw,
        url,
        title,
        h1_level,
        collapsed,
        depth,
        has_nested_includes,
      },
    }
  }

  #[getter]
  fn start(&self) -> usize { self.inner.start }
  #[getter]
  fn open_end(&self) -> usize { self.inner.open_end }
  #[getter]
  fn close_start(&self) -> usize { self.inner.close_start }
  #[getter]
  fn end(&self) -> usize { self.inner.end }
  #[getter]
  fn open_tag(&self) -> String { self.inner.open_tag.clone() }
  #[getter]
  fn raw(&self) -> String { self.inner.raw.clone() }
  #[getter]
  fn body_raw(&self) -> String { self.inner.body_raw.clone() }
  #[getter]
  fn url(&self) -> String { self.inner.url.clone() }
  #[getter]
  fn title(&self) -> Option<String> { self.inner.title.clone() }
  #[getter]
  fn h1_level(&self) -> Option<String> { self.inner.h1_level.clone() }
  #[getter]
  fn collapsed(&self) -> bool { self.inner.collapsed }
  #[getter]
  fn depth(&self) -> usize { self.inner.depth }
  #[getter]
  fn has_nested_includes(&self) -> bool { self.inner.has_nested_includes }
  #[getter]
  fn body_start(&self) -> usize { self.inner.body_start() }
  #[getter]
  fn body_end(&self) -> usize { self.inner.body_end() }
  #[getter]
  fn body(&self) -> String { self.inner.body() }

  fn attrs_dict(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
    let dict = PyDict::new(py);
    for (k, v) in self.inner.attrs_dict() {
      dict.set_item(k, v)?;
    }
    Ok(dict.into_py_any(py).expect("into_py_any"))
  }

  #[pyo3(signature = (name, default=None))]
  fn get_attr(&self, name: &str, default: Option<String>) -> Option<String> {
    self.inner.get_attr(name, default.as_deref())
  }

  fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
    if let Ok(o) = other.extract::<PyRef<'_, JsIncludeBlock>>() {
      o.inner == self.inner
    } else {
      false
    }
  }

  fn __repr__(&self) -> String {
    let b = &self.inner;
    format!(
      "JsIncludeBlock(start={}, open_end={}, close_start={}, end={}, open_tag={}, raw={}, body_raw={}, url={}, title={}, h1_level={}, collapsed={}, depth={}, has_nested_includes={})",
      b.start,
      b.open_end,
      b.close_start,
      b.end,
      md_curation::content_processor::section_helper::py_repr_str(&b.open_tag),
      md_curation::content_processor::section_helper::py_repr_str(&b.raw),
      md_curation::content_processor::section_helper::py_repr_str(&b.body_raw),
      md_curation::content_processor::section_helper::py_repr_str(&b.url),
      match &b.title {
        Some(t) => md_curation::content_processor::section_helper::py_repr_str(t),
        None => "None".to_string(),
      },
      match &b.h1_level {
        Some(t) => md_curation::content_processor::section_helper::py_repr_str(t),
        None => "None".to_string(),
      },
      b.collapsed,
      b.depth,
      b.has_nested_includes
    )
  }
}

type CoreInclude = md_curation::content_processor::include::model::Include;
type IncludeH1Level = md_curation::content_processor::include::model::IncludeH1Level;
type IncludeTitle = md_curation::content_processor::include::model::IncludeTitle;

fn h1_from_py(obj: &Option<Bound<'_, PyAny>>) -> PyResult<Option<IncludeH1Level>> {
  match obj {
    None => Ok(None),
    Some(o) if o.is_none() => Ok(None),
    Some(o) => {
      if let Ok(i) = o.extract::<i64>() {
        Ok(Some(IncludeH1Level::Int(i)))
      } else {
        Ok(Some(IncludeH1Level::Str(path_to_string(o))))
      }
    }
  }
}

fn title_from_py(obj: &Option<Bound<'_, PyAny>>) -> PyResult<Option<IncludeTitle>> {
  match obj {
    None => Ok(None),
    Some(o) if o.is_none() => Ok(None),
    Some(o) => {
      if let Ok(b) = o.extract::<bool>() {
        if o.is_instance_of::<PyBool>() {
          return Ok(Some(IncludeTitle::Bool(b)));
        }
      }
      Ok(Some(IncludeTitle::Str(path_to_string(o))))
    }
  }
}

#[pyclass(subclass)]
struct Include {
  inner: CoreInclude,
}

#[pymethods]
impl Include {
  #[allow(clippy::too_many_arguments)]
  #[new]
  #[pyo3(signature = (url, field_names=None, classes=None, title=None, h1_level=None, extra_attributes="", include_title=None, collapsed=false, unfilled=false, body=" "))]
  fn new(
    url: String,
    field_names: Option<Vec<String>>,
    classes: Option<Vec<String>>,
    title: Option<String>,
    h1_level: Option<Bound<'_, PyAny>>,
    extra_attributes: &str,
    include_title: Option<Bound<'_, PyAny>>,
    collapsed: bool,
    unfilled: bool,
    body: Option<&str>,
  ) -> PyResult<Self> {
    Ok(Self {
      inner: CoreInclude {
        url,
        field_names,
        classes,
        title,
        h1_level: h1_from_py(&h1_level)?,
        extra_attributes: extra_attributes.to_string(),
        include_title: title_from_py(&include_title)?,
        collapsed,
        unfilled,
        body: body.map(|b| b.to_string()),
      },
    })
  }

  fn to_html_str(&self) -> String {
    self.inner.to_html_str()
  }

  #[getter]
  fn url(&self) -> String { self.inner.url.clone() }
  #[setter]
  fn set_url(&mut self, v: String) { self.inner.url = v; }
  #[getter]
  fn field_names(&self) -> Option<Vec<String>> { self.inner.field_names.clone() }
  #[setter]
  fn set_field_names(&mut self, v: Option<Vec<String>>) { self.inner.field_names = v; }
  #[getter]
  fn classes(&self) -> Option<Vec<String>> { self.inner.classes.clone() }
  #[setter]
  fn set_classes(&mut self, v: Option<Vec<String>>) { self.inner.classes = v; }
  #[getter]
  fn title(&self) -> Option<String> { self.inner.title.clone() }
  #[setter]
  fn set_title(&mut self, v: Option<String>) { self.inner.title = v; }
  #[getter]
  fn h1_level(&self, py: Python<'_>) -> Py<PyAny> {
    match &self.inner.h1_level {
      Some(md_curation::content_processor::include::model::IncludeH1Level::Int(i)) => i.into_py_any(py).expect("into_py_any"),
      Some(md_curation::content_processor::include::model::IncludeH1Level::Str(s)) => s.into_py_any(py).expect("into_py_any"),
      None => py.None(),
    }
  }
  #[setter]
  fn set_h1_level(&mut self, v: &Bound<'_, PyAny>) -> PyResult<()> {
    let o = Some(v.clone());
    self.inner.h1_level = h1_from_py(&o)?;
    Ok(())
  }
  #[getter]
  fn extra_attributes(&self) -> String { self.inner.extra_attributes.clone() }
  #[setter]
  fn set_extra_attributes(&mut self, v: String) { self.inner.extra_attributes = v; }
  #[getter]
  fn include_title(&self, py: Python<'_>) -> Py<PyAny> {
    match &self.inner.include_title {
      Some(md_curation::content_processor::include::model::IncludeTitle::Bool(b)) => b.into_py_any(py).expect("into_py_any"),
      Some(md_curation::content_processor::include::model::IncludeTitle::Str(s)) => s.into_py_any(py).expect("into_py_any"),
      None => py.None(),
    }
  }
  #[setter]
  fn set_include_title(&mut self, v: &Bound<'_, PyAny>) -> PyResult<()> {
    let o = Some(v.clone());
    self.inner.include_title = title_from_py(&o)?;
    Ok(())
  }
  #[getter]
  fn collapsed(&self) -> bool { self.inner.collapsed }
  #[setter]
  fn set_collapsed(&mut self, v: bool) { self.inner.collapsed = v; }
  #[getter]
  fn unfilled(&self) -> bool { self.inner.unfilled }
  #[setter]
  fn set_unfilled(&mut self, v: bool) { self.inner.unfilled = v; }
  #[getter]
  fn body(&self) -> Option<String> { self.inner.body.clone() }
  #[setter]
  fn set_body(&mut self, v: Option<String>) { self.inner.body = v; }
}

// ---------- Footnote ----------

#[pyclass]
struct Footnote {
  inner: md_curation::content_processor::footnote::helper::Footnote,
}

#[pymethods]
impl Footnote {
  #[new]
  #[pyo3(signature = (id_str, content))]
  fn new(id_str: String, content: String) -> Self {
    Self {
      inner: md_curation::content_processor::footnote::helper::Footnote::new(id_str, &content),
    }
  }

  #[getter]
  fn id_str(&self) -> String {
    self.inner.id_str.clone()
  }
  #[setter]
  fn set_id_str(&mut self, v: String) {
    self.inner.id_str = v;
  }
  #[getter]
  fn content(&self) -> String {
    self.inner.content.clone()
  }
  #[setter]
  fn set_content(&mut self, v: String) {
    self.inner.content = v.trim().to_string();
  }

  fn get_reference(&self) -> String {
    self.inner.get_reference()
  }
  fn to_single_line_definition(&self) -> String {
    self.inner.to_single_line_definition()
  }
  fn to_multi_line_definition(&self) -> String {
    self.inner.to_multi_line_definition()
  }
  fn to_definition(&self) -> String {
    self.inner.to_definition()
  }
}


fn py_tuple_from_objs(py: Python<'_>, objs: Vec<Py<PyAny>>) -> PyResult<Py<PyAny>> {
  Ok(pyo3::types::PyTuple::new(py, objs)?.into_py_any(py).expect("into_py_any"))
}

// ---------- include report types ----------

macro_rules! report_class {
  ($pyname:ident, $core:ty, $name:literal) => {
    #[pyclass]
    struct $pyname {
      inner: $core,
    }
    impl $pyname {
      fn from_core(inner: $core) -> Self {
        Self { inner }
      }
    }
  };
}
use report_class;

report_class!(BrokenIncludePy, md_curation::content_processor::include::seeker::BrokenInclude, "BrokenInclude");
report_class!(TagBalanceIssuePy, md_curation::content_processor::include::seeker::TagBalanceIssue, "TagBalanceIssue");
report_class!(IncludeAuditReportPy, md_curation::content_processor::include::seeker::IncludeAuditReport, "IncludeAuditReport");
report_class!(VpIncludeTitleViolationPy, md_curation::content_processor::include::fixer::VpIncludeTitleViolation, "VpIncludeTitleViolation");
report_class!(VpIncludeTitleAuditReportPy, md_curation::content_processor::include::fixer::VpIncludeTitleAuditReport, "VpIncludeTitleAuditReport");
report_class!(IncludeTitleChangePy, md_curation::content_processor::include::fixer::IncludeTitleChange, "IncludeTitleChange");
report_class!(IncludeTitleFixReportPy, md_curation::content_processor::include::fixer::IncludeTitleFixReport, "IncludeTitleFixReport");
report_class!(IncludeHeadingIssuePy, md_curation::content_processor::include::heading_fixer::IncludeHeadingIssue, "IncludeHeadingIssue");
report_class!(IncludeHeadingChangePy, md_curation::content_processor::include::heading_fixer::IncludeHeadingChange, "IncludeHeadingChange");
report_class!(IncludeHeadingFixReportPy, md_curation::content_processor::include::heading_fixer::IncludeHeadingFixReport, "IncludeHeadingFixReport");

#[pymethods]
impl BrokenIncludePy {
  #[new]
  #[pyo3(signature = (file_path, line_number, url, reason="missing_target"))]
  fn new(file_path: String, line_number: usize, url: String, reason: &str) -> Self {
    Self {
      inner: md_curation::content_processor::include::seeker::BrokenInclude {
        file_path,
        line_number,
        url,
        reason: reason.to_string(),
      },
    }
  }
  #[getter]
  fn file_path(&self) -> String { self.inner.file_path.clone() }
  #[getter]
  fn line_number(&self) -> usize { self.inner.line_number }
  #[getter]
  fn url(&self) -> String { self.inner.url.clone() }
  #[getter]
  fn reason(&self) -> String { self.inner.reason.clone() }
  fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
    if let Ok(o) = other.extract::<PyRef<'_, BrokenIncludePy>>() { o.inner == self.inner } else { false }
  }
  fn __repr__(&self) -> String {
    format!(
      "BrokenInclude(file_path={}, line_number={}, url={}, reason={})",
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.file_path),
      self.inner.line_number,
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.url),
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.reason)
    )
  }
}

#[pymethods]
impl TagBalanceIssuePy {
  #[new]
  #[pyo3(signature = (file_path, details_delta, div_delta, underflow=false))]
  fn new(file_path: String, details_delta: i64, div_delta: i64, underflow: bool) -> Self {
    Self {
      inner: md_curation::content_processor::include::seeker::TagBalanceIssue {
        file_path,
        details_delta,
        div_delta,
        underflow,
      },
    }
  }
  #[getter]
  fn file_path(&self) -> String { self.inner.file_path.clone() }
  #[getter]
  fn details_delta(&self) -> i64 { self.inner.details_delta }
  #[getter]
  fn div_delta(&self) -> i64 { self.inner.div_delta }
  #[getter]
  fn underflow(&self) -> bool { self.inner.underflow }
  fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
    if let Ok(o) = other.extract::<PyRef<'_, TagBalanceIssuePy>>() { o.inner == self.inner } else { false }
  }
  fn __repr__(&self) -> String {
    format!(
      "TagBalanceIssue(file_path={}, details_delta={}, div_delta={}, underflow={})",
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.file_path),
      self.inner.details_delta,
      self.inner.div_delta,
      self.inner.underflow
    )
  }
}

#[pymethods]
impl IncludeAuditReportPy {
  #[new]
  #[pyo3(signature = (broken_includes, unbalanced_files, scanned_files))]
  fn new(broken_includes: Vec<Bound<'_, PyAny>>, unbalanced_files: Vec<Bound<'_, PyAny>>, scanned_files: usize) -> PyResult<Self> {
    let mut bi = Vec::new();
    for item in &broken_includes {
      bi.push(item.cast::<BrokenIncludePy>()?.borrow().inner.clone());
    }
    let mut uf = Vec::new();
    for item in &unbalanced_files {
      uf.push(item.cast::<TagBalanceIssuePy>()?.borrow().inner.clone());
    }
    Ok(Self {
      inner: md_curation::content_processor::include::seeker::IncludeAuditReport {
        broken_includes: bi,
        unbalanced_files: uf,
        scanned_files,
      },
    })
  }
  #[getter]
  fn broken_includes(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
    let objs: Vec<Py<PyAny>> = self.inner.broken_includes.iter().map(|b| BrokenIncludePy::from_core(b.clone()).into_pyobject(py).map(|o| o.into_py_any(py).expect("into_py_any"))).collect::<PyResult<Vec<Py<PyAny>>>>()?;
    py_tuple_from_objs(py, objs)
  }
  #[getter]
  fn unbalanced_files(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
    let objs: Vec<Py<PyAny>> = self.inner.unbalanced_files.iter().map(|b| TagBalanceIssuePy::from_core(b.clone()).into_pyobject(py).map(|o| o.into_py_any(py).expect("into_py_any"))).collect::<PyResult<Vec<Py<PyAny>>>>()?;
    py_tuple_from_objs(py, objs)
  }
  #[getter]
  fn scanned_files(&self) -> usize { self.inner.scanned_files }
  fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
    if let Ok(o) = other.extract::<PyRef<'_, IncludeAuditReportPy>>() { o.inner == self.inner } else { false }
  }
  fn __repr__(&self) -> String {
    format!(
      "IncludeAuditReport(broken_includes={:?}, unbalanced_files={:?}, scanned_files={})",
      self.inner.broken_includes.len(),
      self.inner.unbalanced_files.len(),
      self.inner.scanned_files
    )
  }
}

#[pymethods]
impl VpIncludeTitleViolationPy {
  #[allow(clippy::too_many_arguments)]
  #[new]
  #[pyo3(signature = (file_path, url, reason, title, includetitle, suggested_title))]
  fn new(
    file_path: String,
    url: String,
    reason: String,
    title: Option<String>,
    includetitle: Option<String>,
    suggested_title: String,
  ) -> Self {
    Self {
      inner: md_curation::content_processor::include::fixer::VpIncludeTitleViolation {
        file_path,
        url,
        reason,
        title,
        includetitle,
        suggested_title,
      },
    }
  }
  #[getter]
  fn file_path(&self) -> String { self.inner.file_path.clone() }
  #[getter]
  fn url(&self) -> String { self.inner.url.clone() }
  #[getter]
  fn reason(&self) -> String { self.inner.reason.clone() }
  #[getter]
  fn title(&self) -> Option<String> { self.inner.title.clone() }
  #[getter]
  fn includetitle(&self) -> Option<String> { self.inner.includetitle.clone() }
  #[getter]
  fn suggested_title(&self) -> String { self.inner.suggested_title.clone() }
  fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
    if let Ok(o) = other.extract::<PyRef<'_, VpIncludeTitleViolationPy>>() { o.inner == self.inner } else { false }
  }
  fn __repr__(&self) -> String {
    format!(
      "VpIncludeTitleViolation(file_path={}, url={}, reason={}, title={}, includetitle={}, suggested_title={})",
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.file_path),
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.url),
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.reason),
      match &self.inner.title { Some(t) => md_curation::content_processor::section_helper::py_repr_str(t), None => "None".into() },
      match &self.inner.includetitle { Some(t) => md_curation::content_processor::section_helper::py_repr_str(t), None => "None".into() },
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.suggested_title)
    )
  }
}

#[pymethods]
impl VpIncludeTitleAuditReportPy {
  #[new]
  #[pyo3(signature = (violations, scanned_files=0, checked_includes=0, skipped_in_details_or_quoted=0))]
  fn new(
    violations: Vec<Bound<'_, PyAny>>,
    scanned_files: usize,
    checked_includes: usize,
    skipped_in_details_or_quoted: usize,
  ) -> PyResult<Self> {
    let mut vlist = Vec::new();
    for item in &violations {
      vlist.push(item.cast::<VpIncludeTitleViolationPy>()?.borrow().inner.clone());
    }
    Ok(Self {
      inner: md_curation::content_processor::include::fixer::VpIncludeTitleAuditReport {
        violations: vlist,
        scanned_files,
        checked_includes,
        skipped_in_details_or_quoted,
      },
    })
  }
  #[getter]
  fn violations(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
    let objs: Vec<Py<PyAny>> = self.inner.violations.iter().map(|v| VpIncludeTitleViolationPy::from_core(v.clone()).into_pyobject(py).map(|o| o.into_py_any(py).expect("into_py_any"))).collect::<PyResult<Vec<Py<PyAny>>>>()?;
    py_tuple_from_objs(py, objs)
  }
  #[getter]
  fn scanned_files(&self) -> usize { self.inner.scanned_files }
  #[getter]
  fn checked_includes(&self) -> usize { self.inner.checked_includes }
  #[getter]
  fn skipped_in_details_or_quoted(&self) -> usize { self.inner.skipped_in_details_or_quoted }
  fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
    if let Ok(o) = other.extract::<PyRef<'_, VpIncludeTitleAuditReportPy>>() { o.inner == self.inner } else { false }
  }
  fn __repr__(&self) -> String {
    format!(
      "VpIncludeTitleAuditReport(violations=<{} items>, scanned_files={}, checked_includes={}, skipped_in_details_or_quoted={})",
      self.inner.violations.len(),
      self.inner.scanned_files,
      self.inner.checked_includes,
      self.inner.skipped_in_details_or_quoted
    )
  }
}

#[pymethods]
impl IncludeTitleChangePy {
  #[allow(clippy::too_many_arguments)]
  #[new]
  #[pyo3(signature = (file_path, url, reason, old_title, new_title, old_includetitle, new_includetitle))]
  fn new(
    file_path: String,
    url: String,
    reason: String,
    old_title: Option<String>,
    new_title: Option<String>,
    old_includetitle: Option<String>,
    new_includetitle: Option<String>,
  ) -> Self {
    Self {
      inner: md_curation::content_processor::include::fixer::IncludeTitleChange {
        file_path,
        url,
        reason,
        old_title,
        new_title,
        old_includetitle,
        new_includetitle,
      },
    }
  }
  #[getter]
  fn file_path(&self) -> String { self.inner.file_path.clone() }
  #[getter]
  fn url(&self) -> String { self.inner.url.clone() }
  #[getter]
  fn reason(&self) -> String { self.inner.reason.clone() }
  #[getter]
  fn old_title(&self) -> Option<String> { self.inner.old_title.clone() }
  #[getter]
  fn new_title(&self) -> Option<String> { self.inner.new_title.clone() }
  #[getter]
  fn old_includetitle(&self) -> Option<String> { self.inner.old_includetitle.clone() }
  #[getter]
  fn new_includetitle(&self) -> Option<String> { self.inner.new_includetitle.clone() }
  fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
    if let Ok(o) = other.extract::<PyRef<'_, IncludeTitleChangePy>>() { o.inner == self.inner } else { false }
  }
  fn __repr__(&self) -> String {
    format!(
      "IncludeTitleChange(file_path={}, url={}, reason={}, old_title={}, new_title={}, old_includetitle={}, new_includetitle={})",
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.file_path),
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.url),
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.reason),
      match &self.inner.old_title { Some(t) => md_curation::content_processor::section_helper::py_repr_str(t), None => "None".into() },
      match &self.inner.new_title { Some(t) => md_curation::content_processor::section_helper::py_repr_str(t), None => "None".into() },
      match &self.inner.old_includetitle { Some(t) => md_curation::content_processor::section_helper::py_repr_str(t), None => "None".into() },
      match &self.inner.new_includetitle { Some(t) => md_curation::content_processor::section_helper::py_repr_str(t), None => "None".into() }
    )
  }
}

#[pymethods]
impl IncludeTitleFixReportPy {
  #[new]
  #[pyo3(signature = (changed_files, changes, propagated_files, scanned_files=0))]
  fn new(
    changed_files: Vec<String>,
    changes: Vec<Bound<'_, PyAny>>,
    propagated_files: Vec<String>,
    scanned_files: usize,
  ) -> PyResult<Self> {
    let mut clist = Vec::new();
    for item in &changes {
      clist.push(item.cast::<IncludeTitleChangePy>()?.borrow().inner.clone());
    }
    Ok(Self {
      inner: md_curation::content_processor::include::fixer::IncludeTitleFixReport {
        changed_files,
        changes: clist,
        propagated_files,
        scanned_files,
      },
    })
  }
  #[getter]
  fn changed_files(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
    let objs: Vec<Py<PyAny>> = self.inner.changed_files.iter().map(|s| s.into_py_any(py).expect("into_py_any")).collect();
    py_tuple_from_objs(py, objs)
  }
  #[getter]
  fn changes(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
    let objs: Vec<Py<PyAny>> = self.inner.changes.iter().map(|c| IncludeTitleChangePy::from_core(c.clone()).into_pyobject(py).map(|o| o.into_py_any(py).expect("into_py_any"))).collect::<PyResult<Vec<Py<PyAny>>>>()?;
    py_tuple_from_objs(py, objs)
  }
  #[getter]
  fn propagated_files(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
    let objs: Vec<Py<PyAny>> = self.inner.propagated_files.iter().map(|s| s.into_py_any(py).expect("into_py_any")).collect();
    py_tuple_from_objs(py, objs)
  }
  #[getter]
  fn scanned_files(&self) -> usize { self.inner.scanned_files }
  fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
    if let Ok(o) = other.extract::<PyRef<'_, IncludeTitleFixReportPy>>() { o.inner == self.inner } else { false }
  }
  fn __repr__(&self) -> String {
    format!(
      "IncludeTitleFixReport(changed_files={}, changes=<{} items>, propagated_files={}, scanned_files={})",
      self.inner.changed_files.len(),
      self.inner.changes.len(),
      self.inner.propagated_files.len(),
      self.inner.scanned_files
    )
  }
}

#[pymethods]
impl IncludeHeadingIssuePy {
  #[allow(clippy::too_many_arguments)]
  #[new]
  #[pyo3(signature = (file_path, line_number, url, enclosing_heading_level, current_new_level, suggested_new_level, reason, has_title_heading=false, target_min_heading_level=None, target_max_heading_level=None, target_heading_count=0))]
  fn new(
    file_path: String,
    line_number: usize,
    url: String,
    enclosing_heading_level: usize,
    current_new_level: Option<String>,
    suggested_new_level: String,
    reason: String,
    has_title_heading: bool,
    target_min_heading_level: Option<usize>,
    target_max_heading_level: Option<usize>,
    target_heading_count: usize,
  ) -> Self {
    Self {
      inner: md_curation::content_processor::include::heading_fixer::IncludeHeadingIssue {
        file_path,
        line_number,
        url,
        enclosing_heading_level,
        current_new_level,
        suggested_new_level,
        reason,
        has_title_heading,
        target_min_heading_level,
        target_max_heading_level,
        target_heading_count,
      },
    }
  }
  #[getter]
  fn file_path(&self) -> String { self.inner.file_path.clone() }
  #[getter]
  fn line_number(&self) -> usize { self.inner.line_number }
  #[getter]
  fn url(&self) -> String { self.inner.url.clone() }
  #[getter]
  fn enclosing_heading_level(&self) -> usize { self.inner.enclosing_heading_level }
  #[getter]
  fn current_new_level(&self) -> Option<String> { self.inner.current_new_level.clone() }
  #[getter]
  fn suggested_new_level(&self) -> String { self.inner.suggested_new_level.clone() }
  #[getter]
  fn reason(&self) -> String { self.inner.reason.clone() }
  #[getter]
  fn has_title_heading(&self) -> bool { self.inner.has_title_heading }
  #[getter]
  fn target_min_heading_level(&self) -> Option<usize> { self.inner.target_min_heading_level }
  #[getter]
  fn target_max_heading_level(&self) -> Option<usize> { self.inner.target_max_heading_level }
  #[getter]
  fn target_heading_count(&self) -> usize { self.inner.target_heading_count }
  fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
    if let Ok(o) = other.extract::<PyRef<'_, IncludeHeadingIssuePy>>() { o.inner == self.inner } else { false }
  }
  fn __repr__(&self) -> String {
    format!(
      "IncludeHeadingIssue(file_path={}, line_number={}, url={}, enclosing_heading_level={}, current_new_level={}, suggested_new_level={}, reason={})",
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.file_path),
      self.inner.line_number,
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.url),
      self.inner.enclosing_heading_level,
      match &self.inner.current_new_level { Some(t) => md_curation::content_processor::section_helper::py_repr_str(t), None => "None".into() },
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.suggested_new_level),
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.reason)
    )
  }
}

#[pymethods]
impl IncludeHeadingChangePy {
  #[new]
  #[pyo3(signature = (file_path, line_number, url, old_new_level, new_new_level, reason))]
  fn new(
    file_path: String,
    line_number: usize,
    url: String,
    old_new_level: Option<String>,
    new_new_level: String,
    reason: String,
  ) -> Self {
    Self {
      inner: md_curation::content_processor::include::heading_fixer::IncludeHeadingChange {
        file_path,
        line_number,
        url,
        old_new_level,
        new_new_level,
        reason: reason.to_string(),
      },
    }
  }
  #[getter]
  fn file_path(&self) -> String { self.inner.file_path.clone() }
  #[getter]
  fn line_number(&self) -> usize { self.inner.line_number }
  #[getter]
  fn url(&self) -> String { self.inner.url.clone() }
  #[getter]
  fn old_new_level(&self) -> Option<String> { self.inner.old_new_level.clone() }
  #[getter]
  fn new_new_level(&self) -> String { self.inner.new_new_level.clone() }
  #[getter]
  fn reason(&self) -> String { self.inner.reason.clone() }
  fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
    if let Ok(o) = other.extract::<PyRef<'_, IncludeHeadingChangePy>>() { o.inner == self.inner } else { false }
  }
  fn __repr__(&self) -> String {
    format!(
      "IncludeHeadingChange(file_path={}, line_number={}, url={}, old_new_level={}, new_new_level={}, reason={})",
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.file_path),
      self.inner.line_number,
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.url),
      match &self.inner.old_new_level { Some(t) => md_curation::content_processor::section_helper::py_repr_str(t), None => "None".into() },
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.new_new_level),
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.reason)
    )
  }
}

#[pymethods]
impl IncludeHeadingFixReportPy {
  #[new]
  #[pyo3(signature = (scanned_files, changed_files, changes, propagated_files, issues))]
  fn new(
    scanned_files: usize,
    changed_files: Vec<String>,
    changes: Vec<Bound<'_, PyAny>>,
    propagated_files: Vec<String>,
    issues: Vec<Bound<'_, PyAny>>,
  ) -> PyResult<Self> {
    let mut clist = Vec::new();
    for item in &changes {
      clist.push(item.cast::<IncludeHeadingChangePy>()?.borrow().inner.clone());
    }
    let mut ilist = Vec::new();
    for item in &issues {
      ilist.push(item.cast::<IncludeHeadingIssuePy>()?.borrow().inner.clone());
    }
    Ok(Self {
      inner: md_curation::content_processor::include::heading_fixer::IncludeHeadingFixReport {
        scanned_files,
        changed_files,
        changes: clist,
        propagated_files,
        issues: ilist,
      },
    })
  }
  #[getter]
  fn scanned_files(&self) -> usize { self.inner.scanned_files }
  #[getter]
  fn changed_files(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
    let objs: Vec<Py<PyAny>> = self.inner.changed_files.iter().map(|s| s.into_py_any(py).expect("into_py_any")).collect();
    py_tuple_from_objs(py, objs)
  }
  #[getter]
  fn changes(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
    let objs: Vec<Py<PyAny>> = self.inner.changes.iter().map(|c| IncludeHeadingChangePy::from_core(c.clone()).into_pyobject(py).map(|o| o.into_py_any(py).expect("into_py_any"))).collect::<PyResult<Vec<Py<PyAny>>>>()?;
    py_tuple_from_objs(py, objs)
  }
  #[getter]
  fn propagated_files(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
    let objs: Vec<Py<PyAny>> = self.inner.propagated_files.iter().map(|s| s.into_py_any(py).expect("into_py_any")).collect();
    py_tuple_from_objs(py, objs)
  }
  #[getter]
  fn issues(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
    let objs: Vec<Py<PyAny>> = self.inner.issues.iter().map(|i| IncludeHeadingIssuePy::from_core(i.clone()).into_pyobject(py).map(|o| o.into_py_any(py).expect("into_py_any"))).collect::<PyResult<Vec<Py<PyAny>>>>()?;
    py_tuple_from_objs(py, objs)
  }
  fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
    if let Ok(o) = other.extract::<PyRef<'_, IncludeHeadingFixReportPy>>() { o.inner == self.inner } else { false }
  }
  fn __repr__(&self) -> String {
    format!(
      "IncludeHeadingFixReport(scanned_files={}, changed_files={}, changes=<{} items>, propagated_files={}, issues=<{} items>)",
      self.inner.scanned_files,
      self.inner.changed_files.len(),
      self.inner.changes.len(),
      self.inner.propagated_files.len(),
      self.inner.issues.len()
    )
  }
}

// ---------- QuasiMatch / DefinitionMatch pyclasses ----------

#[pyclass]
struct QuasiMatchPy {
  inner: md_curation::content_processor::QuasiMatch,
}

#[pymethods]
impl QuasiMatchPy {
  fn group(&self, idx: usize) -> String {
    self.inner.group(idx)
  }
  fn groups(&self) -> Vec<String> {
    self.inner.groups.clone()
  }
  fn start(&self) -> usize {
    self.inner.start
  }
  fn end(&self) -> usize {
    self.inner.end
  }
  fn span(&self) -> (usize, usize) {
    (self.inner.start, self.inner.end)
  }
  #[getter]
  fn full(&self) -> String {
    self.inner.full.clone()
  }
  #[getter]
  fn group1(&self) -> String {
    self.inner.group(1)
  }
}

#[pyclass]
struct DefinitionMatchPy {
  inner: md_curation::content_processor::footnote::helper::DefinitionMatch,
}

#[pymethods]
impl DefinitionMatchPy {
  #[pyo3(signature = (idx=0))]
  fn group(&self, idx: usize) -> String {
    match idx {
      0 => self.inner.full.clone(),
      1 => self.inner.reference.clone(),
      2 => self.inner.id.clone(),
      3 => self.inner.content.clone(),
      _ => String::new(),
    }
  }
  fn groups(&self) -> Vec<String> {
    vec![
      self.inner.reference.clone(),
      self.inner.id.clone(),
      self.inner.content.clone(),
    ]
  }
  fn start(&self) -> usize {
    self.inner.start
  }
  fn end(&self) -> usize {
    self.inner.end
  }
  fn span(&self) -> (usize, usize) {
    (self.inner.start, self.inner.end)
  }
  #[getter]
  fn full(&self) -> String {
    self.inner.full.clone()
  }
  #[getter]
  fn reference(&self) -> String {
    self.inner.reference.clone()
  }
  #[getter]
  fn id(&self) -> String {
    self.inner.id.clone()
  }
  #[getter]
  fn content(&self) -> String {
    self.inner.content.clone()
  }
}

// ---------- section_helper bindings ----------

fn to_py_section(s: &md_curation::content_processor::section_helper::Section) -> Section {
  Section { inner: s.clone() }
}

fn to_py_raw_section(s: md_curation::content_processor::section_helper::RawSection) -> RawSection {
  RawSection { inner: s }
}

#[pyfunction]
fn get_lines_till_section(lines_in: Vec<String>) -> (Vec<String>, Vec<String>) {
  md_curation::content_processor::section_helper::get_lines_till_section(&lines_in)
}

#[pyfunction]
fn reduce_section_depth(lines_in: Vec<String>, hashes_to_reduce: &str) -> Vec<String> {
  md_curation::content_processor::section_helper::reduce_section_depth(&lines_in, hashes_to_reduce)
}

#[pyfunction]
#[pyo3(signature = (text, dash="##", equals="###"))]
fn convert_heading_style(text: &str, dash: &str, equals: &str) -> String {
  md_curation::content_processor::section_helper::convert_heading_style(text, dash, equals)
}

#[pyfunction]
fn replace_standalone_dash_lines_with_underscores(text: &str) -> String {
  md_curation::content_processor::section_helper::replace_standalone_dash_lines_with_underscores(text)
}

#[pyfunction]
fn get_sections(content: &str) -> (Vec<String>, Vec<Section>) {
  let (till, secs) = md_curation::content_processor::section_helper::get_sections(content);
  (till, secs.iter().map(to_py_section).collect())
}

#[pyfunction]
fn get_section(lines_in: Vec<String>) -> (Option<Section>, Vec<String>) {
  let (sec, remaining) =
    md_curation::content_processor::section_helper::get_section(&lines_in);
  (sec.as_ref().map(to_py_section), remaining)
}

#[pyfunction]
fn repeat_sections_to_bold(content: &str) -> String {
  md_curation::content_processor::section_helper::repeat_sections_to_bold(content)
}

#[pyfunction]
fn split_to_sections(lines_in: Vec<String>) -> Vec<Section> {
  md_curation::content_processor::section_helper::split_to_sections(&lines_in)
    .iter()
    .map(to_py_section)
    .collect()
}

#[pyfunction]
fn get_section_lines(lines_in: Vec<String>, section_title: &str) -> Option<Vec<String>> {
  md_curation::content_processor::section_helper::get_section_lines(&lines_in, section_title)
}

#[pyfunction]
fn get_section_title(title_line: &str) -> Option<String> {
  md_curation::content_processor::section_helper::get_section_title(title_line)
}

#[pyfunction]
fn get_init_content_lines(lines_in: Vec<String>) -> Vec<String> {
  md_curation::content_processor::section_helper::get_init_content_lines(&lines_in)
}

#[pyfunction]
fn drop_sections(md_file: &Bound<'_, PyAny>, title_condition: &Bound<'_, PyAny>) -> PyResult<Option<String>> {
  let mf = md_file.cast::<MdFile>()?;
  let mut inner = mf.borrow().inner.clone();
  let (_, content) = conv(inner.read())?;
  let cond = |title: Option<&str>| -> bool {
    Python::attach(|py| {
      let arg: Option<Py<PyAny>> = title.map(|t| t.into_py_any(py).expect("into_py_any"));
      title_condition
        .call1((arg,))
        .and_then(|r| r.extract::<bool>())
        .unwrap_or(false)
    })
  };
  Ok(md_curation::content_processor::section_helper::drop_sections_content(&content, &cond))
}

#[pyfunction]
fn deromanize_section_numbers(content: &str) -> String {
  md_curation::content_processor::section_helper::deromanize_section_numbers(content)
}

#[pyfunction]
fn denumerify_section_titles(content: &str) -> String {
  md_curation::content_processor::section_helper::denumerify_section_titles(content)
}

#[pyfunction]
#[pyo3(signature = (md_file, num_words=2, title_post_processor=None, dry_run=false))]
fn add_init_words_to_section_titles(
  py: Python<'_>,
  md_file: &Bound<'_, PyAny>,
  num_words: usize,
  title_post_processor: Option<Py<PyAny>>,
  dry_run: bool,
) -> PyResult<()> {
  let mf = md_file.cast::<MdFile>()?;
  let mut inner = mf.borrow().inner.clone();
  let lines: Vec<String> = {
    let (_, content) = conv(inner.read())?;
    content.lines().map(|s| s.to_string()).collect()
  };
  let (lines_till_section, remaining) =
    md_curation::content_processor::section_helper::get_lines_till_section(&lines);
  let sections = md_curation::content_processor::section_helper::split_to_sections(&remaining);
  if sections.is_empty() {
    return Ok(());
  }
  let mut sections_out: Vec<md_curation::content_processor::section_helper::Section> = Vec::new();
  for section in &sections {
    let mut title = section.title.clone().unwrap_or_default();
    let init_lines =
      md_curation::content_processor::section_helper::get_init_content_lines(&section.lines);
    let extra = conv(md_curation::library::metadata_helper::title_from_text(
      &init_lines.join(" "),
      num_words,
      None,
      None,
      true,
      Some("devanagari"),
    ))?;
    if let Some(extra) = extra {
      title = format!("{} {extra}", title.trim());
    }
    sections_out.push(md_curation::content_processor::section_helper::Section {
      title: Some(title),
      header_prefix: section.header_prefix.clone(),
      lines: section.lines.clone(),
    });
  }
  let mut lines_out: Vec<String> = lines_till_section;
  for section in &sections_out {
    let mut title = section.title.clone().unwrap_or_default();
    if let Some(proc) = &title_post_processor {
      let result = proc.call1(py, (title.clone(),))?;
      title = result.extract::<String>(py)?;
    }
    lines_out.push(format!("\n{}{}", section.header_prefix, title));
    lines_out.extend(section.lines.iter().cloned());
  }
  let content = lines_out.join("\n");
  conv(inner.replace_content_metadata(Some(&content), None, dry_run, false))
}

#[pyfunction]
#[pyo3(signature = (lines, dest_script="devanagari", recursive=true, overwrite_numbers=false, init_index=1))]
fn autonumber_section_lines(
  lines: Vec<String>,
  dest_script: Option<&str>,
  recursive: bool,
  overwrite_numbers: bool,
  init_index: i64,
) -> PyResult<Vec<String>> {
  conv(md_curation::content_processor::section_helper::autonumber_section_lines(
    &lines,
    dest_script.as_deref(),
    recursive,
    overwrite_numbers,
    init_index,
  ))
}

#[pyfunction]
#[pyo3(signature = (md_file, dest_script="devanagari", recursive=true, start_index=1, overwrite_numbers=true, dry_run=false))]
fn autonumber(
  md_file: &Bound<'_, PyAny>,
  dest_script: Option<&str>,
  recursive: bool,
  start_index: i64,
  overwrite_numbers: bool,
  dry_run: bool,
) -> PyResult<()> {
  let mf = md_file.cast::<MdFile>()?;
  let mut inner = mf.borrow().inner.clone();
  let (_, content) = conv(inner.read())?;
  let lines: Vec<String> = content.lines().map(|s| s.to_string()).collect();
  let lines = conv(md_curation::content_processor::section_helper::autonumber_section_lines(
    &lines,
    dest_script.as_deref(),
    recursive,
    overwrite_numbers,
    start_index,
  ))?;
  let mut content = lines.join("\n");
  content = regex::Regex::new("\n\n+").unwrap().replace_all(&content, "\n\n").into_owned();
  conv(inner.replace_content_metadata(Some(&content), None, dry_run, false))
}

#[pyfunction]
#[pyo3(signature = (md_file, digit_pattern="([०-९]+)", section_mark="##", dry_run=false))]
fn create_sections_from_terminal_digits(
  md_file: &Bound<'_, PyAny>,
  digit_pattern: &str,
  section_mark: &str,
  dry_run: bool,
) -> PyResult<()> {
  let mf = md_file.cast::<MdFile>()?;
  let mut inner = mf.borrow().inner.clone();
  let (_, content) = conv(inner.read())?;
  let new_content =
    conv(md_curation::content_processor::section_helper::create_sections_from_terminal_digits_content(
      &content,
      digit_pattern,
      section_mark,
    ))?;
  conv(inner.replace_content_metadata(Some(&new_content), None, dry_run, false))
}

#[pyfunction]
fn section_hash_by_index(section: &Bound<'_, PyAny>) -> PyResult<i64> {
  let sec = section.cast::<Section>()?;
  let title = sec.borrow().inner.title.clone().unwrap_or_default();
  Ok(md_curation::content_processor::section_helper::section_hash_by_index(&title))
}

#[pyfunction]
#[pyo3(signature = (md_file, md_files, out_path=None, section_hasher=None, prepend=false, dry_run=false))]
fn merge_sections(
  py: Python<'_>,
  md_file: &Bound<'_, PyAny>,
  md_files: &Bound<'_, PyAny>,
  out_path: Option<String>,
  section_hasher: Option<Py<PyAny>>,
  prepend: bool,
  dry_run: bool,
) -> PyResult<()> {
  let main_mf = md_file.cast::<MdFile>()?;
  let main_inner = main_mf.borrow().inner.clone();
  // Resolve md_files: callable -> call with main file path; list of str/MdFile.
  let resolved: Py<PyAny> = if md_files.is_callable() {
    md_files.call1((main_inner.file_path.clone(),))?.unbind()
  } else {
    md_files.clone().unbind()
  };
  let resolved_bound = resolved.bind(py);
  let items: Vec<Bound<'_, PyAny>> = resolved_bound.extract::<Vec<Bound<'_, PyAny>>>()?;
  if items.is_empty() {
    return Err(PyValueError::new_err("md_files must be non-empty"));
  }
  let mut other_inners: Vec<md_curation::file::MdFile> = Vec::new();
  for item in &items {
    if let Ok(mf) = item.cast::<MdFile>() {
      other_inners.push(mf.borrow().inner.clone());
    } else if let Ok(s) = item.extract::<String>() {
      other_inners.push(md_curation::file::MdFile::new(s, None));
    } else {
      return Err(PyTypeError::new_err("md_files entries must be MdFile or str paths"));
    }
  }
  let hasher = |section: &md_curation::content_processor::section_helper::Section| -> String {
    Python::attach(|py| {
      if let Some(h) = &section_hasher {
        let py_sec = Section { inner: section.clone() }.into_pyobject(py).expect("section py");
        h.call1(py, (py_sec,))
          .and_then(|r| r.extract::<String>(py))
          .unwrap_or_default()
      } else {
        let title = section.title.clone().unwrap_or_default();
        md_curation::transliteration::transliterate(&title, "iast", "devanagari")
          .map(|s| s.trim().to_string())
          .unwrap_or_else(|_| title.trim().to_string())
      }
    })
  };
  // Apply edits to file copies in memory: the core logic mirrors the
  // Python (including the out_path AttributeError behaviour).
  let mut content = String::new();
  let mut section_map: indexmap::IndexMap<String, Vec<md_curation::content_processor::section_helper::Section>> =
    indexmap::IndexMap::new();
  let mut final_inners: Vec<md_curation::file::MdFile> = vec![main_inner.clone()];
  final_inners.extend(other_inners.iter().cloned());
  if prepend {
    final_inners.remove(0);
    final_inners.push(main_inner.clone());
  }
  for md_to_merge in &final_inners {
    let mut mf = md_to_merge.clone();
    let (_, md_content) = conv(mf.read())?;
    let (lines_till, sections) = md_curation::content_processor::section_helper::get_sections(&md_content);
    content.push_str(&lines_till.join("\n"));
    content.push_str("\n\n");
    for section in sections {
      let title = hasher(&section);
      section_map.entry(title).or_default().push(section);
    }
  }
  let mut sections_final: Vec<md_curation::content_processor::section_helper::Section> = Vec::new();
  for (_id, sections) in section_map.iter() {
    let first = &sections[0];
    let mut section_final = md_curation::content_processor::section_helper::Section {
      title: first.title.clone(),
      header_prefix: first.header_prefix.clone(),
      lines: first.lines.clone(),
    };
    for section in sections.iter().skip(1) {
      section_final.lines.extend(section.lines.iter().cloned());
    }
    sections_final.push(section_final);
  }
  for section in &sections_final {
    content.push_str(&format!(
      "{} {}\n{}\n\n",
      section.header_prefix,
      section.title.clone().unwrap_or_default(),
      section.lines.join("\n")
    ));
  }
  let (metadata_out, _) = {
    let mut mf = main_inner.clone();
    conv(mf.read())?
  };
  if out_path.is_some() {
    // Python: out_path = md_files.file_path (list has no file_path) -> AttributeError.
    return Err(PyTypeError::new_err("merge_sections: 'list' object has no attribute 'file_path' (out_path unsupported, as upstream)"));
  }
  let content = regex::Regex::new("\n\n+").unwrap().replace_all(&content, "\n\n").into_owned();
  let mut out_file = main_inner.clone();
  conv(out_file.dump_to_file(&metadata_out, &content, dry_run, false))
}

#[pyfunction]
fn section_contents_to_details(content: &str, title: &str) -> PyResult<String> {
  let (lines_till, sections) = md_curation::content_processor::section_helper::get_sections(content);
  let make_detail = |lines: &[String]| -> String {
    let text = lines.join("\n");
    let text = text.trim();
    if text.is_empty() {
      String::new()
    } else {
      md_curation::content_processor::details::model::Detail::new(Some(title.to_string()), text.to_string())
        .to_md_html(None)
        .unwrap_or_default()
    }
  };
  let mut new_content = make_detail(&lines_till);
  for section in &sections {
    let mut s = section.clone();
    s.lines = vec![make_detail(&section.lines)];
    new_content.push_str(&s.to_md());
  }
  Ok(new_content)
}

#[pyfunction]
#[pyo3(signature = (content, prev_detail_title="मूलम्(.*)", title="विषयः", inserter_after=true))]
fn section_headings_to_details(
  content: &str,
  prev_detail_title: &str,
  title: &str,
  inserter_after: bool,
) -> PyResult<String> {
  let (lines_till, sections) = md_curation::content_processor::section_helper::get_sections(content);
  let mut new_content = lines_till.join("\n");
  let inserter = if inserter_after {
    md_curation::content_processor::details::transformer::Inserter::After
  } else {
    md_curation::content_processor::details::transformer::Inserter::Before
  };
  for section in &sections {
    let section_content = section.lines.join("\n");
    let detail = md_curation::content_processor::details::model::Detail::new(Some(title.to_string()), section.title.clone().unwrap_or_default());
    let new_section_content = conv(md_curation::content_processor::details::transformer::insert_adjascent_element(
      &section_content,
      Some(prev_detail_title),
      &md_curation::content_processor::details::transformer::AdjacentElement::Detail(detail),
      inserter,
    ))?;
    let mut s = section.clone();
    s.lines = new_section_content.lines().map(|l| l.to_string()).collect();
    new_content.push_str(&s.to_md());
  }
  Ok(new_content)
}

#[pyfunction]
#[pyo3(signature = (content, suffix="॥"))]
fn headings_to_bold(content: &str, suffix: &str) -> String {
  md_curation::content_processor::section_helper::headings_to_bold(content, suffix)
}

#[pyfunction]
#[pyo3(signature = (content, h1_level))]
fn fix_headers(content: &str, h1_level: &Bound<'_, PyAny>) -> PyResult<String> {
  let level_str = if let Ok(s) = h1_level.extract::<String>() {
    s
  } else if let Ok(i) = h1_level.extract::<i64>() {
    i.to_string()
  } else {
    return Err(PyTypeError::new_err("h1_level must be int or str"));
  };
  conv(md_curation::content_processor::section_helper::fix_headers(content, &level_str))
}

#[pyfunction]
fn parse_outline_blocks(text: &str) -> PyResult<Vec<Py<PyAny>>> {
  let py_items = md_curation::content_processor::section_helper::parse_outline_blocks(text);
  let mut out = Vec::new();
  Python::attach(|py| {
    for item in &py_items {
      let d = PyDict::new(py);
      d.set_item("block_idx", item.block_idx)?;
      d.set_item("p_idx", item.p_idx)?;
      d.set_item("is_heading", item.is_heading)?;
      d.set_item("level", item.level)?;
      d.set_item("text", &item.text)?;
      out.push(d.into_py_any(py).expect("into_py_any"));
    }
    Ok::<(), PyErr>(())
  })?;
  Ok(out)
}

#[pyfunction]
fn prose_tokens_without_headings(text: &str) -> Vec<String> {
  md_curation::content_processor::section_helper::prose_tokens_without_headings(text)
}

#[pyfunction]
fn audit_headings(text: &str) -> Vec<String> {
  md_curation::content_processor::section_helper::audit_headings(text)
}

#[pyfunction]
#[pyo3(signature = (text, headings, allowed_levels=None, place_footnotes=true, preserve_footnote_ids=true))]
fn apply_heading_outline(
  py: Python<'_>,
  text: &str,
  headings: Vec<Bound<'_, PyDict>>,
  allowed_levels: Option<Vec<i64>>,
  place_footnotes: bool,
  preserve_footnote_ids: bool,
) -> PyResult<(String, Vec<String>)> {
  let mut specs: Vec<md_curation::content_processor::section_helper::HeadingSpec> = Vec::new();
  for h in &headings {
    let get_i64 = |k: &str| -> PyResult<i64> {
      Ok(h.get_item(k)?.map(|v| v.extract::<i64>()).transpose()?.unwrap_or_default())
    };
    let get_str = |k: &str| -> PyResult<String> {
      Ok(h.get_item(k)?.and_then(|v| v.extract::<String>().ok()).unwrap_or_default())
    };
    specs.push(md_curation::content_processor::section_helper::HeadingSpec {
      para_idx: get_i64("para_idx")?,
      level: get_i64("level")?,
      title: get_str("title")?,
      split_before: get_str("split_before")?,
      repr: h.repr()?.to_string_lossy().into_owned(),
    });
  }
  let _ = py;
  conv(md_curation::content_processor::section_helper::apply_heading_outline_with(
    text,
    &specs,
    &allowed_levels.unwrap_or_else(|| vec![2, 3, 4]),
    place_footnotes,
    preserve_footnote_ids,
    &|content: &str, preserve: bool| {
      md_curation::content_processor::footnote::helper::define_footnotes_near_use(content, preserve)
    },
  ))
}

#[pyfunction]
#[allow(clippy::too_many_arguments)]
#[pyo3(signature = (content, min_level=1, max_level=6, allow_leading_whitespace=false, skip_details=false, skip_js_includes=false, skip_frontmatter=true, skip_fenced_code=true))]
fn find_headings(
  content: &str,
  min_level: usize,
  max_level: usize,
  allow_leading_whitespace: bool,
  skip_details: bool,
  skip_js_includes: bool,
  skip_frontmatter: bool,
  skip_fenced_code: bool,
) -> PyResult<Vec<HeadingMatch>> {
  conv(md_curation::content_processor::section_helper::find_headings(
    content,
    min_level,
    max_level,
    allow_leading_whitespace,
    skip_details,
    skip_js_includes,
    skip_frontmatter,
    skip_fenced_code,
  ))
  .map(|hs| {
    hs.into_iter()
      .map(|h| HeadingMatch {
        level: h.level,
        title: h.title,
        line: h.line,
        start: h.start,
        end: h.end,
      })
      .collect()
  })
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (content, level=2, min_level=None, max_level=None, exact_level=true, skip_details=false, skip_js_includes=false, skip_frontmatter=true, include_empty_preamble=false))]
fn split_raw_sections(
  content: &str,
  level: usize,
  min_level: Option<usize>,
  max_level: Option<usize>,
  exact_level: bool,
  skip_details: bool,
  skip_js_includes: bool,
  skip_frontmatter: bool,
  include_empty_preamble: bool,
) -> PyResult<Vec<RawSection>> {
  conv(md_curation::content_processor::section_helper::split_raw_sections(
    content,
    level,
    min_level,
    max_level,
    exact_level,
    skip_details,
    skip_js_includes,
    skip_frontmatter,
    include_empty_preamble,
  ))
  .map(|secs| secs.into_iter().map(to_py_raw_section).collect())
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (content, level=2, min_level=None, max_level=None, exact_level=true, skip_details=false, skip_js_includes=false, skip_frontmatter=true))]
fn split_preamble_and_raw_sections(
  content: &str,
  level: usize,
  min_level: Option<usize>,
  max_level: Option<usize>,
  exact_level: bool,
  skip_details: bool,
  skip_js_includes: bool,
  skip_frontmatter: bool,
) -> PyResult<(String, Vec<RawSection>)> {
  conv(md_curation::content_processor::section_helper::split_preamble_and_raw_sections(
    content,
    level,
    min_level,
    max_level,
    exact_level,
    skip_details,
    skip_js_includes,
    skip_frontmatter,
  ))
  .map(|(preamble, secs)| (preamble, secs.into_iter().map(to_py_raw_section).collect()))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (content, min_level=1, max_level=6, title_pattern=None, allow_leading_whitespace=false, skip_details=false, skip_js_includes=false, skip_frontmatter=true, remove_prefix_only=false))]
fn strip_headings(
  content: &str,
  min_level: usize,
  max_level: usize,
  title_pattern: Option<&str>,
  allow_leading_whitespace: bool,
  skip_details: bool,
  skip_js_includes: bool,
  skip_frontmatter: bool,
  remove_prefix_only: bool,
) -> PyResult<String> {
  conv(md_curation::content_processor::section_helper::strip_headings(
    content,
    min_level,
    max_level,
    title_pattern,
    allow_leading_whitespace,
    skip_details,
    skip_js_includes,
    skip_frontmatter,
    remove_prefix_only,
  ))
}

#[pyfunction]
#[pyo3(signature = (content, level=2, strip_parens=false))]
fn bold_to_headings(content: &str, level: usize, strip_parens: bool) -> PyResult<String> {
  conv(md_curation::content_processor::section_helper::bold_to_headings(content, level, strip_parens))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (content, delta, min_level=1, max_level=6, skip_frontmatter=true, skip_fenced_code=true, skip_details=false, skip_js_includes=false))]
fn shift_heading_levels(
  content: &str,
  delta: i64,
  min_level: usize,
  max_level: usize,
  skip_frontmatter: bool,
  skip_fenced_code: bool,
  skip_details: bool,
  skip_js_includes: bool,
) -> PyResult<String> {
  conv(md_curation::content_processor::section_helper::shift_heading_levels(
    content,
    delta,
    min_level,
    max_level,
    skip_frontmatter,
    skip_fenced_code,
    skip_details,
    skip_js_includes,
  ))
}

#[pyfunction]
fn parse_bullet_list(text: &str) -> Vec<String> {
  md_curation::content_processor::section_helper::parse_bullet_list(text)
}

#[pyfunction]
#[pyo3(signature = (items, marker="-"))]
fn format_bullet_list(items: Vec<String>, marker: &str) -> String {
  md_curation::content_processor::section_helper::format_bullet_list(&items, marker)
}

#[pyfunction]
#[pyo3(signature = (title, body, level=2))]
fn format_section(title: &str, body: &str, level: usize) -> String {
  md_curation::content_processor::section_helper::format_section(title, body, level)
}

// ---------- details.common bindings ----------

#[pyfunction]
#[pyo3(signature = (content, title_pattern=None, skip_js_includes=false, recursive=false, leaves_only=false, require_summary=true))]
fn parse_details(
  content: &str,
  title_pattern: Option<&str>,
  skip_js_includes: bool,
  recursive: bool,
  leaves_only: bool,
  require_summary: bool,
) -> PyResult<Vec<DetailBlock>> {
  conv(md_curation::content_processor::details::common::parse_details(
    content,
    title_pattern,
    skip_js_includes,
    recursive,
    leaves_only,
    require_summary,
  ))
  .map(|blocks| blocks.iter().map(DetailBlock::from_core).collect())
}

#[pyfunction]
#[pyo3(signature = (content, skip_js_includes=false))]
fn parse_top_level_details(content: &str, skip_js_includes: bool) -> PyResult<Vec<(usize, usize, String, String)>> {
  conv(md_curation::content_processor::details::common::parse_top_level_details(content, skip_js_includes))
}

#[pyfunction]
#[pyo3(signature = (content, skip_js_includes=false, require_summary=false))]
fn split_details_and_gaps(
  content: &str,
  skip_js_includes: bool,
  require_summary: bool,
) -> PyResult<Vec<(Option<DetailBlock>, String)>> {
  conv(md_curation::content_processor::details::common::split_details_and_gaps(content, skip_js_includes, require_summary))
    .map(|segs| {
      segs.into_iter()
        .map(|(b, s)| (b.as_ref().map(DetailBlock::from_core), s))
        .collect()
    })
}

#[pyfunction]
#[pyo3(signature = (content, replacer, title_pattern=None, skip_js_includes=true, recursive=false, require_summary=false))]
fn replace_detail_blocks(
  py: Python<'_>,
  content: &str,
  replacer: &Bound<'_, PyAny>,
  title_pattern: Option<&str>,
  skip_js_includes: bool,
  recursive: bool,
  require_summary: bool,
) -> PyResult<String> {
  let replacer_fn = |block: &md_curation::content_processor::details::common::DetailBlock| -> String {
    Python::attach(|py| {
      let py_block = DetailBlock::from_core(block).into_pyobject(py).expect("block py");
      replacer
        .call1((py_block,))
        .and_then(|r| r.extract::<String>())
        .unwrap_or_default()
    })
  };
  let _ = py;
  conv(md_curation::content_processor::details::common::replace_detail_blocks(
    content,
    &replacer_fn,
    title_pattern,
    skip_js_includes,
    recursive,
    require_summary,
  ))
}

#[pyfunction]
#[pyo3(signature = (content, title_pattern=None, skip_js_includes=true, recursive=false, clean_newlines=true))]
fn remove_details(
  content: &str,
  title_pattern: Option<&str>,
  skip_js_includes: bool,
  recursive: bool,
  clean_newlines: bool,
) -> PyResult<String> {
  conv(md_curation::content_processor::details::common::remove_details(
    content,
    title_pattern,
    skip_js_includes,
    recursive,
    clean_newlines,
  ))
}

#[pyfunction]
#[pyo3(signature = (content, gap_transformer, skip_details=true, skip_js_includes=true))]
fn transform_outside_spans(
  content: &str,
  gap_transformer: &Bound<'_, PyAny>,
  skip_details: bool,
  skip_js_includes: bool,
) -> PyResult<String> {
  let f = |text: &str| -> String {
    Python::attach(|py| {
      gap_transformer
        .call1((text,))
        .and_then(|r| r.extract::<String>())
        .unwrap_or_else(|_| text.to_string())
    })
  };
  Ok(md_curation::content_processor::details::common::transform_outside_spans(
    content,
    &f,
    skip_details,
    skip_js_includes,
  ))
}

#[pyfunction]
#[pyo3(signature = (content, body_transformer=None, title_transformer=None, title_pattern=None, skip_js_includes=true, recursive=false))]
fn transform_top_level_details(
  py: Python<'_>,
  content: &str,
  body_transformer: Option<Py<PyAny>>,
  title_transformer: Option<Py<PyAny>>,
  title_pattern: Option<&str>,
  skip_js_includes: bool,
  recursive: bool,
) -> PyResult<String> {
  let body_fn: Option<Box<dyn Fn(&str) -> String>> = body_transformer.as_ref().map(|o| {
    let o = o.clone_ref(py);
    Box::new(move |text: &str| -> String {
      Python::attach(|py| {
        o.call1(py, (text,))
          .and_then(|r| r.extract::<String>(py))
          .unwrap_or_else(|_| text.to_string())
      })
    }) as Box<dyn Fn(&str) -> String>
  });
  let title_fn: Option<Box<dyn Fn(&str) -> String>> = title_transformer.as_ref().map(|o| {
    let o = o.clone_ref(py);
    Box::new(move |text: &str| -> String {
      Python::attach(|py| {
        o.call1(py, (text,))
          .and_then(|r| r.extract::<String>(py))
          .unwrap_or_else(|_| text.to_string())
      })
    }) as Box<dyn Fn(&str) -> String>
  });
  conv(md_curation::content_processor::details::common::transform_top_level_details(
    content,
    body_fn.as_deref(),
    title_fn.as_deref(),
    title_pattern,
    skip_js_includes,
    recursive,
  ))
}

#[pyfunction]
fn get_js_include_spans(content: &str) -> Vec<(usize, usize)> {
  md_curation::content_processor::details::common::get_js_include_spans(content)
}

#[pyfunction]
#[pyo3(signature = (content, skip_js_includes=false))]
fn get_top_level_detail_spans(content: &str, skip_js_includes: bool) -> Vec<(usize, usize)> {
  md_curation::content_processor::details::common::get_top_level_detail_spans(content, skip_js_includes)
}

#[pyfunction]
#[pyo3(signature = (content, skip_js_includes=false))]
fn count_details_tags(content: &str, skip_js_includes: bool) -> (usize, usize) {
  md_curation::content_processor::details::common::count_details_tags(content, skip_js_includes)
}

#[pyfunction]
#[pyo3(signature = (content, skip_js_includes=false))]
fn has_balanced_details(content: &str, skip_js_includes: bool) -> bool {
  md_curation::content_processor::details::common::has_balanced_details(content, skip_js_includes)
}

#[pyfunction]
#[pyo3(signature = (content, label="content", skip_js_includes=false))]
fn check_details_balanced(content: &str, label: &str, skip_js_includes: bool) -> bool {
  md_curation::content_processor::details::common::check_details_balanced(content, label, skip_js_includes)
}

#[pyfunction]
fn normalize_details_spacing(content: &str) -> String {
  md_curation::content_processor::details::common::normalize_details_spacing(content)
}

#[pyfunction]
#[pyo3(signature = (content, title_id_pattern, skip_js_includes=false))]
fn find_detail_captures_by_title_id(
  content: &str,
  title_id_pattern: &str,
  skip_js_includes: bool,
) -> PyResult<Vec<DetailTitleCapture>> {
  conv(md_curation::content_processor::details::common::find_detail_captures_by_title_id(
    content,
    title_id_pattern,
    skip_js_includes,
  ))
  .map(|caps| {
    caps.into_iter()
      .map(|c| DetailTitleCapture { inner: c })
      .collect()
  })
}

#[pyfunction]
#[pyo3(signature = (content, title_id_pattern, use_ordinal=false, skip_js_includes=false))]
fn get_detail_int_map(
  py: Python<'_>,
  content: &str,
  title_id_pattern: &str,
  use_ordinal: bool,
  skip_js_includes: bool,
) -> PyResult<Py<PyAny>> {
  let map = conv(md_curation::content_processor::details::common::get_detail_int_map(
    content,
    title_id_pattern,
    use_ordinal,
    skip_js_includes,
  ))?;
  let dict = PyDict::new(py);
  let mut keys: Vec<i64> = map.keys().copied().collect();
  keys.sort();
  for k in keys {
    dict.set_item(k, DetailTitleCapture { inner: map[&k].clone() })?;
  }
  Ok(dict.into_py_any(py).expect("into_py_any"))
}

#[pyfunction]
fn is_js_include_open_tag(open_tag: &str) -> bool {
  md_curation::content_processor::details::common::is_js_include_open_tag(open_tag)
}

// ---------- footnote.helper bindings ----------

#[pyfunction]
#[pyo3(signature = (content, transformer))]
fn transform_footnote_marks(py: Python<'_>, content: &str, transformer: &Bound<'_, PyAny>) -> String {
  let f = |id: &str| -> String {
    Python::attach(|py| {
      transformer
        .call1((id,))
        .and_then(|r| r.extract::<String>())
        .unwrap_or_else(|_| id.to_string())
    })
  };
  let _ = py;
  md_curation::content_processor::footnote::helper::transform_footnote_marks(content, &f)
}

#[pyfunction]
fn extract_definitions(content: &str) -> PyResult<(String, Vec<DefinitionMatchPy>)> {
  conv(md_curation::content_processor::footnote::helper::extract_definitions(content)).map(|(c, defs)| {
    (
      c,
      defs.into_iter()
        .map(|d| DefinitionMatchPy { inner: d })
        .collect(),
    )
  })
}

#[pyfunction]
fn insert_definitions_near_use(
  content: &str,
  definitions: Vec<Bound<'_, PyAny>>,
) -> PyResult<String> {
  let mut defs: Vec<md_curation::content_processor::footnote::helper::DefinitionMatch> = Vec::new();
  for item in &definitions {
    let dm = item.cast::<DefinitionMatchPy>()?;
    defs.push(dm.borrow().inner.clone());
  }
  conv(md_curation::content_processor::footnote::helper::insert_definitions_near_use(content, &defs))
}

#[pyfunction]
#[pyo3(signature = (content, preserve_ids=false))]
fn define_footnotes_near_use(content: &str, preserve_ids: bool) -> PyResult<String> {
  conv(md_curation::content_processor::footnote::helper::define_footnotes_near_use(content, preserve_ids))
}

#[pyfunction]
fn make_ids_unique_per_def(content: &str) -> PyResult<String> {
  conv(md_curation::content_processor::footnote::helper::make_ids_unique_per_def(content))
}

#[pyfunction]
fn to_latex_footnotes(content: &str) -> PyResult<String> {
  conv(md_curation::content_processor::footnote::helper::to_latex_footnotes(content))
}

#[pyfunction]
fn fix_intra_word_footnotes(content: &str) -> String {
  md_curation::content_processor::footnote::helper::fix_intra_word_footnotes(content)
}

#[pyfunction]
#[pyo3(signature = (content, def_pattern="(?<=\\n)(\\d+)\\.?(?= )", def_replacement_pattern="[^\\1]:", ref_pattern="(?<=[^\\s\\d\\^\\-,\\(\\);:])(\\d+)(?=\\D)"))]
fn fix_plain_footnotes(
  content: &str,
  def_pattern: Option<&str>,
  def_replacement_pattern: &str,
  ref_pattern: Option<&str>,
) -> PyResult<String> {
  conv(md_curation::content_processor::footnote::helper::fix_plain_footnotes(
    content,
    def_pattern,
    def_replacement_pattern,
    ref_pattern,
  ))
}

#[pyfunction]
fn to_plain_footnotes(content: &str) -> String {
  md_curation::content_processor::footnote::helper::to_plain_footnotes(content)
}

#[pyfunction]
fn fix_sup_footnotes(content: &str) -> String {
  md_curation::content_processor::footnote::helper::fix_sup_footnotes(content)
}

#[pyfunction]
fn get_max_index(content: &str) -> i64 {
  md_curation::content_processor::footnote::helper::get_max_index(content)
}

#[pyfunction]
#[pyo3(signature = (content, pattern="\\[([^\\^][^\\]]+)?\\]"))]
fn inline_comments_to_footnotes(content: &str, pattern: &str) -> PyResult<String> {
  conv(md_curation::content_processor::footnote::helper::inline_comments_to_footnotes(content, pattern))
}

#[pyfunction]
fn comments_to_footnotes(content: &str) -> PyResult<String> {
  conv(md_curation::content_processor::footnote::helper::comments_to_footnotes(content))
}

#[pyfunction]
#[pyo3(signature = (content, def_group_pattern="(?<=\\n|^)\\s*\\[\\^", def_pattern="(\\[^.+?\\])[\\.\\s:]*", def_replacement_pattern="\\n\\n\\1: "))]
fn split_clean_definition_group(
  content: &str,
  def_group_pattern: &str,
  def_pattern: &str,
  def_replacement_pattern: &str,
) -> PyResult<String> {
  conv(md_curation::content_processor::footnote::helper::split_clean_definition_group(
    content,
    def_group_pattern,
    def_pattern,
    def_replacement_pattern,
  ))
}

#[pyfunction]
fn fix_ambuda_footnote_definition_groups(content: &str) -> PyResult<String> {
  conv(md_curation::content_processor::footnote::helper::fix_ambuda_footnote_definition_groups(content))
}

#[pyfunction]
fn insert_page_breaks(content: &str) -> PyResult<String> {
  conv(md_curation::content_processor::footnote::helper::insert_page_breaks(content))
}

#[pyfunction]
#[pyo3(signature = (content, page_pattern="[\\s\\S]+?<dg (\\d+)/>"))]
fn add_page_id_to_ref_ids(content: &str, page_pattern: &str) -> PyResult<String> {
  conv(md_curation::content_processor::footnote::helper::add_page_id_to_ref_ids(content, page_pattern))
}

#[pyfunction]
#[pyo3(signature = (content, prefix="lnk"))]
fn add_for_links(content: &str, prefix: &str) -> PyResult<String> {
  conv(md_curation::content_processor::footnote::helper::add_for_links(content, prefix))
}

#[pyfunction]
fn order_metadata(metadata: &Bound<'_, PyDict>) -> PyResult<Py<PyAny>> {
  Python::attach(|py| {
    let meta = py_dict_to_metadata(metadata)?;
    let ordered = md_curation::file::order_metadata(&meta);
    metadata_to_py_dict(py, &ordered)
  })
}

#[pyfunction]
fn has_toml_frontmatter(raw_text: &str) -> bool {
  md_curation::file::has_toml_frontmatter(raw_text)
}

#[pyfunction]
#[pyo3(signature = (raw_text, frontmatter_type=None))]
fn parse_frontmatter_and_body(
  py: Python<'_>,
  raw_text: &str,
  frontmatter_type: Option<Bound<'_, PyAny>>,
) -> PyResult<(Py<PyAny>, String)> {
  let fm = fm_from_py(frontmatter_type.as_ref())?;
  let (metadata, body) = conv(md_curation::file::parse_frontmatter_and_body(raw_text, fm))?;
  Ok((metadata_to_py_dict(py, &metadata)?, body))
}

#[pyfunction]
#[pyo3(signature = (content, transformer))]
fn transform_definitions(py: Python<'_>, content: &str, transformer: &Bound<'_, PyAny>) -> PyResult<String> {
  let f = |dm: &md_curation::content_processor::footnote::helper::DefinitionMatch| -> String {
    Python::attach(|py| {
      let py_dm = DefinitionMatchPy { inner: dm.clone() }.into_pyobject(py).expect("dm py");
      transformer
        .call1((py_dm,))
        .and_then(|r| r.extract::<String>())
        .unwrap_or_default()
    })
  };
  let _ = py;
  conv(md_curation::content_processor::footnote::helper::transform_definitions(content, &f))
}

// ---------- details.maker bindings ----------

fn md_files_from_arg(py: Python<'_>, arg: &Bound<'_, PyAny>) -> PyResult<Vec<md_curation::file::MdFile>> {
  if let Ok(mf) = arg.cast::<MdFile>() {
    return Ok(vec![mf.borrow().inner.clone()]);
  }
  if let Ok(s) = arg.extract::<String>() {
    let files = conv(md_curation::library::get_md_files_from_path(&s, "**/*.md", None))?;
    let _ = py;
    return Ok(files);
  }
  if let Ok(list) = arg.cast::<PyList>() {
    let mut out = Vec::new();
    for item in list.iter() {
      if let Ok(mf) = item.cast::<MdFile>() {
        out.push(mf.borrow().inner.clone());
      } else if let Ok(s) = item.extract::<String>() {
        out.push(md_curation::file::MdFile::new(s, None));
      }
    }
    return Ok(out);
  }
  Err(PyTypeError::new_err("expected str path, MdFile, or list of MdFile"))
}

#[pyfunction]
#[allow(clippy::too_many_arguments)]
#[pyo3(signature = (md_files, source_file, dest_pattern="[^\\d०-९೦-೯]([\\d०-९೦-೯]+) *॥.*(?=\\n|$)", source_pattern="(?<=\\n|^)([\\d०-९೦-೯]+).+\\n", detail_title="English", use_dest_number=false, overwrite=false, dry_run=false, dest_title_id_pattern=None, source_title_id_pattern=None))]
fn interleave_from_file(
  py: Python<'_>,
  md_files: &Bound<'_, PyAny>,
  source_file: &Bound<'_, PyAny>,
  dest_pattern: &str,
  source_pattern: &str,
  detail_title: Option<&str>,
  use_dest_number: bool,
  overwrite: bool,
  dry_run: bool,
  dest_title_id_pattern: Option<&str>,
  source_title_id_pattern: Option<&str>,
) -> PyResult<()> {
  let files = md_files_from_arg(py, md_files)?;
  let source_spec: md_curation::content_processor::details::maker::SourceSpec =
    if source_file.is_callable() {
      let callable = source_file.clone().unbind();
      md_curation::content_processor::details::maker::SourceSpec::Callable(Box::new(move |path: &str| {
        Python::attach(|py| {
          callable
            .call1(py, (path,))
            .and_then(|r| {
              if r.is_none(py) {
                Ok(None)
              } else {
                r.extract::<String>(py).map(Some)
              }
            })
            .unwrap_or(None)
        })
      }))
    } else {
      md_curation::content_processor::details::maker::SourceSpec::Path(path_to_string(source_file))
    };
  conv(md_curation::content_processor::details::maker::interleave_from_file(
    files,
    source_spec,
    dest_pattern,
    source_pattern,
    detail_title,
    use_dest_number,
    overwrite,
    dry_run,
    dest_title_id_pattern,
    source_title_id_pattern,
  ))
}

#[pyfunction]
#[pyo3(signature = (content, title="\u{91f}\u{940}क\u{bbe}", pattern=None, content_group=1, title_suffix_group=None, attributes_str=None, skip_existing_details=true, skip_js_includes=true, merge_adjacent=true))]
fn pattern_to_details(
  content: &str,
  title: &str,
  pattern: Option<&str>,
  content_group: usize,
  title_suffix_group: Option<usize>,
  attributes_str: Option<&str>,
  skip_existing_details: bool,
  skip_js_includes: bool,
  merge_adjacent: bool,
) -> PyResult<String> {
  let pattern_owned;
  let pattern = match pattern {
    Some(p) => p,
    None => {
      pattern_owned = md_curation::utils::patterns::TAMIL_BLOCK;
      pattern_owned
    }
  };
  conv(md_curation::content_processor::details::maker::pattern_to_details(
    content,
    title,
    pattern,
    content_group,
    title_suffix_group,
    attributes_str,
    skip_existing_details,
    skip_js_includes,
    merge_adjacent,
  ))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (content, paragraph_predicate, title="\u{ba4}\u{baa}ि\u{bb4}\u{bbe}", heading_predicate=None, include_preceding_heading=true, exclude_blockquotes=true, skip_existing_details=true, skip_js_includes=true, merge_adjacent=false, attributes_str=None))]
fn paragraphs_to_details(
  py: Python<'_>,
  content: &str,
  paragraph_predicate: &Bound<'_, PyAny>,
  title: &str,
  heading_predicate: Option<Py<PyAny>>,
  include_preceding_heading: bool,
  exclude_blockquotes: bool,
  skip_existing_details: bool,
  skip_js_includes: bool,
  merge_adjacent: bool,
  attributes_str: Option<&str>,
) -> PyResult<String> {
  let pred = |text: &str| -> bool {
    Python::attach(|py| {
      paragraph_predicate
        .call1((text,))
        .and_then(|r| r.extract::<bool>())
        .unwrap_or(false)
    })
  };
  let heading_pred_box: Option<Box<dyn Fn(&str) -> bool>> = heading_predicate.as_ref().map(|o| {
    let o = o.clone_ref(py);
    Box::new(move |text: &str| -> bool {
      Python::attach(|py| {
        o.call1(py, (text,))
          .and_then(|r| r.extract::<bool>(py))
          .unwrap_or(false)
      })
    }) as Box<dyn Fn(&str) -> bool>
  });
  conv(md_curation::content_processor::details::maker::paragraphs_to_details(
    content,
    &pred,
    title,
    heading_pred_box.as_deref(),
    include_preceding_heading,
    exclude_blockquotes,
    skip_existing_details,
    skip_js_includes,
    merge_adjacent,
    attributes_str,
  ))
}

#[pyfunction]
#[pyo3(signature = (content, pattern="(?<=\\n|^)\\###+ +(\\S.+)\\s+(\\S[^\\#<]+?)(?=[\\#<]|$)"))]
fn sections_to_details(content: &str, pattern: &str) -> PyResult<String> {
  conv(md_curation::content_processor::details::maker::sections_to_details(content, pattern))
}

#[pyfunction]
#[pyo3(signature = (content, pattern=None, title_base="\u{91f}\u{940}क\u{bbe}"))]
fn shlokas_to_details(content: &str, pattern: Option<&str>, title_base: &str) -> PyResult<String> {
  conv(md_curation::content_processor::details::maker::shlokas_to_details(content, pattern, title_base))
}

#[pyfunction]
#[pyo3(signature = (content, shloka_processor=None, pattern=None, id_position=-1))]
fn shlokas_to_muula_viprastuti_details(
  py: Python<'_>,
  content: &str,
  shloka_processor: Option<Py<PyAny>>,
  pattern: Option<&str>,
  id_position: i64,
) -> PyResult<String> {
  let processor_box: Option<Box<dyn Fn(&str) -> String>> = shloka_processor.as_ref().map(|o| {
    let o = o.clone_ref(py);
    Box::new(move |text: &str| -> String {
      Python::attach(|py| {
        o.call1(py, (text,))
          .and_then(|r| r.extract::<String>(py))
          .unwrap_or_else(|_| text.to_string())
      })
    }) as Box<dyn Fn(&str) -> String>
  });
  let identity = |text: &str| text.to_string();
  let processor: &dyn Fn(&str) -> String = processor_box.as_deref().unwrap_or(&identity);
  conv(md_curation::content_processor::details::maker::shlokas_to_muula_viprastuti_details(
    content,
    processor,
    pattern,
    id_position,
  ))
}

#[pyfunction]
#[pyo3(signature = (translation, notes=None, translation_title="Translation", notes_title="Translation - Notes"))]
fn translation_details(
  translation: &str,
  notes: Option<&str>,
  translation_title: &str,
  notes_title: &str,
) -> PyResult<String> {
  conv(md_curation::content_processor::details::maker::translation_details(
    translation,
    notes,
    translation_title,
    notes_title,
  ))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (content, start_text=None, vishvaasa_title="\u{35f}\u{36d}-प्रस्तुतिः", muula_title="\u{2e}\u{42c}\u{2e}", split_sentences=true, to_us_accents=false, unaccented_vishvaasa_title=None, vishvaasa_preprocessor=None))]
fn generic_sanskrit_vipra_mula(
  py: Python<'_>,
  content: &str,
  start_text: Option<&str>,
  vishvaasa_title: &str,
  muula_title: &str,
  split_sentences: bool,
  to_us_accents: bool,
  unaccented_vishvaasa_title: Option<&str>,
  vishvaasa_preprocessor: Option<Py<PyAny>>,
) -> PyResult<String> {
  let pre_box: Option<Box<dyn Fn(&str) -> String>> = vishvaasa_preprocessor.as_ref().map(|o| {
    let o = o.clone_ref(py);
    Box::new(move |text: &str| -> String {
      Python::attach(|py| {
        o.call1(py, (text,))
          .and_then(|r| r.extract::<String>(py))
          .unwrap_or_else(|_| text.to_string())
      })
    }) as Box<dyn Fn(&str) -> String>
  });
  conv(md_curation::content_processor::details::maker::generic_sanskrit_vipra_mula(
    content,
    start_text,
    vishvaasa_title,
    muula_title,
    split_sentences,
    to_us_accents,
    unaccented_vishvaasa_title,
    pre_box.as_deref(),
  ))
}

#[pyfunction]
#[pyo3(signature = (content, title, attributes_str=None))]
fn wrap_into_detail(content: &str, title: &str, attributes_str: Option<&str>) -> PyResult<String> {
  conv(md_curation::content_processor::details::maker::wrap_into_detail(content, title, attributes_str))
}

#[pyfunction]
#[pyo3(signature = (content, title, attributes_str=""))]
fn non_detail_parts_to_detail(content: &str, title: &str, attributes_str: &str) -> PyResult<String> {
  conv(md_curation::content_processor::details::maker::non_detail_parts_to_detail(content, title, attributes_str))
}

#[pyfunction]
#[pyo3(signature = (source_content, mUla_title="\u{2e}\u{42c}\u{2e}", commentary_title="\u{35f}\u{4ed}\u{2d}\u{2bd}\u{2be}", require_commentary=true))]
fn extract_paired_details(
  source_content: &str,
  mUla_title: &str,
  commentary_title: &str,
  require_commentary: bool,
) -> PyResult<Vec<(TopLevelDetailPy, Option<TopLevelDetailPy>)>> {
  conv(md_curation::content_processor::details::maker::extract_paired_details(
    source_content,
    mUla_title,
    commentary_title,
    require_commentary,
  ))
  .map(|pairs| {
    pairs
      .into_iter()
      .map(|pair| pair)
      .collect()
  })
}

type TopLevelDetailPy = (usize, usize, String, String);

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (target_content, source_content, commentary_title, variant_mUla_title=None, source_mUla_title="\u{2e}\u{42c}\u{2e}", source_commentary_title="\u{35f}\u{4ed}\u{2d}\u{2bd}\u{2be}", target_mUla_title="\u{2e}\u{42c}\u{2e}", mUla_clean_fn=None, commentary_clean_fn=None, pair_transform_fn=None, mUla_same_fn=None, insert_into_empty_headings=true, commentary_attributes_str=None))]
fn interleave_paired_mula_commentary(
  py: Python<'_>,
  target_content: &str,
  source_content: &str,
  commentary_title: &str,
  variant_mUla_title: Option<&str>,
  source_mUla_title: &str,
  source_commentary_title: &str,
  target_mUla_title: &str,
  mUla_clean_fn: Option<Py<PyAny>>,
  commentary_clean_fn: Option<Py<PyAny>>,
  pair_transform_fn: Option<Py<PyAny>>,
  mUla_same_fn: Option<Py<PyAny>>,
  insert_into_empty_headings: bool,
  commentary_attributes_str: Option<&str>,
) -> PyResult<(String, String)> {
  let (clean_m, clean_c, pair_tf, same_fn) = make_clean_fns(py, &mUla_clean_fn, &commentary_clean_fn, &pair_transform_fn, &mUla_same_fn);
  conv(md_curation::content_processor::details::maker::interleave_paired_mula_commentary(
    target_content,
    source_content,
    commentary_title,
    variant_mUla_title,
    source_mUla_title,
    source_commentary_title,
    target_mUla_title,
    clean_m.as_deref(),
    clean_c.as_deref(),
    pair_tf.as_deref(),
    same_fn.as_deref(),
    insert_into_empty_headings,
    commentary_attributes_str,
  ))
}

type CleanFnBox = Box<dyn Fn(&str) -> String>;
type PairFnBox = Box<dyn Fn(&str, Option<&str>) -> (String, Option<String>)>;
type SameFnBox = Box<dyn Fn(&str, &str) -> bool>;

fn make_clean_fns(
  py: Python<'_>,
  mula_clean_fn: &Option<Py<PyAny>>,
  commentary_clean_fn: &Option<Py<PyAny>>,
  pair_transform_fn: &Option<Py<PyAny>>,
  mula_same_fn: &Option<Py<PyAny>>,
) -> (
  Option<CleanFnBox>,
  Option<CleanFnBox>,
  Option<PairFnBox>,
  Option<SameFnBox>,
) {
  let wrap_str = |o: &Option<Py<PyAny>>| -> Option<CleanFnBox> {
    o.as_ref().map(|o| {
      let o = o.clone_ref(py);
      Box::new(move |text: &str| -> String {
        Python::attach(|py| {
          o.call1(py, (text,))
            .and_then(|r| r.extract::<String>(py))
            .unwrap_or_else(|_| text.to_string())
        })
      }) as CleanFnBox
    })
  };
  let pair_tf: Option<PairFnBox> = pair_transform_fn.as_ref().map(|o| {
    let o = o.clone_ref(py);
    Box::new(move |m: &str, c: Option<&str>| -> (String, Option<String>) {
      Python::attach(|py| {
        let result = o.call1(py, (m, c));
        match result {
          Ok(r) => {
            let tuple: (String, Option<String>) = r.extract(py).unwrap_or_else(|_| (m.to_string(), c.map(|s| s.to_string())));
            tuple
          }
          Err(_) => (m.to_string(), c.map(|s| s.to_string())),
        }
      })
    }) as PairFnBox
  });
  let same_fn: Option<SameFnBox> = mula_same_fn.as_ref().map(|o| {
    let o = o.clone_ref(py);
    Box::new(move |a: &str, b: &str| -> bool {
      Python::attach(|py| {
        o.call1(py, (a, b))
          .and_then(|r| r.extract::<bool>(py))
          .unwrap_or(false)
      })
    }) as SameFnBox
  });
  (wrap_str(mula_clean_fn), wrap_str(commentary_clean_fn), pair_tf, same_fn)
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (target_md_file, source_file, commentary_title, variant_mUla_title=None, source_mUla_title="\u{2e}\u{42c}\u{2e}", source_commentary_title="\u{35f}\u{4ed}\u{2d}\u{2bd}\u{2be}", target_mUla_title="\u{2e}\u{42c}\u{2e}", mUla_clean_fn=None, commentary_clean_fn=None, pair_transform_fn=None, mUla_same_fn=None, insert_into_empty_headings=true, commentary_attributes_str=None, remove_from_source=true, delete_empty_source=true, dry_run=false))]
fn interleave_paired_mula_commentary_file(
  py: Python<'_>,
  target_md_file: &Bound<'_, PyAny>,
  source_file: &Bound<'_, PyAny>,
  commentary_title: &str,
  variant_mUla_title: Option<&str>,
  source_mUla_title: &str,
  source_commentary_title: &str,
  target_mUla_title: &str,
  mUla_clean_fn: Option<Py<PyAny>>,
  commentary_clean_fn: Option<Py<PyAny>>,
  pair_transform_fn: Option<Py<PyAny>>,
  mUla_same_fn: Option<Py<PyAny>>,
  insert_into_empty_headings: bool,
  commentary_attributes_str: Option<&str>,
  remove_from_source: bool,
  delete_empty_source: bool,
  dry_run: bool,
) -> PyResult<Option<(String, String)>> {
  let mut target_inner = if let Ok(mf) = target_md_file.cast::<MdFile>() {
    mf.borrow().inner.clone()
  } else {
    md_curation::file::MdFile::new(path_to_string(target_md_file), None)
  };
  let cur_source: Option<String> = if source_file.is_callable() {
    let r = source_file.call1((target_inner.file_path.clone(),))?;
    if r.is_none() {
      None
    } else {
      Some(r.extract::<String>()?)
    }
  } else {
    Some(path_to_string(source_file))
  };
  let Some(cur_source) = cur_source else { return Ok(None) };
  if !Path::new(&cur_source).exists() {
    return Ok(None);
  }
  let (clean_m, clean_c, pair_tf, same_fn) = make_clean_fns(py, &mUla_clean_fn, &commentary_clean_fn, &pair_transform_fn, &mUla_same_fn);
  conv(md_curation::content_processor::details::maker::interleave_paired_mula_commentary_file(
    &mut target_inner,
    &cur_source,
    commentary_title,
    variant_mUla_title,
    source_mUla_title,
    source_commentary_title,
    target_mUla_title,
    clean_m.as_deref(),
    clean_c.as_deref(),
    pair_tf.as_deref(),
    same_fn.as_deref(),
    insert_into_empty_headings,
    commentary_attributes_str,
    remove_from_source,
    delete_empty_source,
    dry_run,
  ))
}

// ---------- details.transformer bindings ----------

fn inserter_from_py(obj: &Option<Bound<'_, PyAny>>, default: md_curation::content_processor::details::transformer::Inserter) -> PyResult<md_curation::content_processor::details::transformer::Inserter> {
  use md_curation::content_processor::details::transformer::Inserter;
  let Some(obj) = obj else { return Ok(default) };
  if obj.is_none() {
    return Ok(default);
  }
  Python::attach(|py| {
    let page_element = py.import("bs4.element")?.getattr("PageElement")?;
    let after = page_element.getattr("insert_after")?;
    let before = page_element.getattr("insert_before")?;
    if obj.is(&after) {
      Ok(Inserter::After)
    } else if obj.is(&before) {
      Ok(Inserter::Before)
    } else {
      Err(PyTypeError::new_err("custom bs4 inserters are not supported by the Rust core"))
    }
  })
}

#[pyfunction]
#[pyo3(signature = (content, content_str_transformer=None, title_transformer=None, title_pattern=None, start_string=None, details_css="body>details", *args, **kwargs))]
fn transform_details_with_soup(
  py: Python<'_>,
  content: &str,
  content_str_transformer: Option<Py<PyAny>>,
  title_transformer: Option<Py<PyAny>>,
  title_pattern: Option<&str>,
  start_string: Option<&str>,
  details_css: &str,
  args: &Bound<'_, PyTuple>,
  kwargs: Option<&Bound<'_, PyDict>>,
) -> PyResult<String> {
  use md_curation::content_processor::details::transformer::DetailsCss;
  let css = DetailsCss::parse(details_css).map_err(|e| PyValueError::new_err(e.to_string()))?;
  let args_clone: Vec<Py<PyAny>> = args.iter().map(|a| a.unbind()).collect();
  let kwargs_clone: Option<pyo3::Py<PyDict>> = kwargs.map(|k| k.clone().unbind());
  let call_with_text = |obj: &Py<PyAny>, text: &str| -> String {
    Python::attach(|py| {
      let mut call_args: Vec<Py<PyAny>> = vec![text.into_py_any(py).expect("into_py_any")];
      call_args.extend(args_clone.iter().map(|a| a.clone_ref(py)));
      let args_tuple = PyTuple::new(py, call_args).expect("args tuple");
      let kw_bound: Option<Bound<'_, PyDict>> = kwargs_clone.as_ref().map(|k| k.bind(py).clone());
      obj.call(py, args_tuple, kw_bound.as_ref())
        .and_then(|r| r.extract::<String>(py))
        .unwrap_or_else(|_| text.to_string())
    })
  };
  let content_fn: Option<Box<dyn Fn(&str) -> String>> = content_str_transformer.as_ref().map(|o| {
    let o = o.clone_ref(py);
    Box::new(move |text: &str| call_with_text(&o, text)) as Box<dyn Fn(&str) -> String>
  });
  let title_fn: Option<Box<dyn Fn(&str) -> String>> = title_transformer.as_ref().map(|o| {
    let o = o.clone_ref(py);
    Box::new(move |text: &str| call_with_text(&o, text)) as Box<dyn Fn(&str) -> String>
  });
  conv(md_curation::content_processor::details::transformer::transform_details_with_soup(
    content,
    content_fn.as_deref(),
    title_fn.as_deref(),
    title_pattern,
    start_string,
    css,
  ))
}

#[pyfunction]
#[pyo3(signature = (content, title_pattern=None, details_css="body>details"))]
fn detail_remover(content: &str, title_pattern: Option<&str>, details_css: &str) -> PyResult<String> {
  use md_curation::content_processor::details::transformer::DetailsCss;
  let css = DetailsCss::parse(details_css).map_err(|e| PyValueError::new_err(e.to_string()))?;
  conv(md_curation::content_processor::details::transformer::detail_remover(content, title_pattern, css))
}

#[pyfunction]
#[pyo3(signature = (content, remove_detail=false))]
fn add_detail_footnotes(content: &str, remove_detail: bool) -> PyResult<String> {
  conv(md_curation::content_processor::details::transformer::add_detail_footnotes(content, remove_detail))
}

#[pyfunction]
fn details_to_latex(content: &str) -> PyResult<String> {
  conv(md_curation::content_processor::details::transformer::details_to_latex(content))
}

#[pyfunction]
#[pyo3(signature = (content, title_pattern=None, title_maker=None))]
fn dedetailsify(
  py: Python<'_>,
  content: &str,
  title_pattern: Option<&str>,
  title_maker: Option<Py<PyAny>>,
) -> PyResult<String> {
  let maker_box: Option<Box<dyn Fn(&str) -> String>> = title_maker.as_ref().map(|o| {
    let o = o.clone_ref(py);
    Box::new(move |t: &str| -> String {
      Python::attach(|py| {
        o.call1(py, (t,))
          .and_then(|r| r.extract::<String>(py))
          .unwrap_or_else(|_| format!("**{t}**—\n"))
      })
    }) as Box<dyn Fn(&str) -> String>
  });
  let default_maker = |t: &str| format!("**{t}**—\n");
  let maker: &dyn Fn(&str) -> String = maker_box.as_deref().unwrap_or(&default_maker);
  conv(md_curation::content_processor::details::transformer::dedetailsify(content, title_pattern, maker))
}

#[pyfunction]
#[pyo3(signature = (content, source_script, dest_script="devanagari", title=None))]
fn transliterate_details(content: &str, source_script: &str, dest_script: &str, title: Option<&str>) -> PyResult<String> {
  conv(md_curation::content_processor::details::transformer::transliterate_details(
    content,
    source_script,
    dest_script,
    title,
  ))
}

#[pyfunction]
#[pyo3(signature = (content, title_pattern="विश्वास-प्रस्तुतिः", start_text=None))]
fn restore_mula(content: &str, title_pattern: &str, start_text: Option<&str>) -> PyResult<String> {
  conv(md_curation::content_processor::details::transformer::restore_mula(content, title_pattern, start_text))
}

#[pyfunction]
#[pyo3(signature = (content, old_title_pattern="मूलम्(.*)", new_title="विश्वास-प्रस्तुतिः\\1", inserter=None, content_transformer=None))]
fn insert_duplicate_adjascent(
  py: Python<'_>,
  content: &str,
  old_title_pattern: &str,
  new_title: &str,
  inserter: Option<Bound<'_, PyAny>>,
  content_transformer: Option<Py<PyAny>>,
) -> PyResult<String> {
  use md_curation::content_processor::details::transformer::Inserter;
  let ins = inserter_from_py(&inserter, Inserter::Before)?;
  let identity = |text: &str| text.to_string();
  let ct_box: Option<Box<dyn Fn(&str) -> String>> = content_transformer.as_ref().map(|o| {
    let o = o.clone_ref(py);
    Box::new(move |text: &str| -> String {
      Python::attach(|py| {
        o.call1(py, (text,))
          .and_then(|r| r.extract::<String>(py))
          .unwrap_or_else(|_| text.to_string())
      })
    }) as Box<dyn Fn(&str) -> String>
  });
  let ct: &dyn Fn(&str) -> String = ct_box.as_deref().unwrap_or(&identity);
  conv(md_curation::content_processor::details::transformer::insert_duplicate_adjascent(
    content,
    old_title_pattern,
    new_title,
    ins,
    ct,
  ))
}

#[pyfunction]
#[pyo3(signature = (content, metadata=None, title=None, new_element=None, inserter=None))]
fn insert_adjascent_element(
  content: &str,
  metadata: Option<Py<PyAny>>,
  title: Option<&str>,
  new_element: Option<Bound<'_, PyAny>>,
  inserter: Option<Bound<'_, PyAny>>,
) -> PyResult<String> {
  use md_curation::content_processor::details::transformer::{AdjacentElement, Inserter};
  let _ = metadata;
  let Some(new_element) = new_element else {
    return Err(PyTypeError::new_err("new_element is required"));
  };
  let element = if let Ok(d) = new_element.cast::<Detail>() {
    AdjacentElement::Detail(d.borrow().inner.clone())
  } else {
    AdjacentElement::Html(path_to_string(&new_element))
  };
  let ins = inserter_from_py(&inserter, Inserter::After)?;
  conv(md_curation::content_processor::details::transformer::insert_adjascent_element(
    content,
    title,
    &element,
    ins,
  ))
}

#[pyfunction]
fn remove_adjascent_duplicates(content: &str) -> PyResult<String> {
  conv(md_curation::content_processor::details::transformer::remove_adjascent_duplicates(content))
}

#[pyfunction]
#[pyo3(signature = (content, titles, if_adjacent=false, metadata=None))]
fn rearrange_details(
  content: &str,
  titles: Vec<String>,
  if_adjacent: bool,
  metadata: Option<Py<PyAny>>,
) -> PyResult<String> {
  let _ = metadata;
  conv(md_curation::content_processor::details::transformer::rearrange_details(content, &titles, if_adjacent))
}

#[pyfunction]
fn merge_details(content: &str, titles: &Bound<'_, PyAny>) -> PyResult<String> {
  let titles_vec: Vec<String> = if let Ok(s) = titles.extract::<String>() {
    vec![s]
  } else {
    titles.extract::<Vec<String>>()?
  };
  conv(md_curation::content_processor::details::transformer::merge_details(content, &titles_vec))
}

#[pyfunction]
#[pyo3(signature = (content, titles, wrapper_title="सर्वाष् टीकाः"))]
fn lift_details_out_of_wrapper(content: &str, titles: &Bound<'_, PyAny>, wrapper_title: &str) -> PyResult<String> {
  let titles_vec: Vec<String> = if let Ok(s) = titles.extract::<String>() {
    vec![s]
  } else {
    titles.extract::<Vec<String>>()?
  };
  conv(md_curation::content_processor::details::transformer::lift_details_out_of_wrapper(content, &titles_vec, wrapper_title))
}

#[pyfunction]
#[pyo3(signature = (content, title_filter=".*", top_level_only=true))]
fn merge_successive(content: &str, title_filter: &str, top_level_only: bool) -> PyResult<String> {
  conv(md_curation::content_processor::details::transformer::merge_successive(content, title_filter, top_level_only))
}

#[pyfunction]
#[pyo3(signature = (content, title_pattern=None, suffix="", skip_js_includes=true, recursive=false))]
fn bold_detail_headings(
  content: &str,
  title_pattern: Option<&str>,
  suffix: &str,
  skip_js_includes: bool,
  recursive: bool,
) -> PyResult<String> {
  conv(md_curation::content_processor::details::transformer::bold_detail_headings(
    content,
    title_pattern,
    suffix,
    skip_js_includes,
    recursive,
  ))
}

#[pyfunction]
#[pyo3(signature = (content, target_title_pattern=".*", ref_title_pattern="मूलम्.+", seek_before=true, metadata=None))]
fn set_id_from_neighbor(
  content: &str,
  target_title_pattern: &str,
  ref_title_pattern: &str,
  seek_before: bool,
  metadata: Option<Py<PyAny>>,
) -> PyResult<String> {
  let _ = metadata;
  conv(md_curation::content_processor::details::transformer::set_id_from_neighbor(
    content,
    target_title_pattern,
    ref_title_pattern,
    seek_before,
  ))
}

#[pyfunction]
#[pyo3(signature = (content, title_filter=".*", number_pattern=None, script="devanagari"))]
fn autonumber_details(content: &str, title_filter: &str, number_pattern: Option<&str>, script: &str) -> PyResult<String> {
  let _ = title_filter;
  conv(md_curation::content_processor::details::transformer::autonumber_details(
    content,
    title_filter,
    number_pattern,
    script,
  ))
}

// ---------- footnote.cleaner bindings ----------

fn block_info_to_py(py: Python<'_>, b: &md_curation::content_processor::footnote::cleaner::BlockInfo) -> PyResult<Py<PyAny>> {
  let d = PyDict::new(py);
  d.set_item("open", b.open)?;
  d.set_item("inner", b.inner)?;
  d.set_item("close", b.close)?;
  d.set_item("close_end", b.close_end)?;
  d.set_item("summary", &b.summary)?;
  Ok(d.into_py_any(py).expect("into_py_any"))
}

fn blocks_from_py(blocks: &[Bound<'_, PyAny>]) -> PyResult<Vec<md_curation::content_processor::footnote::cleaner::BlockInfo>> {
  let mut out = Vec::new();
  for item in blocks {
    let d = item.cast::<PyDict>()?;
    let get_usize = |k: &str| -> PyResult<usize> {
      Ok(d.get_item(k)?.map(|v| v.extract::<usize>()).transpose()?.unwrap_or_default())
    };
    out.push(md_curation::content_processor::footnote::cleaner::BlockInfo {
      open: get_usize("open")?,
      inner: get_usize("inner")?,
      close: get_usize("close")?,
      close_end: get_usize("close_end")?,
      summary: d
        .get_item("summary")?
        .and_then(|v| v.extract::<String>().ok())
        .unwrap_or_default(),
    });
  }
  Ok(out)
}

fn ref_info_to_py(py: Python<'_>, blocks: &[md_curation::content_processor::footnote::cleaner::BlockInfo], r: &md_curation::content_processor::footnote::cleaner::RefInfo) -> PyResult<Py<PyAny>> {
  let d = PyDict::new(py);
  d.set_item("pos", r.pos)?;
  d.set_item("id", &r.id)?;
  d.set_item("key", &r.key)?;
  d.set_item("kind", r.kind.as_str())?;
  d.set_item("para", r.para)?;
  match r.block {
    Some(bi) => {
      d.set_item("block", block_info_to_py(py, &blocks[bi])?)?;
    }
    None => {
      d.set_item("block", py.None())?;
    }
  }
  Ok(d.into_py_any(py).expect("into_py_any"))
}

fn def_info_to_py(py: Python<'_>, blocks: &[md_curation::content_processor::footnote::cleaner::BlockInfo], d: &md_curation::content_processor::footnote::cleaner::DefInfo) -> PyResult<Py<PyAny>> {
  let dict = PyDict::new(py);
  dict.set_item("pos", d.pos)?;
  dict.set_item("end", d.end)?;
  dict.set_item("id", &d.id)?;
  dict.set_item("key", &d.key)?;
  dict.set_item("text", &d.text)?;
  match d.block {
    Some(bi) => {
      dict.set_item("block", block_info_to_py(py, &blocks[bi])?)?;
    }
    None => {
      dict.set_item("block", py.None())?;
    }
  }
  Ok(dict.into_py_any(py).expect("into_py_any"))
}

fn refs_from_py(refs: &[Bound<'_, PyAny>]) -> PyResult<Vec<md_curation::content_processor::footnote::cleaner::RefInfo>> {
  let mut out = Vec::new();
  for item in refs {
    let d = item.cast::<PyDict>()?;
    let get_s = |k: &str| -> String {
      d.get_item(k).ok().flatten().and_then(|v| v.extract::<String>().ok()).unwrap_or_default()
    };
    let get_u = |k: &str| -> usize {
      d.get_item(k).ok().flatten().and_then(|v| v.extract::<usize>().ok()).unwrap_or_default()
    };
    let para: (usize, usize) = d
      .get_item("para")?
      .and_then(|v| v.extract::<(usize, usize)>().ok())
      .unwrap_or((0, 0));
    out.push(md_curation::content_processor::footnote::cleaner::RefInfo {
      pos: get_u("pos"),
      id: get_s("id"),
      key: get_s("key"),
      kind: if get_s("kind") == "plain" {
        md_curation::content_processor::footnote::cleaner::RefKind::Plain
      } else {
        md_curation::content_processor::footnote::cleaner::RefKind::Bracket
      },
      para,
      block: None,
    });
  }
  Ok(out)
}

fn defs_from_py(defs: &[Bound<'_, PyAny>]) -> PyResult<Vec<md_curation::content_processor::footnote::cleaner::DefInfo>> {
  let mut out = Vec::new();
  for item in defs {
    let d = item.cast::<PyDict>()?;
    let get_s = |k: &str| -> String {
      d.get_item(k).ok().flatten().and_then(|v| v.extract::<String>().ok()).unwrap_or_default()
    };
    let get_u = |k: &str| -> usize {
      d.get_item(k).ok().flatten().and_then(|v| v.extract::<usize>().ok()).unwrap_or_default()
    };
    out.push(md_curation::content_processor::footnote::cleaner::DefInfo {
      pos: get_u("pos"),
      end: get_u("end"),
      id: get_s("id"),
      key: get_s("key"),
      text: get_s("text"),
      block: None,
    });
  }
  Ok(out)
}

fn clean_report_to_py(py: Python<'_>, r: &md_curation::content_processor::footnote::cleaner::CleanReport) -> PyResult<Py<PyAny>> {
  let d = PyDict::new(py);
  d.set_item("placed", &r.placed)?;
  d.set_item("relocated", &r.relocated)?;
  d.set_item("duplicates_dropped", &r.duplicates_dropped)?;
  d.set_item("shared", &r.shared)?;
  d.set_item("unmatched_refs", &r.unmatched_refs)?;
  d.set_item("unmatched_defs", &r.unmatched_defs)?;
  d.set_item("notes", &r.notes)?;
  Ok(d.into_py_any(py).expect("into_py_any"))
}

#[pyfunction]
fn cleaner_key_of(raw_id: &str) -> String {
  md_curation::content_processor::footnote::cleaner::key_of(raw_id)
}

#[pyfunction]
fn cleaner_parse_details(text: &str) -> PyResult<Vec<Py<PyAny>>> {
  let blocks = conv(md_curation::content_processor::footnote::cleaner::parse_details(text))?;
  let mut out = Vec::new();
  Python::attach(|py| {
    for b in &blocks {
      out.push(block_info_to_py(py, b)?);
    }
    Ok::<(), PyErr>(())
  })?;
  Ok(out)
}

#[pyfunction]
fn cleaner_line_depths(text: &str, blocks: Vec<Bound<'_, PyAny>>) -> PyResult<Vec<usize>> {
  let blocks = blocks_from_py(&blocks)?;
  Ok(md_curation::content_processor::footnote::cleaner::line_depths(text, &blocks))
}

#[pyfunction]
fn cleaner_innermost_block(blocks: Vec<Bound<'_, PyAny>>, pos: usize) -> PyResult<Option<Py<PyAny>>> {
  let blocks = blocks_from_py(&blocks)?;
  Ok(match md_curation::content_processor::footnote::cleaner::innermost_block(&blocks, pos) {
    Some(bi) => {
      let mut out = None;
      Python::attach(|py| {
        out = Some(block_info_to_py(py, &blocks[bi])?);
        Ok::<(), PyErr>(())
      })?;
      out
    }
    None => None,
  })
}

#[pyfunction]
fn cleaner_own_para(text: &str, pos: usize) -> (usize, usize) {
  let chars: Vec<char> = text.chars().collect();
  md_curation::content_processor::footnote::cleaner::own_para(&chars, pos)
}

#[pyfunction]
#[pyo3(signature = (text, blocks, depths, misc_summaries=None))]
fn cleaner_collect_refs(
  py: Python<'_>,
  text: &str,
  blocks: Vec<Bound<'_, PyAny>>,
  depths: Vec<usize>,
  misc_summaries: Option<Vec<String>>,
) -> PyResult<(Vec<Py<PyAny>>, Vec<Py<PyAny>>, Vec<Py<PyAny>>)> {
  let blocks = blocks_from_py(&blocks)?;
  let misc_owned = misc_summaries.unwrap_or_else(|| vec!["Misc".to_string()]);
  let misc_refs: Vec<&str> = misc_owned.iter().map(|s| s.as_str()).collect();
  let refs = md_curation::content_processor::footnote::cleaner::collect_refs(text, &blocks, &depths, &misc_refs);
  let mut out = Vec::new();
  for r in &refs {
    out.push(ref_info_to_py(py, &blocks, r)?);
  }
  Ok((out, Vec::new(), Vec::new()))
}

#[pyfunction]
fn cleaner_collect_bare_defs(text: &str, depths: Vec<usize>) -> PyResult<Vec<Py<PyAny>>> {
  let defs = md_curation::content_processor::footnote::cleaner::collect_bare_defs(text, &depths);
  let mut out = Vec::new();
  Python::attach(|py| {
    for d in &defs {
      out.push(def_info_to_py(py, &[], d)?);
    }
    Ok::<(), PyErr>(())
  })?;
  Ok(out)
}

#[pyfunction]
fn cleaner_collect_gap_defs(text: &str, blocks: Vec<Bound<'_, PyAny>>, depths: Vec<usize>) -> PyResult<Vec<Py<PyAny>>> {
  let blocks = blocks_from_py(&blocks)?;
  let defs = md_curation::content_processor::footnote::cleaner::collect_gap_defs(text, &blocks, &depths);
  let mut out = Vec::new();
  Python::attach(|py| {
    for d in &defs {
      out.push(def_info_to_py(py, &blocks, d)?);
    }
    Ok::<(), PyErr>(())
  })?;
  Ok(out)
}

#[pyfunction]
fn cleaner_collect_inside_defs(text: &str, blocks: Vec<Bound<'_, PyAny>>, depths: Vec<usize>) -> PyResult<Vec<Py<PyAny>>> {
  let blocks = blocks_from_py(&blocks)?;
  let defs = md_curation::content_processor::footnote::cleaner::collect_inside_defs(text, &blocks, &depths);
  let mut out = Vec::new();
  Python::attach(|py| {
    for d in &defs {
      out.push(def_info_to_py(py, &blocks, d)?);
    }
    Ok::<(), PyErr>(())
  })?;
  Ok(out)
}

#[pyfunction]
fn cleaner_monotone_match(refs: Vec<Bound<'_, PyAny>>, defs: Vec<Bound<'_, PyAny>>) -> PyResult<Vec<(usize, usize)>> {
  let refs = refs_from_py(&refs)?;
  let defs = defs_from_py(&defs)?;
  Ok(md_curation::content_processor::footnote::cleaner::monotone_match(&refs, &defs))
}

#[pyfunction]
#[pyo3(signature = (content, misc_summaries=None, allow_relocate=true, skip_bare=None))]
fn match_dangling_footnotes_sequentially(
  py: Python<'_>,
  content: &str,
  misc_summaries: Option<Vec<String>>,
  allow_relocate: bool,
  skip_bare: Option<Vec<usize>>,
) -> PyResult<(String, Py<PyAny>)> {
  let misc_owned = misc_summaries.unwrap_or_else(|| vec!["Misc".to_string()]);
  let misc_refs: Vec<&str> = misc_owned.iter().map(|s| s.as_str()).collect();
  let skip_owned = skip_bare.unwrap_or_default();
  let (new_content, report) = conv(md_curation::content_processor::footnote::cleaner::match_dangling_footnotes_sequentially(
    content,
    &misc_refs,
    allow_relocate,
    &skip_owned,
  ))?;
  Ok((new_content, clean_report_to_py(py, &report)?))
}

#[pyfunction]
fn match_dangling_star_footnotes(py: Python<'_>, content: &str) -> PyResult<(String, Py<PyAny>)> {
  let (new_content, report) =
    conv(md_curation::content_processor::footnote::cleaner::match_dangling_star_footnotes(content))?;
  Ok((new_content, clean_report_to_py(py, &report)?))
}

#[pyfunction]
#[pyo3(signature = (prev_content, curr_content, misc_summaries=None))]
fn match_cross_file_footnotes(
  py: Python<'_>,
  prev_content: &str,
  curr_content: &str,
  misc_summaries: Option<Vec<String>>,
) -> PyResult<(String, String, Py<PyAny>)> {
  let misc_owned = misc_summaries.unwrap_or_else(|| vec!["Misc".to_string()]);
  let misc_refs: Vec<&str> = misc_owned.iter().map(|s| s.as_str()).collect();
  let (new_prev, new_curr, report) = conv(md_curation::content_processor::footnote::cleaner::match_cross_file_footnotes(
    prev_content,
    curr_content,
    &misc_refs,
  ))?;
  Ok((new_prev, new_curr, clean_report_to_py(py, &report)?))
}

#[pyfunction]
#[pyo3(signature = (dir_path, write=false, misc_summaries=None))]
fn match_lone_footnotes_in_directory(
  py: Python<'_>,
  dir_path: &str,
  write: bool,
  misc_summaries: Option<Vec<String>>,
) -> PyResult<Py<PyAny>> {
  let misc_owned = misc_summaries.unwrap_or_else(|| vec!["Misc".to_string()]);
  let misc_refs: Vec<&str> = misc_owned.iter().map(|s| s.as_str()).collect();
  let reports = conv(md_curation::content_processor::footnote::cleaner::match_lone_footnotes_in_directory(
    Path::new(dir_path),
    write,
    &misc_refs,
  ))?;
  let dict = PyDict::new(py);
  for (name, report) in &reports {
    dict.set_item(name, clean_report_to_py(py, report)?)?;
  }
  Ok(dict.into_py_any(py).expect("into_py_any"))
}

#[pyfunction]
#[pyo3(signature = (path, write=false, misc_summaries=None, allow_relocate=true, skip_bare=None))]
fn cleaner_process_file(
  py: Python<'_>,
  path: &str,
  write: bool,
  misc_summaries: Option<Vec<String>>,
  allow_relocate: bool,
  skip_bare: Option<Vec<usize>>,
) -> PyResult<(bool, Py<PyAny>)> {
  let misc_owned = misc_summaries.unwrap_or_else(|| vec!["Misc".to_string()]);
  let misc_refs: Vec<&str> = misc_owned.iter().map(|s| s.as_str()).collect();
  let skip_owned = skip_bare.unwrap_or_default();
  let skip_bare = &skip_owned;
  let (changed, report) = conv(md_curation::content_processor::footnote::cleaner::process_file(
    Path::new(path),
    write,
    &misc_refs,
    allow_relocate,
    &skip_bare,
  ))?;
  Ok((changed, clean_report_to_py(py, &report)?))
}

// ---------- content_processor (mod) + simple helpers bindings ----------

#[pyfunction]
#[pyo3(signature = (text, source_script, dest_script))]
fn transliterate(text: &str, source_script: &str, dest_script: &str) -> PyResult<String> {
  conv(md_curation::content_processor::transliterate(text, source_script, dest_script))
}

#[pyfunction]
fn separate_tamil(text: &str) -> String {
  md_curation::content_processor::separate_tamil(text)
}

#[pyfunction]
fn replace_texts_content(content: &str, patterns: Vec<String>, replacement: &str) -> PyResult<String> {
  conv(md_curation::content_processor::replace_texts_content(content, &patterns, replacement))
}

#[pyfunction]
fn fix_special_tags(content: &str) -> String {
  md_curation::content_processor::fix_special_tags(content)
}

#[pyfunction]
fn remove_links(content: &str) -> String {
  md_curation::content_processor::remove_links(content)
}

#[pyfunction]
fn fix_bold_italics(content: &str) -> String {
  md_curation::content_processor::fix_bold_italics(content)
}

#[pyfunction]
fn fix_private_use_roman(content: &str) -> String {
  md_curation::content_processor::fix_private_use_roman(content)
}

#[pyfunction]
#[pyo3(signature = (content, pattern, use_ordinal=false))]
fn get_quasi_section_int_map(py: Python<'_>, content: &str, pattern: &str, use_ordinal: bool) -> PyResult<Py<PyAny>> {
  let map = conv(md_curation::content_processor::get_quasi_section_int_map(content, pattern, use_ordinal))?;
  let dict = PyDict::new(py);
  for (k, v) in map {
    dict.set_item(k, QuasiMatchPy { inner: v })?;
  }
  Ok(dict.into_py_any(py).expect("into_py_any"))
}

#[pyfunction]
#[pyo3(signature = (text, index=0))]
fn extract_codeblock(text: &str, index: usize) -> PyResult<String> {
  conv(md_curation::content_processor::extract_codeblock(text, index))
}

#[pyfunction]
fn sp_remove_fake_linebreaks(content: &str) -> String {
  md_curation::content_processor::space_helper::remove_fake_linebreaks(content)
}

#[pyfunction]
fn sp_remove_fake_newlines_safe(text: &str) -> String {
  md_curation::content_processor::space_helper::remove_fake_newlines_safe(text)
}

#[pyfunction]
fn sp_fix_indented_quotations(content: &str) -> PyResult<String> {
  conv(md_curation::content_processor::space_helper::fix_indented_quotations(content))
}

#[pyfunction]
fn sp_markdownify_newlines(text: &str) -> String {
  md_curation::content_processor::space_helper::markdownify_newlines(text)
}

#[pyfunction]
fn sp_dehyphenate_interline_words_devanagari(text: &str) -> String {
  md_curation::content_processor::space_helper::dehyphenate_interline_words_devanagari(text)
}

#[pyfunction]
fn sp_make_md_verse_lines(text: &str) -> String {
  md_curation::content_processor::space_helper::make_md_verse_lines(text)
}

#[pyfunction]
fn sp_fix_danda_spaces(text: &str) -> String {
  md_curation::content_processor::space_helper::fix_danda_spaces(text)
}

#[pyfunction]
fn sp_make_lines_end_with_pattern(content: &str, full_line_pattern: &str) -> PyResult<String> {
  conv(md_curation::content_processor::space_helper::make_lines_end_with_pattern(content, full_line_pattern))
}

#[pyfunction]
#[pyo3(signature = (content, script="devanagari"))]
fn sp_dehyphenate_sanskrit_verse_line_endings(content: &str, script: &str) -> PyResult<String> {
  conv(md_curation::content_processor::space_helper::dehyphenate_sanskrit_verse_line_endings(content, script))
}

#[pyfunction]
fn sp_make_paras(content: &str) -> String {
  md_curation::content_processor::space_helper::make_paras(content)
}

#[pyfunction]
fn sp_fix_markup(text: &str) -> String {
  md_curation::content_processor::space_helper::fix_markup(text)
}

#[pyfunction]
fn sp_fix_ut_dharmashaastra_markup(c: &str) -> String {
  md_curation::content_processor::space_helper::fix_ut_dharmashaastra_markup(c)
}

#[pyfunction]
#[pyo3(signature = (content, after_too=false))]
fn sp_empty_line_around_quotes(content: &str, after_too: bool) -> String {
  md_curation::content_processor::space_helper::empty_line_around_quotes(content, after_too)
}

#[pyfunction]
fn sp_remove_excess_newlines(content: &str) -> String {
  md_curation::content_processor::space_helper::remove_excess_newlines(content)
}

#[pyfunction]
#[pyo3(signature = (content, remove_parenthized_text=true))]
fn strip_remove_non_content_text(content: &str, remove_parenthized_text: bool) -> PyResult<String> {
  conv(md_curation::content_processor::stripper::remove_non_content_text(content, remove_parenthized_text))
}

#[pyfunction]
fn strip_get_comparison_text(text: &str) -> PyResult<String> {
  conv(md_curation::content_processor::stripper::get_comparison_text(text))
}

#[pyfunction]
fn qh_get_quote_level(line: &str) -> usize {
  md_curation::content_processor::quote_helper::get_quote_level(line)
}

#[pyfunction]
fn qh_strip_quote_markers(line: &str) -> String {
  md_curation::content_processor::quote_helper::strip_quote_markers(line)
}

#[pyfunction]
fn qh_convert_markdown_to_latex_leftbar(content: &str) -> String {
  md_curation::content_processor::quote_helper::convert_markdown_to_latex_leftbar(content)
}

#[pyfunction]
fn embed_set_audio_caption_from_filename(text: &str, prefix: &str) -> String {
  md_curation::content_processor::embed_helper::set_audio_caption_from_filename(text, prefix)
}

#[pyfunction]
fn embed_remove_embeds(content: &str) -> String {
  md_curation::content_processor::embed_helper::remove_embeds(content)
}

#[pyfunction]
fn ambuda_replace_tags(content: &str) -> String {
  md_curation::content_processor::ambuda_helper::replace_tags(content)
}

// ---------- library bindings ----------

fn to_py_mdfile(inner: md_curation::file::MdFile) -> MdFile {
  MdFile { inner }
}

fn md_files_clone_list(arg: &Bound<'_, PyAny>) -> PyResult<Vec<md_curation::file::MdFile>> {
  let list = arg.cast::<PyList>()?;
  let mut out = Vec::new();
  for item in list.iter() {
    let mf = item.cast::<MdFile>()?;
    out.push(mf.borrow().inner.clone());
  }
  Ok(out)
}

fn path_filter_from_py(py: Python<'_>, filter: &Option<Py<PyAny>>) -> Option<Box<dyn Fn(&std::path::Path) -> bool>> {
  filter.as_ref().map(|o| {
    let o = o.clone_ref(py);
    Box::new(move |p: &std::path::Path| -> bool {
      Python::attach(|py| {
        o.call1(py, (p.to_string_lossy().into_owned(),))
          .and_then(|r| r.extract::<bool>(py))
          .unwrap_or(true)
      })
    }) as Box<dyn Fn(&std::path::Path) -> bool>
  })
}

#[pyfunction]
#[pyo3(signature = (dir_path, file_pattern="**/*.md", file_name_filter=None))]
fn lib_get_md_files_from_path(
  py: Python<'_>,
  dir_path: &str,
  file_pattern: &str,
  file_name_filter: Option<Py<PyAny>>,
) -> PyResult<Vec<MdFile>> {
  let filter = path_filter_from_py(py, &file_name_filter);
  conv(md_curation::library::get_md_files_from_path(
    dir_path,
    file_pattern,
    filter.as_deref(),
  ))
  .map(|files| files.into_iter().map(to_py_mdfile).collect())
}

#[pyfunction]
fn lib_get_audio_file_urls(md_files: &Bound<'_, PyAny>) -> PyResult<Vec<String>> {
  let mut files = md_files_clone_list(md_files)?;
  conv(md_curation::library::get_audio_file_urls(&mut files))
}

#[pyfunction]
#[pyo3(signature = (dir_path, content_condition=None, file_pattern="**/*.md", file_name_filter=None))]
fn lib_list_matching_files(
  py: Python<'_>,
  dir_path: &str,
  content_condition: Option<Py<PyAny>>,
  file_pattern: &str,
  file_name_filter: Option<Py<PyAny>>,
) -> PyResult<Vec<String>> {
  let filter = path_filter_from_py(py, &file_name_filter);
  let cond_box: Option<Box<dyn Fn(&str) -> bool>> = content_condition.as_ref().map(|o| {
    let o = o.clone_ref(py);
    Box::new(move |text: &str| -> bool {
      Python::attach(|py| {
        o.call1(py, (text,))
          .and_then(|r| r.extract::<bool>(py))
          .unwrap_or(false)
      })
    }) as Box<dyn Fn(&str) -> bool>
  });
  conv(md_curation::library::list_matching_files(
    dir_path,
    cond_box.as_deref(),
    file_pattern,
    filter.as_deref(),
  ))
}

#[pyfunction]
#[pyo3(signature = (src_dir, detail_title, expected_detail_count=1))]
fn lib_list_files_with_missing_details(
  src_dir: &str,
  detail_title: &str,
  expected_detail_count: usize,
) -> PyResult<Vec<(String, usize)>> {
  conv(md_curation::library::list_files_with_missing_details(
    src_dir,
    detail_title,
    expected_detail_count,
  ))
}

#[pyfunction]
#[pyo3(signature = (dest_path, main_source_path, aux_source_list, source_script="devanagari", h1_level=3, dry_run=false))]
fn lib_make_per_src_folder_content_files(
  dest_path: &str,
  main_source_path: &str,
  aux_source_list: Vec<String>,
  source_script: &str,
  h1_level: i64,
  dry_run: bool,
) -> PyResult<()> {
  conv(md_curation::library::make_per_src_folder_content_files(
    dest_path,
    main_source_path,
    &aux_source_list,
    source_script,
    h1_level,
    dry_run,
  ))
}

#[pyfunction]
#[pyo3(signature = (source_dir, file_extension, source_format=None, dry_run=false))]
fn lib_import_md_recursive(
  source_dir: &str,
  file_extension: &str,
  source_format: Option<&str>,
  dry_run: bool,
) -> PyResult<()> {
  conv(md_curation::library::import_md_recursive(
    source_dir,
    file_extension,
    source_format,
    dry_run,
  ))
}

// ---------- library.metadata_helper bindings ----------

#[pyfunction]
#[pyo3(signature = (dir_path, dest_script="devanagari", first_file_index=1, dry_run=false, recursive=false, format=None))]
fn meta_ensure_ordinal_in_title(
  dir_path: &str,
  dest_script: Option<&str>,
  first_file_index: i64,
  dry_run: bool,
  recursive: bool,
  format: Option<String>,
) -> PyResult<()> {
  conv(md_curation::library::metadata_helper::ensure_ordinal_in_title(
    dir_path,
    dest_script,
    first_file_index,
    dry_run,
    recursive,
    format,
  ))
}

#[pyfunction]
fn meta_pad_title_numbering(dir_path: &str, dry_run: bool) -> PyResult<()> {
  conv(md_curation::library::metadata_helper::pad_title_numbering(dir_path, dry_run))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (md_file, source_script=None, mixed_languages_in_titles=true, max_title_length=50, dry_run=false, skip_dirs=true, maybe_use_dravidian_variant="yes", overwrite=false))]
fn meta_set_filename_from_title(
  md_file: &Bound<'_, PyAny>,
  source_script: Option<&str>,
  mixed_languages_in_titles: bool,
  max_title_length: usize,
  dry_run: bool,
  skip_dirs: bool,
  maybe_use_dravidian_variant: &str,
  overwrite: bool,
) -> PyResult<()> {
  let mf = md_file.cast::<MdFile>()?;
  let mut guard = mf.borrow_mut();
  conv(md_curation::library::metadata_helper::set_filename_from_title(
    &mut guard.inner,
    source_script,
    mixed_languages_in_titles,
    max_title_length,
    dry_run,
    skip_dirs,
    maybe_use_dravidian_variant,
    overwrite,
  ))
}

#[pyfunction]
fn meta_move_file(md_file: &Bound<'_, PyAny>, new_file_name: &str, dry_run: bool) -> PyResult<()> {
  let mf = md_file.cast::<MdFile>()?;
  let guard = mf.borrow();
  conv(md_curation::library::metadata_helper::move_file(&guard.inner, new_file_name, dry_run))
}

#[pyfunction]
#[pyo3(signature = (md_file, max_length=50, dry_run=false))]
fn meta_truncate_file_name(md_file: &Bound<'_, PyAny>, max_length: usize, dry_run: bool) -> PyResult<()> {
  let mf = md_file.cast::<MdFile>()?;
  let mut guard = mf.borrow_mut();
  conv(md_curation::library::metadata_helper::truncate_file_name(&mut guard.inner, max_length, dry_run))
}

#[pyfunction]
#[pyo3(signature = (file_path, dest_script=None, maybe_use_dravidian_variant=None))]
fn meta_get_title_from_filename(
  file_path: &str,
  dest_script: Option<&str>,
  maybe_use_dravidian_variant: Option<&str>,
) -> PyResult<String> {
  conv(md_curation::library::metadata_helper::get_title_from_filename(
    file_path,
    dest_script,
    maybe_use_dravidian_variant,
  ))
}

#[pyfunction]
fn meta_get_index_from_filename(file_path: &str, dest_script: Option<&str>) -> PyResult<String> {
  conv(md_curation::library::metadata_helper::get_index_from_filename(file_path, dest_script))
}

#[pyfunction]
#[pyo3(signature = (md_file, dest_script="devanagari", overwrite=true, dry_run=false, maybe_use_dravidian_variant=None))]
fn meta_set_title_from_filename(
  md_file: &Bound<'_, PyAny>,
  dest_script: Option<&str>,
  overwrite: bool,
  dry_run: bool,
  maybe_use_dravidian_variant: Option<&str>,
) -> PyResult<()> {
  let mf = md_file.cast::<MdFile>()?;
  let mut guard = mf.borrow_mut();
  conv(md_curation::library::metadata_helper::set_title_from_filename(
    &mut guard.inner,
    dest_script,
    overwrite,
    dry_run,
    maybe_use_dravidian_variant,
  ))
}

#[pyfunction]
#[pyo3(signature = (md_file, dest_script="devanagari", overwrite=true, dry_run=false))]
fn meta_set_index_from_filename(
  md_file: &Bound<'_, PyAny>,
  dest_script: Option<&str>,
  overwrite: bool,
  dry_run: bool,
) -> PyResult<()> {
  let mf = md_file.cast::<MdFile>()?;
  let mut guard = mf.borrow_mut();
  conv(md_curation::library::metadata_helper::set_index_from_filename(
    &mut guard.inner,
    dest_script,
    overwrite,
    dry_run,
  ))
}

#[pyfunction]
#[pyo3(signature = (md_file, dest_script="devanagari", dry_run=false))]
fn meta_prepend_file_index_to_title(md_file: &Bound<'_, PyAny>, dest_script: &str, dry_run: bool) -> PyResult<()> {
  let mf = md_file.cast::<MdFile>()?;
  let mut guard = mf.borrow_mut();
  conv(md_curation::library::metadata_helper::prepend_file_index_to_title(&mut guard.inner, dest_script, dry_run))
}

#[pyfunction]
fn meta_strip_index_from_title(md_file: &Bound<'_, PyAny>, dry_run: bool) -> PyResult<()> {
  let mf = md_file.cast::<MdFile>()?;
  let mut guard = mf.borrow_mut();
  conv(md_curation::library::metadata_helper::strip_index_from_title(&mut guard.inner, dry_run))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (md_file, num_words=3, target_title_length=50, script="devanagari", replace_non_index_text=true, dry_run=false))]
fn meta_add_init_words_to_title(
  md_file: &Bound<'_, PyAny>,
  num_words: usize,
  target_title_length: Option<usize>,
  script: &str,
  replace_non_index_text: bool,
  dry_run: bool,
) -> PyResult<()> {
  let mf = md_file.cast::<MdFile>()?;
  let mut guard = mf.borrow_mut();
  conv(md_curation::library::metadata_helper::add_init_words_to_title(
    &mut guard.inner,
    num_words,
    target_title_length,
    script,
    replace_non_index_text,
    dry_run,
  ))
}

#[pyfunction]
#[pyo3(signature = (md_file, dest_script="devanagari", dry_run=false))]
fn meta_transliterate_title(md_file: &Bound<'_, PyAny>, dest_script: &str, dry_run: bool) -> PyResult<()> {
  let mf = md_file.cast::<MdFile>()?;
  let mut guard = mf.borrow_mut();
  conv(md_curation::library::metadata_helper::transliterate_title(&mut guard.inner, dest_script, dry_run))
}

#[pyfunction]
#[pyo3(signature = (md_file, removal_allower=None, rename=true, set_in_content=false, dry_run=false))]
fn meta_remove_post_numeric_title_text(
  py: Python<'_>,
  md_file: &Bound<'_, PyAny>,
  removal_allower: Option<Py<PyAny>>,
  rename: bool,
  set_in_content: bool,
  dry_run: bool,
) -> PyResult<()> {
  let allower_box: Option<Box<dyn Fn(&str) -> bool>> = removal_allower.as_ref().map(|o| {
    let o = o.clone_ref(py);
    Box::new(move |text: &str| -> bool {
      Python::attach(|py| {
        o.call1(py, (text,))
          .and_then(|r| r.extract::<bool>(py))
          .unwrap_or(true)
      })
    }) as Box<dyn Fn(&str) -> bool>
  });
  let always_true = |_: &str| true;
  let allower: &dyn Fn(&str) -> bool = allower_box.as_deref().unwrap_or(&always_true);
  let mf = md_file.cast::<MdFile>()?;
  let mut guard = mf.borrow_mut();
  conv(md_curation::library::metadata_helper::remove_post_numeric_title_text(
    &mut guard.inner,
    allower,
    rename,
    set_in_content,
    dry_run,
  ))
}

#[pyfunction]
#[pyo3(signature = (md_file, adhyaaya_pattern="([अऽ]ध्याय|[ಅಽ]ಧ್ಯಾಯ)", rename=true, set_in_content=true, dry_run=false))]
fn meta_remove_adhyaaya_word_from_title(
  md_file: &Bound<'_, PyAny>,
  adhyaaya_pattern: &str,
  rename: bool,
  set_in_content: bool,
  dry_run: bool,
) -> PyResult<()> {
  let mf = md_file.cast::<MdFile>()?;
  let mut guard = mf.borrow_mut();
  conv(md_curation::library::metadata_helper::remove_adhyaaya_word_from_title(
    &mut guard.inner,
    adhyaaya_pattern,
    rename,
    set_in_content,
    dry_run,
  ))
}

#[pyfunction]
#[pyo3(signature = (md_file, title_extractor, rename=true, log_level=20, dry_run=false))]
fn meta_set_title_from_content(
  py: Python<'_>,
  md_file: &Bound<'_, PyAny>,
  title_extractor: &Bound<'_, PyAny>,
  rename: bool,
  log_level: i64,
  dry_run: bool,
) -> PyResult<()> {
  let _ = log_level;
  let extractor = |content: &str| -> Option<String> {
    Python::attach(|py| {
      let r = title_extractor.call1((content,)).ok()?;
      if r.is_none() {
        None
      } else {
        r.extract::<String>().ok()
      }
    })
  };
  let mf = md_file.cast::<MdFile>()?;
  let mut guard = mf.borrow_mut();
  conv(md_curation::library::metadata_helper::set_title_from_content(
    &mut guard.inner,
    &extractor,
    rename,
    dry_run,
  ))
}

#[pyfunction]
#[pyo3(signature = (md_files, resolver, md_frontmatter_field_name="title", dry_run=false))]
fn meta_fix_field_values_with(
  md_files: &Bound<'_, PyAny>,
  resolver: &Bound<'_, PyAny>,
  md_frontmatter_field_name: &str,
  dry_run: bool,
) -> PyResult<()> {
  let mut files = md_files_clone_list(md_files)?;
  let resolver_fn = |mf: &md_curation::file::MdFile| -> md_curation::Result<Option<serde_json::Value>> {
    Python::attach(|py| {
      let py_mf = to_py_mdfile(mf.clone()).into_pyobject(py).map_err(|e| md_curation::error::MdError::msg(e.to_string()))?;
      let result = resolver
        .call1((py_mf,))
        .map_err(|e| md_curation::error::MdError::msg(e.to_string()))?;
      if result.is_none() {
        Ok(None)
      } else {
        let v: Py<PyAny> = result.unbind();
        let json_str = Python::attach(|py| {
          py.import("json")?.getattr("dumps")?.call1((v.bind(py),))?.extract::<String>()
        })
        .map_err(|e| md_curation::error::MdError::msg(e.to_string()))?;
        Ok(serde_json::from_str(&json_str).ok())
      }
    })
  };
  conv(md_curation::library::metadata_helper::fix_field_values_with(
    &mut files,
    &resolver_fn,
    md_frontmatter_field_name,
    dry_run,
  ))
}

#[pyfunction]
fn meta_get_metadata_field_values(md_files: &Bound<'_, PyAny>, field_name: &str) -> PyResult<Vec<String>> {
  let mut files = md_files_clone_list(md_files)?;
  let values = conv(md_curation::library::metadata_helper::get_metadata_field_values(&mut files, field_name))?;
  Ok(values
    .iter()
    .map(|v| match v {
      serde_json::Value::String(s) => s.clone(),
      other => other.to_string(),
    })
    .collect())
}

#[pyfunction]
fn meta_shloka_title_maker(text: &str) -> PyResult<Option<String>> {
  conv(md_curation::library::metadata_helper::shloka_title_maker(text))
}

#[pyfunction]
#[pyo3(signature = (dest_dir, ref_dir, insert_missing_ref_files=false, sub_path_id_maker=None, dry_run=false))]
fn meta_copy_metadata_and_filename(
  py: Python<'_>,
  dest_dir: &str,
  ref_dir: &str,
  insert_missing_ref_files: bool,
  sub_path_id_maker: Option<Py<PyAny>>,
  dry_run: bool,
) -> PyResult<()> {
  let maker_box: Option<Box<dyn Fn(&str) -> Option<String>>> = sub_path_id_maker.as_ref().map(|o| {
    let o = o.clone_ref(py);
    Box::new(move |p: &str| -> Option<String> {
      Python::attach(|py| {
        let r = o.call1(py, (p,)).ok()?;
        if r.is_none(py) {
          None
        } else {
          r.extract::<String>(py).ok()
        }
      })
    }) as Box<dyn Fn(&str) -> Option<String>>
  });
  conv(md_curation::library::metadata_helper::copy_metadata_and_filename(
    dest_dir,
    ref_dir,
    insert_missing_ref_files,
    maker_box.as_deref(),
    dry_run,
  ))
}

#[pyfunction]
fn meta_add_value_to_field(py: Python<'_>, metadata: &Bound<'_, PyDict>, field: &str, value: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
  let mut meta = py_dict_to_metadata(metadata)?;
  let json_str = py
    .import("json")?
    .getattr("dumps")?
    .call1((value,))?
    .extract::<String>()?;
  let json_value: serde_json::Value = serde_json::from_str(&json_str).unwrap_or(serde_json::Value::Null);
  md_curation::library::metadata_helper::add_value_to_field(&mut meta, field, json_value);
  metadata_to_py_dict(py, &meta)
}

#[pyfunction]
#[pyo3(signature = (text, conclusion_pattern="इति.+\\n?.+(ऽध्यायः|पटलः)"))]
fn meta_iti_naama_title_extractor(text: &str, conclusion_pattern: &str) -> PyResult<Option<String>> {
  conv(md_curation::library::metadata_helper::iti_naama_title_extractor(text, conclusion_pattern))
}

#[pyfunction]
#[pyo3(signature = (text, conclusion_pattern="इति.+ऽध्यायः"))]
fn meta_iti_saptamii_title_extractor(text: &str, conclusion_pattern: &str) -> PyResult<Option<String>> {
  conv(md_curation::library::metadata_helper::iti_saptamii_title_extractor(text, conclusion_pattern))
}

#[pyfunction]
fn meta_standardize_metadata(py: Python<'_>, metadata: &Bound<'_, PyDict>) -> PyResult<Py<PyAny>> {
  let meta = py_dict_to_metadata(metadata)?;
  let out = conv(md_curation::library::metadata_helper::standardize_metadata(&meta))?;
  metadata_to_py_dict(py, &out)
}

#[pyfunction]
#[pyo3(signature = (text, num_words=2, target_title_length=50, title_id=None, depunctuate=true, script="devanagari"))]
fn meta_title_from_text(
  text: &str,
  num_words: usize,
  target_title_length: Option<usize>,
  title_id: Option<&str>,
  depunctuate: bool,
  script: Option<&str>,
) -> PyResult<Option<String>> {
  conv(md_curation::library::metadata_helper::title_from_text(
    text,
    num_words,
    target_title_length,
    title_id,
    depunctuate,
    script,
  ))
}

// ---------- library.arrangement bindings ----------

#[pyfunction]
fn arr_get_parent_md(md_file: &Bound<'_, PyAny>) -> PyResult<Option<MdFile>> {
  let mf = md_file.cast::<MdFile>()?;
  let guard = mf.borrow();
  Ok(md_curation::library::arrangement::get_parent_md(&guard.inner).map(to_py_mdfile))
}

#[pyfunction]
#[pyo3(signature = (dir_path, dry_run=false))]
fn arr_defolderify_single_md_dirs(dir_path: &str, dry_run: bool) -> PyResult<()> {
  conv(md_curation::library::arrangement::defolderify_single_md_dirs(dir_path, dry_run))
}

#[pyfunction]
fn arr_get_index_to_md(py: Python<'_>, dir_path: &str) -> PyResult<Py<PyAny>> {
  let map = conv(md_curation::library::arrangement::get_index_to_md(dir_path))?;
  let dict = PyDict::new(py);
  for (k, v) in map {
    dict.set_item(k, to_py_mdfile(v))?;
  }
  Ok(dict.into_py_any(py).expect("into_py_any"))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (dir_path, substitute_content_offset, start_index=None, end_index=None, index_position=0, replacer=None))]
fn arr_shift_contents(
  py: Python<'_>,
  dir_path: &str,
  substitute_content_offset: i64,
  start_index: Option<i64>,
  end_index: Option<i64>,
  index_position: usize,
  replacer: Option<Py<PyAny>>,
) -> PyResult<()> {
  let default_replacer = |mf: &mut md_curation::file::MdFile, content: &str| -> md_curation::Result<()> {
    mf.replace_content_metadata(Some(content), None, false, false)
  };
  let py_replacer: Option<Box<dyn Fn(&mut md_curation::file::MdFile, &str) -> md_curation::Result<()>>> =
    replacer.as_ref().map(|o| {
      let o = o.clone_ref(py);
      Box::new(move |mf: &mut md_curation::file::MdFile, content: &str| -> md_curation::Result<()> {
        Python::attach(|py| {
          let py_mf = to_py_mdfile(mf.clone()).into_pyobject(py).map_err(|e| md_curation::error::MdError::msg(e.to_string()))?;
          o.call1(py, (py_mf, content)).map(|_| ()).map_err(|e| md_curation::error::MdError::msg(e.to_string()))
        })
      }) as Box<dyn Fn(&mut md_curation::file::MdFile, &str) -> md_curation::Result<()>>
    });
  match &py_replacer {
    Some(r) => conv(md_curation::library::arrangement::shift_contents(
      dir_path,
      substitute_content_offset,
      start_index,
      end_index,
      index_position,
      r,
    )),
    None => conv(md_curation::library::arrangement::shift_contents(
      dir_path,
      substitute_content_offset,
      start_index,
      end_index,
      index_position,
      &default_replacer,
    )),
  }
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (dir_path, substitute_content_offset, detail_title, start_index=None, end_index=None, index_position=0, dry_run=false))]
fn arr_shift_details(
  dir_path: &str,
  substitute_content_offset: i64,
  detail_title: &str,
  start_index: Option<i64>,
  end_index: Option<i64>,
  index_position: usize,
  dry_run: bool,
) -> PyResult<()> {
  conv(md_curation::library::arrangement::shift_details(
    dir_path,
    substitute_content_offset,
    detail_title,
    start_index,
    end_index,
    index_position,
    dry_run,
  ))
}

#[pyfunction]
#[pyo3(signature = (dir_path, new_index_offset, start_index=1, end_index=9999, index_position=0, dry_run=false))]
fn arr_shift_indices(
  dir_path: &str,
  new_index_offset: i64,
  start_index: i64,
  end_index: i64,
  index_position: usize,
  dry_run: bool,
) -> PyResult<()> {
  conv(md_curation::library::arrangement::shift_indices(
    dir_path,
    new_index_offset,
    start_index,
    end_index,
    index_position,
    dry_run,
  ))
}

#[pyfunction]
#[pyo3(signature = (dir_path, indices, index_position=0))]
fn arr_remove_file_by_index(dir_path: &str, indices: Vec<i64>, index_position: usize) -> PyResult<()> {
  conv(md_curation::library::arrangement::remove_file_by_index(dir_path, &indices, index_position))
}

#[pyfunction]
#[pyo3(signature = (sub_path, basename_id_pattern="(.+?)(?=[_\\.]|$)"))]
fn arr_get_sub_path_id(sub_path: &str, basename_id_pattern: &str) -> PyResult<Option<String>> {
  conv(md_curation::library::arrangement::get_sub_path_id_with_pattern(sub_path, basename_id_pattern))
}

#[pyfunction]
#[pyo3(signature = (ref_dir, sub_path_id_maker=None))]
fn arr_get_sub_path_to_reference_map(
  py: Python<'_>,
  ref_dir: &str,
  sub_path_id_maker: Option<Py<PyAny>>,
) -> PyResult<Py<PyAny>> {
  let maker_box: Option<Box<dyn Fn(&str) -> Option<String>>> = sub_path_id_maker.as_ref().map(|o| {
    let o = o.clone_ref(py);
    Box::new(move |p: &str| -> Option<String> {
      Python::attach(|py| {
        let r = o.call1(py, (p,)).ok()?;
        if r.is_none(py) { None } else { r.extract::<String>(py).ok() }
      })
    }) as Box<dyn Fn(&str) -> Option<String>>
  });
  let map = conv(md_curation::library::arrangement::get_sub_path_to_reference_map(ref_dir, maker_box.as_deref()))?;
  let dict = PyDict::new(py);
  for (k, v) in map {
    dict.set_item(k, to_py_mdfile(v))?;
  }
  Ok(dict.into_py_any(py).expect("into_py_any"))
}

#[pyfunction]
fn arr_get_md_level(md_path: &str, base_dir: Option<&str>) -> PyResult<usize> {
  conv(md_curation::library::arrangement::get_md_level(md_path, base_dir))
}

#[pyfunction]
#[pyo3(signature = (files, location_computer, dry_run=false))]
fn arr_migrate(py: Python<'_>, files: Vec<String>, location_computer: &Bound<'_, PyAny>, dry_run: bool) -> PyResult<()> {
  let computer = |path: &str| -> Option<String> {
    Python::attach(|py| {
      let r = location_computer.call1((path,)).ok()?;
      if r.is_none() {
        None
      } else {
        r.extract::<String>().ok()
      }
    })
  };
  let _ = py;
  conv(md_curation::library::arrangement::migrate(&files, &computer, dry_run))
}

#[pyfunction]
#[pyo3(signature = (dest_dir, source_dir, start_index=None, end_index=None, dry_run=false))]
fn arr_make_include_files(
  dest_dir: &str,
  source_dir: &str,
  start_index: Option<i64>,
  end_index: Option<i64>,
  dry_run: bool,
) -> PyResult<()> {
  conv(md_curation::library::arrangement::make_include_files(dest_dir, source_dir, start_index, end_index, dry_run))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (dir_path, frontmatter_type="toml", transliteration_target="devanagari", overwrite=false, dry_run=false))]
fn arr_fix_index_files(
  dir_path: &str,
  frontmatter_type: Option<&str>,
  transliteration_target: Option<&str>,
  overwrite: bool,
  dry_run: bool,
) -> PyResult<()> {
  let fm = match frontmatter_type {
    None => md_curation::file::FrontmatterType::Toml,
    Some(f) => md_curation::file::FrontmatterType::from_str(f).ok_or_else(|| {
      PyValueError::new_err(format!("frontmatter_type must be 'yaml' or 'toml' (got {f:?})"))
    })?,
  };
  conv(md_curation::library::arrangement::fix_index_files(
    dir_path,
    fm,
    transliteration_target,
    overwrite,
    dry_run,
  ))
}

#[pyfunction]
#[pyo3(signature = (files, location_computer, new_url_computer, dry_run=false))]
fn arr_migrate_and_include(
  files: Vec<String>,
  location_computer: &Bound<'_, PyAny>,
  new_url_computer: &Bound<'_, PyAny>,
  dry_run: bool,
) -> PyResult<()> {
  let computer = |path: &str| -> Option<String> {
    Python::attach(|_py| {
      let r = location_computer.call1((path,)).ok()?;
      if r.is_none() {
        None
      } else {
        r.extract::<String>().ok()
      }
    })
  };
  let url_computer = |path: &str| -> String {
    Python::attach(|_py| {
      new_url_computer
        .call1((path,))
        .and_then(|r| r.extract::<String>())
        .unwrap_or_default()
    })
  };
  conv(md_curation::library::arrangement::migrate_and_include(&files, &computer, &url_computer, dry_run))
}

#[pyfunction]
#[pyo3(signature = (dir_path, digit_from_last=1, iterations=20))]
fn arr_fix_mistaken_nines(dir_path: &str, digit_from_last: usize, iterations: usize) -> PyResult<()> {
  conv(md_curation::library::arrangement::fix_mistaken_nines(dir_path, digit_from_last, iterations))
}

#[pyfunction]
#[pyo3(signature = (dir_path, id_pattern=".+_(\\d+)\\.", fix_sequence="No"))]
fn arr_highlight_out_of_order_files(dir_path: &str, id_pattern: &str, fix_sequence: &str) -> PyResult<Vec<String>> {
  conv(md_curation::library::arrangement::highlight_out_of_order_files(dir_path, id_pattern, fix_sequence))
}

#[pyfunction]
fn arr_stage_md_files(source_dir: &str, tmp_path: &str) -> PyResult<()> {
  conv(md_curation::library::arrangement::stage_md_files(source_dir, std::path::Path::new(tmp_path)))
}

#[pyfunction]
fn arr_natural_sort_key(s: &str) -> (String, String) {
  md_curation::library::arrangement::natural_sort_key(s)
}

#[pyfunction]
#[pyo3(signature = (ref_map, dest_path=".", dry_run=true, ref_map_mode=None))]
fn arr_rename_subfolders(
  ref_map: &Bound<'_, PyAny>,
  dest_path: &str,
  dry_run: bool,
  ref_map_mode: Option<&str>,
) -> PyResult<()> {
  let core_ref_map = if let Ok(s) = ref_map.extract::<String>() {
    md_curation::library::arrangement::RefMap::Path(s)
  } else if let Ok(d) = ref_map.cast::<PyDict>() {
    let mut m = indexmap::IndexMap::new();
    for (k, v) in d.iter() {
      let ks: String = k.extract().unwrap_or_default();
      let vs: String = v.extract().unwrap_or_default();
      m.insert(ks, vs);
    }
    md_curation::library::arrangement::RefMap::Map(m)
  } else {
    return Err(PyTypeError::new_err("ref_map must be a path str or dict"));
  };
  conv(md_curation::library::arrangement::rename_subfolders(&core_ref_map, dest_path, dry_run, ref_map_mode))
}

// ---------- library.combination bindings ----------

#[pyfunction]
#[pyo3(signature = (md_file, source_fnames, title_format="## %s\\n", dry_run=false))]
fn comb_combine_select_files_in_dir(
  md_file: &Bound<'_, PyAny>,
  source_fnames: &Bound<'_, PyAny>,
  title_format: &str,
  dry_run: bool,
) -> PyResult<()> {
  let spec = if let Ok(list) = source_fnames.extract::<Vec<String>>() {
    md_curation::library::combination::SourceFnames::List(list)
  } else if let Ok(s) = source_fnames.extract::<String>() {
    md_curation::library::combination::SourceFnames::Pattern(s)
  } else {
    return Err(PyTypeError::new_err("source_fnames must be a list or pattern str"));
  };
  let mf = md_file.cast::<MdFile>()?;
  let mut guard = mf.borrow_mut();
  conv(md_curation::library::combination::combine_select_files_in_dir(
    &mut guard.inner,
    &spec,
    title_format,
    dry_run,
  ))
}

#[pyfunction]
#[pyo3(signature = (dir_path, pattern="(?P<name>.+?)[-_]*part[-_]*(?P<part_id>\\d+).md", dry_run=false))]
fn comb_combine_parts(dir_path: &str, pattern: &str, dry_run: bool) -> PyResult<()> {
  conv(md_curation::library::combination::combine_parts(dir_path, pattern, dry_run))
}

#[pyfunction]
#[pyo3(signature = (md_file, title_format="## %s\\n", dry_run=false))]
fn comb_combine_files_in_dir(md_file: &Bound<'_, PyAny>, title_format: &str, dry_run: bool) -> PyResult<()> {
  if let Ok(mf) = md_file.cast::<MdFile>() {
    let mut guard = mf.borrow_mut();
    return conv(md_curation::library::combination::combine_files_in_dir(
      &mut guard.inner,
      title_format,
      dry_run,
    ));
  }
  let path = path_to_string(md_file);
  let path = if path.ends_with(".md") {
    path
  } else {
    format!("{path}/_index.md")
  };
  let mut inner = md_curation::file::MdFile::new(path, None);
  conv(md_curation::library::combination::combine_files_in_dir(&mut inner, title_format, dry_run))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (source_paths_or_content, dest_path, source_path_to_title=None, mode="overwrite", default_script="devanagari", dravidian_titles=false, dry_run=false))]
fn comb_combine_to_details(
  source_paths_or_content: Vec<String>,
  dest_path: &str,
  source_path_to_title: Option<std::collections::HashMap<String, String>>,
  mode: &str,
  default_script: &str,
  dravidian_titles: bool,
  dry_run: bool,
) -> PyResult<()> {
  conv(md_curation::library::combination::combine_to_details(
    &source_paths_or_content,
    dest_path,
    source_path_to_title.as_ref(),
    mode,
    default_script,
    dravidian_titles,
    dry_run,
  ))
}

#[pyfunction]
#[pyo3(signature = (source_dir, omit_pattern=None, overwrite=true, dry_run=false))]
fn comb_make_full_text_md(source_dir: &str, omit_pattern: Option<&str>, overwrite: bool, dry_run: bool) -> PyResult<Option<String>> {
  conv(md_curation::library::combination::make_full_text_md(source_dir, omit_pattern, overwrite, dry_run))
}

// ---------- library.content_helper bindings ----------

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (src_dir, dest_dir, detail_title=None, dest_content_condition=None, create_missing_files=true, dry_run=false))]
fn content_copy_contents(
  py: Python<'_>,
  src_dir: &str,
  dest_dir: &str,
  detail_title: Option<&str>,
  dest_content_condition: Option<Py<PyAny>>,
  create_missing_files: bool,
  dry_run: bool,
) -> PyResult<()> {
  let cond_box: Option<Box<dyn Fn(&str) -> bool>> = dest_content_condition.as_ref().map(|o| {
    let o = o.clone_ref(py);
    Box::new(move |text: &str| -> bool {
      Python::attach(|py| {
        o.call1(py, (text,))
          .and_then(|r| r.extract::<bool>(py))
          .unwrap_or(false)
      })
    }) as Box<dyn Fn(&str) -> bool>
  });
  conv(md_curation::library::content_helper::copy_contents(
    src_dir,
    dest_dir,
    detail_title,
    cond_box.as_deref(),
    create_missing_files,
    dry_run,
  ))
}

// ---------- commentary.helper bindings ----------

#[pyclass(subclass)]
#[derive(Clone)]
struct PrastutiItemPy {
  inner: md_curation::content_processor::commentary::helper::PrastutiItem,
}

#[pymethods]
impl PrastutiItemPy {
  #[allow(clippy::too_many_arguments)]
  #[new]
  #[pyo3(signature = (kind, start, end, title, url="", body="", inline_idx=None, top_idx=0))]
  fn new(kind: String, start: usize, end: usize, title: String, url: &str, body: &str, inline_idx: Option<usize>, top_idx: usize) -> Self {
    Self {
      inner: md_curation::content_processor::commentary::helper::PrastutiItem {
        kind,
        start,
        end,
        title,
        url: url.to_string(),
        body: body.to_string(),
        inline_idx,
        top_idx,
      },
    }
  }
  #[getter]
  fn kind(&self) -> String { self.inner.kind.clone() }
  #[getter]
  fn start(&self) -> usize { self.inner.start }
  #[getter]
  fn end(&self) -> usize { self.inner.end }
  #[getter]
  fn title(&self) -> String { self.inner.title.clone() }
  #[getter]
  fn url(&self) -> String { self.inner.url.clone() }
  #[getter]
  fn body(&self) -> String { self.inner.body.clone() }
  #[getter]
  fn inline_idx(&self) -> Option<usize> { self.inner.inline_idx }
  #[getter]
  fn top_idx(&self) -> usize { self.inner.top_idx }
  fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
    if let Ok(o) = other.extract::<PyRef<'_, PrastutiItemPy>>() { o.inner == self.inner } else { false }
  }
  fn __repr__(&self) -> String {
    format!(
      "PrastutiItem(kind={}, start={}, end={}, title={}, url={}, body={}, inline_idx={}, top_idx={})",
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.kind),
      self.inner.start,
      self.inner.end,
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.title),
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.url),
      md_curation::content_processor::section_helper::py_repr_str(&self.inner.body),
      match self.inner.inline_idx { Some(i) => i.to_string(), None => "None".into() },
      self.inner.top_idx
    )
  }
}

fn to_py_prastuti(it: &md_curation::content_processor::commentary::helper::PrastutiItem) -> PrastutiItemPy {
  PrastutiItemPy { inner: it.clone() }
}

#[pyfunction]
fn ch_separate_parts(content: &str, exclusion_pattern: &str, inclusion_pattern: &str, replacement: &str) -> PyResult<String> {
  conv(md_curation::content_processor::commentary::helper::separate_parts(content, exclusion_pattern, inclusion_pattern, replacement))
}

#[pyfunction]
#[pyo3(signature = (content, id_pattern, source_script="devanagari", dest_script="iast"))]
fn ch_transliterate_init_ids(content: &str, id_pattern: &str, source_script: &str, dest_script: &str) -> PyResult<String> {
  conv(md_curation::content_processor::commentary::helper::transliterate_init_ids(content, id_pattern, source_script, dest_script))
}

#[pyfunction]
#[pyo3(signature = (content, wrapper_names=None, skip_js_includes=true))]
fn ch_merge_adjacent_detail_wrappers(content: &str, wrapper_names: Option<Vec<String>>, skip_js_includes: bool) -> PyResult<String> {
  let names_owned: Vec<String> = wrapper_names.unwrap_or_else(|| vec!["सर्वाष् टीकाः".to_string()]);
  let name_refs: Vec<&str> = names_owned.iter().map(|s| s.as_str()).collect();
  conv(md_curation::content_processor::commentary::helper::merge_adjacent_detail_wrappers(content, &name_refs, skip_js_includes))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (content, block_name="सर्वाष् टीकाः", exclude=None, avatarika_block_name=None, avatarika_patterns=None, leading_compatible_patterns=None, skip_js_includes=true, exclude_open_patterns=None, vp_pattern="विश्वास-प्रस्तुति", merge_adjacent_wrappers=false))]
fn ch_wrap_commentaries_in_details(
  content: &str,
  block_name: &str,
  exclude: Option<Vec<String>>,
  avatarika_block_name: Option<String>,
  avatarika_patterns: Option<Vec<String>>,
  leading_compatible_patterns: Option<Vec<String>>,
  skip_js_includes: bool,
  exclude_open_patterns: Option<Vec<String>>,
  vp_pattern: &str,
  merge_adjacent_wrappers: bool,
) -> PyResult<String> {
  let opts = md_curation::content_processor::commentary::helper::WrapOptions {
    block_name: block_name.to_string(),
    exclude: exclude.unwrap_or_else(|| vec!["विश्वास-प्रस्तुतिः".to_string()]),
    avatarika_block_name,
    avatarika_patterns: avatarika_patterns.unwrap_or_else(|| {
      md_curation::content_processor::commentary::helper::DEFAULT_AVATARIKA_PATTERNS
        .iter()
        .map(|s| s.to_string())
        .collect()
    }),
    leading_compatible_patterns: leading_compatible_patterns.unwrap_or_else(|| {
      md_curation::content_processor::commentary::helper::DEFAULT_LEADING_COMPATIBLE_PATTERNS
        .iter()
        .map(|s| s.to_string())
        .collect()
    }),
    skip_js_includes,
    exclude_open_patterns: exclude_open_patterns.unwrap_or_default(),
    vp_pattern: vp_pattern.to_string(),
    merge_adjacent_wrappers,
  };
  conv(md_curation::content_processor::commentary::helper::wrap_commentaries_in_details(content, &opts))
}

#[pyfunction]
fn ch_wrap_vedic_details(content: &str) -> PyResult<String> {
  conv(md_curation::content_processor::commentary::helper::wrap_vedic_details(content))
}

#[pyfunction]
#[pyo3(signature = (content, title="द्राविडी", title_pattern=None, separator="\\n\\n"))]
fn ch_collapse_details_to_end(content: &str, title: &str, title_pattern: Option<&str>, separator: &str) -> PyResult<String> {
  conv(md_curation::content_processor::commentary::helper::collapse_details_to_end(content, title, title_pattern, separator))
}

#[pyfunction]
#[pyo3(signature = (body, num_words=2, target_title_length=15, strip_svaras=false))]
fn ch_extract_prastuti_incipit(body: &str, num_words: usize, target_title_length: usize, strip_svaras: bool) -> PyResult<String> {
  conv(md_curation::content_processor::commentary::helper::extract_prastuti_incipit(body, num_words, target_title_length, strip_svaras))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (content, base_title="विश्वास-प्रस्तुतिः", num_words=2, target_title_length=15, include_incipit=true, replace_existing=false, sequential_ids=false, strip_svaras=false, preserve_paren_pattern=None))]
fn ch_add_verse_ids_to_prastuti(
  content: &str,
  base_title: &str,
  num_words: usize,
  target_title_length: usize,
  include_incipit: bool,
  replace_existing: bool,
  sequential_ids: bool,
  strip_svaras: bool,
  preserve_paren_pattern: Option<&str>,
) -> PyResult<String> {
  conv(md_curation::content_processor::commentary::helper::add_verse_ids_to_prastuti(
    content,
    base_title,
    num_words,
    target_title_length,
    include_incipit,
    replace_existing,
    sequential_ids,
    strip_svaras,
    preserve_paren_pattern,
  ))
}

#[pyfunction]
#[pyo3(signature = (content, base_title="विश्वास-प्रस्तुतिः", include_url_substrings=None))]
fn ch_iter_prastuti_sequence(
  content: &str,
  base_title: &str,
  include_url_substrings: Option<Vec<String>>,
) -> PyResult<Vec<PrastutiItemPy>> {
  let subs_owned: Vec<String> = include_url_substrings.unwrap_or_else(|| {
    vec!["vishvAsa-prastutiH/".to_string(), "sarva-prastutiH/".to_string()]
  });
  let sub_refs: Vec<&str> = subs_owned.iter().map(|s| s.as_str()).collect();
  conv(md_curation::content_processor::commentary::helper::iter_prastuti_sequence(content, base_title, &sub_refs))
    .map(|items| items.iter().map(to_py_prastuti).collect())
}

#[pyfunction]
#[pyo3(signature = (content, start_inline_idx, end_inline_idx, base_title="विश्वास-प्रस्तुतिः", include_url_substrings=None))]
fn ch_find_interleaved_includes_in_vp_span(
  content: &str,
  start_inline_idx: i64,
  end_inline_idx: i64,
  base_title: &str,
  include_url_substrings: Option<Vec<String>>,
) -> PyResult<Vec<PrastutiItemPy>> {
  let subs_owned: Vec<String> = include_url_substrings.unwrap_or_else(|| {
    vec!["vishvAsa-prastutiH/".to_string(), "sarva-prastutiH/".to_string()]
  });
  let sub_refs: Vec<&str> = subs_owned.iter().map(|s| s.as_str()).collect();
  conv(md_curation::content_processor::commentary::helper::find_interleaved_includes_in_vp_span(content, start_inline_idx, end_inline_idx, base_title, &sub_refs))
    .map(|items| items.iter().map(to_py_prastuti).collect())
}

#[pyfunction]
#[pyo3(signature = (content, start_inline_idx, end_inline_idx, base_title="विश्वास-प्रस्तुतिः", include_url_substrings=None))]
fn ch_split_vp_span_by_ext_includes(
  content: &str,
  start_inline_idx: i64,
  end_inline_idx: i64,
  base_title: &str,
  include_url_substrings: Option<Vec<String>>,
) -> PyResult<Vec<(String, Py<PyAny>)>> {
  let subs_owned: Vec<String> = include_url_substrings.unwrap_or_else(|| {
    vec!["vishvAsa-prastutiH/".to_string(), "sarva-prastutiH/".to_string()]
  });
  let sub_refs: Vec<&str> = subs_owned.iter().map(|s| s.as_str()).collect();
  let segments = conv(md_curation::content_processor::commentary::helper::split_vp_span_by_ext_includes(content, start_inline_idx, end_inline_idx, base_title, &sub_refs))?;
  let mut out: Vec<(String, Py<PyAny>)> = Vec::new();
  for seg in &segments {
    match seg {
      md_curation::content_processor::commentary::helper::VpSegment::InlineRun(s, e) => {
        let tup = Python::attach(|py| {
          let t = pyo3::types::PyTuple::new(py, [s.into_py_any(py).expect("into_py_any"), e.into_py_any(py).expect("into_py_any")]).expect("tuple");
          t.into_py_any(py).expect("into_py_any")
        });
        out.push(("INLINE_RUN".to_string(), tup));
      }
      md_curation::content_processor::commentary::helper::VpSegment::Ext(item) => {
        let obj = Python::attach(|py| to_py_prastuti(item).into_pyobject(py).expect("item py").into_py_any(py).expect("into_py_any"));
        out.push(("EXT_VP".to_string(), obj));
      }
    }
  }
  Ok(out)
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (dest_dir, source_file, dest_id_maker=None, dest_pattern=None, dest_title_pattern="मूलम्", source_pattern="(?<=\\n|^)([\\d०-९೦-९]+).+\\n", overwrite_pattern=None, overwrite_mode=None, dry_run=false, source_title_id_pattern=None, dest_body_pattern="॥ *[०-९]+ *॥"))]
fn ch_move_detail_to_matching_file(
  py: Python<'_>,
  dest_dir: &str,
  source_file: &str,
  dest_id_maker: Option<Py<PyAny>>,
  dest_pattern: Option<&str>,
  dest_title_pattern: &str,
  source_pattern: &str,
  overwrite_pattern: Option<&str>,
  overwrite_mode: Option<&str>,
  dry_run: bool,
  source_title_id_pattern: Option<&str>,
  dest_body_pattern: Option<&str>,
) -> PyResult<()> {
  let maker_box: Option<Box<dyn Fn(&md_curation::file::MdFile) -> Option<String>>> = dest_id_maker.as_ref().map(|o| {
    let o = o.clone_ref(py);
    Box::new(move |mf: &md_curation::file::MdFile| -> Option<String> {
      Python::attach(|py| {
        let py_mf = to_py_mdfile(mf.clone()).into_pyobject(py).ok()?;
        let r = o.call1(py, (py_mf,)).ok()?;
        if r.is_none(py) { None } else { r.extract::<String>(py).ok() }
      })
    }) as Box<dyn Fn(&md_curation::file::MdFile) -> Option<String>>
  });
  conv(md_curation::content_processor::commentary::helper::move_detail_to_matching_file(
    dest_dir,
    source_file,
    maker_box.as_deref(),
    dest_pattern,
    dest_title_pattern,
    source_pattern,
    overwrite_pattern,
    overwrite_mode,
    dry_run,
    source_title_id_pattern,
    dest_body_pattern,
  ))
}

#[pyfunction]
#[pyo3(signature = (md_text, summary_title, body_text, anchor_title="मूलम्", fallback_position="start"))]
fn ch_upsert_detail_before_anchor(
  md_text: &str,
  summary_title: &str,
  body_text: &str,
  anchor_title: &str,
  fallback_position: &str,
) -> PyResult<String> {
  conv(md_curation::content_processor::commentary::helper::upsert_detail_before_anchor(md_text, summary_title, body_text, anchor_title, fallback_position))
}

#[pyfunction]
#[pyo3(signature = (body_text, titles_before=None, anchor_title="मूलम्", cluster_boundary_prefix="विश्वास-प्रस्तुतिः", wrapper_title="सर्वाष् टीकाः"))]
fn ch_reorder_cluster_details_before_anchor(
  body_text: &str,
  titles_before: Option<Vec<String>>,
  anchor_title: &str,
  cluster_boundary_prefix: &str,
  wrapper_title: &str,
) -> PyResult<String> {
  let titles_owned: Vec<String> = titles_before.unwrap_or_else(|| vec!["English".to_string()]);
  let title_refs: Vec<&str> = titles_owned.iter().map(|s| s.as_str()).collect();
  conv(md_curation::content_processor::commentary::helper::reorder_cluster_details_before_anchor(body_text, &title_refs, anchor_title, cluster_boundary_prefix, wrapper_title))
}

// ---------- commentary.recension_aligner bindings ----------

#[pyfunction]
fn recension_transliterate_preserving_urls(text: &str, from_scheme: &str, to_scheme: &str) -> PyResult<String> {
  conv(md_curation::content_processor::commentary::recension_aligner::transliterate_preserving_urls(text, from_scheme, to_scheme))
}

#[pyfunction]
#[pyo3(signature = (
  src_dir,
  target_dir,
  parva_num=1,
  summary_title="BM Ramesh",
  saara_source_title="ಸಾರ",
  saara_dest_title="BM Ramesh - सारः",
  samapti_source_title="ಸಮಾಪ್ತಿ",
  samapti_dest_title="BM Ramesh (समाप्तिः)",
  skip_source_titles=None,
  fn_prefix_base="bmr",
  source_script="kannada",
  dest_script="devanagari",
  dry_run=false,
))]
#[allow(clippy::too_many_arguments)]
fn recension_merge_bilingual_quote_parva(
  py: Python<'_>,
  src_dir: &str,
  target_dir: &str,
  parva_num: usize,
  summary_title: &str,
  saara_source_title: &str,
  saara_dest_title: &str,
  samapti_source_title: &str,
  samapti_dest_title: &str,
  skip_source_titles: Option<Vec<String>>,
  fn_prefix_base: &str,
  source_script: &str,
  dest_script: &str,
  dry_run: bool,
) -> PyResult<Py<PyDict>> {
  let cfg = md_curation::content_processor::commentary::recension_aligner::BilingualQuoteMergeConfig {
    summary_title: summary_title.to_string(),
    saara_source_title: saara_source_title.to_string(),
    saara_dest_title: saara_dest_title.to_string(),
    samapti_source_title: samapti_source_title.to_string(),
    samapti_dest_title: samapti_dest_title.to_string(),
    skip_source_titles: skip_source_titles.unwrap_or_else(|| vec!["ಪ್ರವೇಶ".to_string()]),
    fn_prefix_base: fn_prefix_base.to_string(),
    source_script: source_script.to_string(),
    dest_script: dest_script.to_string(),
    dry_run,
  };
  let st = conv(md_curation::content_processor::commentary::recension_aligner::merge_bilingual_quote_parva(
    std::path::Path::new(src_dir),
    std::path::Path::new(target_dir),
    parva_num,
    &cfg,
  ))?;
  let d = PyDict::new(py);
  d.set_item("src_chapters", st.src_chapters)?;
  d.set_item("tgt_files", st.tgt_files)?;
  d.set_item("src_units", st.src_units)?;
  d.set_item("matched_units", st.matched_units)?;
  d.set_item("skipped_units", st.skipped_units)?;
  d.set_item("files_updated", st.files_updated)?;
  Ok(d.unbind())
}

#[pyfunction]
#[pyo3(signature = (
  src_root,
  target_root,
  summary_title="BM Ramesh",
  saara_source_title="ಸಾರ",
  saara_dest_title="BM Ramesh - सारः",
  samapti_source_title="ಸಮಾಪ್ತಿ",
  samapti_dest_title="BM Ramesh (समाप्तिः)",
  skip_source_titles=None,
  fn_prefix_base="bmr",
  source_script="kannada",
  dest_script="devanagari",
  dry_run=false,
))]
#[allow(clippy::too_many_arguments)]
fn recension_merge_bilingual_quote_tree(
  py: Python<'_>,
  src_root: &str,
  target_root: &str,
  summary_title: &str,
  saara_source_title: &str,
  saara_dest_title: &str,
  samapti_source_title: &str,
  samapti_dest_title: &str,
  skip_source_titles: Option<Vec<String>>,
  fn_prefix_base: &str,
  source_script: &str,
  dest_script: &str,
  dry_run: bool,
) -> PyResult<Py<PyDict>> {
  let cfg = md_curation::content_processor::commentary::recension_aligner::BilingualQuoteMergeConfig {
    summary_title: summary_title.to_string(),
    saara_source_title: saara_source_title.to_string(),
    saara_dest_title: saara_dest_title.to_string(),
    samapti_source_title: samapti_source_title.to_string(),
    samapti_dest_title: samapti_dest_title.to_string(),
    skip_source_titles: skip_source_titles.unwrap_or_else(|| vec!["ಪ್ರವೇಶ".to_string()]),
    fn_prefix_base: fn_prefix_base.to_string(),
    source_script: source_script.to_string(),
    dest_script: dest_script.to_string(),
    dry_run,
  };
  let st = conv(md_curation::content_processor::commentary::recension_aligner::merge_bilingual_quote_tree(
    std::path::Path::new(src_root),
    std::path::Path::new(target_root),
    &cfg,
  ))?;
  let d = PyDict::new(py);
  d.set_item("src_chapters", st.src_chapters)?;
  d.set_item("tgt_files", st.tgt_files)?;
  d.set_item("src_units", st.src_units)?;
  d.set_item("matched_units", st.matched_units)?;
  d.set_item("skipped_units", st.skipped_units)?;
  d.set_item("files_updated", st.files_updated)?;
  Ok(d.unbind())
}

#[pyfunction]
#[pyo3(signature = (
  sarva_dir,
  comm_dir,
  mula_alt_title="मूलम् (नील-कण्ठ-पाठः)",
  extra_vp_title="विश्वास-प्रस्तुतिः - अधिकः पाठः (नील-कण्ठ-पाठः)",
  comm_title="नील-कण्ठ–चतुर्-धरः",
  wrapper_title="सर्वाष् टीकाः",
  dry_run=false,
))]
#[allow(clippy::too_many_arguments)]
fn recension_merge_mula_commentary_dir(
  py: Python<'_>,
  sarva_dir: &str,
  comm_dir: &str,
  mula_alt_title: &str,
  extra_vp_title: &str,
  comm_title: &str,
  wrapper_title: &str,
  dry_run: bool,
) -> PyResult<Py<PyDict>> {
  let cfg = md_curation::content_processor::commentary::recension_aligner::MulaCommentaryMergeConfig {
    mula_alt_title: mula_alt_title.to_string(),
    extra_vp_title: extra_vp_title.to_string(),
    comm_title: comm_title.to_string(),
    wrapper_title: wrapper_title.to_string(),
    dry_run,
  };
  let st = conv(md_curation::content_processor::commentary::recension_aligner::merge_mula_commentary_dir(
    std::path::Path::new(sarva_dir),
    std::path::Path::new(comm_dir),
    &cfg,
  ))?;
  let d = PyDict::new(py);
  d.set_item("files_processed", st.files_processed)?;
  d.set_item("comm_units", st.comm_units)?;
  d.set_item("comm_matched", st.comm_matched)?;
  d.set_item("mula_diffs", st.mula_diffs)?;
  d.set_item("extra_clusters", st.extra_clusters)?;
  Ok(d.unbind())
}

// ---------- commentary.printed_edition_aligner bindings ----------

#[pyfunction]
#[pyo3(signature = (
  raw,
  mula_stream,
  cursor=0,
  mula_window_back=550,
  mula_window_fwd=2600,
  pure_mula_threshold=0.45,
  fused_prefix_threshold=0.48,
))]
#[allow(clippy::too_many_arguments)]
fn printed_split_fused_mula_tika_line(
  py: Python<'_>,
  raw: &str,
  mula_stream: &str,
  cursor: usize,
  mula_window_back: usize,
  mula_window_fwd: usize,
  pure_mula_threshold: f64,
  fused_prefix_threshold: f64,
) -> PyResult<Py<PyDict>> {
  let cfg = md_curation::content_processor::commentary::printed_edition_aligner::PrintedEditionConfig {
    mula_window_back,
    mula_window_fwd,
    pure_mula_threshold,
    fused_prefix_threshold,
    ..Default::default()
  };
  let res = md_curation::content_processor::commentary::printed_edition_aligner::split_fused_mula_tika_line(
    raw,
    mula_stream,
    cursor,
    &cfg,
  );
  let d = PyDict::new(py);
  d.set_item("kind", res.kind.as_str())?;
  d.set_item("mula_part", res.mula_part)?;
  d.set_item("tika_part", res.tika_part)?;
  d.set_item("new_cursor", res.new_cursor)?;
  Ok(d.unbind())
}

#[pyfunction]
fn printed_extract_pratika_signals(py: Python<'_>, seg_text: &str) -> PyResult<Py<PyDict>> {
  let sig = md_curation::content_processor::commentary::printed_edition_aligner::extract_sanskrit_pratika_signals(seg_text);
  let d = PyDict::new(py);
  d.set_item("leadin_pratika_groups", sig.leadin_pratika_groups)?;
  d.set_item("opening_pratika_groups", sig.opening_pratika_groups)?;
  Ok(d.unbind())
}

#[pyfunction]
fn printed_split_quote_safe_danda_segments(text: &str) -> Vec<String> {
  md_curation::content_processor::commentary::printed_edition_aligner::split_quote_safe_danda_segments(text)
}

#[pyfunction]
#[pyo3(signature = (page_lines, extra_footnote_pattern=None))]
fn printed_separate_page_footnotes(
  page_lines: Vec<(usize, String)>,
  extra_footnote_pattern: Option<&str>,
) -> PyResult<(Vec<(usize, String)>, Vec<(usize, String)>)> {
  let extra_re = match extra_footnote_pattern {
    Some(pat) if !pat.is_empty() => Some(
      regex::Regex::new(pat).map_err(|e| PyValueError::new_err(format!("invalid extra_footnote_pattern: {e}")))?,
    ),
    _ => None,
  };
  Ok(md_curation::content_processor::commentary::printed_edition_aligner::separate_page_footnotes(
    &page_lines,
    extra_re.as_ref(),
  ))
}

#[pyfunction]
#[pyo3(signature = (
  source_text,
  host_mulas,
  header_pattern="",
  start_line=1,
  end_line=None,
  skip_header_keywords=None,
  max_page_num=2000,
  mula_window_back=550,
  mula_window_fwd=2600,
  pure_mula_threshold=0.45,
  fused_prefix_threshold=0.48,
  strip_footnotes=true,
  extra_footnote_pattern=None,
))]
#[allow(clippy::too_many_arguments)]
fn printed_extract_edition_pages(
  py: Python<'_>,
  source_text: &str,
  host_mulas: Vec<String>,
  header_pattern: &str,
  start_line: usize,
  end_line: Option<usize>,
  skip_header_keywords: Option<Vec<String>>,
  max_page_num: usize,
  mula_window_back: usize,
  mula_window_fwd: usize,
  pure_mula_threshold: f64,
  fused_prefix_threshold: f64,
  strip_footnotes: bool,
  extra_footnote_pattern: Option<String>,
) -> PyResult<Py<PyDict>> {
  let mut cfg = md_curation::content_processor::commentary::printed_edition_aligner::PrintedEditionConfig {
    header_pattern: header_pattern.to_string(),
    max_page_num,
    mula_window_back,
    mula_window_fwd,
    pure_mula_threshold,
    fused_prefix_threshold,
    strip_footnotes,
    extra_footnote_pattern,
    ..Default::default()
  };
  if let Some(kws) = skip_header_keywords {
    cfg.skip_header_keywords = kws;
  }
  let ex = conv(
    md_curation::content_processor::commentary::printed_edition_aligner::extract_printed_edition_pages(
      source_text,
      &host_mulas,
      start_line,
      end_line,
      &cfg,
    ),
  )?;
  let pages_py = PyList::empty(py);
  for p in ex.pages {
    let pd = PyDict::new(py);
    pd.set_item("page_num", p.page_num)?;
    pd.set_item("break_line", p.break_line)?;
    pd.set_item("mula_cluster_lo", p.mula_cluster_lo)?;
    pd.set_item("mula_cluster_hi", p.mula_cluster_hi)?;
    pd.set_item("mula_cursor_after", p.mula_cursor_after)?;
    pd.set_item("mula_lines", p.mula_lines)?;
    pd.set_item("tika_lines", p.tika_lines)?;
    pd.set_item("footnote_lines", p.footnote_lines)?;
    pages_py.append(pd)?;
  }
  let d = PyDict::new(py);
  d.set_item("pages", pages_py)?;
  d.set_item("continuous_tika", ex.continuous_tika)?;
  d.set_item("mula_cursor_final", ex.mula_cursor_final)?;
  d.set_item("mula_stream_len", ex.mula_stream_len)?;
  d.set_item("fused_split_count", ex.fused_split_count)?;
  Ok(d.unbind())
}

#[pyfunction]
#[pyo3(signature = (
  source_text,
  host_mulas,
  header_pattern="",
  start_line=1,
  end_line=None,
  skip_header_keywords=None,
  max_page_num=2000,
  mula_window_back=550,
  mula_window_fwd=2600,
  pure_mula_threshold=0.45,
  fused_prefix_threshold=0.48,
  strip_footnotes=true,
  extra_footnote_pattern=None,
  pin_first_before=None,
  pin_last_from=None,
))]
#[allow(clippy::too_many_arguments)]
fn printed_align_edition_to_clusters(
  py: Python<'_>,
  source_text: &str,
  host_mulas: Vec<String>,
  header_pattern: &str,
  start_line: usize,
  end_line: Option<usize>,
  skip_header_keywords: Option<Vec<String>>,
  max_page_num: usize,
  mula_window_back: usize,
  mula_window_fwd: usize,
  pure_mula_threshold: f64,
  fused_prefix_threshold: f64,
  strip_footnotes: bool,
  extra_footnote_pattern: Option<String>,
  pin_first_before: Option<&str>,
  pin_last_from: Option<&str>,
) -> PyResult<Py<PyDict>> {
  let mut cfg = md_curation::content_processor::commentary::printed_edition_aligner::PrintedEditionConfig {
    header_pattern: header_pattern.to_string(),
    max_page_num,
    mula_window_back,
    mula_window_fwd,
    pure_mula_threshold,
    fused_prefix_threshold,
    strip_footnotes,
    extra_footnote_pattern,
    ..Default::default()
  };
  if let Some(kws) = skip_header_keywords {
    cfg.skip_header_keywords = kws;
  }
  let ex = conv(
    md_curation::content_processor::commentary::printed_edition_aligner::extract_printed_edition_pages(
      source_text,
      &host_mulas,
      start_line,
      end_line,
      &cfg,
    ),
  )?;
  let al = md_curation::content_processor::commentary::printed_edition_aligner::align_printed_commentary_to_clusters(
    &ex.pages,
    &host_mulas,
    pin_first_before,
    pin_last_from,
  );
  let by_cl = PyDict::new(py);
  for (cid, segs) in al.by_cluster {
    by_cl.set_item(cid, segs)?;
  }
  let d = PyDict::new(py);
  d.set_item("num_pages", ex.pages.len())?;
  d.set_item("mula_cursor_final", ex.mula_cursor_final)?;
  d.set_item("mula_stream_len", ex.mula_stream_len)?;
  d.set_item("fused_split_count", ex.fused_split_count)?;
  d.set_item("segments", al.segments)?;
  d.set_item("assignments", al.assignments)?;
  d.set_item("by_cluster", by_cl)?;
  Ok(d.unbind())
}

// ---------- include.seeker bindings ----------

type AttrsPy = Vec<(String, Option<String>, String)>;

#[pyfunction]
fn inc_get_code_spans(content: &str) -> Vec<(usize, usize)> {
  md_curation::content_processor::include::seeker::get_code_spans(content)
}

#[pyfunction]
fn inc_parse_open_tag_attrs(open_tag: &str) -> AttrsPy {
  md_curation::content_processor::include::seeker::parse_open_tag_attrs(open_tag)
}

#[pyfunction]
fn inc_format_open_tag(attrs: AttrsPy) -> String {
  md_curation::content_processor::include::seeker::format_open_tag(&attrs)
}

#[pyfunction]
fn inc_get_tag_attr(attrs: AttrsPy, name: &str) -> Option<String> {
  md_curation::content_processor::include::seeker::get_tag_attr(&attrs, name)
}

#[pyfunction]
fn inc_get_tag_attr_from_tag(open_tag: &str, name: &str) -> Option<String> {
  md_curation::content_processor::include::seeker::get_tag_attr_from_tag(open_tag, name)
}

#[pyfunction]
fn inc_set_tag_attr(attrs: AttrsPy, name: &str, value: Option<&str>) -> AttrsPy {
  md_curation::content_processor::include::seeker::set_tag_attr(&attrs, name, value)
}

#[pyfunction]
fn inc_set_collapsed_class(attrs: AttrsPy, collapsed: bool) -> AttrsPy {
  md_curation::content_processor::include::seeker::set_collapsed_class(&attrs, collapsed)
}

#[pyfunction]
fn inc_attrs_to_dict(py: Python<'_>, open_tag: &str) -> PyResult<Py<PyAny>> {
  let pairs = md_curation::content_processor::include::seeker::attrs_to_dict(open_tag);
  let dict = PyDict::new(py);
  for (k, v) in pairs {
    dict.set_item(k, v)?;
  }
  Ok(dict.into_py_any(py).expect("into_py_any"))
}

#[pyfunction]
fn inc_extract_include_url_from_tag(open_tag: &str) -> Option<String> {
  md_curation::content_processor::include::seeker::extract_include_url_from_tag(open_tag)
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (content, recursive=true, url_pattern=None, title_pattern=None, require_url=false, skip_fenced_code=true))]
fn inc_parse_js_includes(
  content: &str,
  recursive: bool,
  url_pattern: Option<&str>,
  title_pattern: Option<&str>,
  require_url: bool,
  skip_fenced_code: bool,
) -> PyResult<Vec<JsIncludeBlock>> {
  conv(md_curation::content_processor::include::seeker::parse_js_includes(
    content,
    recursive,
    url_pattern,
    title_pattern,
    require_url,
    skip_fenced_code,
  ))
  .map(|blocks| blocks.into_iter().map(|b| JsIncludeBlock { inner: b }).collect())
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (content, recursive=false, url_pattern=None, title_pattern=None, skip_fenced_code=true))]
fn inc_get_js_include_spans_seeker(
  content: &str,
  recursive: bool,
  url_pattern: Option<&str>,
  title_pattern: Option<&str>,
  skip_fenced_code: bool,
) -> PyResult<Vec<(usize, usize)>> {
  conv(md_curation::content_processor::include::seeker::get_js_include_spans(
    content,
    recursive,
    url_pattern,
    title_pattern,
    skip_fenced_code,
  ))
}

#[pyfunction]
fn inc_innermost_js_include(pos: usize, includes: Vec<Bound<'_, PyAny>>) -> PyResult<Option<JsIncludeBlock>> {
  let mut cores: Vec<md_curation::content_processor::include::seeker::JsIncludeBlock> = Vec::new();
  for item in &includes {
    let b = item.cast::<JsIncludeBlock>()?;
    cores.push(b.borrow().inner.clone());
  }
  Ok(md_curation::content_processor::include::seeker::innermost_js_include(pos, &cores)
    .map(|b| JsIncludeBlock { inner: b.clone() }))
}

#[pyfunction]
#[pyo3(signature = (url, hugo_base_dir, current_file_path=None))]
fn inc_file_path_from_url(url: &str, hugo_base_dir: &str, current_file_path: Option<&str>) -> Option<String> {
  md_curation::content_processor::include::seeker::file_path_from_url(url, hugo_base_dir, current_file_path)
}

#[pyfunction]
#[pyo3(signature = (url, hugo_base_dir, current_file_path=None))]
fn inc_resolve_hugo_include_file_path(url: &str, hugo_base_dir: &str, current_file_path: Option<&str>) -> Option<String> {
  md_curation::content_processor::include::seeker::resolve_hugo_include_file_path(url, hugo_base_dir, current_file_path)
}

#[pyfunction]
#[pyo3(signature = (url, hugo_base_dir, current_file_path=None))]
fn inc_resolve_include_file_path(url: &str, hugo_base_dir: &str, current_file_path: Option<&str>) -> Option<String> {
  md_curation::content_processor::include::seeker::resolve_include_file_path(url, hugo_base_dir, current_file_path)
}

#[pyfunction]
#[pyo3(signature = (url, hugo_base_dir, current_file_path=None))]
fn inc_diagnose_include_url(url: &str, hugo_base_dir: &str, current_file_path: Option<&str>) -> Option<String> {
  md_curation::content_processor::include::seeker::diagnose_include_url(url, hugo_base_dir, current_file_path)
}

#[pyfunction]
#[pyo3(signature = (content, file_path="", skip_fenced_code=true))]
fn inc_check_tag_balance(content: &str, file_path: &str, skip_fenced_code: bool) -> Option<TagBalanceIssuePy> {
  md_curation::content_processor::include::seeker::check_tag_balance(content, file_path, skip_fenced_code)
    .map(TagBalanceIssuePy::from_core)
}

#[pyfunction]
#[pyo3(signature = (content, skip_fenced_code=true))]
fn inc_has_balanced_divs(content: &str, skip_fenced_code: bool) -> bool {
  md_curation::content_processor::include::seeker::has_balanced_divs(content, skip_fenced_code)
}

#[pyfunction]
#[pyo3(signature = (content, skip_js_includes=false, skip_fenced_code=true))]
fn inc_has_balanced_tags(content: &str, skip_js_includes: bool, skip_fenced_code: bool) -> bool {
  md_curation::content_processor::include::seeker::has_balanced_tags(content, skip_js_includes, skip_fenced_code)
}

#[pyfunction]
#[pyo3(signature = (content, container_file_path, hugo_base_dir, url_prefix=None, strict=true))]
fn inc_audit_includes_in_content(
  content: &str,
  container_file_path: &str,
  hugo_base_dir: &str,
  url_prefix: Option<&str>,
  strict: bool,
) -> Vec<BrokenIncludePy> {
  md_curation::content_processor::include::seeker::audit_includes_in_content(
    content,
    container_file_path,
    hugo_base_dir,
    url_prefix,
    strict,
  )
  .into_iter()
  .map(BrokenIncludePy::from_core)
  .collect()
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (dir_paths, hugo_base_dir="/home/vvasuki/gitland/vishvAsa", url_prefix=None, strict=true, check_tags=true, exclude_dir_names=None, exclude_dir_prefixes=None))]
fn inc_audit_includes(
  dir_paths: &Bound<'_, PyAny>,
  hugo_base_dir: &str,
  url_prefix: Option<&str>,
  strict: bool,
  check_tags: bool,
  exclude_dir_names: Option<Vec<String>>,
  exclude_dir_prefixes: Option<Vec<String>>,
) -> PyResult<IncludeAuditReportPy> {
  let paths: Vec<String> = if let Ok(s) = dir_paths.extract::<String>() {
    vec![s]
  } else {
    dir_paths.extract::<Vec<String>>()?
  };
  let names_owned: Vec<String> = exclude_dir_names
    .unwrap_or_else(|| vec![".git".into(), "public".into(), "themes".into(), "resources".into(), "node_modules".into()]);
  let prefixes_owned: Vec<String> = exclude_dir_prefixes.unwrap_or_else(|| vec!["build_".into()]);
  let name_refs: Vec<&str> = names_owned.iter().map(|s| s.as_str()).collect();
  let prefix_refs: Vec<&str> = prefixes_owned.iter().map(|s| s.as_str()).collect();
  conv(md_curation::content_processor::include::seeker::audit_includes(
    &paths,
    hugo_base_dir,
    url_prefix,
    strict,
    check_tags,
    &name_refs,
    &prefix_refs,
  ))
  .map(IncludeAuditReportPy::from_core)
}

// ---------- include.maker bindings ----------

#[pyfunction]
#[pyo3(signature = (title, original_path, path_replacements=None, use_preexisting_file_with_prefix=true))]
fn inc_static_include_path_maker(
  title: &str,
  original_path: &str,
  path_replacements: Option<&Bound<'_, PyDict>>,
  use_preexisting_file_with_prefix: bool,
) -> PyResult<String> {
  let replacements: Vec<(String, String)> = match path_replacements {
    Some(d) => d
      .iter()
      .map(|(k, v)| {
        (
          k.extract::<String>().unwrap_or_default(),
          v.extract::<String>().unwrap_or_default(),
        )
      })
      .collect(),
    None => vec![
      ("content".to_string(), "static".to_string()),
      (".md".to_string(), String::new()),
    ],
  };
  conv(md_curation::content_processor::include::maker::static_include_path_maker(
    title,
    original_path,
    &replacements,
    use_preexisting_file_with_prefix,
  ))
}

#[pyfunction]
#[pyo3(signature = (file_path, h1_level=None, classes=None, title=None, extra_attributes=None))]
fn inc_vishvAsa_include_maker(
  file_path: &str,
  h1_level: Option<Bound<'_, PyAny>>,
  classes: Option<Vec<String>>,
  title: Option<&str>,
  extra_attributes: Option<&str>,
) -> PyResult<Option<String>> {
  let h1 = h1_from_py(&h1_level)?;
  Ok(md_curation::content_processor::include::maker::vishvAsa_include_maker(
    file_path,
    h1,
    classes,
    title,
    extra_attributes,
  ))
}

#[pyfunction]
fn inc_init_word_title_maker(text_matched: &str, index: usize, file_title: &str) -> PyResult<Option<String>> {
  conv(md_curation::content_processor::include::maker::init_word_title_maker(text_matched, index, file_title))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (md_file, text_patterns, replacement_maker, migrated_text_processor, destination_path_maker, title_maker, migration_mode="append", dry_run=false))]
fn inc_migrate_and_replace_texts(
  py: Python<'_>,
  md_file: &Bound<'_, PyAny>,
  text_patterns: Vec<String>,
  replacement_maker: &Bound<'_, PyAny>,
  migrated_text_processor: Option<Py<PyAny>>,
  destination_path_maker: &Bound<'_, PyAny>,
  title_maker: &Bound<'_, PyAny>,
  migration_mode: &str,
  dry_run: bool,
) -> PyResult<()> {
  let repl_clone = replacement_maker.clone().unbind();
  let replacement_fn = Box::new(move |text: &str, path: Option<&str>| -> String {
    Python::attach(|py| {
      repl_clone
        .call1(py, (text, path))
        .and_then(|r| {
          if r.is_none(py) {
            Ok(String::new())
          } else {
            r.extract::<String>(py)
          }
        })
        .unwrap_or_default()
    })
  }) as Box<dyn Fn(&str, Option<&str>) -> String>;
  let proc_box: Option<Box<dyn Fn(&str) -> String>> = migrated_text_processor.as_ref().map(|o| {
    let o = o.clone_ref(py);
    Box::new(move |text: &str| -> String {
      Python::attach(|py| {
        o.call1(py, (text,))
          .and_then(|r| r.extract::<String>(py))
          .unwrap_or_else(|_| text.to_string())
      })
    }) as Box<dyn Fn(&str) -> String>
  });
  let dest_clone = destination_path_maker.clone().unbind();
  let dest_fn = Box::new(move |title: &str, original_path: &str| -> Option<String> {
    Python::attach(|py| {
      let r = dest_clone.call1(py, (title, original_path)).ok()?;
      if r.is_none(py) {
        None
      } else {
        r.extract::<String>(py).ok()
      }
    })
  }) as Box<dyn Fn(&str, &str) -> Option<String>>;
  let title_clone = title_maker.clone().unbind();
  let title_fn = Box::new(move |text_matched: &str, index: usize, file_title: &str| -> md_curation::Result<String> {
    Python::attach(|py| {
      title_clone
        .call1(py, (text_matched, index, file_title))
        .and_then(|r| {
          if r.is_none(py) {
            Ok(String::new())
          } else {
            r.extract::<String>(py)
          }
        })
        .map_err(|e| md_curation::error::MdError::msg(e.to_string()))
    })
  }) as Box<dyn Fn(&str, usize, &str) -> md_curation::Result<String>>;
  let callbacks = md_curation::content_processor::include::maker::MigrateCallbacks {
    replacement_maker: &*replacement_fn,
    migrated_text_processor: proc_box.as_deref(),
    destination_path_maker: &*dest_fn,
    title_maker: &*title_fn,
  };
  let mf = md_file.cast::<MdFile>()?;
  let mut guard = mf.borrow_mut();
  conv(md_curation::content_processor::include::maker::migrate_and_replace_texts(
    &mut guard.inner,
    &text_patterns,
    &callbacks,
    migration_mode,
    dry_run,
  ))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (url, file_path, target_dir, h1_level, source_dir, classes=None, title=None))]
fn inc_make_alt_include_html(
  url: &str,
  file_path: &str,
  target_dir: &str,
  h1_level: Option<Bound<'_, PyAny>>,
  source_dir: &str,
  classes: Option<Vec<String>>,
  title: Option<&str>,
) -> PyResult<Option<String>> {
  let h1 = h1_from_py(&h1_level)?;
  conv(md_curation::content_processor::include::maker::make_alt_include_html(
    url,
    file_path,
    target_dir,
    h1,
    source_dir,
    classes,
    title,
  ))
}

// ---------- include.fixer + heading_fixer bindings ----------

enum UrlFilterOwned {
  Pattern(String),
  Callable(Box<dyn Fn(&str) -> bool>),
}

fn url_filter_from_py(py: Python<'_>, arg: &Option<Py<PyAny>>) -> Option<UrlFilterOwned> {
  let obj = arg.as_ref()?;
  Python::attach(|py| {
    let bound = obj.bind(py);
    if bound.is_none() {
      return None;
    }
    if bound.is_callable() {
      let o = obj.clone_ref(py);
      let f: Box<dyn Fn(&str) -> bool> = Box::new(move |url: &str| -> bool {
        Python::attach(|py| {
          o.call1(py, (url,))
            .and_then(|r| r.extract::<bool>(py))
            .unwrap_or(false)
        })
      });
      Some(UrlFilterOwned::Callable(f))
    } else if let Ok(s) = bound.extract::<String>() {
      Some(UrlFilterOwned::Pattern(s))
    } else {
      None
    }
  })
}

fn url_filter_ref(owned: &UrlFilterOwned) -> md_curation::content_processor::include::transformer::UrlFilter<'_> {
  use md_curation::content_processor::include::transformer::UrlFilter;
  match owned {
    UrlFilterOwned::Pattern(s) => UrlFilter::Pattern(s.as_str()),
    UrlFilterOwned::Callable(f) => UrlFilter::Callable(f.as_ref()),
  }
}

fn dir_paths_from_py(arg: &Bound<'_, PyAny>) -> PyResult<Vec<String>> {
  if let Ok(mf) = arg.cast::<MdFile>() {
    return Ok(vec![mf.borrow().inner.file_path.clone()]);
  }
  if let Ok(list) = arg.cast::<PyList>() {
    return Ok(list.iter().map(|item| path_to_string(&item)).collect());
  }
  if let Ok(tup) = arg.cast::<PyTuple>() {
    return Ok(tup.iter().map(|item| path_to_string(&item)).collect());
  }
  if let Ok(s) = arg.extract::<String>() {
    return Ok(vec![s]);
  }
  if let Ok(list) = arg.extract::<Vec<String>>() {
    return Ok(list);
  }
  // PathLike (e.g. pathlib.Path) or other path-ish scalar.
  Ok(vec![path_to_string(arg)])
}

#[allow(clippy::too_many_arguments)]
fn fixer_options_from_py(
  sarva_title: Option<String>,
  vp_title: Option<String>,
  sarva_segment: Option<String>,
  vp_segment: Option<String>,
  sarva_title_aliases: Option<Vec<String>>,
  vp_title_aliases: Option<Vec<String>>,
  extra_wrong_sarva_titles: Option<Vec<String>>,
  fix_sarva_includetitle_true: bool,
  fix_sarva_includetitle_false: bool,
  fix_missing_sarva_title: bool,
  overwrite_custom_sarva_titles: bool,
  collapse_sarva_leaves: bool,
  ensure_sarva_collapsed: bool,
  fix_missing_vp_title: bool,
  enforce_sarva_vp_title_id_only: bool,
  sarva_host_segment: Option<String>,
  fix_nested_vp_missing_includetitle: bool,
  fix_nested_vp_includetitle_true: bool,
  unwrap_nested_vp_details: bool,
  update_prefill_wrappers: bool,
  require_balanced_tags: bool,
) -> md_curation::content_processor::include::fixer::FixerOptions {
  let mut opts = md_curation::content_processor::include::fixer::FixerOptions::default();
  if let Some(v) = sarva_title { opts.sarva_title = v; }
  if let Some(v) = vp_title { opts.vp_title = v; }
  if let Some(v) = sarva_segment { opts.sarva_segment = v; }
  if let Some(v) = vp_segment { opts.vp_segment = v; }
  if let Some(v) = sarva_title_aliases { opts.sarva_title_aliases = v; }
  if let Some(v) = vp_title_aliases { opts.vp_title_aliases = v; }
  if let Some(v) = extra_wrong_sarva_titles { opts.extra_wrong_sarva_titles = v; }
  opts.fix_sarva_includetitle_true = fix_sarva_includetitle_true;
  opts.fix_sarva_includetitle_false = fix_sarva_includetitle_false;
  opts.fix_missing_sarva_title = fix_missing_sarva_title;
  opts.overwrite_custom_sarva_titles = overwrite_custom_sarva_titles;
  opts.collapse_sarva_leaves = collapse_sarva_leaves;
  opts.ensure_sarva_collapsed = ensure_sarva_collapsed;
  opts.fix_missing_vp_title = fix_missing_vp_title;
  opts.enforce_sarva_vp_title_id_only = enforce_sarva_vp_title_id_only;
  if let Some(v) = sarva_host_segment { opts.sarva_host_segment = v; }
  opts.fix_nested_vp_missing_includetitle = fix_nested_vp_missing_includetitle;
  opts.fix_nested_vp_includetitle_true = fix_nested_vp_includetitle_true;
  opts.unwrap_nested_vp_details = unwrap_nested_vp_details;
  opts.update_prefill_wrappers = update_prefill_wrappers;
  opts.require_balanced_tags = require_balanced_tags;
  opts
}

macro_rules! fixer_kwargs {
  () => {
    #[pyo3(signature = (content, file_path="", sarva_title=None, vp_title=None, sarva_segment=None, vp_segment=None, sarva_title_aliases=None, vp_title_aliases=None, extra_wrong_sarva_titles=None, fix_sarva_includetitle_true=true, fix_sarva_includetitle_false=false, fix_missing_sarva_title=true, overwrite_custom_sarva_titles=false, collapse_sarva_leaves=true, ensure_sarva_collapsed=false, fix_missing_vp_title=false, enforce_sarva_vp_title_id_only=false, sarva_host_segment=None, fix_nested_vp_missing_includetitle=true, fix_nested_vp_includetitle_true=false, unwrap_nested_vp_details=true, update_prefill_wrappers=true, url_filter=None, require_balanced_tags=true))]
  };
}
use fixer_kwargs;

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (content, file_path="", sarva_title=None, vp_title=None, sarva_segment=None, vp_segment=None, sarva_title_aliases=None, vp_title_aliases=None, extra_wrong_sarva_titles=None, fix_sarva_includetitle_true=true, fix_sarva_includetitle_false=false, fix_missing_sarva_title=true, overwrite_custom_sarva_titles=false, collapse_sarva_leaves=true, ensure_sarva_collapsed=false, fix_missing_vp_title=false, enforce_sarva_vp_title_id_only=false, sarva_host_segment=None, fix_nested_vp_missing_includetitle=true, fix_nested_vp_includetitle_true=false, unwrap_nested_vp_details=true, update_prefill_wrappers=true, url_filter=None, require_balanced_tags=true))]
fn inc_fix_include_titles_in_content(
  py: Python<'_>,
  content: &str,
  file_path: &str,
  sarva_title: Option<String>,
  vp_title: Option<String>,
  sarva_segment: Option<String>,
  vp_segment: Option<String>,
  sarva_title_aliases: Option<Vec<String>>,
  vp_title_aliases: Option<Vec<String>>,
  extra_wrong_sarva_titles: Option<Vec<String>>,
  fix_sarva_includetitle_true: bool,
  fix_sarva_includetitle_false: bool,
  fix_missing_sarva_title: bool,
  overwrite_custom_sarva_titles: bool,
  collapse_sarva_leaves: bool,
  ensure_sarva_collapsed: bool,
  fix_missing_vp_title: bool,
  enforce_sarva_vp_title_id_only: bool,
  sarva_host_segment: Option<String>,
  fix_nested_vp_missing_includetitle: bool,
  fix_nested_vp_includetitle_true: bool,
  unwrap_nested_vp_details: bool,
  update_prefill_wrappers: bool,
  url_filter: Option<Py<PyAny>>,
  require_balanced_tags: bool,
) -> PyResult<(String, Vec<IncludeTitleChangePy>)> {
  let opts = fixer_options_from_py(sarva_title, vp_title, sarva_segment, vp_segment, sarva_title_aliases, vp_title_aliases, extra_wrong_sarva_titles, fix_sarva_includetitle_true, fix_sarva_includetitle_false, fix_missing_sarva_title, overwrite_custom_sarva_titles, collapse_sarva_leaves, ensure_sarva_collapsed, fix_missing_vp_title, enforce_sarva_vp_title_id_only, sarva_host_segment, fix_nested_vp_missing_includetitle, fix_nested_vp_includetitle_true, unwrap_nested_vp_details, update_prefill_wrappers, require_balanced_tags);
  let owned = url_filter_from_py(py, &url_filter);
  let filter_ref = owned.as_ref().map(url_filter_ref);
  conv(md_curation::content_processor::include::fixer::fix_include_titles_in_content(content, file_path, &opts, filter_ref.as_ref()))
    .map(|(c, changes)| (c, changes.into_iter().map(IncludeTitleChangePy::from_core).collect()))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (dir_paths, dry_run=false, file_name_filter=None, propagate_transitive=false, hugo_base_dir="/home/vvasuki/gitland/vishvAsa", transitive_roots=None, exclude_dir_names=None, exclude_dir_prefixes=None, sarva_title=None, vp_title=None, sarva_segment=None, vp_segment=None, sarva_title_aliases=None, vp_title_aliases=None, extra_wrong_sarva_titles=None, fix_sarva_includetitle_true=true, fix_sarva_includetitle_false=false, fix_missing_sarva_title=true, overwrite_custom_sarva_titles=false, collapse_sarva_leaves=true, ensure_sarva_collapsed=false, fix_missing_vp_title=false, enforce_sarva_vp_title_id_only=false, sarva_host_segment=None, fix_nested_vp_missing_includetitle=true, fix_nested_vp_includetitle_true=false, unwrap_nested_vp_details=true, update_prefill_wrappers=true, require_balanced_tags=true))]
fn inc_fix_include_titles(
  py: Python<'_>,
  dir_paths: &Bound<'_, PyAny>,
  dry_run: bool,
  file_name_filter: Option<Py<PyAny>>,
  propagate_transitive: bool,
  hugo_base_dir: &str,
  transitive_roots: Option<Bound<'_, PyAny>>,
  exclude_dir_names: Option<Vec<String>>,
  exclude_dir_prefixes: Option<Vec<String>>,
  sarva_title: Option<String>,
  vp_title: Option<String>,
  sarva_segment: Option<String>,
  vp_segment: Option<String>,
  sarva_title_aliases: Option<Vec<String>>,
  vp_title_aliases: Option<Vec<String>>,
  extra_wrong_sarva_titles: Option<Vec<String>>,
  fix_sarva_includetitle_true: bool,
  fix_sarva_includetitle_false: bool,
  fix_missing_sarva_title: bool,
  overwrite_custom_sarva_titles: bool,
  collapse_sarva_leaves: bool,
  ensure_sarva_collapsed: bool,
  fix_missing_vp_title: bool,
  enforce_sarva_vp_title_id_only: bool,
  sarva_host_segment: Option<String>,
  fix_nested_vp_missing_includetitle: bool,
  fix_nested_vp_includetitle_true: bool,
  unwrap_nested_vp_details: bool,
  update_prefill_wrappers: bool,
  require_balanced_tags: bool,
) -> PyResult<IncludeTitleFixReportPy> {
  let paths = dir_paths_from_py(dir_paths)?;
  let roots: Option<Vec<String>> = match &transitive_roots {
    None => None,
    Some(v) if v.is_none() => None,
    Some(v) => Some(dir_paths_from_py(v)?),
  };
  let names_owned: Vec<String> = exclude_dir_names.unwrap_or_else(|| vec![".git".into(), "public".into(), "themes".into(), "resources".into(), "node_modules".into()]);
  let prefixes_owned: Vec<String> = exclude_dir_prefixes.unwrap_or_else(|| vec!["build_".into()]);
  let name_refs: Vec<&str> = names_owned.iter().map(|s| s.as_str()).collect();
  let prefix_refs: Vec<&str> = prefixes_owned.iter().map(|s| s.as_str()).collect();
  let opts = fixer_options_from_py(sarva_title, vp_title, sarva_segment, vp_segment, sarva_title_aliases, vp_title_aliases, extra_wrong_sarva_titles, fix_sarva_includetitle_true, fix_sarva_includetitle_false, fix_missing_sarva_title, overwrite_custom_sarva_titles, collapse_sarva_leaves, ensure_sarva_collapsed, fix_missing_vp_title, enforce_sarva_vp_title_id_only, sarva_host_segment, fix_nested_vp_missing_includetitle, fix_nested_vp_includetitle_true, unwrap_nested_vp_details, update_prefill_wrappers, require_balanced_tags);
  let owned = url_filter_from_py(py, &file_name_filter);
  let filter_ref = owned.as_ref().map(url_filter_ref);
  conv(md_curation::content_processor::include::fixer::fix_include_titles(
    &paths,
    dry_run,
    filter_ref.as_ref(),
    propagate_transitive,
    hugo_base_dir,
    roots.as_deref(),
    &name_refs,
    &prefix_refs,
    &opts,
  ))
  .map(IncludeTitleFixReportPy::from_core)
}

#[pyfunction]
#[pyo3(signature = (content, file_path="", vp_title="विश्वास-प्रस्तुतिः", vp_segment="/vishvAsa-prastutiH/", sarva_host_segment="/sarva-prastutiH/"))]
fn inc_audit_vp_include_titles_in_content(
  content: &str,
  file_path: &str,
  vp_title: &str,
  vp_segment: &str,
  sarva_host_segment: &str,
) -> PyResult<(Vec<VpIncludeTitleViolationPy>, usize, usize)> {
  conv(md_curation::content_processor::include::fixer::audit_vp_include_titles_in_content(content, file_path, vp_title, vp_segment, sarva_host_segment))
    .map(|(v, a, b)| (v.into_iter().map(VpIncludeTitleViolationPy::from_core).collect(), a, b))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (dir_paths, file_name_filter=None, exclude_dir_names=None, exclude_dir_prefixes=None, vp_title="विश्वास-प्रस्तुतिः", vp_segment="/vishvAsa-prastutiH/", sarva_host_segment="/sarva-prastutiH/"))]
fn inc_audit_vp_include_titles(
  py: Python<'_>,
  dir_paths: &Bound<'_, PyAny>,
  file_name_filter: Option<Py<PyAny>>,
  exclude_dir_names: Option<Vec<String>>,
  exclude_dir_prefixes: Option<Vec<String>>,
  vp_title: &str,
  vp_segment: &str,
  sarva_host_segment: &str,
) -> PyResult<VpIncludeTitleAuditReportPy> {
  let paths = dir_paths_from_py(dir_paths)?;
  let names_owned: Vec<String> = exclude_dir_names.unwrap_or_else(|| vec![".git".into(), "public".into(), "themes".into(), "resources".into(), "node_modules".into()]);
  let prefixes_owned: Vec<String> = exclude_dir_prefixes.unwrap_or_else(|| vec!["build_".into()]);
  let name_refs: Vec<&str> = names_owned.iter().map(|s| s.as_str()).collect();
  let prefix_refs: Vec<&str> = prefixes_owned.iter().map(|s| s.as_str()).collect();
  let owned = url_filter_from_py(py, &file_name_filter);
  let filter_ref = owned.as_ref().map(url_filter_ref);
  conv(md_curation::content_processor::include::fixer::audit_vp_include_titles(
    &paths,
    filter_ref.as_ref(),
    &name_refs,
    &prefix_refs,
    vp_title,
    vp_segment,
    sarva_host_segment,
  ))
  .map(VpIncludeTitleAuditReportPy::from_core)
}

// ---------- heading_fixer bindings ----------

fn heading_opts(fix_deep: bool, fix_shallow_titles: bool, fix_top_h1_mirrors: bool, sync_prefill: bool) -> md_curation::content_processor::include::heading_fixer::HeadingFixOptions {
  md_curation::content_processor::include::heading_fixer::HeadingFixOptions {
    fix_deep,
    fix_shallow_titles,
    fix_top_h1_mirrors,
    sync_prefill,
  }
}

fn bracket_predicate_from_py(py: Python<'_>, pred: &Option<Py<PyAny>>) -> Option<Box<dyn Fn(&str, Option<&str>, &[md_curation::content_processor::section_helper::HeadingMatch], &md_curation::content_processor::include::seeker::Attrs, usize) -> bool>> {
  pred.as_ref().map(|o| {
    let o = o.clone_ref(py);
    Box::new(move |url: &str, target_fp: Option<&str>, target_headings: &[md_curation::content_processor::section_helper::HeadingMatch], attrs: &md_curation::content_processor::include::seeker::Attrs, enc_lvl: usize| -> bool {
      Python::attach(|py| {
        let headings: Vec<HeadingMatch> = target_headings
          .iter()
          .map(|h| HeadingMatch { level: h.level, title: h.title.clone(), line: h.line.clone(), start: h.start, end: h.end })
          .collect();
        let attrs_py: Vec<(String, Option<String>, String)> = attrs.clone();
        o.call1(py, (url, target_fp, headings, attrs_py, enc_lvl))
          .and_then(|r| r.extract::<bool>(py))
          .unwrap_or(false)
      })
    }) as Box<dyn Fn(&str, Option<&str>, &[md_curation::content_processor::section_helper::HeadingMatch], &md_curation::content_processor::include::seeker::Attrs, usize) -> bool>
  })
}

#[pyfunction]
fn inc_include_emits_heading_title(attrs_or_tag: &Bound<'_, PyAny>) -> PyResult<bool> {
  let attrs: md_curation::content_processor::include::seeker::Attrs = if let Ok(s) = attrs_or_tag.extract::<String>() {
    md_curation::content_processor::include::seeker::parse_open_tag_attrs(&s)
  } else {
    attrs_or_tag.extract::<AttrsPy>()?
  };
  Ok(md_curation::content_processor::include::heading_fixer::include_emits_heading_title(&attrs))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (content, file_path, hugo_base_dir="/home/vvasuki/gitland/vishvAsa", fix_deep=true, fix_shallow_titles=true, fix_top_h1_mirrors=false, b_bracket_predicate=None))]
fn inc_audit_include_heading_levels_in_content(
  py: Python<'_>,
  content: &str,
  file_path: &str,
  hugo_base_dir: &str,
  fix_deep: bool,
  fix_shallow_titles: bool,
  fix_top_h1_mirrors: bool,
  b_bracket_predicate: Option<Py<PyAny>>,
) -> PyResult<Vec<IncludeHeadingIssuePy>> {
  let opts = heading_opts(fix_deep, fix_shallow_titles, fix_top_h1_mirrors, true);
  let pred = bracket_predicate_from_py(py, &b_bracket_predicate);
  let mut caches = md_curation::content_processor::include::heading_fixer::HeadingCaches::default();
  conv(md_curation::content_processor::include::heading_fixer::audit_include_heading_levels_in_content(
    content,
    file_path,
    hugo_base_dir,
    &opts,
    pred.as_deref(),
    &mut caches,
  ))
  .map(|issues| issues.into_iter().map(IncludeHeadingIssuePy::from_core).collect())
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (content, file_path, hugo_base_dir="/home/vvasuki/gitland/vishvAsa", fix_deep=true, fix_shallow_titles=true, fix_top_h1_mirrors=false, b_bracket_predicate=None, sync_prefill=true))]
fn inc_fix_include_heading_levels_in_content(
  py: Python<'_>,
  content: &str,
  file_path: &str,
  hugo_base_dir: &str,
  fix_deep: bool,
  fix_shallow_titles: bool,
  fix_top_h1_mirrors: bool,
  b_bracket_predicate: Option<Py<PyAny>>,
  sync_prefill: bool,
) -> PyResult<(String, Vec<IncludeHeadingChangePy>)> {
  let opts = heading_opts(fix_deep, fix_shallow_titles, fix_top_h1_mirrors, sync_prefill);
  let pred = bracket_predicate_from_py(py, &b_bracket_predicate);
  let mut caches = md_curation::content_processor::include::heading_fixer::HeadingCaches::default();
  conv(md_curation::content_processor::include::heading_fixer::fix_include_heading_levels_in_content(
    content,
    file_path,
    hugo_base_dir,
    &opts,
    pred.as_deref(),
    &mut caches,
  ))
  .map(|(c, changes)| (c, changes.into_iter().map(IncludeHeadingChangePy::from_core).collect()))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (dir_paths, hugo_base_dir="/home/vvasuki/gitland/vishvAsa", exclude_dir_names=None, exclude_dir_prefixes=None, exclude_path_substrings=None, fix_deep=true, fix_shallow_titles=true, fix_top_h1_mirrors=false, b_bracket_predicate=None))]
fn inc_audit_include_heading_levels(
  py: Python<'_>,
  dir_paths: &Bound<'_, PyAny>,
  hugo_base_dir: &str,
  exclude_dir_names: Option<Vec<String>>,
  exclude_dir_prefixes: Option<Vec<String>>,
  exclude_path_substrings: Option<Vec<String>>,
  fix_deep: bool,
  fix_shallow_titles: bool,
  fix_top_h1_mirrors: bool,
  b_bracket_predicate: Option<Py<PyAny>>,
) -> PyResult<Vec<IncludeHeadingIssuePy>> {
  let paths = dir_paths_from_py(dir_paths)?;
  let names_owned: Vec<String> = exclude_dir_names.unwrap_or_else(|| vec![".git".into(), "public".into(), "themes".into(), "resources".into(), "node_modules".into()]);
  let prefixes_owned: Vec<String> = exclude_dir_prefixes.unwrap_or_else(|| vec!["build_".into()]);
  let subs_owned: Vec<String> = exclude_path_substrings.unwrap_or_default();
  let name_refs: Vec<&str> = names_owned.iter().map(|s| s.as_str()).collect();
  let prefix_refs: Vec<&str> = prefixes_owned.iter().map(|s| s.as_str()).collect();
  let sub_refs: Vec<&str> = subs_owned.iter().map(|s| s.as_str()).collect();
  let opts = heading_opts(fix_deep, fix_shallow_titles, fix_top_h1_mirrors, true);
  let pred = bracket_predicate_from_py(py, &b_bracket_predicate);
  conv(md_curation::content_processor::include::heading_fixer::audit_include_heading_levels(
    &paths,
    hugo_base_dir,
    &name_refs,
    &prefix_refs,
    &sub_refs,
    &opts,
    pred.as_deref(),
  ))
  .map(|issues| issues.into_iter().map(IncludeHeadingIssuePy::from_core).collect())
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (dir_paths, hugo_base_dir="/home/vvasuki/gitland/vishvAsa", dry_run=false, propagate_transitive=false, exclude_dir_names=None, exclude_dir_prefixes=None, exclude_path_substrings=None, fix_deep=true, fix_shallow_titles=true, fix_top_h1_mirrors=false, b_bracket_predicate=None, sync_prefill=true))]
fn inc_fix_include_heading_levels(
  py: Python<'_>,
  dir_paths: &Bound<'_, PyAny>,
  hugo_base_dir: &str,
  dry_run: bool,
  propagate_transitive: bool,
  exclude_dir_names: Option<Vec<String>>,
  exclude_dir_prefixes: Option<Vec<String>>,
  exclude_path_substrings: Option<Vec<String>>,
  fix_deep: bool,
  fix_shallow_titles: bool,
  fix_top_h1_mirrors: bool,
  b_bracket_predicate: Option<Py<PyAny>>,
  sync_prefill: bool,
) -> PyResult<IncludeHeadingFixReportPy> {
  let paths = dir_paths_from_py(dir_paths)?;
  let names_owned: Vec<String> = exclude_dir_names.unwrap_or_else(|| vec![".git".into(), "public".into(), "themes".into(), "resources".into(), "node_modules".into()]);
  let prefixes_owned: Vec<String> = exclude_dir_prefixes.unwrap_or_else(|| vec!["build_".into()]);
  let subs_owned: Vec<String> = exclude_path_substrings.unwrap_or_default();
  let name_refs: Vec<&str> = names_owned.iter().map(|s| s.as_str()).collect();
  let prefix_refs: Vec<&str> = prefixes_owned.iter().map(|s| s.as_str()).collect();
  let sub_refs: Vec<&str> = subs_owned.iter().map(|s| s.as_str()).collect();
  let opts = heading_opts(fix_deep, fix_shallow_titles, fix_top_h1_mirrors, sync_prefill);
  let pred = bracket_predicate_from_py(py, &b_bracket_predicate);
  conv(md_curation::content_processor::include::heading_fixer::fix_include_heading_levels(
    &paths,
    hugo_base_dir,
    dry_run,
    propagate_transitive,
    &name_refs,
    &prefix_refs,
    &sub_refs,
    &opts,
    pred.as_deref(),
  ))
  .map(IncludeHeadingFixReportPy::from_core)
}

// ---------- include.transformer (span core) bindings ----------

fn js_block_to_py(b: &md_curation::content_processor::include::seeker::JsIncludeBlock) -> JsIncludeBlock {
  JsIncludeBlock { inner: b.clone() }
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (content, replacer, recursive=false, url_pattern=None, title_pattern=None, require_url=false, collapse_blank_lines=false, skip_fenced_code=true))]
fn inc_replace_js_includes(
  content: &str,
  replacer: &Bound<'_, PyAny>,
  recursive: bool,
  url_pattern: Option<&str>,
  title_pattern: Option<&str>,
  require_url: bool,
  collapse_blank_lines: bool,
  skip_fenced_code: bool,
) -> PyResult<String> {
  let repl_clone = replacer.clone().unbind();
  let repl_fn = |block: &md_curation::content_processor::include::seeker::JsIncludeBlock| -> Option<String> {
    Python::attach(|py| {
      let py_block = js_block_to_py(block).into_pyobject(py).ok()?;
      let r = repl_clone.call1(py, (py_block,)).ok()?;
      if r.is_none(py) {
        None
      } else {
        r.extract::<String>(py).ok()
      }
    })
  };
  conv(md_curation::content_processor::include::transformer::replace_js_includes(
    content,
    &repl_fn,
    recursive,
    url_pattern,
    title_pattern,
    require_url,
    collapse_blank_lines,
    skip_fenced_code,
  ))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (content, url_pattern=None, title_pattern=None, recursive=false, require_url=false, collapse_blank_lines=true, skip_fenced_code=true))]
fn inc_strip_js_includes(
  content: &str,
  url_pattern: Option<&str>,
  title_pattern: Option<&str>,
  recursive: bool,
  require_url: bool,
  collapse_blank_lines: bool,
  skip_fenced_code: bool,
) -> PyResult<String> {
  conv(md_curation::content_processor::include::transformer::strip_js_includes(
    content,
    url_pattern,
    title_pattern,
    recursive,
    require_url,
    collapse_blank_lines,
    skip_fenced_code,
  ))
}

#[pyfunction]
#[pyo3(signature = (md_file, transformer, dry_run=false))]
fn inc_transform_include_lines(md_file: &Bound<'_, PyAny>, transformer: &Bound<'_, PyAny>, dry_run: bool) -> PyResult<()> {
  let trans_clone = transformer.clone().unbind();
  let trans_fn = |block: &md_curation::content_processor::include::seeker::JsIncludeBlock| -> Option<String> {
    Python::attach(|py| {
      let py_block = js_block_to_py(block).into_pyobject(py).ok()?;
      let r = trans_clone.call1(py, (py_block,)).ok()?;
      if r.is_none(py) {
        None
      } else {
        r.extract::<String>(py).ok()
      }
    })
  };
  let mf = md_file.cast::<MdFile>()?;
  let mut guard = mf.borrow_mut();
  conv(md_curation::content_processor::include::transformer::transform_include_lines(&mut guard.inner, &trans_fn, dry_run))
}

#[pyfunction]
fn inc_fix_rel_urls(content: &str, from_path: &str, to_path: &str) -> PyResult<String> {
  conv(md_curation::content_processor::include::transformer::fix_rel_urls(content, from_path, to_path))
}

#[pyfunction]
#[pyo3(signature = (content, details_pattern=None, detail_content_pattern=None, summary_prefix=""))]
fn inc_filter_details_by_pattern(
  content: &str,
  details_pattern: Option<&str>,
  detail_content_pattern: Option<&str>,
  summary_prefix: &str,
) -> PyResult<String> {
  conv(md_curation::content_processor::include::transformer::filter_details_by_pattern(content, details_pattern, detail_content_pattern, summary_prefix))
}

#[pyfunction]
#[pyo3(signature = (content, skip_fenced_code=true))]
fn inc_find_js_include_divs(content: &str, skip_fenced_code: bool) -> PyResult<Vec<(usize, usize, usize, usize, usize, String)>> {
  conv(md_curation::content_processor::include::transformer::find_js_include_divs(content, skip_fenced_code))
    .map(|divs| divs.into_iter().map(|d| (d.start, d.open_end, d.body_start, d.body_end, d.end, d.open_tag)).collect())
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (content, container_file_path, url_filter=None, hugo_base_dir="/home/vvasuki/gitland/vishvAsa", only_if_prefilled=false, only_if_empty=false, skip_fenced_code=true))]
fn inc_surgical_prefill_content(
  py: Python<'_>,
  content: &str,
  container_file_path: &str,
  url_filter: Option<Py<PyAny>>,
  hugo_base_dir: &str,
  only_if_prefilled: bool,
  only_if_empty: bool,
  skip_fenced_code: bool,
) -> PyResult<(String, usize)> {
  let owned = url_filter_from_py(py, &url_filter);
  let filter_ref = owned.as_ref().map(url_filter_ref);
  conv(md_curation::content_processor::include::transformer::surgical_prefill_content(
    content,
    container_file_path,
    filter_ref.as_ref(),
    hugo_base_dir,
    only_if_prefilled,
    only_if_empty,
    skip_fenced_code,
  ))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (dir_path, url_filter=None, file_name_filter=None, hugo_base_dir="/home/vvasuki/gitland/vishvAsa", only_if_prefilled=false, only_if_empty=false, dry_run=false))]
fn inc_surgical_prefill_includes(
  py: Python<'_>,
  dir_path: &str,
  url_filter: Option<Py<PyAny>>,
  file_name_filter: Option<Py<PyAny>>,
  hugo_base_dir: &str,
  only_if_prefilled: bool,
  only_if_empty: bool,
  dry_run: bool,
) -> PyResult<()> {
  let owned = url_filter_from_py(py, &url_filter);
  let filter_ref = owned.as_ref().map(url_filter_ref);
  let fn_filter = path_filter_from_py(py, &file_name_filter);
  conv(md_curation::content_processor::include::transformer::surgical_prefill_includes(
    dir_path,
    filter_ref.as_ref(),
    fn_filter.as_deref(),
    hugo_base_dir,
    only_if_prefilled,
    only_if_empty,
    dry_run,
  ))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (dir_paths, changed_file_paths, hugo_base_dir="/home/vvasuki/gitland/vishvAsa", exclude_path_substrings=None, skip_sources_with_empty_includes=true, only_if_prefilled=false, require_balanced_tags=true, max_passes=6, dry_run=false))]
fn inc_surgical_prefill_transitive(
  dir_paths: &Bound<'_, PyAny>,
  changed_file_paths: &Bound<'_, PyAny>,
  hugo_base_dir: &str,
  exclude_path_substrings: Option<Vec<String>>,
  skip_sources_with_empty_includes: bool,
  only_if_prefilled: bool,
  require_balanced_tags: bool,
  max_passes: usize,
  dry_run: bool,
) -> PyResult<Vec<String>> {
  let paths = dir_paths_from_py(dir_paths)?;
  let changed: Vec<String> = if let Ok(list) = changed_file_paths.cast::<PyList>() {
    list.iter().map(|item| path_to_string(&item)).collect()
  } else {
    vec![path_to_string(changed_file_paths)]
  };
  let subs_owned: Vec<String> = exclude_path_substrings.unwrap_or_default();
  let sub_refs: Vec<&str> = subs_owned.iter().map(|s| s.as_str()).collect();
  conv(md_curation::content_processor::include::transformer::surgical_prefill_transitive(
    &paths,
    &changed,
    hugo_base_dir,
    &sub_refs,
    skip_sources_with_empty_includes,
    only_if_prefilled,
    require_balanced_tags,
    max_passes,
    dry_run,
  ))
  .map(|set| set.into_iter().collect())
}

fn deinclude_title_from_py(py: Python<'_>, title: &Option<Py<PyAny>>) -> (Option<String>, Option<Box<dyn Fn(&str, &str, &str) -> Option<String>>>) {
  // Returns (fixed_title, callable_box). None fixed + no callable = Default;
  // Some("") is an explicit empty title (no wrapper), matching Python semantics.
  match title {
    None => (None, None),
    Some(o) => Python::attach(|py| {
      let bound = o.bind(py);
      if bound.is_none() {
        (None, None)
      } else if bound.is_callable() {
        let oc = o.clone_ref(py);
        let f: Box<dyn Fn(&str, &str, &str) -> Option<String>> = Box::new(move |url: &str, open_tag: &str, default_title: &str| -> Option<String> {
          Python::attach(|py| {
            let r = oc.call1(py, (url, open_tag, default_title)).ok()?;
            if r.is_none(py) {
              None
            } else {
              r.extract::<String>(py).ok()
            }
          })
        });
        (None, Some(f))
      } else if let Ok(s) = bound.extract::<String>() {
        (Some(s), None)
      } else {
        (None, None)
      }
    }),
  }
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (content, container_file_path, url_filter=None, prefill=true, title=None, preserve_open_state=true, hugo_base_dir="/home/vvasuki/gitland/vishvAsa", skip_fenced_code=true))]
fn inc_deinclude_content(
  py: Python<'_>,
  content: &str,
  container_file_path: &str,
  url_filter: Option<Py<PyAny>>,
  prefill: bool,
  title: Option<Py<PyAny>>,
  preserve_open_state: bool,
  hugo_base_dir: &str,
  skip_fenced_code: bool,
) -> PyResult<(String, Vec<String>)> {
  use md_curation::content_processor::include::transformer::DeincludeTitle;
  let owned = url_filter_from_py(py, &url_filter);
  let filter_ref = owned.as_ref().map(url_filter_ref);
  let (fixed, callable) = deinclude_title_from_py(py, &title);
  let title_ref = if let Some(f) = &callable {
    DeincludeTitle::Callable(f.as_ref())
  } else if let Some(s) = &fixed {
    DeincludeTitle::Fixed(s.as_str())
  } else {
    DeincludeTitle::Default
  };
  conv(md_curation::content_processor::include::transformer::deinclude_content(
    content,
    container_file_path,
    filter_ref.as_ref(),
    prefill,
    &title_ref,
    preserve_open_state,
    hugo_base_dir,
    skip_fenced_code,
  ))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (dir_path, url_filter=None, file_name_filter=None, file_pattern="**/*.md", prefill=true, title=None, preserve_open_state=true, delete_included_files=true, reference_check_roots=None, require_balanced_tags=true, hugo_base_dir="/home/vvasuki/gitland/vishvAsa", dry_run=false))]
fn inc_deinclude(
  py: Python<'_>,
  dir_path: &str,
  url_filter: Option<Py<PyAny>>,
  file_name_filter: Option<Py<PyAny>>,
  file_pattern: &str,
  prefill: bool,
  title: Option<Py<PyAny>>,
  preserve_open_state: bool,
  delete_included_files: bool,
  reference_check_roots: Option<Bound<'_, PyAny>>,
  require_balanced_tags: bool,
  hugo_base_dir: &str,
  dry_run: bool,
) -> PyResult<Py<PyAny>> {
  use md_curation::content_processor::include::transformer::DeincludeTitle;
  let owned = url_filter_from_py(py, &url_filter);
  let filter_ref = owned.as_ref().map(url_filter_ref);
  let fn_filter = path_filter_from_py(py, &file_name_filter);
  let roots: Option<Vec<String>> = match &reference_check_roots {
    None => None,
    Some(v) if v.is_none() => None,
    Some(v) => Some(dir_paths_from_py(v)?),
  };
  let (fixed, callable) = deinclude_title_from_py(py, &title);
  let title_ref = if let Some(f) = &callable {
    DeincludeTitle::Callable(f.as_ref())
  } else if let Some(s) = &fixed {
    DeincludeTitle::Fixed(s.as_str())
  } else {
    DeincludeTitle::Default
  };
  let report = conv(md_curation::content_processor::include::transformer::deinclude(
    dir_path,
    filter_ref.as_ref(),
    fn_filter.as_deref(),
    file_pattern,
    prefill,
    &title_ref,
    preserve_open_state,
    delete_included_files,
    roots.as_deref(),
    require_balanced_tags,
    hugo_base_dir,
    dry_run,
  ))?;
  let dict = PyDict::new(py);
  let to_set = |items: &std::collections::HashSet<String>| -> PyResult<Py<PyAny>> {
    let set = pyo3::types::PySet::new(py, items.iter())?;
    Ok(set.into_py_any(py).expect("into_py_any"))
  };
  dict.set_item("updated_files", to_set(&report.updated_files)?)?;
  dict.set_item("deleted_files", to_set(&report.deleted_files)?)?;
  dict.set_item("retained_referenced_files", to_set(&report.retained_referenced_files)?)?;
  Ok(dict.into_py_any(py).expect("into_py_any"))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (dir_path, file_name_filter=None, dry_run=false, hugo_base_dir="/home/vvasuki/gitland/vishvAsa", dynamic_loading=true, h1_level_offset=0))]
fn inc_prefill_includes(
  py: Python<'_>,
  dir_path: &str,
  file_name_filter: Option<Py<PyAny>>,
  dry_run: bool,
  hugo_base_dir: &str,
  dynamic_loading: bool,
  h1_level_offset: i64,
) -> PyResult<()> {
  let fn_filter = path_filter_from_py(py, &file_name_filter);
  conv(md_curation::content_processor::include::transformer::prefill_includes(
    dir_path,
    fn_filter.as_deref(),
    dry_run,
    hugo_base_dir,
    dynamic_loading,
    h1_level_offset,
  ))
}

// ---------- ocr_helper bindings ----------

fn ocr_scramble_to_py(py: Python<'_>, s: &md_curation::content_processor::ocr_helper::VerticalLineScramble) -> PyResult<Py<PyAny>> {
  let d = PyDict::new(py);
  d.set_item("line", s.line)?;
  d.set_item("kind", &s.kind)?;
  d.set_item("match", &s.r#match)?;
  d.set_item("context", &s.context)?;
  Ok(d.into_py_any(py).expect("into_py_any"))
}

fn ocr_proofread_report_to_py(py: Python<'_>, r: &md_curation::content_processor::ocr_helper::ProofreadReport, include_proofreaders: bool) -> PyResult<Py<PyAny>> {
  use md_curation::content_processor::ocr_helper::PageOrderIssue;
  let d = PyDict::new(py);
  d.set_item("chars", r.chars)?;
  d.set_item("has_llm_proofreading_state", r.has_llm_proofreading_state)?;
  d.set_item("found_pages", &r.found_pages)?;
  d.set_item("missing_pages", &r.missing_pages)?;
  d.set_item("duplicate_pages", &r.duplicate_pages)?;
  let ooo: Vec<Py<PyAny>> = r
    .out_of_order_pages
    .iter()
    .map(|i| match i {
      PageOrderIssue::Number(n) => n.into_py_any(py).expect("into_py_any"),
      PageOrderIssue::Text(t) => t.into_py_any(py).expect("into_py_any"),
    })
    .collect();
  d.set_item("out_of_order_pages", ooo)?;
  d.set_item("unspaced_page_markers", &r.unspaced_page_markers)?;
  d.set_item("fn_refs", r.fn_refs)?;
  d.set_item("fn_defs", r.fn_defs)?;
  d.set_item("duplicate_defs", &r.duplicate_defs)?;
  d.set_item("missing_defs", &r.missing_defs)?;
  d.set_item("orphan_defs", &r.orphan_defs)?;
  d.set_item("duplicate_fn_prefixes", &r.duplicate_fn_prefixes)?;
  d.set_item("self_identical_corrections", &r.self_identical_corrections)?;
  d.set_item("both_empty_corrections", &r.both_empty_corrections)?;
  d.set_item("empty_right_corrections", &r.empty_right_corrections)?;
  d.set_item("inner_bracket_corrections", &r.inner_bracket_corrections)?;
  d.set_item("multi_pipe_corrections", &r.multi_pipe_corrections)?;
  d.set_item("nested_marker_corrections", &r.nested_marker_corrections)?;
  d.set_item("unclosed_brackets", &r.unclosed_brackets)?;
  d.set_item("illegible_spans", &r.illegible_spans)?;
  d.set_item("unbracketed_pipes", &r.unbracketed_pipes)?;
  d.set_item("leftover_tags", &r.leftover_tags)?;
  d.set_item("flags", &r.flags)?;
  d.set_item("html_tags", &r.html_tags)?;
  d.set_item("odd_asterisk_paragraphs", &r.odd_asterisk_paragraphs)?;
  if let Some(hi) = &r.heading_issues {
    d.set_item("heading_issues", hi)?;
  }
  if let Some(scrambles) = &r.vertical_line_scrambles {
    let items: Vec<Py<PyAny>> = scrambles.iter().map(|s| ocr_scramble_to_py(py, s)).collect::<PyResult<Vec<Py<PyAny>>>>()?;
    d.set_item("vertical_line_scrambles", items)?;
  }
  if include_proofreaders {
    d.set_item("proofreaders", &r.proofreaders)?;
  }
  d.set_item("ok", r.ok)?;
  Ok(d.into_py_any(py).expect("into_py_any"))
}

fn ocr_hygiene_report_to_py(py: Python<'_>, r: &md_curation::content_processor::ocr_helper::HygieneReport) -> PyResult<Py<PyAny>> {
  let d = PyDict::new(py);
  let nd: Vec<Py<PyAny>> = r
    .non_dev_indic
    .iter()
    .map(|h| {
      let hd = PyDict::new(py);
      hd.set_item("line", h.line).ok();
      hd.set_item("char", &h.ch).ok();
      hd.set_item("context", &h.context).ok();
      hd.into_py_any(py).expect("into_py_any")
    })
    .collect();
  d.set_item("non_dev_indic", nd)?;
  let um: Vec<Py<PyAny>> = r
    .uncertain_markers
    .iter()
    .map(|h| {
      let hd = PyDict::new(py);
      hd.set_item("line", h.line).ok();
      hd.set_item("marker", &h.marker).ok();
      hd.set_item("context", &h.context).ok();
      hd.into_py_any(py).expect("into_py_any")
    })
    .collect();
  d.set_item("uncertain_markers", um)?;
  let lt: Vec<Py<PyAny>> = r
    .long_tokens
    .iter()
    .map(|h| {
      let hd = PyDict::new(py);
      hd.set_item("line", h.line).ok();
      hd.set_item("token", &h.token).ok();
      hd.into_py_any(py).expect("into_py_any")
    })
    .collect();
  d.set_item("long_tokens", lt)?;
  d.set_item("ok", r.ok)?;
  Ok(d.into_py_any(py).expect("into_py_any"))
}

fn ocr_str_list_arg(arg: &Option<Bound<'_, PyAny>>) -> Option<Vec<String>> {
  match arg {
    None => None,
    Some(v) if v.is_none() => None,
    Some(v) => {
      if let Ok(list) = v.cast::<PyList>() {
        Some(list.iter().map(|i| path_to_string(&i)).collect())
      } else if let Ok(tup) = v.cast::<PyTuple>() {
        Some(tup.iter().map(|i| path_to_string(&i)).collect())
      } else {
        Some(vec![path_to_string(v)])
      }
    }
  }
}

fn ocr_digit_map_arg(arg: &Option<Bound<'_, PyAny>>) -> Option<std::collections::HashMap<char, String>> {
  let v = arg.as_ref()?;
  if v.is_none() {
    return None;
  }
  let d = v.cast::<PyDict>().ok()?;
  let mut map = std::collections::HashMap::new();
  for (k, val) in d.iter() {
    let ks = path_to_string(&k);
    if let Some(ch) = ks.chars().next() {
      map.insert(ch, path_to_string(&val));
    }
  }
  Some(map)
}

#[pyfunction]
#[pyo3(signature = (dir_path, regex_filter="\\[\\[[^\\|]+\\|(.+?)\\]\\]", regex_min=5, hyphenated_min=20))]
fn ocr_get_gemini_flash_mangled_sanskrit_files(dir_path: &str, regex_filter: &str, regex_min: i64, hyphenated_min: i64) -> PyResult<Vec<String>> {
  conv(md_curation::content_processor::ocr_helper::get_gemini_flash_mangled_sanskrit_files(std::path::Path::new(dir_path), regex_filter, regex_min, hyphenated_min))
}

#[pyfunction]
fn ocr_fix_iast_for_pdfs(text: &str) -> String { md_curation::content_processor::ocr_helper::fix_iast_for_pdfs(text) }
#[pyfunction]
fn ocr_fix_shuunya_ansvaaras(text: &str) -> String { md_curation::content_processor::ocr_helper::fix_shuunya_ansvaaras(text) }
#[pyfunction]
#[pyo3(signature = (text, new_line_substitute="\\n\\n"))]
fn ocr_fix_google_ocr_devanaagarii(text: &str, new_line_substitute: &str) -> String { md_curation::content_processor::ocr_helper::fix_google_ocr_devanaagarii(text, new_line_substitute) }
#[pyfunction]
fn ocr_fix_mid_shloka_empty_lines(text: &str) -> String { md_curation::content_processor::ocr_helper::fix_mid_shloka_empty_lines(text) }
#[pyfunction]
fn ocr_fix_dandas(text: &str) -> String { md_curation::content_processor::ocr_helper::fix_dandas(text) }
#[pyfunction]
fn ocr_fix_tables(text: &str) -> String { md_curation::content_processor::ocr_helper::fix_tables(text) }
#[pyfunction]
fn ocr_misc_manipravaala_typos(text: &str) -> String { md_curation::content_processor::ocr_helper::misc_manipravaala_typos(text) }
#[pyfunction]
#[pyo3(signature = (text, strict=false))]
fn ocr_misc_sanskrit_typos(text: &str, strict: bool) -> String { md_curation::content_processor::ocr_helper::misc_sanskrit_typos(text, strict) }
#[pyfunction]
fn ocr_fix_line_end_dashes(text: &str) -> String { md_curation::content_processor::ocr_helper::fix_line_end_dashes(text) }
#[pyfunction]
fn ocr_fix_avagraha_quotations(text: &str) -> String { md_curation::content_processor::ocr_helper::fix_avagraha_quotations(text) }
#[pyfunction]
fn ocr_fix_hyphenation(text: &str) -> String { md_curation::content_processor::ocr_helper::fix_hyphenation(text) }
#[pyfunction]
fn ocr_fix_gemini_flash_errors(text: &str) -> String { md_curation::content_processor::ocr_helper::fix_gemini_flash_errors(text) }
#[pyfunction]
fn ocr_replace_casewise(text: &str, pattern: &str, replacement: &str) -> String { md_curation::content_processor::ocr_helper::replace_casewise(text, pattern, replacement) }
#[pyfunction]
fn ocr_fix_google_ocr_iast_iso(text: &str) -> String { md_curation::content_processor::ocr_helper::fix_google_ocr_iast_iso(text) }
#[pyfunction]
fn ocr_strip_word_continuation_dashes(text: &str) -> String { md_curation::content_processor::ocr_helper::strip_word_continuation_dashes(text) }
#[pyfunction]
fn ocr_fix_typos_with_rules(text: &str, rules: Vec<(String, String)>) -> String { md_curation::content_processor::ocr_helper::fix_typos_with_rules(text, &rules) }
#[pyfunction]
fn ocr_load_ocr_typos(path: &str) -> PyResult<Vec<(String, String)>> { conv(md_curation::content_processor::ocr_helper::load_ocr_typos(std::path::Path::new(path))) }
#[pyfunction]
fn ocr_fix_typos(text: &str) -> PyResult<String> { conv(md_curation::content_processor::ocr_helper::fix_typos(text)) }
#[pyfunction]
fn ocr_fix_typos_with_tsv(text: &str, path: &str) -> PyResult<String> { conv(md_curation::content_processor::ocr_helper::fix_typos_with_tsv(text, std::path::Path::new(path))) }
#[pyfunction]
fn ocr_fix_foxit(text: &str) -> String { md_curation::content_processor::ocr_helper::fix_foxit(text) }
#[pyfunction]
fn ocr_fix_poppler_ocular(text: &str) -> String { md_curation::content_processor::ocr_helper::fix_poppler_ocular(text) }
#[pyfunction]
fn ocr_fix_dangling_maatraas(text: &str) -> String { md_curation::content_processor::ocr_helper::fix_dangling_maatraas(text) }
#[pyfunction]
fn ocr_fix_pandoc_md(text: &str) -> String { md_curation::content_processor::ocr_helper::fix_pandoc_md(text) }

#[pyfunction]
fn ocr_strip_llm_proofreading_state(text: &str) -> (String, Option<String>) {
  md_curation::content_processor::ocr_helper::strip_llm_proofreading_state(text)
}
#[pyfunction]
fn ocr_set_llm_proofreading_state_in_text(content: &str, state_text: &str) -> (String, String) {
  md_curation::content_processor::ocr_helper::set_llm_proofreading_state_in_text(content, state_text)
}
#[pyfunction]
fn ocr_get_llm_proofreading_state_from_text(text: &str) -> Option<String> {
  md_curation::content_processor::ocr_helper::get_llm_proofreading_state_from_text(text)
}
#[pyfunction]
fn ocr_get_llm_proofreading_state_path(path: &str) -> PyResult<Option<String>> {
  conv(md_curation::content_processor::ocr_helper::get_llm_proofreading_state(std::path::Path::new(path)))
}
#[pyfunction]
#[pyo3(signature = (path, state_text, dry_run=false))]
fn ocr_set_llm_proofreading_state_path(path: &str, state_text: &str, dry_run: bool) -> PyResult<String> {
  conv(md_curation::content_processor::ocr_helper::set_llm_proofreading_state(std::path::Path::new(path), state_text, dry_run))
}
#[pyfunction]
#[pyo3(signature = (path, dry_run=false))]
fn ocr_remove_llm_proofreading_state_path(path: &str, dry_run: bool) -> PyResult<bool> {
  conv(md_curation::content_processor::ocr_helper::remove_llm_proofreading_state(std::path::Path::new(path), dry_run))
}
#[pyfunction]
fn ocr_complete_llm_proofreading_in_text(raw: &str, proofreader_name: &str) -> PyResult<String> {
  conv(md_curation::content_processor::ocr_helper::complete_llm_proofreading_in_text(raw, proofreader_name))
}
#[pyfunction]
#[pyo3(signature = (path, proofreader_name, dry_run=false))]
fn ocr_complete_llm_proofreading_path(path: &str, proofreader_name: &str, dry_run: bool) -> PyResult<()> {
  conv(md_curation::content_processor::ocr_helper::complete_llm_proofreading(std::path::Path::new(path), proofreader_name, dry_run))
}

#[pyfunction]
#[pyo3(signature = (raw, extra_watermarks=None, strip_asterisks=true, strip_headings=true, escape_brackets_and_pipes=true, unwrap_latin_hyphens=true))]
fn ocr_clean_raw_ocr_for_ingest(
  raw: &str,
  extra_watermarks: Option<Bound<'_, PyAny>>,
  strip_asterisks: bool,
  strip_headings: bool,
  escape_brackets_and_pipes: bool,
  unwrap_latin_hyphens: bool,
) -> String {
  let extras = ocr_str_list_arg(&extra_watermarks).unwrap_or_default();
  let mut opts = md_curation::content_processor::ocr_helper::RawOcrIngestCleanOptions::with_extra_watermarks(&extras);
  opts.strip_asterisks = strip_asterisks;
  opts.strip_headings = strip_headings;
  opts.escape_brackets_and_pipes = escape_brackets_and_pipes;
  opts.unwrap_latin_hyphens = unwrap_latin_hyphens;
  md_curation::content_processor::ocr_helper::clean_raw_ocr_for_ingest(raw, &opts)
}

#[pyfunction]
#[pyo3(signature = (done_summary="", pending_summary=""))]
fn ocr_format_pending_todo_block(done_summary: &str, pending_summary: &str) -> String {
  md_curation::content_processor::ocr_helper::format_pending_todo_block(done_summary, pending_summary)
}

#[pyfunction]
fn ocr_strip_pending_todo(text: &str) -> (String, Option<String>) {
  md_curation::content_processor::ocr_helper::strip_pending_todo(text)
}

#[pyfunction]
#[pyo3(signature = (content, done_summary="", pending_summary=""))]
fn ocr_set_pending_todo_in_text(content: &str, done_summary: &str, pending_summary: &str) -> (String, String) {
  md_curation::content_processor::ocr_helper::set_pending_todo_in_text(content, done_summary, pending_summary)
}

#[pyfunction]
#[pyo3(signature = (path, done_summary="", pending_summary="", dry_run=false))]
fn ocr_set_pending_todo_path(path: &str, done_summary: &str, pending_summary: &str, dry_run: bool) -> PyResult<String> {
  conv(md_curation::content_processor::ocr_helper::set_pending_todo(
    std::path::Path::new(path),
    done_summary,
    pending_summary,
    dry_run,
  ))
}

#[pyfunction]
#[pyo3(signature = (path, dry_run=false))]
fn ocr_remove_pending_todo_path(path: &str, dry_run: bool) -> PyResult<bool> {
  conv(md_curation::content_processor::ocr_helper::remove_pending_todo(
    std::path::Path::new(path),
    dry_run,
  ))
}

#[pyfunction]
fn ocr_convert_legacy_pending_todo_blockquotes(text: &str) -> (String, usize) {
  md_curation::content_processor::ocr_helper::convert_legacy_pending_todo_blockquotes(text)
}

#[pyfunction]
#[pyo3(signature = (path, item_name, note, dry_run=false))]
fn ocr_add_index_pending_todo_path(path: &str, item_name: &str, note: &str, dry_run: bool) -> PyResult<bool> {
  conv(md_curation::content_processor::ocr_helper::add_index_pending_todo(
    std::path::Path::new(path),
    item_name,
    note,
    dry_run,
  ))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (text, expected_pages=None, ignore_html_tags=None, check_headings=false, ignore_unspaced_page_markers=false, strict_markers=false, check_vertical_scrambles=false))]
fn ocr_validate_proofread_markdown(
  py: Python<'_>,
  text: &str,
  expected_pages: Option<Bound<'_, PyAny>>,
  ignore_html_tags: Option<Bound<'_, PyAny>>,
  check_headings: bool,
  ignore_unspaced_page_markers: bool,
  strict_markers: bool,
  check_vertical_scrambles: bool,
) -> PyResult<Py<PyAny>> {
  let opts = md_curation::content_processor::ocr_helper::ValidateOptions {
    expected_pages: ocr_str_list_arg(&expected_pages),
    ignore_html_tags: ocr_str_list_arg(&ignore_html_tags).unwrap_or_default(),
    check_headings,
    ignore_unspaced_page_markers,
    strict_markers,
    check_vertical_scrambles,
  };
  let report = md_curation::content_processor::ocr_helper::validate_proofread_markdown(text, &opts);
  ocr_proofread_report_to_py(py, &report, false)
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (dir_path, ignore_html_tags=None, check_headings=false, ignore_unspaced_page_markers=false, strict_markers=false, check_vertical_scrambles=false, include_index_files=false, skip_dir_names=None))]
fn ocr_audit_proofread_dir(
  py: Python<'_>,
  dir_path: &str,
  ignore_html_tags: Option<Bound<'_, PyAny>>,
  check_headings: bool,
  ignore_unspaced_page_markers: bool,
  strict_markers: bool,
  check_vertical_scrambles: bool,
  include_index_files: bool,
  skip_dir_names: Option<Bound<'_, PyAny>>,
) -> PyResult<Py<PyAny>> {
  let opts = md_curation::content_processor::ocr_helper::AuditProofreadOptions {
    ignore_html_tags: ocr_str_list_arg(&ignore_html_tags).unwrap_or_else(|| vec!["details".into(), "summary".into(), "img".into(), "br".into()]),
    check_headings,
    ignore_unspaced_page_markers,
    strict_markers,
    check_vertical_scrambles,
    include_index_files,
    skip_dir_names: ocr_str_list_arg(&skip_dir_names).unwrap_or_else(|| vec!["local".into()]),
  };
  let reports = conv(md_curation::content_processor::ocr_helper::audit_proofread_dir(std::path::Path::new(dir_path), &opts))?;
  let dict = PyDict::new(py);
  for (name, report) in &reports {
    dict.set_item(name, ocr_proofread_report_to_py(py, report, true)?)?;
  }
  Ok(dict.into_py_any(py).expect("into_py_any"))
}

#[pyfunction]
#[pyo3(signature = (dir_path, expected_start=None, expected_end=None, include_index_files=false, skip_dir_names=None))]
fn ocr_audit_cross_file_pages(
  py: Python<'_>,
  dir_path: &str,
  expected_start: Option<i64>,
  expected_end: Option<i64>,
  include_index_files: bool,
  skip_dir_names: Option<Bound<'_, PyAny>>,
) -> PyResult<Py<PyAny>> {
  let opts = md_curation::content_processor::ocr_helper::AuditCrossFileOptions {
    expected_start,
    expected_end,
    include_index_files,
    skip_dir_names: ocr_str_list_arg(&skip_dir_names).unwrap_or_else(|| vec!["local".into()]),
  };
  let report = conv(md_curation::content_processor::ocr_helper::audit_cross_file_pages(std::path::Path::new(dir_path), &opts))?;
  let d = PyDict::new(py);
  d.set_item("ok", report.ok)?;
  d.set_item("first_page", report.first_page)?;
  d.set_item("last_page", report.last_page)?;
  d.set_item("total_pages", report.total_pages)?;
  d.set_item("missing_pages", &report.missing_pages)?;
  let dup = PyDict::new(py);
  for (k, v) in &report.duplicate_pages {
    dup.set_item(*k, v)?;
  }
  d.set_item("duplicate_pages", dup)?;
  d.set_item("out_of_order_files", &report.out_of_order_files)?;
  let ranges = PyDict::new(py);
  for (k, v) in &report.file_ranges {
    match v {
      Some((a, b)) => {
        let t = pyo3::types::PyTuple::new(py, [a.into_py_any(py).expect("into_py_any"), b.into_py_any(py).expect("into_py_any")])?;
        ranges.set_item(k, t)?;
      }
      None => {
        ranges.set_item(k, py.None())?;
      }
    }
  }
  d.set_item("file_ranges", ranges)?;
  Ok(d.into_py_any(py).expect("into_py_any"))
}

#[pyfunction]
#[pyo3(signature = (text, skip_mulam=true, min_long_word_len=38))]
fn ocr_scan_sanskrit_markdown_hygiene(py: Python<'_>, text: &str, skip_mulam: bool, min_long_word_len: usize) -> PyResult<Py<PyAny>> {
  let opts = md_curation::content_processor::ocr_helper::HygieneOptions { skip_mulam, min_long_word_len };
  let report = md_curation::content_processor::ocr_helper::scan_sanskrit_markdown_hygiene(text, &opts);
  ocr_hygiene_report_to_py(py, &report)
}

#[pyfunction]
#[pyo3(signature = (dir_path, skip_mulam=true, min_long_word_len=38, include_index_files=false, skip_dir_names=None))]
fn ocr_audit_sanskrit_markdown_hygiene_dir(
  py: Python<'_>,
  dir_path: &str,
  skip_mulam: bool,
  min_long_word_len: usize,
  include_index_files: bool,
  skip_dir_names: Option<Bound<'_, PyAny>>,
) -> PyResult<Py<PyAny>> {
  let opts = md_curation::content_processor::ocr_helper::HygieneDirOptions {
    skip_mulam,
    min_long_word_len,
    include_index_files,
    skip_dir_names: ocr_str_list_arg(&skip_dir_names).unwrap_or_else(|| vec!["local".into()]),
  };
  let reports = conv(md_curation::content_processor::ocr_helper::audit_sanskrit_markdown_hygiene_dir(std::path::Path::new(dir_path), &opts))?;
  let dict = PyDict::new(py);
  for (name, report) in &reports {
    dict.set_item(name, ocr_hygiene_report_to_py(py, report)?)?;
  }
  Ok(dict.into_py_any(py).expect("into_py_any"))
}

#[pyfunction]
fn ocr_find_vertical_line_scrambles(py: Python<'_>, text: &str) -> PyResult<Vec<Py<PyAny>>> {
  md_curation::content_processor::ocr_helper::find_vertical_line_scrambles(text)
    .iter()
    .map(|s| ocr_scramble_to_py(py, s))
    .collect()
}

#[pyfunction]
fn ocr_detect_faux_bold_stuttering(py: Python<'_>, text: &str) -> PyResult<Py<PyAny>> {
  let r = md_curation::content_processor::ocr_helper::detect_faux_bold_stuttering(text);
  let d = PyDict::new(py);
  d.set_item("has_stuttering", r.has_stuttering)?;
  d.set_item("punct_repeats", &r.punct_repeats)?;
  d.set_item("token_repeats", &r.token_repeats)?;
  d.set_item("phrase_repeats", &r.phrase_repeats)?;
  d.set_item("broken_deva_wraps", &r.broken_deva_wraps)?;
  Ok(d.into_py_any(py).expect("into_py_any"))
}

#[pyfunction]
#[pyo3(signature = (text, fix_deva_wraps=true))]
fn ocr_clean_faux_bold_stuttering(text: &str, fix_deva_wraps: bool) -> String {
  md_curation::content_processor::ocr_helper::clean_faux_bold_stuttering(text, fix_deva_wraps)
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (text, min_chars_per_page=80, allow_cjk_or_arabic=false, max_stray_script_chars=3, soft_cap_ratio=0.2))]
fn ocr_assess_ocr_quality(
  py: Python<'_>,
  text: &str,
  min_chars_per_page: usize,
  allow_cjk_or_arabic: bool,
  max_stray_script_chars: usize,
  soft_cap_ratio: f64,
) -> PyResult<Py<PyAny>> {
  let opts = md_curation::content_processor::ocr_helper::AssessOcrOptions {
    min_chars_per_page,
    allow_cjk_or_arabic,
    max_stray_script_chars,
    soft_cap_ratio,
  };
  let r = md_curation::content_processor::ocr_helper::assess_ocr_quality(text, &opts);
  let d = PyDict::new(py);
  d.set_item("total_pages", r.total_pages)?;
  let flagged: Vec<Py<PyAny>> = r
    .flagged_pages
    .iter()
    .map(|p| {
      let pd = PyDict::new(py);
      pd.set_item("page", &p.page).ok();
      pd.set_item("reasons", &p.reasons).ok();
      pd.into_py_any(py).expect("into_py_any")
    })
    .collect();
  d.set_item("flagged_pages", flagged)?;
  d.set_item("flagged_count", r.flagged_count)?;
  d.set_item("flagged_ratio", r.flagged_ratio)?;
  d.set_item("local_vision_soft_cap", r.local_vision_soft_cap)?;
  d.set_item("exceeds_soft_cap", r.exceeds_soft_cap)?;
  d.set_item("recommendation", &r.recommendation)?;
  Ok(d.into_py_any(py).expect("into_py_any"))
}

#[pyfunction]
fn ocr_normalize_ocr_line(line: &str) -> String { md_curation::content_processor::ocr_helper::normalize_ocr_line(line) }

#[pyfunction]
fn ocr_longest_increasing_page_sequence(candidates: Vec<(i64, i64)>) -> Vec<(i64, i64)> {
  md_curation::content_processor::ocr_helper::longest_increasing_page_sequence(&candidates)
}

#[pyfunction]
#[pyo3(signature = (line, book_running_headers=None, topic_running_headers=None, header_slop=12))]
fn ocr_is_running_header_line(
  line: &str,
  book_running_headers: Option<Bound<'_, PyAny>>,
  topic_running_headers: Option<Bound<'_, PyAny>>,
  header_slop: usize,
) -> bool {
  let book_owned = ocr_str_list_arg(&book_running_headers).unwrap_or_default();
  let topic_owned = ocr_str_list_arg(&topic_running_headers).unwrap_or_default();
  md_curation::content_processor::ocr_helper::is_running_header_line(line, &book_owned, &topic_owned, header_slop)
}

#[pyfunction]
#[pyo3(signature = (line, book_running_headers=None, max_affix_slop=10))]
fn ocr_strip_running_header_affix(
  line: &str,
  book_running_headers: Option<Bound<'_, PyAny>>,
  max_affix_slop: usize,
) -> String {
  let book_owned = ocr_str_list_arg(&book_running_headers).unwrap_or_default();
  md_curation::content_processor::ocr_helper::strip_running_header_affix(line, &book_owned, max_affix_slop)
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (lines, max_page, book_running_headers=None, topic_running_headers=None, digit_map=None, small_page_threshold=18))]
fn ocr_split_glued_page_numbers(
  lines: Vec<String>,
  max_page: i64,
  book_running_headers: Option<Bound<'_, PyAny>>,
  topic_running_headers: Option<Bound<'_, PyAny>>,
  digit_map: Option<Bound<'_, PyAny>>,
  small_page_threshold: i64,
) -> Vec<String> {
  let book_owned = ocr_str_list_arg(&book_running_headers).unwrap_or_default();
  let topic_owned = ocr_str_list_arg(&topic_running_headers).unwrap_or_default();
  let dm = ocr_digit_map_arg(&digit_map);
  md_curation::content_processor::ocr_helper::split_glued_page_numbers(&lines, &book_owned, &topic_owned, max_page, dm.as_ref(), small_page_threshold)
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (lines, start_ln, end_ln, max_page, book_running_headers=None, topic_running_headers=None, digit_map=None, exclude_lns=None, small_page_threshold=18, header_slop=12))]
fn ocr_detect_page_number_map(
  py: Python<'_>,
  lines: Vec<String>,
  start_ln: i64,
  end_ln: i64,
  max_page: i64,
  book_running_headers: Option<Bound<'_, PyAny>>,
  topic_running_headers: Option<Bound<'_, PyAny>>,
  digit_map: Option<Bound<'_, PyAny>>,
  exclude_lns: Option<Vec<i64>>,
  small_page_threshold: i64,
  header_slop: usize,
) -> PyResult<Py<PyAny>> {
  let book_owned = ocr_str_list_arg(&book_running_headers).unwrap_or_default();
  let topic_owned = ocr_str_list_arg(&topic_running_headers).unwrap_or_default();
  let dm = ocr_digit_map_arg(&digit_map);
  let excl_owned: Vec<i64> = exclude_lns.unwrap_or_default();
  let map = md_curation::content_processor::ocr_helper::detect_page_number_map(
    &lines, start_ln, end_ln, &book_owned, &topic_owned, max_page, dm.as_ref(), &excl_owned, small_page_threshold, header_slop,
  );
  let dict = PyDict::new(py);
  for (k, v) in &map {
    dict.set_item(*k, *v)?;
  }
  Ok(dict.into_py_any(py).expect("into_py_any"))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (line, near_header=false, garbage_char_pattern=None, script_char_pattern=None, script_hit_min=6, single_ornament_pattern=None))]
fn ocr_is_garbage_ocr_line(
  line: &str,
  near_header: bool,
  garbage_char_pattern: Option<&str>,
  script_char_pattern: Option<&str>,
  script_hit_min: usize,
  single_ornament_pattern: Option<&str>,
) -> bool {
  md_curation::content_processor::ocr_helper::is_garbage_ocr_line(line, near_header, garbage_char_pattern, script_char_pattern, script_hit_min, single_ornament_pattern)
}

#[pyfunction]
fn ocr_kannada_digit_map(py: Python<'_>) -> PyResult<Py<PyAny>> {
  let map = md_curation::content_processor::ocr_helper::kannada_digit_map();
  let dict = PyDict::new(py);
  for (k, v) in map {
    dict.set_item(k.to_string(), v)?;
  }
  Ok(dict.into_py_any(py).expect("into_py_any"))
}

#[pyfunction]
fn ocr_extract_page_segments(text: &str) -> (String, Vec<(String, String)>) {
  md_curation::content_processor::ocr_helper::extract_page_segments(text)
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (text, split_col=None, min_gap_spaces=4, column_pipe=true, unwrap_latin_hyphens=false))]
fn ocr_decolumnize_two_column_page(
  text: &str,
  split_col: Option<i64>,
  min_gap_spaces: usize,
  column_pipe: bool,
  unwrap_latin_hyphens: bool,
) -> String {
  let opts = md_curation::content_processor::ocr_helper::DecolOptions { split_col, min_gap_spaces, column_pipe, unwrap_latin_hyphens };
  md_curation::content_processor::ocr_helper::decolumnize_two_column_page(text, &opts)
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (text, split_col=None, min_gap_spaces=4, column_pipe=true, unwrap_latin_hyphens=false))]
fn ocr_decolumnize_two_column_markdown(
  text: &str,
  split_col: Option<i64>,
  min_gap_spaces: usize,
  column_pipe: bool,
  unwrap_latin_hyphens: bool,
) -> String {
  let opts = md_curation::content_processor::ocr_helper::DecolOptions { split_col, min_gap_spaces, column_pipe, unwrap_latin_hyphens };
  md_curation::content_processor::ocr_helper::decolumnize_two_column_markdown(text, &opts)
}

#[pyfunction]
#[pyo3(signature = (text, unwrap_latin_hyphens=false))]
fn ocr_segment_reference_entries(text: &str, unwrap_latin_hyphens: bool) -> Vec<String> {
  md_curation::content_processor::ocr_helper::segment_reference_entries(text, unwrap_latin_hyphens)
}

fn ocr_alignment_to_py(py: Python<'_>, a: &md_curation::content_processor::ocr_helper::Alignment) -> PyResult<Py<PyAny>> {
  let d = PyDict::new(py);
  d.set_item("entry", &a.entry)?;
  d.set_item("page_id", &a.page_id)?;
  d.set_item("page_index", a.page_index)?;
  d.set_item("score", a.score)?;
  d.set_item("low_confidence", a.low_confidence)?;
  Ok(d.into_py_any(py).expect("into_py_any"))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (entries, ocr_text, step_cost=0.01, skip_penalty=0.08, min_score=0.35))]
fn ocr_align_entries_to_pages(
  py: Python<'_>,
  entries: Vec<String>,
  ocr_text: &str,
  step_cost: f64,
  skip_penalty: f64,
  min_score: f64,
) -> PyResult<Vec<Py<PyAny>>> {
  let opts = md_curation::content_processor::ocr_helper::AlignOptions { step_cost, skip_penalty, min_score };
  let alignments = conv(md_curation::content_processor::ocr_helper::align_entries_to_pages(&entries, ocr_text, &opts))?;
  alignments.iter().map(|a| ocr_alignment_to_py(py, a)).collect()
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (entries, ocr_text, step_cost=0.01, skip_penalty=0.08, min_score=0.35))]
fn ocr_insert_page_markers_from_witness(
  py: Python<'_>,
  entries: Vec<String>,
  ocr_text: &str,
  step_cost: f64,
  skip_penalty: f64,
  min_score: f64,
) -> PyResult<(String, Py<PyAny>)> {
  let opts = md_curation::content_processor::ocr_helper::AlignOptions { step_cost, skip_penalty, min_score };
  let (text, summary) = conv(md_curation::content_processor::ocr_helper::insert_page_markers_from_witness(&entries, ocr_text, &opts))?;
  let d = PyDict::new(py);
  let aligns: Vec<Py<PyAny>> = summary.alignments.iter().map(|a| ocr_alignment_to_py(py, a)).collect::<PyResult<Vec<Py<PyAny>>>>()?;
  d.set_item("alignments", aligns)?;
  d.set_item("assigned_pages", &summary.assigned_pages)?;
  d.set_item("skipped_pages", &summary.skipped_pages)?;
  d.set_item("low_confidence_entries", &summary.low_confidence_entries)?;
  Ok((text, d.into_py_any(py).expect("into_py_any")))
}

#[pyfunction]
#[pyo3(signature = (ocr_blocks, witness_entries, min_score=0.25))]
fn ocr_reorder_page_entries_by_witness(
  py: Python<'_>,
  ocr_blocks: Vec<String>,
  witness_entries: Vec<String>,
  min_score: f64,
) -> PyResult<Py<PyAny>> {
  let r = md_curation::content_processor::ocr_helper::reorder_page_entries_by_witness(&ocr_blocks, &witness_entries, min_score);
  let d = PyDict::new(py);
  let pairs: Vec<Py<PyAny>> = r
    .pairs
    .iter()
    .map(|p| {
      let pd = PyDict::new(py);
      pd.set_item("witness_index", p.witness_index).ok();
      pd.set_item("witness", &p.witness).ok();
      pd.set_item("ocr_index", p.ocr_index).ok();
      pd.set_item("ocr", &p.ocr).ok();
      pd.set_item("score", p.score).ok();
      pd.into_py_any(py).expect("into_py_any")
    })
    .collect();
  d.set_item("pairs", pairs)?;
  d.set_item("ordered_ocr_blocks", &r.ordered_ocr_blocks)?;
  d.set_item("unmatched_ocr", &r.unmatched_ocr)?;
  d.set_item("unmatched_witness", &r.unmatched_witness)?;
  Ok(d.into_py_any(py).expect("into_py_any"))
}

#[pyfunction]
fn ocr_find_column_split_fraction_in_file(path: &str) -> PyResult<f64> {
  conv(md_curation::content_processor::ocr_helper::find_column_split_fraction_in_file(std::path::Path::new(path)))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (image_path, output_dir, gutter=None, overlap=0.02, margin_x=0.02, y_crop=(0.0, 1.0), suffix_format="_c{col}.png"))]
fn ocr_split_two_column_image_to_dir(
  image_path: &str,
  output_dir: &str,
  gutter: Option<f64>,
  overlap: f64,
  margin_x: f64,
  y_crop: (f64, f64),
  suffix_format: &str,
) -> PyResult<(String, String)> {
  let opts = md_curation::content_processor::ocr_helper::SplitColumnOptions {
    gutter,
    overlap,
    margin_x,
    y_crop,
    suffix_format: suffix_format.to_string(),
  };
  conv(md_curation::content_processor::ocr_helper::split_two_column_image_to_dir(
    std::path::Path::new(image_path),
    std::path::Path::new(output_dir),
    &opts,
  ))
  .map(|(a, b)| (a.to_string_lossy().into_owned(), b.to_string_lossy().into_owned()))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (src_dir, output_dir, extensions=None, gutter=None, overlap=0.02, margin_x=0.02, y_crop=(0.0, 1.0), suffix_format="_c{col}.png"))]
fn ocr_split_two_column_images_from_dir(
  src_dir: &str,
  output_dir: &str,
  extensions: Option<Vec<String>>,
  gutter: Option<f64>,
  overlap: f64,
  margin_x: f64,
  y_crop: (f64, f64),
  suffix_format: &str,
) -> PyResult<Vec<(String, String)>> {
  let opts = md_curation::content_processor::ocr_helper::SplitColumnOptions {
    gutter,
    overlap,
    margin_x,
    y_crop,
    suffix_format: suffix_format.to_string(),
  };
  let exts_owned: Vec<String> = extensions.unwrap_or_else(|| vec![".png".into(), ".jpg".into(), ".jpeg".into(), ".tif".into(), ".tiff".into(), ".webp".into()]);
  let ext_refs: Vec<&str> = exts_owned.iter().map(|s| s.as_str()).collect();
  conv(md_curation::content_processor::ocr_helper::split_two_column_images_from_dir(
    std::path::Path::new(src_dir),
    std::path::Path::new(output_dir),
    &ext_refs,
    &opts,
  ))
  .map(|pairs| pairs.into_iter().map(|(a, b)| (a.to_string_lossy().into_owned(), b.to_string_lossy().into_owned())).collect())
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (paths, output_dir, gutter=None, overlap=0.02, margin_x=0.02, y_crop=(0.0, 1.0), suffix_format="_c{col}.png"))]
fn ocr_split_two_column_images_from_list(
  paths: Vec<String>,
  output_dir: &str,
  gutter: Option<f64>,
  overlap: f64,
  margin_x: f64,
  y_crop: (f64, f64),
  suffix_format: &str,
) -> PyResult<Vec<(String, String)>> {
  let opts = md_curation::content_processor::ocr_helper::SplitColumnOptions {
    gutter,
    overlap,
    margin_x,
    y_crop,
    suffix_format: suffix_format.to_string(),
  };
  let path_bufs: Vec<std::path::PathBuf> = paths.iter().map(std::path::PathBuf::from).collect();
  conv(md_curation::content_processor::ocr_helper::split_two_column_images_from_list(&path_bufs, std::path::Path::new(output_dir), &opts))
    .map(|pairs| pairs.into_iter().map(|(a, b)| (a.to_string_lossy().into_owned(), b.to_string_lossy().into_owned())).collect())
}

// ---------- vp_helper bindings ----------

#[pyfunction]
fn vp_extract_mulam_blocks(text: &str) -> Vec<String> {
  md_curation::content_processor::vp_helper::extract_mulam_blocks(text)
}

#[pyfunction]
fn vp_iter_md_files(paths: Vec<String>) -> PyResult<Vec<String>> {
  let bufs: Vec<std::path::PathBuf> = paths.iter().map(std::path::PathBuf::from).collect();
  conv(md_curation::content_processor::vp_helper::iter_md_files(&bufs))
    .map(|files| files.iter().map(|f| f.to_string_lossy().into_owned()).collect())
}

#[pyfunction]
#[pyo3(signature = (target, snapshot_path=None))]
fn vp_snapshot_mulam(py: Python<'_>, target: &str, snapshot_path: Option<&str>) -> PyResult<Py<PyAny>> {
  let target_path = std::path::Path::new(target);
  let snap_path = snapshot_path.map(std::path::Path::new);
  let result = if target_path.is_dir() {
    conv(md_curation::content_processor::vp_helper::snapshot_mulam(target_path, snap_path))
  } else {
    conv(md_curation::content_processor::vp_helper::snapshot_mulam_multi(&[target_path.to_path_buf()], snap_path))
  }?;
  let dict = PyDict::new(py);
  for (k, v) in &result {
    dict.set_item(k, v)?;
  }
  Ok(dict.into_py_any(py).expect("into_py_any"))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (md_path, expected_mulams=None, snapshot_path=None, snapshot_root=None, text=None))]
fn vp_verify_mulam_invariance(
  md_path: &str,
  expected_mulams: Option<Vec<String>>,
  snapshot_path: Option<&str>,
  snapshot_root: Option<&str>,
  text: Option<&str>,
) -> PyResult<usize> {
  conv(md_curation::content_processor::vp_helper::verify_mulam_invariance(
    std::path::Path::new(md_path),
    expected_mulams.as_deref(),
    snapshot_path.map(std::path::Path::new),
    snapshot_root.map(std::path::Path::new),
    text,
  ))
}

#[pyfunction]
#[pyo3(signature = (md_path, out_path=None))]
fn vp_dump_vp_blocks(md_path: &str, out_path: Option<&str>) -> PyResult<String> {
  conv(md_curation::content_processor::vp_helper::dump_vp_blocks(
    std::path::Path::new(md_path),
    out_path.map(std::path::Path::new),
  ))
}

#[pyfunction]
#[pyo3(signature = (edited_text, preserve_verse_breaks=true))]
fn vp_parse_edited_vp_blocks(py: Python<'_>, edited_text: &str, preserve_verse_breaks: bool) -> PyResult<Py<PyAny>> {
  let map = conv(md_curation::content_processor::vp_helper::parse_edited_vp_blocks(edited_text, preserve_verse_breaks))?;
  let dict = PyDict::new(py);
  for (k, v) in map {
    dict.set_item(k, v)?;
  }
  Ok(dict.into_py_any(py).expect("into_py_any"))
}

#[allow(clippy::too_many_arguments)]
#[pyfunction]
#[pyo3(signature = (md_path, edited_path, proofreader="Gemini 4 Hydrogen", snapshot_path=None, snapshot_root=None, preserve_verse_breaks=true, validate=true, ignore_html_tags=None, strict_markers=true, check_headings=true))]
fn vp_apply_vp_blocks(
  py: Python<'_>,
  md_path: &str,
  edited_path: &str,
  proofreader: Option<&str>,
  snapshot_path: Option<&str>,
  snapshot_root: Option<&str>,
  preserve_verse_breaks: bool,
  validate: bool,
  ignore_html_tags: Option<Bound<'_, PyAny>>,
  strict_markers: bool,
  check_headings: bool,
) -> PyResult<Py<PyAny>> {
  let opts = md_curation::content_processor::vp_helper::ApplyVpOptions {
    proofreader: proofreader.map(|s| s.to_string()),
    preserve_verse_breaks,
    validate,
    ignore_html_tags: ocr_str_list_arg(&ignore_html_tags).unwrap_or_else(|| vec!["details".into(), "summary".into(), "img".into(), "br".into()]),
    strict_markers,
    check_headings,
  };
  let result = conv(md_curation::content_processor::vp_helper::apply_vp_blocks(
    std::path::Path::new(md_path),
    std::path::Path::new(edited_path),
    snapshot_path.map(std::path::Path::new),
    snapshot_root.map(std::path::Path::new),
    &opts,
  ))?;
  let d = PyDict::new(py);
  d.set_item("file", &result.file)?;
  d.set_item("blocks", result.blocks)?;
  d.set_item("mulams_verified", result.mulams_verified)?;
  d.set_item("flags", &result.flags)?;
  d.set_item("ok", result.ok)?;
  Ok(d.into_py_any(py).expect("into_py_any"))
}

#[pyfunction]
fn vp_main_cli(args: Vec<String>) -> PyResult<i32> {
  conv(md_curation::content_processor::vp_helper::main_cli(&args))
}

#[pyfunction]
fn vp_audit_missing_vp_in_text(py: Python<'_>, text: &str, path: &str) -> PyResult<Vec<Py<PyAny>>> {
  let findings = md_curation::content_processor::vp_helper::audit_missing_vp_in_text(text, path);
  let mut out = Vec::with_capacity(findings.len());
  for f in findings {
    let d = PyDict::new(py);
    d.set_item("file", &f.file)?;
    d.set_item("line", f.line)?;
    d.set_item("kind", &f.kind)?;
    d.set_item("transition", &f.transition)?;
    d.set_item("overlap", f.overlap)?;
    d.set_item("preview", &f.preview)?;
    out.push(d.into_py_any(py).expect("into_py_any"));
  }
  Ok(out)
}

#[pyfunction]
fn vp_audit_missing_vp_paths(py: Python<'_>, paths: Vec<String>) -> PyResult<Vec<Py<PyAny>>> {
  let bufs: Vec<std::path::PathBuf> = paths.into_iter().map(std::path::PathBuf::from).collect();
  let findings = conv(md_curation::content_processor::vp_helper::audit_missing_vp_paths(&bufs))?;
  let mut out = Vec::with_capacity(findings.len());
  for f in findings {
    let d = PyDict::new(py);
    d.set_item("file", &f.file)?;
    d.set_item("line", f.line)?;
    d.set_item("kind", &f.kind)?;
    d.set_item("transition", &f.transition)?;
    d.set_item("overlap", f.overlap)?;
    d.set_item("preview", &f.preview)?;
    out.push(d.into_py_any(py).expect("into_py_any"));
  }
  Ok(out)
}

#[pymodule]
fn _core(m: &Bound<'_, PyModule>) -> PyResult<()> {
  let patterns_mod = patterns_module(m.py())?;
  m.add_submodule(&patterns_mod)?;
  // Register under the fully-qualified name so that
  // `import md_curation._core.patterns` works (add_submodule alone only
  // sets the attribute on the parent module).
  let sys_modules = m.py().import("sys")?.getattr("modules")?;
  sys_modules.set_item("md_curation._core.patterns", &patterns_mod)?;
  m.add_function(wrap_pyfunction!(fix_lazy_anusvaara, m)?)?;
  m.add_function(wrap_pyfunction!(remove_parenthized_text, m)?)?;
  m.add_function(wrap_pyfunction!(detect_script, m)?)?;
  m.add_function(wrap_pyfunction!(title_from_text, m)?)?;
  m.add_function(wrap_pyfunction!(normalized_edit_distance, m)?)?;
  m.add_function(wrap_pyfunction!(edit_distance_match, m)?)?;
  m.add_function(wrap_pyfunction!(detect_vishvaasa_mods, m)?)?;
  m.add_function(wrap_pyfunction!(fix_svara_duplicates, m)?)?;
  m.add_function(wrap_pyfunction!(svara_post_yogavaaha, m)?)?;
  m.add_function(wrap_pyfunction!(word_count, m)?)?;
  m.add_function(wrap_pyfunction!(brahmic_remove_svaras, m)?)?;
  m.add_function(wrap_pyfunction!(brahmic_remove_punctuation, m)?)?;
  m.add_function(wrap_pyfunction!(brahmic_remove_numerals, m)?)?;
  m.add_function(wrap_pyfunction!(brahmic_dot_for_numeric_ids, m)?)?;
  m.add_function(wrap_pyfunction!(brahmic_fix_lazy_anusvaara, m)?)?;
  m.add_function(wrap_pyfunction!(brahmic_replace_terminal_anusvaara, m)?)?;
  m.add_function(wrap_pyfunction!(numerals_for_script, m)?)?;
  m.add_function(wrap_pyfunction!(parse_markdown_tables, m)?)?;
  m.add_function(wrap_pyfunction!(convert_markdown_tables, m)?)?;
  m.add_function(wrap_pyfunction!(clean_cell, m)?)?;
  m.add_function(wrap_pyfunction!(table_main, m)?)?;
  m.add_function(wrap_pyfunction!(markdownify_plain_text, m)?)?;
  m.add_function(wrap_pyfunction!(unmarkdownify_linebreaks, m)?)?;
  m.add_class::<MdFile>()?;
  m.add_class::<Section>()?;
  m.add_class::<HeadingMatch>()?;
  m.add_class::<RawSection>()?;
  m.add_class::<Detail>()?;
  m.add_class::<DetailBlock>()?;
  m.add_class::<DetailTitleCapture>()?;
  m.add_class::<JsIncludeBlock>()?;
  m.add_class::<Include>()?;
  m.add_class::<Footnote>()?;
  m.add_class::<BrokenIncludePy>()?;
  m.add_class::<TagBalanceIssuePy>()?;
  m.add_class::<IncludeAuditReportPy>()?;
  m.add_class::<VpIncludeTitleViolationPy>()?;
  m.add_class::<VpIncludeTitleAuditReportPy>()?;
  m.add_class::<IncludeTitleChangePy>()?;
  m.add_class::<IncludeTitleFixReportPy>()?;
  m.add_class::<IncludeHeadingIssuePy>()?;
  m.add_class::<IncludeHeadingChangePy>()?;
  m.add_class::<IncludeHeadingFixReportPy>()?;
  m.add_class::<QuasiMatchPy>()?;
  m.add_class::<DefinitionMatchPy>()?;
  // section_helper
  m.add_function(wrap_pyfunction!(get_lines_till_section, m)?)?;
  m.add_function(wrap_pyfunction!(reduce_section_depth, m)?)?;
  m.add_function(wrap_pyfunction!(convert_heading_style, m)?)?;
  m.add_function(wrap_pyfunction!(replace_standalone_dash_lines_with_underscores, m)?)?;
  m.add_function(wrap_pyfunction!(get_sections, m)?)?;
  m.add_function(wrap_pyfunction!(get_section, m)?)?;
  m.add_function(wrap_pyfunction!(repeat_sections_to_bold, m)?)?;
  m.add_function(wrap_pyfunction!(split_to_sections, m)?)?;
  m.add_function(wrap_pyfunction!(get_section_lines, m)?)?;
  m.add_function(wrap_pyfunction!(get_section_title, m)?)?;
  m.add_function(wrap_pyfunction!(get_init_content_lines, m)?)?;
  m.add_function(wrap_pyfunction!(drop_sections, m)?)?;
  m.add_function(wrap_pyfunction!(deromanize_section_numbers, m)?)?;
  m.add_function(wrap_pyfunction!(denumerify_section_titles, m)?)?;
  m.add_function(wrap_pyfunction!(add_init_words_to_section_titles, m)?)?;
  m.add_function(wrap_pyfunction!(autonumber_section_lines, m)?)?;
  m.add_function(wrap_pyfunction!(autonumber, m)?)?;
  m.add_function(wrap_pyfunction!(create_sections_from_terminal_digits, m)?)?;
  m.add_function(wrap_pyfunction!(section_hash_by_index, m)?)?;
  m.add_function(wrap_pyfunction!(merge_sections, m)?)?;
  m.add_function(wrap_pyfunction!(section_contents_to_details, m)?)?;
  m.add_function(wrap_pyfunction!(section_headings_to_details, m)?)?;
  m.add_function(wrap_pyfunction!(headings_to_bold, m)?)?;
  m.add_function(wrap_pyfunction!(fix_headers, m)?)?;
  m.add_function(wrap_pyfunction!(parse_outline_blocks, m)?)?;
  m.add_function(wrap_pyfunction!(prose_tokens_without_headings, m)?)?;
  m.add_function(wrap_pyfunction!(audit_headings, m)?)?;
  m.add_function(wrap_pyfunction!(apply_heading_outline, m)?)?;
  m.add_function(wrap_pyfunction!(find_headings, m)?)?;
  m.add_function(wrap_pyfunction!(split_raw_sections, m)?)?;
  m.add_function(wrap_pyfunction!(split_preamble_and_raw_sections, m)?)?;
  m.add_function(wrap_pyfunction!(strip_headings, m)?)?;
  m.add_function(wrap_pyfunction!(bold_to_headings, m)?)?;
  m.add_function(wrap_pyfunction!(shift_heading_levels, m)?)?;
  m.add_function(wrap_pyfunction!(parse_bullet_list, m)?)?;
  m.add_function(wrap_pyfunction!(format_bullet_list, m)?)?;
  m.add_function(wrap_pyfunction!(format_section, m)?)?;
  // details.common
  m.add_function(wrap_pyfunction!(parse_details, m)?)?;
  m.add_function(wrap_pyfunction!(parse_top_level_details, m)?)?;
  m.add_function(wrap_pyfunction!(split_details_and_gaps, m)?)?;
  m.add_function(wrap_pyfunction!(replace_detail_blocks, m)?)?;
  m.add_function(wrap_pyfunction!(remove_details, m)?)?;
  m.add_function(wrap_pyfunction!(transform_outside_spans, m)?)?;
  m.add_function(wrap_pyfunction!(transform_top_level_details, m)?)?;
  m.add_function(wrap_pyfunction!(get_js_include_spans, m)?)?;
  m.add_function(wrap_pyfunction!(get_top_level_detail_spans, m)?)?;
  m.add_function(wrap_pyfunction!(count_details_tags, m)?)?;
  m.add_function(wrap_pyfunction!(has_balanced_details, m)?)?;
  m.add_function(wrap_pyfunction!(check_details_balanced, m)?)?;
  m.add_function(wrap_pyfunction!(normalize_details_spacing, m)?)?;
  m.add_function(wrap_pyfunction!(find_detail_captures_by_title_id, m)?)?;
  m.add_function(wrap_pyfunction!(get_detail_int_map, m)?)?;
  m.add_function(wrap_pyfunction!(is_js_include_open_tag, m)?)?;
  // footnote.helper
  m.add_function(wrap_pyfunction!(transform_footnote_marks, m)?)?;
  m.add_function(wrap_pyfunction!(transform_definitions, m)?)?;
  m.add_function(wrap_pyfunction!(extract_definitions, m)?)?;
  m.add_function(wrap_pyfunction!(insert_definitions_near_use, m)?)?;
  m.add_function(wrap_pyfunction!(define_footnotes_near_use, m)?)?;
  m.add_function(wrap_pyfunction!(make_ids_unique_per_def, m)?)?;
  m.add_function(wrap_pyfunction!(to_latex_footnotes, m)?)?;
  m.add_function(wrap_pyfunction!(fix_intra_word_footnotes, m)?)?;
  m.add_function(wrap_pyfunction!(fix_plain_footnotes, m)?)?;
  m.add_function(wrap_pyfunction!(to_plain_footnotes, m)?)?;
  m.add_function(wrap_pyfunction!(fix_sup_footnotes, m)?)?;
  m.add_function(wrap_pyfunction!(get_max_index, m)?)?;
  m.add_function(wrap_pyfunction!(inline_comments_to_footnotes, m)?)?;
  m.add_function(wrap_pyfunction!(comments_to_footnotes, m)?)?;
  m.add_function(wrap_pyfunction!(split_clean_definition_group, m)?)?;
  m.add_function(wrap_pyfunction!(fix_ambuda_footnote_definition_groups, m)?)?;
  m.add_function(wrap_pyfunction!(insert_page_breaks, m)?)?;
  m.add_function(wrap_pyfunction!(add_page_id_to_ref_ids, m)?)?;
  m.add_function(wrap_pyfunction!(add_for_links, m)?)?;
  // details.maker
  m.add_function(wrap_pyfunction!(interleave_from_file, m)?)?;
  m.add_function(wrap_pyfunction!(pattern_to_details, m)?)?;
  m.add_function(wrap_pyfunction!(paragraphs_to_details, m)?)?;
  m.add_function(wrap_pyfunction!(sections_to_details, m)?)?;
  m.add_function(wrap_pyfunction!(shlokas_to_details, m)?)?;
  m.add_function(wrap_pyfunction!(shlokas_to_muula_viprastuti_details, m)?)?;
  m.add_function(wrap_pyfunction!(translation_details, m)?)?;
  m.add_function(wrap_pyfunction!(generic_sanskrit_vipra_mula, m)?)?;
  m.add_function(wrap_pyfunction!(wrap_into_detail, m)?)?;
  m.add_function(wrap_pyfunction!(non_detail_parts_to_detail, m)?)?;
  m.add_function(wrap_pyfunction!(extract_paired_details, m)?)?;
  m.add_function(wrap_pyfunction!(interleave_paired_mula_commentary, m)?)?;
  m.add_function(wrap_pyfunction!(interleave_paired_mula_commentary_file, m)?)?;
  // details.transformer
  m.add_function(wrap_pyfunction!(transform_details_with_soup, m)?)?;
  m.add_function(wrap_pyfunction!(detail_remover, m)?)?;
  m.add_function(wrap_pyfunction!(add_detail_footnotes, m)?)?;
  m.add_function(wrap_pyfunction!(details_to_latex, m)?)?;
  m.add_function(wrap_pyfunction!(dedetailsify, m)?)?;
  m.add_function(wrap_pyfunction!(transliterate_details, m)?)?;
  m.add_function(wrap_pyfunction!(restore_mula, m)?)?;
  m.add_function(wrap_pyfunction!(insert_duplicate_adjascent, m)?)?;
  m.add_function(wrap_pyfunction!(insert_adjascent_element, m)?)?;
  m.add_function(wrap_pyfunction!(remove_adjascent_duplicates, m)?)?;
  m.add_function(wrap_pyfunction!(rearrange_details, m)?)?;
  m.add_function(wrap_pyfunction!(merge_details, m)?)?;
  m.add_function(wrap_pyfunction!(lift_details_out_of_wrapper, m)?)?;
  m.add_function(wrap_pyfunction!(merge_successive, m)?)?;
  m.add_function(wrap_pyfunction!(bold_detail_headings, m)?)?;
  m.add_function(wrap_pyfunction!(set_id_from_neighbor, m)?)?;
  m.add_function(wrap_pyfunction!(autonumber_details, m)?)?;
  // footnote.cleaner
  m.add_function(wrap_pyfunction!(cleaner_key_of, m)?)?;
  m.add_function(wrap_pyfunction!(cleaner_parse_details, m)?)?;
  m.add_function(wrap_pyfunction!(cleaner_line_depths, m)?)?;
  m.add_function(wrap_pyfunction!(cleaner_innermost_block, m)?)?;
  m.add_function(wrap_pyfunction!(cleaner_own_para, m)?)?;
  m.add_function(wrap_pyfunction!(cleaner_collect_refs, m)?)?;
  m.add_function(wrap_pyfunction!(cleaner_collect_bare_defs, m)?)?;
  m.add_function(wrap_pyfunction!(cleaner_collect_gap_defs, m)?)?;
  m.add_function(wrap_pyfunction!(cleaner_collect_inside_defs, m)?)?;
  m.add_function(wrap_pyfunction!(cleaner_monotone_match, m)?)?;
  m.add_function(wrap_pyfunction!(match_dangling_footnotes_sequentially, m)?)?;
  m.add_function(wrap_pyfunction!(match_dangling_star_footnotes, m)?)?;
  m.add_function(wrap_pyfunction!(match_cross_file_footnotes, m)?)?;
  m.add_function(wrap_pyfunction!(match_lone_footnotes_in_directory, m)?)?;
  m.add_function(wrap_pyfunction!(cleaner_process_file, m)?)?;
  // content_processor mod + simple helpers
  m.add_function(wrap_pyfunction!(transliterate, m)?)?;
  m.add_function(wrap_pyfunction!(separate_tamil, m)?)?;
  m.add_function(wrap_pyfunction!(replace_texts_content, m)?)?;
  m.add_function(wrap_pyfunction!(fix_special_tags, m)?)?;
  m.add_function(wrap_pyfunction!(remove_links, m)?)?;
  m.add_function(wrap_pyfunction!(fix_bold_italics, m)?)?;
  m.add_function(wrap_pyfunction!(fix_private_use_roman, m)?)?;
  m.add_function(wrap_pyfunction!(get_quasi_section_int_map, m)?)?;
  m.add_function(wrap_pyfunction!(extract_codeblock, m)?)?;
  m.add_function(wrap_pyfunction!(sp_remove_fake_linebreaks, m)?)?;
  m.add_function(wrap_pyfunction!(sp_remove_fake_newlines_safe, m)?)?;
  m.add_function(wrap_pyfunction!(sp_fix_indented_quotations, m)?)?;
  m.add_function(wrap_pyfunction!(sp_markdownify_newlines, m)?)?;
  m.add_function(wrap_pyfunction!(sp_dehyphenate_interline_words_devanagari, m)?)?;
  m.add_function(wrap_pyfunction!(sp_make_md_verse_lines, m)?)?;
  m.add_function(wrap_pyfunction!(sp_fix_danda_spaces, m)?)?;
  m.add_function(wrap_pyfunction!(sp_make_lines_end_with_pattern, m)?)?;
  m.add_function(wrap_pyfunction!(sp_dehyphenate_sanskrit_verse_line_endings, m)?)?;
  m.add_function(wrap_pyfunction!(sp_make_paras, m)?)?;
  m.add_function(wrap_pyfunction!(sp_fix_markup, m)?)?;
  m.add_function(wrap_pyfunction!(sp_fix_ut_dharmashaastra_markup, m)?)?;
  m.add_function(wrap_pyfunction!(sp_empty_line_around_quotes, m)?)?;
  m.add_function(wrap_pyfunction!(sp_remove_excess_newlines, m)?)?;
  m.add_function(wrap_pyfunction!(strip_remove_non_content_text, m)?)?;
  m.add_function(wrap_pyfunction!(strip_get_comparison_text, m)?)?;
  m.add_function(wrap_pyfunction!(qh_get_quote_level, m)?)?;
  m.add_function(wrap_pyfunction!(qh_strip_quote_markers, m)?)?;
  m.add_function(wrap_pyfunction!(qh_convert_markdown_to_latex_leftbar, m)?)?;
  m.add_function(wrap_pyfunction!(embed_set_audio_caption_from_filename, m)?)?;
  m.add_function(wrap_pyfunction!(embed_remove_embeds, m)?)?;
  m.add_function(wrap_pyfunction!(ambuda_replace_tags, m)?)?;
  // library
  m.add_function(wrap_pyfunction!(lib_get_md_files_from_path, m)?)?;
  m.add_function(wrap_pyfunction!(lib_get_audio_file_urls, m)?)?;
  m.add_function(wrap_pyfunction!(lib_list_matching_files, m)?)?;
  m.add_function(wrap_pyfunction!(lib_list_files_with_missing_details, m)?)?;
  m.add_function(wrap_pyfunction!(lib_make_per_src_folder_content_files, m)?)?;
  m.add_function(wrap_pyfunction!(lib_import_md_recursive, m)?)?;
  m.add_function(wrap_pyfunction!(meta_ensure_ordinal_in_title, m)?)?;
  m.add_function(wrap_pyfunction!(meta_pad_title_numbering, m)?)?;
  m.add_function(wrap_pyfunction!(meta_set_filename_from_title, m)?)?;
  m.add_function(wrap_pyfunction!(meta_move_file, m)?)?;
  m.add_function(wrap_pyfunction!(meta_truncate_file_name, m)?)?;
  m.add_function(wrap_pyfunction!(meta_get_title_from_filename, m)?)?;
  m.add_function(wrap_pyfunction!(meta_get_index_from_filename, m)?)?;
  m.add_function(wrap_pyfunction!(meta_set_title_from_filename, m)?)?;
  m.add_function(wrap_pyfunction!(meta_set_index_from_filename, m)?)?;
  m.add_function(wrap_pyfunction!(meta_prepend_file_index_to_title, m)?)?;
  m.add_function(wrap_pyfunction!(meta_strip_index_from_title, m)?)?;
  m.add_function(wrap_pyfunction!(meta_add_init_words_to_title, m)?)?;
  m.add_function(wrap_pyfunction!(meta_transliterate_title, m)?)?;
  m.add_function(wrap_pyfunction!(meta_remove_post_numeric_title_text, m)?)?;
  m.add_function(wrap_pyfunction!(meta_remove_adhyaaya_word_from_title, m)?)?;
  m.add_function(wrap_pyfunction!(meta_set_title_from_content, m)?)?;
  m.add_function(wrap_pyfunction!(meta_fix_field_values_with, m)?)?;
  m.add_function(wrap_pyfunction!(meta_get_metadata_field_values, m)?)?;
  m.add_function(wrap_pyfunction!(meta_shloka_title_maker, m)?)?;
  m.add_function(wrap_pyfunction!(meta_copy_metadata_and_filename, m)?)?;
  m.add_function(wrap_pyfunction!(meta_add_value_to_field, m)?)?;
  m.add_function(wrap_pyfunction!(meta_iti_naama_title_extractor, m)?)?;
  m.add_function(wrap_pyfunction!(meta_iti_saptamii_title_extractor, m)?)?;
  m.add_function(wrap_pyfunction!(meta_standardize_metadata, m)?)?;
  m.add_function(wrap_pyfunction!(meta_title_from_text, m)?)?;
  m.add_function(wrap_pyfunction!(arr_get_parent_md, m)?)?;
  m.add_function(wrap_pyfunction!(arr_defolderify_single_md_dirs, m)?)?;
  m.add_function(wrap_pyfunction!(arr_get_index_to_md, m)?)?;
  m.add_function(wrap_pyfunction!(arr_shift_contents, m)?)?;
  m.add_function(wrap_pyfunction!(arr_shift_details, m)?)?;
  m.add_function(wrap_pyfunction!(arr_shift_indices, m)?)?;
  m.add_function(wrap_pyfunction!(arr_remove_file_by_index, m)?)?;
  m.add_function(wrap_pyfunction!(arr_get_sub_path_id, m)?)?;
  m.add_function(wrap_pyfunction!(arr_get_sub_path_to_reference_map, m)?)?;
  m.add_function(wrap_pyfunction!(arr_get_md_level, m)?)?;
  m.add_function(wrap_pyfunction!(arr_migrate, m)?)?;
  m.add_function(wrap_pyfunction!(arr_make_include_files, m)?)?;
  m.add_function(wrap_pyfunction!(arr_fix_index_files, m)?)?;
  m.add_function(wrap_pyfunction!(arr_migrate_and_include, m)?)?;
  m.add_function(wrap_pyfunction!(arr_fix_mistaken_nines, m)?)?;
  m.add_function(wrap_pyfunction!(arr_highlight_out_of_order_files, m)?)?;
  m.add_function(wrap_pyfunction!(arr_stage_md_files, m)?)?;
  m.add_function(wrap_pyfunction!(arr_natural_sort_key, m)?)?;
  m.add_function(wrap_pyfunction!(arr_rename_subfolders, m)?)?;
  m.add_function(wrap_pyfunction!(comb_combine_select_files_in_dir, m)?)?;
  m.add_function(wrap_pyfunction!(comb_combine_parts, m)?)?;
  m.add_function(wrap_pyfunction!(comb_combine_files_in_dir, m)?)?;
  m.add_function(wrap_pyfunction!(comb_combine_to_details, m)?)?;
  m.add_function(wrap_pyfunction!(comb_make_full_text_md, m)?)?;
  m.add_function(wrap_pyfunction!(content_copy_contents, m)?)?;
  m.add_class::<PrastutiItemPy>()?;
  m.add_function(wrap_pyfunction!(ch_separate_parts, m)?)?;
  m.add_function(wrap_pyfunction!(ch_transliterate_init_ids, m)?)?;
  m.add_function(wrap_pyfunction!(ch_merge_adjacent_detail_wrappers, m)?)?;
  m.add_function(wrap_pyfunction!(ch_wrap_commentaries_in_details, m)?)?;
  m.add_function(wrap_pyfunction!(ch_wrap_vedic_details, m)?)?;
  m.add_function(wrap_pyfunction!(ch_collapse_details_to_end, m)?)?;
  m.add_function(wrap_pyfunction!(ch_extract_prastuti_incipit, m)?)?;
  m.add_function(wrap_pyfunction!(ch_add_verse_ids_to_prastuti, m)?)?;
  m.add_function(wrap_pyfunction!(ch_iter_prastuti_sequence, m)?)?;
  m.add_function(wrap_pyfunction!(ch_find_interleaved_includes_in_vp_span, m)?)?;
  m.add_function(wrap_pyfunction!(ch_split_vp_span_by_ext_includes, m)?)?;
  m.add_function(wrap_pyfunction!(ch_move_detail_to_matching_file, m)?)?;
  m.add_function(wrap_pyfunction!(ch_upsert_detail_before_anchor, m)?)?;
  m.add_function(wrap_pyfunction!(ch_reorder_cluster_details_before_anchor, m)?)?;
  m.add_function(wrap_pyfunction!(recension_transliterate_preserving_urls, m)?)?;
  m.add_function(wrap_pyfunction!(recension_merge_bilingual_quote_parva, m)?)?;
  m.add_function(wrap_pyfunction!(recension_merge_bilingual_quote_tree, m)?)?;
  m.add_function(wrap_pyfunction!(recension_merge_mula_commentary_dir, m)?)?;
  m.add_function(wrap_pyfunction!(printed_split_fused_mula_tika_line, m)?)?;
  m.add_function(wrap_pyfunction!(printed_extract_pratika_signals, m)?)?;
  m.add_function(wrap_pyfunction!(printed_split_quote_safe_danda_segments, m)?)?;
  m.add_function(wrap_pyfunction!(printed_separate_page_footnotes, m)?)?;
  m.add_function(wrap_pyfunction!(printed_extract_edition_pages, m)?)?;
  m.add_function(wrap_pyfunction!(printed_align_edition_to_clusters, m)?)?;
  // include.seeker + maker
  m.add_function(wrap_pyfunction!(inc_get_code_spans, m)?)?;
  m.add_function(wrap_pyfunction!(inc_parse_open_tag_attrs, m)?)?;
  m.add_function(wrap_pyfunction!(inc_format_open_tag, m)?)?;
  m.add_function(wrap_pyfunction!(inc_get_tag_attr, m)?)?;
  m.add_function(wrap_pyfunction!(inc_get_tag_attr_from_tag, m)?)?;
  m.add_function(wrap_pyfunction!(inc_set_tag_attr, m)?)?;
  m.add_function(wrap_pyfunction!(inc_set_collapsed_class, m)?)?;
  m.add_function(wrap_pyfunction!(inc_attrs_to_dict, m)?)?;
  m.add_function(wrap_pyfunction!(inc_extract_include_url_from_tag, m)?)?;
  m.add_function(wrap_pyfunction!(inc_parse_js_includes, m)?)?;
  m.add_function(wrap_pyfunction!(inc_get_js_include_spans_seeker, m)?)?;
  m.add_function(wrap_pyfunction!(inc_innermost_js_include, m)?)?;
  m.add_function(wrap_pyfunction!(inc_file_path_from_url, m)?)?;
  m.add_function(wrap_pyfunction!(inc_resolve_hugo_include_file_path, m)?)?;
  m.add_function(wrap_pyfunction!(inc_resolve_include_file_path, m)?)?;
  m.add_function(wrap_pyfunction!(inc_diagnose_include_url, m)?)?;
  m.add_function(wrap_pyfunction!(inc_check_tag_balance, m)?)?;
  m.add_function(wrap_pyfunction!(inc_has_balanced_divs, m)?)?;
  m.add_function(wrap_pyfunction!(inc_has_balanced_tags, m)?)?;
  m.add_function(wrap_pyfunction!(inc_audit_includes_in_content, m)?)?;
  m.add_function(wrap_pyfunction!(inc_audit_includes, m)?)?;
  m.add_function(wrap_pyfunction!(inc_static_include_path_maker, m)?)?;
  m.add_function(wrap_pyfunction!(inc_vishvAsa_include_maker, m)?)?;
  m.add_function(wrap_pyfunction!(inc_init_word_title_maker, m)?)?;
  m.add_function(wrap_pyfunction!(inc_migrate_and_replace_texts, m)?)?;
  m.add_function(wrap_pyfunction!(inc_make_alt_include_html, m)?)?;
  m.add_function(wrap_pyfunction!(inc_fix_include_titles_in_content, m)?)?;
  m.add_function(wrap_pyfunction!(inc_fix_include_titles, m)?)?;
  m.add_function(wrap_pyfunction!(inc_audit_vp_include_titles_in_content, m)?)?;
  m.add_function(wrap_pyfunction!(inc_audit_vp_include_titles, m)?)?;
  m.add_function(wrap_pyfunction!(inc_include_emits_heading_title, m)?)?;
  m.add_function(wrap_pyfunction!(inc_audit_include_heading_levels_in_content, m)?)?;
  m.add_function(wrap_pyfunction!(inc_fix_include_heading_levels_in_content, m)?)?;
  m.add_function(wrap_pyfunction!(inc_audit_include_heading_levels, m)?)?;
  m.add_function(wrap_pyfunction!(inc_fix_include_heading_levels, m)?)?;
  m.add_function(wrap_pyfunction!(inc_replace_js_includes, m)?)?;
  m.add_function(wrap_pyfunction!(inc_strip_js_includes, m)?)?;
  m.add_function(wrap_pyfunction!(inc_transform_include_lines, m)?)?;
  m.add_function(wrap_pyfunction!(inc_fix_rel_urls, m)?)?;
  m.add_function(wrap_pyfunction!(inc_filter_details_by_pattern, m)?)?;
  m.add_function(wrap_pyfunction!(inc_find_js_include_divs, m)?)?;
  m.add_function(wrap_pyfunction!(inc_surgical_prefill_content, m)?)?;
  m.add_function(wrap_pyfunction!(inc_surgical_prefill_includes, m)?)?;
  m.add_function(wrap_pyfunction!(inc_surgical_prefill_transitive, m)?)?;
  m.add_function(wrap_pyfunction!(inc_deinclude_content, m)?)?;
  m.add_function(wrap_pyfunction!(inc_deinclude, m)?)?;
  m.add_function(wrap_pyfunction!(inc_prefill_includes, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_get_gemini_flash_mangled_sanskrit_files, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_fix_iast_for_pdfs, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_fix_shuunya_ansvaaras, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_fix_google_ocr_devanaagarii, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_fix_mid_shloka_empty_lines, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_fix_dandas, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_fix_tables, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_misc_manipravaala_typos, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_misc_sanskrit_typos, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_fix_line_end_dashes, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_fix_avagraha_quotations, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_fix_hyphenation, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_fix_gemini_flash_errors, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_replace_casewise, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_fix_google_ocr_iast_iso, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_strip_word_continuation_dashes, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_fix_typos_with_rules, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_load_ocr_typos, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_fix_typos, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_fix_typos_with_tsv, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_fix_foxit, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_fix_poppler_ocular, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_fix_dangling_maatraas, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_fix_pandoc_md, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_strip_llm_proofreading_state, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_set_llm_proofreading_state_in_text, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_get_llm_proofreading_state_from_text, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_get_llm_proofreading_state_path, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_set_llm_proofreading_state_path, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_remove_llm_proofreading_state_path, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_complete_llm_proofreading_in_text, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_complete_llm_proofreading_path, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_clean_raw_ocr_for_ingest, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_format_pending_todo_block, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_strip_pending_todo, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_set_pending_todo_in_text, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_set_pending_todo_path, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_remove_pending_todo_path, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_add_index_pending_todo_path, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_convert_legacy_pending_todo_blockquotes, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_validate_proofread_markdown, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_audit_proofread_dir, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_audit_cross_file_pages, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_scan_sanskrit_markdown_hygiene, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_audit_sanskrit_markdown_hygiene_dir, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_find_vertical_line_scrambles, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_detect_faux_bold_stuttering, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_clean_faux_bold_stuttering, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_assess_ocr_quality, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_normalize_ocr_line, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_longest_increasing_page_sequence, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_is_running_header_line, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_strip_running_header_affix, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_split_glued_page_numbers, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_detect_page_number_map, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_is_garbage_ocr_line, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_kannada_digit_map, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_extract_page_segments, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_decolumnize_two_column_page, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_decolumnize_two_column_markdown, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_segment_reference_entries, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_align_entries_to_pages, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_insert_page_markers_from_witness, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_reorder_page_entries_by_witness, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_find_column_split_fraction_in_file, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_split_two_column_image_to_dir, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_split_two_column_images_from_dir, m)?)?;
  m.add_function(wrap_pyfunction!(ocr_split_two_column_images_from_list, m)?)?;
  m.add_function(wrap_pyfunction!(vp_extract_mulam_blocks, m)?)?;
  m.add_function(wrap_pyfunction!(vp_iter_md_files, m)?)?;
  m.add_function(wrap_pyfunction!(vp_snapshot_mulam, m)?)?;
  m.add_function(wrap_pyfunction!(vp_verify_mulam_invariance, m)?)?;
  m.add_function(wrap_pyfunction!(vp_dump_vp_blocks, m)?)?;
  m.add_function(wrap_pyfunction!(vp_parse_edited_vp_blocks, m)?)?;
  m.add_function(wrap_pyfunction!(vp_apply_vp_blocks, m)?)?;
  m.add_function(wrap_pyfunction!(vp_main_cli, m)?)?;
  m.add_function(wrap_pyfunction!(vp_audit_missing_vp_in_text, m)?)?;
  m.add_function(wrap_pyfunction!(vp_audit_missing_vp_paths, m)?)?;
  m.add_function(wrap_pyfunction!(order_metadata, m)?)?;
  m.add_function(wrap_pyfunction!(has_toml_frontmatter, m)?)?;
  m.add_function(wrap_pyfunction!(parse_frontmatter_and_body, m)?)?;
  m.add("REF_PATTERN", md_curation::content_processor::footnote::helper::REF_PATTERN)?;
  m.add(
    "DEFINITION_PATTERN",
    md_curation::content_processor::footnote::helper::DEFINITION_PATTERN,
  )?;
  m.add_class::<MarkdownTable>()?;
  m.add("MdCurationError", m.py().get_type::<MdCurationError>())?;
  Ok(())
}
