//! Page-anchored printed-edition (Mūlam + Ṭīkā + footnotes) extractor and
//! sandhi-fused pratīka Monotonic Viterbi DP aligner for OCR'd Sanskrit books.
//!
//! Designed for classic Indian print layouts (e.g. TTD Tirupati, Nirnaya Sagar,
//! Chowkhamba, Ānandāśrama) where each printed page has:
//! 1. Running header + page number (even/odd)
//! 2. Top band: printed *Mūlam*
//! 3. Middle band: Sanskrit commentary (*Ṭīkā*, occasionally fused on the same OCR line as the tail of *Mūlam*)
//! 4. Bottom band: apparatus criticus (`१. ... - पा०`), source citations (`1. छा. उ. ...`), and editorial `*` notes.
//!
//! Provides:
//! - [`norm_dev_to_slp1_with_map`]: word-by-word Devanāgarī → SLP1 normalization with exact UTF-8 byte-offset map.
//! - [`split_fused_mula_tika_line`]: 1D maximum-prefix-sum classifier & character-accurate splitter for fused Mūlam+Ṭīkā OCR lines.
//! - [`separate_page_footnotes`]: bottom-band footnote/apparatus separator preserving hyphen-wrapped commentary continuations.
//! - [`extract_printed_edition_pages`]: full multi-page extractor tracking the host *Mūlam* stream monotonically.
//! - [`extract_sanskrit_pratika_signals`]: sandhi-fused lead-in verb (`*माह`, `*त्राह`, `*न्याह`, `चोदयति`, `परिहरति`, ...) + `इति`/`इत्यादि` sandhi-restoring pratīka extractor.
//! - [`split_quote_safe_danda_segments`]: quote- and parenthesis-aware Sanskrit sentence splitter.
//! - [`align_printed_commentary_to_clusters`]: page-anchored pratīka + 4-gram IDF Monotonic Viterbi DP aligner.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

use regex::Regex;
use vidyut_lipi::{Lipika, Scheme as VScheme};

use crate::error::{MdError, Result};

thread_local! {
  static LIPIKA: RefCell<Lipika> = RefCell::new(Lipika::new());
}

fn lipi_dev_to_slp1(text: &str) -> String {
  LIPIKA.with(|l| l.borrow_mut().transliterate(text, VScheme::Devanagari, VScheme::Slp1))
}

fn is_dev_word_char(c: char) -> bool {
  ('\u{0900}'..='\u{0939}').contains(&c)
    || ('\u{093E}'..='\u{094D}').contains(&c)
    || ('\u{0950}'..='\u{0963}').contains(&c)
}

fn is_dev_consonant_or_vowel(c: char) -> bool {
  ('\u{0905}'..='\u{0939}').contains(&c) || ('\u{0958}'..='\u{095F}').contains(&c)
}

/// Normalize Devanāgarī text to a compact SLP1 letter stream (folding `M -> m`, stripping `H`).
pub fn norm_dev_to_slp1(text: &str) -> String {
  let (s, _) = norm_dev_to_slp1_with_map(text);
  s
}

/// Transliterate Devanāgarī word-by-word into SLP1 (preserving inherent vowels accurately),
/// returning `(slp1_string, byte_offset_map)` where `byte_offset_map[i]` is the approximate
/// UTF-8 byte index in `text` corresponding to the `i`-th ASCII byte of `slp1_string`.
pub fn norm_dev_to_slp1_with_map(text: &str) -> (String, Vec<usize>) {
  let mut out = String::new();
  let mut map: Vec<usize> = Vec::new();
  let mut in_word = false;
  let mut w_start = 0usize;

  let mut flush_word = |w_start: usize, w_end: usize| {
    let w = &text[w_start..w_end];
    let raw_slp = lipi_dev_to_slp1(w);
    let mut cleaned = String::with_capacity(raw_slp.len());
    for ch in raw_slp.chars() {
      match ch {
        'M' => cleaned.push('m'),
        'H' | '\'' => {}
        c if c.is_ascii_alphabetic() => cleaned.push(c),
        _ => {}
      }
    }
    if cleaned.is_empty() {
      return;
    }
    // Collect valid char boundary byte positions within `w`
    let char_bytes: Vec<usize> = w.char_indices().map(|(bi, _)| w_start + bi).collect();
    let w_chars = char_bytes.len();
    let s_len = cleaned.len();
    for (k, b) in cleaned.bytes().enumerate() {
      let ci = ((k * w_chars) / s_len).min(w_chars.saturating_sub(1));
      out.push(b as char);
      map.push(char_bytes[ci]);
    }
  };

  for (bi, ch) in text.char_indices() {
    if is_dev_word_char(ch) {
      if !in_word {
        w_start = bi;
        in_word = true;
      }
    } else if in_word {
      flush_word(w_start, bi);
      in_word = false;
    }
  }
  if in_word {
    flush_word(w_start, text.len());
  }

  (out, map)
}

/// Configuration for printed-edition Mūlam/Ṭīkā/footnote extraction.
#[derive(Debug, Clone)]
pub struct PrintedEditionConfig {
  /// Regex matching running headers (even/odd pages). Empty disables header splitting.
  pub header_pattern: String,
  /// Prose/colophon substrings that disqualify a line from being treated as a running header.
  pub skip_header_keywords: Vec<String>,
  /// Maximum valid printed page number.
  pub max_page_num: usize,
  /// Backward search window (SLP1 chars) in the host Mūlam stream.
  pub mula_window_back: usize,
  /// Forward search window (SLP1 chars) in the host Mūlam stream.
  pub mula_window_fwd: usize,
  /// Minimum 4-gram containment to classify a full line as Mūlam.
  pub pure_mula_threshold: f64,
  /// Minimum 4-gram containment on the opening prefix to consider a fused Mūlam+Ṭīkā split.
  pub fused_prefix_threshold: f64,
  /// Whether to strip bottom-of-page footnotes/apparatus.
  pub strip_footnotes: bool,
  /// Optional extra regex matching custom footnote/citation lines.
  pub extra_footnote_pattern: Option<String>,
}

impl Default for PrintedEditionConfig {
  fn default() -> Self {
    Self {
      header_pattern: String::new(),
      skip_header_keywords: vec![
        "विरचित".to_string(),
        "समाप्त".to_string(),
        "प्रणीता".to_string(),
      ],
      max_page_num: 2000,
      mula_window_back: 550,
      mula_window_fwd: 2600,
      pure_mula_threshold: 0.45,
      fused_prefix_threshold: 0.48,
      strip_footnotes: true,
      extra_footnote_pattern: None,
    }
  }
}

/// Classification outcome of [`split_fused_mula_tika_line`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineBandKind {
  Mula,
  Tika,
  Fused,
}

impl LineBandKind {
  pub fn as_str(&self) -> &'static str {
    match self {
      LineBandKind::Mula => "MULA",
      LineBandKind::Tika => "TIKA",
      LineBandKind::Fused => "FUSED",
    }
  }
}

/// Result of classifying and optionally splitting a single OCR line into Mūlam and Ṭīkā.
#[derive(Debug, Clone)]
pub struct FusedLineSplit {
  pub kind: LineBandKind,
  pub mula_part: String,
  pub tika_part: String,
  pub new_cursor: usize,
}

/// Parse an ASCII or Devanāgarī page number in `1..=max_page_num`.
pub fn parse_page_num(s: &str, max_page_num: usize) -> Option<usize> {
  let trimmed = s
    .trim()
    .trim_matches(|c: char| ".,-`'\" ।()[]*!?;:/\\".contains(c));
  if trimmed.is_empty() || trimmed.chars().count() > 4 {
    return None;
  }
  let mut ascii = String::with_capacity(trimmed.len());
  for ch in trimmed.chars() {
    if ch.is_ascii_digit() {
      ascii.push(ch);
    } else if ('\u{0966}'..='\u{096F}').contains(&ch) {
      let d = (ch as u32) - ('\u{0966}' as u32);
      ascii.push(char::from_digit(d, 10)?);
    } else {
      return None;
    }
  }
  let n: usize = ascii.parse().ok()?;
  if (1..=max_page_num).contains(&n) {
    Some(n)
  } else {
    None
  }
}

fn is_noise_line(s: &str) -> bool {
  let st = s.trim();
  if st.is_empty() {
    return true;
  }
  let dev_letters = st.chars().filter(|&c| is_dev_consonant_or_vowel(c)).count();
  if dev_letters == 0 {
    // Allow citations like "1. Rg..."
    if re_arab_alpha().is_match(st) {
      return false;
    }
    if st.chars().count() <= 16 {
      return true;
    }
  }
  if dev_letters <= 1 && st.chars().count() <= 4 && !re_dev_fn_num().is_match(st) {
    return true;
  }
  false
}

fn re_arab_alpha() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| Regex::new(r"^\d+[\.,]\s*[A-Za-z]").unwrap())
}

