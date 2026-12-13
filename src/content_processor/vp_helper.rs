//! Port of `md_curation.content_processor.vp_helper`.
//!
//! Workflow (see the Python module docstring): snapshot all `मूलम्` blocks,
//! dump all `विश्वास-प्रस्तुतिः` blocks to a compact editable `.txt`, apply
//! the edited dump back while verifying `मूलम्` invariance byte-for-byte and
//! running [`crate::content_processor::ocr_helper::validate_proofread_markdown`],
//! and verify invariance against a snapshot at any time.
//!
//! Signature choices for the PyO3 layer:
//! - File-based entry points take `&Path` (the Python `str | Path` become
//!   `PathBuf` at the boundary); pure-text variants
//!   ([`dump_vp_blocks_from_text`], [`apply_vp_blocks_in_text`],
//!   [`extract_mulam_blocks`]) need no filesystem at all.
//! - `snapshot_mulam` here takes a *single* target (file or directory),
//!   mirroring the Python `str | Path` call shape; `snapshot_mulam_multi`
//!   mirrors the Python sequence-of-paths shape (no relative-path root).
//! - The Python snapshots are `dict[str, list[str]]`; the Rust type is
//!   `BTreeMap<String, Vec<String>>` (JSON (de)serialization compatible).
//! - The Python `dict[int, str]` from `parse_edited_vp_blocks` becomes
//!   `BTreeMap<usize, String>`.
//! - Python `AssertionError` / `KeyError` / `ValueError` failures become
//!   [`MdError::msg`] with the same message text.
//! - The CLI (`python -m ...vp_helper`) is ported as [`main_cli`] taking an
//!   argv slice (without the program name) and returning an exit code;
//!   the PyO3/binary layer prints/errors as usual. Argparse error exits
//!   (exit code 2) become [`MdError::msg`] here instead.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use regex::Regex;

use crate::content_processor::ocr_helper::{self, ValidateOptions};
use crate::error::{MdError, Result};

/// Python `VP_BLOCK_RE` pattern (groups: 1=header, 2=verse label, 3=body,
/// 4=closing separator).
pub const VP_BLOCK_PATTERN: &str = concat!(
  r"(<details(?:\s+open)?><summary>विश्वास-प्रस्तुतिः(?:\s*-\s*([^\n<]+))?</summary>\n\n)",
  r"(.*?)",
  r"(\n\n</details>)"
);
/// Python `MULAM_BLOCK_RE` pattern (group 1 = body).
pub const MULAM_BLOCK_PATTERN: &str =
  r"<details(?:\s+open)?><summary>मूलम्(?:\s*-\s*[^\n<]+)?</summary>\n\n(.*?)\n\n</details>";
/// Python `BLOCK_HEADER_RE` pattern (groups: 1=index, 2=label).
pub const BLOCK_HEADER_PATTERN: &str = r"^=== (\d{3,}) \| ([^\n]+) ===\s*$";

fn vp_block_re() -> Regex {
  Regex::new(&format!("(?s){VP_BLOCK_PATTERN}")).unwrap()
}

fn mulam_block_re() -> Regex {
  Regex::new(&format!("(?s){MULAM_BLOCK_PATTERN}")).unwrap()
}

fn block_header_re() -> Regex {
  Regex::new(&format!("(?m){BLOCK_HEADER_PATTERN}")).unwrap()
}

/// Return the exact raw body of every `मूलम्` details block in `text`.
pub fn extract_mulam_blocks(text: &str) -> Vec<String> {
  mulam_block_re()
    .captures_iter(text)
    .map(|caps| caps.get(1).unwrap().as_str().to_string())
    .collect()
}

/// Recursively collect `*.md` files under a directory (sorted), plus files
/// given directly. Mirrors the Python `_iter_md_files`.
pub fn iter_md_files(paths: &[PathBuf]) -> Result<Vec<PathBuf>> {
  let mut out: Vec<PathBuf> = Vec::new();
  for path in paths {
    if path.is_dir() {
      let mut found = Vec::new();
      collect_md_files(path, &mut found);
      found.sort();
      out.extend(found);
    } else if path.is_file() {
      out.push(path.clone());
    } else {
      return Err(MdError::msg(format!("Path not found: {}", path.display())));
    }
  }
  Ok(out)
}

fn collect_md_files(dir: &Path, out: &mut Vec<PathBuf>) {
  let Ok(entries) = std::fs::read_dir(dir) else { return };
  let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
  paths.sort();
  for p in paths {
    if p.is_dir() {
      collect_md_files(&p, out);
    } else if p.is_file() && p.extension().map(|e| e == "md").unwrap_or(false) {
      out.push(p);
    }
  }
}

fn snapshot_key(md_file: &Path, root: Option<&Path>) -> String {
  if let Some(root) = root {
    let abs_file = std::fs::canonicalize(md_file).unwrap_or_else(|_| md_file.to_path_buf());
    let abs_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    if let Ok(rel) = abs_file.strip_prefix(&abs_root) {
      return rel.display().to_string();
    }
  }
  md_file
    .file_name()
    .map(|s| s.to_string_lossy().into_owned())
    .unwrap_or_else(|| md_file.display().to_string())
}

