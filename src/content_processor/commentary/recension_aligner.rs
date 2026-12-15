//! Fast cross-script & cross-recension Sanskrit commentary/translation aligner.
//!
//! Provides:
//! - `transliterate_preserving_urls`: transliterates Indic prose across scripts while
//!   leaving `http(s)://...` URLs verbatim.
//! - Sorted 4-gram phonetic indexing (`norm_slp1_phonetic`, `make_4grams`, `set_dice`,
//!   `set_containment`) and two-stage monotonic DP (`align_chapters_monotonic` +
//!   `align_units_banded_dp` supporting `1:1`, `m:1`, and `1:k`).
//! - `merge_bilingual_quote_parva` / `merge_bilingual_quote_tree`: interleaves
//!   `> verse` + translation markdown trees (with near-use footnotes, summary,
//!   and colophon blocks) into `sarva-prastutiH` hosts.
//! - `merge_mula_commentary_dir`: interleaves a 1:1 `मूलम्` + `*-टीका` commentary
//!   tree into an unwrapped `sarva-prastutiH` tree, wrapping clusters in `सर्वाष् टीकाः`,
//!   inserting alternate `मूलम् (<recension>-पाठः)` only on genuine pāṭha diffs, and
//!   creating `अधिकः पाठः` clusters for extra verses.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use vidyut_lipi::{Lipika, Scheme as VScheme};

use crate::content_processor::details::common::{fast_top_level_details, FastDetailBlock};
use crate::error::{MdError, Result};

thread_local! {
  static LIPIKA: RefCell<Lipika> = RefCell::new(Lipika::new());
}

pub fn vidyut_scheme(id: &str) -> Option<VScheme> {
  Some(match id.to_lowercase().as_str() {
    "assamese" => VScheme::Assamese,
    "bengali" => VScheme::Bengali,
    "brahmi" => VScheme::Brahmi,
    "devanagari" => VScheme::Devanagari,
    "gujarati" => VScheme::Gujarati,
    "gurmukhi" => VScheme::Gurmukhi,
    "kannada" => VScheme::Kannada,
    "malayalam" => VScheme::Malayalam,
    "oriya" | "odia" => VScheme::Odia,
    "tamil" => VScheme::Tamil,
    "telugu" => VScheme::Telugu,
    "itrans" | "itrans_lowercase" => VScheme::Itrans,
    "slp1" | "slp1_accented" => VScheme::Slp1,
    "velthuis" => VScheme::Velthuis,
    "wx" => VScheme::Wx,
    "grantha" => VScheme::Grantha,
    "hk" | "hk_dravidian" => VScheme::HarvardKyoto,
    "iast" | "iast_iso_m" => VScheme::Iast,
    "iso" | "iso_vedic" => VScheme::Iso15919,
    _ => return None,
  })
}

fn lipi_transliterate(text: &str, from: VScheme, to: VScheme) -> String {
  LIPIKA.with(|l| l.borrow_mut().transliterate(text, from, to))
}

fn re_frontmatter() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| Regex::new(r"(?sm)\A(?:\+\+\+.*?\n\+\+\+|---.*?\n---)\s*").unwrap())
}

fn re_fn_def() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| Regex::new(r"^\[\^(\d+)\]:\s*(.*)$").unwrap())
}

fn re_fn_ref() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| Regex::new(r"\[\^(\d+)[}\]]").unwrap())
}

fn re_url() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| Regex::new(r"https?://[^\s\)\]>]+").unwrap())
}

fn re_verse_id() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| {
    Regex::new(r"(?m)(?:^\s*\d{8,9}[A-Za-z]?\s+|\s+[\d\u{0ce6}-\u{0cef}]+-[\d\u{0ce6}-\u{0cef}]+-[\d\u{0ce6}-\u{0cef}]+\s*$)").unwrap()
  })
}

fn re_speaker_deva() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| {
    Regex::new(r"^\s*(?:[\p{Devanagari}a-zA-Z\-–—]+\s+){0,3}[\p{Devanagari}]*(?:उवाच|ऊचुः|उचुः|ऊचतुः|आह)\s*[।॥\s—–\-]*").unwrap()
  })
}

fn re_strip_non_slp_letters() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| Regex::new(r"[^a-zA-Z]").unwrap())
}

fn re_gloss_or_fn() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| Regex::new(r"\+\+\+\([^)]*\)\+\+\+|\[\^[^\]]*[}\]]").unwrap())
}

fn split_frontmatter(text: &str) -> (&str, &str) {
  if let Some(m) = re_frontmatter().find(text) {
    (&text[..m.end()], &text[m.end()..])
  } else {
    ("", text)
  }
}

/// Transliterate `text` from `from_scheme` to `to_scheme` while preserving `http(s)://...` URLs verbatim.
pub fn transliterate_preserving_urls(text: &str, from_scheme: &str, to_scheme: &str) -> Result<String> {
  if from_scheme.eq_ignore_ascii_case(to_scheme) {
    return Ok(text.to_string());
  }
  let from = vidyut_scheme(from_scheme)
    .ok_or_else(|| MdError::msg(format!("unsupported source scheme: {from_scheme}")))?;
  let to = vidyut_scheme(to_scheme)
    .ok_or_else(|| MdError::msg(format!("unsupported target scheme: {to_scheme}")))?;

  let re = re_url();
  let mut out = String::with_capacity(text.len());
  let mut last = 0usize;
  for m in re.find_iter(text) {
    if m.start() > last {
      let seg = &text[last..m.start()];
      out.push_str(&lipi_transliterate(seg, from, to));
    }
    out.push_str(m.as_str());
    last = m.end();
  }
  if last < text.len() {
    out.push_str(&lipi_transliterate(&text[last..], from, to));
  }
  Ok(out.replace('\u{200c}', ""))
}

/// Normalize Devanagari text to phonetic SLP1 (ignoring punctuation, digits, glosses, and optionally leading speaker lines).
pub fn norm_slp1_phonetic(text: &str, strip_speaker: bool) -> String {
  let cleaned = re_gloss_or_fn().replace_all(text, "");
  let stripped = if strip_speaker {
    re_speaker_deva().replace(&cleaned, "")
  } else {
    cleaned
  };
  let slp = lipi_transliterate(&stripped, VScheme::Devanagari, VScheme::Slp1);
  let letters = re_strip_non_slp_letters().replace_all(&slp, "");
  let mut out = String::with_capacity(letters.len());
  for ch in letters.chars() {
    match ch {
      'N' | 'Y' | 'R' | 'n' | 'm' | 'M' => out.push('M'),
      _ => out.push(ch),
    }
  }
  out
}

pub fn make_4grams(s: &str) -> Vec<u32> {
  let bytes = s.as_bytes();
  let mut v = Vec::new();
  if bytes.len() < 4 {
    if !bytes.is_empty() {
      let mut h: u32 = 0;
      for &b in bytes {
        h = (h << 8) | (b as u32);
      }
      v.push(h);
    }
    return v;
  }
  v.reserve(bytes.len() - 3);
  for w in bytes.windows(4) {
    let h = ((w[0] as u32) << 24)
      | ((w[1] as u32) << 16)
      | ((w[2] as u32) << 8)
      | (w[3] as u32);
    v.push(h);
  }
  v.sort_unstable();
  v.dedup();
  v
}

pub fn sorted_intersection_count(a: &[u32], b: &[u32]) -> usize {
  let (mut i, mut j, mut cnt) = (0, 0, 0);
  while i < a.len() && j < b.len() {
    match a[i].cmp(&b[j]) {
      std::cmp::Ordering::Less => i += 1,
      std::cmp::Ordering::Greater => j += 1,
      std::cmp::Ordering::Equal => {
        cnt += 1;
        i += 1;
        j += 1;
      }
    }
  }
  cnt
}

pub fn set_dice(a: &[u32], b: &[u32]) -> f64 {
  if a.is_empty() || b.is_empty() {
    return 0.0;
  }
  let inter = sorted_intersection_count(a, b);
  (2.0 * inter as f64) / ((a.len() + b.len()) as f64)
}

pub fn set_containment(small_set: &[u32], big_set: &[u32]) -> f64 {
  if small_set.is_empty() || big_set.is_empty() {
    return 0.0;
  }
  let inter = sorted_intersection_count(small_set, big_set);
  inter as f64 / small_set.len() as f64
}

// ---------------------------------------------------------------------------
// Generic Two-Stage Monotonic DP
// ---------------------------------------------------------------------------

pub struct ChapterSig<'a> {
  pub full_4g: &'a [u32],
  pub open_4g: &'a [u32],
}

