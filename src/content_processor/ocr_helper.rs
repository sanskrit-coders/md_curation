//! Port of `md_curation.content_processor.ocr_helper`.
//!
//! Signature choices for the PyO3 layer (see also the rustdoc on each
//! function):
//! - Pure `&str -> String` Python functions keep that shape.
//! - Python functions taking an `MdFile` (`get/set/remove_llm_proofreading_state`,
//!   `complete_llm_proofreading`) are provided in three forms: pure
//!   content transforms (`*_in_text` / `*_from_text` /
//!   `strip_llm_proofreading_state`), `&Path`-based file variants that
//!   splice the frontmatter/body raw text (frontmatter is preserved
//!   verbatim except in `complete_llm_proofreading`, which re-emits it
//!   with the updated `proofreader` list), and the `audit_*_dir`
//!   functions which likewise read files themselves and strip
//!   frontmatter. The PyO3 layer can adapt `MdFile` objects onto the
//!   `&Path` variants (or feed `MdFile.read()` content into the pure
//!   variants and hand the result back to `MdFile.dump_to_file`).
//! - Python `dict` reports become typed structs (e.g.
//!   [`ProofreadReport`]); Python `list[dict]` become `Vec` of structs.
//! - Python `ValueError`/`NotADirectoryError` become [`MdError::msg`].
//! - Python functions with many keyword-only options take an `*Options`
//!   struct with a `Default` matching the Python defaults.
//! - PIL image functions operate on `image::DynamicImage` (the
//!   `image` crate is configured with png/jpeg features only, so
//!   tiff/webp inputs that Pillow accepted will error on open).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use fancy_regex::Regex as FancyRegex;
use regex::Regex;
use unicode_normalization::UnicodeNormalization;

use crate::brahmic;
use crate::charmap::CharMap;
use crate::content_processor::details::common::{self, DetailBlock};
use crate::content_processor::details::model::Detail;
use crate::content_processor::section_helper;
use crate::content_processor::space_helper;
use crate::error::{MdError, Result};
use crate::utils::patterns;

fn fancy(pattern: &str) -> FancyRegex {
  FancyRegex::new(pattern).unwrap()
}

fn plain(pattern: &str) -> Regex {
  Regex::new(pattern).unwrap()
}

fn fancy_sub(text: &str, pattern: &str, replacement: &str) -> String {
  fancy(pattern).replace_all(text, replacement).into_owned()
}

fn plain_sub(text: &str, pattern: &str, replacement: &str) -> String {
  plain(pattern).replace_all(text, replacement).into_owned()
}

fn char_len(s: &str) -> usize {
  s.chars().count()
}

/// Slice `s` by char (code-point) indices `[start, end)`.
fn char_slice(s: &str, start: usize, end: usize) -> String {
  if end <= start {
    return String::new();
  }
  s.chars().skip(start).take(end - start).collect()
}

fn byte_to_char(s: &str, byte_index: usize) -> usize {
  s[..byte_index.min(s.len())].chars().count()
}

fn fullmatch_plain(re: &Regex, text: &str) -> bool {
  re.find(text).map(|m| m.start() == 0 && m.end() == text.len()).unwrap_or(false)
}

/// Escape a literal string for embedding in a regex pattern.
fn escape_literal(s: &str) -> String {
  let mut out = String::with_capacity(s.len());
  for c in s.chars() {
    if matches!(
      c,
      '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$' | '#' | '&' | '-' | '~'
    ) {
      out.push('\\');
    }
    out.push(c);
  }
  out
}

/// Round to 4 decimal places, mirroring Python `round(x, 4)` for the
/// (non-tie) values these scorers produce.
fn round4(x: f64) -> f64 {
  (x * 10000.0).round() / 10000.0
}

// ---------------------------------------------------------------------------
// Private ports of the lazy `doc_curation.sanskrit.fixer` helpers used by
// this module (`fix_bad_anunaasikas`, `fix_lazy_anusvaara` core,
// `fix_accent_typos`, and the composite `fix_anunaasikaadi`).
// ---------------------------------------------------------------------------

/// Port of `doc_curation.sanskrit.fixer.fix_bad_anunaasikas`.
fn fix_bad_anunaasikas(text: &str) -> String {
  // (pattern, replacement) in the Python dict's insertion order.
  let replacements: &[(&str, &str)] = &[
    (r"[ञणम](्[क-घ])", "ङ$1"),
    (r"[ङनणम](्[च-झ])", "ञ$1"),
    (r"[ञङनम](्[ट-ढ])", "ण$1"),
    (r"म्([श])", "ं$1"),
    (r"ं$", "म्"),
    (r"ं(\**\s*[अ-औ।॥])", "म्$1"),
    (r"म्(\**\s+[क-नय-ह])", "ं$1"),
  ];
  let mut output = String::new();
  for segment in split_heading_segments(text) {
    let mut c = segment;
    for (pattern, replacement) in replacements {
      c = plain_sub(&c, pattern, replacement);
    }
    c = c.replace("ंल् ", "ल्ँ ");
    output.push_str(&c);
  }
  output
}

/// Split like Python `regex.split(r"(?<=\n|^)(#.+)(?=\n|$)", text)`:
/// heading lines become their own segments, the preceding text keeps its
/// trailing newline, and the following segment starts with the newline.
fn split_heading_segments(text: &str) -> Vec<String> {
  let chars: Vec<char> = text.chars().collect();
  let mut segments: Vec<String> = Vec::new();
  let mut seg_start = 0usize;
  let mut i = 0usize;
  while i < chars.len() {
    if chars[i] == '#' && (i == 0 || chars[i - 1] == '\n') {
      // Heading segment runs to (but excludes) the next newline.
      let mut j = i;
      while j < chars.len() && chars[j] != '\n' {
        j += 1;
      }
      if j > i {
        segments.push(chars[seg_start..i].iter().collect());
        segments.push(chars[i..j].iter().collect());
        seg_start = j;
        i = j;
        continue;
      }
    }
    i += 1;
  }
  segments.push(chars[seg_start..].iter().collect());
  segments
}

/// Port of `doc_curation.sanskrit.fixer._fix_lazy_anusvaara_core`
/// (Devanagari, `ignore_padaanta=True`, `omit_yrl=True`), preserving
/// whitespace exactly by fixing token-by-token.
fn fix_lazy_anusvaara_core(text: &str) -> String {
  let text = plain_sub(text, "ं+", "ं");
  let text = text.replace("ंऽ", "ऽं");
  let text = fancy_sub(&text, r"ं(?= +[।॥])", "म्");
  if text.is_empty() {
    return text;
  }
  let mut out = String::with_capacity(text.len());
  let mut token = String::new();
  let flush = |token: &mut String, out: &mut String| {
    if token.is_empty() {
      return;
    }
    if token.chars().all(|c| c.is_whitespace()) {
      out.push_str(token);
    } else {
      match brahmic::fix_lazy_anusvaara(token, "devanagari", false, true) {
        Ok(fixed) => out.push_str(&fixed),
        Err(_) => out.push_str(token),
      }
    }
    token.clear();
  };
  let mut prev_ws: Option<bool> = None;
  for c in text.chars() {
    let ws = c.is_whitespace();
    if prev_ws == Some(ws) || prev_ws.is_none() {
      token.push(c);
    } else {
      flush(&mut token, &mut out);
      token.push(c);
    }
    prev_ws = Some(ws);
  }
  flush(&mut token, &mut out);
  out
}

/// Port of `doc_curation.sanskrit.fixer.fix_anunaasikaadi` at level 0.
fn fix_anunaasikaadi(text: &str) -> String {
  let text = misc_manipravaala_typos(text);
  let text = fix_bad_anunaasikas(&text);
  fix_lazy_anusvaara_core(&text)
}

/// Port of `doc_curation.sanskrit.fixer.fix_accent_typos`.
fn fix_accent_typos(text: &str) -> String {
  let acc = patterns::ACCENTS;
  let mut c = text.to_string();
  let subs: &[(String, &str)] = &[
    ("(॒){2,}".to_string(), "॒"),
    ("(॑){2,}".to_string(), "॑"),
    (format!("({acc})(ः)"), "$2$1"),
    (format!("({acc})(ँ)+\\1?"), "$2$1"),
    (format!(r"(?<![यलव]्)(ँ{acc}?)([यलव]्)"), "$2$1"),
    (format!("({acc})([यलव]्ँ)"), "$2$1"),
    (r"([यलव]्ँ)(वै|वा अ|य॒?ज्ञ|वाव |लो॒?क)".to_string(), "$1 $2"),
  ];
  for (pattern, replacement) in subs {
    c = fancy_sub(&c, pattern, replacement);
  }
  c = c.replace("\u{f185}", "३॒॑");
  c = c.replace("\u{f184}\u{f1a2}", "१॒॑");
  c = c.replace("\u{f131}", "ᳶ");
  c = plain_sub(&c, "[\u{e001}\u{e04e}]", "ँ");
  c = c.replace("\u{f176}", "॑");
  c
}

// ---------------------------------------------------------------------------
// `redo_upapada_sandhis` (level="svara") subset port, used by
// `fix_hyphenation`. The Python original delegates the actual joining to
// the external `sandhi` package; below is a table-driven port of its
// first-candidate svara-sandhi rules (savarna-dirgha, guna, vrddhi,
// yan, and the e/o + a -> pūrvārūpa "Z" avagraha placeholder quirk).
// Lexical apavada exceptions of the `sandhi` package (specific words
// taking prakrti-bhava) are NOT ported; for those inputs this returns
// the regular sandhi where Python might return the unjoined pair.
// ---------------------------------------------------------------------------

fn is_independent_vowel_char(c: char) -> bool {
  matches!(
    c,
    'अ' | 'आ' | 'इ' | 'ई' | 'उ' | 'ऊ' | 'ऋ' | 'ॠ' | 'ऌ' | 'ॡ' | 'ए' | 'ऐ' | 'ओ' | 'औ'
  )
}

fn is_indep_vowel_pattern_char(c: char) -> bool {
  let cp = c as u32;
  (0x0904..=0x094c).contains(&cp)
    || cp == 0x0960
    || cp == 0x0961
    || (0x0972..=0x0977).contains(&cp)
    || cp == 0xa8fe
}

fn is_non_digit_non_danda(c: char) -> bool {
  let cp = c as u32;
  (0x0900..=0x0963).contains(&cp) || (0x0970..=0x097f).contains(&cp)
}

fn matra_of_indep_vowel(c: char) -> Option<&'static str> {
  Some(match c {
    'अ' => "",
    'आ' => "ा",
    'इ' => "ि",
    'ई' => "ी",
    'उ' => "ु",
    'ऊ' => "ू",
    'ऋ' => "ृ",
    'ॠ' => "ॄ",
    'ऌ' => "ॢ",
    'ॡ' => "ॣ",
    'ए' => "े",
    'ऐ' => "ै",
    'ओ' => "ो",
    'औ' => "ौ",
    _ => return None,
  })
}

/// Classify a final vowel (independent or dependent) of `prev`.
/// Returns (stem, vowel) where vowel is the independent form.
fn split_final_vowel(prev: &str) -> Option<(String, char)> {
  let chars: Vec<char> = prev.chars().collect();
  let last = *chars.last()?;
  if is_independent_vowel_char(last) {
    return Some((chars[..chars.len() - 1].iter().collect(), last));
  }
  let matra_to_indep: &[(char, char)] = &[
    ('ा', 'आ'),
    ('ि', 'इ'),
    ('ी', 'ई'),
    ('ु', 'उ'),
    ('ू', 'ऊ'),
    ('ृ', 'ऋ'),
    ('ॄ', 'ॠ'),
    ('ॢ', 'ऌ'),
    ('ॣ', 'ॡ'),
    ('े', 'ए'),
    ('ै', 'ऐ'),
    ('ो', 'ओ'),
    ('ौ', 'औ'),
  ];
  for (matra, indep) in matra_to_indep {
    if last == *matra {
      return Some((chars[..chars.len() - 1].iter().collect(), *indep));
    }
  }
  let cp = last as u32;
  if (0x0915..=0x0939).contains(&cp) || (0x0958..=0x095f).contains(&cp) {
    // Consonant with inherent 'a'.
    return Some((prev.to_string(), 'अ'));
  }
  None
}

enum VowelMerge {
  /// Append a matra ("" = inherent a) after the stem.
  Matra(&'static str),
  /// Append this literal sequence after the stem.
  Seq(String),
  /// No sandhi: prev + upapada unchanged.
  Unchanged,
}

fn vowel_group_merge(v1: char, v2: char) -> VowelMerge {
  let a_group = |c: char| matches!(c, 'अ' | 'आ');
  let i_group = |c: char| matches!(c, 'इ' | 'ई');
  let u_group = |c: char| matches!(c, 'उ' | 'ऊ');
  let r_group = |c: char| matches!(c, 'ऋ' | 'ॠ');
  let m2 = matra_of_indep_vowel(v2).unwrap_or("");
  if a_group(v1) {
    if a_group(v2) {
      VowelMerge::Matra("ा")
    } else if i_group(v2) {
      VowelMerge::Matra("े")
    } else if u_group(v2) {
      VowelMerge::Matra("ो")
    } else if r_group(v2) {
      VowelMerge::Seq("र्".to_string())
    } else if v2 == 'ऌ' {
      VowelMerge::Seq("ल्".to_string())
    } else if v2 == 'ॡ' {
      VowelMerge::Unchanged
    } else if matches!(v2, 'ए' | 'ऐ') {
      VowelMerge::Matra("ै")
    } else {
      VowelMerge::Matra("ौ")
    }
  } else if i_group(v1) {
    if i_group(v2) {
      VowelMerge::Matra("ी")
    } else if v2 == 'ॡ' {
      VowelMerge::Unchanged
    } else {
      VowelMerge::Seq(format!("य{m2}"))
    }
  } else if u_group(v1) {
    if u_group(v2) {
      VowelMerge::Matra("ू")
    } else if v2 == 'ॡ' {
      VowelMerge::Unchanged
    } else {
      VowelMerge::Seq(format!("व{m2}"))
    }
  } else if r_group(v1) {
    if v2 == 'ऋ' {
      VowelMerge::Matra("ृ")
    } else if v2 == 'ॠ' {
      VowelMerge::Matra("ॄ")
    } else if v2 == 'ऌ' {
      if v1 == 'ऋ' {
        VowelMerge::Matra("ॢ")
      } else {
        VowelMerge::Unchanged
      }
    } else if v2 == 'ॡ' {
      VowelMerge::Unchanged
    } else {
      VowelMerge::Seq(format!("र{m2}"))
    }
  } else if v1 == 'ऌ' {
    if v2 == 'ऌ' {
      VowelMerge::Matra("ॢ")
    } else if v2 == 'ॡ' {
      VowelMerge::Unchanged
    } else if v2 == 'ऋ' {
      VowelMerge::Matra("ृ")
    } else if v2 == 'ॠ' {
      VowelMerge::Matra("ॄ")
    } else {
      VowelMerge::Seq(format!("ल{m2}"))
    }
  } else if v1 == 'ए' {
    if v2 == 'अ' {
      VowelMerge::Seq("ेZ".to_string())
    } else if v2 == 'ॡ' {
      VowelMerge::Unchanged
    } else {
      VowelMerge::Seq(format!("य{m2}"))
    }
  } else if v1 == 'ऐ' {
    if v2 == 'ॡ' {
      VowelMerge::Unchanged
    } else {
      VowelMerge::Seq(format!("ाय{m2}"))
    }
  } else if v1 == 'ओ' {
    if v2 == 'अ' {
      VowelMerge::Seq("ोZ".to_string())
    } else if v2 == 'ॡ' {
      VowelMerge::Unchanged
    } else {
      VowelMerge::Seq(format!("व{m2}"))
    }
  } else if v1 == 'औ' {
    if v2 == 'ॡ' {
      VowelMerge::Unchanged
    } else {
      VowelMerge::Seq(format!("ाव{m2}"))
    }
  } else {
    VowelMerge::Unchanged
  }
}

/// First-candidate svara sandhi of `prev + upapada` (see module note).
fn sandhi_sanskrit_svara(prev: &str, upapada: &str) -> String {
  let fallback = format!("{prev}{upapada}");
  let Some(v2) = upapada.chars().next() else { return fallback };
  if !is_independent_vowel_char(v2) {
    return fallback;
  }
  let Some((stem, v1)) = split_final_vowel(prev) else { return fallback };
  let rest: String = upapada.chars().skip(1).collect();
  match vowel_group_merge(v1, v2) {
    VowelMerge::Unchanged => fallback,
    VowelMerge::Matra(matra) => {
      if stem.is_empty() {
        let indep = match matra {
          "" => "अ",
          m => match m.chars().next() {
            Some(mc) => {
              let mapped = [
                ('ा', 'आ'), ('ि', 'इ'), ('ी', 'ई'), ('ु', 'उ'), ('ू', 'ऊ'), ('ृ', 'ऋ'),
                ('ॄ', 'ॠ'), ('ॢ', 'ऌ'), ('ॣ', 'ॡ'), ('े', 'ए'), ('ै', 'ऐ'), ('ो', 'ओ'),
                ('ौ', 'औ'),
              ]
              .iter()
              .find(|(m, _)| *m == mc)
              .map(|(_, i)| *i);
              return match mapped {
                Some(ic) => format!("{ic}{rest}"),
                None => fallback,
              };
            }
            None => "अ",
          },
        };
        format!("{indep}{rest}")
      } else {
        format!("{stem}{matra}{rest}")
      }
    }
    VowelMerge::Seq(seq) => {
      // Yan/variant consonant sequences (य/व/र/ल + vowel sign) attach
      // after a virama when the stem ends in a consonant letter:
      // कवि + उ -> कव्यु, कि + अ -> क्य. Sequences already starting
      // with a consonant+virama (र्/ल्) or a matra (ाय, ेZ) do not.
      let mut seq_chars = seq.chars();
      let first_seq = seq_chars.next();
      let second_seq = seq_chars.next();
      let stem_last_consonant = stem.chars().last().map(|c| {
        let cp = c as u32;
        (0x0915..=0x0939).contains(&cp) || (0x0958..=0x095f).contains(&cp)
      });
      let need_virama = matches!(stem_last_consonant, Some(true))
        && matches!(first_seq, Some(c) if { let cp = c as u32; (0x0915..=0x0939).contains(&cp) || (0x0958..=0x095f).contains(&cp) })
        && second_seq != Some('्');
      if need_virama {
        format!("{stem}्{seq}{rest}")
      } else {
        format!("{stem}{seq}{rest}")
      }
    }
  }
}

/// Port of `DevanagariScheme.redo_upapada_sandhis(text, level="svara")`
/// (see the sandhi note above).
fn redo_upapada_sandhis(text: &str) -> String {
  let is_base = |c: char| ('\u{0900}'..='\u{097f}').contains(&c) || c == '-';
  // Split into alternating base runs and separator runs.
  let mut tokens: Vec<(bool, String)> = Vec::new();
  let mut cur = String::new();
  let mut cur_is_base: Option<bool> = None;
  for c in text.chars() {
    let b = is_base(c);
    match cur_is_base {
      Some(cb) if cb == b => cur.push(c),
      Some(cb) => {
        tokens.push((cb, std::mem::take(&mut cur)));
        cur_is_base = Some(b);
        cur.push(c);
      }
      None => {
        cur_is_base = Some(b);
        cur.push(c);
      }
    }
  }
  if let Some(cb) = cur_is_base {
    tokens.push((cb, cur));
  }

  let mut out = String::new();
  for (is_base_run, pada) in &tokens {
    if !is_base_run || !pada.contains('-') {
      out.push_str(pada);
      continue;
    }
    // Split pada by (-+) keeping separators: word, hyphens, word, ...
    let mut parts: Vec<String> = vec![String::new()];
    for c in pada.chars() {
      if c == '-' {
        if parts.last().map(|s| s.ends_with('-')).unwrap_or(false) {
          parts.last_mut().unwrap().push(c);
        } else {
          parts.push("-".to_string());
        }
      } else if parts.last().map(|s| s.ends_with('-') || s.is_empty()).unwrap_or(false)
        && !parts.last().unwrap().is_empty()
      {
        parts.push(c.to_string());
      } else {
        parts.last_mut().unwrap().push(c);
      }
    }
    let mut upapadas_out: Vec<String> = Vec::new();
    for (index, upapada) in parts.iter().enumerate() {
      let is_hyphen_run = !upapada.is_empty() && upapada.chars().all(|c| c == '-');
      if index == 0 || is_hyphen_run {
        upapadas_out.push(upapada.clone());
        continue;
      }
      // Word token following a hyphen token (or, defensively, anything).
      let last_is_hyphen = upapadas_out
        .last()
        .map(|s| !s.is_empty() && s.chars().all(|c| c == '-'))
        .unwrap_or(false);
      if !last_is_hyphen {
        upapadas_out.push(upapada.clone());
        continue;
      }
      if upapadas_out.len() <= 1 {
        upapadas_out.push(upapada.clone());
        continue;
      }
      let prev_upapada = upapadas_out[upapadas_out.len() - 2].clone();
      if upapada.is_empty() || prev_upapada.is_empty() {
        upapadas_out.push(upapada.clone());
        continue;
      }
      let prev_last = prev_upapada.chars().last().unwrap();
      let up_first = upapada.chars().next().unwrap();
      if !(is_non_digit_non_danda(prev_last) && is_non_digit_non_danda(up_first)) {
        upapadas_out.push(upapada.clone());
        continue;
      }
      if !(is_indep_vowel_pattern_char(up_first) && prev_last != '्' && prev_upapada != "मन") {
        upapadas_out.push(upapada.clone());
        continue;
      }
      let joined = sandhi_sanskrit_svara(&prev_upapada, upapada);
      if joined.contains(upapada.as_str()) && joined.contains(prev_upapada.as_str()) {
        upapadas_out.push(upapada.clone());
      } else {
        let cut = upapadas_out.len() - 2;
        upapadas_out.truncate(cut);
        upapadas_out.push(joined);
      }
    }
    out.push_str(&upapadas_out.join(""));
  }
  out
}

/// Port of `doc_curation.sanskrit.seeker.is_sanskrit_nagari` (private).
/// Distinct Hindi-vocabulary matches, Tamil-script tokens, and
/// Devanagari tokens with Tamil-specific letters are counted once each;
/// text without Devanagari is not Sanskrit in Nagari.
fn is_sanskrit_nagari(text: &str, non_skt_threshold: i64) -> Result<bool> {
  if non_skt_threshold < 0 {
    return Err(MdError::msg("non_skt_threshold must be non-negative".to_string()));
  }
  if text.is_empty() || !plain(r"[\u0900-\u097F]").is_match(text) {
    return Ok(false);
  }
  const HINDI_WORDS: &str = "है|हैं|थी|थे|होगा|होगी|में|ने|को|से|द्वारा|लिये|का|के|की|गया|गयी|गये|हुआ|हुई|हुए|रहा|रही|रहे|किया|किये|कहा|कहते|बताया|बताते|नहीं|कैसे|क्या|यह|वह|वे|इस|उस|इन|उन|जिन|जिस|अपनी|अपने|तुम|आप|लोग|वाला|वाली|वाले|और|क्योंकि|लेकिन|जब|तब|यहाँ|वहाँ|होता|होती|होते|करना|करें|करो|लो|भी|ही|जो|कि";
  let hindi_pat = format!(r"(?<![\u0900-\u097F])(?:{HINDI_WORDS})(?![\u0900-\u097F])");
  let hindi_strings: HashSet<String> = fancy(&hindi_pat)
    .find_iter(text)
    .flatten()
    .map(|m| m.as_str().to_string())
    .collect();
  let tamil_strings: HashSet<String> = plain(r"[\u0B80-\u0BFF]+")
    .find_iter(text)
    .map(|m| m.as_str().to_string())
    .collect();
  let tamil_deva_pat = "[\u{900}-\u{97f}]*[\u{931}\u{929}\u{934}][\u{900}-\u{97f}]*";
  let tamil_transliterations: HashSet<String> = plain(tamil_deva_pat)
    .find_iter(text)
    .map(|m| m.as_str().to_string())
    .collect();
  let markers = hindi_strings.len() + tamil_strings.len() + tamil_transliterations.len();
  Ok((markers as i64) <= non_skt_threshold)
}

/// Get Markdown paths (as strings, sorted) under `dir_path` with many
/// Gemini OCR markers in Sanskrit Nagari. Defaults mirror the Python:
/// `regex_filter = r"\[\[[^\|]+\|(.+?)\]\]"`, `regex_min = 5`,
/// `hyphenated_min = 20` (both minimums inclusive).
pub fn get_gemini_flash_mangled_sanskrit_files(
  dir_path: &Path,
  regex_filter: &str,
  regex_min: i64,
  hyphenated_min: i64,
) -> Result<Vec<String>> {
  if !dir_path.is_dir() {
    return Err(MdError::msg(dir_path.display().to_string()));
  }
  if regex_min < 0 || hyphenated_min < 0 {
    return Err(MdError::msg("Match minimums must be non-negative".to_string()));
  }
  let file_re = fancy(regex_filter);
  let hyphenated_re = plain(r"[\u0900-\u097F]+-[\u0900-\u097F]+");
  let mut files: Vec<PathBuf> = Vec::new();
  collect_md_recursive(dir_path, &mut files);
  files.sort();
  let mut matching: Vec<String> = Vec::new();
  for file_path in files {
    if !file_path.is_file() {
      continue;
    }
    let content = std::fs::read_to_string(&file_path)?;
    if !is_sanskrit_nagari(&content, 10)? {
      continue;
    }
    if (file_re.find_iter(&content).count() as i64) < regex_min {
      continue;
    }
    if (hyphenated_re.find_iter(&content).count() as i64) < hyphenated_min {
      continue;
    }
    matching.push(file_path.display().to_string());
  }
  Ok(matching)
}

fn collect_md_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
  let Ok(entries) = std::fs::read_dir(dir) else { return };
  let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
  paths.sort();
  for p in paths {
    if p.is_dir() {
      collect_md_recursive(&p, out);
    } else if p.is_file() && p.extension().map(|e| e == "md").unwrap_or(false) {
      out.push(p);
    }
  }
}

pub fn fix_iast_for_pdfs(text: &str) -> String {
  let lower = patterns::LOWER_CASE_ISO;
  let upper = patterns::UPPER_CASE_ISO;
  let mut text = text.to_string();
  let pairs: Vec<(String, &str)> = vec![
    (format!(r"(n *\. *)(?={lower})"), "ṇ"),
    (r"( *˙n)(?=[kg])".to_string(), "ṇ"),
    (format!(r"(N *\. *)(?={upper})"), "Ṇ"),
    (format!(r"(c *\. *)(?={lower})"), "c̣"),
    (format!(r"(C *\. *)(?={lower})"), "C̣"),
    (format!(r"(d *\. *)(?={lower})"), "ḍ"),
    (format!(r"(D *\. *)(?={upper})"), "Ḍ"),
    (format!(r"(t *\. *)(?={lower})"), "ṭ"),
    (format!(r"(T *\. *)(?={upper})"), "Ṭ"),
    (format!(r"(s *\. *)(?={lower})"), "ṣ"),
    (format!(r"(S *\. *)(?={upper})"), "Ṣ"),
    (format!(r"(l *\. *)(?={lower})"), "ḷ"),
    (format!(r"(L *\. *)(?={upper})"), "Ḷ"),
    (format!(r"(r *\. *)(?={lower})"), "r̥"),
    (format!(r"(R *\. *)(?={upper})"), "R̥"),
    (format!(r"(h *\. *)(?={lower})"), "ḥ"),
    (r"(h *\. *)(?=[|:,])".to_string(), "ḥ"),
    (format!(r"(H *\. *)(?={upper})"), "Ḥ"),
    (format!(r"(m *\. *)(?={lower})"), "ṁ"),
    (r"( *˙m)".to_string(), "ṁ"),
    (format!(r"(M *\. *)(?={upper})"), "Ṁ"),
    (format!(r"(K\.)(?={lower})"), "Ḳ"),
    (format!(r"(k\.)(?={lower})"), "ḳ"),
  ];
  for (pat, repl) in &pairs {
    text = fancy_sub(&text, pat, repl);
  }
  let bars: &[(&str, &str)] = &[
    (r"¯\s*a", "ā"),
    (r"¯\s*i", "ī"),
    (r"¯?ı", "ī"),
    (r"¯\s*u", "ū"),
    ("¯r̥", "r̥̄"),
    ("¯l̥", "l̥̄"),
    (r"¯\s*A", "Ā"),
    (r"¯\s*I", "Ī"),
    (r"¯\s*U", "Ū"),
    (r"¯\s*e", "ē"),
    (r"¯\s*o", "ō"),
    ("l¯", "ḻ"),
    ("n¯", "ṉ"),
    ("N¯", "Ṉ"),
    ("r¯", "ṟ"),
    ("R¯", "ṟ"),
    ("¨a", "ä"),
    ("¨A", "Ä"),
    ("¨u", "ü"),
    ("¨U", "Ü"),
    ("˜n", "ñ"),
    ("˜N", "Ñ"),
  ];
  for (pat, repl) in bars {
    text = fancy_sub(&text, pat, repl);
  }
  text
}

pub fn fix_shuunya_ansvaaras(text: &str) -> String {
  let text = fancy_sub(text, r"(?<=[ऀ-ॣ])[०o]", "ं");
  fix_anunaasikaadi(&text)
}

pub fn fix_google_ocr_devanaagarii(text: &str, new_line_substitute: &str) -> String {
  let text = fix_dandas(text);
  let text = fancy_sub(&text, r"(?<=\n)[\-=]+ *(?=\n)", "");
  let text = fancy_sub(&text, r"(?<=\n)([०-९\d]+) *(?=\n)", "[[${1}]]");
  let text = fancy_sub(&text, "(?<=[ँ-९]):", "ः");
  let text = fancy_sub(&text, r"(?<=\S) ?\n", new_line_substitute);
  strip_word_continuation_dashes(&text)
}

pub fn fix_mid_shloka_empty_lines(text: &str) -> String {
  plain_sub(text, r"।\n\n+", "।  \n")
}