/// Snapshot type: filename/relative-path -> `मूलम्` bodies.
pub type MulamSnapshot = BTreeMap<String, Vec<String>>;

fn snapshot_mulam_inner(
  files: &[PathBuf],
  root: Option<&Path>,
  snapshot_path: Option<&Path>,
) -> Result<MulamSnapshot> {
  let mut snap: MulamSnapshot = BTreeMap::new();
  for md_file in files {
    let text = std::fs::read_to_string(md_file)?;
    let key = snapshot_key(md_file, root);
    snap.insert(key, extract_mulam_blocks(&text));
  }
  if let Some(out) = snapshot_path {
    if let Some(parent) = out.parent() {
      if !parent.as_os_str().is_empty() {
        std::fs::create_dir_all(parent)?;
      }
    }
    let json = serde_json::to_string_pretty(&snap).map_err(|e| MdError::msg(e.to_string()))?;
    std::fs::write(out, json)?;
  }
  Ok(snap)
}

/// Snapshot all `मूलम्` block bodies for one Markdown file or directory.
///
/// If a single directory is passed, keys are relative paths within that
/// directory; otherwise keys are filenames. When `snapshot_path` is given,
/// the snapshot is also written there as JSON (UTF-8, not ASCII-escaped).
pub fn snapshot_mulam(
  target: &Path,
  snapshot_path: Option<&Path>,
) -> Result<MulamSnapshot> {
  let root = if target.is_dir() { Some(target) } else { None };
  let files = iter_md_files(&[target.to_path_buf()])?;
  snapshot_mulam_inner(&files, root, snapshot_path)
}

/// Like [`snapshot_mulam`] but for a sequence of files/directories
/// (mirrors the Python sequence input, which never sets a relative root).
pub fn snapshot_mulam_multi(
  paths: &[PathBuf],
  snapshot_path: Option<&Path>,
) -> Result<MulamSnapshot> {
  let files = iter_md_files(paths)?;
  snapshot_mulam_inner(&files, None, snapshot_path)
}

fn lookup_snapshot_entry<'a>(
  snap: &'a MulamSnapshot,
  md_file: &Path,
  root: Option<&Path>,
) -> Option<&'a Vec<String>> {
  let mut candidates: Vec<String> = Vec::new();
  if let Some(root) = root {
    candidates.push(snapshot_key(md_file, Some(root)));
  }
  if let Some(name) = md_file.file_name() {
    candidates.push(name.to_string_lossy().into_owned());
  }
  candidates.push(md_file.display().to_string());
  for key in &candidates {
    if let Some(v) = snap.get(key) {
      return Some(v);
    }
  }
  None
}

fn load_snapshot(path: &Path) -> Result<MulamSnapshot> {
  let text = std::fs::read_to_string(path)?;
  let value: serde_json::Value =
    serde_json::from_str(&text).map_err(|e| MdError::msg(e.to_string()))?;
  let Some(obj) = value.as_object() else {
    return Err(MdError::msg(format!(
      "snapshot {} is not a JSON object",
      path.display()
    )));
  };
  let mut snap: MulamSnapshot = BTreeMap::new();
  for (k, v) in obj {
    let arr: Vec<String> = v
      .as_array()
      .map(|a| {
        a.iter()
          .filter_map(|x| x.as_str().map(|s| s.to_string()))
          .collect()
      })
      .unwrap_or_default();
    snap.insert(k.clone(), arr);
  }
  Ok(snap)
}

/// Verify byte-for-byte `मूलम्` equality and return the verified block count.
///
/// Mirrors the Python `verify_mulam_invariance(md_path, *, expected_mulams,
/// snapshot_path, snapshot_root, text)`: pass `text` to verify in-memory
/// content instead of reading `md_path`, and/or `expected_mulams` /
/// `snapshot_path` for the expected blocks. Raises (as [`MdError::msg`])
/// the Python `KeyError`/`ValueError`/`AssertionError` messages verbatim.
pub fn verify_mulam_invariance(
  md_path: &Path,
  expected_mulams: Option<&[String]>,
  snapshot_path: Option<&Path>,
  snapshot_root: Option<&Path>,
  text: Option<&str>,
) -> Result<usize> {
  let actual = match text {
    Some(t) => extract_mulam_blocks(t),
    None => extract_mulam_blocks(&std::fs::read_to_string(md_path)?),
  };
  let file_name = md_path
    .file_name()
    .map(|s| s.to_string_lossy().into_owned())
    .unwrap_or_else(|| md_path.display().to_string());

  let expected_owned: Vec<String>;
  let expected: &[String] = match expected_mulams {
    Some(e) => e,
    None => {
      if let Some(snap_path) = snapshot_path {
        let snap = load_snapshot(snap_path)?;
        match lookup_snapshot_entry(&snap, md_path, snapshot_root) {
          Some(found) => {
            expected_owned = found.clone();
            &expected_owned
          }
          None => {
            return Err(MdError::msg(format!(
              "{file_name} not found in snapshot {}",
              snap_path.display()
            )))
          }
        }
      } else {
        return Err(MdError::msg(
          "Provide either expected_mulams or snapshot_path".to_string(),
        ));
      }
    }
  };

  if actual.len() != expected.len() {
    return Err(MdError::msg(format!(
      "मूलम् block count mismatch in {file_name}: expected {}, got {}",
      expected.len(),
      actual.len()
    )));
  }
  for (idx, (exp, got)) in expected.iter().zip(actual.iter()).enumerate() {
    if exp != got {
      let exp_head: String = exp.chars().take(120).collect();
      let got_head: String = got.chars().take(120).collect();
      return Err(MdError::msg(format!(
        "मूलम् mismatch in {file_name} at block {idx}:\n  expected: {}\n  actual:   {}",
        crate::content_processor::section_helper::py_repr_str(&exp_head),
        crate::content_processor::section_helper::py_repr_str(&got_head)
      )));
    }
  }
  Ok(actual.len())
}