pub fn align_chapters_monotonic(src_chs: &[ChapterSig<'_>], tgt_chs: &[ChapterSig<'_>]) -> Vec<(usize, usize)> {
  let b_len = src_chs.len();
  let a_len = tgt_chs.len();
  if b_len == 0 || a_len == 0 {
    return vec![];
  }

  let mut df: HashMap<u32, usize> = HashMap::new();
  for tc in tgt_chs {
    for &g in tc.full_4g {
      *df.entry(g).or_insert(0) += 1;
    }
  }
  let max_df = if a_len >= 25 { std::cmp::max(18, (a_len * 45) / 100) } else { a_len + 1 };
  let idf_sq: HashMap<u32, f64> = df
    .into_iter()
    .filter(|&(_, cnt)| cnt <= max_df)
    .map(|(g, cnt)| {
      let w = ((a_len as f64 + 1.0) / (cnt as f64 + 0.5)).ln();
      (g, w * w)
    })
    .collect();

  let cos_sets = |s1: &[u32], s2: &[u32]| -> f64 {
    let mut dot = 0.0;
    let mut n1 = 0.0;
    let mut n2 = 0.0;
    for &g in s1 {
      if let Some(&w2) = idf_sq.get(&g) {
        n1 += w2;
      }
    }
    for &g in s2 {
      if let Some(&w2) = idf_sq.get(&g) {
        n2 += w2;
      }
    }
    let (mut i, mut j) = (0, 0);
    while i < s1.len() && j < s2.len() {
      match s1[i].cmp(&s2[j]) {
        std::cmp::Ordering::Less => i += 1,
        std::cmp::Ordering::Greater => j += 1,
        std::cmp::Ordering::Equal => {
          if let Some(&w2) = idf_sq.get(&s1[i]) {
            dot += w2;
          }
          i += 1;
          j += 1;
        }
      }
    }
    if dot <= 0.0 || n1 <= 0.0 || n2 <= 0.0 {
      0.0
    } else {
      dot / (n1.sqrt() * n2.sqrt())
    }
  };

  let merge_sorted = |vecs: &[&[u32]]| -> Vec<u32> {
    let mut out = Vec::new();
    for v in vecs {
      out.extend_from_slice(v);
    }
    out.sort_unstable();
    out.dedup();
    out
  };

  let band = std::cmp::max(30isize, (std::cmp::max(b_len, a_len) / 3) as isize);
  let mut sim = vec![vec![0.0f64; a_len]; b_len];
  for (bi, bc) in src_chs.iter().enumerate() {
    let exp_a = (bi as f64) * (a_len as f64) / (b_len as f64);
    for (ai, af) in tgt_chs.iter().enumerate() {
      if (ai as f64 - exp_a).abs() > band as f64 {
        continue;
      }
      let c_sim = cos_sets(bc.full_4g, af.full_4g);
      let o_sim = cos_sets(bc.open_4g, af.open_4g);
      let diag = 0.02 * (1.0 - ((bi as f64 / b_len as f64) - (ai as f64 / a_len as f64)).abs() / 0.15).max(0.0);
      sim[bi][ai] = c_sim + 0.35 * o_sim + diag;
    }
  }

  let neg = -1e9f64;
  let mut dp = vec![vec![neg; a_len + 1]; b_len + 1];
  let mut back = vec![vec![(0usize, 0usize, 0u8); a_len + 1]; b_len + 1];
  dp[0][0] = 0.0;

  for bi in 0..=b_len {
    for ai in 0..=a_len {
      let cur = dp[bi][ai];
      if cur <= neg / 2.0 {
        continue;
      }
      if ai < a_len {
        let v = cur - 0.04;
        if v > dp[bi][ai + 1] {
          dp[bi][ai + 1] = v;
          back[bi][ai + 1] = (bi, ai, 1);
        }
      }
      if bi < b_len {
        let v = cur - 0.25;
        if v > dp[bi + 1][ai] {
          dp[bi + 1][ai] = v;
          back[bi + 1][ai] = (bi, ai, 2);
        }
      }
      if bi < b_len && ai < a_len {
        let sc1 = sim[bi][ai];
        if sc1 >= 0.08 {
          let v = cur + sc1;
          if v > dp[bi + 1][ai + 1] {
            dp[bi + 1][ai + 1] = v;
            back[bi + 1][ai + 1] = (bi, ai, 3);
          }
          let mut comb_a = tgt_chs[ai].full_4g.to_vec();
          for k in 2..=4usize {
            if ai + k > a_len || sim[bi][ai + k - 1] < 0.05 {
              break;
            }
            comb_a = merge_sorted(&[&comb_a, tgt_chs[ai + k - 1].full_4g]);
            let sc_c = cos_sets(src_chs[bi].full_4g, &comb_a) + 0.015;
            let v = cur + sc_c + 0.2 * sim[bi][ai + k - 1];
            if v > dp[bi + 1][ai + k] {
              dp[bi + 1][ai + k] = v;
              back[bi + 1][ai + k] = (bi, ai, 3);
            }
          }
          let mut comb_b = src_chs[bi].full_4g.to_vec();
          for m in 2..=3usize {
            if bi + m > b_len || sim[bi + m - 1][ai] < 0.05 {
              break;
            }
            comb_b = merge_sorted(&[&comb_b, src_chs[bi + m - 1].full_4g]);
            let sc_c = cos_sets(&comb_b, tgt_chs[ai].full_4g) + 0.015;
            let v = cur + sc_c + 0.2 * sim[bi + m - 1][ai];
            if v > dp[bi + m][ai + 1] {
              dp[bi + m][ai + 1] = v;
              back[bi + m][ai + 1] = (bi, ai, 3);
            }
          }
        }
      }
    }
  }

  let mut ch_ranges = vec![(0usize, a_len.saturating_sub(1)); b_len];
  let mut cb = b_len;
  let mut ca = a_len;
  let mut mapped: Vec<(usize, usize, usize, usize)> = Vec::new();
  while cb > 0 || ca > 0 {
    let (pb, pa, op) = back[cb][ca];
    if op == 3 {
      mapped.push((pb, cb, pa, ca));
    }
    cb = pb;
    ca = pa;
  }
  mapped.reverse();
  for (pb, cb, pa, ca) in &mapped {
    for bi in *pb..*cb {
      ch_ranges[bi] = (*pa, (*ca).saturating_sub(1));
    }
  }
  for bi in 0..b_len {
    let has = mapped.iter().any(|(pb, cb, _, _)| bi >= *pb && bi < *cb);
    if !has {
      let exp = (bi * a_len) / b_len;
      ch_ranges[bi] = (exp.min(a_len - 1), exp.min(a_len - 1));
    }
  }
  ch_ranges
}

pub struct UnitSig<'a> {
  pub full_4g: &'a [u32],
  pub lines_4g: &'a [Vec<u32>],
}

fn score_unit_sigs(b: &UnitSig<'_>, a: &UnitSig<'_>) -> f64 {
  if b.full_4g.is_empty() || a.full_4g.is_empty() {
    return 0.0;
  }
  let d = set_dice(b.full_4g, a.full_4g);
  let mut best_line = set_containment(b.full_4g, a.full_4g).max(set_containment(a.full_4g, b.full_4g));
  for bl in b.lines_4g {
    best_line = best_line.max(set_containment(bl, a.full_4g));
  }
  0.65 * d + 0.35 * best_line
}