fn re_dev_fn_num() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| Regex::new(r"^[०-९]+[\.\,\s]\s*").unwrap())
}

fn re_arab_fn_num() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| Regex::new(r"^[0-9]+(?:[\s,\-]+[0-9]+)*[\.\,]\s*").unwrap())
}

fn re_pa_marker() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| {
    Regex::new(
      r"(?:[-–]\s*(?:पा|मा|रा|या|ना|०|o|0|१०|प/?०|प1०|पाο)\s*$|पा०|पाο|प1०|प/०|कचिन्न|क्वचिन्न|कुत्रचिन्न|दृश्यते|पाठान्तरम्|श्रीकोशेषु\s*नास्ति|केषुचिद्|अत्र\s*ग्रन्थो|पुटे|पुढे|पृष्ठे)",
    )
    .unwrap()
  })
}

fn re_cit_book() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| {
    Regex::new(
      r"(?:छा\.?\s*उ|छ\.?\s*उ|बृ\.?\s*उ|तै\.?\s*उ|सु\.?\s*उ|श्वे\.?\s*उ|कठ\.?\s*उ|मु\.?\s*उ|प्रश्न\.?\s*उ|ऐ\.?\s*उ|आत्मा\.?\s*उ|कौ\.?\s*उ|ईश\.?\s*उ|वि\.?\s*पु|विष्णु\.?\s*पु|व\.?\s*पु|गीता\.?|ब्र\.?\s*सू|म\.?\s*सू|श्री\.?\s*भा|पू\.?\s*मी|भार\.|रामा\.|उत्तरराम|श्रीभाग\.|पु\.?\s*सू|अष्टाध्या|अम\.|वैजयन्ती|हलायुध|महा\.|अथर्वशिर|चाणक्य|मालतीमाधव|मनु\.|याज्ञ\.|निरालम्ब|वार्तिक|बोधायन\s*वृति|पाञ्चरात्र|साम\.|ऋग|तै\.?\s*आ|तै\.?\s*ब्रा|तै\.?\s*सं|तै\.?\s*ना|सिद्धित्रये|श्रीविष्णुसहस्र|स\.\s*[०-९0-9]+|सू\.\s*[०-९0-9]+|श्लो\.\s*[०-९0-9]+)",
    )
    .unwrap()
  })
}

fn re_num_ref() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| Regex::new(r"[०-९0-9]+[\-\.][०-९0-9]+").unwrap())
}

fn re_fn_token_inner() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| Regex::new(r"[०-९0-9]|पा०|पा\b|रा०|मा०|नास्ति|कचि|दृश्यते|उ\.").unwrap())
}

fn re_any_num_start() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| Regex::new(r"^[०-९0-9]+[\.\,\s]").unwrap())
}

fn is_strict_footnote_line(s: &str, extra_fn: Option<&Regex>) -> bool {
  let st = s.trim();
  if st.is_empty() {
    return false;
  }
  let ch_len = st.chars().count();
  if st.starts_with('*')
    || st.starts_with('★')
    || st.starts_with('●')
    || st.starts_with('•')
    || st.starts_with('†')
  {
    return true;
  }
  if let Some(re) = extra_fn {
    if re.is_match(st) {
      return true;
    }
  }
  if re_pa_marker().is_match(st) && ch_len < 160 {
    return true;
  }
  if re_arab_fn_num().is_match(st)
    && (re_cit_book().is_match(st) || re_num_ref().is_match(st))
    && ch_len < 140
  {
    return true;
  }
  if re_dev_fn_num().is_match(st)
    && (re_cit_book().is_match(st)
      || re_pa_marker().is_match(st)
      || st.contains('-')
      || st.contains("नास्ति")
      || ch_len < 55)
  {
    return true;
  }
  if re_cit_book().is_match(st)
    && ch_len < 65
    && !st.ends_with('॥')
    && !st.contains("इत्यर्थः")
    && !st.contains("इति भावः")
  {
    return true;
  }
  false
}

/// Separate bottom-of-page footnote/apparatus lines from body lines, preserving
/// hyphen-wrapped commentary continuation lines even when OCR sandwiches them between footnotes.
pub fn separate_page_footnotes(
  page_lines: &[(usize, String)],
  extra_footnote_re: Option<&Regex>,
) -> (Vec<(usize, String)>, Vec<(usize, String)>) {
  let n = page_lines.len();
  let mut is_fn = vec![false; n];
  for i in 1..n {
    if is_strict_footnote_line(&page_lines[i].1, extra_footnote_re) {
      is_fn[i] = true;
    }
  }

  let mut changed = true;
  while changed {
    changed = false;
    for i in 1..n {
      if is_fn[i] {
        continue;
      }
      let st = page_lines[i].1.trim();
      if st.is_empty() || is_noise_line(st) {
        continue;
      }
      let ch_len = st.chars().count();
      let prev_fn = (i.saturating_sub(2)..i).any(|k| is_fn[k]);
      let next_fn = ((i + 1)..(i + 3).min(n)).any(|k| is_fn[k]);
      if prev_fn && next_fn && ch_len < 65 && !st.contains("इत्यर्थः") && !st.ends_with('॥') {
        if re_fn_token_inner().is_match(st) {
          is_fn[i] = true;
          changed = true;
        }
      } else if next_fn && !prev_fn && re_any_num_start().is_match(st) && ch_len < 90 {
        is_fn[i] = true;
        changed = true;
      } else if prev_fn
        && i + 2 >= n
        && ch_len < 35
        && !st.ends_with('॥')
        && !st.contains("इत्यर्थः")
        && re_fn_token_inner().is_match(st)
      {
        is_fn[i] = true;
        changed = true;
      }
    }
  }

  let mut body = Vec::with_capacity(n);
  let mut fns = Vec::new();
  for i in 0..n {
    if is_fn[i] {
      fns.push(page_lines[i].clone());
    } else {
      body.push(page_lines[i].clone());
    }
  }
  (body, fns)
}

/// Median-anchored k-gram containment match of `slp_frag` inside `mula_stream[cursor-back .. cursor+fwd]`.
/// Returns `(containment_ratio, match_start, match_end)`.
pub fn best_mula_match(
  slp_frag: &str,
  mula_stream: &str,
  cursor: usize,
  window_back: usize,
  window_fwd: usize,
) -> (f64, usize, usize) {
  let len = slp_frag.len();
  if len < 5 || mula_stream.is_empty() {
    return (0.0, cursor, cursor);
  }
  let lo = cursor.saturating_sub(window_back);
  let hi = (cursor + window_fwd).min(mula_stream.len());
  if lo >= hi {
    return (0.0, cursor, cursor);
  }
  let sub = &mula_stream[lo..hi];
  let k = if len >= 8 { 4 } else { 3 };
  let n_grams = len - k + 1;
  let mut hits: Vec<(usize, usize)> = Vec::new();
  for gi in 0..n_grams {
    let g = &slp_frag[gi..gi + k];
    if let Some(p) = sub.find(g) {
      hits.push((gi, lo + p));
    }
  }
  let raw_ratio = hits.len() as f64 / n_grams as f64;
  if raw_ratio < 0.30 || hits.is_empty() {
    return (raw_ratio, cursor, cursor);
  }
  let mut est_starts: Vec<isize> = hits.iter().map(|&(gi, pos)| pos as isize - gi as isize).collect();
  est_starts.sort_unstable();
  let med_start = est_starts[est_starts.len() / 2];

  let mut consistent_cnt = 0usize;
  let mut m_start = usize::MAX;
  let mut m_end = 0usize;
  for &(gi, pos) in &hits {
    if ((pos as isize - gi as isize) - med_start).abs() <= 50 {
      consistent_cnt += 1;
      if pos < m_start {
        m_start = pos;
      }
      if pos + k > m_end {
        m_end = pos + k;
      }
    }
  }
  if consistent_cnt == 0 {
    return (0.0, cursor, cursor);
  }
  (consistent_cnt as f64 / n_grams as f64, m_start, m_end)
}

