//! Port of `md_curation.table_to_spreadsheet`: Markdown pipe tables to
//! `[[data]]` TOML spreadsheets.

use std::io::{Read, Write};

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::error::{MdError, Result};

#[derive(Debug, Clone, PartialEq)]
pub struct MarkdownTable {
  pub header: Vec<String>,
  pub rows: Vec<Vec<String>>,
}

fn split_row(line: &str) -> Vec<String> {
  let mut text = line.trim().to_string();
  if let Some(rest) = text.strip_prefix('|') {
    text = rest.to_string();
  }
  if text.ends_with('|') && !text.ends_with("\\|") {
    text.pop();
  }
  let chars: Vec<char> = text.chars().collect();
  let mut cells = Vec::new();
  let mut buf = String::new();
  let mut code_fence = 0usize;
  let mut i = 0;
  while i < chars.len() {
    let c = chars[i];
    if c == '\\' && i + 1 < chars.len() && chars[i + 1] == '|' {
      buf.push('|');
      i += 2;
      continue;
    }
    if c == '`' {
      let mut run_end = i;
      while run_end < chars.len() && chars[run_end] == '`' {
        run_end += 1;
      }
      let run_len = run_end - i;
      if code_fence == 0 {
        code_fence = run_len;
      } else if code_fence == run_len {
        code_fence = 0;
      }
      for ch in &chars[i..run_end] {
        buf.push(*ch);
      }
      i = run_end;
      continue;
    }
    if c == '|' && code_fence == 0 {
      cells.push(buf.trim().to_string());
      buf = String::new();
      i += 1;
      continue;
    }
    buf.push(c);
    i += 1;
  }
  cells.push(buf.trim().to_string());
  cells
}

fn is_separator_cell(cell: &str) -> bool {
  let s = cell.trim().trim_start_matches(':').trim_end_matches(':');
  s.len() >= 3 && s.chars().all(|c| c == '-')
}

fn is_separator_row(cells: &[String]) -> bool {
  !cells.is_empty() && cells.iter().all(|c| is_separator_cell(c))
}

fn stash_code_spans(text: &str) -> (String, Vec<String>) {
  let re = FancyRegex::new(r"(`+)(.+?)\1").unwrap();
  let mut spans = Vec::new();
  let mut out = String::new();
  let mut last = 0usize;
  for m in re.find_iter(text) {
    let m = m.unwrap();
    out.push_str(&text[last..m.start()]);
    let caps = re.captures_from_pos(text, m.start()).unwrap().unwrap();
    let inner = caps.get(2).unwrap().as_str();
    let collapsed = Regex::new(r"\s+").unwrap().replace_all(inner, " ").into_owned();
    spans.push(collapsed.trim().to_string());
    out.push_str(&format!("\u{0}{}\u{0}", spans.len() - 1));
    last = m.end();
  }
  out.push_str(&text[last..]);
  (out, spans)
}

/// Strip inline Markdown/HTML from a cell (port of `clean_cell`).
pub fn clean_cell(value: &str) -> String {
  let mut text = value.trim().to_string();
  let (stashed, code_spans) = stash_code_spans(&text);
  text = stashed;
  text = Regex::new(r"!\[([^\]]*)\]\([^)]*\)").unwrap().replace_all(&text, "$1").into_owned();
  text = Regex::new(r"\[([^\]]+)\]\([^)]*\)").unwrap().replace_all(&text, "$1").into_owned();
  text = Regex::new(r"(?i)<br\s*/?>").unwrap().replace_all(&text, " ").into_owned();
  text = Regex::new(r"<[^>]+>").unwrap().replace_all(&text, "").into_owned();
  text = text
    .replace("&nbsp;", " ")
    .replace("&amp;", "&")
    .replace("&lt;", "<")
    .replace("&gt;", ">");
  text = Regex::new(r"\*\*(.+?)\*\*").unwrap().replace_all(&text, "$1").into_owned();
  text = FancyRegex::new(r"(?<!\w)__(.+?)__(?!\w)")
    .unwrap()
    .replace_all(&text, "$1")
    .into_owned();
  text = FancyRegex::new(r"(?<!\*)\*([^*]+)\*(?!\*)")
    .unwrap()
    .replace_all(&text, "$1")
    .into_owned();
  text = Regex::new(r"\s+").unwrap().replace_all(&text, " ").trim().to_string();
  Regex::new(r"\x00(\d+)\x00")
    .unwrap()
    .replace_all(&text, |caps: &regex::Captures<'_>| {
      let idx: usize = caps.get(1).unwrap().as_str().parse().unwrap_or(usize::MAX);
      code_spans.get(idx).cloned().unwrap_or_default()
    })
    .into_owned()
}