pub fn align_units_banded_dp(
  src_units: &[UnitSig<'_>],
  tgt_units: &[UnitSig<'_>],
  bounds: &[(usize, usize)],
) -> (Vec<(usize, usize, usize, usize, f64)>, usize) {
  let b_len = src_units.len();
  let a_len = tgt_units.len();
  if b_len == 0 || a_len == 0 {
    return (vec![], b_len);
  }

  let mut postings: HashMap<u32, Vec<usize>> = HashMap::new();
  for (ai, cl) in tgt_units.iter().enumerate() {
    for &g in cl.full_4g {
      postings.entry(g).or_default().push(ai);
    }
  }

  let mut cands_per_b: Vec<Vec<(usize, f64)>> = vec![Vec::new(); b_len];
  let mut hit_counts: HashMap<usize, usize> = HashMap::new();
  for (bi, bu) in src_units.iter().enumerate() {
    let (b_lo, b_hi) = bounds[bi];
    hit_counts.clear();
    for &g in bu.full_4g {
      if let Some(list) = postings.get(&g) {
        if list.len() > 400 {
          continue;
        }
        for &ai in list {
          if ai >= b_lo && ai <= b_hi {
            *hit_counts.entry(ai).or_insert(0) += 1;
          }
        }
      }
    }
    let mut scored: Vec<(usize, f64)> = Vec::new();
    for (&ai, &hits) in &hit_counts {
      if hits < 3 && bu.full_4g.len() >= 10 {
        continue;
      }
      let sc = score_unit_sigs(bu, &tgt_units[ai]);
      if sc >= 0.16 {
        scored.push((ai, sc));
      }
    }
    scored.sort_unstable_by_key(|x| x.0);
    cands_per_b[bi] = scored;
  }

  let neg = -1e9f64;
  struct Row {
    lo: usize,
    hi: usize,
    vals: Vec<f64>,
    back: Vec<(usize, usize, u8)>,
  }
  let mut rows: Vec<Row> = Vec::with_capacity(b_len + 1);
  for bi in 0..=b_len {
    let (lo, hi) = if bi == 0 {
      (0, bounds[0].1.min(a_len) + 1)
    } else if bi == b_len {
      let (l, h) = bounds[b_len - 1];
      (l, (h + 1).min(a_len))
    } else {
      let (l1, h1) = bounds[bi - 1];
      let (l2, h2) = bounds[bi];
      (l1.min(l2), (h1.max(h2) + 1).min(a_len))
    };
    let len = hi - lo + 1;
    rows.push(Row {
      lo,
      hi,
      vals: vec![neg; len],
      back: vec![(0, 0, 0); len],
    });
  }
  if rows[b_len].hi < a_len {
    let add = a_len - rows[b_len].hi;
    rows[b_len].hi = a_len;
    rows[b_len].vals.extend(std::iter::repeat(neg).take(add));
    rows[b_len].back.extend(std::iter::repeat((0, 0, 0)).take(add));
  }
  let r0_lo = rows[0].lo;
  rows[0].vals[0 - r0_lo] = 0.0;

  let set_dp = |rows: &mut [Row], bi: usize, ai: usize, val: f64, pb: usize, pa: usize, op: u8| {
    let r = &mut rows[bi];
    if ai >= r.lo && ai <= r.hi {
      let idx = ai - r.lo;
      if val > r.vals[idx] {
        r.vals[idx] = val;
        r.back[idx] = (pb, pa, op);
      }
    }
  };

  for bi in 0..=b_len {
    let r_lo = rows[bi].lo;
    let r_hi = rows[bi].hi;
    for ai in r_lo..r_hi {
      let cur = rows[bi].vals[ai - r_lo];
      if cur > neg / 2.0 {
        let nv = cur - 0.002;
        if nv > rows[bi].vals[ai + 1 - r_lo] {
          rows[bi].vals[ai + 1 - r_lo] = nv;
          rows[bi].back[ai + 1 - r_lo] = (bi, ai, 1);
        }
      }
    }
    if bi == b_len {
      break;
    }
    for ai in r_lo..=r_hi {
      let cur = rows[bi].vals[ai - r_lo];
      if cur > neg / 2.0 {
        set_dp(&mut rows, bi + 1, ai, cur - 0.25, bi, ai, 2);
      }
    }
    for &(ai, sc1) in &cands_per_b[bi] {
      if ai < r_lo || ai > r_hi {
        continue;
      }
      let cur = rows[bi].vals[ai - r_lo];
      if cur <= neg / 2.0 {
        continue;
      }
      set_dp(&mut rows, bi + 1, ai + 1, cur + sc1, bi, ai, 3);
      let mut comb_a = tgt_units[ai].full_4g.to_vec();
      for k in 2..=6usize {
        if ai + k > a_len || ai + k - 1 > bounds[bi].1 {
          break;
        }
        if score_unit_sigs(&src_units[bi], &tgt_units[ai + k - 1]) < 0.14 {
          break;
        }
        comb_a.extend_from_slice(tgt_units[ai + k - 1].full_4g);
        comb_a.sort_unstable();
        comb_a.dedup();
        let d = set_dice(src_units[bi].full_4g, &comb_a);
        let c = set_containment(src_units[bi].full_4g, &comb_a)
          .max(set_containment(&comb_a, src_units[bi].full_4g));
        let m_sc = 0.65 * d + 0.35 * c;
        if m_sc > sc1 + 0.01 {
          set_dp(&mut rows, bi + 1, ai + k, cur + m_sc + 0.02, bi, ai, 3);
        } else {
          break;
        }
      }
      let mut comb_b = src_units[bi].full_4g.to_vec();
      for m in 2..=8usize {
        if bi + m > b_len {
          break;
        }
        if score_unit_sigs(&src_units[bi + m - 1], &tgt_units[ai]) < 0.14 {
          break;
        }
        comb_b.extend_from_slice(src_units[bi + m - 1].full_4g);
        comb_b.sort_unstable();
        comb_b.dedup();
        let d = set_dice(&comb_b, tgt_units[ai].full_4g);
        let c = set_containment(&comb_b, tgt_units[ai].full_4g)
          .max(set_containment(tgt_units[ai].full_4g, &comb_b));
        let m_sc = 0.65 * d + 0.35 * c;
        if m_sc > sc1 + 0.01 {
          set_dp(&mut rows, bi + m, ai + 1, cur + m_sc + 0.02, bi, ai, 3);
        } else {
          break;
        }
      }
    }
  }

  let mut best_a = a_len;
  let mut best_val = neg;
  let r_last = &rows[b_len];
  for ai in r_last.lo..=r_last.hi {
    let v = r_last.vals[ai - r_last.lo];
    if v > best_val {
      best_val = v;
      best_a = ai;
    }
  }

  let mut steps: Vec<(usize, usize, usize, usize, f64)> = Vec::new();
  let mut skipped_b = 0usize;
  let mut cb = b_len;
  let mut ca = best_a;
  while cb > 0 || ca > 0 {
    let r = &rows[cb];
    let (pb, pa, op) = r.back[ca - r.lo];
    if op == 0 {
      break;
    }
    if op == 3 {
      let sc = score_unit_sigs(&src_units[pb], &tgt_units[pa]);
      steps.push((pb, cb, pa, ca, sc));
    } else if op == 2 {
      skipped_b += 1;
    }
    cb = pb;
    ca = pa;
  }
  steps.reverse();
  (steps, skipped_b)
}

// ---------------------------------------------------------------------------
// Bilingual Quote-Block Tree Merger (e.g., vyasaonline BM Ramesh -> sarva-prastutiH)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct BilingualQuoteMergeConfig {
  pub summary_title: String,
  pub saara_source_title: String,
  pub saara_dest_title: String,
  pub samapti_source_title: String,
  pub samapti_dest_title: String,
  pub skip_source_titles: Vec<String>,
  pub fn_prefix_base: String,
  pub source_script: String,
  pub dest_script: String,
  pub dry_run: bool,
}

impl Default for BilingualQuoteMergeConfig {
  fn default() -> Self {
    Self {
      summary_title: "BM Ramesh".to_string(),
      saara_source_title: "ಸಾರ".to_string(),
      saara_dest_title: "BM Ramesh - सारः".to_string(),
      samapti_source_title: "ಸಮಾಪ್ತಿ".to_string(),
      samapti_dest_title: "BM Ramesh (समाप्तिः)".to_string(),
      skip_source_titles: vec!["ಪ್ರವೇಶ".to_string()],
      fn_prefix_base: "bmr".to_string(),
      source_script: "kannada".to_string(),
      dest_script: "devanagari".to_string(),
      dry_run: false,
    }
  }
}

#[derive(Debug, Clone, Default)]
pub struct MergeStats {
  pub src_chapters: usize,
  pub tgt_files: usize,
  pub src_units: usize,
  pub matched_units: usize,
  pub skipped_units: usize,
  pub files_updated: usize,
}

#[derive(Clone, Debug)]
struct SrcUnit {
  sa_4g: Vec<u32>,
  sa_lines_4g: Vec<Vec<u32>>,
  trans_out: String,
}

#[derive(Clone, Debug)]
struct SrcChapter {
  saara_out: Option<String>,
  samapti_out: Option<String>,
  chapter_4g: Vec<u32>,
  opening_4g: Vec<u32>,
  units: Vec<SrcUnit>,
}

fn format_text_with_footnotes(
  text_src: &str,
  extra_q_fn_ids: &[String],
  fn_defs: &HashMap<String, String>,
  fn_prefix: &str,
  src_script: &str,
  dest_script: &str,
) -> String {
  let mut ordered_ids: Vec<String> = Vec::new();
  let mut seen: HashSet<String> = HashSet::new();
  for cap in re_fn_ref().captures_iter(text_src) {
    let id = cap[1].to_string();
    if seen.insert(id.clone()) {
      ordered_ids.push(id);
    }
  }
  let replaced = re_fn_ref().replace_all(text_src, |caps: &regex::Captures| {
    format!("[^{}_{}]", fn_prefix, &caps[1])
  });
  let mut out = transliterate_preserving_urls(replaced.trim(), src_script, dest_script)
    .unwrap_or_else(|_| replaced.trim().to_string());

  let mut extra_refs: Vec<String> = Vec::new();
  for qid in extra_q_fn_ids {
    if !seen.contains(qid) && fn_defs.contains_key(qid) {
      seen.insert(qid.clone());
      ordered_ids.push(qid.clone());
      extra_refs.push(format!("[^{}_{}]", fn_prefix, qid));
    }
  }
  if !extra_refs.is_empty() {
    if !out.is_empty() {
      out.push(' ');
    }
    out.push_str(&extra_refs.join(" "));
  }

  let mut defs_out: Vec<String> = Vec::new();
  for id in &ordered_ids {
    if let Some(def_src) = fn_defs.get(id) {
      let def_rep = re_fn_ref().replace_all(def_src.trim(), |caps: &regex::Captures| {
        format!("[^{}_{}]", fn_prefix, &caps[1])
      });
      let def_out = transliterate_preserving_urls(&def_rep, src_script, dest_script)
        .unwrap_or_else(|_| def_rep.to_string());
      if !def_out.trim().is_empty() {
        defs_out.push(format!("[^{}_{}]: {}", fn_prefix, id, def_out.trim()));
      }
    }
  }
  if !defs_out.is_empty() {
    out.push_str("\n\n");
    out.push_str(&defs_out.join("\n\n"));
  }
  out
}

fn parse_bilingual_quote_chapter(
  path: &Path,
  parva_num: usize,
  ch_seq: usize,
  cfg: &BilingualQuoteMergeConfig,
) -> Result<SrcChapter> {
  let raw = fs::read_to_string(path)?;
  let (_, body_all) = split_frontmatter(&raw);
  let ch_stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
  let ch_id: String = ch_stem.chars().take_while(|c| c.is_ascii_digit()).collect();
  let ch_id = if ch_id.is_empty() { format!("{:03}", ch_seq) } else { ch_id };
  let fn_prefix = format!("{}_{:02}_{}_{}", cfg.fn_prefix_base, parva_num, ch_id, ch_seq);

  let mut fn_defs: HashMap<String, String> = HashMap::new();
  let mut main_lines: Vec<&str> = Vec::new();
  let mut cur_fn_id: Option<String> = None;

  for line in body_all.lines() {
    let trimmed = line.trim_end();
    if let Some(cap) = re_fn_def().captures(trimmed) {
      cur_fn_id = Some(cap[1].to_string());
      fn_defs.insert(cap[1].to_string(), cap[2].trim().to_string());
    } else if let Some(ref fid) = cur_fn_id {
      if trimmed.is_empty() {
        continue;
      } else if trimmed.starts_with('<') || trimmed.starts_with('>') {
        cur_fn_id = None;
        main_lines.push(line);
      } else {
        let entry = fn_defs.get_mut(fid).unwrap();
        entry.push(' ');
        entry.push_str(trimmed.trim());
      }
    } else {
      main_lines.push(line);
    }
  }

  let main_text = main_lines.join("\n");
  let samapti_open = format!("<details><summary>{}</summary>", cfg.samapti_source_title);
  let fixed_main = if main_text.contains(&samapti_open)
    && main_text.matches("<details>").count() > main_text.matches("</details>").count()
  {
    format!("{}\n</details>", main_text)
  } else {
    main_text
  };

  let mut saara_src: Option<String> = None;
  let mut samapti_src: Option<String> = None;
  let mut verse_area_parts: Vec<String> = Vec::new();

  for (opt_blk, gs, ge) in fast_top_level_details(&fixed_main, false) {
    if let Some(blk) = opt_blk {
      let title = blk.title.as_str();
      let body_raw = &fixed_main[blk.body_start..blk.body_end];
      if cfg.skip_source_titles.iter().any(|s| s == title) {
        continue;
      } else if !cfg.saara_source_title.is_empty() && title == cfg.saara_source_title {
        let b = body_raw.trim();
        if !b.is_empty() {
          saara_src = Some(b.to_string());
        }
      } else if !cfg.samapti_source_title.is_empty() && title == cfg.samapti_source_title {
        let b = body_raw.trim();
        if !b.is_empty() {
          samapti_src = Some(b.to_string());
        }
      } else {
        verse_area_parts.push(fixed_main[blk.start..blk.end].to_string());
      }
    } else {
      let gap = &fixed_main[gs..ge];
      if !gap.trim().is_empty() {
        verse_area_parts.push(gap.to_string());
      }
    }
  }

  let verse_area = verse_area_parts.join("\n\n");
  let re_bori_line = Regex::new(r"^\s*\d{8,9}[A-Za-z]?(?:\s|$)").unwrap();
  let is_quote_line = |l: &str| -> bool {
    let ts = l.trim_start();
    ts.starts_with('>') || re_bori_line.is_match(ts)
  };

  let mut raw_blocks: Vec<(Vec<String>, Vec<String>)> = Vec::new();
  let lines: Vec<&str> = verse_area.lines().collect();
  let mut i = 0;
  while i < lines.len() {
    if is_quote_line(lines[i]) {
      let mut q_lines: Vec<String> = Vec::new();
      while i < lines.len() {
        if is_quote_line(lines[i]) {
          while i < lines.len() {
            let t = lines[i].trim();
            if t.is_empty() {
              break;
            }
            if t.starts_with('>') {
              let q = t.strip_prefix('>').unwrap_or("").trim();
              if q.is_empty() {
                i += 1;
                if !(i < lines.len() && lines[i].trim_start().starts_with('>')) {
                  break;
                }
                continue;
              }
              q_lines.push(q.to_string());
            } else {
              q_lines.push(t.to_string());
            }
            i += 1;
          }
        }
        let mut k = i;
        while k < lines.len() && lines[k].trim().is_empty() {
          k += 1;
        }
        if k < lines.len() && is_quote_line(lines[k]) {
          i = k;
          continue;
        }
        break;
      }
      let mut t_lines: Vec<String> = Vec::new();
      while i < lines.len() {
        if is_quote_line(lines[i]) {
          break;
        }
        t_lines.push(lines[i].to_string());
        i += 1;
      }
      raw_blocks.push((q_lines, t_lines));
    } else {
      if !lines[i].trim().is_empty() {
        if let Some(last) = raw_blocks.last_mut() {
          last.1.push(lines[i].to_string());
        }
      }
      i += 1;
    }
  }

  let src_vscheme = vidyut_scheme(&cfg.source_script)
    .ok_or_else(|| MdError::msg(format!("unsupported source script: {}", cfg.source_script)))?;

  let mut units: Vec<SrcUnit> = Vec::new();
  let mut ch_slp_all = String::new();
  let mut open_slp = String::new();

  for (u_idx, (q_lines, t_lines)) in raw_blocks.into_iter().enumerate() {
    let q_joined = q_lines.join("\n");
    let mut q_fn_ids: Vec<String> = Vec::new();
    for cap in re_fn_ref().captures_iter(&q_joined) {
      q_fn_ids.push(cap[1].to_string());
    }

    let mut sa_lines_4g: Vec<Vec<u32>> = Vec::new();
    let mut sa_slp_parts: Vec<String> = Vec::new();
    for ql in &q_lines {
      let no_id = re_verse_id().replace_all(ql, " ");
      let deva = if src_vscheme == VScheme::Devanagari {
        no_id.into_owned()
      } else {
        lipi_transliterate(&no_id, src_vscheme, VScheme::Devanagari)
      };
      let slp = norm_slp1_phonetic(&deva, true);
      if !slp.is_empty() {
        if slp.len() >= 10 {
          sa_lines_4g.push(make_4grams(&slp));
        }
        sa_slp_parts.push(slp);
      }
    }
    let sa_slp1 = sa_slp_parts.join("");
    let sa_4g = make_4grams(&sa_slp1);
    ch_slp_all.push_str(&sa_slp1);
    if u_idx < 3 {
      open_slp.push_str(&sa_slp1);
    }

    let t_raw = t_lines.join("\n").trim().to_string();
    let trans_out = if t_raw.is_empty() && q_fn_ids.is_empty() {
      String::new()
    } else {
      format_text_with_footnotes(
        &t_raw,
        &q_fn_ids,
        &fn_defs,
        &fn_prefix,
        &cfg.source_script,
        &cfg.dest_script,
      )
    };

    if !trans_out.trim().is_empty() || !sa_slp1.is_empty() {
      units.push(SrcUnit {
        sa_4g,
        sa_lines_4g,
        trans_out,
      });
    }
  }

  let saara_out = saara_src.map(|s| {
    format_text_with_footnotes(&s, &[], &fn_defs, &format!("{fn_prefix}_s"), &cfg.source_script, &cfg.dest_script)
  });
  let samapti_out = samapti_src.map(|s| {
    let lines: Vec<&str> = s.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
    let non_iti: Vec<&str> = lines.iter().copied().filter(|l| !l.starts_with("ಇತಿ ") && !l.starts_with("इति ")).collect();
    let chosen = if !non_iti.is_empty() { non_iti.join("  \n") } else { lines.join("  \n") };
    format_text_with_footnotes(&chosen, &[], &fn_defs, &format!("{fn_prefix}_e"), &cfg.source_script, &cfg.dest_script)
  });

  Ok(SrcChapter {
    saara_out,
    samapti_out,
    chapter_4g: make_4grams(&ch_slp_all),
    opening_4g: make_4grams(&open_slp),
    units,
  })
}

#[derive(Clone, Debug)]
struct TargetCluster {
  file_idx: usize,
  insert_pos: usize,
  inside_sarva: bool,
  sa_4g: Vec<u32>,
  sa_lines_4g: Vec<Vec<u32>>,
}

#[derive(Clone, Debug)]
struct TargetFile {
  path: PathBuf,
  raw: String,
  chapter_4g: Vec<u32>,
  opening_4g: Vec<u32>,
  top_sarva_insert_pos: Option<(usize, bool)>,
  samapti_insert_pos: Option<(usize, bool)>,
  cluster_indices: Vec<usize>,
}

fn find_inner_insert_offset(raw: &str, sarva_blk: &FastDetailBlock, target_summary_prefixes: &[&str]) -> usize {
  let body = &raw[sarva_blk.body_start..sarva_blk.body_end];
  for (opt_ib, gs, ge) in fast_top_level_details(body, true) {
    if let Some(ib) = opt_ib {
      let it = ib.title.as_str();
      for pfx in target_summary_prefixes {
        if it.starts_with(pfx) {
          return sarva_blk.body_start + ib.start;
        }
      }
    } else {
      let gap = &body[gs..ge];
      for pfx in target_summary_prefixes {
        let needle = format!("title=\"{pfx}");
        if let Some(pos) = gap.find(&needle) {
          if let Some(div_pos) = gap[..pos].rfind("<div") {
            return sarva_blk.body_start + gs + div_pos;
          }
        }
      }
    }
  }
  sarva_blk.body_end
}

fn extract_mula_scoring_text(raw: &str, sarva_blk: &FastDetailBlock) -> String {
  let body = &raw[sarva_blk.body_start..sarva_blk.body_end];
  let mut parts: Vec<String> = Vec::new();
  for (opt_ib, _, _) in fast_top_level_details(body, true) {
    if let Some(ib) = opt_ib {
      let it = ib.title.as_str();
      if it.starts_with("मूलम् (गोरक्षपुर") || it == "मूलम्" || it.starts_with("मूलम् (नील-कण्ठ") {
        parts.push(body[ib.body_start..ib.body_end].trim().to_string());
      }
    }
  }
  parts.join("\n")
}

fn extract_text_from_js_include_vp(raw_div: &str) -> String {
  if let Some(s_end) = raw_div.find("</summary>") {
    let rest = &raw_div[s_end + "</summary>".len()..];
    if let Some(d_end) = rest.rfind("</details>") {
      return rest[..d_end].trim().to_string();
    }
  }
  String::new()
}

fn parse_target_file(path: &Path, file_idx: usize, clusters_out: &mut Vec<TargetCluster>) -> Result<TargetFile> {
  let raw = fs::read_to_string(path)?;
  let (fm, body) = split_frontmatter(&raw);
  let fm_len = fm.len();

  let toks = fast_top_level_details(body, true);
  let mut top_sarva_insert_pos: Option<(usize, bool)> = None;
  let mut samapti_insert_pos: Option<(usize, bool)> = None;
  let mut pending_vachana = String::new();
  let mut first_cluster_pos: Option<usize> = None;
  let mut ch_slp_all = String::new();
  let mut open_slp = String::new();
  let mut cluster_indices: Vec<usize> = Vec::new();

  let abs_blk = |b: &FastDetailBlock| -> FastDetailBlock {
    FastDetailBlock {
      start: fm_len + b.start,
      end: fm_len + b.end,
      title: b.title.clone(),
      body_start: fm_len + b.body_start,
      body_end: fm_len + b.body_end,
    }
  };

  let push_cluster = |full_sa: &str,
                      ins: usize,
                      inside_sarva: bool,
                      clusters_out: &mut Vec<TargetCluster>,
                      cluster_indices: &mut Vec<usize>,
                      ch_slp_all: &mut String,
                      open_slp: &mut String| {
    let mut lines_4g = Vec::new();
    let mut slp_parts = Vec::new();
    for ln in full_sa.lines() {
      let slp = norm_slp1_phonetic(ln, true);
      if !slp.is_empty() {
        if slp.len() >= 10 {
          lines_4g.push(make_4grams(&slp));
        }
        slp_parts.push(slp);
      }
    }
    let sa_slp1 = slp_parts.join("");
    let sa_4g = make_4grams(&sa_slp1);
    ch_slp_all.push_str(&sa_slp1);
    if cluster_indices.len() < 3 {
      open_slp.push_str(&sa_slp1);
    }
    let cidx = clusters_out.len();
    clusters_out.push(TargetCluster {
      file_idx,
      insert_pos: ins,
      inside_sarva,
      sa_4g,
      sa_lines_4g: lines_4g,
    });
    cluster_indices.push(cidx);
  };

  let mut i = 0;
  while i < toks.len() {
    let (ref opt_b, gs, ge) = toks[i];
    if opt_b.is_none() {
      let g = &body[gs..ge];
      let abs_pos = fm_len + gs;
      if g.contains("class=\"js_include\"") && g.contains("विश्वास-प्रस्तुतिः") {
        let vp_txt = extract_text_from_js_include_vp(g);
        if first_cluster_pos.is_none() {
          first_cluster_pos = Some(abs_pos);
        }
        let mut j = i + 1;
        while j < toks.len() && toks[j].0.is_none() && body[toks[j].1..toks[j].2].trim().is_empty() {
          j += 1;
        }
        if j < toks.len() {
          if let Some(ref sb) = toks[j].0 {
            if sb.title == "सर्वाष् टीकाः" {
              let sblk = abs_blk(sb);
              let ins = find_inner_insert_offset(&raw, &sblk, &["मूलम्"]);
              let full_sa = if pending_vachana.is_empty() {
                vp_txt
              } else {
                format!("{pending_vachana}\n{vp_txt}")
              };
              pending_vachana.clear();
              push_cluster(&full_sa, ins, true, clusters_out, &mut cluster_indices, &mut ch_slp_all, &mut open_slp);
              i = j + 1;
              continue;
            }
          }
        }
      } else if !g.trim().is_empty() {
        pending_vachana.clear();
      }
      i += 1;
      continue;
    }

    let blk = abs_blk(opt_b.as_ref().unwrap());
    let title = blk.title.as_str();
    let blk_body = &raw[blk.body_start..blk.body_end];
    if title == "श्रावणम् (द्युगङ्गा)" {
      i += 1;
      continue;
    }
    if title == "सर्वाष् टीकाः"
      && first_cluster_pos.is_none()
      && (blk_body.contains("भागसूचना") || blk_body.contains("सूचना (हिन्दी)"))
    {
      top_sarva_insert_pos = Some((blk.body_end, true));
      i += 1;
      continue;
    }
    if title.starts_with("मूलम् (वचनम्)") || title.starts_with("मूलम् (वाचनम्)") {
      pending_vachana = blk_body.trim().to_string();
      i += 1;
      continue;
    }
    if title.starts_with("विश्वास-प्रस्तुति") {
      let mut j = i + 1;
      while j < toks.len() && toks[j].0.is_none() && body[toks[j].1..toks[j].2].trim().is_empty() {
        j += 1;
      }
      if j < toks.len() {
        if let Some(ref sb) = toks[j].0 {
          let sblk = abs_blk(sb);
          let st = sblk.title.as_str();
          let s_body = &raw[sblk.body_start..sblk.body_end];
          if st == "सर्वाष् टीकाः" {
            let is_vachana = (s_body.contains("<summary>मूलम् (वचनम्)")
              || s_body.contains("<summary>मूलम् (वाचनम्)"))
              && !s_body.contains("<summary>मूलम् (गोरक्षपुर")
              && !s_body.contains("<summary>मूलम्</summary>");
            let has_samapti = s_body.contains("<summary>मूलम् (समाप्तिः)");
            if has_samapti {
              let ins_sam = find_inner_insert_offset(&raw, &sblk, &["मूलम् (समाप्तिः)"]);
              samapti_insert_pos = Some((ins_sam, true));
            }
            let has_verse_mula = s_body.contains("<summary>मूलम् (गोरक्षपुर")
              || s_body.contains("<summary>मूलम्</summary>")
              || s_body.contains("<summary>मूलम् (नील-कण्ठ");
            if is_vachana {
              pending_vachana = blk_body.trim().to_string();
              i = j + 1;
              continue;
            }
            if has_samapti && !has_verse_mula {
              i = j + 1;
              continue;
            }
            if first_cluster_pos.is_none() {
              first_cluster_pos = Some(blk.start);
            }
            let mula_txt = extract_mula_scoring_text(&raw, &sblk);
            let core_txt = if mula_txt.is_empty() {
              blk_body.trim().to_string()
            } else {
              mula_txt
            };
            let full_sa = if pending_vachana.is_empty() {
              core_txt
            } else {
              format!("{pending_vachana}\n{core_txt}")
            };
            pending_vachana.clear();
            let ins = find_inner_insert_offset(&raw, &sblk, &["मूलम्"]);
            push_cluster(&full_sa, ins, true, clusters_out, &mut cluster_indices, &mut ch_slp_all, &mut open_slp);
            i = j + 1;
            continue;
          } else if st.starts_with("मूलम्") {
            if first_cluster_pos.is_none() {
              first_cluster_pos = Some(blk.start);
            }
            let core_txt = s_body.trim().to_string();
            let full_sa = if pending_vachana.is_empty() {
              core_txt
            } else {
              format!("{pending_vachana}\n{core_txt}")
            };
            pending_vachana.clear();
            push_cluster(&full_sa, sblk.start, false, clusters_out, &mut cluster_indices, &mut ch_slp_all, &mut open_slp);
            i = j + 1;
            continue;
          }
        }
      }
      if first_cluster_pos.is_none() {
        first_cluster_pos = Some(blk.start);
      }
      let core_txt = blk_body.trim().to_string();
      let full_sa = if pending_vachana.is_empty() {
        core_txt
      } else {
        format!("{pending_vachana}\n{core_txt}")
      };
      pending_vachana.clear();
      push_cluster(&full_sa, blk.end, false, clusters_out, &mut cluster_indices, &mut ch_slp_all, &mut open_slp);
      i += 1;
      continue;
    }
    if title == "सर्वाष् टीकाः"
      && (blk_body.contains("<summary>मूलम् (समाप्तिः)") || blk_body.contains("अनुवाद (हिन्दी - समाप्ति)"))
    {
      let ins = find_inner_insert_offset(&raw, &blk, &["मूलम् (समाप्तिः)"]);
      samapti_insert_pos = Some((ins, true));
    }
    i += 1;
  }

  if top_sarva_insert_pos.is_none() {
    if let Some(pos) = first_cluster_pos {
      top_sarva_insert_pos = Some((pos, false));
    }
  }
  if samapti_insert_pos.is_none() {
    samapti_insert_pos = Some((raw.len(), false));
  }

  Ok(TargetFile {
    path: path.to_path_buf(),
    raw,
    chapter_4g: make_4grams(&ch_slp_all),
    opening_4g: make_4grams(&open_slp),
    top_sarva_insert_pos,
    samapti_insert_pos,
    cluster_indices,
  })
}

fn is_special_subdir(rel: &Path) -> bool {
  const SPECIAL: &[&str] = &[
    "TIkA",
    "meta",
    "vishvAsaH",
    "01_bhUShaNam",
    "articles",
    "00",
    "02_dIdhiti-sheShaH",
  ];
  for comp in rel.components() {
    let s = comp.as_os_str().to_string_lossy();
    if SPECIAL.contains(&s.as_ref()) {
      return true;
    }
  }
  false
}

fn collect_md_files(dir: &Path, root: &Path, check_special: bool, out: &mut Vec<PathBuf>) -> Result<()> {
  let mut entries: Vec<PathBuf> = fs::read_dir(dir)?
    .filter_map(|e| e.ok().map(|x| x.path()))
    .collect();
  entries.sort();
  for p in entries {
    if p.is_dir() {
      if check_special {
        let rel = p.strip_prefix(root).unwrap_or(&p);
        if is_special_subdir(rel) {
          continue;
        }
      }
      collect_md_files(&p, root, check_special, out)?;
    } else if p.extension().and_then(|e| e.to_str()) == Some("md")
      && p.file_name().and_then(|n| n.to_str()) != Some("_index.md")
    {
      out.push(p);
    }
  }
  Ok(())
}

/// Merge a bilingual `> quote` + translation directory (parva) into a `sarva-prastutiH` target directory.
pub fn merge_bilingual_quote_parva(
  src_dir: &Path,
  target_dir: &Path,
  parva_num: usize,
  cfg: &BilingualQuoteMergeConfig,
) -> Result<MergeStats> {
  let mut b_paths: Vec<PathBuf> = Vec::new();
  collect_md_files(src_dir, src_dir, false, &mut b_paths)?;
  let src_chs: Vec<SrcChapter> = b_paths
    .iter()
    .enumerate()
    .map(|(i, p)| parse_bilingual_quote_chapter(p, parva_num, i + 1, cfg))
    .collect::<Result<Vec<_>>>()?;

  let mut a_paths: Vec<PathBuf> = Vec::new();
  collect_md_files(target_dir, target_dir, true, &mut a_paths)?;
  let mut tgt_clusters: Vec<TargetCluster> = Vec::new();
  let tgt_files: Vec<TargetFile> = a_paths
    .iter()
    .enumerate()
    .map(|(i, p)| parse_target_file(p, i, &mut tgt_clusters))
    .collect::<Result<Vec<_>>>()?;

  if src_chs.is_empty() || tgt_files.is_empty() {
    return Ok(MergeStats {
      src_chapters: src_chs.len(),
      tgt_files: tgt_files.len(),
      ..Default::default()
    });
  }

  let src_sigs: Vec<ChapterSig<'_>> = src_chs
    .iter()
    .map(|c| ChapterSig {
      full_4g: &c.chapter_4g,
      open_4g: &c.opening_4g,
    })
    .collect();
  let tgt_sigs: Vec<ChapterSig<'_>> = tgt_files
    .iter()
    .map(|f| ChapterSig {
      full_4g: &f.chapter_4g,
      open_4g: &f.opening_4g,
    })
    .collect();
  let ch_ranges = align_chapters_monotonic(&src_sigs, &tgt_sigs);

  let mut flat_b: Vec<(usize, &SrcUnit)> = Vec::new();
  for (bi, ch) in src_chs.iter().enumerate() {
    for u in &ch.units {
      flat_b.push((bi, u));
    }
  }
  let mut bounds: Vec<(usize, usize)> = Vec::with_capacity(flat_b.len());
  let a_len = tgt_clusters.len();
  for (bi, _) in &flat_b {
    let (c0, c1) = ch_ranges[*bi];
    let lo_ch = c0.saturating_sub(12);
    let hi_ch = (c1 + 12).min(tgt_files.len() - 1);
    let mut lo_a = a_len;
    let mut hi_a = 0usize;
    for ch_idx in lo_ch..=hi_ch {
      if let Some(&first) = tgt_files[ch_idx].cluster_indices.first() {
        lo_a = lo_a.min(first);
      }
      if let Some(&last) = tgt_files[ch_idx].cluster_indices.last() {
        hi_a = hi_a.max(last);
      }
    }
    if lo_a > hi_a {
      lo_a = 0;
      hi_a = a_len.saturating_sub(1);
    }
    bounds.push((lo_a, hi_a));
  }

  let src_unit_sigs: Vec<UnitSig<'_>> = flat_b
    .iter()
    .map(|(_, u)| UnitSig {
      full_4g: &u.sa_4g,
      lines_4g: &u.sa_lines_4g,
    })
    .collect();
  let tgt_unit_sigs: Vec<UnitSig<'_>> = tgt_clusters
    .iter()
    .map(|c| UnitSig {
      full_4g: &c.sa_4g,
      lines_4g: &c.sa_lines_4g,
    })
    .collect();
  let (steps, skipped_b) = align_units_banded_dp(&src_unit_sigs, &tgt_unit_sigs, &bounds);
  let matched_b: usize = steps.iter().map(|(pb, cb, _, _, _)| cb - pb).sum();

  let mut file_inserts: Vec<Vec<(usize, String)>> = vec![Vec::new(); tgt_files.len()];
  let mut ch_first_file: BTreeMap<usize, usize> = BTreeMap::new();
  let mut ch_last_file: BTreeMap<usize, usize> = BTreeMap::new();

  for (pb, cb, pa, _ca, _sc) in &steps {
    let f_idx = tgt_clusters[*pa].file_idx;
    for b_i in *pb..*cb {
      let b_ch = flat_b[b_i].0;
      ch_first_file.entry(b_ch).or_insert(f_idx);
      ch_last_file.insert(b_ch, f_idx);
    }
    let combined: Vec<&str> = (*pb..*cb)
      .map(|i| flat_b[i].1.trans_out.trim())
      .filter(|s| !s.is_empty())
      .collect();
    if combined.is_empty() {
      continue;
    }
    let body = combined.join("\n\n");
    let blk = format!("<details><summary>{}</summary>\n\n{}\n</details>", cfg.summary_title, body);
    let cl = &tgt_clusters[*pa];
    if cl.inside_sarva {
      file_inserts[f_idx].push((cl.insert_pos, format!("{blk}\n\n")));
    } else {
      file_inserts[f_idx].push((
        cl.insert_pos,
        format!("\n\n<details><summary>सर्वाष् टीकाः</summary>\n\n{blk}\n</details>"),
      ));
    }
  }

  let mut seen_top: HashSet<usize> = HashSet::new();
  let mut seen_end: HashSet<usize> = HashSet::new();
  for (bi, ch) in src_chs.iter().enumerate() {
    if !cfg.saara_dest_title.is_empty() {
      if let Some(ref saara) = ch.saara_out {
        let f_idx = ch_first_file.get(&bi).copied().unwrap_or(ch_ranges[bi].0);
        if let Some((pos, inside)) = tgt_files[f_idx].top_sarva_insert_pos {
          let blk = format!("<details><summary>{}</summary>\n\n{}\n</details>", cfg.saara_dest_title, saara.trim());
          if inside {
            file_inserts[f_idx].push((pos, format!("\n{blk}\n")));
          } else if seen_top.insert(f_idx) {
            file_inserts[f_idx].push((pos, format!("<details><summary>सर्वाष् टीकाः</summary>\n\n{blk}\n</details>\n\n")));
          }
        }
      }
    }
    if !cfg.samapti_dest_title.is_empty() {
      if let Some(ref sam) = ch.samapti_out {
        let f_idx = ch_last_file.get(&bi).copied().unwrap_or(ch_ranges[bi].1);
        if let Some((pos, inside)) = tgt_files[f_idx].samapti_insert_pos {
          let blk = format!("<details><summary>{}</summary>\n\n{}\n</details>", cfg.samapti_dest_title, sam.trim());
          if inside {
            file_inserts[f_idx].push((pos, format!("{blk}\n\n")));
          } else if seen_end.insert(f_idx) {
            file_inserts[f_idx].push((pos, format!("\n\n<details><summary>सर्वाष् टीकाः</summary>\n\n{blk}\n</details>\n")));
          }
        }
      }
    }
  }

  let marker = format!("<summary>{}</summary>", cfg.summary_title);
  let mut files_updated = 0usize;
  for (f_idx, mut ins_list) in file_inserts.into_iter().enumerate() {
    if ins_list.is_empty() {
      continue;
    }
    let af = &tgt_files[f_idx];
    if af.raw.contains(&marker) {
      continue;
    }
    ins_list.sort_by(|a, b| b.0.cmp(&a.0));
    let mut updated = af.raw.clone();
    for (pos, txt) in ins_list {
      updated.insert_str(pos, &txt);
    }
    if updated != af.raw {
      files_updated += 1;
      if !cfg.dry_run {
        fs::write(&af.path, updated)?;
      }
    }
  }

  Ok(MergeStats {
    src_chapters: src_chs.len(),
    tgt_files: tgt_files.len(),
    src_units: flat_b.len(),
    matched_units: matched_b,
    skipped_units: skipped_b,
    files_updated,
  })
}

/// Merge paired numbered subdirectories across `src_root` and `target_root` in parallel.
pub fn merge_bilingual_quote_tree(
  src_root: &Path,
  target_root: &Path,
  cfg: &BilingualQuoteMergeConfig,
) -> Result<MergeStats> {
  let numbered_dirs = |dir: &Path| -> Result<Vec<(usize, PathBuf)>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir)? {
      let p = entry?.path();
      if p.is_dir() {
        if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
          let digits: String = name.chars().take_while(|c| c.is_ascii_digit()).collect();
          if let Ok(n) = digits.parse::<usize>() {
            out.push((n, p));
          }
        }
      }
    }
    out.sort_by_key(|x| x.0);
    Ok(out)
  };

  let src_dirs = numbered_dirs(src_root)?;
  let tgt_dirs = numbered_dirs(target_root)?;
  let tgt_map: HashMap<usize, PathBuf> = tgt_dirs.into_iter().collect();

  let pairs: Vec<(usize, PathBuf, PathBuf)> = src_dirs
    .into_iter()
    .filter_map(|(n, sp)| tgt_map.get(&n).map(|tp| (n, sp, tp.clone())))
    .collect();

  let mut total = MergeStats::default();
  let mut per_parva: Vec<Result<MergeStats>> = Vec::new();
  std::thread::scope(|s| {
    let handles: Vec<_> = pairs
      .iter()
      .map(|(n, sp, tp)| s.spawn(move || merge_bilingual_quote_parva(sp, tp, *n, cfg)))
      .collect();
    for h in handles {
      per_parva.push(h.join().unwrap());
    }
  });
  for r in per_parva {
    let st = r?;
    total.src_chapters += st.src_chapters;
    total.tgt_files += st.tgt_files;
    total.src_units += st.src_units;
    total.matched_units += st.matched_units;
    total.skipped_units += st.skipped_units;
    total.files_updated += st.files_updated;
  }
  Ok(total)
}