/// Classify an OCR line as pure `MULA`, pure `TIKA`, or `FUSED` (Mūlam prefix + Ṭīkā suffix)
/// using median-anchored containment followed by 1D maximum-prefix-sum boundary detection.
pub fn split_fused_mula_tika_line(
  raw: &str,
  mula_stream: &str,
  cursor: usize,
  cfg: &PrintedEditionConfig,
) -> FusedLineSplit {
  let (slp, idx_map) = norm_dev_to_slp1_with_map(raw);
  let n = slp.len();
  if n < 10 {
    return FusedLineSplit {
      kind: LineBandKind::Tika,
      mula_part: String::new(),
      tika_part: raw.to_string(),
      new_cursor: cursor,
    };
  }

  // 1. Check if the entire line is pure Mūlam
  let (rf, _msf, mef) = best_mula_match(&slp, mula_stream, cursor, cfg.mula_window_back, cfg.mula_window_fwd);
  if rf >= cfg.pure_mula_threshold {
    if n > 70 && rf < 0.78 {
      let (r_tail, _, _) = best_mula_match(
        &slp[n / 2..],
        mula_stream,
        cursor,
        cfg.mula_window_back,
        cfg.mula_window_fwd + 200,
      );
      if r_tail >= 0.36 {
        return FusedLineSplit {
          kind: LineBandKind::Mula,
          mula_part: raw.to_string(),
          tika_part: String::new(),
          new_cursor: cursor.max(mef),
        };
      }
    } else {
      return FusedLineSplit {
        kind: LineBandKind::Mula,
        mula_part: raw.to_string(),
        tika_part: String::new(),
        new_cursor: cursor.max(mef),
      };
    }
  }

  // 2. Guard against splitting commentary lines that begin with explicit prose transition cues
  let trimmed_lead = raw.trim_start_matches(|c: char| " \"'‘“".contains(c));
  if trimmed_lead.starts_with("अथ ") {
    return FusedLineSplit {
      kind: LineBandKind::Tika,
      mula_part: String::new(),
      tika_part: raw.to_string(),
      new_cursor: cursor,
    };
  }

  // 3. Check if opening prefix (~40 SLP1 chars) aligns to Mūlam near cursor
  let pref_len = n.min(40);
  let (r0, ms0, _me0) = best_mula_match(
    &slp[..pref_len],
    mula_stream,
    cursor,
    cfg.mula_window_back,
    cfg.mula_window_fwd,
  );
  if r0 < cfg.fused_prefix_threshold {
    return FusedLineSplit {
      kind: LineBandKind::Tika,
      mula_part: String::new(),
      tika_part: raw.to_string(),
      new_cursor: cursor,
    };
  }

  // 4. Compute sequential 4-gram coverage along `slp` anchored to `ms0` (bounded drift)
  let lo = ms0.saturating_sub(50);
  let hi = (ms0 + n + 180).min(mula_stream.len());
  let sub = &mula_stream[lo..hi];
  let mut covered = vec![false; n];
  let mut m_pos_at = vec![ms0; n];
  let mut drift: isize = 0;

  for i in 0..n.saturating_sub(3) {
    let g = &slp[i..i + 4];
    let center = (ms0 + i) as isize + drift;
    let s_lo = ((center - 35).max(lo as isize) - lo as isize) as usize;
    let s_hi = ((center + 45).min(hi as isize).max(lo as isize) - lo as isize) as usize;
    if s_lo < s_hi && s_hi <= sub.len() {
      if let Some(rel_p) = sub[s_lo..s_hi].find(g) {
        let abs_p = lo + s_lo + rel_p;
        for j in i..i + 4 {
          covered[j] = true;
          if abs_p + 4 > m_pos_at[j] {
            m_pos_at[j] = abs_p + 4;
          }
        }
        let new_drift = abs_p as isize - (ms0 + i) as isize;
        if (new_drift - drift).abs() <= 18 {
          drift = new_drift.clamp(-45, 45);
        }
      }
    }
  }

  // 5. 1D maximum-prefix-sum (+1 covered, -1 uncovered)
  let mut score: isize = 0;
  let mut best_score: isize = 0;
  let mut best_k: usize = 0;
  for (i, &c) in covered.iter().enumerate() {
    score += if c { 1 } else { -1 };
    if score >= best_score {
      best_score = score;
      best_k = i + 1;
    }
  }

  if best_k < 12 || best_score < 8 {
    return FusedLineSplit {
      kind: LineBandKind::Tika,
      mula_part: String::new(),
      tika_part: raw.to_string(),
      new_cursor: cursor,
    };
  }
  let max_m_end = m_pos_at[..best_k].iter().copied().max().unwrap_or(cursor);
  if n - best_k < 22 {
    return FusedLineSplit {
      kind: LineBandKind::Mula,
      mula_part: raw.to_string(),
      tika_part: String::new(),
      new_cursor: cursor.max(max_m_end),
    };
  }
  let (r_after, _, me_after) = best_mula_match(&slp[best_k..], mula_stream, cursor.max(max_m_end), 200, 800);
  if r_after >= 0.42 {
    return FusedLineSplit {
      kind: LineBandKind::Mula,
      mula_part: raw.to_string(),
      tika_part: String::new(),
      new_cursor: cursor.max(me_after),
    };
  }
  let lead_cov = covered[..best_k.min(14)].iter().filter(|&&b| b).count();
  if lead_cov < 6 {
    return FusedLineSplit {
      kind: LineBandKind::Tika,
      mula_part: String::new(),
      tika_part: raw.to_string(),
      new_cursor: cursor,
    };
  }

  // 6. Map `best_k` back to UTF-8 char boundary in `raw`, snapping cleanly to nearby `।`/`॥`
  let mut byte_idx = idx_map.get(best_k).copied().unwrap_or(raw.len());
  // Walk back at most 6 chars to a word boundary if mid-word
  let chars_before: Vec<(usize, char)> = raw[..byte_idx].char_indices().collect();
  if let Some(&(_, prev_c)) = chars_before.last() {
    if is_dev_word_char(prev_c) {
      let mut walked = 0usize;
      let mut back_idx = byte_idx;
      for &(ci, ch) in chars_before.iter().rev() {
        if walked >= 6 {
          break;
        }
        if is_dev_word_char(ch) {
          back_idx = ci;
          walked += 1;
        } else {
          if " \t।॥\"'”’,;:".contains(ch) {
            byte_idx = back_idx;
          }
          break;
        }
      }
    }
  }

  // Snap to `।` or `॥` within +/- 5 chars of `byte_idx`
  let all_chars: Vec<(usize, char)> = raw.char_indices().collect();
  if let Some(pos_in_chars) = all_chars.iter().position(|&(bi, _)| bi >= byte_idx) {
    let mut snapped = None;
    for off in [0isize, -1, 1, -2, 2, -3, 3, -4, 4, -5, 5] {
      let ci = pos_in_chars as isize + off;
      if ci >= 0 && (ci as usize) < all_chars.len() {
        let idx_u = ci as usize;
        let ch = all_chars[idx_u].1;
        if ch == '।' || ch == '॥' {
          let mut next_u = idx_u + 1;
          while next_u < all_chars.len() && "।॥\"'”’ ".contains(all_chars[next_u].1) {
            next_u += 1;
          }
          snapped = Some(all_chars.get(next_u).map(|&(bi, _)| bi).unwrap_or(raw.len()));
          break;
        }
      }
    }
    if let Some(sb) = snapped {
      byte_idx = sb;
    }
  }

  let mp = raw[..byte_idx].trim().to_string();
  let tp = raw[byte_idx..].trim().to_string();
  let new_c = cursor.max(max_m_end);
  if tp.is_empty() {
    FusedLineSplit {
      kind: LineBandKind::Mula,
      mula_part: raw.to_string(),
      tika_part: String::new(),
      new_cursor: new_c,
    }
  } else if mp.is_empty() {
    FusedLineSplit {
      kind: LineBandKind::Tika,
      mula_part: String::new(),
      tika_part: raw.to_string(),
      new_cursor: cursor,
    }
  } else {
    FusedLineSplit {
      kind: LineBandKind::Fused,
      mula_part: mp,
      tika_part: tp,
      new_cursor: new_c,
    }
  }
}

/// One extracted printed page.
#[derive(Debug, Clone)]
pub struct ExtractedPage {
  pub page_num: usize,
  pub break_line: usize,
  pub mula_cluster_lo: usize,
  pub mula_cluster_hi: usize,
  pub mula_cursor_after: usize,
  pub mula_lines: Vec<(usize, String)>,
  pub tika_lines: Vec<(usize, String)>,
  pub footnote_lines: Vec<(usize, String)>,
}

/// Full result of [`extract_printed_edition_pages`].
#[derive(Debug, Clone)]
pub struct ExtractedEdition {
  pub pages: Vec<ExtractedPage>,
  pub continuous_tika: String,
  pub mula_cursor_final: usize,
  pub mula_stream_len: usize,
  pub fused_split_count: usize,
}

fn stream_pos_to_cluster(pos: usize, spans: &[(usize, usize)]) -> usize {
  if spans.is_empty() {
    return 0;
  }
  let mut lo = 0usize;
  let mut hi = spans.len() - 1;
  while lo < hi {
    let mid = (lo + hi) / 2;
    if spans[mid].1 <= pos {
      lo = mid + 1;
    } else {
      hi = mid;
    }
  }
  lo
}

fn build_mula_stream(host_mulas: &[String]) -> (String, Vec<(usize, usize)>) {
  let mut stream = String::new();
  let mut spans = Vec::with_capacity(host_mulas.len());
  for m in host_mulas {
    let start = stream.len();
    let s = norm_dev_to_slp1(m);
    stream.push_str(&s);
    spans.push((start, stream.len()));
  }
  (stream, spans)
}