impl MarkdownTable {
  /// Render the table as `[[data]]` blocks, one object per row.
  pub fn to_toml(&self) -> Result<String> {
    let headers: Vec<String> = self.header.iter().map(|c| clean_cell(c)).collect();
    if headers.is_empty() || headers.iter().any(|h| h.is_empty()) {
      return Err(MdError::msg(format!("table has an empty header: {:?}", self.header)));
    }
    {
      let mut seen = std::collections::HashSet::new();
      for h in &headers {
        if !seen.insert(h.clone()) {
          return Err(MdError::msg(format!(
            "table has duplicate headers after cleaning: {headers:?}"
          )));
        }
      }
    }
    if self.rows.is_empty() {
      return Err(MdError::msg("table has no data rows; the site renderer needs data[0]"));
    }
    let plain_key = Regex::new(r"[A-Za-z0-9_-]+").unwrap();
    // json.dumps(..., ensure_ascii=False): serde_json to_string matches for
    // the strings involved (no control-char surprises in practice).
    let json_str = |s: &str| serde_json::to_string(s).unwrap();
    let mut lines: Vec<String> = Vec::new();
    for row in &self.rows {
      let mut row = row.clone();
      if row.len() < headers.len() {
        row.resize(headers.len(), String::new());
      } else if row.len() > headers.len() {
        return Err(MdError::msg(format!(
          "row has {} cells but header has {}: {row:?}",
          row.len(),
          headers.len()
        )));
      }
      lines.push("[[data]]".to_string());
      for (header, value) in headers.iter().zip(row.iter()) {
        let key = if plain_key.is_match(header) && plain_key.find(header).unwrap().as_str() == header.as_str() {
          header.clone()
        } else {
          json_str(header)
        };
        lines.push(format!("{key} = {}", json_str(&clean_cell(value))));
      }
      lines.push(String::new());
    }
    Ok(lines.join("\n"))
  }
}

/// Parse every Markdown pipe table in `text`, skipping fenced code blocks.
pub fn parse_markdown_tables(text: &str) -> Vec<MarkdownTable> {
  let lines: Vec<&str> = text.lines().collect();
  let mut tables = Vec::new();
  let mut fence: Option<char> = None;
  let mut i = 0usize;
  while i + 1 < lines.len() {
    let stripped = lines[i].trim();
    let fence_marker = if let Some(rest) = stripped.strip_prefix("```") {
      Some(('`', rest))
    } else if let Some(rest) = stripped.strip_prefix("~~~") {
      Some(('~', rest))
    } else {
      None
    };
    // Measure full backtick/tilde run like the Python _FENCE_RE ^(`{3,}|~{3,}).
    let fence_run: Option<char> = {
      let mut chars = stripped.chars();
      match chars.next() {
        Some(first @ ('`' | '~')) => {
          let run = 1 + chars.take_while(|c| *c == first).count();
          if run >= 3 {
            Some(first)
          } else {
            None
          }
        }
        _ => None,
      }
    };
    let _ = fence_marker;
    if let Some(marker) = fence_run {
      match fence {
        None => fence = Some(marker),
        Some(m) if m == marker => fence = None,
        _ => {}
      }
      i += 1;
      continue;
    }
    if fence.is_some() {
      i += 1;
      continue;
    }
    if !lines[i].contains('|') {
      i += 1;
      continue;
    }
    let header = split_row(lines[i]);
    let separator = split_row(lines[i + 1]);
    if is_separator_row(&header) || !is_separator_row(&separator) || header.len() != separator.len() {
      i += 1;
      continue;
    }
    let mut rows = Vec::new();
    let mut j = i + 2;
    while j < lines.len() && !lines[j].trim().is_empty() && lines[j].contains('|') {
      rows.push(split_row(lines[j]));
      j += 1;
    }
    tables.push(MarkdownTable { header, rows });
    i = j;
  }
  tables
}

