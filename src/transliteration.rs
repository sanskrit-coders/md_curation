//! Scheme-based transliteration dispatch for md_curation.
//!
//! All indic-transliteration functionality (transliteration incl.
//! OPTITRANS, accents, brahmic scheme helpers, detection) lives in the
//! `sanscript` crate; this module only maps Python scheme-id strings to
//! crate schemes and falls back to `vidyut-lipi` for scripts the
//! sanscript crate does not cover (Tamil and other Indic scripts,
//! ITRANS/SLP1/Velthuis/WX).

use crate::error::{MdError, Result};

fn vidyut_scheme(id: &str) -> Option<vidyut_lipi::Scheme> {
  use vidyut_lipi::Scheme as S;
  Some(match id.to_lowercase().as_str() {
    "assamese" => S::Assamese,
    "bengali" => S::Bengali,
    "brahmi" => S::Brahmi,
    "devanagari" => S::Devanagari,
    "gujarati" => S::Gujarati,
    "gurmukhi" => S::Gurmukhi,
    "kannada" => S::Kannada,
    "malayalam" => S::Malayalam,
    "oriya" | "odia" => S::Odia,
    "tamil" => S::Tamil,
    "telugu" => S::Telugu,
    "itrans" | "itrans_lowercase" => S::Itrans,
    "slp1" | "slp1_accented" => S::Slp1,
    "velthuis" => S::Velthuis,
    "wx" => S::Wx,
    "baraha" | "baraha_skt" => S::BarahaSouth,
    "grantha" => S::Grantha,
    "hk" | "hk_dravidian" => S::HarvardKyoto,
    "iast" | "iast_iso_m" => S::Iast,
    "iso" | "iso_vedic" => S::Iso15919,
    "kolkata_v2" | "titus" => S::Iast,
    "optitrans" | "optitrans_dravidian" => S::HarvardKyoto,
    _ => return None,
  })
}

/// Map a Python scheme id to a sanscript-crate scheme, if covered.
pub fn sanscript_scheme(id: &str) -> Option<sanscript::Scheme> {
  use sanscript::Scheme as S;
  Some(match id.to_lowercase().as_str() {
    "hk" => S::HarvardKyoto,
    "hk_dravidian" => S::HarvardKyotoDravidian,
    "iso" | "iso_vedic" => S::Iso15919,
    "iast" | "iast_iso_m" => S::Iast,
    "devanagari" => S::Devanagari,
    "optitrans" => S::Optitrans,
    "optitrans_dravidian" => S::OptitransDravidian,
    "kolkata_v2" | "titus" => S::Iast,
    _ => return None,
  })
}

fn via_vidyut(text: &str, from_id: &str, to_id: &str) -> Result<String> {
  let from = vidyut_scheme(from_id)
    .ok_or_else(|| MdError::msg(format!("unsupported source scheme: {from_id}")))?;
  let to = vidyut_scheme(to_id)
    .ok_or_else(|| MdError::msg(format!("unsupported target scheme: {to_id}")))?;
  let mut lipika = vidyut_lipi::Lipika::new();
  Ok(lipika.transliterate(text, from, to))
}

/// Transliterate `text` from scheme `from` to scheme `to` (Python
/// sanscript scheme ids, case-insensitive).
pub fn transliterate(text: &str, from: &str, to: &str) -> Result<String> {
  let from_l = from.to_lowercase();
  let to_l = to.to_lowercase();
  if from_l == to_l {
    return Ok(text.to_string());
  }
  if let (Some(f), Some(t)) = (sanscript_scheme(&from_l), sanscript_scheme(&to_l)) {
    return Ok(sanscript::transliterate(text, f, t));
  }
  // Route through Devanagari (sanscript crate where covered, else vidyut).
  let deva = if from_l == "devanagari" {
    text.to_string()
  } else if from_l == "tamil" {
    sanscript::tamil::transliterate_tamil(text, "devanagari")
      .map_err(MdError::msg)?
  } else if let Some(f) = sanscript_scheme(&from_l) {
    sanscript::transliterate(text, f, sanscript::Scheme::Devanagari)
  } else {
    via_vidyut(text, &from_l, "devanagari")?
  };
  if to_l == "devanagari" {
    return Ok(deva);
  }
  if let Some(t) = sanscript_scheme(&to_l) {
    return Ok(sanscript::transliterate(&deva, sanscript::Scheme::Devanagari, t));
  }
  via_vidyut(&deva, "devanagari", &to_l)
}