fn has_commentary_cue(st: &str) -> bool {
  const CUES: &[&str] = &[
    "इत्यर्थः",
    "इति भावः",
    "इत्यभिप्रायः",
    "इत्यत्राह",
    "व्याचष्टे",
    "निराकरोति",
    "चोदयति",
    "परिहरति",
    "शङ्कते",
    "उपपादयति",
    "अथ ",
  ];
  CUES.iter().any(|c| st.contains(c))
}

fn join_tika_lines_with_spans(pages: &[ExtractedPage]) -> (String, Vec<(usize, usize, usize, usize, usize)>) {
  let mut chunks: Vec<String> = Vec::new();
  let mut spans: Vec<(usize, usize, usize, usize, usize)> = Vec::new(); // (start_b, end_b, page_num, c_lo, c_hi)
  let mut cur_len = 0usize;
  let re_trail_hyph = re_trail_dev_hyphen();

  for p in pages {
    for (_, st) in &p.tika_lines {
      let s = st.trim();
      if s.is_empty() {
        continue;
      }
      let join_hyphen = if let (Some(prev), Some(first_c)) = (chunks.last(), s.chars().next()) {
        re_trail_hyph.is_match(prev) && is_dev_word_char(first_c)
      } else {
        false
      };
      if join_hyphen {
        if let Some(prev) = chunks.last_mut() {
          let trimmed = re_trail_hyph.replace(prev, "").into_owned();
          let old_len = prev.len();
          let new_len = trimmed.len();
          *prev = trimmed;
          cur_len = cur_len.saturating_sub(old_len - new_len);
          if let Some(ls) = spans.last_mut() {
            ls.1 = cur_len;
          }
        }
      } else if !chunks.is_empty() {
        chunks.push("\n".to_string());
        cur_len += 1;
      }
      let start = cur_len;
      chunks.push(s.to_string());
      cur_len += s.len();
      spans.push((start, cur_len, p.page_num, p.mula_cluster_lo, p.mula_cluster_hi));
    }
  }
  (chunks.concat(), spans)
}

fn re_trail_dev_hyphen() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| Regex::new(r"[\u{0900}-\u{0963}]\s*[-–]\s*$").unwrap())
}

/// Extract pages, printed Mūlam bands, Sanskrit commentary (Ṭīkā) bands, and footnotes
/// from an OCR'd printed edition `source_text` (1-based `start_line..=end_line`),
/// tracking `host_mulas` monotonically to separate Mūlam from Ṭīkā and anchor every page.
pub fn extract_printed_edition_pages(
  source_text: &str,
  host_mulas: &[String],
  start_line: usize,
  end_line: Option<usize>,
  cfg: &PrintedEditionConfig,
) -> Result<ExtractedEdition> {
  let all_lines: Vec<&str> = source_text.lines().collect();
  if all_lines.is_empty() {
    return Ok(ExtractedEdition {
      pages: Vec::new(),
      continuous_tika: String::new(),
      mula_cursor_final: 0,
      mula_stream_len: 0,
      fused_split_count: 0,
    });
  }
  let s_line = start_line.max(1).min(all_lines.len());
  let e_line = end_line.unwrap_or(all_lines.len()).min(all_lines.len()).max(s_line);

  let hdr_re = if cfg.header_pattern.is_empty() {
    None
  } else {
    Some(Regex::new(&cfg.header_pattern).map_err(|e| MdError::msg(format!("invalid header_pattern: {e}")))?)
  };
  let extra_fn_re = match &cfg.extra_footnote_pattern {
    Some(pat) if !pat.is_empty() => {
      Some(Regex::new(pat).map_err(|e| MdError::msg(format!("invalid extra_footnote_pattern: {e}")))?)
    }
    _ => None,
  };

  // 1. Detect page breaks via running headers
  // tuple: (line_1based, is_hdr, raw_pnum_opt, m_start_byte)
  let mut raw_breaks: Vec<(usize, bool, Option<usize>, usize)> = vec![(s_line, false, Some(1), 0)];
  if let Some(ref re) = hdr_re {
    for idx in (s_line + 2)..=e_line {
      let raw = all_lines[idx - 1].trim();
      if raw.is_empty() || raw.chars().count() > 105 {
        continue;
      }
      if cfg.skip_header_keywords.iter().any(|k| raw.contains(k.as_str())) {
        continue;
      }
      if let Some(m) = re.find(raw) {
        let after = raw[m.end()..].trim_matches(|c: char| " .,-`'\"।०-९0-9ः:".contains(c));
        if after.chars().count() <= 4 {
          let mut pnum = None;
          for off in [-1isize, 1, 0, -2, 2] {
            let j = idx as isize + off;
            if j >= s_line as isize && j <= e_line as isize {
              let cand_s = if off == 0 { &raw[..m.start()] } else { all_lines[(j - 1) as usize] };
              if let Some(pn) = parse_page_num(cand_s, cfg.max_page_num) {
                pnum = Some(pn);
                break;
              }
            }
          }
          raw_breaks.push((idx, true, pnum, m.start()));
        }
      }
    }
  }

  // Assign monotonic page numbers
  let nb = raw_breaks.len();
  let mut anchors: Vec<(usize, usize)> = vec![(0, 1)];
  for i in 1..nb {
    if let Some(pn) = raw_breaks[i].2 {
      let (prev_i, prev_pn) = *anchors.last().unwrap();
      if pn > prev_pn && (pn - prev_pn) <= ((i - prev_i) * 3).max(4) {
        let spike = ((i + 1)..nb.min(i + 4)).any(|k| matches!(raw_breaks[k].2, Some(kp) if kp <= pn && kp > prev_pn));
        if !spike {
          anchors.push((i, pn));
        }
      }
    }
  }
  let mut assigned = vec![1usize; nb];
  for &(ai, apn) in &anchors {
    assigned[ai] = apn;
  }
  for w in anchors.windows(2) {
    let (i1, p1) = w[0];
    let (i2, p2) = w[1];
    if p2 - p1 == i2 - i1 {
      for k in (i1 + 1)..i2 {
        assigned[k] = p1 + (k - i1);
      }
    } else {
      let span_l = (raw_breaks[i2].0 - raw_breaks[i1].0).max(1) as f64;
      for k in (i1 + 1)..i2 {
        let frac = (raw_breaks[k].0 - raw_breaks[i1].0) as f64 / span_l;
        assigned[k] = (p1 as f64 + frac * (p2 - p1) as f64).round() as usize;
      }
    }
  }
  let (last_i, last_p) = *anchors.last().unwrap();
  for k in (last_i + 1)..nb {
    assigned[k] = last_p + (k - last_i);
  }

  // Slice raw pages (attaching fused pre-header footnote prefix to previous page)
  struct RawPage {
    page_num: usize,
    break_line: usize,
    lines: Vec<(usize, String)>,
  }
  let mut raw_pages: Vec<RawPage> = Vec::with_capacity(nb);
  for i in 0..nb {
    let (l_start, is_hdr, _, m_start) = raw_breaks[i];
    let l_end = if i + 1 < nb { raw_breaks[i + 1].0 - 1 } else { e_line };
    if i > 0 && is_hdr && m_start > 0 {
      let pref = all_lines[l_start - 1].trim()[..m_start].trim();
      if !pref.is_empty() {
        if let Some(prev) = raw_pages.last_mut() {
          prev.lines.push((l_start, pref.to_string()));
        }
      }
    }
    let content_start = if is_hdr { l_start + 1 } else { l_start };
    let mut p_lines = Vec::new();
    for j in content_start..=l_end {
      p_lines.push((j, all_lines[j - 1].to_string()));
    }
    raw_pages.push(RawPage {
      page_num: assigned[i],
      break_line: l_start,
      lines: p_lines,
    });
  }

  // 2. Track host Mūlam stream across pages
  let (mula_stream, cluster_spans) = build_mula_stream(host_mulas);
  let mut cursor = 0usize;
  let mut fused_split_count = 0usize;
  let mut pages: Vec<ExtractedPage> = Vec::with_capacity(raw_pages.len());
  let mut raw_cluster_spans: Vec<(usize, usize)> = Vec::with_capacity(raw_pages.len());
  let mut prev_end_c = 0usize;

  for rp in raw_pages {
    let (top_body, fn_lines) = if cfg.strip_footnotes {
      separate_page_footnotes(&rp.lines, extra_fn_re.as_ref())
    } else {
      (rp.lines, Vec::new())
    };

    let mut content_lines: Vec<(usize, String)> = Vec::new();
    for (idx_in_pg, (ln, raw)) in top_body.into_iter().enumerate() {
      let st = raw.trim();
      if idx_in_pg <= 2 && parse_page_num(st, cfg.max_page_num) == Some(rp.page_num) {
        continue;
      }
      if !st.is_empty() && !is_noise_line(st) {
        content_lines.push((ln, st.to_string()));
      }
    }

    let mut t_cur = cursor;
    let mut mula_end_idx: Option<usize> = None;
    let mut fused_at: Option<(usize, String, String, usize)> = None;

    for (ci, (_, st)) in content_lines.iter().enumerate() {
      let slp = norm_dev_to_slp1(st);
      if slp.len() < 8 {
        let (r, _, me) = best_mula_match(&slp, &mula_stream, t_cur, 350, 900);
        if r >= 0.55 {
          mula_end_idx = Some(ci);
          t_cur = t_cur.max(me);
        }
        continue;
      }
      let sp = split_fused_mula_tika_line(st, &mula_stream, t_cur, cfg);
      match sp.kind {
        LineBandKind::Mula => {
          mula_end_idx = Some(ci);
          t_cur = t_cur.max(sp.new_cursor);
        }
        LineBandKind::Fused => {
          mula_end_idx = Some(ci);
          t_cur = t_cur.max(sp.new_cursor);
          fused_at = Some((ci, sp.mula_part, sp.tika_part, sp.new_cursor));
          break;
        }
        LineBandKind::Tika => {
          let starts_quote = st.starts_with('"') || st.starts_with('“') || st.starts_with('\'');
          if (slp.len() >= 95 && !starts_quote && !st.contains('॥'))
            || (slp.len() >= 25 && has_commentary_cue(st))
          {
            break;
          }
          if let Some(me) = mula_end_idx {
            if ci > me + 12 {
              break;
            }
          } else if ci > 6 {
            break;
          }
        }
      }
    }

    let mut mula_lines = Vec::new();
    let mut tika_lines = Vec::new();
    let (c1, c2) = if let Some(end_i) = mula_end_idx {
      let ms = cursor;
      let me = t_cur;
      cursor = cursor.max(t_cur);
      for (ci, (ln, st)) in content_lines.into_iter().enumerate() {
        if ci < end_i {
          mula_lines.push((ln, st));
        } else if ci == end_i {
          if let Some((fi, ref mp, ref tp, _)) = fused_at {
            if fi == ci {
              mula_lines.push((ln, mp.clone()));
              tika_lines.push((ln, tp.clone()));
              fused_split_count += 1;
              continue;
            }
          }
          mula_lines.push((ln, st));
        } else {
          tika_lines.push((ln, st));
        }
      }
      let cl1 = stream_pos_to_cluster(ms, &cluster_spans);
      let cl2 = stream_pos_to_cluster(me.saturating_sub(1).max(ms), &cluster_spans);
      prev_end_c = cl2;
      (cl1, cl2)
    } else {
      tika_lines = content_lines;
      let c_cur = if cursor > 0 {
        stream_pos_to_cluster(cursor - 1, &cluster_spans)
      } else {
        prev_end_c
      };
      (c_cur.saturating_sub(1), c_cur)
    };

    raw_cluster_spans.push((c1, c2));
    pages.push(ExtractedPage {
      page_num: rp.page_num,
      break_line: rp.break_line,
      mula_cluster_lo: c1,
      mula_cluster_hi: c2,
      mula_cursor_after: cursor,
      mula_lines,
      tika_lines,
      footnote_lines: fn_lines
        .into_iter()
        .filter(|(_, s)| !s.trim().is_empty())
        .map(|(ln, s)| (ln, s.trim().to_string()))
        .collect(),
    });
  }

  // Smooth page cluster windows slightly (previous page's start .. current page's end)
  for i in 0..pages.len() {
    let (c1, c2) = raw_cluster_spans[i];
    let prev_c1 = if i > 0 { raw_cluster_spans[i - 1].0 } else { 0 };
    pages[i].mula_cluster_lo = prev_c1.min(c1);
    pages[i].mula_cluster_hi = c1.max(c2);
  }

  let (continuous_tika, _) = join_tika_lines_with_spans(&pages);
  Ok(ExtractedEdition {
    pages,
    continuous_tika,
    mula_cursor_final: cursor,
    mula_stream_len: mula_stream.len(),
    fused_split_count,
  })
}