/// Convert the `table_index`-th (1-based) Markdown table in `text` to TOML.
pub fn convert_markdown_tables(text: &str, table_index: usize) -> Result<String> {
  let tables = parse_markdown_tables(text);
  if tables.is_empty() {
    return Err(MdError::msg("no Markdown pipe tables found"));
  }
  if table_index == 0 || table_index > tables.len() {
    return Err(MdError::msg(format!(
      "table_index={table_index} out of range (found {} tables)",
      tables.len()
    )));
  }
  tables[table_index - 1].to_toml()
}

/// CLI entry point (port of `main(argv)`); `argv` excludes the program name.
/// Writes diagnostics to stderr and returns the exit code like the Python.
pub fn main(argv: &[String], stdin: &mut dyn Read) -> i32 {
  let mut stdout = std::io::stdout().lock();
  let mut stderr = std::io::stderr().lock();
  main_with_output(argv, stdin, &mut stdout, &mut stderr)
}

/// CLI entry point writing to the given stdout/stderr sinks.
pub fn main_with_output(
  argv: &[String],
  stdin: &mut dyn Read,
  stdout_w: &mut dyn Write,
  stderr_w: &mut dyn Write,
) -> i32 {
  // Minimal argv parsing mirroring the argparse interface:
  //   path [--table N] [--out PATH] [--list]
  let mut path: Option<String> = None;
  let mut table: usize = 1;
  let mut out: Option<String> = None;
  let mut list = false;
  let mut i = 0;
  while i < argv.len() {
    match argv[i].as_str() {
      "--table" => {
        i += 1;
        table = argv.get(i).and_then(|s| s.parse().ok()).unwrap_or(1);
      }
      "--out" => {
        i += 1;
        out = argv.get(i).cloned();
      }
      "--list" => list = true,
      other if other.starts_with("--table=") => {
        table = other.trim_start_matches("--table=").parse().unwrap_or(1);
      }
      other if other.starts_with("--out=") => {
        out = Some(other.trim_start_matches("--out=").to_string());
      }
      other => path = Some(other.to_string()),
    }
    i += 1;
  }
  let Some(path) = path else {
    let _ = writeln!(stderr_w, "usage: md_curation.table_to_spreadsheet <path> [--table N] [--out PATH] [--list]");
    return 2;
  };
  let text = if path == "-" {
    let mut buf = String::new();
    if stdin.read_to_string(&mut buf).is_err() {
      return 1;
    }
    buf
  } else {
    match std::fs::read_to_string(&path) {
      Ok(t) => t,
      Err(e) => {
        let _ = writeln!(stderr_w, "{e}");
        return 1;
      }
    }
  };
  let tables = parse_markdown_tables(&text);
  if list {
    for (idx, table) in tables.iter().enumerate() {
      let headers: Vec<String> = table.header.iter().map(|c| clean_cell(c)).collect();
      let _ = writeln!(stdout_w, "{}: {} ({} rows)", idx + 1, headers.join(" | "), table.rows.len());
    }
    return 0;
  }
  if tables.is_empty() {
    let _ = writeln!(stderr_w, "no Markdown pipe tables found");
    return 1;
  }
  if table == 0 || table > tables.len() {
    let _ = writeln!(stderr_w, "table {table} out of range (found {} tables)", tables.len());
    return 1;
  }
  match tables[table - 1].to_toml() {
    Ok(toml_text) => {
      if let Some(out_path) = out {
        if let Err(e) = std::fs::write(&out_path, &toml_text) {
          let _ = writeln!(stderr_w, "{e}");
          return 1;
        }
        let _ = writeln!(stdout_w, "wrote {out_path} ({} rows)", tables[table - 1].rows.len());
      } else {
        let _ = writeln!(stdout_w, "{toml_text}");
      }
      0
    }
    Err(e) => {
      let _ = writeln!(stderr_w, "{e}");
      1
    }
  }
}