// ---------------------------------------------------------------------------
// 1:1 Mula+Commentary Directory Merger (e.g., Nilakantha -> sarva-prastutiH)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct MulaCommentaryMergeConfig {
  pub mula_alt_title: String,
  pub extra_vp_title: String,
  pub comm_title: String,
  pub wrapper_title: String,
  pub dry_run: bool,
}

impl Default for MulaCommentaryMergeConfig {
  fn default() -> Self {
    Self {
      mula_alt_title: "मूलम् (नील-कण्ठ-पाठः)".to_string(),
      extra_vp_title: "विश्वास-प्रस्तुतिः - अधिकः पाठः (नील-कण्ठ-पाठः)".to_string(),
      comm_title: "नील-कण्ठ–चतुर्-धरः".to_string(),
      wrapper_title: "सर्वाष् टीकाः".to_string(),
      dry_run: false,
    }
  }
}

#[derive(Debug, Clone, Default)]
pub struct MulaCommentaryStats {
  pub files_processed: usize,
  pub comm_units: usize,
  pub comm_matched: usize,
  pub mula_diffs: usize,
  pub extra_clusters: usize,
}

#[derive(Clone, Debug)]
struct HvCluster {
  vp_raw: String,
  mula_raw: String,
  mula_strict: String,
  mula_4g: Vec<u32>,
  lines_4g: Vec<Vec<u32>>,
  comm_mula_blocks: Vec<String>,
  comm_blocks: Vec<String>,
}