// ============================================================================
// Quote-safe Sanskrit danda splitter + Sandhi-fused Pratīka + Viterbi DP Aligner
// ============================================================================

/// Split Sanskrit text into quote- and parenthesis-safe danda segments,
/// normalizing stray OCR ASCII `|` / `||` to `।` / `॥`.
pub fn split_quote_safe_danda_segments(text: &str) -> Vec<String> {
  let norm = text.replace("||", "॥").replace('|', "।");
  let mut segs: Vec<String> = Vec::new();
  let mut buf = String::new();
  let mut in_dquote = false;
  let mut in_curly = 0usize;
  let mut paren_depth = 0usize;

  let chars: Vec<char> = norm.chars().collect();
  let n = chars.len();
  let mut i = 0usize;

  while i < n {
    let ch = chars[i];
    match ch {
      '"' => {
        in_dquote = !in_dquote;
        buf.push(ch);
      }
      '“' => {
        in_curly += 1;
        buf.push(ch);
      }
      '”' => {
        in_curly = in_curly.saturating_sub(1);
        buf.push(ch);
      }
      '(' => {
        paren_depth += 1;
        buf.push(ch);
      }
      ')' => {
        paren_depth = paren_depth.saturating_sub(1);
        buf.push(ch);
      }
      '।' | '॥' => {
        buf.push(ch);
        // Consume trailing verse number + closing double-danda like "॥ १ ॥"
        if ch == '॥' {
          let mut j = i + 1;
          while j < n && chars[j].is_whitespace() {
            j += 1;
          }
          let d_start = j;
          while j < n && (chars[j].is_ascii_digit() || ('\u{0966}'..='\u{096F}').contains(&chars[j])) {
            j += 1;
          }
          if j > d_start {
            while j < n && chars[j].is_whitespace() {
              j += 1;
            }
            if j < n && chars[j] == '॥' {
              for &c in &chars[i + 1..=j] {
                buf.push(c);
              }
              i = j;
            }
          }
        }
        // Only split if not inside quotes or parens (or if quotes ran away > 220 chars)
        let inside = in_dquote || in_curly > 0 || paren_depth > 0;
        if !inside || buf.chars().count() > 260 {
          let t = buf.trim().to_string();
          if !t.is_empty() {
            segs.push(t);
          }
          buf.clear();
          if inside && buf.is_empty() {
            in_dquote = false;
            in_curly = 0;
            paren_depth = 0;
          }
        }
      }
      _ => buf.push(ch),
    }
    i += 1;
  }
  let tail = buf.trim().to_string();
  if !tail.is_empty() {
    segs.push(tail);
  }
  segs
}

/// Extracted pratīka candidate lists (in normalized SLP1) from a commentary sentence.
#[derive(Debug, Clone, Default)]
pub struct PratikaSignals {
  /// Pratīkas introduced by an explicit lead-in verb (`*माह`, `*त्राह`, `चोदयति`, `परिहरति`, `व्याचष्टे`, ...).
  pub leadin_pratika_groups: Vec<Vec<String>>,
  /// Pratīkas occurring right at the opening of the sentence (`<PRATĪKA> इति/इत्यादि`).
  pub opening_pratika_groups: Vec<Vec<String>>,
}

const STOP_PRATIKAS: &[&str] = &[
  "iti", "uktam", "spazwam", "BAva", "arTa", "ityarTa", "ityuktam", "ityAha", "cet", "tarhi",
  "yadvA", "na", "hi", "ca", "tu", "api", "eva",
];

fn is_stop_pratika(s: &str) -> bool {
  STOP_PRATIKAS.contains(&s)
}