/// Dump all `विश्वास-प्रस्तुतिः` blocks of `text` into compact editable text
/// (pure-text core of [`dump_vp_blocks`]).
pub fn dump_vp_blocks_from_text(text: &str) -> String {
  let mut lines: Vec<String> = Vec::new();
  for (idx, caps) in vp_block_re().captures_iter(text).enumerate() {
    let label = caps.get(2).map(|m| m.as_str().trim().to_string()).unwrap_or_default();
    let vid = label
      .split_whitespace()
      .next()
      .map(|s| s.to_string())
      .unwrap_or_else(|| (idx + 1).to_string());
    let body = caps.get(3).unwrap().as_str();
    lines.push(format!("=== {idx:03} | {vid} ==="));
    lines.push(body.to_string());
    lines.push(String::new());
  }
  lines.join("\n")
}

/// Dump all `विश्वास-प्रस्तुतिः` blocks of `md_path` into compact editable
/// text, optionally writing it to `out_path`. Returns the dumped text.
pub fn dump_vp_blocks(md_path: &Path, out_path: Option<&Path>) -> Result<String> {
  let txt = std::fs::read_to_string(md_path)?;
  let dumped = dump_vp_blocks_from_text(&txt);
  if let Some(out_file) = out_path {
    if let Some(parent) = out_file.parent() {
      if !parent.as_os_str().is_empty() {
        std::fs::create_dir_all(parent)?;
      }
    }
    std::fs::write(out_file, &dumped)?;
  }
  Ok(dumped)
}

/// Parse a compact `=== NNN | label ===` dump back into `{index: body}`.
///
/// When `preserve_verse_breaks` is true, non-final non-empty lines receive
/// two trailing spaces for Markdown hard line breaks (skipping blank
/// paragraph dividers).
pub fn parse_edited_vp_blocks(
  edited_text: &str,
  preserve_verse_breaks: bool,
) -> Result<BTreeMap<usize, String>> {
  let re = block_header_re();
  let matches: Vec<_> = re.captures_iter(edited_text).collect();
  let mut out: BTreeMap<usize, String> = BTreeMap::new();
  for (i, caps) in matches.iter().enumerate() {
    let idx: usize = caps.get(1).unwrap().as_str().parse().unwrap_or(0);
    if out.contains_key(&idx) {
      return Err(MdError::msg(format!(
        "Duplicate block index {idx:03} in edited dump"
      )));
    }
    let start = caps.get(0).unwrap().end();
    let end = if i + 1 < matches.len() {
      matches[i + 1].get(0).unwrap().start()
    } else {
      edited_text.len()
    };
    let mut body = edited_text[start..end].trim_matches('\n').to_string();
    if preserve_verse_breaks && !body.is_empty() {
      let blines: Vec<&str> = body.split('\n').collect();
      let mut norm_lines: Vec<String> = Vec::with_capacity(blines.len());
      for (j, ln) in blines.iter().enumerate() {
        let stripped = ln.trim_end();
        if stripped.is_empty() {
          norm_lines.push(String::new());
        } else if j + 1 < blines.len() && !blines[j + 1].trim().is_empty() {
          norm_lines.push(format!("{stripped}  "));
        } else {
          norm_lines.push(stripped.to_string());
        }
      }
      body = norm_lines.join("\n");
    }
    out.insert(idx, body);
  }
  Ok(out)
}