pub fn fix_dandas(text: &str) -> String {
  let text = fancy_sub(text, r"ll(?= +\n|$)", "॥");
  let text = fancy_sub(&text, r"l(?= +\n|$)", "।");
  let text = text.replace("||", "॥");
  let lines_out: Vec<String> = text
    .split('\n')
    .map(|line| {
      let stripped = line.trim();
      if stripped.starts_with('|') && stripped.ends_with('|') {
        line.to_string()
      } else {
        line.replace('|', "।")
      }
    })
    .collect();
  let text = lines_out.join("\n");
  let text = plain_sub(&text, r"।।।+", "…");
  text.replace("।।", "॥")
}

pub fn fix_tables(text: &str) -> String {
  let lines_out: Vec<String> = text
    .split('\n')
    .map(|line| {
      let stripped = line.trim();
      let mut chars = stripped.chars();
      let first_ok = matches!(chars.next(), Some('|') | Some('।'));
      let last_ok = matches!(stripped.chars().last(), Some('|') | Some('।'));
      if char_len(stripped) >= 2 && first_ok && last_ok {
        let l = line.replace('।', "|");
        let l = l.replace("-ः", "-:");
        l.replace("ः-", ":-")
      } else {
        line.to_string()
      }
    })
    .collect();
  lines_out.join("\n")
}

pub fn misc_manipravaala_typos(text: &str) -> String {
  let text = fix_dandas(text);
  // Python calls `fix_bad_anunaasikas(text)` and discards the result here
  // (the assignment happens in `fix_anunaasikaadi`); reproduced faithfully.
  let _ = fix_bad_anunaasikas(&text);
  let text = fancy_sub(&text, "(?<=[ँ-ॣ]):", "ः");
  let text = fancy_sub(&text, r"(?<=[ँ-ॣ])[sS]", "ऽ");
  fancy_sub(&text, r"(?<=[ऀ-ॣ])[०]", "॰")
}

/// Port of `misc_sanskrit_typos(text, strict=False, *args, **kwargs)`;
/// extra args/kwargs are ignored, as in the Python signature.
pub fn misc_sanskrit_typos(text: &str, strict: bool) -> String {
  let text = misc_manipravaala_typos(text);
  let text = fix_anunaasikaadi(&text);
  let text = fix_accent_typos(&text);
  let text = if strict {
    text.replace('ळ', "ल").replace('ढ़', "ढ")
  } else {
    text
  };
  fancy_sub(&text, "(?<=[अ-ौ]|[ॎ-ॣ]):", "ः")
}

pub fn fix_line_end_dashes(text: &str) -> String {
  fancy_sub(text, r"(?<=[ँ-ॣ])- +(?=[ँ-ॣ])", "")
}

pub fn fix_avagraha_quotations(text: &str) -> String {
  let text = fancy_sub(text, r"(?<=\s)ऽ", "\"");
  fancy_sub(&text, r"ऽ(?=\s)", "\"")
}

pub fn fix_hyphenation(text: &str) -> String {
  let text = redo_upapada_sandhis(text);
  let text = plain_sub(&text, r"-([ा-ौ])", "$1");
  plain_sub(&text, r"\*\*(.्) ", "$1** ")
}

pub fn fix_gemini_flash_errors(text: &str) -> String {
  let text = plain_sub(text, r"-न्त", "-अन्त");
  let text = fix_hyphenation(&text);
  let text = fancy_sub(&text, r"त्(?=[ -][चछ])", "च्");
  let text = fancy_sub(&text, r"(?<=च्[ -])श", "छ");
  let text = fancy_sub(&text, r"स्(?=[ -][चछश])", "श्");
  let text = plain_sub(&text, r"इति इत्य्", "इत्य्");
  let text = plain_sub(&text, r"अतैव", "अत एव");
  let text = plain_sub(&text, r"्-इ-", "ि");
  let text = fancy_sub(&text, r"(?<=ा)[अआ]", "");
  let text = fancy_sub(&text, r"(?<=[ँ-०])b", "ब");
  let text = fancy_sub(&text, r"(?<=[ँ-०])g", "ग");
  let text = plain_sub(&text, r"\\u0bca", "ॊ");
  let text = plain_sub(&text, r"\\u0bc5", "ॆ");
  plain_sub(&text, r"maय", "माय")
}

pub fn replace_casewise(text: &str, pattern: &str, replacement: &str) -> String {
  let text = fancy_sub(text, &pattern.to_lowercase(), &replacement.to_lowercase());
  fancy_sub(&text, &pattern.to_uppercase(), &replacement.to_uppercase())
}

pub fn fix_google_ocr_iast_iso(text: &str) -> String {
  let mut text = text.to_string();
  let pairs: &[(&str, &str)] = &[
    ("ş", "ṣ"),
    ("ņ", "ṇ"),
    ("Š|Ç", "Ś"),
    ("Ş|ș", "Ṣ"),
    ("ț|ṱ", "ṭ"),
    ("ḑ", "ḍ"),
    ("ä|ă|å|Ã", "ā"),
    ("ü|û", "ū"),
    ("õ", "ō"),
    ("Ï|ī|î", "Ī"),
    ("ě", "ē"),
  ];
  for (pat, repl) in pairs {
    text = replace_casewise(&text, pat, repl);
  }
  text = fancy_sub(&text, "ń(?=[kg])", "ṅ");
  text = fancy_sub(&text, "ń(?=[cj])", "ñ");
  fancy_sub(&text, r"(?<=[a-z])- +(?=[a-z])", "")
}

pub fn strip_word_continuation_dashes(text: &str) -> String {
  fancy_sub(text, r"(?<=\S)- +(?=\S)", "")
}

/// Replace every typo in `rules` (pairs of `(correct, typo)`, applied in
/// order) in `text`, mirroring `fix_typos`'s pandas loop semantics.
/// Typo strings containing commas are split on `,` as in the Python.
pub fn fix_typos_with_rules(text: &str, rules: &[(String, String)]) -> String {
  let mut text = text.to_string();
  for (correct, typo_field) in rules {
    for typo in typo_field.split(',') {
      if !typo.is_empty() {
        text = text.replace(typo, correct.as_str());
      }
    }
  }
  text
}

/// Load OCR typo rules from a TSV with header `correct\ttypo`.
pub fn load_ocr_typos(path: &Path) -> Result<Vec<(String, String)>> {
  let text = std::fs::read_to_string(path)?;
  let mut rules = Vec::new();
  for (idx, line) in text.lines().enumerate() {
    if idx == 0 {
      continue; // header: correct \t typo
    }
    if line.is_empty() {
      continue;
    }
    let mut parts = line.splitn(2, '\t');
    let correct = parts.next().unwrap_or("").to_string();
    let typo = parts.next().unwrap_or("").to_string();
    rules.push((correct, typo));
  }
  Ok(rules)
}

fn default_ocr_typos_tsv() -> Option<PathBuf> {
  if let Ok(env_path) = std::env::var("MD_CURATION_OCR_TYPOS_TSV") {
    if !env_path.is_empty() {
      return Some(PathBuf::from(env_path));
    }
  }
  let rel = "doc_curation/data/ocr_typos/sa/iast/manual.tsv";
  let mut candidates: Vec<PathBuf> = vec![
    PathBuf::from(rel),
    PathBuf::from(format!("../doc_curation/{rel}")),
    PathBuf::from(format!("../../doc_curation/{rel}")),
  ];
  if let Ok(home) = std::env::var("HOME") {
    candidates.push(PathBuf::from(format!(
      "{home}/gitland/sanskrit-coders/doc_curation/{rel}"
    )));
  }
  candidates.into_iter().find(|p| p.is_file())
}

/// Fix known IAST OCR typos using the `doc_curation` manual TSV rules
/// (`correct` / `typo` columns; typos split on commas). The TSV is
/// located via `$MD_CURATION_OCR_TYPOS_TSV`, then relative candidates
/// (`doc_curation/data/ocr_typos/sa/iast/manual.tsv` under the cwd,
/// `../doc_curation/...`, `../../doc_curation/...`, and
/// `~/gitland/sanskrit-coders/doc_curation/...`); when none exists this
/// returns [`MdError::msg`]. Prefer [`fix_typos_with_tsv`] /
/// [`load_ocr_typos`] + [`fix_typos_with_rules`] when the caller knows
/// the table location (as the PyO3 layer can, via the Python package).
pub fn fix_typos(text: &str) -> Result<String> {
  match default_ocr_typos_tsv() {
    Some(path) => fix_typos_with_tsv(text, &path),
    None => Err(MdError::msg(
      "ocr_typos manual.tsv not found (set MD_CURATION_OCR_TYPOS_TSV or use fix_typos_with_tsv)"
        .to_string(),
    )),
  }
}

/// [`fix_typos`] with an explicit TSV path.
pub fn fix_typos_with_tsv(text: &str, path: &Path) -> Result<String> {
  let rules = load_ocr_typos(path)?;
  Ok(fix_typos_with_rules(text, &rules))
}

pub fn fix_foxit(text: &str) -> String {
  fancy_sub(text, r"(\S) ᐀्", "र्$1")
}

pub fn fix_poppler_ocular(text: &str) -> String {
  let text = fancy_sub(
    text,
    r"([ \-])�(([क-ह]्)*([क-ह]))(?<![ा-ॏ])",
    "${1}${2}ि",
  );
  fancy_sub(&text, r"(([क-ह]्)*([क-ह][ा-ॏ]?))�(?=[ \-])", "र्$1")
}

pub fn fix_dangling_maatraas(text: &str) -> String {
  fancy_sub(text, r"(\*+)(\s+)([ऀ-ःऺ-ॏ])", "$3$1")
}

pub fn fix_pandoc_md(text: &str) -> String {
  let text = text.replace('\u{a0}', " ");
  let text = plain_sub(&text, r"\\\*", "_");
  let text = plain_sub(&text, r"\\_", "_");
  let text = fancy_sub(&text, r"(?<=\n) +", "");
  let text = plain_sub(&text, r"\*\*\*\*", "");
  space_helper::fix_markup(&text)
}

// ---------------------------------------------------------------------------
// LLM proofreading state block (`LLM_PROOFREADING_STATE_SUMMARY`).
// ---------------------------------------------------------------------------

pub const LLM_PROOFREADING_STATE_SUMMARY: &str = "LLM proofreading state";

fn find_llm_proofreading_state_block(text: &str) -> Option<DetailBlock> {
  let pat = escape_literal(LLM_PROOFREADING_STATE_SUMMARY);
  let blocks = common::parse_details(text, Some(&pat), false, true, false, false).ok()?;
  blocks.into_iter().next()
}

/// Remove an `LLM proofreading state` details block from Markdown body
/// text. Returns `(stripped_text, state_text_if_present)`.
pub fn strip_llm_proofreading_state(text: &str) -> (String, Option<String>) {
  let Some(block) = find_llm_proofreading_state_block(text) else {
    return (text.to_string(), None);
  };
  let map = CharMap::new(text);
  let state_text = block.body.clone();
  let before = text[..map.byte_index(block.start)].trim_end().to_string();
  let after = text[map.byte_index(block.end)..]
    .trim_start_matches('\n')
    .to_string();
  let stripped = if !before.is_empty() && !after.is_empty() {
    format!("{before}\n\n{after}")
  } else if !before.is_empty() {
    before
  } else {
    after
  };
  (stripped, Some(state_text))
}

/// Pure-text core of [`set_llm_proofreading_state`]: insert or update the
/// `LLM proofreading state` details block in body `content`.
/// Returns `(new_content, block_html)`.
pub fn set_llm_proofreading_state_in_text(content: &str, state_text: &str) -> (String, String) {
  let detail = Detail::new(
    Some(LLM_PROOFREADING_STATE_SUMMARY.to_string()),
    state_text.trim().to_string(),
  );
  let block_html = detail
    .to_md_html(None)
    .expect("Detail with a title renders")
    .trim()
    .to_string();
  let new_content = match find_llm_proofreading_state_block(content) {
    Some(existing) => {
      let map = CharMap::new(content);
      format!(
        "{}{}{}",
        &content[..map.byte_index(existing.start)],
        block_html,
        &content[map.byte_index(existing.end)..]
      )
    }
    None => {
      let body = content.trim_start_matches('\n');
      if body.is_empty() {
        block_html.clone()
      } else {
        format!("{block_html}\n\n{body}")
      }
    }
  };
  (new_content, block_html)
}

/// Read the `LLM proofreading state` block text from body `text`, if any.
pub fn get_llm_proofreading_state_from_text(text: &str) -> Option<String> {
  strip_llm_proofreading_state(text).1
}

// --- raw frontmatter handling for the &Path-based state functions ---

struct RawSplit {
  fm_prefix: String,
  fm_kind: Option<&'static str>, // "toml" | "yaml" | None
  body: String,
}

fn clear_bad(s: &str) -> String {
  curation_utils::file_helper::clear_bad_chars(s)
}

fn split_raw_md(raw: &str) -> RawSplit {
  let normalized = raw.trim_start_matches('\u{feff}').replace("\r\n", "\n");
  let lines: Vec<&str> = normalized.split('\n').collect();
  let first = lines
    .first()
    .map(|l| clear_bad(l).trim().to_string())
    .unwrap_or_default();
  for (kind, delim) in [("toml", "+++"), ("yaml", "---")] {
    if first == delim {
      if let Some(end_idx) = lines.iter().skip(1).position(|l| l.trim() == delim) {
        let end_idx = end_idx + 1;
        let fm_prefix = format!("{}\n", lines[..=end_idx].join("\n"));
        let body = lines[end_idx + 1..].join("\n");
        return RawSplit { fm_prefix, fm_kind: Some(kind), body };
      }
      break;
    }
  }
  RawSplit { fm_prefix: String::new(), fm_kind: None, body: normalized }
}

fn fm_inner(fm_prefix: &str) -> String {
  let trimmed = fm_prefix.trim_end_matches('\n');
  let lines: Vec<&str> = trimmed.split('\n').collect();
  if lines.len() < 2 {
    return String::new();
  }
  lines[1..lines.len() - 1].join("\n")
}

fn toml_value_to_simple_string(v: &toml::Value) -> String {
  match v {
    toml::Value::String(s) => s.clone(),
    toml::Value::Integer(i) => i.to_string(),
    toml::Value::Float(f) => {
      if f.fract() == 0.0 && f.is_finite() {
        format!("{f:.1}")
      } else {
        f.to_string()
      }
    }
    toml::Value::Boolean(b) => b.to_string(),
    toml::Value::Datetime(dt) => dt.to_string(),
    other => other.to_string(),
  }
}

fn yaml_value_to_simple_string(v: &serde_yaml::Value) -> String {
  match v {
    serde_yaml::Value::String(s) => s.clone(),
    serde_yaml::Value::Number(n) => {
      if let Some(i) = n.as_i64() {
        i.to_string()
      } else if let Some(u) = n.as_u64() {
        u.to_string()
      } else if let Some(f) = n.as_f64() {
        if f.fract() == 0.0 && f.is_finite() {
          format!("{f:.1}")
        } else {
          f.to_string()
        }
      } else {
        n.to_string()
      }
    }
    serde_yaml::Value::Bool(b) => b.to_string(),
    serde_yaml::Value::Null => "None".to_string(),
    other => format!("{other:?}"),
  }
}

/// `proofreader` metadata values from a raw frontmatter prefix, normalized
/// to a list (scalar -> one-element list; missing/null -> empty).
fn proofreaders_from_fm(fm_prefix: &str, fm_kind: Option<&str>) -> Vec<String> {
  let inner = fm_inner(fm_prefix);
  match fm_kind {
    Some("toml") => {
      let Ok(value) = inner.parse::<toml::Value>() else { return Vec::new() };
      match value.get("proofreader") {
        Some(toml::Value::Array(arr)) => arr.iter().map(toml_value_to_simple_string).collect(),
        Some(v) => vec![toml_value_to_simple_string(v)],
        None => Vec::new(),
      }
    }
    Some("yaml") => {
      let Ok(value) = serde_yaml::from_str::<serde_yaml::Value>(&inner) else {
        return Vec::new();
      };
      match value.get("proofreader") {
        Some(serde_yaml::Value::Sequence(seq)) => {
          seq.iter().map(yaml_value_to_simple_string).collect()
        }
        Some(serde_yaml::Value::Null) | None => Vec::new(),
        Some(v) => vec![yaml_value_to_simple_string(v)],
      }
    }
    _ => Vec::new(),
  }
}

fn fm_has_proofreader(fm_prefix: &str, fm_kind: Option<&str>) -> bool {
  let inner = fm_inner(fm_prefix);
  match fm_kind {
    Some("toml") => inner
      .parse::<toml::Value>()
      .map(|v| v.get("proofreader").is_some())
      .unwrap_or(false),
    Some("yaml") => serde_yaml::from_str::<serde_yaml::Value>(&inner)
      .map(|v| v.get("proofreader").is_some())
      .unwrap_or(false),
    _ => false,
  }
}

/// Append `name` to the `proofreader` frontmatter list (deduplicated),
/// re-emitting the frontmatter block. Mirrors
/// `MdFile.add_to_frontmatter_list` on the parsed values.
fn add_proofreader_to_fm(
  fm_prefix: &str,
  fm_kind: Option<&str>,
  name: &str,
) -> Result<String> {
  let existing = proofreaders_from_fm(fm_prefix, fm_kind);
  let has_key = fm_has_proofreader(fm_prefix, fm_kind);
  let new_list: Vec<String> = if has_key && existing.iter().any(|x| x == name) {
    return Ok(fm_prefix.to_string());
  } else if has_key {
    let mut l = existing.clone();
    if !l.is_empty() {
      l.push(name.to_string());
    } else {
      l.push(name.to_string());
    }
    l
  } else {
    vec![name.to_string()]
  };
  let arr_toml: Vec<toml::Value> =
    new_list.iter().map(|s| toml::Value::String(s.clone())).collect();
  match fm_kind {
    Some("yaml") => {
      let inner = fm_inner(fm_prefix);
      let mut mapping = match serde_yaml::from_str::<serde_yaml::Value>(&inner) {
        Ok(serde_yaml::Value::Mapping(m)) => m,
        _ => serde_yaml::Mapping::new(),
      };
      let seq: Vec<serde_yaml::Value> = new_list
        .iter()
        .map(|s| serde_yaml::Value::String(s.clone()))
        .collect();
      mapping.insert(
        serde_yaml::Value::String("proofreader".to_string()),
        serde_yaml::Value::Sequence(seq),
      );
      let yaml_out = serde_yaml::to_string(&serde_yaml::Value::Mapping(mapping))
        .map_err(|e| MdError::msg(e.to_string()))?;
      let mut out = format!("---\n{yaml_out}");
      if !out.ends_with('\n') {
        out.push('\n');
      }
      out.push_str("---\n");
      Ok(out)
    }
    _ => {
      let inner = fm_inner(fm_prefix);
      let mut table = match inner.parse::<toml::Value>() {
        Ok(toml::Value::Table(t)) => t,
        _ => toml::map::Map::new(),
      };
      table.insert(
        "proofreader".to_string(),
        toml::Value::Array(arr_toml),
      );
      let toml_out = toml::to_string(&toml::Value::Table(table))
        .map_err(|e| MdError::msg(e.to_string()))?;
      Ok(format!("+++\n{toml_out}+++\n"))
    }
  }
}

fn validate_md_path(path: &Path) -> Result<()> {
  let s = path.to_string_lossy();
  let trimmed = s.trim_start();
  if s.is_empty()
    || s.contains('\n')
    || s.contains('\r')
    || s.contains('\0')
    || trimmed.starts_with("<details")
  {
    let preview: String = s.chars().take(80).collect();
    return Err(MdError::msg(format!(
      "Invalid Markdown file path (looks like Markdown text rather than a path; use `*_in_text` for strings): {preview:?}"
    )));
  }
  Ok(())
}

fn read_raw_cleaned(path: &Path) -> Result<String> {
  validate_md_path(path)?;
  let raw = std::fs::read_to_string(path)?;
  Ok(clear_bad(&raw))
}

fn write_raw(path: &Path, text: &str) -> Result<()> {
  validate_md_path(path)?;
  if let Some(parent) = path.parent() {
    if !parent.as_os_str().is_empty() {
      std::fs::create_dir_all(parent)?;
    }
  }
  std::fs::write(path, text)?;
  Ok(())
}

/// Read the `LLM proofreading state` details block text from the file at
/// `path` if present (`None` when the file does not exist or has no block).
pub fn get_llm_proofreading_state(path: &Path) -> Result<Option<String>> {
  validate_md_path(path)?;
  if !path.exists() {
    return Ok(None);
  }
  let raw = read_raw_cleaned(path)?;
  let split = split_raw_md(&raw);
  Ok(get_llm_proofreading_state_from_text(&split.body))
}

/// Insert or update the top `LLM proofreading state` details block in the
/// file at `path`. Returns the block HTML (also under `dry_run`, which
/// writes nothing). A nonexistent file is created containing only the
/// block, mirroring the Python empty-metadata dump.
pub fn set_llm_proofreading_state(
  path: &Path,
  state_text: &str,
  dry_run: bool,
) -> Result<String> {
  validate_md_path(path)?;
  if path.exists() {
    let raw = read_raw_cleaned(path)?;
    let split = split_raw_md(&raw);
    let (new_body, block_html) = set_llm_proofreading_state_in_text(&split.body, state_text);
    if !dry_run {
      write_raw(path, &format!("{}{new_body}", split.fm_prefix))?;
    }
    Ok(block_html)
  } else {
    let (_, block_html) = set_llm_proofreading_state_in_text("", state_text);
    if !dry_run {
      write_raw(path, &block_html)?;
    }
    Ok(block_html)
  }
}

/// Remove any `LLM proofreading state` details block from the file at
/// `path`. Returns whether a block was present (nothing is written when
/// the file is missing or has no block, or under `dry_run`).
pub fn remove_llm_proofreading_state(path: &Path, dry_run: bool) -> Result<bool> {
  validate_md_path(path)?;
  if !path.exists() {
    return Ok(false);
  }
  let raw = read_raw_cleaned(path)?;
  let split = split_raw_md(&raw);
  let (new_body, state_text) = strip_llm_proofreading_state(&split.body);
  if state_text.is_none() {
    return Ok(false);
  }
  if !dry_run {
    write_raw(path, &format!("{}{new_body}", split.fm_prefix))?;
  }
  Ok(true)
}

/// Pure-text core of [`complete_llm_proofreading`]: given the raw file
/// text (frontmatter + body), remove the state block and record `name`
/// in the `proofreader` frontmatter list.
pub fn complete_llm_proofreading_in_text(raw: &str, proofreader_name: &str) -> Result<String> {
  let name = proofreader_name.trim();
  if name.is_empty() {
    return Err(MdError::msg("proofreader_name must be non-empty".to_string()));
  }
  let split = split_raw_md(raw);
  let (new_body, _) = strip_llm_proofreading_state(&split.body);
  let new_fm = add_proofreader_to_fm(&split.fm_prefix, split.fm_kind, name)?;
  let mut out = format!("{new_fm}{new_body}");
  if split.fm_kind != Some("yaml") && !out.ends_with('\n') {
    out.push('\n');
  }
  Ok(out)
}

/// Clear `LLM proofreading state` from the file at `path` and record
/// `proofreader_name` in the `proofreader` frontmatter list
/// (deduplicated; scalar values become two-element lists, as in the
/// Python `MdFile.add_to_frontmatter_list`).
pub fn complete_llm_proofreading(
  path: &Path,
  proofreader_name: &str,
  dry_run: bool,
) -> Result<()> {
  validate_md_path(path)?;
  let name = proofreader_name.trim();
  if name.is_empty() {
    return Err(MdError::msg("proofreader_name must be non-empty".to_string()));
  }
  if dry_run {
    return Ok(());
  }
  if !path.exists() {
    let text = complete_llm_proofreading_in_text("", name)?;
    return write_raw(path, &text);
  }
  let raw = read_raw_cleaned(path)?;
  let text = complete_llm_proofreading_in_text(&raw, name)?;
  write_raw(path, &text)
}

// ---------------------------------------------------------------------------
// Deterministic raw OCR cleanup for ingestion & `TODO: Pending` block.
// ---------------------------------------------------------------------------

pub const DEFAULT_INGEST_WATERMARKS: &[&str] = &[
  "http\\://acharya.org",
  "http://acharya.org",
  "acharya.org",
];

pub const DEFAULT_PENDING_DONE_SUMMARY: &str =
  "Google Drive OCR + deterministic cleanup only (unhyphenated; no proofreader stamp).";

pub const DEFAULT_PENDING_TODO_SUMMARY: &str =
  "paid-LLM / human proofreading and section headings.";

pub const PENDING_TODO_SUMMARY: &str = "TODO: Pending";
pub const PENDING_TODO_PREFIX: &str = "<details><summary>TODO: Pending</summary>";
pub const LEGACY_PENDING_TODO_PREFIX: &str = "> **TODO: Pending details**";

#[derive(Debug, Clone)]
pub struct RawOcrIngestCleanOptions {
  pub watermark_substrings: Vec<String>,
  pub strip_asterisks: bool,
  pub strip_headings: bool,
  pub escape_brackets_and_pipes: bool,
  pub unwrap_latin_hyphens: bool,
}

impl Default for RawOcrIngestCleanOptions {
  fn default() -> Self {
    Self {
      watermark_substrings: DEFAULT_INGEST_WATERMARKS
        .iter()
        .map(|s| (*s).to_string())
        .collect(),
      strip_asterisks: true,
      strip_headings: true,
      escape_brackets_and_pipes: true,
      unwrap_latin_hyphens: true,
    }
  }
}

impl RawOcrIngestCleanOptions {
  pub fn with_extra_watermarks(extra: &[String]) -> Self {
    let mut opts = Self::default();
    for wm in extra {
      if !wm.is_empty() && !opts.watermark_substrings.iter().any(|x| x == wm) {
        opts.watermark_substrings.push(wm.clone());
      }
    }
    opts
  }
}

/// Deterministic cleanup of raw Drive/OCR Markdown so unproofread ingested
/// files pass `validate_proofread_markdown` (`check_headings=true`) while
/// leaving Indic prose unhyphenated.
pub fn clean_raw_ocr_for_ingest(raw: &str, opts: &RawOcrIngestCleanOptions) -> String {
  static LATIN_HYPHEN_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
  static NL3_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();

  let mut t = raw
    .replace("\r\n", "\n")
    .replace('\r', "\n")
    .replace('\x0c', "\n\n")
    .replace(['\u{feff}', '\u{200b}'], "");

  for wm in &opts.watermark_substrings {
    if !wm.is_empty() {
      t = t.replace(wm.as_str(), "");
    }
  }
  if opts.strip_asterisks {
    t = t.replace("\\*", "").replace('*', "");
  }
  for ch in ['-', '.', '\'', '+', '!', '(', ')', ':', '/', '~', '_', '#'] {
    let escaped = format!("\\{ch}");
    let unescaped = ch.to_string();
    t = t.replace(&escaped, &unescaped);
  }
  t = t.replace('<', "&lt;").replace('>', "&gt;");
  if opts.escape_brackets_and_pipes {
    while t.contains("[[") {
      t = t.replace("[[", "[ [");
    }
    while t.contains("]]") {
      t = t.replace("]]", "] ]");
    }
    t = t.replace("[^", "[ ^").replace('|', " ");
  }
  if opts.unwrap_latin_hyphens {
    let re = LATIN_HYPHEN_RE
      .get_or_init(|| Regex::new(r"([A-Za-z])-\s*\n\s*([A-Za-z])").unwrap());
    t = re.replace_all(&t, "$1$2").into_owned();
  }

  let mut out_lines = Vec::new();
  for line in t.split('\n') {
    if opts.strip_headings {
      let s = line.trim_start();
      if s.starts_with('#') {
        out_lines.push(
          s.trim_start_matches(|c: char| c == '#' || c.is_whitespace())
            .trim()
            .to_string(),
        );
        continue;
      }
    }
    out_lines.push(line.trim_end().to_string());
  }
  let joined = out_lines.join("\n");
  let nl3 = NL3_RE.get_or_init(|| Regex::new(r"\n{3,}").unwrap());
  nl3.replace_all(&joined, "\n\n").trim().to_string()
}

fn find_pending_todo_block(text: &str) -> Option<DetailBlock> {
  let pat = format!("^{}$", escape_literal(PENDING_TODO_SUMMARY));
  let blocks = common::parse_details(text, Some(&pat), false, true, false, false).ok()?;
  blocks.into_iter().next()
}

pub fn format_pending_todo_block(done_summary: &str, pending_summary: &str) -> String {
  let done = if done_summary.trim().is_empty() {
    DEFAULT_PENDING_DONE_SUMMARY
  } else {
    done_summary.trim()
  };
  let pending = if pending_summary.trim().is_empty() {
    DEFAULT_PENDING_TODO_SUMMARY
  } else {
    pending_summary.trim()
  };
  let body = format!(
    "Paid-LLM proofreading pending (do not treat as fully proofread).\n\n- Done: {done}\n- Pending (paid/human): {pending}\n\nRemove this block only when the pending pass is completed."
  );
  Detail::new(Some(PENDING_TODO_SUMMARY.to_string()), body)
    .to_md_html(None)
    .expect("Detail with a title renders")
}

fn strip_blockquote_prefix(line: &str) -> &str {
  let trimmed = line.trim_start();
  if let Some(rest) = trimmed.strip_prefix("> ") {
    rest
  } else if let Some(rest) = trimmed.strip_prefix(">\t") {
    rest
  } else if let Some(rest) = trimmed.strip_prefix('>') {
    rest.trim_start()
  } else {
    line
  }
}

fn strip_legacy_pending_header(line: &str) -> String {
  let mut rest = line.trim_start();
  for prefix in ["**TODO: Pending details**", "**TODO: Pending**", "TODO: Pending details", "TODO: Pending"] {
    if let Some(after) = rest.strip_prefix(prefix) {
      rest = after;
      break;
    }
  }
  rest = rest.trim_start();
  for sep in ["—", "–", "-", ":"] {
    if let Some(after) = rest.strip_prefix(sep) {
      rest = after.trim_start();
      break;
    }
  }
  let mut chars = rest.chars();
  match chars.next() {
    Some(c) if c.is_ascii_lowercase() => {
      let mut out = c.to_ascii_uppercase().to_string();
      out.push_str(chars.as_str());
      out
    }
    _ => rest.to_string(),
  }
}