/// Restore sandhi before `इति` / `इत्यादि` / `इत्यादिना` on a raw Devanāgarī pratīka,
/// returning deduplicated SLP1 candidate stems (e.g. `अस्येति` -> `asya`, `आत्मनीति` -> `Atmani`,
/// `अशेषजगदित्यादिना` -> `aSezajagad`, `aSezajagat`).
pub fn strip_iti_sandhi_candidates(raw_pratika: &str) -> Vec<String> {
  let s = norm_dev_to_slp1(raw_pratika);
  if s.is_empty() {
    return Vec::new();
  }
  let mut cands: Vec<String> = vec![s.clone()];
  const SUFFIXES: &[(&str, &[&str])] = &[
    ("ityAdinA", &[""]),
    ("ityAdi", &[""]),
    ("ityanena", &[""]),
    ("ityatra", &[""]),
    ("ityasya", &[""]),
    ("etyAdinA", &["a", "A"]),
    ("etyAdi", &["a", "A"]),
    ("ItyAdinA", &["i", "I"]),
    ("ItyAdi", &["i", "I"]),
    ("eti", &["a", "A"]),
    ("Iti", &["i", "I"]),
    ("iti", &[""]),
  ];
  for &(suf, reps) in SUFFIXES {
    if s.ends_with(suf) && s.len() > suf.len() + 1 {
      let base = &s[..s.len() - suf.len()];
      for &r in reps {
        let cand = format!("{base}{r}");
        if cand.ends_with('d') {
          cands.push(format!("{}t", &cand[..cand.len() - 1]));
        }
        if cand.ends_with('m') && cand.len() >= 4 {
          cands.push(cand[..cand.len() - 1].to_string());
        }
        if cand.ends_with('y') && cand.len() >= 4 {
          cands.push(format!("{}i", &cand[..cand.len() - 1]));
        }
        if cand.ends_with('o') && cand.len() >= 4 {
          cands.push(format!("{}a", &cand[..cand.len() - 1]));
        }
        cands.push(cand);
      }
      break;
    }
  }
  let snapshot = cands.clone();
  for base in snapshot {
    if base.ends_with('e') {
      cands.push(format!("{}a", &base[..base.len() - 1]));
      cands.push(format!("{}A", &base[..base.len() - 1]));
    }
    if base.ends_with('I') {
      cands.push(format!("{}i", &base[..base.len() - 1]));
    }
    if base.ends_with('y') {
      cands.push(format!("{}i", &base[..base.len() - 1]));
    }
    if base.ends_with('d') {
      cands.push(format!("{}t", &base[..base.len() - 1]));
    }
    if base.ends_with('o') {
      cands.push(format!("{}a", &base[..base.len() - 1]));
    }
    if base.ends_with('m') && base.len() >= 4 {
      cands.push(base[..base.len() - 1].to_string());
    }
  }
  let mut out = Vec::new();
  let mut seen = HashSet::new();
  for c in cands {
    if c.len() >= 2 && seen.insert(c.clone()) {
      out.push(c);
    }
  }
  out
}

const LEADIN_VERBS_PAT: &str = concat!(
  r"(?:[\u{0905}-\u{0939}]ाह|आह|चोदयति|परिहरति|शङ्कते|निराकरोति|निराक्रियते|व्याचष्टे|विवृणोति|विवृण्वन्|",
  r"दर्शयति|उपपादयति|सूचयति|प्रतिजानीते|निर्वहति|उपन्यस्यति|उपन्यस्यते|व्युदस्यति|",
  r"प्रपञ्चयति|उपसंहरति|विशिनष्टि|वदति|वदन्|ब्रूते|कथयति|अभिधत्ते|सङ्गृह्णाति|",
  r"स्मारयति|निरस्यति|क्षिपति|दूषयति|समाधत्ते|आशङ्कते|दृष्टान्तयति|प्रदर्शयति|",
  r"उदाहरति|योजयति|समन्वयति|निगमयति|अन्वेति|प्रतिपादयति|स्थापयति|समर्थयते|",
  r"निषेधति|प्रतिक्षिपति|खण्डयति|विशदयति|स्पष्टयति|निरूपयति|प्रस्तौति|उपक्रमते|",
  r"इत्यत्रोक्तम्|इति\s+शङ्कायाम्|उक्तम्)"
);

fn re_verb_fused() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| {
    Regex::new(&format!(
      r#"{LEADIN_VERBS_PAT}\s*[-–—:("'‘“]*\s*([^\s।॥;?!\n]+(?:\s+[^\s।॥;?!\n]+){{0,4}})\s*[।॥,;\)"'”’]*"#
    ))
    .unwrap()
  })
}

fn re_leadin_iti() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| {
    Regex::new(&format!(
      r#"{LEADIN_VERBS_PAT}\s*[-–—:("'‘“]*\s*([^।॥;?!\n]{{2,75}}?)\s*(?:इति|इत्यादि(?:ना)?|इत्यनेन|इत्येतत्|इत्यस्य|इत्यत्र)"#
    ))
    .unwrap()
  })
}

fn re_opening_phrase() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| {
    Regex::new(r#"^\s*[\("'‘“—–-]*\s*([^\s।॥;?!\n]+(?:\s+[^\s।॥;?!\n]+){0,3})"#).unwrap()
  })
}

fn re_opening_iti() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| {
    Regex::new(
      r#"^\s*[\("'‘“—–-]*\s*([^।॥;?!\n]{2,60}?)\s*(?:इति|इत्यादि(?:ना)?|इत्यनेन|इत्येतत्|इत्यत्र)\s*[।॥:\-–—\)]*"#,
    )
    .unwrap()
  })
}

fn re_iti_marker() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| Regex::new(r"(?:इति|इत्यादि|इत्यनेन|इत्यत्र|ेति|ीति|ेत्यादि|ीत्यादि|ित्यादि)").unwrap())
}

fn strip_non_dev_keep_space(s: &str) -> String {
  let mut out = String::with_capacity(s.len());
  for ch in s.chars() {
    if ('\u{0900}'..='\u{097F}').contains(&ch) || ch.is_whitespace() {
      out.push(ch);
    }
  }
  out.trim().to_string()
}

fn filter_cands(cands: Vec<String>) -> Vec<String> {
  let mut out = Vec::new();
  let mut seen = HashSet::new();
  for c in cands {
    if c.len() >= 3 && !is_stop_pratika(&c) && seen.insert(c.clone()) {
      out.push(c);
    }
  }
  out
}

/// Extract sandhi-restored lead-in and opening pratīka candidates from a Sanskrit commentary sentence.
pub fn extract_sanskrit_pratika_signals(seg_text: &str) -> PratikaSignals {
  let mut sig = PratikaSignals::default();

  for caps in re_verb_fused().captures_iter(seg_text) {
    let phrase = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
    if let Some(m_iti) = re_iti_marker().find(phrase) {
      let raw_p = strip_non_dev_keep_space(&phrase[..m_iti.end()]);
      let mut cands = strip_iti_sandhi_candidates(&raw_p);
      let words: Vec<&str> = raw_p.split_whitespace().collect();
      if words.len() >= 2 {
        cands.extend(strip_iti_sandhi_candidates(&format!("{} {}", words[0], words[1])));
        cands.extend(strip_iti_sandhi_candidates(words[0]));
        let last_cands = strip_iti_sandhi_candidates(words[words.len() - 1]);
        cands.extend(last_cands.into_iter().filter(|c| c.len() >= 6));
      }
      let filtered = filter_cands(cands);
      if !filtered.is_empty() {
        sig.leadin_pratika_groups.push(filtered);
      }
    }
  }

  for caps in re_leadin_iti().captures_iter(seg_text) {
    let raw_p = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
    let filtered = filter_cands(strip_iti_sandhi_candidates(raw_p));
    if !filtered.is_empty() {
      sig.leadin_pratika_groups.push(filtered);
    }
  }

  if let Some(caps) = re_opening_phrase().captures(seg_text) {
    let phrase = caps.get(1).map(|m| m.as_str()).unwrap_or("");
    if let Some(m_iti) = re_iti_marker().find(phrase) {
      let raw_p = strip_non_dev_keep_space(&phrase[..m_iti.end()]);
      let filtered = filter_cands(strip_iti_sandhi_candidates(&raw_p));
      if !filtered.is_empty() {
        sig.opening_pratika_groups.push(filtered);
      }
    }
  }

  if let Some(caps) = re_opening_iti().captures(seg_text) {
    let raw_p = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
    let filtered = filter_cands(strip_iti_sandhi_candidates(raw_p));
    if !filtered.is_empty() {
      sig.opening_pratika_groups.push(filtered);
    }
  }

  sig
}

fn match_pratika_to_cluster(cands: &[String], cluster_slp: &str) -> (f64, bool) {
  if cluster_slp.is_empty() {
    return (0.0, false);
  }
  let mut best = 0.0f64;
  let mut is_start = false;
  let opening = &cluster_slp[..cluster_slp.len().min(35)];

  for c in cands {
    let l = c.len();
    if l < 3 {
      continue;
    }
    if let Some(idx_op) = opening.find(c.as_str()) {
      if idx_op <= 6 {
        let sc = 0.85 + (l as f64 / 14.0).min(0.75);
        if sc > best {
          best = sc;
          is_start = true;
        }
        continue;
      }
    }
    let stem_len = if l >= 6 { (l - 2).max(4) } else { l };
    let stem = &c[..stem_len];
    if stem.len() >= 4 {
      if let Some(idx_s) = opening.find(stem) {
        if idx_s <= 6 {
          let sc = 0.90 + (stem.len() as f64 / 18.0).min(0.40);
          if sc > best {
            best = sc;
            is_start = true;
          }
          continue;
        }
      }
    }
    if l >= 5 && cluster_slp.contains(c.as_str()) {
      let sc = 0.55 + (l as f64 / 25.0).min(0.25);
      if sc > best {
        best = sc;
        is_start = false;
      }
    } else if stem.len() >= 5 && cluster_slp.contains(stem) {
      let sc = 0.45 + (stem.len() as f64 / 25.0).min(0.20);
      if sc > best {
        best = sc;
        is_start = false;
      }
    }
  }
  (best, is_start)
}