/// Port of the Python `_ensure_proofreader_frontmatter` (private helper).
///
/// NOTE: faithfully reproduces the Python quirk that a scalar (non-array)
/// `proofreader = "..."` line is left untouched: the array-append regex
/// simply does not match, so the text is returned unchanged.
fn ensure_proofreader_frontmatter(text: &str, proofreader: &str) -> String {
  let fm_re = Regex::new(r"(?s)^(\+\+\+\n)(.*?)(\n\+\+\+)").unwrap();
  let Some(caps) = fm_re.captures(text) else { return text.to_string() };
  let fm_start = caps.get(1).unwrap().start();
  let fm_body = caps.get(2).unwrap().as_str().to_string();
  let header = caps.get(1).unwrap().as_str().to_string();
  let footer = caps.get(3).unwrap().as_str().to_string();
  let fm_end = caps.get(0).unwrap().end();
  let _ = fm_start;

  let updated_fm = if Regex::new(r"(?m)^\s*proofreader\s*=").unwrap().is_match(&fm_body) {
    if fm_body.contains(proofreader) {
      return text.to_string();
    }
    let arr_re = Regex::new(r"(?m)^(\s*proofreader\s*=\s*\[[^\]]*?)(\s*\])").unwrap();
    arr_re
      .replace(&fm_body, |caps: &regex::Captures<'_>| {
        let g1 = caps.get(1).unwrap().as_str();
        let g2 = caps.get(2).unwrap().as_str();
        if g1.trim_end().ends_with('"') || g1.trim_end().ends_with('\'') {
          format!("{g1}, \"{proofreader}\"{g2}")
        } else {
          format!("{g1}\"{proofreader}\"{g2}")
        }
      })
      .into_owned()
  } else {
    format!("{fm_body}\nproofreader = [\"{proofreader}\"]")
  };
  format!("{header}{updated_fm}{footer}{}", &text[fm_end..])
}

/// Options for [`apply_vp_blocks`] / [`apply_vp_blocks_in_text`], mirroring
/// the Python keyword arguments (defaults are the Python defaults).
#[derive(Debug, Clone)]
pub struct ApplyVpOptions {
  /// Proofreader recorded in TOML frontmatter; `None`/empty skips.
  pub proofreader: Option<String>,
  pub preserve_verse_breaks: bool,
  pub validate: bool,
  pub ignore_html_tags: Vec<String>,
  pub strict_markers: bool,
  pub check_headings: bool,
}

impl Default for ApplyVpOptions {
  fn default() -> Self {
    Self {
      proofreader: Some("Gemini 4 Hydrogen".to_string()),
      preserve_verse_breaks: true,
      validate: true,
      ignore_html_tags: vec![
        "details".to_string(),
        "summary".to_string(),
        "img".to_string(),
        "br".to_string(),
      ],
      strict_markers: true,
      check_headings: true,
    }
  }
}

/// Result of a successful apply (Python returned dict).
#[derive(Debug, Clone, PartialEq)]
pub struct ApplyVpResult {
  pub file: String,
  pub blocks: usize,
  pub mulams_verified: usize,
  pub flags: Vec<String>,
  pub ok: bool,
}

fn validation_bad_summary(report: &ocr_helper::ProofreadReport) -> String {
  let mut parts: Vec<String> = Vec::new();
  let mut push = |name: &str, present: bool, rendered: String| {
    if present {
      parts.push(format!("'{name}': {rendered}"));
    }
  };
  push("missing_pages", !report.missing_pages.is_empty(), format!("{:?}", report.missing_pages));
  push("duplicate_pages", !report.duplicate_pages.is_empty(), format!("{:?}", report.duplicate_pages));
  push("out_of_order_pages", !report.out_of_order_pages.is_empty(), format!("{:?}", report.out_of_order_pages));
  push("unspaced_page_markers", !report.unspaced_page_markers.is_empty(), format!("{:?}", report.unspaced_page_markers));
  push("leftover_tags", !report.leftover_tags.is_empty(), format!("{:?}", report.leftover_tags));
  push("duplicate_defs", !report.duplicate_defs.is_empty(), format!("{:?}", report.duplicate_defs));
  push("missing_defs", !report.missing_defs.is_empty(), format!("{:?}", report.missing_defs));
  push("orphan_defs", !report.orphan_defs.is_empty(), format!("{:?}", report.orphan_defs));
  push("duplicate_fn_prefixes", !report.duplicate_fn_prefixes.is_empty(), format!("{:?}", report.duplicate_fn_prefixes));
  push("self_identical_corrections", !report.self_identical_corrections.is_empty(), format!("{:?}", report.self_identical_corrections));
  push("both_empty_corrections", !report.both_empty_corrections.is_empty(), format!("{:?}", report.both_empty_corrections));
  push("empty_right_corrections", !report.empty_right_corrections.is_empty(), format!("{:?}", report.empty_right_corrections));
  push("inner_bracket_corrections", !report.inner_bracket_corrections.is_empty(), format!("{:?}", report.inner_bracket_corrections));
  push("multi_pipe_corrections", !report.multi_pipe_corrections.is_empty(), format!("{:?}", report.multi_pipe_corrections));
  push("nested_marker_corrections", !report.nested_marker_corrections.is_empty(), format!("{:?}", report.nested_marker_corrections));
  push("unclosed_brackets", !report.unclosed_brackets.is_empty(), format!("{:?}", report.unclosed_brackets));
  push("illegible_spans", !report.illegible_spans.is_empty(), format!("{:?}", report.illegible_spans));
  push("unbracketed_pipes", !report.unbracketed_pipes.is_empty(), format!("{:?}", report.unbracketed_pipes));
  push("html_tags", !report.html_tags.is_empty(), format!("{:?}", report.html_tags));
  push("odd_asterisk_paragraphs", !report.odd_asterisk_paragraphs.is_empty(), format!("{:?}", report.odd_asterisk_paragraphs));
  if let Some(issues) = &report.heading_issues {
    push("heading_issues", !issues.is_empty(), format!("{issues:?}"));
  }
  if let Some(scrambles) = &report.vertical_line_scrambles {
    push("vertical_line_scrambles", !scrambles.is_empty(), format!("{scrambles:?}"));
  }
  format!("{{{}}}", parts.join(", "))
}