fn legacy_blockquote_lines_to_details(bq_lines: &[&str]) -> String {
  let mut unquoted: Vec<String> = Vec::with_capacity(bq_lines.len());
  for (i, raw_ln) in bq_lines.iter().enumerate() {
    let u = strip_blockquote_prefix(raw_ln).trim_end();
    if i == 0 {
      let cleaned = strip_legacy_pending_header(u);
      if !cleaned.is_empty() {
        unquoted.push(cleaned);
      }
    } else {
      unquoted.push(u.to_string());
    }
  }
  // Ensure clean blank lines around bullet lists so Goldmark renders lists & trailing paragraphs cleanly.
  let mut normalized: Vec<String> = Vec::with_capacity(unquoted.len() + 4);
  for ln in unquoted {
    let is_bullet = ln.trim_start().starts_with("- ");
    if let Some(prev) = normalized.last() {
      let prev_empty = prev.trim().is_empty();
      let prev_bullet = prev.trim_start().starts_with("- ");
      if !prev_empty {
        if (is_bullet && !prev_bullet) || (!is_bullet && prev_bullet && !ln.trim().is_empty()) {
          normalized.push(String::new());
        }
      }
    }
    normalized.push(ln);
  }
  let mut body = normalized.join("\n").trim().to_string();
  while body.contains("\n\n\n") {
    body = body.replace("\n\n\n", "\n\n");
  }
  Detail::new(Some(PENDING_TODO_SUMMARY.to_string()), body)
    .to_md_html(None)
    .expect("Detail with a title renders")
}

/// Convert any legacy `> **TODO: Pending details**` (or `> **TODO: Pending**`)
/// blockquotes in `text` into `<details><summary>TODO: Pending</summary>` blocks.
/// Returns `(converted_text, num_converted)`.
pub fn convert_legacy_pending_todo_blockquotes(text: &str) -> (String, usize) {
  let lines: Vec<&str> = text.split('\n').collect();
  let mut out: Vec<String> = Vec::with_capacity(lines.len());
  let mut i = 0usize;
  let mut converted = 0usize;
  while i < lines.len() {
    let trimmed = lines[i].trim_start();
    if trimmed.starts_with(LEGACY_PENDING_TODO_PREFIX)
      || trimmed.starts_with("> **TODO: Pending**")
    {
      let start = i;
      i += 1;
      while i < lines.len() && lines[i].trim_start().starts_with('>') {
        i += 1;
      }
      // Ensure blank line before <details> if preceded by non-empty line (e.g. `> **Source**: ...` without gap)
      if let Some(prev) = out.last() {
        if !prev.trim().is_empty() {
          out.push(String::new());
        }
      }
      let details_md = legacy_blockquote_lines_to_details(&lines[start..i]);
      out.push(details_md);
      converted += 1;
      if i < lines.len() && !lines[i].trim().is_empty() {
        out.push(String::new());
      }
    } else {
      out.push(lines[i].to_string());
      i += 1;
    }
  }
  let res = out.join("\n");
  (res, converted)
}

/// Remove a `<details><summary>TODO: Pending</summary>` block (or legacy
/// `> **TODO: Pending details**` blockquote) from `text`.
/// Returns `(stripped_text, removed_block_if_present)`.
pub fn strip_pending_todo(text: &str) -> (String, Option<String>) {
  if let Some(block) = find_pending_todo_block(text) {
    let map = CharMap::new(text);
    let raw_block = text[map.byte_index(block.start)..map.byte_index(block.end)].to_string();
    let before = text[..map.byte_index(block.start)].trim_end().to_string();
    let after = text[map.byte_index(block.end)..]
      .trim_start_matches('\n')
      .to_string();
    let mut stripped = if !before.is_empty() && !after.is_empty() {
      format!("{before}\n\n{after}")
    } else if !before.is_empty() {
      before
    } else {
      after
    };
    stripped = stripped.trim_end().to_string();
    if text.ends_with('\n') && !stripped.is_empty() {
      stripped.push('\n');
    }
    return (stripped, Some(raw_block));
  }

  let lines: Vec<&str> = text.split('\n').collect();
  let Some(start) = lines.iter().position(|ln| {
    let t = ln.trim_start();
    t.starts_with(LEGACY_PENDING_TODO_PREFIX) || t.starts_with("> **TODO: Pending**")
  }) else {
    return (text.to_string(), None);
  };
  let mut end = start + 1;
  while end < lines.len() && lines[end].trim_start().starts_with('>') {
    end += 1;
  }
  let removed = lines[start..end].join("\n");
  let mut kept: Vec<&str> = Vec::with_capacity(lines.len());
  kept.extend_from_slice(&lines[..start]);
  let mut after_start = end;
  while after_start < lines.len() && lines[after_start].trim().is_empty() {
    after_start += 1;
  }
  // Preserve a single separator newline when content exists both before and after.
  let has_before_nonempty = kept.iter().any(|l| !l.trim().is_empty());
  if has_before_nonempty && after_start < lines.len() {
    while kept.last().is_some_and(|l| l.trim().is_empty()) {
      kept.pop();
    }
    kept.push("");
  } else if !has_before_nonempty {
    kept.clear();
  }
  kept.extend_from_slice(&lines[after_start..]);
  let out = kept.join("\n").trim_end().to_string();
  let out = if text.ends_with('\n') && !out.is_empty() {
    format!("{out}\n")
  } else {
    out
  };
  (out, Some(removed))
}

/// Insert or replace the `<details><summary>TODO: Pending</summary>` block in
/// Markdown body `content`, placing it immediately after any leading `> **Source**`
/// blockquote or at the top of the body otherwise. Returns `(new_content, block_md)`.
pub fn set_pending_todo_in_text(
  content: &str,
  done_summary: &str,
  pending_summary: &str,
) -> (String, String) {
  let block = format_pending_todo_block(done_summary, pending_summary);
  let (stripped, _) = strip_pending_todo(content);
  let trimmed = stripped.trim_start_matches('\n');
  let lines: Vec<&str> = trimmed.split('\n').collect();
  if lines
    .first()
    .is_some_and(|l| l.trim_start().starts_with("> **Source**"))
  {
    let mut src_end = 1usize;
    while src_end < lines.len() && lines[src_end].trim_start().starts_with('>') {
      src_end += 1;
    }
    let src_block = lines[..src_end].join("\n");
    let mut rest_idx = src_end;
    while rest_idx < lines.len() && lines[rest_idx].trim().is_empty() {
      rest_idx += 1;
    }
    let rest = lines[rest_idx..].join("\n");
    let out = if rest.trim().is_empty() {
      format!("{src_block}\n\n{block}\n")
    } else {
      format!("{src_block}\n\n{block}\n\n{rest}")
    };
    return (out, block);
  }
  let out = if trimmed.trim().is_empty() {
    format!("{block}\n")
  } else {
    format!("{block}\n\n{trimmed}")
  };
  (out, block)
}

/// Insert or update the `<details><summary>TODO: Pending</summary>` block in the file at
/// `path`, preserving frontmatter verbatim.
pub fn set_pending_todo(
  path: &Path,
  done_summary: &str,
  pending_summary: &str,
  dry_run: bool,
) -> Result<String> {
  validate_md_path(path)?;
  if path.exists() {
    let raw = read_raw_cleaned(path)?;
    let split = split_raw_md(&raw);
    let (new_body, block) = set_pending_todo_in_text(&split.body, done_summary, pending_summary);
    if !dry_run {
      let mut out = format!("{}{new_body}", split.fm_prefix);
      if !out.ends_with('\n') {
        out.push('\n');
      }
      write_raw(path, &out)?;
    }
    Ok(block)
  } else {
    let (new_body, block) = set_pending_todo_in_text("", done_summary, pending_summary);
    if !dry_run {
      write_raw(path, &new_body)?;
    }
    Ok(block)
  }
}

/// Remove any `TODO: Pending` block from the file at `path`.
pub fn remove_pending_todo(path: &Path, dry_run: bool) -> Result<bool> {
  validate_md_path(path)?;
  if !path.exists() {
    return Ok(false);
  }
  let raw = read_raw_cleaned(path)?;
  let split = split_raw_md(&raw);
  let (new_body, removed) = strip_pending_todo(&split.body);
  if removed.is_none() {
    return Ok(false);
  }
  if !dry_run {
    let mut out = format!("{}{new_body}", split.fm_prefix);
    if !out.ends_with('\n') {
      out.push('\n');
    }
    write_raw(path, &out)?;
  }
  Ok(true)
}

/// Idempotently add an item bullet to an `_index.md`'s
/// `<details><summary>TODO: Pending</summary>` block (converting any legacy
/// `> **TODO: Pending details**` blockquote in-place), preserving frontmatter verbatim.
/// Returns `true` if a new bullet was inserted (or would be under `dry_run`).
pub fn add_index_pending_todo(
  index_path: &Path,
  item_name: &str,
  note: &str,
  dry_run: bool,
) -> Result<bool> {
  validate_md_path(index_path)?;
  let item = item_name.trim();
  if item.is_empty() {
    return Err(MdError::msg("item_name must be non-empty".to_string()));
  }
  let bullet = format!("- `{item}` — {}; see file top.", note.trim());
  let raw = if index_path.exists() {
    read_raw_cleaned(index_path)?
  } else {
    String::new()
  };
  let split = split_raw_md(&raw);
  let (migrated_body, _) = convert_legacy_pending_todo_blockquotes(&split.body);
  let item_needle = format!("`{item}`");
  if let Some(existing) = find_pending_todo_block(&migrated_body) {
    if existing.body.contains(&item_needle) {
      return Ok(false);
    }
    let mut inner_lines: Vec<String> = existing.body.lines().map(str::to_string).collect();
    let insert_at = inner_lines
      .iter()
      .position(|ln| {
        let t = ln.trim_start();
        t.starts_with("Remove ") || t.starts_with("- Remove ")
      })
      .unwrap_or(inner_lines.len());
    // Ensure we insert inside the bullet list cleanly
    let mut pos = insert_at;
    while pos > 0 && inner_lines[pos - 1].trim().is_empty() {
      pos -= 1;
    }
    inner_lines.insert(pos, bullet);
    let new_inner = inner_lines.join("\n");
    let new_block = Detail::new(Some(PENDING_TODO_SUMMARY.to_string()), new_inner)
      .to_md_html(None)
      .expect("Detail with a title renders");
    let map = CharMap::new(&migrated_body);
    let new_body = format!(
      "{}{}{}",
      &migrated_body[..map.byte_index(existing.start)],
      new_block,
      &migrated_body[map.byte_index(existing.end)..]
    );
    if !dry_run {
      let mut out = format!("{}{new_body}", split.fm_prefix);
      if !out.ends_with('\n') {
        out.push('\n');
      }
      write_raw(index_path, &out)?;
    }
    return Ok(true);
  }
  let inner = format!(
    "Paid-LLM proofreading pending for:\n\n{bullet}\n\nRemove when the pending pass is completed; details in each file."
  );
  let block = Detail::new(Some(PENDING_TODO_SUMMARY.to_string()), inner)
    .to_md_html(None)
    .expect("Detail with a title renders");
  let trimmed = migrated_body.trim_end();
  let new_body = if trimmed.is_empty() {
    format!("{block}\n")
  } else {
    format!("{trimmed}\n\n{block}\n")
  };
  if !dry_run {
    let mut out = format!("{}{new_body}", split.fm_prefix);
    if !out.ends_with('\n') {
      out.push('\n');
    }
    write_raw(index_path, &out)?;
  }
  Ok(true)
}

// ---------------------------------------------------------------------------
// validate_proofread_markdown and related issue collectors.
// ---------------------------------------------------------------------------

const PAGE_ID_CORE_PATTERN: &str =
  r"[0-9]+[a-zA-Z]?|(?=[ivxlcdmIVXLCDM]+\]\])(?i:m{0,4}(?:cm|cd|d?c{0,3})(?:xc|xl|l?x{0,3})(?:ix|iv|v?i{0,3}))";

fn page_marker_pattern() -> String {
  format!(r"\[\[P({PAGE_ID_CORE_PATTERN})\]\]")
}

fn page_marker_re() -> FancyRegex {
  fancy(&page_marker_pattern())
}

fn editorial_old_pattern_re() -> FancyRegex {
  fancy(r"\[\[(?:(?!\[\[|\]\]|\n)[^|])*\|((?:(?!\[\[|\]\]|\n).)*?)\]\]")
}

fn inline_code_re() -> FancyRegex {
  fancy(r"(?P<bt>`+)[^\n]*?(?P=bt)")
}

fn fence_line_re() -> Regex {
  plain(r"^\s*(?:>\s*)*(`{3,}|~{3,})")
}

/// An out-of-order page id: numeric ids that are all digits become the
/// Python `int`, everything else stays the string id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageOrderIssue {
  Number(i64),
  Text(String),
}

/// Typed equivalent of the Python `validate_proofread_markdown` report
/// dict. `heading_issues` / `vertical_line_scrambles` are `Some` only
/// when the corresponding opt-in check was enabled (the Python dict
/// omits those keys otherwise). `proofreaders` is only populated by
/// [`audit_proofread_dir`] (normalized to a list of strings).
#[derive(Debug, Clone, PartialEq)]
pub struct ProofreadReport {
  pub chars: usize,
  pub has_llm_proofreading_state: bool,
  pub found_pages: Vec<String>,
  pub missing_pages: Vec<String>,
  pub duplicate_pages: Vec<String>,
  pub out_of_order_pages: Vec<PageOrderIssue>,
  pub unspaced_page_markers: Vec<String>,
  pub fn_refs: usize,
  pub fn_defs: usize,
  pub duplicate_defs: Vec<String>,
  pub missing_defs: Vec<String>,
  pub orphan_defs: Vec<String>,
  pub duplicate_fn_prefixes: Vec<String>,
  pub self_identical_corrections: Vec<String>,
  pub both_empty_corrections: Vec<String>,
  pub empty_right_corrections: Vec<String>,
  pub inner_bracket_corrections: Vec<String>,
  pub multi_pipe_corrections: Vec<String>,
  pub nested_marker_corrections: Vec<String>,
  pub unclosed_brackets: Vec<String>,
  pub illegible_spans: Vec<String>,
  pub unbracketed_pipes: Vec<String>,
  pub leftover_tags: Vec<String>,
  pub flags: Vec<String>,
  pub html_tags: Vec<String>,
  pub odd_asterisk_paragraphs: Vec<usize>,
  pub heading_issues: Option<Vec<String>>,
  pub vertical_line_scrambles: Option<Vec<VerticalLineScramble>>,
  pub proofreaders: Vec<String>,
  pub ok: bool,
}

impl Default for ProofreadReport {
  fn default() -> Self {
    Self {
      chars: 0,
      has_llm_proofreading_state: false,
      found_pages: Vec::new(),
      missing_pages: Vec::new(),
      duplicate_pages: Vec::new(),
      out_of_order_pages: Vec::new(),
      unspaced_page_markers: Vec::new(),
      fn_refs: 0,
      fn_defs: 0,
      duplicate_defs: Vec::new(),
      missing_defs: Vec::new(),
      orphan_defs: Vec::new(),
      duplicate_fn_prefixes: Vec::new(),
      self_identical_corrections: Vec::new(),
      both_empty_corrections: Vec::new(),
      empty_right_corrections: Vec::new(),
      inner_bracket_corrections: Vec::new(),
      multi_pipe_corrections: Vec::new(),
      nested_marker_corrections: Vec::new(),
      unclosed_brackets: Vec::new(),
      illegible_spans: Vec::new(),
      unbracketed_pipes: Vec::new(),
      leftover_tags: Vec::new(),
      flags: Vec::new(),
      html_tags: Vec::new(),
      odd_asterisk_paragraphs: Vec::new(),
      heading_issues: None,
      vertical_line_scrambles: None,
      proofreaders: Vec::new(),
      ok: false,
    }
  }
}

/// Options for [`validate_proofread_markdown`] (Python keyword args).
/// `expected_pages` entries are normalized with `to_string` (ints and
/// strings both accepted by the Python API).
#[derive(Debug, Clone, Default)]
pub struct ValidateOptions {
  pub expected_pages: Option<Vec<String>>,
  pub ignore_html_tags: Vec<String>,
  pub check_headings: bool,
  pub ignore_unspaced_page_markers: bool,
  pub strict_markers: bool,
  pub check_vertical_scrambles: bool,
}

fn roman_to_int_value(roman: &str) -> i64 {
  let mut total: i64 = 0;
  let mut prev: i64 = 0;
  for ch in roman.to_lowercase().chars().rev() {
    let val: i64 = match ch {
      'i' => 1,
      'v' => 5,
      'x' => 10,
      'l' => 50,
      'c' => 100,
      'd' => 500,
      'm' => 1000,
      _ => 0,
    };
    if val < prev {
      total -= val;
    } else {
      total += val;
    }
    prev = val;
  }
  total
}

struct PageIssues {
  found_pages: Vec<String>,
  missing_pages: Vec<String>,
  duplicate_pages: Vec<String>,
  out_of_order_pages: Vec<PageOrderIssue>,
  unspaced_page_markers: Vec<String>,
}

fn collect_page_marker_issues(text: &str, expected_pages: Option<&[String]>) -> PageIssues {
  let marker_re = page_marker_re();
  let mut found_ids: Vec<String> = Vec::new();
  // Literal pre-check: the marker pattern requires "[[P"; skipping the
  // fancy-regex scan on marker-free texts avoids a >1MB-input backtracking
  // blowup in fancy-regex (observed hang at >= 1,000,000 chars).
  if !text.contains("[[P") {
    return PageIssues {
      found_pages: Vec::new(),
      missing_pages: match expected_pages {
        Some(expected) => expected.iter().cloned().collect(),
        None => Vec::new(),
      },
      duplicate_pages: Vec::new(),
      out_of_order_pages: Vec::new(),
      unspaced_page_markers: Vec::new(),
    };
  }
  // Anchor on literal "[[P" occurrences instead of a whole-text fancy
  // find_iter: the latter hangs at >= 1MB input even when the only "[[P"
  // hits are editorial corrections like [[Poller|Potter]].
  let mut found_spans: Vec<(usize, usize)> = Vec::new();
  for (pos, _) in text.match_indices("[[P") {
    if let Ok(Some(caps)) = marker_re.captures_from_pos(text, pos) {
      // captures_from_pos searches forward; only accept a match anchored
      // exactly at this "[[P" occurrence (e.g. reject [[Prefect|Perfect]]
      // in favour of the following genuine [[P11]] marker).
      match caps.get(0) {
        Some(m) if m.start() == pos => {
          if let Some(g) = caps.get(1) {
            found_ids.push(g.as_str().to_string());
          }
          found_spans.push((m.start(), m.end()));
        }
        _ => {}
      }
    }
  }
  let mut seen: HashSet<String> = HashSet::new();
  let mut duplicate_pages: Vec<String> = Vec::new();
  for pid in &found_ids {
    if seen.contains(pid) && !duplicate_pages.contains(pid) {
      duplicate_pages.push(pid.clone());
    }
    seen.insert(pid.clone());
  }
  let missing_pages: Vec<String> = match expected_pages {
    Some(expected) => expected.iter().filter(|p| !seen.contains(*p)).cloned().collect(),
    None => Vec::new(),
  };

  let mut out_of_order_pages: Vec<PageOrderIssue> = Vec::new();
  let mut last_arabic: Option<i64> = None;
  let mut last_roman: Option<i64> = None;
  for pid in &found_ids {
    let first = pid.chars().next().unwrap_or(' ');
    if first.is_ascii_digit() {
      let digits: String = pid.chars().take_while(|c| c.is_ascii_digit()).collect();
      let num: i64 = digits.parse().unwrap_or(0);
      if let Some(last) = last_arabic {
        if num < last {
          if pid.chars().all(|c| c.is_ascii_digit()) {
            out_of_order_pages.push(PageOrderIssue::Number(pid.parse().unwrap_or(num)));
          } else {
            out_of_order_pages.push(PageOrderIssue::Text(pid.clone()));
          }
        }
      }
      last_arabic = Some(num);
    } else {
      let rnum = roman_to_int_value(pid);
      let bad = if last_arabic.is_some() {
        true
      } else if let Some(last) = last_roman {
        rnum < last
      } else {
        false
      };
      if bad {
        out_of_order_pages.push(PageOrderIssue::Text(pid.clone()));
      }
      last_roman = Some(rnum);
    }
  }

  // An "unspaced" marker is a page marker sharing its whitespace-delimited
  // token with other characters (e.g. `Text[[P12]]:`, `[[P10]]Text`).
  // Anchor on the marker matches themselves and expand to the surrounding
  // token instead of searching with `\S*(marker)\S*`: the fancy-regex
  // backtracking search stalls catastrophically on large texts (observed
  // >420 KB of Devanagari prose), whereas marker-anchored expansion is
  // linear and skips marker-free texts entirely via the `[[P` pre-check.
  let mut unspaced_page_markers: Vec<String> = Vec::new();
  if text.contains("[[P") {
    let mut last_token_end: Option<usize> = None;
    for &(m_start, m_end) in &found_spans {
      let token_start = match text[..m_start].rfind(char::is_whitespace) {
        Some(i) => i + text[i..].chars().next().map_or(1, char::len_utf8),
        None => 0,
      };
      if last_token_end.is_some_and(|end| token_start < end) {
        continue; // same token as the previous marker: already reported
      }
      let token_end = match text[m_end..].find(char::is_whitespace) {
        Some(i) => m_end + i,
        None => text.len(),
      };
      last_token_end = Some(token_end);
      if token_start != m_start || token_end != m_end {
        unspaced_page_markers.push(text[token_start..token_end].to_string());
      }
    }
  }

  PageIssues { found_pages: found_ids, missing_pages, duplicate_pages, out_of_order_pages, unspaced_page_markers }
}

struct FootnoteIssues {
  fn_refs: usize,
  fn_defs: usize,
  duplicate_defs: Vec<String>,
  missing_defs: Vec<String>,
  orphan_defs: Vec<String>,
  duplicate_fn_prefixes: Vec<String>,
}

fn collect_footnote_issues(text: &str) -> FootnoteIssues {
  // Anchor on literal "[^" occurrences instead of a whole-text fancy
  // scan (fancy-regex stalls on >= 1MB texts even with a pre-check).
  let refs_re = fancy(r"\[\^([^\]\n]+)\](?!:)");
  let mut refs: Vec<String> = Vec::new();
  for (pos, _) in text.match_indices("[^") {
    let line_end = text[pos..].find('\n').map_or(text.len(), |i| pos + i);
    if let Ok(Some(caps)) = refs_re.captures(&text[pos..line_end]) {
      if caps.get(0).is_some_and(|m| m.start() == 0) {
        if let Some(g) = caps.get(1) {
          refs.push(g.as_str().to_string());
        }
      }
    }
  }
  let defs: Vec<String> = if text.contains("[^") {
    plain(r"(?m)^\[\^([^\]\n]+)\]:")
      .captures_iter(text)
      .filter_map(|caps| caps.get(1).map(|g| g.as_str().to_string()))
      .collect()
  } else {
    Vec::new()
  };
  let ref_set: HashSet<String> = refs.iter().cloned().collect();
  let mut seen_defs: HashSet<String> = HashSet::new();
  let mut duplicate_defs: Vec<String> = Vec::new();
  for fid in &defs {
    if seen_defs.contains(fid) && !duplicate_defs.contains(fid) {
      duplicate_defs.push(fid.clone());
    }
    seen_defs.insert(fid.clone());
  }
  let mut duplicate_fn_prefixes: Vec<String> = Vec::new();
  if text.contains("[^") {
    let dup_prefix_re = plain(r"(?m)^\[\^\d+_(\d+)\]:\s*(\d+)");
    for caps in dup_prefix_re.captures_iter(text) {
      if let (Some(g1), Some(g2)) = (caps.get(1), caps.get(2)) {
        if g1.as_str() == g2.as_str() {
          let end = g2.end();
          let next_is_word = text[end..]
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || c == '_');
          if !next_is_word {
            duplicate_fn_prefixes.push(g1.as_str().to_string());
          }
        }
      }
    }
  }
  let mut missing_defs: Vec<String> = ref_set.difference(&seen_defs).cloned().collect();
  missing_defs.sort();
  let mut orphan_defs: Vec<String> = seen_defs.difference(&ref_set).cloned().collect();
  orphan_defs.sort();
  FootnoteIssues {
    fn_refs: refs.len(),
    fn_defs: defs.len(),
    duplicate_defs,
    missing_defs,
    orphan_defs,
    duplicate_fn_prefixes,
  }
}

#[derive(Default)]
struct BracketIssues {
  self_identical_corrections: Vec<String>,
  both_empty_corrections: Vec<String>,
  empty_right_corrections: Vec<String>,
  inner_bracket_corrections: Vec<String>,
  multi_pipe_corrections: Vec<String>,
  nested_marker_corrections: Vec<String>,
  unclosed_brackets: Vec<String>,
  illegible_spans: Vec<String>,
}

fn collect_editorial_bracket_issues(text: &str) -> BracketIssues {
  let mut issues = BracketIssues::default();
  if !text.contains("[[") && !text.contains("]]") {
    return issues;
  }
  for para in text.split("\n\n") {
    if !para.contains("[[") && !para.contains("]]") {
      continue;
    }
    let chars: Vec<char> = para.chars().collect();
    let n = chars.len();
    let starts_with_at = |pat: &str, i: usize| -> bool {
      let pat_chars: Vec<char> = pat.chars().collect();
      i + pat_chars.len() <= n && chars[i..i + pat_chars.len()] == pat_chars[..]
    };
    let slice = |start: usize, end: usize| -> String {
      chars[start.min(n)..end.min(n)].iter().collect()
    };
    let mut depth: i64 = 0;
    let mut fn_depth: i64 = 0;
    let mut start: i64 = -1;
    let mut saw_nested = false;
    let mut i = 0usize;
    while i < n {
      if depth == 0 {
        if starts_with_at("[[", i) {
          depth = 1;
          fn_depth = 0;
          start = i as i64;
          saw_nested = false;
          i += 2;
          continue;
        }
        if starts_with_at("]]", i) {
          issues.unclosed_brackets.push(slice(i.saturating_sub(20), (i + 22).min(n)));
          i += 2;
          continue;
        }
        i += 1;
        continue;
      }
      let start_usize = start.max(0) as usize;
      if fn_depth > 0 && chars[i] == ']' {
        fn_depth -= 1;
        i += 1;
        continue;
      }
      if starts_with_at("[[", i) {
        depth += 1;
        saw_nested = true;
        i += 2;
        continue;
      }
      if starts_with_at("[^", i) {
        fn_depth += 1;
        saw_nested = true;
        i += 2;
        continue;
      }
      if starts_with_at("]]", i) {
        depth -= 1;
        if depth == 0 {
          let token = slice(start_usize, i + 2);
          let inner = slice(start_usize + 2, i);
          if saw_nested {
            issues.nested_marker_corrections.push(token);
          } else if inner == "??" {
            issues.illegible_spans.push(token);
          } else {
            if inner.contains('[') || inner.contains(']') {
              issues.inner_bracket_corrections.push(token.clone());
            }
            let pipe_count = inner.matches('|').count();
            if pipe_count > 1 {
              issues.multi_pipe_corrections.push(token);
            } else if pipe_count == 1 {
              let (old, new) = inner.split_once('|').unwrap();
              if old.is_empty() && new.is_empty() {
                issues.both_empty_corrections.push(token);
              } else if new.trim().is_empty() {
                issues.empty_right_corrections.push(token);
              } else if old == new {
                issues.self_identical_corrections.push(token);
              }
            }
          }
          start = -1;
        }
        i += 2;
        continue;
      }
      i += 1;
    }
    if depth > 0 && start >= 0 {
      let s = start as usize;
      issues.unclosed_brackets.push(slice(s, (s + 80).min(n)));
    }
  }
  issues
}

fn strip_balanced_editorial_tokens(line: &str) -> String {
  if !line.contains("[[") {
    return line.to_string();
  }
  let re = fancy(r"\[\[(?:(?!\[\[|\]\]).)*\]\]");
  let mut cleaned = line.to_string();
  loop {
    let next = re.replace_all(&cleaned, "").into_owned();
    if next == cleaned {
      return cleaned;
    }
    cleaned = next;
  }
}

fn is_table_separator_line(line: &str) -> bool {
  if !line.contains('|') || !line.contains('-') {
    return false;
  }
  let stripped: String =
    plain_sub(line, r"^(?:\s*>)*\s*", "").trim().to_string();
  let with_border = plain(r"^\|(?:\s*:?-{1,}:?\s*\|)+\s*$");
  let sep = plain(r"^\|?(?:\s*:?-{2,}:?\s*\|)+\s*(?:\s*:?-{2,}:?\s*)?\|?$");
  fullmatch_plain(&with_border, &stripped) || fullmatch_plain(&sep, &stripped)
}

fn fence_skip_mask(lines: &[String]) -> Vec<bool> {
  let mut skip = vec![false; lines.len()];
  let fence_re = fence_line_re();
  let mut fence_char: Option<char> = None;
  let mut fence_len = 0usize;
  for (idx, line) in lines.iter().enumerate() {
    if !line.contains("```") && !line.contains("~~~") {
      if fence_char.is_some() {
        skip[idx] = true;
      }
      continue;
    }
    let m = fence_re.captures(line);
    if fence_char.is_none() {
      if let Some(caps) = m {
        let g1 = caps.get(1).unwrap().as_str();
        fence_char = g1.chars().next();
        fence_len = g1.chars().count();
        skip[idx] = true;
      }
    } else {
      skip[idx] = true;
      if let Some(caps) = m {
        let g1 = caps.get(1).unwrap().as_str();
        if g1.chars().next() == fence_char && g1.chars().count() >= fence_len {
          fence_char = None;
          fence_len = 0;
        }
      }
    }
  }
  skip
}

fn apply_table_skip(lines: &[String], skip: &mut [bool]) {
  for idx in 0..lines.len() {
    if skip[idx] || !is_table_separator_line(&lines[idx]) {
      continue;
    }
    skip[idx] = true;
    if idx > 0 && !skip[idx - 1] && lines[idx - 1].replace("\\|", "").contains('|') {
      skip[idx - 1] = true;
    }
    let mut j = idx + 1;
    while j < lines.len()
      && !skip[j]
      && !lines[j].trim().is_empty()
      && lines[j].replace("\\|", "").contains('|')
    {
      skip[j] = true;
      j += 1;
    }
  }
}