/// Result of [`align_printed_commentary_to_clusters`].
#[derive(Debug, Clone)]
pub struct PrintedAlignmentResult {
  pub segments: Vec<String>,
  pub assignments: Vec<usize>,
  pub by_cluster: BTreeMap<usize, Vec<String>>,
}

fn locate_span_info(byte_pos: usize, spans: &[(usize, usize, usize, usize, usize)]) -> (usize, usize, usize) {
  if spans.is_empty() {
    return (1, 0, 0);
  }
  let mut lo = 0usize;
  let mut hi = spans.len() - 1;
  while lo < hi {
    let mid = (lo + hi) / 2;
    if spans[mid].1 <= byte_pos {
      lo = mid + 1;
    } else {
      hi = mid;
    }
  }
  let (_, _, pnum, c_lo, c_hi) = spans[lo];
  (pnum, c_lo, c_hi)
}

fn ends_with_double_danda(s: &str) -> bool {
  let t = s.trim_end();
  if t.ends_with('॥') {
    return true;
  }
  false
}

/// Align extracted printed-edition commentary pages monotonically to `host_mulas`
/// via page-anchored sandhi-fused pratīka + 4-gram IDF Viterbi DP.
///
/// Optional `pin_first_before` pins all opening segments preceding the first segment containing
/// that substring (e.g. opening maṅgala ślokas before the first pratīka) to cluster `0`.
/// Optional `pin_last_from` pins all closing segments from the first segment containing that
/// substring (e.g. colophon verses) to the final cluster `host_mulas.len() - 1`.
pub fn align_printed_commentary_to_clusters(
  pages: &[ExtractedPage],
  host_mulas: &[String],
  pin_first_before: Option<&str>,
  pin_last_from: Option<&str>,
) -> PrintedAlignmentResult {
  let n_c = host_mulas.len();
  if n_c == 0 || pages.is_empty() {
    return PrintedAlignmentResult {
      segments: Vec::new(),
      assignments: Vec::new(),
      by_cluster: BTreeMap::new(),
    };
  }

  let (full_tika, spans) = join_tika_lines_with_spans(pages);
  let clean_norm = full_tika.replace("||", "॥").replace('|', "।");
  let raw_segs = split_quote_safe_danda_segments(&clean_norm);
  if raw_segs.is_empty() {
    return PrintedAlignmentResult {
      segments: Vec::new(),
      assignments: Vec::new(),
      by_cluster: BTreeMap::new(),
    };
  }

  struct SegInfo {
    text: String,
    slp1: String,
    c_lo: usize,
    c_hi: usize,
    sig: PratikaSignals,
    prev_dd: bool,
    starts_atha: bool,
  }

  let mut segs: Vec<SegInfo> = Vec::with_capacity(raw_segs.len());
  let mut search_pos = 0usize;
  for st in raw_segs {
    let idx = clean_norm[search_pos..]
      .find(&st)
      .map(|rel| search_pos + rel)
      .unwrap_or(search_pos);
    search_pos = (idx + st.len()).min(clean_norm.len());
    let (_, c_lo, c_hi) = locate_span_info(idx, &spans);
    let prev_dd = segs.last().map(|p| ends_with_double_danda(&p.text)).unwrap_or(false);
    let starts_atha = st.trim_start().starts_with("अथ ");
    let sig = extract_sanskrit_pratika_signals(&st);
    let slp1 = norm_dev_to_slp1(&st);
    segs.push(SegInfo {
      text: st,
      slp1,
      c_lo,
      c_hi,
      sig,
      prev_dd,
      starts_atha,
    });
  }

  let s_len = segs.len();
  let pin_first_end = pin_first_before
    .and_then(|kw| segs.iter().take(15).position(|s| s.text.contains(kw)))
    .unwrap_or(0);
  let pin_last_start = pin_last_from
    .and_then(|kw| {
      let lo = s_len.saturating_sub(30);
      segs[lo..].iter().rposition(|s| s.text.contains(kw)).map(|rel| lo + rel)
    })
    .unwrap_or(s_len);

  // Build host cluster SLP1 + 4-gram IDF index
  let cluster_slps: Vec<String> = host_mulas.iter().map(|m| norm_dev_to_slp1(m)).collect();
  let mut df: HashMap<&str, usize> = HashMap::new();
  let mut c_4grams: Vec<HashSet<&str>> = Vec::with_capacity(n_c);
  for s in &cluster_slps {
    let mut gs = HashSet::new();
    for i in 0..s.len().saturating_sub(3) {
      gs.insert(&s[i..i + 4]);
    }
    for &g in &gs {
      *df.entry(g).or_insert(0) += 1;
    }
    c_4grams.push(gs);
  }
  let idf: HashMap<&str, f64> = df
    .into_iter()
    .map(|(g, cnt)| (g, ((n_c + 1) as f64 / (cnt + 1) as f64).ln() + 1.0))
    .collect();

  // Compute monotonic search bands around each segment's page cluster window
  let mut bands: Vec<(usize, usize)> = Vec::with_capacity(s_len);
  for (i, seg) in segs.iter().enumerate() {
    if i < pin_first_end {
      bands.push((0, 0));
    } else if i >= pin_last_start {
      bands.push((n_c - 1, n_c - 1));
    } else {
      let blo = seg.c_lo.saturating_sub(12);
      let bhi = (seg.c_hi + 8).min(n_c - 1);
      bands.push((blo, bhi.max(blo)));
    }
  }
  for i in 1..s_len {
    let prev_lo = bands[i - 1].0;
    if bands[i].1 < prev_lo {
      bands[i].1 = prev_lo;
    }
    if bands[i].0 < prev_lo {
      bands[i].0 = prev_lo;
    }
    if bands[i].1 < bands[i].0 {
      bands[i].1 = bands[i].0;
    }
  }
  for i in (0..s_len.saturating_sub(1)).rev() {
    let next_hi = bands[i + 1].1;
    if bands[i].0 > next_hi {
      bands[i].0 = next_hi;
    }
    if bands[i].1 > next_hi {
      bands[i].1 = next_hi;
    }
  }

  let emission = |seg: &SegInfo, c_idx: usize| -> (f64, bool) {
    let c_slp = &cluster_slps[c_idx];
    let mut score = 0.0f64;
    let mut has_start_pratika = false;

    let mut best_lead = 0.0f64;
    let mut best_lead_start = false;
    for cands in &seg.sig.leadin_pratika_groups {
      let (sc, is_st) = match_pratika_to_cluster(cands, c_slp);
      if sc > best_lead {
        best_lead = sc;
        best_lead_start = is_st;
      }
    }
    if best_lead > 0.0 {
      if best_lead_start {
        score += 18.0 * best_lead;
        has_start_pratika = true;
      } else {
        score += 7.0 * best_lead;
      }
    }

    let mut best_op = 0.0f64;
    let mut best_op_start = false;
    for cands in &seg.sig.opening_pratika_groups {
      let (sc, is_st) = match_pratika_to_cluster(cands, c_slp);
      if sc > best_op {
        best_op = sc;
        best_op_start = is_st;
      }
    }
    if best_op > 0.0 {
      if best_op_start {
        score += 13.0 * best_op;
        has_start_pratika = true;
      } else {
        score += 5.5 * best_op;
      }
    }

    if seg.slp1.len() >= 8 && !c_4grams[c_idx].is_empty() {
      let mut sg: HashSet<&str> = HashSet::new();
      for k in 0..seg.slp1.len() - 3 {
        sg.insert(&seg.slp1[k..k + 4]);
      }
      let mut num = 0.0f64;
      let mut denom = 1e-6f64;
      for g in sg {
        let w = idf.get(g).copied().unwrap_or(1.0);
        denom += w;
        if c_4grams[c_idx].contains(g) {
          num += w;
        }
      }
      if num > 0.0 {
        score += 4.5 * (num / denom);
      }
    }

    if c_idx >= seg.c_lo && c_idx <= seg.c_hi {
      score += 1.2;
    } else if c_idx < seg.c_lo {
      score -= 0.6 * (seg.c_lo - c_idx) as f64;
    } else {
      score -= 0.8 * (c_idx - seg.c_hi) as f64;
    }

    (score, has_start_pratika)
  };

  // Monotonic Viterbi DP
  let mut dp_prev: HashMap<usize, f64> = HashMap::new();
  let mut backptr: Vec<HashMap<usize, usize>> = vec![HashMap::new(); s_len];

  for c in bands[0].0..=bands[0].1 {
    let (em, _) = emission(&segs[0], c);
    dp_prev.insert(c, em);
  }

  for i in 1..s_len {
    let (blo, bhi) = bands[i];
    let (p_lo, p_hi) = bands[i - 1];
    let mut dp_cur: HashMap<usize, f64> = HashMap::with_capacity(bhi - blo + 1);
    let seg = &segs[i];

    for c in blo..=bhi {
      let (em, has_sp) = emission(seg, c);
      let mut best_val = f64::NEG_INFINITY;
      let mut best_pc = p_lo;
      let max_pc = p_hi.min(c);
      for pc in p_lo..=max_pc {
        let pv = dp_prev.get(&pc).copied().unwrap_or(f64::NEG_INFINITY);
        let trans = if pc == c {
          if seg.prev_dd && seg.starts_atha {
            -2.5
          } else {
            0.0
          }
        } else {
          let jump = (c - pc - 1) as f64;
          if has_sp {
            0.5 - 0.15 * jump
          } else if seg.prev_dd && seg.starts_atha {
            0.2 - 0.35 * jump
          } else if seg.prev_dd {
            -1.6 - 0.35 * jump
          } else {
            -3.8 - 0.35 * jump
          }
        };
        let val = pv + trans + em;
        if val > best_val {
          best_val = val;
          best_pc = pc;
        }
      }
      dp_cur.insert(c, best_val);
      backptr[i].insert(c, best_pc);
    }
    dp_prev = dp_cur;
  }

  let (last_lo, last_hi) = bands[s_len - 1];
  let mut best_c = last_lo;
  let mut best_end_val = f64::NEG_INFINITY;
  for c in last_lo..=last_hi {
    let v = dp_prev.get(&c).copied().unwrap_or(f64::NEG_INFINITY);
    if v > best_end_val {
      best_end_val = v;
      best_c = c;
    }
  }

  let mut assignments = vec![0usize; s_len];
  let mut c = best_c;
  for i in (0..s_len).rev() {
    assignments[i] = c;
    if i > 0 {
      c = backptr[i].get(&c).copied().unwrap_or(c);
    }
  }

  let mut by_cluster: BTreeMap<usize, Vec<String>> = BTreeMap::new();
  let mut segments = Vec::with_capacity(s_len);
  for (i, seg) in segs.into_iter().enumerate() {
    by_cluster.entry(assignments[i]).or_default().push(seg.text.clone());
    segments.push(seg.text);
  }

  PrintedAlignmentResult {
    segments,
    assignments,
    by_cluster,
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn test_norm_dev_to_slp1_with_map() {
    let text = "अशेषचिदचिद्वस्तुशेषिणे शेषशायिने ।";
    let (slp, map) = norm_dev_to_slp1_with_map(text);
    assert_eq!(slp.len(), map.len());
    assert!(slp.starts_with("aSezacidacidvastuSeziRe"));
    assert_eq!(map[0], 0);
    // Every mapped offset must be a valid UTF-8 char boundary
    for &b in &map {
      assert!(text.is_char_boundary(b));
    }
  }

  #[test]
  fn test_split_fused_mula_tika_line() {
    let mula_stream = norm_dev_to_slp1(
      "अशेषजगद्धितानुशासनश्रुतिनिकरशिरसि समधिगतोऽयमर्थः जीवपरमात्मयाथात्म्यज्ञानपूर्वकवर्णाश्रमधर्मेतिकर्तव्यताकपरमपुरुषचरणयुगलध्यानार्चनप्रणामादिः",
    );
    let cfg = PrintedEditionConfig::default();

    let pure_mula = "अशेषजगद्धितानुशासनश्रुतिनिकरशिरसि समधिगतोऽयमर्थः ॥";
    let r1 = split_fused_mula_tika_line(pure_mula, &mula_stream, 0, &cfg);
    assert_eq!(r1.kind, LineBandKind::Mula);

    let fused = "अशेषजगद्धितानुशासनश्रुतिनिकरशिरसि समधिगतोऽयमर्थः ॥ ततोपि पक्षत्रयोपन्यास इति निर्वाहो वरम् । कस्यचिन्मतस्यार्थसिद्धत्वाद् अवान्तरविभागस्य कल्प्यत्वोपपत्तेः ।";
    let r2 = split_fused_mula_tika_line(fused, &mula_stream, 0, &cfg);
    assert_eq!(r2.kind, LineBandKind::Fused);
    assert!(r2.mula_part.contains("समधिगतोऽयमर्थः"));
    assert!(r2.tika_part.starts_with("ततोपि"));

    let pure_tika = "अथ प्रथमश्लोकार्थमीषद्विस्तरेण वदन् प्राकरणिकमर्थं प्रतिजानीते ।";
    let r3 = split_fused_mula_tika_line(pure_tika, &mula_stream, 0, &cfg);
    assert_eq!(r3.kind, LineBandKind::Tika);
  }

  #[test]
  fn test_separate_page_footnotes_preserves_sandwiched_hyphen_line() {
    let lines = vec![
      (1, "वेदार्थसंग्रहः".to_string()),
      (2, "अथ प्रथमश्लोकार्थमीषद्विस्तरेण वदन् प्रतिजानीते । समधिगतः".to_string()),
      (3, "१. अपार्थ-पा०".to_string()),
      (4, "सम्यगधिगतः, अनधीत-".to_string()),
      (5, "1. रामा. सु. ४२-३३.".to_string()),
      (6, "2. भार. १-१-२६.".to_string()),
    ];
    let (body, fns) = separate_page_footnotes(&lines, None);
    assert!(body.iter().any(|(_, s)| s.contains("सम्यगधिगतः, अनधीत-")));
    assert_eq!(fns.len(), 3);
    assert!(fns.iter().any(|(_, s)| s.contains("अपार्थ-पा०")));
  }

  #[test]
  fn test_extract_sanskrit_pratika_signals_sandhi_fused() {
    let s1 = "अथ घटकश्रुतिमाह य आत्मनीति ।";
    let sig1 = extract_sanskrit_pratika_signals(s1);
    assert!(!sig1.leadin_pratika_groups.is_empty());
    let flat1: Vec<&str> = sig1.leadin_pratika_groups.iter().flatten().map(|s| s.as_str()).collect();
    assert!(flat1.iter().any(|&c| c.contains("Atmani")), "got {flat1:?}");

    let s2 = "प्रथमं जीवात्मस्वरूपमाह जीवात्मेति ।";
    let sig2 = extract_sanskrit_pratika_signals(s2);
    let flat2: Vec<&str> = sig2.leadin_pratika_groups.iter().flatten().map(|s| s.as_str()).collect();
    assert!(flat2.iter().any(|&c| c == "jIvAtma"), "got {flat2:?}");

    let s3 = "तस्मान्न भवदुक्तस्योपायतेत्यत्राह अस्येति ।";
    let sig3 = extract_sanskrit_pratika_signals(s3);
    let flat3: Vec<&str> = sig3.leadin_pratika_groups.iter().flatten().map(|s| s.as_str()).collect();
    assert!(flat3.iter().any(|&c| c == "asya"), "got {flat3:?}");
  }

  #[test]
  fn test_end_to_end_extract_and_align() {
    let host_mulas = vec![
      "तत्त्वमसि । अयमात्मा ब्रह्म ।".to_string(),
      "य आत्मनि तिष्ठन्न् आत्मनोऽन्तरो यमात्मा न वेद ।".to_string(),
      "एष सर्वभूतान्तरात्मापहतपाप्मा दिव्यो देव एको नारायणः ।".to_string(),
    ];
    let src = "\
वेदार्थसंग्रहः
१
तत्त्वमसि । अयमात्मा ब्रह्म ।
उक्तार्थविषयाणि तानि वाक्यान्याह तत्त्वमसीति । षड्विधतात्पर्यलिङ्गोपेतत्वात् तत् प्रथममुक्तम् ।
१. पा० - अन्यथा
1. छा. उ. ६-९-४.
तात्पर्यदीपिकायुक्तः
२
य आत्मनि तिष्ठन्न् आत्मनोऽन्तरो यमात्मा न वेद ।
एष सर्वभूतान्तरात्मापहतपाप्मा दिव्यो देव एको नारायणः ।
अथ घटकश्रुतिमाह य आत्मनीति । देवताविशेषनिर्णयार्थमाह एष इति ।
2. सु. उ. ७.
";
    let cfg = PrintedEditionConfig {
      header_pattern: r"(?:वेदार्थसंग्रहः|तात्पर्यदीपिकायुक्तः)".to_string(),
      ..Default::default()
    };
    let extracted = extract_printed_edition_pages(src, &host_mulas, 1, None, &cfg).unwrap();
    assert_eq!(extracted.pages.len(), 2);
    assert_eq!(extracted.mula_cursor_final, extracted.mula_stream_len);

    let aligned = align_printed_commentary_to_clusters(&extracted.pages, &host_mulas, None, None);
    assert_eq!(aligned.by_cluster.len(), 3);
    assert!(aligned.by_cluster[&0].join(" ").contains("तत्त्वमसीति"));
    assert!(aligned.by_cluster[&1].join(" ").contains("आत्मनीति"));
    assert!(aligned.by_cluster[&2].join(" ").contains("एष इति"));
  }
}