#[derive(Clone, Debug)]
struct NkUnit {
  mula_raw: String,
  mula_slp1: String,
  mula_strict: String,
  mula_4g: Vec<u32>,
  lines_4g: Vec<Vec<u32>>,
  comm_raw: String,
}

fn parse_nk_chapter(path: &Path) -> Result<Vec<NkUnit>> {
  let raw = fs::read_to_string(path)?;
  let (_, body) = split_frontmatter(&raw);
  let pieces = fast_top_level_details(body, true);
  let mut pairs: Vec<(String, String)> = Vec::new();
  for (opt_blk, _, _) in pieces {
    let Some(blk) = opt_blk else { continue };
    let t = blk.title.as_str();
    let b_raw = body[blk.body_start..blk.body_end].trim().to_string();
    if t.starts_with("मूलम्") {
      pairs.push((b_raw, String::new()));
    } else if let Some(last) = pairs.last_mut() {
      if !b_raw.is_empty() {
        if !last.1.is_empty() {
          last.1.push_str("\n\n");
        }
        last.1.push_str(&b_raw);
      }
    }
  }
  let mut units = Vec::new();
  for (m_raw, c_raw) in pairs {
    if m_raw.is_empty() {
      continue;
    }
    let mut lines_4g = Vec::new();
    let mut slp_parts = Vec::new();
    for ln in m_raw.lines() {
      let slp = norm_slp1_phonetic(ln, true);
      if !slp.is_empty() {
        if slp.len() >= 10 {
          lines_4g.push(make_4grams(&slp));
        }
        slp_parts.push(slp);
      }
    }
    let slp1 = slp_parts.join("");
    units.push(NkUnit {
      mula_strict: norm_slp1_phonetic(&m_raw, false),
      mula_raw: m_raw,
      mula_4g: make_4grams(&slp1),
      mula_slp1: slp1,
      lines_4g,
      comm_raw: c_raw,
    });
  }
  Ok(units)
}