fn collect_unbracketed_pipe_issues(text: &str) -> Vec<String> {
  let lines: Vec<String> = text.lines().map(|s| s.to_string()).collect();
  let mut skip = fence_skip_mask(&lines);
  apply_table_skip(&lines, &mut skip);
  let inline_re = inline_code_re();
  let mut hits = Vec::new();
  for (idx, line) in lines.iter().enumerate() {
    if skip[idx] || !line.contains('|') {
      continue;
    }
    let mut cleaned = strip_balanced_editorial_tokens(line);
    cleaned = cleaned.replace("\\|", "");
    cleaned = inline_re.replace_all(&cleaned, "").into_owned();
    cleaned = plain_sub(&cleaned, r"<[^>]+>", "");
    if cleaned.contains('|') {
      let trimmed = line.trim();
      let head: String = trimmed.chars().take(80).collect();
      hits.push(format!("L{}: {head}", idx + 1));
    }
  }
  hits
}

fn count_effective_asterisks(para: &str) -> usize {
  if !para.contains('*') {
    return 0;
  }
  if fullmatch_plain(&plain(r"\s*(?:\*\s*){3,}"), para) {
    return 0;
  }
  let mut resolved = if para.contains("[[") {
    editorial_old_pattern_re().replace_all(para, "$1").into_owned()
  } else {
    para.to_string()
  };
  if resolved.contains("[^*") {
    resolved = plain_sub(&resolved, r"\[\^\*[^\]\s]*\]", "");
  }
  resolved = if resolved.contains('`') {
    inline_code_re().replace_all(&resolved, "").into_owned()
  } else {
    resolved
  };
  if resolved.contains('<') {
    resolved = plain_sub(&resolved, r"<[^>]+>", "");
  }
  resolved.replace("\\*", "").matches('*').count()
}

/// Validate multi-page scan-proofread Markdown structure and editorial
/// markers. Strips any active `LLM proofreading state` tracker before
/// validating the body. See the Python docstring for the full contract;
/// `strict_markers` additionally fails on inner-bracket / multi-pipe /
/// empty-right corrections and unbracketed pipes, and
/// `check_vertical_scrambles` populates + fails on scramble hits.
pub fn validate_proofread_markdown(text: &str, opts: &ValidateOptions) -> ProofreadReport {
  let (body, state_text) = strip_llm_proofreading_state(text);
  let page = collect_page_marker_issues(&body, opts.expected_pages.as_deref());
  let fns = collect_footnote_issues(&body);
  let brackets = collect_editorial_bracket_issues(&body);
  let unbracketed_pipes = collect_unbracketed_pipe_issues(&body);

  let leftover_tags: Vec<String> = plain(r"\[\[(?:CONT|CONT_HYPH|FN_CONT)[^\]]*\]\]")
    .find_iter(&body)
    .map(|m| m.as_str().to_string())
    .collect();
  let flags_pat = format!(
    r"\[\[(?!(?:P(?:{PAGE_ID_CORE_PATTERN})\]\]|(?:CONT|CONT_HYPH|FN_CONT)\b))[^\]]+\]\]"
  );
  // Anchor on literal "[[" occurrences instead of a whole-text fancy
  // scan (fancy-regex stalls on >= 1MB texts even with a pre-check).
  let mut flags: Vec<String> = Vec::new();
  if body.contains("[[") {
    let flags_re = fancy(&flags_pat);
    for (pos, _) in body.match_indices("[[") {
      let para_end = body[pos..].find("\n\n").map_or(body.len(), |i| pos + i);
      if let Ok(Some(caps)) = flags_re.captures(&body[pos..para_end]) {
        if let Some(m) = caps.get(0) {
          if m.start() == 0 {
            flags.push(m.as_str().to_string());
          }
        }
      }
    }
  }

  let ignored: HashSet<String> =
    opts.ignore_html_tags.iter().map(|t| t.to_lowercase()).collect();
  let tag_name_re = plain(r"^</?\s*([A-Za-z0-9_-]+)");
  let html_tags: Vec<String> = plain(r"<[^>]+>")
    .find_iter(&body)
    .map(|m| m.as_str().to_string())
    .filter(|tag| match tag_name_re.captures(tag) {
      Some(caps) => !ignored.contains(&caps.get(1).unwrap().as_str().to_lowercase()),
      None => true,
    })
    .collect();

  let odd_asterisk_paragraphs: Vec<usize> = body
    .split("\n\n")
    .enumerate()
    .filter(|(_, para)| count_effective_asterisks(para) % 2 != 0)
    .map(|(idx, _)| idx + 1)
    .collect();

  let heading_issues = if opts.check_headings {
    Some(section_helper::audit_headings(&body))
  } else {
    None
  };
  let vertical_line_scrambles = if opts.check_vertical_scrambles {
    Some(find_vertical_line_scrambles(text))
  } else {
    None
  };

  let strict_failures = !brackets.inner_bracket_corrections.is_empty()
    || !brackets.multi_pipe_corrections.is_empty()
    || !brackets.empty_right_corrections.is_empty()
    || !unbracketed_pipes.is_empty();

  let ok = page.missing_pages.is_empty()
    && page.duplicate_pages.is_empty()
    && page.out_of_order_pages.is_empty()
    && (opts.ignore_unspaced_page_markers || page.unspaced_page_markers.is_empty())
    && leftover_tags.is_empty()
    && fns.duplicate_defs.is_empty()
    && fns.missing_defs.is_empty()
    && fns.orphan_defs.is_empty()
    && fns.duplicate_fn_prefixes.is_empty()
    && brackets.self_identical_corrections.is_empty()
    && brackets.both_empty_corrections.is_empty()
    && brackets.nested_marker_corrections.is_empty()
    && brackets.unclosed_brackets.is_empty()
    && html_tags.is_empty()
    && odd_asterisk_paragraphs.is_empty()
    && heading_issues.as_ref().map(|v| v.is_empty()).unwrap_or(true)
    && vertical_line_scrambles
      .as_ref()
      .map(|v| v.is_empty())
      .unwrap_or(true)
    && (!opts.strict_markers || !strict_failures);

  ProofreadReport {
    chars: char_len(text),
    has_llm_proofreading_state: state_text.is_some(),
    found_pages: page.found_pages,
    missing_pages: page.missing_pages,
    duplicate_pages: page.duplicate_pages,
    out_of_order_pages: page.out_of_order_pages,
    unspaced_page_markers: page.unspaced_page_markers,
    fn_refs: fns.fn_refs,
    fn_defs: fns.fn_defs,
    duplicate_defs: fns.duplicate_defs,
    missing_defs: fns.missing_defs,
    orphan_defs: fns.orphan_defs,
    duplicate_fn_prefixes: fns.duplicate_fn_prefixes,
    self_identical_corrections: brackets.self_identical_corrections,
    both_empty_corrections: brackets.both_empty_corrections,
    empty_right_corrections: brackets.empty_right_corrections,
    inner_bracket_corrections: brackets.inner_bracket_corrections,
    multi_pipe_corrections: brackets.multi_pipe_corrections,
    nested_marker_corrections: brackets.nested_marker_corrections,
    unclosed_brackets: brackets.unclosed_brackets,
    illegible_spans: brackets.illegible_spans,
    unbracketed_pipes,
    leftover_tags,
    flags,
    html_tags,
    odd_asterisk_paragraphs,
    heading_issues,
    vertical_line_scrambles,
    proofreaders: Vec::new(),
    ok,
  }
}

/// Options for [`audit_proofread_dir`] (Python keyword args verbatim).
#[derive(Debug, Clone)]
pub struct AuditProofreadOptions {
  pub ignore_html_tags: Vec<String>,
  pub check_headings: bool,
  pub ignore_unspaced_page_markers: bool,
  pub strict_markers: bool,
  pub check_vertical_scrambles: bool,
  pub include_index_files: bool,
  pub skip_dir_names: Vec<String>,
}

impl Default for AuditProofreadOptions {
  fn default() -> Self {
    Self {
      ignore_html_tags: vec![
        "details".to_string(),
        "summary".to_string(),
        "img".to_string(),
        "br".to_string(),
      ],
      check_headings: false,
      ignore_unspaced_page_markers: false,
      strict_markers: false,
      check_vertical_scrambles: false,
      include_index_files: false,
      skip_dir_names: vec!["local".to_string()],
    }
  }
}

fn dir_is_skipped(rel: &Path, skip_dir_names: &[String]) -> bool {
  match rel.parent() {
    Some(parent) => parent
      .components()
      .any(|c| skip_dir_names.iter().any(|s| s == &c.as_os_str().to_string_lossy())),
    None => false,
  }
}

/// Audit every Markdown file under `dir_path` using
/// [`validate_proofread_markdown`] on the frontmatter-stripped body.
/// Keys are paths relative to `dir_path`; each report's `proofreaders`
/// is filled from the file's frontmatter.
pub fn audit_proofread_dir(
  dir_path: &Path,
  opts: &AuditProofreadOptions,
) -> Result<BTreeMap<String, ProofreadReport>> {
  if !dir_path.is_dir() {
    return Err(MdError::msg(dir_path.display().to_string()));
  }
  let mut files: Vec<PathBuf> = Vec::new();
  collect_md_recursive(dir_path, &mut files);
  files.sort();
  let mut results: BTreeMap<String, ProofreadReport> = BTreeMap::new();
  for md_path in files {
    let rel = md_path.strip_prefix(dir_path).unwrap_or(&md_path).to_path_buf();
    if dir_is_skipped(&rel, &opts.skip_dir_names) {
      continue;
    }
    if !opts.include_index_files
      && md_path.file_name().map(|n| n == "_index.md").unwrap_or(false)
    {
      continue;
    }
    let raw = read_raw_cleaned(&md_path)?;
    let split = split_raw_md(&raw);
    let mut report = validate_proofread_markdown(
      &split.body,
      &ValidateOptions {
        expected_pages: None,
        ignore_html_tags: opts.ignore_html_tags.clone(),
        check_headings: opts.check_headings,
        ignore_unspaced_page_markers: opts.ignore_unspaced_page_markers,
        strict_markers: opts.strict_markers,
        check_vertical_scrambles: opts.check_vertical_scrambles,
      },
    );
    report.proofreaders = proofreaders_from_fm(&split.fm_prefix, split.fm_kind);
    results.insert(rel.display().to_string(), report);
  }
  Ok(results)
}

/// Options for [`audit_cross_file_pages`] (Python keyword args verbatim).
#[derive(Debug, Clone)]
pub struct AuditCrossFileOptions {
  pub expected_start: Option<i64>,
  pub expected_end: Option<i64>,
  pub include_index_files: bool,
  pub skip_dir_names: Vec<String>,
}

impl Default for AuditCrossFileOptions {
  fn default() -> Self {
    Self {
      expected_start: None,
      expected_end: None,
      include_index_files: false,
      skip_dir_names: vec!["local".to_string()],
    }
  }
}

/// Result of [`audit_cross_file_pages`] (Python returned dict).
#[derive(Debug, Clone, PartialEq)]
pub struct CrossFilePageReport {
  pub ok: bool,
  pub first_page: Option<i64>,
  pub last_page: Option<i64>,
  pub total_pages: usize,
  pub missing_pages: Vec<i64>,
  pub duplicate_pages: BTreeMap<i64, Vec<String>>,
  pub out_of_order_files: Vec<String>,
  pub file_ranges: BTreeMap<String, Option<(i64, i64)>>,
}

/// Verify numeric `[[P<n>]]` page continuity across all Markdown files
/// in `dir_path` (frontmatter-stripped bodies). See the Python
/// docstring for the missing/duplicate/out-of-order semantics.
pub fn audit_cross_file_pages(
  dir_path: &Path,
  opts: &AuditCrossFileOptions,
) -> Result<CrossFilePageReport> {
  if !dir_path.is_dir() {
    return Err(MdError::msg(dir_path.display().to_string()));
  }
  let mut files: Vec<PathBuf> = Vec::new();
  collect_md_recursive(dir_path, &mut files);
  files.sort();
  let mut seen: BTreeMap<i64, Vec<String>> = BTreeMap::new();
  let mut file_ranges: BTreeMap<String, Option<(i64, i64)>> = BTreeMap::new();
  let mut out_of_order_files: Vec<String> = Vec::new();
  let mut prev_last: Option<i64> = None;
  let num_re = plain(r"\[\[P(\d+)\]\]");

  for md_path in files {
    let rel = md_path.strip_prefix(dir_path).unwrap_or(&md_path).to_path_buf();
    if dir_is_skipped(&rel, &opts.skip_dir_names) {
      continue;
    }
    if !opts.include_index_files
      && md_path.file_name().map(|n| n == "_index.md").unwrap_or(false)
    {
      continue;
    }
    let rel_str = rel.display().to_string();
    let raw = read_raw_cleaned(&md_path)?;
    let split = split_raw_md(&raw);
    let nums: Vec<i64> = num_re
      .captures_iter(&split.body)
      .filter_map(|caps| caps.get(1).and_then(|g| g.as_str().parse::<i64>().ok()))
      .collect();
    if !nums.is_empty() {
      file_ranges.insert(rel_str.clone(), Some((nums[0], nums[nums.len() - 1])));
      if let Some(prev) = prev_last {
        if nums[0] < prev {
          out_of_order_files.push(rel_str.clone());
        }
      }
      prev_last = Some(nums[nums.len() - 1]);
      for n in &nums {
        seen.entry(*n).or_default().push(rel_str.clone());
      }
    } else {
      file_ranges.insert(rel_str, None);
    }
  }

  let (lo, hi, missing_pages) = if !seen.is_empty() {
    let lo = opts.expected_start.or_else(|| seen.keys().next().copied());
    let hi = opts.expected_end.or_else(|| seen.keys().next_back().copied());
    let missing: Vec<i64> = match (lo, hi) {
      (Some(lo_v), Some(hi_v)) => (lo_v..=hi_v).filter(|n| !seen.contains_key(n)).collect(),
      _ => Vec::new(),
    };
    (lo, hi, missing)
  } else {
    let missing: Vec<i64> = match (opts.expected_start, opts.expected_end) {
      (Some(lo_v), Some(hi_v)) => (lo_v..=hi_v).collect(),
      _ => Vec::new(),
    };
    (opts.expected_start, opts.expected_end, missing)
  };

  let total_pages = seen.len();
  let duplicate_pages: BTreeMap<i64, Vec<String>> = seen
    .into_iter()
    .filter(|(_, files)| files.len() > 1)
    .collect();
  let ok = missing_pages.is_empty() && duplicate_pages.is_empty() && out_of_order_files.is_empty();
  Ok(CrossFilePageReport {
    ok,
    first_page: lo,
    last_page: hi,
    total_pages,
    missing_pages,
    duplicate_pages,
    out_of_order_files,
    file_ranges,
  })
}

// ---------------------------------------------------------------------------
// Sanskrit markdown hygiene scan (+ ported mask_protected_blocks).
// ---------------------------------------------------------------------------

fn fancy_replace_with<F>(text: &str, pattern: &str, f: &F) -> String
where
  F: Fn(&fancy_regex::Captures<'_>) -> String,
{
  let re = fancy(pattern);
  let mut out = String::with_capacity(text.len());
  let mut last = 0usize;
  let mut pos = 0usize;
  while pos <= text.len() {
    let m_opt = match re.find_from_pos(text, pos) {
      Ok(Some(m)) => Some(m),
      _ => None,
    };
    let Some(m) = m_opt else { break };
    let caps = re.captures_from_pos(text, m.start()).expect("captures").expect("captures");
    out.push_str(&text[last..m.start()]);
    out.push_str(&f(&caps));
    last = m.end();
    if m.end() > m.start() {
      pos = m.end();
    } else {
      pos = m.end() + text[m.end()..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
    }
  }
  out.push_str(&text[last..]);
  out
}

/// Port of `doc_curation.llm.proofreader.guards.mask_protected_blocks`
/// (private). Returns `(masked_text, [(placeholder, original), ...])` in
/// insertion order; placeholders are `<<PREFIX_NNNN>>`.
fn mask_protected_blocks(
  text: &str,
  protect_markdown_containers: bool,
  protect_mulam: bool,
) -> (String, Vec<(String, String)>) {
  use std::cell::RefCell;
  let masks: RefCell<Vec<(String, String)>> = RefCell::new(Vec::new());
  let store = |prefix: &str, raw: &str| -> String {
    let mut m = masks.borrow_mut();
    let key = format!("<<{}_{:04}>>", prefix, m.len());
    m.push((key.clone(), raw.to_string()));
    key
  };
  let mut work = text.to_string();

  if protect_markdown_containers && work.contains("js_include") {
    let spans = common::get_js_include_spans(&work);
    if !spans.is_empty() {
      let map = CharMap::new(&work);
      let mut parts: Vec<String> = Vec::new();
      let mut cursor = 0usize;
      for (s_c, e_c) in &spans {
        let (s_b, e_b) = (map.byte_index(*s_c), map.byte_index(*e_c));
        parts.push(work[map.byte_index(cursor)..s_b].to_string());
        parts.push(store("JSINC", &work[s_b..e_b]));
        cursor = *e_c;
      }
      parts.push(work[map.byte_index(cursor)..].to_string());
      work = parts.join("");
    }
  }

  if protect_mulam {
    work = common::replace_detail_blocks(
      &work,
      &|block: &DetailBlock| store("MULAM", &block.raw),
      Some(r"(?s)(?:मूलम्|LLM proofreading state).*"),
      false,
      false,
      false,
    )
    .unwrap_or_else(|_| work.clone());
  }

  if protect_markdown_containers {
    let fm_re = plain(r"(?s)\A(?:\+\+\+\n.*?\n\+\+\+|---\n.*?\n---)\n?");
    work = fm_re
      .replace_all(&work, |caps: &regex::Captures<'_>| {
        store("FM", caps.get(0).unwrap().as_str())
      })
      .into_owned();
    work = fancy_replace_with(
      &work,
      r"(?s)(?m)^[ \t]*(`{3,}|~{3,})[^\n]*\n.*?\n[ \t]*\1[ \t]*(?:\n|$)",
      &|caps| store("CODE", caps.get(0).unwrap().as_str()),
    );
    let tag_re = plain(r"(?s)\{\{[<%].*?[>%]\}\}|<!--.*?-->");
    work = tag_re
      .replace_all(&work, |caps: &regex::Captures<'_>| {
        store("TAG", caps.get(0).unwrap().as_str())
      })
      .into_owned();
  }

  (work, masks.into_inner())
}

/// Options for [`scan_sanskrit_markdown_hygiene`].
#[derive(Debug, Clone)]
pub struct HygieneOptions {
  pub skip_mulam: bool,
  pub min_long_word_len: usize,
}

impl Default for HygieneOptions {
  fn default() -> Self {
    Self { skip_mulam: true, min_long_word_len: 38 }
  }
}