/// Transliterate with `<...>`-style suspension: segments between a
/// suspend-on marker and the next suspend-off marker pass through
/// untouched (markers included, as in Python sanscript's togglers).
pub fn transliterate_suspended(
  text: &str,
  from: &str,
  to: &str,
  suspend_on: &[&str],
  suspend_off: &[&str],
) -> Result<String> {
  if suspend_on.is_empty() {
    return transliterate(text, from, to);
  }
  let mut result = String::new();
  let mut rest = text;
  while !rest.is_empty() {
    let mut nearest: Option<(usize, &str)> = None;
    for marker in suspend_on.iter().copied() {
      if marker.is_empty() {
        continue;
      }
      if let Some(pos) = rest.find(marker) {
        if nearest.map(|(n, _)| pos < n).unwrap_or(true) {
          nearest = Some((pos, marker));
        }
      }
    }
    let Some((start, on_marker)) = nearest else {
      result.push_str(&transliterate(rest, from, to)?);
      break;
    };
    if start > 0 {
      result.push_str(&transliterate(&rest[..start], from, to)?);
    }
    rest = &rest[start..];
    let after_on = &rest[on_marker.len()..];
    let mut end: Option<(usize, usize)> = None;
    for marker in suspend_off.iter().copied() {
      if marker.is_empty() {
        continue;
      }
      if let Some(pos) = after_on.find(marker) {
        let cand = (pos, marker.len());
        if end.map(|(n, _)| pos < n).unwrap_or(true) {
          end = Some(cand);
        }
      }
    }
    match end {
      Some((pos, off_len)) => {
        let upto = on_marker.len() + pos + off_len;
        result.push_str(&rest[..upto]);
        rest = &rest[upto..];
      }
      None => {
        result.push_str(rest);
        break;
      }
    }
  }
  Ok(result)
}

/// Native digit chars for the common Brahmic scripts (empty for others).
pub fn numerals_for_script(script: &str) -> Vec<char> {
  let start: u32 = match script.to_lowercase().as_str() {
    "devanagari" => 0x0966,
    "bengali" => 0x09e6,
    "gurmukhi" | "punjabi" => 0x0a66,
    "gujarati" => 0x0ae6,
    "oriya" | "odia" => 0x0b66,
    "tamil" => 0x0be6,
    "telugu" => 0x0c66,
    "kannada" => 0x0ce6,
    "malayalam" => 0x0d66,
    _ => return vec![],
  };
  (0..10).map(|i| char::from_u32(start + i).unwrap()).collect()
}

/// Transliterate only ASCII digits in `text` to the `to` script's digits.
pub fn transliterate_digits(text: &str, to: &str) -> String {
  let digits = numerals_for_script(&to.to_lowercase());
  if digits.len() != 10 {
    return text.to_string();
  }
  text
    .chars()
    .map(|c| {
      if c.is_ascii_digit() {
        digits[c as usize - '0' as usize]
      } else {
        c
      }
    })
    .collect()
}

/// `BrahmicScheme.remove_numerals` for an arbitrary script id.
pub fn remove_numerals_for_script(text: &str, script: &str) -> String {
  if script.eq_ignore_ascii_case("devanagari") {
    return sanscript::brahmic::remove_numerals(text);
  }
  let digits = numerals_for_script(script);
  text.chars().filter(|c| !(c.is_ascii_digit() || digits.contains(c))).collect()
}

/// `BrahmicScheme.dot_for_numeric_ids` for an arbitrary script id.
pub fn dot_for_numeric_ids_for_script(text: &str, script: &str) -> String {
  if script.eq_ignore_ascii_case("devanagari") {
    return sanscript::brahmic::dot_for_numeric_ids(text);
  }
  let digits = numerals_for_script(script);
  let is_digit = |c: char| c.is_ascii_digit() || digits.contains(&c);
  let chars: Vec<char> = text.chars().collect();
  let mut out = String::with_capacity(text.len());
  for (i, c) in chars.iter().enumerate() {
    if *c == '।' && i > 0 && is_digit(chars[i - 1]) && i + 1 < chars.len() && is_digit(chars[i + 1]) {
      out.push('.');
    } else {
      out.push(*c);
    }
  }
  out
}

/// `Scheme.fix_lazy_anusvaara` for an arbitrary script id.
pub fn fix_lazy_anusvaara_for_script(
  text: &str,
  script: &str,
  omit_sam: bool,
  omit_yrl: bool,
  ignore_padaanta: bool,
) -> Result<String> {
  if let Some(scheme) = sanscript_scheme(script) {
    Ok(sanscript::brahmic::fix_lazy_anusvaara_for_scheme(
      scheme,
      text,
      omit_sam,
      omit_yrl,
      ignore_padaanta,
    ))
  } else {
    let deva = transliterate(text, script, "devanagari")?;
    let fixed = sanscript::brahmic::fix_lazy_anusvaara(&deva, omit_sam, omit_yrl, ignore_padaanta);
    transliterate(&fixed, "devanagari", script)
  }
}

/// `Scheme.replace_terminal_anusvaara` for an arbitrary script id.
pub fn replace_terminal_anusvaara_for_script(text: &str, script: &str) -> Result<String> {
  if let Some(scheme) = sanscript_scheme(script) {
    Ok(sanscript::brahmic::replace_terminal_anusvaara_for_scheme(scheme, text))
  } else {
    let deva = transliterate(text, script, "devanagari")?;
    let fixed = sanscript::brahmic::replace_terminal_anusvaara(&deva);
    if fixed == deva {
      Ok(text.to_string())
    } else {
      transliterate(&fixed, "devanagari", script)
    }
  }
}