fn parse_unwrapped_sarva_chapter(path: &Path) -> Result<(String, Vec<HvCluster>)> {
  let raw = fs::read_to_string(path)?;
  let (fm, body) = split_frontmatter(&raw);
  let pieces = fast_top_level_details(body, true);

  let mut blks: Vec<FastDetailBlock> = Vec::new();
  for (opt_blk, _, _) in pieces {
    if let Some(blk) = opt_blk {
      blks.push(blk);
    }
  }

  let mut clusters = Vec::new();
  let mut i = 0;
  while i < blks.len() {
    let t = blks[i].title.as_str();
    if t.starts_with("विश्वास-प्रस्तुति") {
      let vp_raw = body[blks[i].body_start..blks[i].body_end].trim().to_string();
      let mut mula_raw = vp_raw.clone();
      if i + 1 < blks.len() && blks[i + 1].title.starts_with("मूलम्") {
        mula_raw = body[blks[i + 1].body_start..blks[i + 1].body_end].trim().to_string();
        i += 2;
      } else {
        i += 1;
      }
      let mut lines_4g = Vec::new();
      let mut slp_parts = Vec::new();
      for ln in mula_raw.lines() {
        let slp = norm_slp1_phonetic(ln, true);
        if !slp.is_empty() {
          if slp.len() >= 10 {
            lines_4g.push(make_4grams(&slp));
          }
          slp_parts.push(slp);
        }
      }
      let slp1 = slp_parts.join("");
      clusters.push(HvCluster {
        vp_raw,
        mula_strict: norm_slp1_phonetic(&mula_raw, false),
        mula_raw,
        mula_4g: make_4grams(&slp1),
        lines_4g,
        comm_mula_blocks: Vec::new(),
        comm_blocks: Vec::new(),
      });
    } else {
      i += 1;
    }
  }
  Ok((fm.to_string(), clusters))
}