/// One non-Devanagari Indic char hit (Python key `char` -> field `ch`).
#[derive(Debug, Clone, PartialEq)]
pub struct NonDevIndicHit {
  pub line: usize,
  pub ch: String,
  pub context: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UncertainMarkerHit {
  pub line: usize,
  pub marker: String,
  pub context: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LongTokenHit {
  pub line: usize,
  pub token: String,
}

/// Result of [`scan_sanskrit_markdown_hygiene`].
#[derive(Debug, Clone, PartialEq)]
pub struct HygieneReport {
  pub non_dev_indic: Vec<NonDevIndicHit>,
  pub uncertain_markers: Vec<UncertainMarkerHit>,
  pub long_tokens: Vec<LongTokenHit>,
  pub ok: bool,
}

/// Scan Devanagari Sanskrit Markdown for residual OCR artifacts outside
/// protected containers (frontmatter, js_include divs, fenced code,
/// shortcodes, comments, and optionally `मूलम्` / LLM-state blocks),
/// keeping line numbers anchored to `text`.
pub fn scan_sanskrit_markdown_hygiene(text: &str, opts: &HygieneOptions) -> HygieneReport {
  let (masked, masks) = mask_protected_blocks(text, true, opts.skip_mulam);
  let mut expanded = masked;
  for (key, orig) in masks.iter().rev() {
    let newlines = "\n".repeat(orig.matches('\n').count());
    expanded = expanded.replace(key, &newlines);
  }

  let hygiene_strip_re = plain(r"<[^>]+>|\[[^\]]*\]\([^)\n]*\)|\[\^[^\]\s]+\]:?");
  let non_dev_re = plain(r"[\u0980-\u0DFF]");
  let uncertain_re = plain(r"\[\[\?\?\]\]|\[\[[^|\[\]\n]+\|\?\?\]\]");
  let long_word_re = plain(&format!(r"[\u0900-\u097F]{{{}}}", opts.min_long_word_len));

  let mut non_dev_indic = Vec::new();
  let mut uncertain_markers = Vec::new();
  let mut long_tokens = Vec::new();
  for (ln_idx, raw_ln) in expanded.lines().enumerate() {
    let ln_no = ln_idx + 1;
    let cleaned = hygiene_strip_re.replace_all(raw_ln, "").trim().to_string();
    if cleaned.is_empty() || cleaned.starts_with("Source:") {
      continue;
    }
    for m in non_dev_re.find_iter(&cleaned) {
      let s_c = byte_to_char(&cleaned, m.start());
      let e_c = byte_to_char(&cleaned, m.end());
      non_dev_indic.push(NonDevIndicHit {
        line: ln_no,
        ch: m.as_str().to_string(),
        context: char_slice(&cleaned, s_c.saturating_sub(12), e_c + 12),
      });
    }
    for m in uncertain_re.find_iter(&cleaned) {
      let s_c = byte_to_char(&cleaned, m.start());
      let e_c = byte_to_char(&cleaned, m.end());
      uncertain_markers.push(UncertainMarkerHit {
        line: ln_no,
        marker: m.as_str().to_string(),
        context: char_slice(&cleaned, s_c.saturating_sub(25), e_c + 25),
      });
    }
    for m in long_word_re.find_iter(&cleaned) {
      long_tokens.push(LongTokenHit { line: ln_no, token: m.as_str().to_string() });
    }
  }
  let ok = non_dev_indic.is_empty() && uncertain_markers.is_empty() && long_tokens.is_empty();
  HygieneReport { non_dev_indic, uncertain_markers, long_tokens, ok }
}

/// Options for [`audit_sanskrit_markdown_hygiene_dir`].
#[derive(Debug, Clone)]
pub struct HygieneDirOptions {
  pub skip_mulam: bool,
  pub min_long_word_len: usize,
  pub include_index_files: bool,
  pub skip_dir_names: Vec<String>,
}

impl Default for HygieneDirOptions {
  fn default() -> Self {
    Self {
      skip_mulam: true,
      min_long_word_len: 38,
      include_index_files: false,
      skip_dir_names: vec!["local".to_string()],
    }
  }
}

/// Run [`scan_sanskrit_markdown_hygiene`] across every Markdown file
/// under `dir_path`. Keys are paths relative to `dir_path`.
pub fn audit_sanskrit_markdown_hygiene_dir(
  dir_path: &Path,
  opts: &HygieneDirOptions,
) -> Result<BTreeMap<String, HygieneReport>> {
  if !dir_path.is_dir() {
    return Err(MdError::msg(dir_path.display().to_string()));
  }
  let mut files: Vec<PathBuf> = Vec::new();
  collect_md_recursive(dir_path, &mut files);
  files.sort();
  let mut results: BTreeMap<String, HygieneReport> = BTreeMap::new();
  for md_path in files {
    let rel = md_path.strip_prefix(dir_path).unwrap_or(&md_path).to_path_buf();
    if dir_is_skipped(&rel, &opts.skip_dir_names) {
      continue;
    }
    if !opts.include_index_files
      && md_path.file_name().map(|n| n == "_index.md").unwrap_or(false)
    {
      continue;
    }
    let text = std::fs::read_to_string(&md_path)?;
    let rep = scan_sanskrit_markdown_hygiene(
      &text,
      &HygieneOptions { skip_mulam: opts.skip_mulam, min_long_word_len: opts.min_long_word_len },
    );
    results.insert(rel.display().to_string(), rep);
  }
  Ok(results)
}

// ---------------------------------------------------------------------------
// find_vertical_line_scrambles
// ---------------------------------------------------------------------------

/// One scramble hit (Python keys: `line`, `kind`, `match`, `context`;
/// the Rust field is `r#match`).
#[derive(Debug, Clone, PartialEq)]
pub struct VerticalLineScramble {
  pub line: usize,
  pub kind: String,
  pub r#match: String,
  pub context: String,
}

const LATIN_UPPER_CLASS: &str = r"[A-ZĀĪŪṚṜḶḸŚṢṆṬḌṄÑṀḤ]";
const LATIN_LOWER_CLASS: &str = r"[a-zāīūṛṝḷḹśṣṇṭḍṅñṁḥ]";
const LATIN_ALPHA_CLASS: &str =
  r"[A-Za-zāīūṛṝḷḹśṣṇṭḍṅñṁḥĀĪŪṚṜḶḸŚṢṆṬḌṄÑṀḤ]";
const SCRAMBLE_SEP: &str =
  r"(?:[ \t]+|[ \t]*\n(?![ \t]*(?:\n|[#>*+\-]|\d+[.)]\s))[ \t]*)";

const SCRAMBLE_ABBREVIATIONS: &[&str] = &[
  "eg", "ie", "etc", "vs", "pp", "cf", "ch", "chap", "chaps", "vol", "vols", "no", "nos", "dr",
  "mr", "mrs", "ms", "prof", "sr", "jr", "st", "pt", "pts", "sri", "shri", "smt", "viz", "al",
  "ed", "eds", "fn", "fns", "ref", "refs", "sec", "secs", "fig", "figs", "ibid", "cit", "loc",
  "op", "trans", "transl", "lit", "orig", "esp", "approx", "circa", "mss", "fol", "fols", "app",
  "suppl", "intro", "introd", "pref", "bhg", "bri", "upan", "skt", "eng", "kan", "tam", "tel",
  "hin", "inc", "ltd", "univ", "dept", "inst", "pub", "publ", "rev", "ven", "hon", "messrs",
  "jan", "feb", "mar", "apr", "jun", "jul", "aug", "sep", "sept", "oct", "nov", "dec",
];

const ANOMALOUS_RESTART_CAPS: &[&str] = &[
  "A", "An", "The", "This", "These", "Those", "Although", "Though", "Because", "Since", "Unless",
  "Until", "Whereas", "Whenever", "Wherever", "Whether", "While", "When", "Where", "However",
  "Therefore", "Moreover", "Furthermore", "Nevertheless", "Nonetheless", "Consequently",
  "Accordingly", "Hence", "Thus", "Besides", "Otherwise", "Meanwhile", "Instead", "Apart",
  "Despite", "Notwithstanding",
];

const COMMON_PROPER_NOUNS: &[&str] = &[
  "god", "india", "lord", "brahman", "atman", "krishna", "krsna", "arjuna", "shankara",
  "sankara", "shankaracharya", "sankaracharya", "vedanta", "sanskrit", "gita", "geeta",
  "upanishad", "upanishads", "veda", "vedas", "shastra", "sastra", "samsara", "prakriti",
  "prakrti", "purusha", "purusa", "ishwara", "isvara", "vasudeva", "narayana", "vyasa",
  "badarayana", "ramanuja", "madhva", "patanjali", "jaimini", "kapila", "buddha", "christ",
  "bible", "koran", "quran", "he", "his", "him", "thou", "thee", "thy", "you", "your", "me", "my",
  "mine", "it", "its",
];

fn fold_latin_ascii(token: &str) -> String {
  token
    .nfd()
    .filter(|ch| !unicode_normalization::char::is_combining_mark(*ch))
    .collect::<String>()
    .to_lowercase()
}

/// Mask frontmatter, state blocks, code, tables, headings, and inline
/// markup while preserving exact newline counts.
fn prepare_prose_for_scramble_scan(text: &str) -> String {
  let mut s = text.to_string();
  let fm_re = fancy(r"(?s)^(?:\+\+\+[ \t]*\n.*?\n\+\+\+|---[ \t]*\n.*?\n---)[ \t]*(?=\n|$)");
  if let Ok(Some(m)) = fm_re.find(&s) {
    if m.start() == 0 {
      let nl = "\n".repeat(s[m.start()..m.end()].matches('\n').count());
      s = format!("{nl}{}", &s[m.end()..]);
    }
  }
  while let Some(blk) = find_llm_proofreading_state_block(&s) {
    let map = CharMap::new(&s);
    let span_txt = &s[map.byte_index(blk.start)..map.byte_index(blk.end)];
    let nl = "\n".repeat(span_txt.matches('\n').count());
    s = format!(
      "{}{}{}",
      &s[..map.byte_index(blk.start)],
      nl,
      &s[map.byte_index(blk.end)..]
    );
  }

  let lines: Vec<String> = s.split('\n').map(|l| l.to_string()).collect();
  let mut skip = fence_skip_mask(&lines);
  apply_table_skip(&lines, &mut skip);

  let heading_re = plain(r"^\s*#{1,6}\s");
  let mut out_lines: Vec<String> = Vec::with_capacity(lines.len());
  for (idx, line) in lines.iter().enumerate() {
    if skip[idx] || heading_re.is_match(line) {
      out_lines.push(String::new());
      continue;
    }
    let mut ln = plain_sub(line, r"^\s*\[\^[^\]\n]+\]:[ \t]*", "");
    ln = editorial_old_pattern_re().replace_all(&ln, "$1").into_owned();
    ln = page_marker_re().replace_all(&ln, " ").into_owned();
    ln = ln.replace("[[??]]", " ");
    ln = inline_code_re().replace_all(&ln, " ").into_owned();
    ln = plain_sub(&ln, r"\]\([^)\n]*\)", "]");
    ln = plain_sub(&ln, r"https?://\S+", " ");
    ln = plain_sub(&ln, r"<[^>\n]+>", " ");
    ln = plain_sub(&ln, r"\[\^[^\]\n]+\]", "");
    ln = plain_sub(&ln, r"[ \t]{2,}", " ");
    out_lines.push(ln);
  }
  out_lines.join("\n")
}

fn scramble_context(cleaned: &str, start_c: usize, end_c: usize) -> String {
  let lo = start_c.saturating_sub(30);
  let hi = (end_c + 30).min(char_len(cleaned));
  plain_sub(&char_slice(cleaned, lo, hi), r"\s+", " ").trim().to_string()
}

/// Flag likely 2-line Drive-OCR vertical interleaves in English/IAST
/// prose. See the Python docstring for the two signatures
/// (`stranded_period`, `phrase_restart`).
pub fn find_vertical_line_scrambles(text: &str) -> Vec<VerticalLineScramble> {
  if text.is_empty() {
    return Vec::new();
  }
  let cleaned = prepare_prose_for_scramble_scan(text);
  let map = CharMap::new(&cleaned);
  let total_c = map.char_len();

  let stranded_pattern = format!(
    r"(?<![\p{{L}}\p{{N}}.\-_])(?P<prev>{LATIN_ALPHA_CLASS}{{3,}})(?<!\.)\.(?!\.){SCRAMBLE_SEP}(?P<next>{LATIN_LOWER_CLASS}{{2,}})\b"
  );
  let stranded_re = fancy(&stranded_pattern);
  let roman_re = plain(r"^(?:c{0,3}(?:xc|xl|l?x{0,3})(?:ix|iv|v?i{0,3}))$");

  let mut raw_hits: Vec<(usize, VerticalLineScramble)> = Vec::new();
  let mut stranded_dot_positions: HashSet<usize> = HashSet::new();

  for m in stranded_re.find_iter(&cleaned).flatten() {
    let Ok(Some(caps)) = stranded_re.captures_from_pos(&cleaned, m.start()) else { continue };
    // Groups: 1=prev, 2=next (fancy-regex Captures has no get_by_name).
    let (Some(prev_g), Some(next_g)) = (caps.get(1), caps.get(2)) else {
      continue;
    };
    let prev_tok = prev_g.as_str().to_string();
    let next_tok = next_g.as_str().to_string();
    if SCRAMBLE_ABBREVIATIONS.contains(&fold_latin_ascii(&prev_tok).as_str()) {
      continue;
    }
    if char_len(&next_tok) >= 2 && fullmatch_plain(&roman_re, &next_tok) {
      continue;
    }
    let prev_start_c = map.char_index(prev_g.start());
    let dot_pos = prev_start_c + char_len(&prev_tok);
    stranded_dot_positions.insert(dot_pos);
    let start_c = map.char_index(m.start());
    let end_c = map.char_index(m.end());
    raw_hits.push((
      start_c,
      VerticalLineScramble {
        line: cleaned[..m.start()].matches('\n').count() + 1,
        kind: "stranded_period".to_string(),
        r#match: plain_sub(m.as_str(), r"\s+", " "),
        context: scramble_context(&cleaned, start_c, end_c),
      },
    ));
  }

  // Sentence intervals (stranded periods do NOT break a sentence).
  let mut boundary_indices: Vec<usize> = vec![0];
  let boundary_re = plain(r"\n[ \t]*\n|[?!।॥]|\.");
  let after_re = plain(r##"^["'”’)\]]*(?:\s|$)"##);
  for m in boundary_re.find_iter(&cleaned) {
    let tok = m.as_str();
    let pos_c = map.char_index(m.start());
    let end_c = map.char_index(m.end());
    if tok == "." {
      if stranded_dot_positions.contains(&pos_c) {
        continue;
      }
      let after_ok = pos_c + 1 >= total_c
        || after_re.is_match(&char_slice(&cleaned, pos_c + 1, (pos_c + 4).min(total_c)));
      if !after_ok {
        continue;
      }
      let window = char_slice(&cleaned, pos_c.saturating_sub(24), pos_c);
      let prev_word_re = plain(&format!("({LATIN_ALPHA_CLASS}+)$"));
      if let Some(caps) = prev_word_re.captures(&window) {
        let w = fold_latin_ascii(caps.get(1).unwrap().as_str());
        if char_len(&w) <= 2 || SCRAMBLE_ABBREVIATIONS.contains(&w.as_str()) {
          continue;
        }
      }
    }
    boundary_indices.push(end_c);
  }
  if *boundary_indices.last().unwrap() < total_c {
    boundary_indices.push(total_c);
  }

  let mut scrambled_ranges: Vec<(usize, usize)> = Vec::new();
  if !stranded_dot_positions.is_empty() {
    for w in boundary_indices.windows(2) {
      let (lo, hi) = (w[0], w[1]);
      if stranded_dot_positions.iter().any(|d| lo <= *d && *d < hi) {
        scrambled_ranges.push((lo, hi));
      }
    }
  }
  let in_scrambled = |pos: usize| scrambled_ranges.iter().any(|(lo, hi)| *lo <= pos && pos < *hi);

  let mut seen_restart_starts: HashSet<usize> = HashSet::new();
  let double_pat = format!(
    r"\b(?P<prep>the|a|an){SCRAMBLE_SEP}(?P<cap>The|A|An){SCRAMBLE_SEP}(?P<next>{LATIN_ALPHA_CLASS}{{2,}})\b"
  );
  let double_re = fancy(&double_pat);
  for m in double_re.find_iter(&cleaned).flatten() {
    let start_c = map.char_index(m.start());
    seen_restart_starts.insert(start_c);
    raw_hits.push((
      start_c,
      VerticalLineScramble {
        line: cleaned[..m.start()].matches('\n').count() + 1,
        kind: "phrase_restart".to_string(),
        r#match: plain_sub(m.as_str(), r"\s+", " "),
        context: scramble_context(&cleaned, start_c, map.char_index(m.end())),
      },
    ));
  }

  let mid_pat = format!(
    r"\b(?P<prep>of|the|a|an|in|on|at|to|for|with|from|by|whose|which|that|and|or|there){SCRAMBLE_SEP}(?P<cap>A|{LATIN_UPPER_CLASS}{LATIN_LOWER_CLASS}+){SCRAMBLE_SEP}(?P<next>{LATIN_LOWER_CLASS}{{2,}})\b"
  );
  let mid_re = fancy(&mid_pat);
  for m in mid_re.find_iter(&cleaned).flatten() {
    let start_c = map.char_index(m.start());
    if seen_restart_starts.contains(&start_c) {
      continue;
    }
    let Ok(Some(caps)) = mid_re.captures_from_pos(&cleaned, m.start()) else { continue };
    // Groups: 1=prep, 2=cap, 3=next.
    let cap_tok = caps.get(2).map(|g| g.as_str().to_string()).unwrap_or_default();
    let folded_cap = fold_latin_ascii(&cap_tok);
    let is_anomalous = ANOMALOUS_RESTART_CAPS.contains(&cap_tok.as_str());
    let is_companion =
      in_scrambled(start_c) && !COMMON_PROPER_NOUNS.contains(&folded_cap.as_str());
    if !(is_anomalous || is_companion) {
      continue;
    }
    seen_restart_starts.insert(start_c);
    raw_hits.push((
      start_c,
      VerticalLineScramble {
        line: cleaned[..m.start()].matches('\n').count() + 1,
        kind: "phrase_restart".to_string(),
        r#match: plain_sub(m.as_str(), r"\s+", " "),
        context: scramble_context(&cleaned, start_c, map.char_index(m.end())),
      },
    ));
  }

  raw_hits.sort_by_key(|(pos, _)| *pos);
  raw_hits.into_iter().map(|(_, hit)| hit).collect()
}

// ---------------------------------------------------------------------------
// Faux-bold stuttering detection/cleanup and OCR quality assessment.
// ---------------------------------------------------------------------------

/// Result of [`detect_faux_bold_stuttering`].
#[derive(Debug, Clone, PartialEq)]
pub struct StutterReport {
  pub has_stuttering: bool,
  pub punct_repeats: Vec<String>,
  pub token_repeats: Vec<String>,
  pub phrase_repeats: Vec<String>,
  pub broken_deva_wraps: Vec<String>,
}

const SANSKRIT_VIPSA_TOKENS: &[&str] = &[
  "यदा", "तदा", "यत्र", "तत्र", "यथा", "तथा", "ये", "ते", "यं", "तं", "या", "सा", "यद्", "तद्",
  "यत्", "तत्", "यो", "स", "पुनः", "पुनर्", "सर्वं", "सर्व", "एकं", "किं", "कथं", "क्व",
  "प्रत्येकं", "मुहुः", "शनैः", "नित्यं", "सदा",
];

fn stutter_fm_re() -> FancyRegex {
  fancy(r"(?s)^\+\+\+\n.*?\n\+\+\+[ \t]*\n?")
}
fn stutter_punct_re() -> FancyRegex {
  fancy(r"([:;,\u0964\u0965])(?:[ \t]*\n?[ \t]*\1){2,}")
}
fn stutter_3x_re() -> FancyRegex {
  fancy(
    r"(?<![A-Za-z0-9\u0900-\u097F])([A-Za-z\u0900-\u097F][A-Za-z0-9'\u0900-\u097F-]*)(?:[ \t]*\n?[ \t]*\1){2,}(?![A-Za-z0-9\u0900-\u097F])",
  )
}
fn stutter_2x_re() -> FancyRegex {
  fancy(
    r"(?<![A-Za-z0-9\u0900-\u097F])([A-Za-z\u0900-\u097F][A-Za-z0-9'\u0900-\u097F-]{2,})[ \t]*\n[ \t]*\1(?![A-Za-z0-9\u0900-\u097F])",
  )
}
fn stutter_phrase_re() -> FancyRegex {
  fancy(
    r"(?<![A-Za-z0-9\u0900-\u097F(\[])((?:[A-Za-z\u0900-\u097F(\[][A-Za-z0-9'\u0900-\u097F()\[\],;:\-]*[ \t]+){2,24}[A-Za-z\u0900-\u097F(\[][A-Za-z0-9'\u0900-\u097F()\[\],;:\-]*)(?:[ \t]*\n?[ \t]*\1){1,}",
  )
}

/// Split `body` into paragraphs (`\n\n`) and further slice huge single
/// paragraphs (e.g. raw `.pdf.txt` files lacking blank lines) into line
/// windows `(window_text, owned_prefix_bytes)` with a 3-line lookahead tail so
/// `fancy_regex` never spends quadratic time backtracking and matches starting
/// in the owned prefix are counted exactly once.
fn chunk_for_stutter_scan(body: &str, max_lines: usize, overlap: usize) -> Vec<(String, usize)> {
  let mut chunks = Vec::new();
  for para in body.split("\n\n") {
    if para.is_empty() {
      continue;
    }
    let lines: Vec<&str> = para.split('\n').collect();
    if lines.len() <= max_lines && para.len() <= 4096 {
      chunks.push((para.to_string(), para.len()));
    } else {
      let step = max_lines.saturating_sub(overlap).max(1);
      let mut i = 0;
      while i < lines.len() {
        let end = (i + max_lines).min(lines.len());
        let window = lines[i..end].join("\n");
        let owned_len = if end == lines.len() {
          window.len()
        } else {
          lines[i..(i + step).min(end)].join("\n").len() + 1
        };
        chunks.push((window, owned_len));
        if end == lines.len() {
          break;
        }
        i += step;
      }
    }
  }
  chunks
}

fn fancy_find_owned_safe(
  text: &str,
  owned_len: usize,
  re: &FancyRegex,
  max_chars: Option<usize>,
) -> Vec<String> {
  let mut out = Vec::new();
  let mut pos = 0usize;
  let limit = owned_len.min(text.len());
  while pos < limit {
    match re.find_from_pos(text, pos) {
      Ok(Some(m)) => {
        if m.start() >= limit {
          break;
        }
        let s = match max_chars {
          Some(n) => char_slice(m.as_str(), 0, n),
          None => m.as_str().to_string(),
        };
        out.push(s);
        pos = if m.end() > m.start() {
          m.end()
        } else {
          m.end() + text[m.end()..].chars().next().map(|c| c.len_utf8()).unwrap_or(1)
        };
      }
      Err(_) => {
        if pos >= limit {
          break;
        }
        pos += text[pos..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
      }
      Ok(None) => break,
    }
  }
  out
}

fn fancy_replace_group1_safe(text: &str, re: &FancyRegex) -> String {
  let mut out = String::with_capacity(text.len());
  let mut last = 0usize;
  let mut pos = 0usize;
  while pos <= text.len() {
    match re.find_from_pos(text, pos) {
      Ok(Some(m)) => {
        if let Ok(Some(caps)) = re.captures_from_pos(text, m.start()) {
          if let Some(g1) = caps.get(1) {
            out.push_str(&text[last..m.start()]);
            out.push_str(g1.as_str());
            last = m.end();
          }
        }
        pos = if m.end() > m.start() {
          m.end()
        } else {
          m.end() + text[m.end()..].chars().next().map(|c| c.len_utf8()).unwrap_or(1)
        };
      }
      Err(_) => {
        // Advance past this starting position on BacktrackLimitExceeded rather than panicking.
        if pos >= text.len() {
          break;
        }
        pos += text[pos..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
      }
      Ok(None) => break,
    }
  }
  out.push_str(&text[last..]);
  out
}
fn broken_deva_conjunct_re() -> FancyRegex {
  fancy(
    r"(?<=[\u0915-\u0939]\u094d)[ \t]*\n(?![ \t]*\n)[ \t]*(?=[\u0915-\u0939][\u093e-\u094c\u0902\u0903]?(?![\u0900-\u097F]))",
  )
}
fn broken_deva_matra_re() -> FancyRegex {
  fancy(r"(?<=[\u0900-\u097F])[ \t]*\n(?![ \t]*\n)[ \t]*(?=[\u093e-\u094d\u0902\u0903])")
}

/// Detect PDF faux-bold / overprint stuttering and broken Devanāgarī
/// wraps in extracted text. Genuine single-line 2× Sanskrit *vīpsā*
/// (`यदा यदा`, `तत्र तत्र`) is not flagged.
pub fn detect_faux_bold_stuttering(text: &str) -> StutterReport {
  let fm_re = stutter_fm_re();
  let body: &str = match fm_re.find(text) {
    Ok(Some(m)) if m.start() == 0 => &text[m.end()..],
    _ => text,
  };
  let p_re = stutter_punct_re();
  let r3_re = stutter_3x_re();
  let re2x = stutter_2x_re();
  let ph_re = stutter_phrase_re();
  let deva_res = [broken_deva_conjunct_re(), broken_deva_matra_re()];

  let mut punct_repeats: Vec<String> = Vec::new();
  let mut token_repeats: Vec<String> = Vec::new();
  let mut phrase_repeats: Vec<String> = Vec::new();
  let mut broken_deva_wraps: Vec<String> = Vec::new();

  for (chunk, owned_len) in chunk_for_stutter_scan(body, 40, 5) {
    let limit = owned_len.min(chunk.len());
    punct_repeats.extend(fancy_find_owned_safe(&chunk, limit, &p_re, None));
    token_repeats.extend(fancy_find_owned_safe(&chunk, limit, &r3_re, None));
    let mut pos = 0usize;
    while pos < limit {
      match re2x.find_from_pos(&chunk, pos) {
        Ok(Some(m)) => {
          if m.start() >= limit {
            break;
          }
          if let Ok(Some(caps)) = re2x.captures_from_pos(&chunk, m.start()) {
            let g1 = caps.get(1).map(|g| g.as_str()).unwrap_or("");
            if !SANSKRIT_VIPSA_TOKENS.contains(&g1) {
              token_repeats.push(m.as_str().to_string());
            }
          }
          pos = if m.end() > m.start() {
            m.end()
          } else {
            m.end() + chunk[m.end()..].chars().next().map(|c| c.len_utf8()).unwrap_or(1)
          };
        }
        Err(_) => {
          if pos >= limit {
            break;
          }
          pos += chunk[pos..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        }
        Ok(None) => break,
      }
    }
    phrase_repeats.extend(fancy_find_owned_safe(&chunk, limit, &ph_re, Some(120)));
    let chunk_len_c = char_len(&chunk);
    for re in &deva_res {
      let mut dpos = 0usize;
      while dpos < limit {
        match re.find_from_pos(&chunk, dpos) {
          Ok(Some(m)) => {
            if m.start() >= limit {
              break;
            }
            let s_c = byte_to_char(&chunk, m.start());
            let e_c = byte_to_char(&chunk, m.end());
            broken_deva_wraps.push(char_slice(
              &chunk,
              s_c.saturating_sub(10),
              (e_c + 10).min(chunk_len_c),
            ));
            dpos = if m.end() > m.start() {
              m.end()
            } else {
              m.end() + chunk[m.end()..].chars().next().map(|c| c.len_utf8()).unwrap_or(1)
            };
          }
          Err(_) => {
            if dpos >= limit {
              break;
            }
            dpos += chunk[dpos..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
          }
          Ok(None) => break,
        }
      }
    }
  }
  let has_stuttering = !punct_repeats.is_empty()
    || !token_repeats.is_empty()
    || !phrase_repeats.is_empty()
    || !broken_deva_wraps.is_empty();
  StutterReport { has_stuttering, punct_repeats, token_repeats, phrase_repeats, broken_deva_wraps }
}

/// Repair PDF faux-bold / overprint stuttering in already-extracted
/// text, preserving TOML frontmatter and genuine Sanskrit *vīpsā*.
pub fn clean_faux_bold_stuttering(text: &str, fix_deva_wraps: bool) -> String {
  if text.is_empty() {
    return text.to_string();
  }
  let fm_re = stutter_fm_re();
  let (fm, mut body) = match fm_re.find(text) {
    Ok(Some(m)) if m.start() == 0 => {
      (text[..m.end()].to_string(), text[m.end()..].to_string())
    }
    _ => (String::new(), text.to_string()),
  };
  if fix_deva_wraps {
    body = broken_deva_conjunct_re().replace_all(&body, "").into_owned();
    body = broken_deva_matra_re().replace_all(&body, "").into_owned();
  }
  let p_re = stutter_punct_re();
  let ph_re = stutter_phrase_re();
  let r3_re = stutter_3x_re();
  body = body
    .split("\n\n")
    .map(|para| {
      let mut p = para.to_string();
      loop {
        let prev = p.clone();
        p = fancy_replace_group1_safe(&p, &p_re);
        p = fancy_replace_group1_safe(&p, &ph_re);
        p = fancy_replace_group1_safe(&p, &r3_re);
        p = fancy_replace_with(&p, r"(?<![A-Za-z0-9\u0900-\u097F])([A-Za-z\u0900-\u097F][A-Za-z0-9'\u0900-\u097F-]{2,})[ \t]*\n[ \t]*\1(?![A-Za-z0-9\u0900-\u097F])", &|caps| {
          let g1 = caps.get(1).unwrap().as_str();
          if SANSKRIT_VIPSA_TOKENS.contains(&g1) {
            caps.get(0).unwrap().as_str().to_string()
          } else {
            g1.to_string()
          }
        });
        if p == prev {
          break;
        }
      }
      p
    })
    .collect::<Vec<_>>()
    .join("\n\n");
  format!("{fm}{body}")
}

/// Options for [`assess_ocr_quality`] (Python keyword args).
#[derive(Debug, Clone)]
pub struct AssessOcrOptions {
  pub min_chars_per_page: usize,
  pub allow_cjk_or_arabic: bool,
  pub max_stray_script_chars: usize,
  pub soft_cap_ratio: f64,
}

impl Default for AssessOcrOptions {
  fn default() -> Self {
    Self {
      min_chars_per_page: 80,
      allow_cjk_or_arabic: false,
      max_stray_script_chars: 3,
      soft_cap_ratio: 0.20,
    }
  }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FlaggedPage {
  pub page: String,
  pub reasons: Vec<String>,
}

/// Result of [`assess_ocr_quality`].
#[derive(Debug, Clone, PartialEq)]
pub struct OcrQualityReport {
  pub total_pages: usize,
  pub flagged_pages: Vec<FlaggedPage>,
  pub flagged_count: usize,
  pub flagged_ratio: f64,
  pub local_vision_soft_cap: usize,
  pub exceeds_soft_cap: bool,
  pub recommendation: String,
}

/// Assess extracted/OCR'd page-marked text (`[[P1]]..[[PN]]`) and
/// compute the 1-in-5 vision cap. See the Python docstring for the
/// flagging reasons and recommendation values.
pub fn assess_ocr_quality(text: &str, opts: &AssessOcrOptions) -> OcrQualityReport {
  let (_, mut segments) = extract_page_segments(text);
  if segments.is_empty() {
    segments = vec![("1".to_string(), text.to_string())];
  }
  let doubtful_re = plain(r"\[\[(?:[^\[\]|]+\|)?\?\?\]\]|\.\.\.\[\[\?\?\]\]");
  let stray_re = plain(r"[\u0600-\u06FF\u0400-\u04FF\u4E00-\u9FFF\u3040-\u30FF\uAC00-\uD7AF\uFFFD]");

  let mut flagged_pages: Vec<FlaggedPage> = Vec::new();
  for (pid, slice_text) in &segments {
    let stripped = slice_text.trim();
    let mut reasons: Vec<String> = Vec::new();
    let nchars = char_len(stripped);
    if nchars < opts.min_chars_per_page {
      reasons.push(format!("short_or_empty({nchars} chars)"));
    }
    let doubtful_count = doubtful_re.find_iter(stripped).count();
    if doubtful_count >= 2 {
      reasons.push(format!("doubtful_spans({doubtful_count})"));
    }
    if !opts.allow_cjk_or_arabic {
      let stray_hits = stray_re.find_iter(stripped).count();
      if stray_hits > opts.max_stray_script_chars {
        reasons.push(format!("stray_script_chars({stray_hits})"));
      }
    }
    if detect_faux_bold_stuttering(stripped).has_stuttering {
      reasons.push("faux_bold_stuttering".to_string());
    }
    if !reasons.is_empty() {
      flagged_pages.push(FlaggedPage { page: pid.clone(), reasons });
    }
  }

  let total_pages = segments.len();
  let soft_cap = (total_pages as f64 * opts.soft_cap_ratio).ceil().max(1.0) as usize;
  let flagged_count = flagged_pages.len();
  let exceeds_soft_cap = flagged_count > soft_cap;
  let recommendation = if flagged_count == 0 {
    "ok".to_string()
  } else if exceeds_soft_cap {
    "escalate_kaggle_or_confirm_paid_vision".to_string()
  } else {
    "spot_check_within_cap".to_string()
  };
  OcrQualityReport {
    total_pages,
    flagged_pages,
    flagged_count,
    flagged_ratio: round4(flagged_count as f64 / total_pages as f64),
    local_vision_soft_cap: soft_cap,
    exceeds_soft_cap,
    recommendation,
  }
}

// ---------------------------------------------------------------------------
// OCR line normalization, LIS page-sequence and running-header helpers.
// ---------------------------------------------------------------------------

/// Collapse Drive-OCR line noise (zero-width chars, stray escapes,
/// dandas, stars).
pub fn normalize_ocr_line(line: &str) -> String {
  let s = line.replace('\u{200c}', "").replace('\u{a0}', " ").replace('\r', "");
  let s = s.replace("\\.", ".").replace("\\*", "").replace('\\', "");
  let s = s.replace("||", "॥").replace('|', "।");
  let s = plain_sub(&s, r"\*{1,4}", "");
  plain_sub(&s, r"[ \t]+", " ").trim().to_string()
}

/// Return the longest strictly-increasing `(line_no, page_no)`
/// subsequence of `candidates` (ordered by line number), via the
/// O(n log n) patience algorithm.
pub fn longest_increasing_page_sequence(
  candidates: &[(i64, i64)],
) -> Vec<(i64, i64)> {
  if candidates.is_empty() {
    return Vec::new();
  }
  let mut tails: Vec<i64> = Vec::new();
  let mut tail_idx: Vec<usize> = Vec::new();
  let mut parent: Vec<i64> = vec![-1; candidates.len()];
  for (i, &(_, val)) in candidates.iter().enumerate() {
    let pos = tails.partition_point(|x| *x < val);
    if pos == tails.len() {
      tails.push(val);
      tail_idx.push(i);
    } else {
      tails[pos] = val;
      tail_idx[pos] = i;
    }
    if pos > 0 {
      parent[i] = tail_idx[pos - 1] as i64;
    }
  }
  let mut res: Vec<(i64, i64)> = Vec::new();
  let mut k: i64 = *tail_idx.last().unwrap() as i64;
  while k != -1 {
    res.push(candidates[k as usize]);
    k = parent[k as usize];
  }
  res.reverse();
  res
}

fn normalize_header_text(text: &str) -> String {
  plain_sub(&normalize_ocr_line(text), r"\s+", " ").trim().to_string()
}

/// Check whether `line` is a book/topic running header (exact match, or
/// a book header contained with at most `header_slop` extra chars).
pub fn is_running_header_line(
  line: &str,
  book_running_headers: &[String],
  topic_running_headers: &[String],
  header_slop: usize,
) -> bool {
  let s = normalize_header_text(line);
  if s.is_empty() {
    return false;
  }
  let book_set: Vec<String> =
    book_running_headers.iter().map(|h| normalize_header_text(h)).collect();
  let topic_set: Vec<String> =
    topic_running_headers.iter().map(|h| normalize_header_text(h)).collect();
  if book_set.contains(&s) || topic_set.contains(&s) {
    return true;
  }
  let s_len = char_len(&s);
  for bh in &book_set {
    if !bh.is_empty() && s.contains(bh.as_str()) && s_len - char_len(bh) <= header_slop {
      return true;
    }
  }
  false
}

/// Strip a book running header glued to the start/end of `line` when
/// the leftover text is at most `max_affix_slop` chars.
pub fn strip_running_header_affix(
  line: &str,
  book_running_headers: &[String],
  max_affix_slop: usize,
) -> String {
  let s = normalize_header_text(line);
  for h in book_running_headers {
    let bh = normalize_header_text(h);
    if bh.is_empty() || bh.len() >= s.len() {
      continue;
    }
    let leftover = char_len(&s) - char_len(&bh);
    if leftover > max_affix_slop {
      continue;
    }
    if let Some(head) = s.strip_suffix(bh.as_str()) {
      return head.trim().to_string();
    }
    if let Some(tail) = s.strip_prefix(bh.as_str()) {
      return tail.trim().to_string();
    }
  }
  s
}

pub fn kannada_digit_map() -> HashMap<char, String> {
  (0..10)
    .map(|i| (char::from_u32(0x0CE6 + i).unwrap(), i.to_string()))
    .collect()
}

fn translate_with_digit_map(s: &str, digit_map: Option<&HashMap<char, String>>) -> String {
  match digit_map {
    None => s.to_string(),
    Some(map) => s
      .chars()
      .map(|c| map.get(&c).cloned().unwrap_or_else(|| c.to_string()))
      .collect(),
  }
}

fn indic_digit_value(c: char) -> Option<u32> {
  let cp = c as u32;
  if c.is_ascii_digit() {
    return c.to_digit(10);
  }
  for start in [0x0966u32, 0x09e6, 0x0a66, 0x0ae6, 0x0b66, 0x0be6, 0x0c66, 0x0ce6, 0x0d66, 0x0de6] {
    if (start..start + 10).contains(&cp) {
      return Some(cp - start);
    }
  }
  None
}

fn parse_int_token(s: &str) -> Option<i64> {
  let mut val: i64 = 0;
  let mut any = false;
  for c in s.chars() {
    let d = indic_digit_value(c)? as i64;
    val = val.checked_mul(10)?.checked_add(d)?;
    any = true;
  }
  if any { Some(val) } else { None }
}

/// Split glued/dotted page numbers onto standalone lines. See the
/// Python docstring; `digit_map` (e.g. [`kannada_digit_map`]) translates
/// non-ASCII digits for the numeric-range check while the emitted token
/// preserves the original script.
pub fn split_glued_page_numbers(
  lines: &[String],
  book_running_headers: &[String],
  topic_running_headers: &[String],
  max_page: i64,
  digit_map: Option<&HashMap<char, String>>,
  small_page_threshold: i64,
) -> Vec<String> {
  let digit_chars = {
    let mut dc = String::from("0-9");
    if let Some(map) = digit_map {
      let mut keys: Vec<char> = map.keys().copied().collect();
      keys.sort();
      for c in keys {
        dc.push_str(&regex::escape(&c.to_string()));
      }
    }
    dc
  };
  let dotted_re = plain(&format!(r"([{digit_chars}])\.([{digit_chars}]{{2}})"));
  let glued_re = fancy(&format!(r"(?<=[^\d\s][.।॥])([{digit_chars}]{{1,3}})$"));
  let book_set: Vec<String> =
    book_running_headers.iter().map(|h| normalize_header_text(h)).collect();
  let topic_set: Vec<String> =
    topic_running_headers.iter().map(|h| normalize_header_text(h)).collect();
  let is_hdr_raw = |raw: &str| -> bool {
    let s_norm = normalize_header_text(raw);
    book_set.contains(&s_norm) || topic_set.contains(&s_norm)
  };

  let mut out: Vec<String> = Vec::new();
  for (idx, raw) in lines.iter().enumerate() {
    let s = normalize_ocr_line(raw);
    let near_hdr = (idx > 0 && is_hdr_raw(&lines[idx - 1]))
      || (idx + 1 < lines.len() && is_hdr_raw(&lines[idx + 1]));
    if let Some(caps) = dotted_re.captures(&s) {
      let m = caps.get(0).unwrap();
      if m.start() == 0 && m.end() == s.len() && near_hdr {
        out.push(format!(
          "{}{}",
          caps.get(1).unwrap().as_str(),
          caps.get(2).unwrap().as_str()
        ));
        continue;
      }
    }
    if let Ok(Some(m)) = glued_re.find(&s) {
      if let Ok(Some(caps)) = glued_re.captures_from_pos(&s, m.start()) {
        let token = caps.get(1).unwrap().as_str().to_string();
        let translated = translate_with_digit_map(&token, digit_map);
        if let Some(val) = parse_int_token(&translated) {
          if (1..=max_page).contains(&val) && (near_hdr || val > small_page_threshold) {
            let head = s[..m.start()].trim().to_string();
            if !head.is_empty() {
              out.push(head);
            }
            out.push(token);
            continue;
          }
        }
      }
    }
    out.push(raw.clone());
  }
  out
}

/// Map 1-based `{line_no: page_no}` via globally monotonic LIS
/// filtering. See the Python docstring.
#[allow(clippy::too_many_arguments)]
pub fn detect_page_number_map(
  lines: &[String],
  start_ln: i64,
  end_ln: i64,
  book_running_headers: &[String],
  topic_running_headers: &[String],
  max_page: i64,
  digit_map: Option<&HashMap<char, String>>,
  exclude_lns: &[i64],
  small_page_threshold: i64,
  header_slop: usize,
) -> BTreeMap<i64, i64> {
  let exclude: HashSet<i64> = exclude_lns.iter().copied().collect();
  let book_set: Vec<String> =
    book_running_headers.iter().map(|h| normalize_header_text(h)).collect();
  let topic_set: Vec<String> =
    topic_running_headers.iter().map(|h| normalize_header_text(h)).collect();
  let is_hdr = |idx0: i64| -> bool {
    if idx0 < 0 || idx0 as usize >= lines.len() {
      return false;
    }
    let s = normalize_header_text(&lines[idx0 as usize]);
    if book_set.contains(&s) || topic_set.contains(&s) {
      return true;
    }
    book_set.iter().any(|bh| {
      !bh.is_empty() && s.contains(bh.as_str()) && char_len(&s) - char_len(bh) <= header_slop
    })
  };

  let standalone_re = plain(r"^\d{1,3}$");
  let mut cands: Vec<(i64, i64)> = Vec::new();
  let last_ln = end_ln.min(lines.len() as i64);
  let mut ln = start_ln;
  while ln <= last_ln {
    if exclude.contains(&ln) || ln < 1 {
      ln += 1;
      continue;
    }
    let s = normalize_ocr_line(&lines[(ln - 1) as usize]);
    let sa = translate_with_digit_map(&s, digit_map);
    let sa = sa.trim().to_string();
    if standalone_re.is_match(&sa) {
      if let Some(val) = parse_int_token(&sa) {
        if (1..=max_page).contains(&val) {
          let idx0 = ln - 1;
          let near_hdr = [idx0 - 2, idx0 - 1, idx0 + 1, idx0 + 2]
            .iter()
            .any(|j| is_hdr(*j));
          if near_hdr || val > small_page_threshold {
            cands.push((ln, val));
          }
        }
      }
    }
    ln += 1;
  }
  longest_increasing_page_sequence(&cands).into_iter().collect()
}

pub const KANNADA_SCRIPT_RE: &str = r"[\u0c80-\u0cff]";
pub const KANNADA_ORNAMENT_RE: &str = r"[\u0c85-\u0cb9]";
pub const SEAL_STAMP_GARBAGE_RE: &str = concat!(
  r"[\u0980-\u0c7f\u0d00-\u0d7f\u0e00-\u0eff\u0f00-\u0fff",
  r"\u0600-\u06ff\u0590-\u05ff\u1000-\u109f\u1200-\u137f\u1780-\u17ff",
  r"\u3000-\u9fff\uac00-\ud7af\uf900-\ufaff]"
);

fn try_plain(pattern: &str) -> Option<Regex> {
  Regex::new(pattern).ok()
}

/// Check whether a normalized OCR line is seal/stamp garbage or noise.
/// Patterns are `regex`-module pattern strings (compiled with the
/// Rust `regex` crate; a pattern that fails to compile is treated as
/// non-matching). For Kannada pipelines pass
/// `garbage_char_pattern = SEAL_STAMP_GARBAGE_RE`,
/// `script_char_pattern = KANNADA_SCRIPT_RE`, and
/// `single_ornament_pattern = KANNADA_ORNAMENT_RE`.
pub fn is_garbage_ocr_line(
  line: &str,
  near_header: bool,
  garbage_char_pattern: Option<&str>,
  script_char_pattern: Option<&str>,
  script_hit_min: usize,
  single_ornament_pattern: Option<&str>,
) -> bool {
  let s = normalize_ocr_line(line);
  if s.is_empty() {
    return true;
  }
  if let Some(pat) = garbage_char_pattern {
    if let Some(re) = try_plain(pat) {
      if re.is_match(&s) {
        match script_char_pattern {
          None => return true,
          Some(spat) => {
            let hits = try_plain(spat).map(|re| re.find_iter(&s).count()).unwrap_or(0);
            if hits < script_hit_min {
              return true;
            }
          }
        }
      }
    }
  }
  if fullmatch_plain(&plain(r"[\W_]+"), &s) && s != "---" {
    return true;
  }
  if let Some(pat) = single_ornament_pattern {
    if let Some(re) = try_plain(pat) {
      if fullmatch_plain(&re, &s) {
        return true;
      }
    }
  }
  if let Some(spat) = script_char_pattern {
    let script_re = try_plain(spat);
    let has_script = script_re.as_ref().map(|re| re.is_match(&s)).unwrap_or(false);
    if !has_script {
      if plain(r"^\d{1,2}\s*[-–.]\s*\d{1,2}").is_match(&s)
        || plain(r"^\(\d{1,2}[-–.]\d{1,2}").is_match(&s)
      {
        return false;
      }
      if s.split_whitespace().count() >= 3 && plain(r"[a-z]{3,}").is_match(&s) {
        return false;
      }
      if near_header && char_len(&s) <= 12 {
        return true;
      }
      if fullmatch_plain(
        &plain(r###"[A-Za-z0-9$%&@#=*+\-./:;\"'<>!?~\s]{1,10}"###),
        &s,
      ) {
        return true;
      }
    }
  }
  false
}

// ---------------------------------------------------------------------------
// Page segments, two-column decolumnization, witness alignment.
// ---------------------------------------------------------------------------

/// Split `text` into `(prelude, [(page_id, body_slice), ...])` across
/// `[[P...]]` markers.
pub fn extract_page_segments(text: &str) -> (String, Vec<(String, String)>) {
  let re = page_marker_re();
  let mut matches: Vec<(String, usize, usize)> = Vec::new();
  for m in re.find_iter(text).flatten() {
    if let Ok(Some(caps)) = re.captures_from_pos(text, m.start()) {
      if let Some(g) = caps.get(1) {
        matches.push((g.as_str().to_string(), m.start(), m.end()));
      }
    }
  }
  if matches.is_empty() {
    return (text.to_string(), Vec::new());
  }
  let prelude = text[..matches[0].1].to_string();
  let mut segments: Vec<(String, String)> = Vec::new();
  for (idx, (pid, _start, end)) in matches.iter().enumerate() {
    let seg_end = if idx + 1 < matches.len() { matches[idx + 1].1 } else { text.len() };
    segments.push((pid.clone(), text[*end..seg_end].to_string()));
  }
  (prelude, segments)
}

fn protected_token_spans(line: &str) -> Vec<(usize, usize)> {
  fancy(r"\[\[(?:(?!\[\[|\]\]).)*\]\]")
    .find_iter(line)
    .flatten()
    .map(|m| (m.start(), m.end()))
    .collect()
}

fn in_spans(pos: usize, spans: &[(usize, usize)]) -> bool {
  spans.iter().any(|(s, e)| *s <= pos && pos < *e)
}

fn split_column_row(
  line: &str,
  min_gap_spaces: usize,
  column_pipe: bool,
  split_col: Option<i64>,
) -> Option<(String, String, i64)> {
  let spans = protected_token_spans(line);
  if column_pipe {
    for m in fancy(r"(?<!\\)\|").find_iter(line).flatten() {
      if !in_spans(m.start(), &spans) {
        return Some((
          line[..m.start()].trim().to_string(),
          line[m.end()..].trim().to_string(),
          byte_to_char(line, m.end()) as i64,
        ));
      }
    }
  }
  let gap_re = fancy(&format!(r"(?<=\S)(?:\t| {{{min_gap_spaces},}})(?=\S)"));
  let gaps: Vec<(usize, usize)> = gap_re
    .find_iter(line)
    .flatten()
    .map(|m| (m.start(), m.end()))
    .filter(|(s, _)| !in_spans(*s, &spans))
    .collect();
  if gaps.is_empty() {
    return None;
  }
  let chosen = if gaps.len() == 1 || split_col.is_none() {
    gaps
      .iter()
      .max_by_key(|(s, e)| {
        (
          byte_to_char(line, *e) - byte_to_char(line, *s),
          byte_to_char(line, *e),
        )
      })
      .copied()
      .unwrap()
  } else {
    let sc = split_col.unwrap();
    gaps
      .iter()
      .min_by_key(|(s, e)| {
        let end_c = byte_to_char(line, *e) as i64;
        let len_c = (byte_to_char(line, *e) - byte_to_char(line, *s)) as i64;
        ((end_c - sc).abs(), -len_c)
      })
      .copied()
      .unwrap()
  };
  Some((
    line[..chosen.0].trim().to_string(),
    line[chosen.1..].trim().to_string(),
    byte_to_char(line, chosen.1) as i64,
  ))
}

fn clean_column_lines(lines: Vec<String>, unwrap_latin_hyphens: bool) -> Vec<String> {
  let mut trimmed = lines;
  while !trimmed.is_empty() && trimmed[0].is_empty() {
    trimmed.remove(0);
  }
  while !trimmed.is_empty() && trimmed[trimmed.len() - 1].is_empty() {
    trimmed.pop();
  }
  let mut collapsed: Vec<String> = Vec::new();
  for ln in trimmed {
    if ln.is_empty() && (collapsed.is_empty() || collapsed[collapsed.len() - 1].is_empty()) {
      continue;
    }
    collapsed.push(ln);
  }
  if unwrap_latin_hyphens && !collapsed.is_empty() {
    let joined = collapsed.join("\n");
    let joined = plain_sub(&joined, r"([A-Za-z])- *\n([A-Za-z])", "$1$2");
    collapsed = joined.lines().map(|s| s.to_string()).collect();
  }
  collapsed
}

/// Options for the decolumnize functions (Python keyword args).
#[derive(Debug, Clone)]
pub struct DecolOptions {
  pub split_col: Option<i64>,
  pub min_gap_spaces: usize,
  pub column_pipe: bool,
  pub unwrap_latin_hyphens: bool,
}

impl Default for DecolOptions {
  fn default() -> Self {
    Self { split_col: None, min_gap_spaces: 4, column_pipe: true, unwrap_latin_hyphens: false }
  }
}

/// Reorder a single page's side-by-side two-column OCR text into left
/// column followed by right column.
pub fn decolumnize_two_column_page(text: &str, opts: &DecolOptions) -> String {
  let raw_lines: Vec<String> = text.lines().map(|s| s.to_string()).collect();
  let mut inferred_starts: Vec<i64> = Vec::new();
  for ln in &raw_lines {
    if ln.trim().is_empty() {
      continue;
    }
    if let Some(split) = split_column_row(ln, opts.min_gap_spaces, opts.column_pipe, opts.split_col) {
      if !split.0.is_empty() && !split.1.is_empty() {
        inferred_starts.push(split.2);
      }
    }
  }
  let target_col: Option<i64> = match opts.split_col {
    Some(sc) => Some(sc),
    None => {
      if inferred_starts.is_empty() {
        None
      } else {
        let mut sorted = inferred_starts.clone();
        sorted.sort();
        let n = sorted.len();
        let median = if n % 2 == 1 {
          sorted[n / 2] as f64
        } else {
          (sorted[n / 2 - 1] as f64 + sorted[n / 2] as f64) / 2.0
        };
        Some(median as i64)
      }
    }
  };
  let indent_thresh: Option<usize> = if let Some(sc) = opts.split_col {
    Some((opts.min_gap_spaces as i64).max((sc as f64 * 0.65) as i64) as usize)
  } else if let Some(tc) = target_col {
    if tc >= 15 {
      Some((12i64).max((tc as f64 * 0.65) as i64) as usize)
    } else {
      None
    }
  } else {
    None
  };

  let mut left_col: Vec<String> = Vec::new();
  let mut right_col: Vec<String> = Vec::new();
  for ln in &raw_lines {
    let stripped = ln.trim();
    if stripped.is_empty() {
      left_col.push(String::new());
      right_col.push(String::new());
      continue;
    }
    if let Some((lpart, rpart, _)) =
      split_column_row(ln, opts.min_gap_spaces, opts.column_pipe, target_col)
    {
      if !lpart.is_empty() {
        left_col.push(lpart);
      }
      if !rpart.is_empty() {
        right_col.push(rpart);
      }
      continue;
    }
    let leading = ln.len() - ln.trim_start_matches([' ', '\t']).len();
    // leading is a byte count of ASCII indent, equal to its char count.
    if let Some(thresh) = indent_thresh {
      if leading >= thresh {
        right_col.push(stripped.to_string());
        continue;
      }
    }
    left_col.push(stripped.to_string());
  }

  let left_clean = clean_column_lines(left_col, opts.unwrap_latin_hyphens);
  let right_clean = clean_column_lines(right_col, opts.unwrap_latin_hyphens);
  if !left_clean.is_empty() && !right_clean.is_empty() {
    format!("{}\n\n{}", left_clean.join("\n"), right_clean.join("\n"))
  } else if !left_clean.is_empty() {
    left_clean.join("\n")
  } else {
    right_clean.join("\n")
  }
}

/// Apply [`decolumnize_two_column_page`] independently inside each
/// `[[P...]]` page segment.
pub fn decolumnize_two_column_markdown(text: &str, opts: &DecolOptions) -> String {
  let (prelude, segments) = extract_page_segments(text);
  if segments.is_empty() {
    return decolumnize_two_column_page(text, opts);
  }
  let mut out_parts: Vec<String> = Vec::new();
  if !prelude.trim().is_empty() {
    out_parts.push(decolumnize_two_column_page(&prelude, opts));
  }
  for (pid, body) in &segments {
    let decol = decolumnize_two_column_page(body, opts);
    if !decol.is_empty() {
      let sep = if body.starts_with("\n\n") {
        "\n\n"
      } else if body.starts_with('\n') {
        "\n"
      } else {
        " "
      };
      out_parts.push(format!("[[P{pid}]]{sep}{decol}"));
    } else {
      out_parts.push(format!("[[P{pid}]]"));
    }
  }
  out_parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("\n\n")
}

/// Split blank-line-separated reference/index entries and unwrap
/// wrapped physical lines cleanly.
pub fn segment_reference_entries(text: &str, unwrap_latin_hyphens: bool) -> Vec<String> {
  let split_re = plain(r"\n\s*\n");
  let mut entries: Vec<String> = Vec::new();
  for raw_block in split_re.split(text.trim()) {
    let mut lines: Vec<String> = raw_block
      .lines()
      .map(|l| l.trim().to_string())
      .filter(|l| !l.is_empty())
      .collect();
    if lines.is_empty() {
      continue;
    }
    if unwrap_latin_hyphens {
      let joined = lines.join("\n");
      let joined = plain_sub(&joined, r"([A-Za-z])- *\n([A-Za-z])", "$1$2");
      lines = joined
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    }
    let merged = plain_sub(&lines.join(" "), r"\s+", " ").trim().to_string();
    if !merged.is_empty() {
      entries.push(merged);
    }
  }
  entries
}

struct AlignFeatures {
  tokens: Vec<String>,
  word_set: HashSet<String>,
  trigrams: HashSet<String>,
}

fn normalize_alignment_surface(text: &str) -> String {
  let mut s = editorial_old_pattern_re().replace_all(text, "$1").into_owned();
  s = plain_sub(&s, r"\[\^[^\]\n]+\]:?", " ");
  s = page_marker_re().replace_all(&s, " ").into_owned();
  s = s.replace("[[??]]", " ");
  let decomposed: String = s.nfd().collect();
  let mut out_chars: Vec<char> = Vec::new();
  for ch in decomposed.chars() {
    if let Some(&last) = out_chars.last() {
      if unicode_normalization::char::is_combining_mark(ch) && last.is_ascii_alphabetic() {
        continue;
      }
    }
    out_chars.push(ch);
  }
  let joined: String = out_chars.iter().collect();
  let mut s: String = joined.nfc().collect::<String>().to_lowercase();
  s = s.replace('ँ', "ं").replace('।', " ").replace('॥', " ");
  plain_sub(&s, r"[^\p{L}\p{N}]+", " ").trim().to_string()
}

fn alignment_features(text: &str) -> AlignFeatures {
  let norm = normalize_alignment_surface(text);
  let mut tokens: Vec<String> = norm
    .split_whitespace()
    .filter(|tok| char_len(tok) >= 2)
    .map(|s| s.to_string())
    .collect();
  if tokens.is_empty() && !norm.is_empty() {
    tokens = norm.split_whitespace().map(|s| s.to_string()).collect();
  }
  let mut trigrams: HashSet<String> = HashSet::new();
  for tok in &tokens {
    let chars: Vec<char> = tok.chars().collect();
    if chars.len() < 3 {
      trigrams.insert(tok.clone());
    } else {
      for i in 0..(chars.len() - 2) {
        trigrams.insert(chars[i..i + 3].iter().collect());
      }
    }
  }
  let word_set: HashSet<String> = tokens.iter().cloned().collect();
  AlignFeatures { tokens, word_set, trigrams }
}

fn score_entry_against_page(entry: &AlignFeatures, page: &AlignFeatures) -> f64 {
  if entry.tokens.is_empty() || (page.word_set.is_empty() && page.trigrams.is_empty()) {
    return 0.0;
  }
  let head = &entry.tokens[0];
  let head_score = if page.word_set.contains(head) {
    1.0
  } else if char_len(head) >= 3 {
    let chars: Vec<char> = head.chars().collect();
    let h_tris: HashSet<String> =
      (0..(chars.len() - 2)).map(|i| chars[i..i + 3].iter().collect()).collect();
    if h_tris.is_empty() {
      0.0
    } else {
      (h_tris.intersection(&page.trigrams).count() as f64) / (h_tris.len() as f64)
    }
  } else {
    0.0
  };
  let word_hits = if entry.word_set.is_empty() {
    0.0
  } else {
    (entry.word_set.intersection(&page.word_set).count() as f64) / (entry.word_set.len() as f64)
  };
  let tri_recall = if entry.trigrams.is_empty() {
    0.0
  } else {
    (entry.trigrams.intersection(&page.trigrams).count() as f64) / (entry.trigrams.len() as f64)
  };
  0.45 * head_score + 0.30 * word_hits + 0.25 * tri_recall
}

fn score_entry_pair(a: &AlignFeatures, b: &AlignFeatures) -> f64 {
  if a.tokens.is_empty() || b.tokens.is_empty() {
    return 0.0;
  }
  let (ha, hb) = (&a.tokens[0], &b.tokens[0]);
  let head_score = if ha == hb {
    1.0
  } else {
    let tris_of = |tok: &str| -> HashSet<String> {
      let chars: Vec<char> = tok.chars().collect();
      if chars.len() >= 3 {
        (0..chars.len() - 2).map(|i| chars[i..i + 3].iter().collect()).collect()
      } else {
        HashSet::from([tok.to_string()])
      }
    };
    let ta = tris_of(ha);
    let tb = tris_of(hb);
    (2.0 * (ta.intersection(&tb).count() as f64)) / ((ta.len() + tb.len()) as f64)
  };
  let word_jacc = if a.word_set.is_empty() && b.word_set.is_empty() {
    0.0
  } else {
    let inter = a.word_set.intersection(&b.word_set).count() as f64;
    let union = a.word_set.union(&b.word_set).count() as f64;
    inter / union
  };
  let tri_dice = if a.trigrams.is_empty() && b.trigrams.is_empty() {
    0.0
  } else {
    (2.0 * (a.trigrams.intersection(&b.trigrams).count() as f64))
      / ((a.trigrams.len() + b.trigrams.len()) as f64)
  };
  0.45 * head_score + 0.30 * word_jacc + 0.25 * tri_dice
}

/// One entry->page alignment (Python returned dict).
#[derive(Debug, Clone, PartialEq)]
pub struct Alignment {
  pub entry: String,
  pub page_id: String,
  pub page_index: usize,
  pub score: f64,
  pub low_confidence: bool,
}

/// Options for [`align_entries_to_pages`] (Python keyword args).
#[derive(Debug, Clone)]
pub struct AlignOptions {
  pub step_cost: f64,
  pub skip_penalty: f64,
  pub min_score: f64,
}

impl Default for AlignOptions {
  fn default() -> Self {
    Self { step_cost: 0.01, skip_penalty: 0.08, min_score: 0.35 }
  }
}

/// Monotonically align ordered witness `entries` to `[[P...]]` pages
/// in `ocr_text` via Viterbi DP. Errors when `ocr_text` has no page
/// marker (Python `ValueError`).
pub fn align_entries_to_pages(
  entries: &[String],
  ocr_text: &str,
  opts: &AlignOptions,
) -> Result<Vec<Alignment>> {
  if entries.is_empty() {
    return Ok(Vec::new());
  }
  let (_, segments) = extract_page_segments(ocr_text);
  if segments.is_empty() {
    return Err(MdError::msg(
      "ocr_text must contain at least one [[Pnnn]] page marker".to_string(),
    ));
  }
  let page_ids: Vec<String> = segments.iter().map(|(pid, _)| pid.clone()).collect();
  let page_feats: Vec<AlignFeatures> =
    segments.iter().map(|(_, body)| alignment_features(body)).collect();
  let entry_feats: Vec<AlignFeatures> = entries.iter().map(|e| alignment_features(e)).collect();
  let n_entries = entries.len();
  let n_pages = page_ids.len();

  let scores: Vec<Vec<f64>> = (0..n_entries)
    .map(|i| {
      (0..n_pages)
        .map(|p| score_entry_against_page(&entry_feats[i], &page_feats[p]))
        .collect()
    })
    .collect();

  let mut dp = vec![vec![0.0f64; n_pages]; n_entries];
  let mut back = vec![vec![0usize; n_pages]; n_entries];
  for p in 0..n_pages {
    let extra_skip = if p > 1 { opts.skip_penalty } else { 0.0 };
    dp[0][p] = scores[0][p] - opts.step_cost * (p as f64) - extra_skip;
  }
  for i in 1..n_entries {
    let mut best_skip_val = f64::NEG_INFINITY;
    let mut best_skip_idx = 0usize;
    for q in 0..n_pages {
      let mut best_prev_val = dp[i - 1][q];
      let mut best_prev_idx = q;
      if q >= 1 {
        let next_cand = dp[i - 1][q - 1] - opts.step_cost;
        if next_cand > best_prev_val {
          best_prev_val = next_cand;
          best_prev_idx = q - 1;
        }
      }
      if q >= 2 {
        let skip_enter = dp[i - 1][q - 2] - 2.0 * opts.step_cost - opts.skip_penalty;
        let shifted_skip = best_skip_val - opts.step_cost;
        if skip_enter >= shifted_skip {
          best_skip_val = skip_enter;
          best_skip_idx = q - 2;
        } else {
          best_skip_val = shifted_skip;
        }
        if best_skip_val > best_prev_val {
          best_prev_val = best_skip_val;
          best_prev_idx = best_skip_idx;
        }
      }
      dp[i][q] = best_prev_val + scores[i][q];
      back[i][q] = best_prev_idx;
    }
  }

  let mut last_p = 0usize;
  for p in 1..n_pages {
    if dp[n_entries - 1][p] > dp[n_entries - 1][last_p] {
      last_p = p;
    }
  }
  let mut chosen = vec![0usize; n_entries];
  chosen[n_entries - 1] = last_p;
  for i in (1..n_entries).rev() {
    chosen[i - 1] = back[i][chosen[i]];
  }

  Ok((0..n_entries)
    .map(|i| Alignment {
      entry: entries[i].clone(),
      page_id: page_ids[chosen[i]].clone(),
      page_index: chosen[i],
      score: round4(scores[i][chosen[i]]),
      low_confidence: scores[i][chosen[i]] < opts.min_score,
    })
    .collect())
}

/// Summary of [`insert_page_markers_from_witness`] (Python dict).
#[derive(Debug, Clone, PartialEq)]
pub struct InsertPageMarkersSummary {
  pub alignments: Vec<Alignment>,
  pub assigned_pages: Vec<String>,
  pub skipped_pages: Vec<String>,
  pub low_confidence_entries: Vec<usize>,
}

/// Prepend `[[P...]]` markers to witness `entries` using monotonic
/// page alignment. Returns `(annotated_text, summary)`.
pub fn insert_page_markers_from_witness(
  entries: &[String],
  ocr_text: &str,
  opts: &AlignOptions,
) -> Result<(String, InsertPageMarkersSummary)> {
  let (_, segments) = extract_page_segments(ocr_text);
  let page_ids: Vec<String> = segments.iter().map(|(pid, _)| pid.clone()).collect();
  let alignments = align_entries_to_pages(entries, ocr_text, opts)?;
  if alignments.is_empty() {
    return Ok((
      String::new(),
      InsertPageMarkersSummary {
        alignments: Vec::new(),
        assigned_pages: Vec::new(),
        skipped_pages: page_ids,
        low_confidence_entries: Vec::new(),
      },
    ));
  }
  let mut out_entries: Vec<String> = Vec::new();
  let mut assigned_pages: Vec<String> = Vec::new();
  let mut seen_pages: HashSet<String> = HashSet::new();
  for rec in &alignments {
    let entry = rec.entry.trim();
    if !seen_pages.contains(&rec.page_id) {
      seen_pages.insert(rec.page_id.clone());
      assigned_pages.push(rec.page_id.clone());
      out_entries.push(format!("[[P{}]] {}", rec.page_id, entry));
    } else {
      out_entries.push(entry.to_string());
    }
  }
  let skipped_pages: Vec<String> =
    page_ids.iter().filter(|p| !seen_pages.contains(*p)).cloned().collect();
  let low_confidence_entries: Vec<usize> = alignments
    .iter()
    .enumerate()
    .filter(|(_, r)| r.low_confidence)
    .map(|(i, _)| i)
    .collect();
  Ok((
    out_entries.join("\n\n"),
    InsertPageMarkersSummary { alignments, assigned_pages, skipped_pages, low_confidence_entries },
  ))
}

/// One witness<->OCR pairing (Python returned dict).
#[derive(Debug, Clone, PartialEq)]
pub struct ReorderPair {
  pub witness_index: usize,
  pub witness: String,
  pub ocr_index: usize,
  pub ocr: String,
  pub score: f64,
}

/// Result of [`reorder_page_entries_by_witness`].
#[derive(Debug, Clone, PartialEq)]
pub struct ReorderResult {
  pub pairs: Vec<ReorderPair>,
  pub ordered_ocr_blocks: Vec<String>,
  pub unmatched_ocr: Vec<usize>,
  pub unmatched_witness: Vec<usize>,
}

/// Reorder column-scrambled `ocr_blocks` to match the true order of
/// `witness_entries` (greedy best-score matching above `min_score`).
pub fn reorder_page_entries_by_witness(
  ocr_blocks: &[String],
  witness_entries: &[String],
  min_score: f64,
) -> ReorderResult {
  let o_feats: Vec<AlignFeatures> = ocr_blocks.iter().map(|b| alignment_features(b)).collect();
  let w_feats: Vec<AlignFeatures> =
    witness_entries.iter().map(|w| alignment_features(w)).collect();

  let mut candidates: Vec<(f64, usize, usize)> = Vec::new();
  for wi in 0..witness_entries.len() {
    for oi in 0..ocr_blocks.len() {
      candidates.push((score_entry_pair(&o_feats[oi], &w_feats[wi]), wi, oi));
    }
  }
  candidates.sort_by(|a, b| {
    b.0.partial_cmp(&a.0)
      .unwrap_or(std::cmp::Ordering::Equal)
      .then(a.1.cmp(&b.1))
      .then(a.2.cmp(&b.2))
  });

  let mut matched_o: HashSet<usize> = HashSet::new();
  let mut matched_w: HashMap<usize, (usize, f64)> = HashMap::new();
  for (score, wi, oi) in candidates {
    if score < min_score {
      break;
    }
    if matched_w.contains_key(&wi) || matched_o.contains(&oi) {
      continue;
    }
    matched_w.insert(wi, (oi, score));
    matched_o.insert(oi);
  }

  let mut pairs: Vec<ReorderPair> = Vec::new();
  let mut ordered_ocr_blocks: Vec<String> = Vec::new();
  let mut unmatched_witness: Vec<usize> = Vec::new();
  for wi in 0..witness_entries.len() {
    match matched_w.get(&wi) {
      Some(&(oi, score)) => {
        pairs.push(ReorderPair {
          witness_index: wi,
          witness: witness_entries[wi].clone(),
          ocr_index: oi,
          ocr: ocr_blocks[oi].clone(),
          score: round4(score),
        });
        ordered_ocr_blocks.push(ocr_blocks[oi].clone());
      }
      None => unmatched_witness.push(wi),
    }
  }
  let unmatched_ocr: Vec<usize> = (0..ocr_blocks.len()).filter(|i| !matched_o.contains(i)).collect();
  ReorderResult { pairs, ordered_ocr_blocks, unmatched_ocr, unmatched_witness }
}

// ---------------------------------------------------------------------------
// Two-column page image splitting (PIL port; `image` crate, png/jpeg).
// ---------------------------------------------------------------------------

use image::{DynamicImage, GenericImageView};

/// Options for the two-column split functions (Python keyword args).
#[derive(Debug, Clone)]
pub struct SplitColumnOptions {
  pub gutter: Option<f64>,
  pub overlap: f64,
  pub margin_x: f64,
  pub y_crop: (f64, f64),
  pub suffix_format: String,
}

impl Default for SplitColumnOptions {
  fn default() -> Self {
    Self {
      gutter: None,
      overlap: 0.02,
      margin_x: 0.02,
      y_crop: (0.0, 1.0),
      suffix_format: "_c{col}.png".to_string(),
    }
  }
}

/// Estimate the bright whitespace column gutter fraction of a
/// two-column page image.
pub fn find_column_split_fraction(image: &DynamicImage) -> f64 {
  find_column_split_fraction_ranges(image, (0.42, 0.58), (0.12, 0.90))
}

fn find_column_split_fraction_ranges(
  image: &DynamicImage,
  search_range: (f64, f64),
  y_range: (f64, f64),
) -> f64 {
  let (w, h) = (image.width() as i64, image.height() as i64);
  if w <= 2 || h <= 2 {
    return 0.5;
  }
  let x0 = ((w as f64 * search_range.0) as i64).clamp(0, w - 1);
  let x1 = ((w as f64 * search_range.1) as i64).clamp(0, w).max(x0 + 1);
  let y0 = ((h as f64 * y_range.0) as i64).clamp(0, h - 1);
  let y1 = ((h as f64 * y_range.1) as i64).clamp(0, h).max(y0 + 1);
  let strip = DynamicImage::ImageRgba8(
    image
      .view(x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32)
      .to_image(),
  );
  let gray = strip.grayscale().to_luma8();
  // Pillow BOX-resizes the strip to height 1 (per-column vertical
  // average); compute that directly.
  let cols: Vec<i64> = (0..gray.width())
    .map(|x| {
      let sum: u64 = (0..gray.height()).map(|y| gray.get_pixel(x, y)[0] as u64).sum();
      let count = gray.height().max(1) as u64;
      ((sum as f64) / (count as f64)).round() as i64
    })
    .collect();
  if cols.is_empty() {
    return 0.5;
  }
  let (mn, mx) = (*cols.iter().min().unwrap(), *cols.iter().max().unwrap());
  if mx == mn {
    return 0.5;
  }
  let win: usize = (cols.len() / 16).max(3);
  let half: usize = win / 2;
  let mut best_idx = 0usize;
  let mut best_avg = f64::NEG_INFINITY;
  for i in 0..cols.len() {
    let lo = i.saturating_sub(half);
    let hi = (i + half + 1).min(cols.len());
    let sum: i64 = cols[lo..hi].iter().sum();
    let avg = (sum as f64) / ((hi - lo).max(1) as f64);
    if avg > best_avg {
      best_avg = avg;
      best_idx = i;
    }
  }
  (x0 as f64 + best_idx as f64 + 0.5) / (w as f64)
}

/// [`find_column_split_fraction`] for an image file.
pub fn find_column_split_fraction_in_file(path: &Path) -> Result<f64> {
  let image = open_image(path)?;
  Ok(find_column_split_fraction(&image))
}

fn open_image(path: &Path) -> Result<DynamicImage> {
  image::open(path).map_err(|e| MdError::msg(e.to_string()))
}

fn split_core(image: &DynamicImage, opts: &SplitColumnOptions) -> (DynamicImage, DynamicImage) {
  let (w, h) = (image.width() as i64, image.height() as i64);
  let split = opts.gutter.unwrap_or_else(|| find_column_split_fraction(image));
  let y0 = ((h as f64 * opts.y_crop.0) as i64).clamp(0, (h - 1).max(0));
  let y1 = ((h as f64 * opts.y_crop.1) as i64).clamp(0, h).max(y0 + 1).min(h.max(y0 + 1));
  let wf = w as f64;
  let left_x0 = ((wf * opts.margin_x) as i64).max(0);
  let left_x1 = (wf * (split + opts.overlap).min(1.0)) as i64;
  let left_x1 = left_x1.min(w).max(left_x0 + 1).min(w.max(left_x0 + 1));
  let right_x0 = (wf * (split - opts.overlap).max(0.0)) as i64;
  let right_x0 = right_x0.max(0).min(w.max(0));
  let right_x1 = ((wf * (1.0 - opts.margin_x)) as i64).clamp(1, w.max(1));
  let crop = |x0: i64, x1: i64| -> DynamicImage {
    DynamicImage::ImageRgba8(
      image
        .view(
          x0.max(0) as u32,
          y0.max(0) as u32,
          (x1 - x0).max(1) as u32,
          (y1 - y0).max(1) as u32,
        )
        .to_image(),
    )
  };
  (crop(left_x0, left_x1), crop(right_x0, right_x1))
}

/// Crop a two-column page scan (in-memory image) into left/right
/// overlapping strips around the detected (or given) gutter.
pub fn split_two_column_image_in_memory(
  image: &DynamicImage,
  opts: &SplitColumnOptions,
) -> (DynamicImage, DynamicImage) {
  split_core(image, opts)
}

/// Crop a two-column page scan file into left/right `(DynamicImage,
/// DynamicImage)` strips.
pub fn split_two_column_image(
  image_path: &Path,
  opts: &SplitColumnOptions,
) -> Result<(DynamicImage, DynamicImage)> {
  let image = open_image(image_path)?;
  Ok(split_core(&image, opts))
}

/// Like [`split_two_column_image`] but writes `{stem}_c1.png` /
/// `{stem}_c2.png` (per `opts.suffix_format`) into `output_dir` and
/// returns the two paths.
pub fn split_two_column_image_to_dir(
  image_path: &Path,
  output_dir: &Path,
  opts: &SplitColumnOptions,
) -> Result<(PathBuf, PathBuf)> {
  let (left_img, right_img) = split_two_column_image(image_path, opts)?;
  std::fs::create_dir_all(output_dir)?;
  let stem = image_path
    .file_stem()
    .map(|s| s.to_string_lossy().into_owned())
    .unwrap_or_else(|| "page".to_string());
  let mk = |col: u32| -> PathBuf {
    output_dir.join(format!(
      "{}{}",
      stem,
      opts.suffix_format.replace("{col}", &col.to_string())
    ))
  };
  let left_path = mk(1);
  let right_path = mk(2);
  left_img.save(&left_path).map_err(|e| MdError::msg(e.to_string()))?;
  right_img.save(&right_path).map_err(|e| MdError::msg(e.to_string()))?;
  Ok((left_path, right_path))
}

pub const DEFAULT_IMAGE_EXTENSIONS: &[&str] =
  &[".png", ".jpg", ".jpeg", ".tif", ".tiff", ".webp"];

fn normalized_extensions(extensions: &[&str]) -> Vec<String> {
  extensions
    .iter()
    .map(|e| {
      let lower = e.to_lowercase();
      if lower.starts_with('.') {
        lower
      } else {
        format!(".{lower}")
      }
    })
    .collect()
}

/// Split a directory of two-column page images into ordered
/// `(left, right)` crops under `output_dir`.
pub fn split_two_column_images_from_dir(
  src_dir: &Path,
  output_dir: &Path,
  extensions: &[&str],
  opts: &SplitColumnOptions,
) -> Result<Vec<(PathBuf, PathBuf)>> {
  if !src_dir.is_dir() {
    return Err(MdError::msg(src_dir.display().to_string()));
  }
  let ext_set = normalized_extensions(extensions);
  let mut paths: Vec<PathBuf> = Vec::new();
  if let Ok(entries) = std::fs::read_dir(src_dir) {
    for entry in entries.flatten() {
      let p = entry.path();
      if !p.is_file() {
        continue;
      }
      let suffix = p
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
        .unwrap_or_default();
      if ext_set.contains(&suffix) {
        paths.push(p);
      }
    }
  }
  paths.sort();
  split_two_column_images_from_list(&paths, output_dir, opts)
}

/// Split a sequence of two-column page images into ordered
/// `(left, right)` crops under `output_dir` (input order preserved).
pub fn split_two_column_images_from_list(
  paths: &[PathBuf],
  output_dir: &Path,
  opts: &SplitColumnOptions,
) -> Result<Vec<(PathBuf, PathBuf)>> {
  let mut out = Vec::new();
  for p in paths {
    out.push(split_two_column_image_to_dir(p, output_dir, opts)?);
  }
  Ok(out)
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::fs;

  fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mdc_ocr_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
  }

  fn strs(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
  }

  #[test]
  fn fix_iast_for_pdfs_cases() {
    assert_eq!(fix_iast_for_pdfs("an . k test"), "aṇk test");
    assert_eq!(fix_iast_for_pdfs(" N . A test"), " ṆA test");
    assert_eq!(fix_iast_for_pdfs("c . a C . a d . a D . A"), "c̣a C̣a ḍa ḌA");
    assert_eq!(fix_iast_for_pdfs("t . a T . A s . a S . A l . a L . A"), "ṭa ṬA ṣa ṢA ḷa ḶA");
    assert_eq!(fix_iast_for_pdfs("r . a R . A h . a h .| H . A"), "r̥a R̥A ḥa ḥ| ḤA");
    assert_eq!(fix_iast_for_pdfs("m . a ˙m M . A K.k K. a"), "ṁaṁ ṀA Ḳk K. a");
    assert_eq!(fix_iast_for_pdfs("¯ a ¯ i ¯ı ¯ u ¯r̥ ¯l̥ ¯ A ¯ I ¯ U"), "ā ī ī ū r̥̄ l̥̄ Ā Ī Ū");
    assert_eq!(fix_iast_for_pdfs("¯ e ¯ o l¯ n¯ N¯ r¯ R¯"), "ē ō ḻ ṉ Ṉ ṟ ṟ");
    assert_eq!(fix_iast_for_pdfs("¨a ¨A ¨u ¨U ˜n ˜N"), "ä Ä ü Ü ñ Ñ");
    assert_eq!(fix_iast_for_pdfs(" ˙nk"), "ṇk");
  }

  #[test]
  fn shuunya_google_dev_and_dandas() {
    assert_eq!(fix_shuunya_ansvaaras("ऒ०दॊ०दर"), "ऒन्दॊन्दर");
    assert_eq!(fix_shuunya_ansvaaras("क०ख"), "कङ्ख");
    assert_eq!(
      fix_google_ocr_devanaagarii("abc\n-=\n१२३\nकः: test\nword-\nnext line", "\n\n"),
      "abc\n\n\n[[१२३]]\n\nकःः test\n\nword-\n\nnext line"
    );
    assert_eq!(fix_google_ocr_devanaagarii("a b\nc d", "  \n"), "a b  \nc d");
    assert_eq!(fix_mid_shloka_empty_lines("a।\n\n\nb"), "a।  \nb");
    assert_eq!(
      fix_dandas("a ll  \n b l \n c || d | e |||\n| table | row |"),
      "a ॥  \n b । \n c ॥ d । e ॥।\n| table | row |"
    );
    assert_eq!(
      fix_tables("| a।b |\n|-ः|\ntext।\n।x।"),
      "| a|b |\n|-:|\ntext।\n|x|"
    );
  }

  #[test]
  fn misc_typos_cases() {
    assert_eq!(misc_manipravaala_typos("कः: कs ऒ०"), "कःः कऽ ऒ॰");
    assert_eq!(misc_sanskrit_typos("कः: text", false), "कःः text");
    assert_eq!(misc_sanskrit_typos("धर्मः: test", false), "धर्मःः test");
    assert_eq!(misc_sanskrit_typos("कळढ़", true), "कलढ");
    assert_eq!(fix_line_end_dashes("कं- ख"), "कंख");
    assert_eq!(fix_avagraha_quotations("a ऽ bऽ c"), "a \" b\" c");
  }

  #[test]
  fn hyphenation_and_gemini_cases() {
    assert_eq!(fix_hyphenation("राम-इति धर्म-अर्थः"), "रामेति धर्मार्थः");
    assert_eq!(fix_hyphenation("देवा-ऋषयः"), "देवर्षयः");
    assert_eq!(fix_hyphenation("हरे-अत्र"), "हरेZत्र");
    assert_eq!(fix_hyphenation("कवि-उदयः गुरु-आगमः"), "कव्युदयः गुर्वागमः");
    assert_eq!(
      fix_hyphenation("क-अत्र कि-अत्र कु-अत्र के-अत्र को-अत्र कौ-अत्र कृ-अत्र कॢ-अत्र"),
      "कात्र क्यत्र क्वत्र केZत्र कोZत्र कावत्र क्रत्र क्लत्र"
    );
    assert_eq!(fix_gemini_flash_errors("x-न्त इति इत्य् अतैव maय"), "x-अन्त इत्य् अत एव माय");
    assert_eq!(fix_gemini_flash_errors("त् चेत् स् शस्त्रं"), "च् चेत् श् शस्त्रं");
    assert_eq!(fix_gemini_flash_errors("a्-इ-b"), "aिब");
  }

  #[test]
  fn google_iast_iso_and_misc_small() {
    assert_eq!(replace_casewise("ŠÇšç", "Š|Ç", "Ś"), "ŚŚśś");
    assert_eq!(
      fix_google_ocr_iast_iso("ş ņ Ŝ Ç Ş ș ț ḑ ä ü õ Ï ī ě ńk ńc a- b"),
      "ṣ ṇ Ŝ Ś Ṣ ṣ ṭ ḍ ā ū ō Ī ī ē ṅk ñc ab"
    );
    assert_eq!(fix_google_ocr_iast_iso("Şay ņa"), "Ṣay ṇa");
    assert_eq!(strip_word_continuation_dashes("a- b c -d"), "ab c -d");
    assert_eq!(fix_foxit("क ᐀्"), "र्क");
    assert_eq!(fix_foxit("a ᐀्b"), "र्ab");
    assert_eq!(fix_poppler_ocular(" क �क"), " क कि");
    assert_eq!(fix_poppler_ocular("क� "), "र्क ");
    assert_eq!(fix_poppler_ocular("abc क्त� def"), "abc र्क्त def");
    assert_eq!(fix_dangling_maatraas("** ाword *  :x"), "ा**word *  :x");
    assert_eq!(fix_pandoc_md("x\u{a0}y"), "x y");
    assert_eq!(fix_pandoc_md("a\\*b \\_x\n   indented **** end"), "a_b _x\nindented  end");
  }

  #[test]
  fn fix_typos_rules_and_tsv() {
    let rules = vec![("mṛti".to_string(), "mrti".to_string())];
    assert_eq!(fix_typos_with_rules("mrti test", &rules), "mṛti test");
    let dir = temp_dir("typos");
    let tsv = dir.join("manual.tsv");
    fs::write(&tsv, "correct\ttypo\nmṛti\tmrti\n").unwrap();
    assert_eq!(fix_typos_with_tsv("mrti test", &tsv).unwrap(), "mṛti test");
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn validate_clean_and_flags() {
    let doc = "[[P10]] Intro text with [[Prefect*|Perfect]] flag and note.[^10_1]\n\n[^10_1]: Note citing MBh XII. 142. 364.\\*\n\n[[P11]] Second *italic* paragraph with [[??]] doubt.";
    let report = validate_proofread_markdown(
      doc,
      &ValidateOptions { expected_pages: Some(strs(&["10", "11"])), ..Default::default() },
    );
    assert!(report.ok, "{report:?}");
    assert!(report.missing_pages.is_empty());
    assert!(report.duplicate_pages.is_empty());
    assert!(report.out_of_order_pages.is_empty());
    assert_eq!(report.fn_refs, 1);
    assert_eq!(report.fn_defs, 1);
    assert_eq!(report.flags, strs(&["[[Prefect*|Perfect]]", "[[??]]"]));
  }

  #[test]
  fn validate_ignores_old_asterisk_but_flags_new() {
    let doc = "[[P10]] [[*ocr garbage|clean text]] and [[Foo*]|Bar]] with[^*] stay valid.\n\n[^*]: Asterisk footnote text.\n\n***\n\n[[P11]] [[*ocr|*unbalanced]] still flags NEW.\n\n[[P12]] [[foo|*italic*]] stays valid.\n\n[[P13]] Named asterisk footnotes[^*a] and[^*c] stay valid.\n\n[^*a]: First named asterisk footnote.\n\n[^*c]: Second named asterisk footnote.";
    let report = validate_proofread_markdown(
      doc,
      &ValidateOptions {
        expected_pages: Some(strs(&["10", "11", "12", "13"])),
        ..Default::default()
      },
    );
    assert!(!report.ok);
    assert_eq!(report.odd_asterisk_paragraphs, vec![4]);
  }

  #[test]
  fn validate_detects_all_issue_types() {
    let bad = "[[P12]] Text[[P12]]: with ([[P13]] and says[^12_1]: and [[CONT_HYPH]] <br> and *unclosed\n\n[[P11]] Out of order and orphan[^12_2].\n\n[^12_1]: 1. Duplicated prefix\n\n[^12_9]: Never referenced\n\n<details><summary>मूलम्</summary>\ntext\n</details>";
    let report = validate_proofread_markdown(
      bad,
      &ValidateOptions {
        expected_pages: Some(strs(&["10", "11", "12", "13"])),
        ignore_html_tags: strs(&["details", "summary"]),
        ..Default::default()
      },
    );
    assert!(!report.ok);
    assert_eq!(report.missing_pages, strs(&["10"]));
    assert_eq!(report.duplicate_pages, strs(&["12"]));
    assert_eq!(report.out_of_order_pages, vec![PageOrderIssue::Number(11)]);
    assert_eq!(report.unspaced_page_markers, strs(&["Text[[P12]]:", "([[P13]]"]));
    assert_eq!(report.leftover_tags, strs(&["[[CONT_HYPH]]"]));
    assert_eq!(report.missing_defs, strs(&["12_2"]));
    assert_eq!(report.orphan_defs, strs(&["12_1", "12_9"]));
    assert_eq!(report.duplicate_fn_prefixes, strs(&["1"]));
    assert_eq!(report.html_tags, strs(&["<br>"]));
    assert_eq!(report.odd_asterisk_paragraphs, vec![1]);
  }

  #[test]
  fn validate_headings_opt_in() {
    let bad = "## Jump\n\n[[P10]] First paragraph.\n\n#### Skipped H3\n\nValid paragraph.\n";
    let default_report = validate_proofread_markdown(
      bad,
      &ValidateOptions { expected_pages: Some(strs(&["10"])), ..Default::default() },
    );
    assert!(default_report.ok);
    assert!(default_report.heading_issues.is_none());

    let strict = validate_proofread_markdown(
      bad,
      &ValidateOptions {
        expected_pages: Some(strs(&["10"])),
        check_headings: true,
        ..Default::default()
      },
    );
    assert!(!strict.ok);
    assert!(strict
      .heading_issues
      .as_ref()
      .unwrap()
      .iter()
      .any(|i| i.contains("LEVEL_JUMP")));

    let clean = validate_proofread_markdown(
      "## Top Section\n\n[[P10]] First paragraph.\n\n### Subsection\n\nValid paragraph.\n",
      &ValidateOptions {
        expected_pages: Some(strs(&["10"])),
        check_headings: true,
        ..Default::default()
      },
    );
    assert!(clean.ok);
    assert_eq!(clean.heading_issues, Some(Vec::new()));
  }

  #[test]
  fn validate_roman_and_brackets() {
    let roman_doc = "[[Pi]] Preface start.\n\n[[Piv]] Continued preface with [[|inserted]] and [[noise|]] and [[??]].";
    let roman = validate_proofread_markdown(
      roman_doc,
      &ValidateOptions {
        expected_pages: Some(strs(&["i", "iv"])),
        ..Default::default()
      },
    );
    assert!(roman.ok, "{roman:?}");
    assert_eq!(roman.found_pages, strs(&["i", "iv"]));
    assert_eq!(roman.illegible_spans, strs(&["[[??]]"]));

    let bad_roman =
      validate_proofread_markdown("[[Piv]] Page four.\n\n[[Piii]] Out of order.", &Default::default());
    assert!(!bad_roman.ok);
    assert_eq!(bad_roman.out_of_order_pages, vec![PageOrderIssue::Text("iii".to_string())]);

    let bad_doc = "[[P10]]Text with [[same|same]] and [[|]] and [[a|b[^10_1]]] and [[outer [[inner|y]]|z]] and [[unclosed.\n\n[^10_1]: First def.\n\n[^10_1]: Duplicate def.";
    let bad = validate_proofread_markdown(bad_doc, &Default::default());
    assert!(!bad.ok);
    assert_eq!(bad.unspaced_page_markers, strs(&["[[P10]]Text"]));
    assert_eq!(bad.duplicate_defs, strs(&["10_1"]));
    assert_eq!(bad.self_identical_corrections, strs(&["[[same|same]]"]));
    assert_eq!(bad.both_empty_corrections, strs(&["[[|]]"]));
    assert_eq!(
      bad.nested_marker_corrections,
      strs(&["[[a|b[^10_1]]]", "[[outer [[inner|y]]|z]]"])
    );
    assert_eq!(bad.unclosed_brackets.len(), 1);

    let ignored = validate_proofread_markdown(
      "[[P10]]Text.",
      &ValidateOptions { ignore_unspaced_page_markers: true, ..Default::default() },
    );
    assert!(ignored.ok);
    assert_eq!(ignored.unspaced_page_markers, strs(&["[[P10]]Text."]));
  }

  #[test]
  fn validate_large_text_unspaced_scan_is_linear() {
    // Regression: the old `\S*(marker)\S*` fancy-regex search stalled on
    // texts larger than ~420 KB. A large marker-free text and a large text
    // with properly spaced markers must both validate promptly.
    let chunk = "यह धर्मस्य लक्षणं वाक्यम् अस्ति। ".repeat(20);
    let no_markers = chunk.repeat(400); // ~272K chars / ~800 KB, no [[P..]] markers
    let report = validate_proofread_markdown(&no_markers, &Default::default());
    assert_eq!(report.unspaced_page_markers, Vec::<String>::new());
    assert_eq!(report.found_pages, Vec::<String>::new());

    let spaced = chunk.repeat(400) + "[[P1]] अन्ते।";
    let report = validate_proofread_markdown(&spaced, &Default::default());
    assert_eq!(report.found_pages, strs(&["1"]));
    assert_eq!(report.unspaced_page_markers, Vec::<String>::new());

    let unspaced = chunk.repeat(400) + "शब्दम्[[P1]]तुरन्तम्";
    let report = validate_proofread_markdown(&unspaced, &Default::default());
    assert_eq!(report.unspaced_page_markers, strs(&["शब्दम्[[P1]]तुरन्तम्"]));
  }

  #[test]
  fn validate_strict_markers_and_unbracketed_pipes() {
    let doc = "[[P10]] Vessel [[madant],|madantī,]] with [[foo [1]|foo 1]] and [[a|b|c]].\n\n[[P11]] Clean [[|inserted]] edit vs [[noise|]] and [[blank| ]] deletions.\n\nO | Fire and Patnivat|\n| stray border line\n\n| Col A | Col B |\n| --- | --- |\n| ok [[x|y]] | ok [[|z]] |\n\nEscaped \\| pipe, inline `a | b` and ``c | d``, and <img alt=\"x|y\"> stay clean.\n\n```text\nraw | code | pipe\n```";
    let opts = ValidateOptions {
      expected_pages: Some(strs(&["10", "11"])),
      ignore_html_tags: strs(&["img"]),
      ..Default::default()
    };
    let rep = validate_proofread_markdown(doc, &opts);
    assert!(rep.ok, "{rep:?}");
    assert_eq!(rep.inner_bracket_corrections, strs(&["[[madant],|madantī,]]", "[[foo [1]|foo 1]]"]));
    assert_eq!(rep.multi_pipe_corrections, strs(&["[[a|b|c]]"]));
    assert_eq!(rep.empty_right_corrections, strs(&["[[noise|]]", "[[blank| ]]"]));
    assert_eq!(rep.unbracketed_pipes, strs(&["L5: O | Fire and Patnivat|", "L6: | stray border line"]));

    let strict = validate_proofread_markdown(
      doc,
      &ValidateOptions { strict_markers: true, ..opts.clone() },
    );
    assert!(!strict.ok);

    let clean_strict = validate_proofread_markdown(
      "[[P10]] Clean [[madant!|madantī]] and [[|added]].\n\n| A | B |\n|---|---|\n| 1 | 2 |\n",
      &ValidateOptions {
        expected_pages: Some(strs(&["10"])),
        strict_markers: true,
        ..Default::default()
      },
    );
    assert!(clean_strict.ok, "{clean_strict:?}");
  }

  #[test]
  fn validate_ignores_tag_and_code_asterisks() {
    let doc = "[[P10]] Text mentioning `foo*bar` and <div class=\"js_include\" detailsPattern=\"^विश्वास-प्रस्तुतिः.*\" url=\"/x\">\n</div>";
    let rep = validate_proofread_markdown(
      doc,
      &ValidateOptions {
        expected_pages: Some(strs(&["10"])),
        ignore_html_tags: strs(&["div"]),
        ..Default::default()
      },
    );
    assert!(rep.ok, "{rep:?}");
    assert!(rep.odd_asterisk_paragraphs.is_empty());
  }

  fn proofreaders_of(path: &Path) -> Vec<String> {
    let raw = fs::read_to_string(path).unwrap();
    let split = split_raw_md(&raw);
    proofreaders_from_fm(&split.fm_prefix, split.fm_kind)
  }

  #[test]
  fn llm_state_lifecycle() {
    let dir = temp_dir("llmstate");
    let toml_path = dir.join("chapter.md");
    fs::write(
      &toml_path,
      "+++\ntitle = \"Chapter 18\"\nproofreader = \"Existing Model\"\n+++\n[[P641]] Body text.\n",
    )
    .unwrap();

    set_llm_proofreading_state(&toml_path, "- Status: in progress (`[[P641]]` done)", false).unwrap();
    let text = fs::read_to_string(&toml_path).unwrap();
    assert!(text.contains(LLM_PROOFREADING_STATE_SUMMARY), "{text}");
    assert_eq!(
      get_llm_proofreading_state(&toml_path).unwrap().as_deref(),
      Some("- Status: in progress (`[[P641]]` done)")
    );

    let split = split_raw_md(&text);
    let report = validate_proofread_markdown(
      &split.body,
      &ValidateOptions { expected_pages: Some(strs(&["641"])), ..Default::default() },
    );
    assert!(report.ok, "{report:?}");
    assert!(report.has_llm_proofreading_state);
    assert!(report.duplicate_pages.is_empty());

    set_llm_proofreading_state(&toml_path, "- Status: p. 650 next", false).unwrap();
    assert_eq!(
      get_llm_proofreading_state(&toml_path).unwrap().as_deref(),
      Some("- Status: p. 650 next")
    );
    assert_eq!(
      fs::read_to_string(&toml_path).unwrap().matches(LLM_PROOFREADING_STATE_SUMMARY).count(),
      1
    );

    complete_llm_proofreading(&toml_path, "Gemini 4 Hydrogen", false).unwrap();
    complete_llm_proofreading(&toml_path, "Gemini 4 Hydrogen", false).unwrap();
    assert_eq!(get_llm_proofreading_state(&toml_path).unwrap(), None);
    assert_eq!(proofreaders_of(&toml_path), strs(&["Existing Model", "Gemini 4 Hydrogen"]));
    let split = split_raw_md(&fs::read_to_string(&toml_path).unwrap());
    assert_eq!(split.body.trim(), "[[P641]] Body text.");
    assert!(!remove_llm_proofreading_state(&toml_path, false).unwrap());

    let yaml_path = dir.join("yaml_doc.md");
    fs::write(&yaml_path, "---\ntitle: Yaml Doc\n---\n[[Pi]] Frontmatter.").unwrap();
    set_llm_proofreading_state(&yaml_path, "- Step 1", false).unwrap();
    complete_llm_proofreading(&yaml_path, "Claude Sonnet 4", false).unwrap();
    assert_eq!(proofreaders_of(&yaml_path), strs(&["Claude Sonnet 4"]));

    // Passing Markdown text instead of a file path must fail without creating directories.
    let bogus_toml_content = dir.join("+++\ntitle = \"Test\"\n+++\n> Source: a/b/c.pdf\n");
    assert!(set_llm_proofreading_state(&bogus_toml_content, "- Step 1", false).is_err());
    assert!(get_llm_proofreading_state(&bogus_toml_content).is_err());
    assert!(complete_llm_proofreading(&bogus_toml_content, "Gemini", false).is_err());
    let bogus_details = dir.join("<details><summary>LLM proofreading state</summary>\n\n- a/b\n</details>");
    assert!(set_llm_proofreading_state(&bogus_details, "- Step 1", false).is_err());
    assert!(!dir.join("+++\ntitle = \"Test\"\n+++\n> Source: a").exists());
    assert!(!dir.join("<details><summary>LLM proofreading state<").exists());
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn audit_proofread_dir_skips_local_and_tracks_state() {
    let dir = temp_dir("auditdir");
    fs::write(dir.join("_index.md"), "+++\ntitle = \"Vol\"\n+++\n").unwrap();
    fs::create_dir_all(dir.join("local")).unwrap();
    fs::write(dir.join("local").join("notes.md"), "<bad>").unwrap();
    fs::write(
      dir.join("01_clean.md"),
      "+++\ntitle = \"01\"\nproofreader = [\"Model A\"]\n+++\n<details><summary>LLM proofreading state</summary>\n\n- Resume at [[P2]]\n\n</details>\n\n[[P1]] Clean.",
    )
    .unwrap();
    fs::write(
      dir.join("02_bad.md"),
      "+++\ntitle = \"02\"\n+++\n[[P2]] Unclosed [[oops",
    )
    .unwrap();

    let audit = audit_proofread_dir(&dir, &AuditProofreadOptions::default()).unwrap();
    let keys: Vec<&String> = audit.keys().collect();
    assert_eq!(keys, vec!["01_clean.md", "02_bad.md"]);
    assert!(audit["01_clean.md"].ok);
    assert!(audit["01_clean.md"].has_llm_proofreading_state);
    assert_eq!(audit["01_clean.md"].proofreaders, strs(&["Model A"]));
    assert!(!audit["02_bad.md"].ok);
    assert_eq!(audit["02_bad.md"].unclosed_brackets.len(), 1);

    let with_index = audit_proofread_dir(
      &dir,
      &AuditProofreadOptions { include_index_files: true, ..Default::default() },
    )
    .unwrap();
    assert!(with_index.contains_key("_index.md"));
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn audit_cross_file_pages_cases() {
    let dir = temp_dir("crossfile");
    fs::write(dir.join("_index.md"), "+++\ntitle = \"Book\"\n+++\n").unwrap();
    fs::write(dir.join("01.md"), "+++\ntitle = \"Ch1\"\n+++\n\n[[P1]] A\n\n[[P2]] B\n").unwrap();
    fs::write(dir.join("02.md"), "+++\ntitle = \"Ch2\"\n+++\n\n[[P3]] C\n\n[[P4]] D\n").unwrap();
    let clean = audit_cross_file_pages(&dir, &AuditCrossFileOptions::default()).unwrap();
    assert!(clean.ok, "{clean:?}");
    assert_eq!(clean.total_pages, 4);
    assert!(clean.missing_pages.is_empty());
    assert!(clean.duplicate_pages.is_empty());
    assert!(clean.out_of_order_files.is_empty());

    fs::write(dir.join("01.md"), "+++\ntitle = \"Ch1\"\n+++\n\n[[P1]] A\n").unwrap();
    fs::write(dir.join("03.md"), "+++\ntitle = \"Ch3\"\n+++\n\n[[P3]] Dup\n").unwrap();
    let broken = audit_cross_file_pages(&dir, &AuditCrossFileOptions::default()).unwrap();
    assert!(!broken.ok);
    assert_eq!(broken.missing_pages, vec![2]);
    assert_eq!(
      broken.duplicate_pages.get(&3).cloned(),
      Some(strs(&["02.md", "03.md"]))
    );
    assert_eq!(broken.out_of_order_files, strs(&["03.md"]));
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn hygiene_scan_and_dir() {
    let dir = temp_dir("hygiene");
    let clean_md = dir.join("clean.md");
    let exact_title = "श्रीवेङ्कटेशभट्टविरचितबौधायनीयप्रयोगरत्नमाला";
    let clean_text = format!(
      "+++\ntitle = \"{exact_title}\"\n+++\n\n<details><summary>मूलम्</summary>\n{}\nಕನ್ನಡ\n</details>\n\n<div class=\"js_include\" url=\"/x\">\n{}\n</div>\n\nधर्मार्थ-कामाः सफलाः।\n",
      "क".repeat(42),
      "ख".repeat(42)
    );
    fs::write(&clean_md, &clean_text).unwrap();
    assert!(scan_sanskrit_markdown_hygiene(&clean_text, &HygieneOptions::default()).ok);

    let dirty_md = dir.join("dirty.md");
    fs::write(
      &dirty_md,
      format!(
        "+++\ntitle = \"Dirty\"\n+++\n\nLine five clean.\nLine six has ಕನ್ನಡ bleed.\nLine seven has [[??]] doubt and {}.\n",
        "अ".repeat(40)
      ),
    )
    .unwrap();

    let dir_rep = audit_sanskrit_markdown_hygiene_dir(&dir, &HygieneDirOptions::default()).unwrap();
    assert!(dir_rep["clean.md"].ok, "{:?}", dir_rep["clean.md"]);
    let d_bad = &dir_rep["dirty.md"];
    assert!(!d_bad.ok);
    assert_eq!(d_bad.non_dev_indic[0].line, 6);
    assert_eq!(d_bad.uncertain_markers[0].line, 7);
    assert_eq!(d_bad.long_tokens[0].line, 7);
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn decolumnize_cases() {
    let single = "सरोजकलिका [[a|b]] by भास्वत् | सिद्धान्तबिन्दु [[c|d]]\nधर्म and पूर्व-पश्चिम Con-     | — by पुरुषोत्तम.\ncontains notes.                     \n                                 | Appendix note.";
    // Python fixture: third line starts with "tains notes." (Con- + tains).
    let single = single.replace("contains notes.", "tains notes.");
    let opts = DecolOptions { unwrap_latin_hyphens: true, ..Default::default() };
    assert_eq!(
      decolumnize_two_column_page(&single, &opts),
      "सरोजकलिका [[a|b]] by भास्वत्\nधर्म and पूर्व-पश्चिम Contains notes.\n\nसिद्धान्तबिन्दु [[c|d]]\n— by पुरुषोत्तम.\nAppendix note."
    );

    let space_aligned = "Agniṣṭoma, 1133               Āgrayaṇa, 1106\n                               continued on right\nAgnihotra, 998";
    assert_eq!(
      decolumnize_two_column_page(space_aligned, &DecolOptions::default()),
      "Agniṣṭoma, 1133\nAgnihotra, 998\n\nĀgrayaṇa, 1106\ncontinued on right"
    );

    let multi = "[[P1143]]\nLeft 1          Right 1\n\n[[P1144]]\nLeft 2 | Right 2";
    assert_eq!(
      decolumnize_two_column_markdown(multi, &DecolOptions::default()),
      "[[P1143]]\nLeft 1\n\nRight 1\n\n[[P1144]]\nLeft 2\n\nRight 2"
    );
  }

  #[test]
  fn extract_segments_and_witness_alignment() {
    let sample = "Intro prelude.\n\n[[P10]] Page ten text [[P11]] Page eleven text.";
    let (prelude, segs) = extract_page_segments(sample);
    assert_eq!(prelude, "Intro prelude.\n\n");
    assert_eq!(
      segs,
      vec![
        ("10".to_string(), " Page ten text ".to_string()),
        ("11".to_string(), " Page eleven text.".to_string())
      ]
    );
    let rebuilt = format!(
      "{}{}",
      prelude,
      segs.iter().map(|(pid, b)| format!("[[P{pid}]]{b}")).collect::<String>()
    );
    assert_eq!(rebuilt, sample);

    let witness_raw = "सरोजकलिका by भास्वत्कविरत्न.\nDis-\nsertations on dharma.\n\nस्मृतिचन्द्रिका by वामदेवभट्टाचार्य.\n\nहोरिलस्मृति m. in स्मृतिसारोद्धार.\n";
    let entries = segment_reference_entries(witness_raw, true);
    assert_eq!(
      entries,
      strs(&[
        "सरोजकलिका by भास्वत्कविरत्न. Dissertations on dharma.",
        "स्मृतिचन्द्रिका by वामदेवभट्टाचार्य.",
        "होरिलस्मृति m. in स्मृतिसारोद्धार.",
      ])
    );

    let noisy = "[[P100]] सरोजकालिका by भास्वत्कविरत्न dissertatians on dharma.\n\n[[P101]] (long continuation of page 100 entry)\n\n[[P102]] स्मृतीचन्द्रिका by वामदेवभट्टाचार्य | होरिलस्मृति स्मृतिसारोद्धार";
    let alignments = align_entries_to_pages(&entries, noisy, &AlignOptions::default()).unwrap();
    assert_eq!(
      alignments.iter().map(|a| a.page_id.clone()).collect::<Vec<_>>(),
      strs(&["100", "102", "102"])
    );
    assert!((alignments[0].score - 0.8879).abs() < 1e-9, "{alignments:?}");
    assert!((alignments[1].score - 1.0).abs() < 1e-9);
    assert!((alignments[2].score - 0.725).abs() < 1e-9);

    let (annotated, summary) =
      insert_page_markers_from_witness(&entries, noisy, &AlignOptions::default()).unwrap();
    assert_eq!(summary.skipped_pages, strs(&["101"]));
    assert_eq!(summary.assigned_pages, strs(&["100", "102"]));
    let rep = validate_proofread_markdown(
      &annotated,
      &ValidateOptions {
        expected_pages: Some(strs(&["100", "102"])),
        strict_markers: true,
        ..Default::default()
      },
    );
    assert!(rep.ok, "{rep:?}");

    let scrambled = strs(&[
      "स्मृतिसारोद्धार होरिलस्मृति",
      "सरोजकालिका भास्वत्कविरत्न",
      "extra orphan noise",
      "स्मृतीचन्द्रिका वामदेवभट्टाचार्य",
    ]);
    let reordered = reorder_page_entries_by_witness(&scrambled, &entries, 0.25);
    assert_eq!(
      reordered.ordered_ocr_blocks,
      strs(&[
        "सरोजकालिका भास्वत्कविरत्न",
        "स्मृतीचन्द्रिका वामदेवभट्टाचार्य",
        "स्मृतिसारोद्धार होरिलस्मृति",
      ])
    );
    assert_eq!(reordered.unmatched_ocr, vec![2]);
    assert!(reordered.unmatched_witness.is_empty());
    assert!((reordered.pairs[0].score - 0.6441).abs() < 1e-9, "{reordered:?}");

    let (empty_text, empty_summary) =
      insert_page_markers_from_witness(&[], noisy, &AlignOptions::default()).unwrap();
    assert_eq!(empty_text, "");
    assert_eq!(empty_summary.skipped_pages, strs(&["100", "101", "102"]));
  }

  #[test]
  fn scrambles_detect_and_clean() {
    let scrambled = "+++\ntitle = \"Test\"\n+++\n\n<details><summary>LLM proofreading state</summary>\n\n- Note: raw had text. words on p. 1\n\n</details>\n\n[[P1]] Even in respect of order, there Apart from those which\nare more than on any other religious text. words and versions. have been examined.\n\n[[P2]] He is one whose A devotee worships in The world and of The senses, while the A seeker studies the The Antahkarana.\n\n[[P3]] The control of Mind is swayed by senses. passions is difficult, and he will practise Yoga.\nafter sufficient effort in śāstra. hence he succeeds.\n";
    let hits = find_vertical_line_scrambles(scrambled);
    let got: Vec<(String, String, usize)> =
      hits.iter().map(|h| (h.kind.clone(), h.r#match.clone(), h.line)).collect();
    for expected in [
      ("phrase_restart", "there Apart from", 11usize),
      ("stranded_period", "text. words", 12),
      ("stranded_period", "versions. have", 12),
      ("phrase_restart", "whose A devotee", 14),
      ("phrase_restart", "in The world", 14),
      ("phrase_restart", "of The senses", 14),
      ("phrase_restart", "the A seeker", 14),
      ("phrase_restart", "the The Antahkarana", 14),
      ("phrase_restart", "of Mind is", 16),
      ("stranded_period", "senses. passions", 16),
      ("stranded_period", "Yoga. after", 16),
      ("stranded_period", "śāstra. hence", 17),
    ] {
      assert!(
        got.contains(&(expected.0.to_string(), expected.1.to_string(), expected.2)),
        "missing {expected:?} in {got:?}"
      );
    }
  }

  #[test]
  fn scrambles_zero_false_positives_on_clean_prose() {
    let clean = "+++\ntitle = \"Clean\"\n+++\n\n## Section. iv and Heading\n\n[[P1]] Common abbreviations like e.g. this, i.e. that, etc. and others, vs. them, pp. ten, cf. above, ch. iii, vol. ii, no. five, Dr. who, Mr. and Mrs. who, Prof. who, Sr. monk, Jr. was, St. and Pt. who, Sri. who, viz. the Self, et al. have shown, ed. by him, fn. says, Ref. shows, Sec. deals, Fig. illustrates.\n\n[[P2]] The grace of God is infinite, the culture of India is ancient, the nature of Mind is fickle, and knowledge of Brahman is liberating as He is known by His grace in The Bhagavadgita and of A Passage to India.\n\n[[P3]] Fixed typos [[text. words|text. Words]] and [[whose A devotee|whose devotee]] plus inline `code. lower` and [site](https://example.org/foo.bar) stay clean.\n\n| Col 1 | Col 2 |\n| --- | --- |\n| table. row | whose A cell |\n\n```text\nraw. lower and whose A code\n```\n";
    assert_eq!(find_vertical_line_scrambles(clean), Vec::new());

    let doc = "[[P1]] The commentaries on this religious text. words have many versions.\n";
    let default_rep = validate_proofread_markdown(
      doc,
      &ValidateOptions { expected_pages: Some(strs(&["1"])), ..Default::default() },
    );
    assert!(default_rep.ok);
    assert!(default_rep.vertical_line_scrambles.is_none());
    let enabled = validate_proofread_markdown(
      doc,
      &ValidateOptions {
        expected_pages: Some(strs(&["1"])),
        check_vertical_scrambles: true,
        ..Default::default()
      },
    );
    assert!(!enabled.ok);
    let scrambles = enabled.vertical_line_scrambles.as_ref().unwrap();
    assert_eq!(scrambles.len(), 1);
    assert_eq!(scrambles[0].r#match, "text. words");
  }

  #[test]
  fn stutter_cases() {
    let mangled = "+++\ntitle = \"test\"\n+++\n\nन कालनियम  \nकालनियम  \nकालनियम: : : : अस्मत्सम्भवस्य  \nअस्मत्सम्भवस्य  \nअस्मत्सम्भवस्य; ; ; ;\nअवस्थितस्य कर्तव्यस्  \nय ग्लानिः मुह्य  \nामि।\n";
    let rep = detect_faux_bold_stuttering(mangled);
    assert!(rep.has_stuttering);
    assert_eq!(rep.punct_repeats.len(), 2);
    assert_eq!(rep.token_repeats.len(), 4, "{rep:?}");
    assert_eq!(rep.broken_deva_wraps.len(), 2, "{rep:?}");

    let cleaned = clean_faux_bold_stuttering(mangled, true);
    assert!(cleaned.starts_with("+++\ntitle = \"test\"\n+++\n\n"));
    assert!(cleaned.contains("न कालनियम: अस्मत्सम्भवस्य;"), "{cleaned}");
    assert!(cleaned.contains("कर्तव्यस्य"), "{cleaned}");
    assert!(cleaned.contains("मुह्यामि"), "{cleaned}");
    assert!(!detect_faux_bold_stuttering(&cleaned).has_stuttering);

    let english = "I (aham) - it is not that I was not there (na it is not that I was not there (na it is not that I was not there (na aasam na).";
    let rep = detect_faux_bold_stuttering(english);
    assert!(rep.has_stuttering);
    assert_eq!(rep.phrase_repeats.len(), 1);
    let cleaned = clean_faux_bold_stuttering(english, true);
    assert_eq!(cleaned, "I (aham) - it is not that I was not there (na aasam na).");
    assert!(!detect_faux_bold_stuttering(&cleaned).has_stuttering);

    let clean = "यदा यदा हि धर्मस्य ग्लानिर्भवति भारत ।\nतत्र तत्र पुनः पुनः यं यं वापि स्मरन् भावं तत् तत् सर्वं सर्वं भवति ॥\n";
    assert!(!detect_faux_bold_stuttering(clean).has_stuttering);
    assert_eq!(clean_faux_bold_stuttering(clean, true), clean);

    let para = "आभारनिवेदनम्\n\nसर्वप्रथमं नमः।\nराघवन्\nसुनिल् फलम्\n११\n";
    assert!(!detect_faux_bold_stuttering(para).has_stuttering);
    assert_eq!(clean_faux_bold_stuttering(para, true), para);

    let big_para = "श्रीसीताराम-परिचयः। ".repeat(600);
    let big_cleaned = clean_faux_bold_stuttering(&big_para, true);
    assert!(big_cleaned.contains("श्रीसीताराम-परिचयः।"));

    let big_single_para: String = (0..1200)
      .map(|i| format!("Line {i} तदत्राखिलं निरवशेषं स्थूलसूक्ष्मसाधारणं चराचरात्मकमिदं विश्वं कार्यात्मकम्।\n"))
      .collect();
    assert!(!detect_faux_bold_stuttering(&big_single_para).has_stuttering);
  }

  #[test]
  fn assess_quality_cases() {
    let good_body = "This is a clean page of philosophical prose with accurate text extraction. ".repeat(2);
    let clean_text = (1..=10)
      .map(|i| format!("[[P{i}]]\n\n{good_body}"))
      .collect::<Vec<_>>()
      .join("\n\n");
    let r_ok = assess_ocr_quality(&clean_text, &AssessOcrOptions::default());
    assert_eq!(r_ok.total_pages, 10);
    assert_eq!(r_ok.local_vision_soft_cap, 2);
    assert_eq!(r_ok.flagged_count, 0);
    assert!(!r_ok.exceeds_soft_cap);
    assert_eq!(r_ok.recommendation, "ok");

    let spot_text = clean_text.replace(&format!("[[P5]]\n\n{good_body}"), "[[P5]]\n\ntiny");
    let r_spot = assess_ocr_quality(&spot_text, &AssessOcrOptions::default());
    assert_eq!(r_spot.flagged_count, 1);
    assert!(!r_spot.exceeds_soft_cap);
    assert_eq!(r_spot.recommendation, "spot_check_within_cap");

    let bad_pages: Vec<String> = (1..=10)
      .map(|i| {
        if i <= 4 {
          format!("[[P{i}]]\n\n{}{good_body}", "नमः श्रीरामानुजाय। 漢字漢字漢字漢字漢字 ")
        } else {
          format!("[[P{i}]]\n\n{good_body}")
        }
      })
      .collect();
    let r_esc = assess_ocr_quality(&bad_pages.join("\n\n"), &AssessOcrOptions::default());
    assert_eq!(r_esc.flagged_count, 4, "{r_esc:?}");
    assert!(r_esc.exceeds_soft_cap);
    assert_eq!(r_esc.recommendation, "escalate_kaggle_or_confirm_paid_vision");

    let r_short = assess_ocr_quality("short", &AssessOcrOptions::default());
    assert_eq!(r_short.total_pages, 1);
    assert_eq!(r_short.flagged_pages[0].page, "1");
    assert_eq!(r_short.flagged_pages[0].reasons, strs(&["short_or_empty(5 chars)"]));
  }

  const BOOK: &str = "ಭಗವದ್ಗೀತೆಯ ಉಪನ್ಯಾಸಗಳು";
  const TOPIC: &str = "ಪೀಠಿಕೆ";

  #[test]
  fn lis_cases() {
    assert_eq!(
      longest_increasing_page_sequence(&[(2, 20), (4, 21), (6, 22), (7, 21), (9, 19)]),
      vec![(2, 20), (4, 21), (6, 22)]
    );
    assert!(longest_increasing_page_sequence(&[]).is_empty());
    assert_eq!(longest_increasing_page_sequence(&[(1, 5)]), vec![(1, 5)]);
    let dec = longest_increasing_page_sequence(&[(1, 3), (2, 2), (3, 1)]);
    assert!(dec.len() == 1 && [(1, 3), (2, 2), (3, 1)].contains(&dec[0]));

    assert_eq!(normalize_ocr_line("a\u{200c}b\u{a0}c"), "ab c");
    assert_eq!(normalize_ocr_line("||"), "॥");
    assert_eq!(normalize_ocr_line("a|b"), "a।b");
    assert_eq!(normalize_ocr_line("foo** bar"), "foo bar");
    assert_eq!(normalize_ocr_line("  a   b\tc "), "a b c");

    assert!(is_running_header_line(BOOK, &strs(&[BOOK]), &[], 12));
    assert!(is_running_header_line(TOPIC, &[], &strs(&[TOPIC]), 12));
    assert!(!is_running_header_line("ಧರ್ಮದ ಮಾತುಗಳು", &strs(&[BOOK]), &[], 12));
    assert!(is_running_header_line(&format!("॥ {BOOK} ॥"), &strs(&[BOOK]), &[], 12));
    let long_line = format!("{BOOK} ಕುರಿತು ಬಹಳ ವಿಸ್ತಾರವಾದ ವಿವರಣೆಯನ್ನು ಇಲ್ಲಿ ನೀಡಲಾಗಿದೆ");
    assert!(!is_running_header_line(&long_line, &strs(&[BOOK]), &[], 12));

    assert_eq!(
      strip_running_header_affix(&format!("ಮಾತುಗಳು {BOOK}"), &strs(&[BOOK]), 10),
      "ಮಾತುಗಳು"
    );
    assert_eq!(strip_running_header_affix(&format!("{BOOK} ಭಾಗ"), &strs(&[BOOK]), 10), "ಭಾಗ");
    assert_eq!(strip_running_header_affix(&long_line, &strs(&[BOOK]), 10), long_line);
  }

  #[test]
  fn lis_split_and_detect_cases() {
    let kn = kannada_digit_map();
    let lines = strs(&[
      BOOK,
      "ಧರ್ಮ ಹೀಗೆ ಹೇಳುತ್ತದೆ.೪೨೬",
      "ಕೆಲವು ಮಾತುಗಳು ಇವೆ",
      "೪.೨೭",
      TOPIC,
      "ಶ್ಲೋಕ ೫",
      "ಮತ್ತಷ್ಟು ಮಾತುಗಳು ದೂರದಲ್ಲಿ ಇವೆ",
      "ಕಥೆ ಮುಗಿಯಿತು.೫",
    ]);
    let out = split_glued_page_numbers(&lines, &strs(&[BOOK]), &strs(&[TOPIC]), 600, Some(&kn), 18);
    assert_eq!(
      out,
      strs(&[
        BOOK,
        "ಧರ್ಮ ಹೀಗೆ ಹೇಳುತ್ತದೆ.",
        "೪೨೬",
        "ಕೆಲವು ಮಾತುಗಳು ಇವೆ",
        "೪೨೭",
        TOPIC,
        "ಶ್ಲೋಕ ೫",
        "ಮತ್ತಷ್ಟು ಮಾತುಗಳು ದೂರದಲ್ಲಿ ಇವೆ",
        "ಕಥೆ ಮುಗಿಯಿತು.೫",
      ])
    );

    let out_ascii = split_glued_page_numbers(
      &strs(&["TITLE", "Some sentence here.42"]),
      &strs(&["TITLE"]),
      &[],
      100,
      None,
      18,
    );
    assert_eq!(out_ascii, strs(&["TITLE", "Some sentence here.", "42"]));

    let lines = strs(&[BOOK, "೨೦", "ಧರ್ಮದ ಮಾತುಗಳು ಇವೆ", "೨೧", "೫", "೨೨", "೨೧", "೯೯"]);
    let got = detect_page_number_map(&lines, 1, 8, &strs(&[BOOK]), &[], 60, Some(&kn), &[8], 18, 12);
    let expected: BTreeMap<i64, i64> = [(2, 20), (4, 21), (6, 22)].into_iter().collect();
    assert_eq!(got, expected);

    let got_ascii = detect_page_number_map(
      &strs(&["Chapter One", "20", "some body text here", "21"]),
      1,
      4,
      &strs(&["Chapter One"]),
      &[],
      100,
      None,
      &[],
      18,
      12,
    );
    let expected_ascii: BTreeMap<i64, i64> = [(2, 20), (4, 21)].into_iter().collect();
    assert_eq!(got_ascii, expected_ascii);
  }

  #[test]
  fn garbage_line_cases() {
    let kw = GarbageKw::kannada();
    assert!(kw.check("", false));
    assert!(kw.check("!!!", false));
    assert!(kw.check("ವ", false));
    assert!(kw.check("وو", false));
    assert!(!kw.check("ಧರ್ಮಕ್ಷೇತ್ರೇ ಕುರುಕ್ಷೇತ್ರೇ", false));
    assert!(!kw.check("(12-15)", false));
    assert!(!kw.check("This is a long English sentence here", false));
    assert!(kw.check("abc", true));
    assert!(!kw.check("abcdefghijklmnop", false));

    assert!(is_garbage_ocr_line("", false, None, None, 6, None));
    assert!(is_garbage_ocr_line("!!!", false, None, None, 6, None));
    assert!(!is_garbage_ocr_line("hello world", false, None, None, 6, None));
  }

  struct GarbageKw {
    garbage: &'static str,
    script: &'static str,
    ornament: &'static str,
  }
  impl GarbageKw {
    fn kannada() -> Self {
      Self {
        garbage: SEAL_STAMP_GARBAGE_RE,
        script: KANNADA_SCRIPT_RE,
        ornament: KANNADA_ORNAMENT_RE,
      }
    }
    fn check(&self, line: &str, near_header: bool) -> bool {
      is_garbage_ocr_line(
        line,
        near_header,
        Some(self.garbage),
        Some(self.script),
        6,
        Some(self.ornament),
      )
    }
  }

  #[test]
  fn gemini_mangled_files_case() {
    let dir = temp_dir("gemini_flash");
    let matching = dir.join("matching.md");
    let hyphenated = (0..20).map(|i| format!("पूर्व-पश्चिम{i}")).collect::<Vec<_>>().join(" ");
    let links = (0..5).map(|i| format!("[[ref{i}|text]]")).collect::<Vec<_>>().join(" ");
    fs::write(&matching, format!("धर्म {hyphenated} {links}")).unwrap();
    fs::write(
      dir.join("too-few-links.md"),
      format!("धर्म {hyphenated} [[one|link]]"),
    )
    .unwrap();
    fs::write(
      dir.join("hindi.md"),
      format!(
        "यह है और वह में नहीं क्या तुम लोग अपनी हैं थी थे होगा {hyphenated} {links}"
      ),
    )
    .unwrap();
    let got = get_gemini_flash_mangled_sanskrit_files(
      &dir,
      r"\[\[[^\|]+\|(.+?)\]\]",
      5,
      20,
    )
    .unwrap();
    assert_eq!(got, vec![matching.display().to_string()]);
    assert!(get_gemini_flash_mangled_sanskrit_files(&dir.join("nope"), "x", 5, 20).is_err());
    assert!(get_gemini_flash_mangled_sanskrit_files(&dir, "x", -1, 20).is_err());
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn image_split_cases() {
    let dir = temp_dir("imgsplit");
    let mut buf = image::ImageBuffer::from_pixel(1000, 800, image::Luma([255u8]));
    for y in 80..=740u32 {
      for x in 30..=420u32 {
        buf.put_pixel(x, y, image::Luma([40u8]));
      }
      for x in 485..=960u32 {
        buf.put_pixel(x, y, image::Luma([40u8]));
      }
    }
    let img = DynamicImage::ImageLuma8(buf);
    let frac = find_column_split_fraction(&img);
    assert!((0.42..=0.485).contains(&frac), "frac={frac}");

    let p1 = dir.join("p-001.png");
    let p2 = dir.join("p-002.png");
    img.save(&p1).unwrap();
    img.save(&p2).unwrap();

    let (left, right) = split_two_column_image(&p1, &SplitColumnOptions::default()).unwrap();
    assert!(left.width() < 1000 && right.width() < 1000);
    assert_eq!(left.height(), 800);
    assert_eq!(right.height(), 800);

    let out_dir = dir.join("cols");
    let pairs = split_two_column_images_from_dir(
      &dir,
      &out_dir,
      DEFAULT_IMAGE_EXTENSIONS,
      &SplitColumnOptions::default(),
    )
    .unwrap();
    assert_eq!(pairs.len(), 2, "{pairs:?}");
    assert_eq!(
      pairs[0].0.file_name().unwrap().to_string_lossy(),
      "p-001_c1.png"
    );
    assert!(pairs[0].0.is_file());
    assert_eq!(
      pairs[1].1.file_name().unwrap().to_string_lossy(),
      "p-002_c2.png"
    );
    assert!(pairs[1].1.is_file());
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn validate_large_file_with_editorial_brackets_and_footnotes_is_fast() {
    let para = "श्रीरामचन्द्राय नमः। वेदार्थचन्द्रिका प्रकाशकिरणसहिता।\n\n";
    let mut big = String::with_capacity(4_200_000);
    big.push_str("## प्रथमः परिच्छेदः\n\n");
    for i in 0..40_000 {
      big.push_str(para);
      if i == 5_000 {
        big.push_str("अत्र [[पुरानो|नवीन]] पाठः[^1]। \n\n[^1]: टिप्पणी।\n\n");
      }
      if i == 35_000 {
        big.push_str("तत्र [[यमुरोत्तरी|यमुनोत्तरी]] क्षेत्रम्।\n\n");
      }
    }
    let t0 = std::time::Instant::now();
    let rep = validate_proofread_markdown(&big, &ValidateOptions {
      check_headings: true,
      ..ValidateOptions::default()
    });
    let elapsed = t0.elapsed();
    assert!(rep.ok, "unexpected validation failure");
    assert_eq!(rep.flags.len(), 2);
    assert_eq!(rep.fn_refs, 1);
    assert_eq!(rep.fn_defs, 1);
    assert!(elapsed.as_secs_f64() < 5.0, "took too long: {elapsed:?}");
  }

  #[test]
  fn raw_ocr_ingest_clean_and_pending_todo_lifecycle() {
    let raw = "\u{feff}http\\://acharya.org\n# Stray Heading\n** # # Spaced Heading\n\nWord *bold* \\- \\# [[bad]] [^1] | pipe\n\nphi-\nlosophy <tag>\n\n\n\nend.\n";
    let cleaned = clean_raw_ocr_for_ingest(raw, &RawOcrIngestCleanOptions::default());
    assert!(!cleaned.contains("acharya.org"));
    assert!(!cleaned.contains('*'));
    assert!(!cleaned.contains("# Stray"));
    assert!(!cleaned.contains("# Spaced"));
    assert!(cleaned.contains("Stray Heading"));
    assert!(cleaned.contains("Spaced Heading"));
    assert!(cleaned.contains("[ [bad] ]"));
    assert!(cleaned.contains("[ ^1]"));
    assert!(!cleaned.contains('|'));
    assert!(cleaned.contains("philosophy &lt;tag&gt;"));

    let md = format!(
      "+++\ntitle = \"Sample\"\n+++\n\n> **Source**: `vv-pdfs:sample.pdf`\n\n{cleaned}\n"
    );
    let split = split_raw_md(&md);
    let rep = validate_proofread_markdown(
      &split.body,
      &ValidateOptions {
        check_headings: true,
        strict_markers: false,
        ..Default::default()
      },
    );
    assert!(rep.ok, "{rep:?}");

    let dir = temp_dir("pending_todo");
    let fp = dir.join("doc.md");
    std::fs::write(&fp, &md).unwrap();
    set_pending_todo(&fp, DEFAULT_PENDING_DONE_SUMMARY, "Sanskrit proofread pending.", false).unwrap();
    let after = std::fs::read_to_string(&fp).unwrap();
    assert!(after.starts_with("+++\ntitle = \"Sample\"\n+++\n"));
    let src_pos = after.find("> **Source**:").unwrap();
    let todo_pos = after.find(PENDING_TODO_PREFIX).unwrap();
    let body_pos = after.find("Stray Heading").unwrap();
    assert!(src_pos < todo_pos && todo_pos < body_pos);
    // Re-setting replaces in place without duplication.
    set_pending_todo(&fp, DEFAULT_PENDING_DONE_SUMMARY, "Updated pending.", false).unwrap();
    assert_eq!(std::fs::read_to_string(&fp).unwrap().matches(PENDING_TODO_PREFIX).count(), 1);
    assert!(remove_pending_todo(&fp, false).unwrap());
    assert!(!remove_pending_todo(&fp, false).unwrap());
    assert!(!std::fs::read_to_string(&fp).unwrap().contains(PENDING_TODO_PREFIX));

    // Legacy blockquote migration in both doc and _index.md
    let legacy_doc = "+++\ntitle = \"Leg\"\n+++\n\n> **Source**: `vv-pdfs:x.pdf`\n\n> **TODO: Pending details** — paid-LLM proofreading pending (do not treat as fully proofread).\n>\n> - Done: OCR only.\n> - Pending: proofread.\n> Remove this block only when the pending pass is completed.\n\nBody.\n";
    let (migrated, count) = convert_legacy_pending_todo_blockquotes(legacy_doc);
    assert_eq!(count, 1);
    assert!(migrated.contains("<details><summary>TODO: Pending</summary>"));
    assert!(migrated.contains("Paid-LLM proofreading pending"));
    assert!(!migrated.contains("> **TODO: Pending details**"));
    assert_eq!(strip_pending_todo(&migrated).1.is_some(), true);

    let idx = dir.join("_index.md");
    std::fs::write(&idx, "+++\ntitle = \"Idx\"\n+++\n\nIntro.\n").unwrap();
    assert!(add_index_pending_todo(&idx, "doc.md", "proofread pending", false).unwrap());
    assert!(!add_index_pending_todo(&idx, "doc.md", "proofread pending", false).unwrap());
    assert!(add_index_pending_todo(&idx, "doc2.md", "headings pending", false).unwrap());
    let idx_txt = std::fs::read_to_string(&idx).unwrap();
    assert_eq!(idx_txt.matches(PENDING_TODO_PREFIX).count(), 1);
    assert!(idx_txt.contains("`doc.md`") && idx_txt.contains("`doc2.md`"));
    let _ = std::fs::remove_dir_all(&dir);
  }
}