/// Pure-text core of [`apply_vp_blocks`]: splice edited VP bodies into
/// `orig_txt`, optionally record the proofreader, verify `मूलम्` invariance
/// (against pre-edit blocks and, when `snapshot_expected` is given, against
/// the snapshot), and validate. Returns `(new_text, result)`; `file_name`
/// is used only for messages / `result.file`.
pub fn apply_vp_blocks_in_text(
  orig_txt: &str,
  edited_raw: &str,
  file_name: &str,
  snapshot_expected: Option<&[String]>,
  opts: &ApplyVpOptions,
) -> Result<(String, ApplyVpResult)> {
  let orig_mulams = extract_mulam_blocks(orig_txt);
  let edited = parse_edited_vp_blocks(edited_raw, opts.preserve_verse_breaks)?;
  let block_spans: Vec<(usize, usize)> = vp_block_re()
    .captures_iter(orig_txt)
    .map(|caps| {
      let g3 = caps.get(3).unwrap();
      (g3.start(), g3.end())
    })
    .collect();
  if edited.len() != block_spans.len() {
    return Err(MdError::msg(format!(
      "Block count mismatch in {file_name}: edited has {}, file has {}",
      edited.len(),
      block_spans.len()
    )));
  }

  let mut pieces: Vec<String> = Vec::new();
  let mut last = 0usize;
  for (idx, (body_start, body_end)) in block_spans.iter().enumerate() {
    let Some(body) = edited.get(&idx) else {
      return Err(MdError::msg(format!(
        "Missing block index {idx:03} in edited dump"
      )));
    };
    pieces.push(orig_txt[last..*body_start].to_string());
    pieces.push(body.clone());
    last = *body_end;
  }
  pieces.push(orig_txt[last..].to_string());
  let mut new_txt = pieces.join("");

  if let Some(proofreader) = opts.proofreader.as_deref() {
    if !proofreader.is_empty() {
      new_txt = ensure_proofreader_frontmatter(&new_txt, proofreader);
    }
  }

  let mulams_verified = verify_mulam_invariance(
    Path::new(file_name),
    Some(&orig_mulams),
    None,
    None,
    Some(&new_txt),
  )?;
  if let Some(expected) = snapshot_expected {
    verify_mulam_invariance(
      Path::new(file_name),
      Some(expected),
      None,
      None,
      Some(&new_txt),
    )?;
  }

  let mut flags: Vec<String> = Vec::new();
  let mut ok = true;
  if opts.validate {
    let report = ocr_helper::validate_proofread_markdown(
      &new_txt,
      &ValidateOptions {
        expected_pages: None,
        ignore_html_tags: opts.ignore_html_tags.clone(),
        check_headings: opts.check_headings,
        ignore_unspaced_page_markers: false,
        strict_markers: opts.strict_markers,
        check_vertical_scrambles: false,
      },
    );
    ok = report.ok;
    flags = report.flags.clone();
    if !ok {
      return Err(MdError::msg(format!(
        "Validation failed for {file_name}: {}",
        validation_bad_summary(&report)
      )));
    }
  }

  Ok((
    new_txt,
    ApplyVpResult {
      file: file_name.to_string(),
      blocks: block_spans.len(),
      mulams_verified,
      flags,
      ok,
    },
  ))
}