fn align_nk_to_clusters(nk_units: &[NkUnit], clusters: &mut Vec<HvCluster>) -> (usize, usize, usize) {
  let n_len = nk_units.len();
  let c_len = clusters.len();
  if n_len == 0 || c_len == 0 {
    return (0, 0, n_len);
  }

  let nk_sigs: Vec<UnitSig<'_>> = nk_units
    .iter()
    .map(|u| UnitSig {
      full_4g: &u.mula_4g,
      lines_4g: &u.lines_4g,
    })
    .collect();
  let cl_sigs: Vec<UnitSig<'_>> = clusters
    .iter()
    .map(|c| UnitSig {
      full_4g: &c.mula_4g,
      lines_4g: &c.lines_4g,
    })
    .collect();
  let bounds = vec![(0, c_len - 1); n_len];
  let (steps, _) = align_units_banded_dp(&nk_sigs, &cl_sigs, &bounds);

  // Determine matched NK indices vs extra NK indices
  let mut matched_flags = vec![false; n_len];
  let mut matched_nk = 0usize;
  let mut patha_diffs = 0usize;
  let mut last_matched_c = 0usize;
  let mut extra_pos_for_nk: Vec<(usize, usize)> = Vec::new();

  // Map each nk index to the cluster position if skipped
  let mut step_idx = 0usize;
  let mut ni = 0usize;
  while ni < n_len {
    if step_idx < steps.len() && steps[step_idx].0 == ni {
      let (pn, cn, pc, cc, _sc) = steps[step_idx];
      for k in pn..cn {
        matched_flags[k] = true;
      }
      matched_nk += cn - pn;
      let nk_mula_joined: Vec<&str> = (pn..cn).map(|i| nk_units[i].mula_raw.as_str()).collect();
      let nk_mula_cat = nk_mula_joined.join("\n\n");
      let cl_mula_cat: Vec<&str> = (pc..cc).map(|j| clusters[j].mula_strict.as_str()).collect();
      let cl_strict = cl_mula_cat.join("");
      let nk_strict = norm_slp1_phonetic(&nk_mula_cat, false);
      if nk_strict != cl_strict && !nk_strict.is_empty() {
        patha_diffs += 1;
        clusters[pc].comm_mula_blocks.push(nk_mula_cat);
      }
      let nk_comms: Vec<&str> = (pn..cn)
        .map(|i| nk_units[i].comm_raw.trim())
        .filter(|s| !s.is_empty())
        .collect();
      if !nk_comms.is_empty() {
        clusters[pc].comm_blocks.push(nk_comms.join("\n\n"));
      }
      last_matched_c = cc;
      ni = cn;
      step_idx += 1;
    } else {
      extra_pos_for_nk.push((ni, last_matched_c));
      ni += 1;
    }
  }

  let extra_nk = extra_pos_for_nk.len();
  extra_pos_for_nk.sort_by(|a, b| b.1.cmp(&a.1));
  for (n_idx, pos) in extra_pos_for_nk {
    let nu = &nk_units[n_idx];
    let ecl = HvCluster {
      vp_raw: nu.mula_raw.clone(),
      mula_raw: String::new(),
      mula_strict: nu.mula_strict.clone(),
      mula_4g: nu.mula_4g.clone(),
      lines_4g: nu.lines_4g.clone(),
      comm_mula_blocks: vec![nu.mula_raw.clone()],
      comm_blocks: if nu.comm_raw.trim().is_empty() {
        vec![]
      } else {
        vec![nu.comm_raw.trim().to_string()]
      },
    };
    clusters.insert(pos, ecl);
  }

  (matched_nk, patha_diffs, extra_nk)
}

