//! Port of the Sanskrit text helpers from `doc_curation.sanskrit`
//! (`seeker.split_to_sentences`, `seeker.is_sanskrit_nagari`,
//! `fixer.seperate_uvaacha`) that `md_curation` depends on.
//!
//! NOTE on `_is_verse_block`: the Python original first tries exact meter
//! identification via the `chandas` package. That check is not ported
//! (no Rust chandas crate yet); the svara-count fallback below is always
//! used. Verse blocks that chandas would exact-match but that fail the
//! fallback heuristics may therefore be split differently.

use std::collections::HashSet;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::error::Result;

const HINDI_WORDS_PATTERN: &str = concat!(
  "है|हैं|थी|थे|होगा|होगी|में|ने|को|से|द्वारा|लिये|का|के|की|",
  "गया|गयी|गये|हुआ|हुई|हुए|रहा|रही|रहे|किया|किये|कहा|कहते|",
  "बताया|बताते|नहीं|कैसे|क्या|यह|वह|वे|इस|उस|इन|उन|जिन|जिस|",
  "अपनी|अपने|तुम|आप|लोग|वाला|वाली|वाले|और|क्योंकि|लेकिन|",
  "जब|तब|यहाँ|वहाँ|होता|होती|होते|करना|करें|करो|लो|भी|ही|जो|कि"
);

fn hindi_re() -> FancyRegex {
  FancyRegex::new(&format!(r"(?<![\u0900-\u097F])(?:{HINDI_WORDS_PATTERN})(?![\u0900-\u097F])")).unwrap()
}

/// `is_sanskrit_nagari`: Devanagari text with few Hindi/Tamil markers.
pub fn is_sanskrit_nagari(text: &str, non_skt_threshold: usize) -> bool {
  if text.is_empty() || !text.chars().any(|c| ('\u{0900}'..='\u{097f}').contains(&c)) {
    return false;
  }
  let hindi: HashSet<String> = hindi_re()
    .find_iter(text)
    .filter_map(|m| m.ok())
    .map(|m| m.as_str().to_string())
    .collect();
  let tamil: HashSet<String> = Regex::new(r"[\u0B80-\u0BFF]+")
    .unwrap()
    .find_iter(text)
    .map(|m| m.as_str().to_string())
    .collect();
  let tamil_deva: HashSet<String> = Regex::new(r"[\u0900-\u097F]*[ऱऩऴ][\u0900-\u097F]*")
    .unwrap()
    .find_iter(text)
    .map(|m| m.as_str().to_string())
    .collect();
  hindi.len() + tamil.len() + tamil_deva.len() <= non_skt_threshold
}

/// Port of `fixer.seperate_uvaacha`.
pub fn seperate_uvaacha(text: &str) -> String {
  Regex::new(r"वाच॥\s*").unwrap().replace_all(text, "वाच॥\n\n").into_owned()
}

fn leading_bracket_ref_re() -> FancyRegex {
  FancyRegex::new(concat!(
    r"^\((?=[^()]*[0-9\u0966-\u096F])",
    r"[A-Za-z\u0900-\u097F0-9\s\.\-–—।॥,]{1,60}\)[ \t]*"
  ))
  .unwrap()
}

fn approx_syllables(line: &str) -> usize {
  // Fallback path of doc_curation's _approx_syllables (the chandas
  // syllabizer is not ported; see module note).
  let t: String = line.chars().filter(|c| ('\u{0900}'..='\u{097f}').contains(c)).collect();
  let t: String = t.chars().filter(|c| !matches!(c, '।' | '॥')).collect();
  if t.is_empty() {
    return 0;
  }
  let indep = t.chars().filter(|c| ('अ'..='औ').contains(c)).count();
  let signs = t.chars().filter(|c| ('ा'..='ौ').contains(c)).count();
  let chars: Vec<char> = t.chars().collect();
  let mut inher = 0usize;
  for (i, c) in chars.iter().enumerate() {
    if ('क'..='ह').contains(c) {
      let next = chars.get(i + 1);
      let followed = next.map(|n| ('्'..='ौ').contains(n)).unwrap_or(false);
      if !followed {
        inher += 1;
      }
    }
  }
  indep + signs + inher
}

fn is_verse_block(para: &str) -> bool {
  let lines: Vec<&str> = para.trim().lines().filter(|l| !l.trim().is_empty()).collect();
  if lines.len() < 2 || lines.len() > 4 {
    return false;
  }
  if !Regex::new(r"॥\s*[०-९0-9\s\.\-–—]*॥?\s*$").unwrap().is_match(lines[lines.len() - 1]) {
    return false;
  }
  if para.chars().any(|c| matches!(c, '‘' | '’' | '“' | '"' | '\'')) {
    return false;
  }
  if para.contains('(') || para.contains(')') || para.contains('[') {
    return false;
  }
  for l in &lines {
    if l.chars().any(|c| matches!(c, '?' | '!' | ';' | ':' | '—' | '–')) {
      return false;
    }
    if !Regex::new(r"[।॥]\s*[०-९0-9\s\.\-–—]*[।॥]?\s*$").unwrap().is_match(l) {
      return false;
    }
  }
  // Fallback: svara-count equality + minimum length (chandas exact-meter
  // check not ported; see module note).
  let counts: Vec<usize> = lines.iter().map(|l| approx_syllables(l)).collect();
  if counts.iter().any(|c| *c < 8) {
    return false;
  }
  let max = *counts.iter().max().unwrap_or(&0);
  let min = *counts.iter().min().unwrap_or(&1);
  (max as f64) / (min.max(1) as f64) <= 1.6
}