/// Splice edited `विश्वास-प्रस्तुतिः` blocks from `edited_path` back into
/// `md_path` safely.
///
/// Verifies exact block counts, 100% byte-for-byte `मूलम्` invariance (both
/// against pre-edit file contents and against `snapshot_path` when given),
/// and `validate_proofread_markdown` BEFORE overwriting `md_path`.
/// `snapshot_root` is only used to look the file up in the snapshot
/// (relative-path keys) when `snapshot_path` is given.
pub fn apply_vp_blocks(
  md_path: &Path,
  edited_path: &Path,
  snapshot_path: Option<&Path>,
  snapshot_root: Option<&Path>,
  opts: &ApplyVpOptions,
) -> Result<ApplyVpResult> {
  let orig_txt = std::fs::read_to_string(md_path)?;
  let edited_raw = std::fs::read_to_string(edited_path)?;
  let file_name = md_path
    .file_name()
    .map(|s| s.to_string_lossy().into_owned())
    .unwrap_or_else(|| md_path.display().to_string());

  // Resolve the snapshot expectation up front (same error messages as the
  // Python verify step, which runs after splicing).
  let snapshot_expected: Option<Vec<String>> = match snapshot_path {
    Some(snap_path) => {
      let snap = load_snapshot(snap_path)?;
      match lookup_snapshot_entry(&snap, md_path, snapshot_root) {
        Some(found) => Some(found.clone()),
        None => {
          return Err(MdError::msg(format!(
            "{file_name} not found in snapshot {}",
            snap_path.display()
          )))
        }
      }
    }
    None => None,
  };

  let (new_txt, mut result) = apply_vp_blocks_in_text(
    &orig_txt,
    &edited_raw,
    &file_name,
    snapshot_expected.as_deref(),
    opts,
  )?;
  result.file = md_path.display().to_string();

  std::fs::write(md_path, &new_txt)?;
  Ok(result)
}

/// CLI entry point mirroring the Python `main()` subcommands:
/// `snapshot <target> <snapshot.json>`, `dump <md> <out.txt>`,
/// `apply <md> <edited.txt> [--snapshot F] [--proofreader NAME]
/// [--no-verse-breaks] [--no-validate]`, and
/// `verify <target> <snapshot.json>`. `args` excludes the program name.
/// Returns the process exit code (0 on success).
pub fn main_cli(args: &[String]) -> Result<i32> {
  let Some(cmd) = args.first().map(|s| s.as_str()) else {
    return Err(MdError::msg("the following arguments are required: cmd".to_string()));
  };
  match cmd {
    "snapshot" => {
      let (target, snap_json) = two_args(args, "snapshot")?;
      let snap = snapshot_mulam(Path::new(target), Some(Path::new(snap_json)))?;
      let total: usize = snap.values().map(|v| v.len()).sum();
      println!(
        "Snapshotted {total} मूलम् blocks across {} files -> {snap_json}",
        snap.len()
      );
      Ok(0)
    }
    "dump" => {
      let (md_path, out_path) = two_args(args, "dump")?;
      let dumped = dump_vp_blocks(Path::new(md_path), Some(Path::new(out_path)))?;
      let count = block_header_re().find_iter(&dumped).count();
      println!(
        "Dumped {count} विश्वास-प्रस्तुतिः blocks from {} -> {out_path}",
        Path::new(md_path)
          .file_name()
          .map(|s| s.to_string_lossy().into_owned())
          .unwrap_or_else(|| md_path.to_string())
      );
      Ok(0)
    }
    "apply" => {
      let md_path = args.get(1).cloned().ok_or_else(|| MdError::msg("apply: missing md_path".to_string()))?;
      let edited_path = args.get(2).cloned().ok_or_else(|| MdError::msg("apply: missing edited_path".to_string()))?;
      let mut snapshot: Option<PathBuf> = None;
      let mut proofreader: Option<String> = Some("Gemini 4 Hydrogen".to_string());
      let mut preserve_verse_breaks = true;
      let mut validate = true;
      let mut i = 3;
      while i < args.len() {
        match args[i].as_str() {
          "--snapshot" => {
            i += 1;
            snapshot = Some(PathBuf::from(args.get(i).cloned().ok_or_else(|| {
              MdError::msg("--snapshot requires a value".to_string())
            })?));
          }
          "--proofreader" => {
            i += 1;
            let v = args.get(i).cloned().unwrap_or_default();
            proofreader = if v.is_empty() { None } else { Some(v) };
          }
          "--no-verse-breaks" => preserve_verse_breaks = false,
          "--no-validate" => validate = false,
          other => return Err(MdError::msg(format!("apply: unrecognized argument: {other}"))),
        }
        i += 1;
      }
      let opts = ApplyVpOptions {
        proofreader,
        preserve_verse_breaks,
        validate,
        ..Default::default()
      };
      let res = apply_vp_blocks(
        Path::new(&md_path),
        Path::new(&edited_path),
        snapshot.as_deref(),
        None,
        &opts,
      )?;
      println!(
        "APPLIED & VERIFIED {}: {} VP blocks, {} [[OLD|NEW]] flags, {} मूलम् intact, ok={}",
        Path::new(&md_path)
          .file_name()
          .map(|s| s.to_string_lossy().into_owned())
          .unwrap_or_else(|| md_path.clone()),
        res.blocks,
        res.flags.len(),
        res.mulams_verified,
        res.ok
      );
      Ok(0)
    }
    "verify" => {
      let (target, snap_json) = two_args(args, "verify")?;
      let target_path = Path::new(target);
      let root = if target_path.is_dir() { Some(target_path) } else { None };
      let files = iter_md_files(&[target_path.to_path_buf()])?;
      let mut total = 0usize;
      for f in &files {
        total += verify_mulam_invariance(
          f,
          None,
          Some(Path::new(snap_json)),
          root,
          None,
        )?;
      }
      println!("VERIFIED {total} मूलम् blocks across {} files: 100% intact", files.len());
      Ok(0)
    }
    other => Err(MdError::msg(format!("invalid choice: '{other}'"))),
  }
}