/// Merge 1:1 chapter files from `comm_dir` into `sarva_dir`, wrapping clusters in `सर्वाष् टीकाः`.
pub fn merge_mula_commentary_dir(
  sarva_dir: &Path,
  comm_dir: &Path,
  cfg: &MulaCommentaryMergeConfig,
) -> Result<MulaCommentaryStats> {
  let mut sp_files: Vec<PathBuf> = Vec::new();
  collect_md_files(sarva_dir, sarva_dir, false, &mut sp_files)?;
  let mut nk_files: Vec<PathBuf> = Vec::new();
  collect_md_files(comm_dir, comm_dir, false, &mut nk_files)?;

  if sp_files.len() != nk_files.len() {
    return Err(MdError::msg(format!(
      "file count mismatch: sarva={} vs comm={}",
      sp_files.len(),
      nk_files.len()
    )));
  }

  let mut stats = MulaCommentaryStats::default();
  for (sp, nkp) in sp_files.iter().zip(nk_files.iter()) {
    let (fm, mut clusters) = parse_unwrapped_sarva_chapter(sp)?;
    let nk_units = parse_nk_chapter(nkp)?;
    stats.comm_units += nk_units.len();
    let (m, d, e) = align_nk_to_clusters(&nk_units, &mut clusters);
    stats.comm_matched += m;
    stats.mula_diffs += d;
    stats.extra_clusters += e;
    stats.files_processed += 1;

    let mut out = String::new();
    out.push_str(fm.trim_end());
    out.push_str("\n\n");
    for cl in clusters {
      let is_extra = cl.mula_raw.is_empty();
      if is_extra {
        out.push_str(&format!("<details open><summary>{}</summary>\n\n", cfg.extra_vp_title));
      } else {
        out.push_str("<details open><summary>विश्वास-प्रस्तुतिः</summary>\n\n");
      }
      out.push_str(cl.vp_raw.trim());
      out.push_str("\n</details>\n\n");

      out.push_str(&format!("<details><summary>{}</summary>\n\n", cfg.wrapper_title));
      if !is_extra {
        out.push_str("<details><summary>मूलम्</summary>\n\n");
        out.push_str(cl.mula_raw.trim());
        out.push_str("\n</details>\n\n");
      }
      for nm in &cl.comm_mula_blocks {
        out.push_str(&format!("<details><summary>{}</summary>\n\n", cfg.mula_alt_title));
        out.push_str(nm.trim());
        out.push_str("\n</details>\n\n");
      }
      for nc in &cl.comm_blocks {
        out.push_str(&format!("<details><summary>{}</summary>\n\n", cfg.comm_title));
        out.push_str(nc.trim());
        out.push_str("\n</details>\n\n");
      }
      while out.ends_with("\n\n") {
        out.pop();
      }
      if !out.ends_with('\n') {
        out.push('\n');
      }
      out.push_str("</details>\n\n");
    }

    if !cfg.dry_run {
      fs::write(sp, out)?;
    }
  }
  Ok(stats)
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::time::{SystemTime, UNIX_EPOCH};

  fn tmp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let p = std::env::temp_dir().join(format!("md_curation_recension_{tag}_{nanos}"));
    fs::create_dir_all(&p).unwrap();
    p
  }

  #[test]
  fn test_transliterate_preserving_urls() {
    let inp = "ನೋಡಿ https://kn.wikipedia.org/wiki/ಸಂವತ್ಸರಗಳು ಮತ್ತು ನಮಃ.";
    let out = transliterate_preserving_urls(inp, "kannada", "devanagari").unwrap();
    assert!(out.contains("https://kn.wikipedia.org/wiki/ಸಂವತ್ಸರಗಳು"));
    assert!(out.contains("नमः."));
  }

  #[test]
  fn test_merge_bilingual_quote_parva_handles_closing_gt_and_footnotes() {
    let root = tmp_dir("bilingual");
    let src = root.join("src");
    let tgt = root.join("tgt");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&tgt).unwrap();

    fs::write(
      src.join("001.md"),
      "+++\ntitle = \"001\"\n+++\n<details><summary>ಪ್ರವೇಶ</summary>\nignored\n</details>\n<details><summary>ಸಾರ</summary>\nಸಾರಾಂಶ.\n</details>\n\n>ವೈಶಂಪಾಯನ ಉವಾಚ\nನಾರಾಯಣಂ ನಮಸ್ಕೃತ್ಯ ನರಂ ಚೈವ ನರೋತ್ತಮಮ್ ।\n> \nನಾರಾಯಣನಿಗೆ ನಮಸ್ಕಾರ[^1].\n\n<details><summary>ಸಮಾಪ್ತಿ</summary>\nಇತಿ ಪ್ರಥಮೋಽಧ್ಯಾಯಃ\nಇದು ಮೊದಲ ಅಧ್ಯಾಯವು.\n</details>\n\n[^1]: ವಿಷ್ಣು.\n",
    )
    .unwrap();

    fs::write(
      tgt.join("001.md"),
      "+++\ntitle = \"001\"\n+++\n<details><summary>सर्वाष् टीकाः</summary>\n\n<details><summary>भागसूचना</summary>\n१\n</details>\n</details>\n\n<details open><summary>विश्वास-प्रस्तुतिः</summary>\n\nनारायणं नमस्कृत्य नरं चैव नरोत्तमम्।\n</details>\n\n<details><summary>सर्वाष् टीकाः</summary>\n\n<details><summary>मूलम् (गोरक्षपुर-पाठः)</summary>\n\nनारायणं नमस्कृत्य नरं चैव नरोत्तमम्।\n</details>\n\n<details><summary>मूलम् (समाप्तिः) (गोरक्षपुर-पाठः)</summary>\n\nइति प्रथमोऽध्यायः।\n</details>\n</details>\n",
    )
    .unwrap();

    let cfg = BilingualQuoteMergeConfig::default();
    let st = merge_bilingual_quote_parva(&src, &tgt, 1, &cfg).unwrap();
    assert_eq!(st.src_units, 1);
    assert_eq!(st.matched_units, 1);
    assert_eq!(st.skipped_units, 0);
    assert_eq!(st.files_updated, 1);

    let out = fs::read_to_string(tgt.join("001.md")).unwrap();
    assert!(out.contains("<summary>BM Ramesh - सारः</summary>"));
    assert!(out.contains("<summary>BM Ramesh</summary>"));
    assert!(out.contains("<summary>BM Ramesh (समाप्तिः)</summary>"));
    assert!(out.contains("[^bmr_01_001_1_1]: विष्णु."));
    assert_eq!(out.matches("<details").count(), out.matches("</details>").count());

    let _ = fs::remove_dir_all(&root);
  }

  #[test]
  fn test_merge_mula_commentary_dir_identical_diff_and_extra() {
    let root = tmp_dir("mula_comm");
    let sarva = root.join("sarva");
    let nk = root.join("nk");
    fs::create_dir_all(&sarva).unwrap();
    fs::create_dir_all(&nk).unwrap();

    fs::write(
      sarva.join("001.md"),
      "+++\ntitle = \"001\"\n+++\n\n<details open><summary>विश्वास-प्रस्तुतिः</summary>\n\nधर्मक्षेत्रे कुरुक्षेत्रे समवेता युयुत्सवः ॥ १ ॥\n</details>\n\n<details><summary>मूलम्</summary>\n\nधर्मक्षेत्रे कुरुक्षेत्रे समवेता युयुत्सवः ॥ १ ॥\n</details>\n\n<details open><summary>विश्वास-प्रस्तुतिः</summary>\n\nमामकाः पाण्डवाश्चैव किमकुर्वत सञ्जय ॥ २ ॥\n</details>\n\n<details><summary>मूलम्</summary>\n\nमामकाः पाण्डवाश्चैव किमकुर्वत सञ्जय ॥ २ ॥\n</details>\n",
    )
    .unwrap();

    fs::write(
      nk.join("001.md"),
      "+++\ntitle = \"001\"\n+++\n<details open><summary>मूलम् - 001</summary>\n\nधर्मक्षेत्रे कुरुक्षेत्रे समवेता युयुत्सवः॥१॥\n</details>\n\n<details><summary>नील-कण्ठ–चतुर्-धरः - 001</summary>\n\nटीका १॥\n</details>\n\n<details open><summary>मूलम् - 002</summary>\n\nमामकाः पाण्डवाश्चैव किमकुर्वताहो सञ्जय॥२॥\n</details>\n\n<details><summary>नील-कण्ठ–चतुर्-धरः - 002</summary>\n\nटीका २॥\n</details>\n\n<details open><summary>मूलम् - 003</summary>\n\nअधिकः श्लोकः कश्चन पठ्यते अत्र नूतनः॥३॥\n</details>\n",
    )
    .unwrap();

    let cfg = MulaCommentaryMergeConfig::default();
    let st = merge_mula_commentary_dir(&sarva, &nk, &cfg).unwrap();
    assert_eq!(st.comm_units, 3);
    assert_eq!(st.comm_matched, 2);
    assert_eq!(st.mula_diffs, 1);
    assert_eq!(st.extra_clusters, 1);

    let out = fs::read_to_string(sarva.join("001.md")).unwrap();
    assert_eq!(out.matches("<summary>सर्वाष् टीकाः</summary>").count(), 3);
    assert_eq!(out.matches("<summary>मूलम् (नील-कण्ठ-पाठः)</summary>").count(), 2); // 1 diff + 1 extra
    assert_eq!(out.matches("<summary>विश्वास-प्रस्तुतिः - अधिकः पाठः (नील-कण्ठ-पाठः)</summary>").count(), 1);
    assert_eq!(out.matches("<details").count(), out.matches("</details>").count());

    let _ = fs::remove_dir_all(&root);
  }
}