fn balanced_paren_spans(text: &str) -> Vec<(usize, usize)> {
  // Byte spans of outermost balanced (...) groups (port of the (?R)
  // recursive regex fallback semantics).
  let mut spans = Vec::new();
  let mut depth = 0i32;
  let mut start = 0usize;
  for (i, c) in text.char_indices() {
    match c {
      '(' => {
        if depth == 0 {
          start = i;
        }
        depth += 1;
      }
      ')' => {
        if depth > 0 {
          depth -= 1;
          if depth == 0 {
            spans.push((start, i + c.len_utf8()));
          }
        }
      }
      _ => {}
    }
  }
  spans
}

fn add_pattern_spans(text: &str, pattern: &str, spans: &mut Vec<(usize, usize)>) -> Result<()> {
  let re = FancyRegex::new(pattern)?;
  let mut pos = 0usize;
  while pos < text.len() {
    let Some(m) = re.find_from_pos(text, pos)? else { break };
    if m.end() > m.start() {
      spans.push((m.start(), m.end()));
    }
    pos = if m.end() > m.start() { m.end() } else { m.start() + 1 };
  }
  Ok(())
}

/// Port of `doc_curation.sanskrit.split_to_sentences`.
pub fn split_to_sentences(text: &str, respect_verse_blocks: bool) -> Result<Vec<String>> {
  if text.is_empty() {
    return Ok(Vec::new());
  }
  let text_owned = text.replace("\r\n", "\n");
  let text = text_owned.trim();
  if text.is_empty() {
    return Ok(Vec::new());
  }
  let paragraphs: Vec<String> = Regex::new(r"\n\s*\n")
    .unwrap()
    .split(text)
    .map(|s| s.to_string())
    .filter(|p| !p.trim().is_empty())
    .collect();
  if paragraphs.len() > 1 {
    let mut out = Vec::new();
    for p in &paragraphs {
      out.extend(split_to_sentences(p, respect_verse_blocks)?);
    }
    return Ok(out);
  }
  if respect_verse_blocks && is_verse_block(text) {
    return Ok(vec![text.trim().to_string()]);
  }
  // Protected spans.
  let mut spans: Vec<(usize, usize)> = balanced_paren_spans(text);
  add_pattern_spans(text, r"\[[^\[\]]*\]", &mut spans)?;
  add_pattern_spans(text, r"‘[^’]*’", &mut spans)?;
  add_pattern_spans(text, r"“[^”]*”", &mut spans)?;
  add_pattern_spans(text, r"'[^'\n]*'", &mut spans)?;
  add_pattern_spans(text, r##""[^"\n]*""##, &mut spans)?;
  spans.sort();
  let mut merged: Vec<(usize, usize)> = Vec::new();
  for (s, e) in spans {
    if let Some(last) = merged.last_mut() {
      if s <= last.1 {
        last.1 = last.1.max(e);
        continue;
      }
    }
    merged.push((s, e));
  }
  let protected = |pos: usize| -> bool {
    for &(s, e) in &merged {
      if s <= pos && pos < e {
        return true;
      }
      if pos < s {
        return false;
      }
    }
    false
  };
  // Terminators outside protected spans (byte offsets; slicing only at
  // match boundaries, chars preserved).
  #[derive(Clone, Copy)]
  enum BoundKind {
    Double,
    Single,
    Punct,
  }
  let mut bounds: Vec<(BoundKind, usize, usize)> = Vec::new();
  for m in Regex::new(r"॥\s*[०-९0-9\s\.\-–—]*॥|॥").unwrap().find_iter(text) {
    if !protected(m.start()) {
      bounds.push((BoundKind::Double, m.start(), m.end()));
    }
  }
  for m in FancyRegex::new(r"(?<!।)।(?!।)").unwrap().find_iter(text) {
    let m = m?;
    if protected(m.start()) {
      continue;
    }
    let skip = bounds
      .iter()
      .any(|(_, ds, de)| *ds <= m.start() && m.start() < *de);
    if !skip {
      bounds.push((BoundKind::Single, m.start(), m.end()));
    }
  }
  for m in Regex::new(r"[?!;]").unwrap().find_iter(text) {
    if !protected(m.start()) {
      bounds.push((BoundKind::Punct, m.start(), m.end()));
    }
  }
  bounds.sort_by_key(|b| b.1);
  let close_emphasis = Regex::new(r"(?:\*\*|__)+").unwrap();
  let mut sentences: Vec<String> = Vec::new();
  let mut start = 0usize;
  for &(_, _bs, be) in &bounds {
    let mut end = be;
    if let Some(m) = close_emphasis.find(&text[end..]) {
      if m.start() == 0 {
        end += m.end();
      }
    }
    let sent = text[start..end].trim();
    if !sent.is_empty() {
      sentences.push(sent.to_string());
    }
    start = end;
  }
  let tail = text[start..].trim();
  if !tail.is_empty() {
    sentences.push(tail.to_string());
  }
  // Glue leading bracketed citations back to the previous sentence.
  let leading_re = leading_bracket_ref_re();
  let mut out: Vec<String> = Vec::new();
  for sent in sentences.into_iter().filter(|s| !s.is_empty()) {
    let mut s = sent;
    while !out.is_empty() {
      let Some(m) = leading_re.find(&s)? else { break };
      if m.start() != 0 {
        break;
      }
      let matched = &s[..m.end()];
      let last = out.last_mut().unwrap();
      *last = format!("{last} {}", matched.trim());
      s = s[m.end()..].trim().to_string();
    }
    if !s.is_empty() {
      out.push(s);
    }
  }
  Ok(out)
}