fn two_args<'a>(args: &'a [String], cmd: &str) -> Result<(&'a str, &'a str)> {
  let a = args.get(1).ok_or_else(|| MdError::msg(format!("{cmd}: missing argument")))?;
  let b = args.get(2).ok_or_else(|| MdError::msg(format!("{cmd}: missing argument")))?;
  Ok((a.as_str(), b.as_str()))
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::fs;

  const SAMPLE_MD: &str = r##"+++
title = "०१ प्रथमः सर्गः"
+++

[[P1]]
<details open><summary>विश्वास-प्रस्तुतिः - 1.1</summary>

सीतारामयशोमञ्जु  
रामभद्रं नमाम्यहम् ॥ १ ॥

</details>

<details><summary>मूलम्</summary>

सीतारामयशोमञ्जु  
रामभद्रं नमाम्यहम् ॥ १ ॥

</details>

<details open><summary>विश्वास-प्रस्तुतिः</summary>

गद्यम् एकम्।

गद्यं द्वितीयम्।

</details>

<details><summary>मूलम्</summary>

गद्यम् एकम्।

</details>
"##;

  fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mdc_vp_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
  }

  #[test]
  fn snapshot_dump_apply_roundtrip() {
    let dir = temp_dir("roundtrip");
    let md_file = dir.join("01_sarga.md");
    fs::write(&md_file, SAMPLE_MD).unwrap();
    let snap_file = dir.join("mulam_snap.json");
    let dump_file = dir.join("01_sarga.vp.txt");

    let snap = snapshot_mulam(&dir, Some(&snap_file)).unwrap();
    assert!(snap_file.exists());
    assert_eq!(snap["01_sarga.md"].len(), 2);

    let dumped = dump_vp_blocks(&md_file, Some(&dump_file)).unwrap();
    assert!(dumped.contains("=== 000 | 1.1 ==="), "{dumped}");
    assert!(dumped.contains("=== 001 | 2 ==="), "{dumped}");

    let edited = dumped
      .replace(
        "सीतारामयशोमञ्जु  \nरामभद्रं नमाम्यहम् ॥ १ ॥",
        "सीता-राम-यशो-मञ्जु\nराम-भद्रं नमाम्य् अहम् ॥ १ ॥",
      )
      .replace(
        "गद्यम् एकम्।\n\nगद्यं द्वितीयम्।",
        "गद्यम् [[एकम|एकम्]]।\n\nगद्यं द्वितीयम्।",
      );
    fs::write(&dump_file, &edited).unwrap();

    let res = apply_vp_blocks(
      &md_file,
      &dump_file,
      Some(&snap_file),
      None,
      &ApplyVpOptions::default(),
    )
    .unwrap();
    assert!(res.ok);
    assert_eq!(res.blocks, 2);
    assert_eq!(res.mulams_verified, 2);

    let updated = fs::read_to_string(&md_file).unwrap();
    assert!(updated.contains("proofreader = [\"Gemini 4 Hydrogen\"]"), "{updated}");
    assert!(updated.contains("सीता-राम-यशो-मञ्जु  \nराम-भद्रं नमाम्य् अहम् ॥ १ ॥"), "{updated}");
    assert!(updated.contains("गद्यम् [[एकम|एकम्]]।\n\nगद्यं द्वितीयम्।"), "{updated}");
    assert!(updated.contains("सीतारामयशोमञ्जु  \nरामभद्रं नमाम्यहम् ॥ १ ॥"), "{updated}");
    assert_eq!(
      verify_mulam_invariance(&md_file, None, Some(&snap_file), None, None).unwrap(),
      2
    );
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn apply_rejects_mulam_tampering_against_snapshot() {
    let dir = temp_dir("tamper");
    let md_file = dir.join("01.md");
    fs::write(&md_file, SAMPLE_MD).unwrap();
    let snap_file = dir.join("snap.json");
    let dump_file = dir.join("01.vp.txt");
    snapshot_mulam(&md_file, Some(&snap_file)).unwrap();
    dump_vp_blocks(&md_file, Some(&dump_file)).unwrap();

    let tampered = SAMPLE_MD.replace(
      "<details><summary>मूलम्</summary>\n\nगद्यम् एकम्।",
      "<details><summary>मूलम्</summary>\n\nगद्यं परिवर्तितम्।",
    );
    fs::write(&md_file, &tampered).unwrap();

    let err = apply_vp_blocks(
      &md_file,
      &dump_file,
      Some(&snap_file),
      None,
      &ApplyVpOptions::default(),
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("मूलम् mismatch"), "{err}");
    assert!(err.contains("block 1"), "{err}");
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn apply_rejects_block_count_mismatch_and_invalid_markers() {
    let dir = temp_dir("badcount");
    let md_file = dir.join("01.md");
    fs::write(&md_file, SAMPLE_MD).unwrap();
    let dump_file = dir.join("01.vp.txt");

    fs::write(&dump_file, "=== 000 | 1.1 ===\nकेवलम् एकम्।\n").unwrap();
    let err = apply_vp_blocks(&md_file, &dump_file, None, None, &ApplyVpOptions::default())
      .unwrap_err()
      .to_string();
    assert!(err.contains("Block count mismatch"), "{err}");

    let bad_dump = "=== 000 | 1.1 ===\nसीता [[अपूर्णम्\n\n=== 001 | 2 ===\nगद्यम् एकम्।\n";
    fs::write(&dump_file, bad_dump).unwrap();
    let err = apply_vp_blocks(&md_file, &dump_file, None, None, &ApplyVpOptions::default())
      .unwrap_err()
      .to_string();
    assert!(err.contains("Validation failed"), "{err}");
    assert_eq!(fs::read_to_string(&md_file).unwrap(), SAMPLE_MD);
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn existing_proofreader_appends_without_duplication() {
    let dir = temp_dir("proofreader");
    let md_text = SAMPLE_MD.replace(
      "title = \"०१ प्रथमः सर्गः\"",
      "title = \"०१ प्रथमः सर्गः\"\nproofreader = [\"Human Editor\"]",
    );
    let md_file = dir.join("01.md");
    fs::write(&md_file, &md_text).unwrap();
    let dump_file = dir.join("01.vp.txt");
    dump_vp_blocks(&md_file, Some(&dump_file)).unwrap();

    apply_vp_blocks(&md_file, &dump_file, None, None, &ApplyVpOptions::default()).unwrap();
    let out = fs::read_to_string(&md_file).unwrap();
    assert!(
      out.contains("proofreader = [\"Human Editor\", \"Gemini 4 Hydrogen\"]"),
      "{out}"
    );

    apply_vp_blocks(&md_file, &dump_file, None, None, &ApplyVpOptions::default()).unwrap();
    let out2 = fs::read_to_string(&md_file).unwrap();
    assert_eq!(out2.matches("Gemini 4 Hydrogen").count(), 1);
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn cli_workflow() {
    let dir = temp_dir("cli");
    let md_file = dir.join("01.md");
    fs::write(&md_file, SAMPLE_MD).unwrap();
    let snap_file = dir.join("snap.json");
    let dump_file = dir.join("01.vp.txt");

    let run = |args: Vec<String>| main_cli(&args).unwrap();
    assert_eq!(
      run(vec![
        "snapshot".to_string(),
        dir.display().to_string(),
        snap_file.display().to_string()
      ]),
      0
    );
    assert_eq!(
      run(vec![
        "dump".to_string(),
        md_file.display().to_string(),
        dump_file.display().to_string()
      ]),
      0
    );
    assert_eq!(
      run(vec![
        "apply".to_string(),
        md_file.display().to_string(),
        dump_file.display().to_string(),
        "--snapshot".to_string(),
        snap_file.display().to_string()
      ]),
      0
    );
    assert_eq!(
      run(vec![
        "verify".to_string(),
        dir.display().to_string(),
        snap_file.display().to_string()
      ]),
      0
    );
    let snap: serde_json::Value =
      serde_json::from_str(&fs::read_to_string(&snap_file).unwrap()).unwrap();
    assert!(snap["01.md"][0]
      .as_str()
      .unwrap()
      .starts_with("सीतारामयशोमञ्जु"));
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn parse_and_ensure_edges() {
    let parsed = parse_edited_vp_blocks(
      "=== 000 | 1.1 ===\nline1\nline2\n\npara2\n=== 001 | 2 ===\nsingle\n",
      true,
    )
    .unwrap();
    assert_eq!(parsed[&0], "line1  \nline2\n\npara2");
    assert_eq!(parsed[&1], "single");

    let no_break =
      parse_edited_vp_blocks("=== 000 | x ===\nline1\nline2\n", false).unwrap();
    assert_eq!(no_break[&0], "line1\nline2");

    // Missing proofreader line -> inserted.
    assert_eq!(
      ensure_proofreader_frontmatter("+++\ntitle = \"T\"\n+++\nBody\n", "Gemini 4 Hydrogen"),
      "+++\ntitle = \"T\"\nproofreader = [\"Gemini 4 Hydrogen\"]\n+++\nBody\n"
    );
    // Scalar proofreader line -> Python quirk: unchanged.
    let scalar = "+++\nproofreader = \"Human\"\n+++\nBody\n";
    assert_eq!(ensure_proofreader_frontmatter(scalar, "Gemini"), scalar);
    assert_eq!(
      extract_mulam_blocks("<details><summary>मूलम् - 1</summary>\n\nabc\n\n</details>"),
      vec!["abc".to_string()]
    );
  }
}
