//! Port of `md_curation.utils.text_utils`.

use std::collections::HashMap;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::brahmic;
use crate::transliteration;
use crate::Result;

fn bracket_edit_re() -> FancyRegex {
  FancyRegex::new(r"\[\[([^|\[\]]*)\|([^\[\]]*)\]\]").unwrap()
}

fn fix_lazy_anusvaara_core(text: &str, script: &str) -> Result<String> {
  let mut text = Regex::new("ं+").unwrap().replace_all(text, "ं").into_owned();
  text = text.replace("ंऽ", "ऽं");
  // ं(?= +[।॥]) -> म्  (lookahead rewritten manually)
  {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
      if chars[i] == 'ं' {
        let mut j = i + 1;
        while j < chars.len() && chars[j] == ' ' {
          j += 1;
        }
        if j > i + 1 && j < chars.len() && matches!(chars[j], '।' | '॥') {
          out.push('म');
          out.push('्');
          // spaces are re-emitted by the main loop from i+1
          i += 1;
          continue;
        }
      }
      out.push(chars[i]);
      i += 1;
    }
    text = out;
  }
  brahmic::fix_lazy_anusvaara(&text, script, false, true)
}

/// Convert lazy anusvāra to homorganic nasals while preserving
/// padānta/y-r-l (port of `fix_lazy_anusvaara`).
pub fn fix_lazy_anusvaara(text: &str, script: &str, preserve_brackets: bool) -> Result<String> {
  if !preserve_brackets || !text.contains("[[") {
    return fix_lazy_anusvaara_core(text, script);
  }
  let re = bracket_edit_re();
  let mut parts = Vec::new();
  let mut last = 0usize;
  for m in re.find_iter(text) {
    let m = m?;
    if m.start() > last {
      parts.push(fix_lazy_anusvaara_core(&text[last..m.start()], script)?);
    }
    let caps = re.captures_from_pos(text, m.start()).unwrap().unwrap();
    let old_side = caps.get(1).unwrap().as_str();
    let new_side = caps.get(2).unwrap().as_str();
    let fixed_new = if new_side.trim() != "??" {
      fix_lazy_anusvaara_core(new_side, script)?
    } else {
      new_side.to_string()
    };
    parts.push(format!("[[{old_side}|{fixed_new}]]"));
    last = m.end();
  }
  if last < text.len() {
    parts.push(fix_lazy_anusvaara_core(&text[last..], script)?);
  }
  Ok(parts.concat())
}

/// Remove `[...]`, `+++(...)+++` and `(...)` spans (port of
/// `remove_parenthized_text`).
pub fn remove_parenthized_text(text: &str) -> String {
  let mut text = Regex::new(r"\[[^\]]+?\]").unwrap().replace_all(text, "").into_owned();
  text = Regex::new(r"\+\+\+\((?:[^()]|\([^()]*\))*?\)\+\+\+")
    .unwrap()
    .replace_all(&text, "")
    .into_owned();
  text = Regex::new(r"\([^)]+?\)").unwrap().replace_all(&text, "").into_owned();
  text
}

/// Derive a short title from running text (port of `title_from_text`).
pub fn title_from_text(
  text: &str,
  num_words: usize,
  target_title_length: Option<usize>,
  depunctuate: bool,
  title_id: Option<&str>,
  script: Option<&str>,
) -> Result<Option<String>> {
  let script_owned;
  let script = match script {
    Some(s) => s,
    None => {
      script_owned = sanscript::detect(text).as_str().to_string();
      &script_owned
    }
  };
  let mut text = text.to_string();
  if depunctuate {
    text = brahmic::remove_svaras(&text);
    text = brahmic::remove_punctuation(&text);
  }
  text = remove_parenthized_text(&text);
  text = fix_lazy_anusvaara(&text, script, false)?;
  text = Regex::new(r"[*_\-]").unwrap().replace_all(&text, "").into_owned();
  let init_words: Vec<&str> = text.split_whitespace().take(num_words).collect();
  let mut title: Option<String> = None;
  if !init_words.is_empty() {
    let mut t = init_words.join(" ");
    if let Some(max_len) = target_title_length {
      while t.chars().count() > max_len && t.split_whitespace().count() > 1 {
        let trimmed = t.rsplitn(2, ' ').nth(1).unwrap_or("");
        t = trimmed.to_string();
      }
    }
    t = brahmic::replace_terminal_anusvaara(&t, script)?;
    title = Some(t);
  }
  if let Some(id) = title_id {
    // Python: "%s %s" % (title_id, title) — with title=None this yields "id None".
    title = Some(match &title {
      Some(t) => format!("{id} {t}"),
      None => format!("{id} None"),
    });
  }
  Ok(title)
}

const NON_DEV_PUNCT_CHARS: &[char] = &[
  '.', '(', ')', '[', ']', ',', ';', '+', '*', '_', '-', ':', '\'', '"', '#', '$', '^', '/', '%', '@', '~', '!',
  '&', '=',
];

fn normalized_for_distance(s: &str, strip_svaras: bool) -> String {
  let mut out = String::new();
  for c in s.chars() {
    if c.is_whitespace() {
      continue;
    }
    if matches!(c, '।' | '॥') || c.is_ascii_digit() || ('०'..='९').contains(&c) {
      continue;
    }
    if NON_DEV_PUNCT_CHARS.contains(&c) {
      continue;
    }
    if strip_svaras && brahmic::is_accent_char(c) {
      continue;
    }
    out.push(c);
  }
  out
}

fn levenshtein(a: &[char], b: &[char]) -> usize {
  if a.is_empty() {
    return b.len();
  }
  if b.is_empty() {
    return a.len();
  }
  let mut prev: Vec<usize> = (0..=b.len()).collect();
  let mut cur: Vec<usize> = vec![0; b.len() + 1];
  for i in 1..=a.len() {
    cur[0] = i;
    for j in 1..=b.len() {
      let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
      cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
    }
    std::mem::swap(&mut prev, &mut cur);
  }
  prev[b.len()]
}

/// `round(x, 3)` with Python's banker's rounding.
fn py_round3(x: f64) -> f64 {
  (x * 1000.0).round_ties_even() / 1000.0
}

/// Normalised edit distance in [0, 1] (port of `normalized_edit_distance`).
pub fn normalized_edit_distance(a: &str, b: &str, strip_svaras: bool) -> f64 {
  let a_norm = normalized_for_distance(a, strip_svaras);
  let b_norm = normalized_for_distance(b, strip_svaras);
  if a_norm.trim() == b_norm.trim() {
    return 0.0;
  }
  let a_chars: Vec<char> = a_norm.chars().collect();
  let b_chars: Vec<char> = b_norm.chars().collect();
  let max_len = a_chars.len().max(b_chars.len()) as f64;
  if max_len == 0.0 {
    return 0.0;
  }
  py_round3(levenshtein(&a_chars, &b_chars) as f64 / max_len)
}

/// `(distance < cutoff, distance)` (port of `edit_distance_match`).
pub fn edit_distance_match(a: &str, b: &str, cutoff: f64, strip_svaras: bool) -> (bool, f64) {
  let distance = normalized_edit_distance(a, b, strip_svaras);
  (distance < cutoff, distance)
}

/// Port of `detect_vishvaasa_mods`: heuristic likelihood that `content`
/// carries editorial (vishvAsa) modifications.
pub fn detect_vishvaasa_mods(content: &str, cutoff: f64) -> (bool, f64) {
  let mut likelihood = 0.0f64;
  if content.contains("+++(") || content.contains("+++\\(") {
    likelihood += 1.0;
  } else {
    if content.contains("**") {
      likelihood += 0.5;
    }
    if content.contains('-') {
      likelihood += 0.1;
    }
    if content.contains("<details>") {
      likelihood += 0.25;
    }
  }
  (likelihood >= cutoff, likelihood)
}

/// Collapse runs of identical svara marks (port of `fix_svara_duplicates`).
pub fn fix_svara_duplicates(text: &str) -> String {
  let mut out = String::with_capacity(text.len());
  let mut prev: Option<char> = None;
  for c in text.chars() {
    if matches!(c, '꣡' | '꣢' | '꣣' | '꣯' | '꣫' | '॒' | '॑') && prev == Some(c) {
      continue;
    }
    out.push(c);
    prev = Some(c);
  }
  out
}

/// Move svara marks to after following yogavāha runs
/// (port of `svara_post_yogavaaha`).
///
/// NOTE: faithful to the Python original, whose pattern
/// `(ACCENTS)(PATTERN_YOGAVAHA+)` embeds the range expression
/// `ऀ-ःꣲ-ꣷᳩ-ᳶ` *without* surrounding brackets — so group 2 matches
/// only the literal sequence `ऀ-ःꣲ-ꣷᳩ-` followed by one or more `ᳶ`,
/// not arbitrary yogavāha characters. (The Python function is therefore
/// a no-op on ordinary text; likely an upstream bug — a bracketed
/// character class was probably intended.)
pub fn svara_post_yogavaaha(text: &str) -> String {
  const LITERAL_PREFIX: &[char] = &['ऀ', '-', 'ः', 'ꣲ', '-', 'ꣷ', 'ᳩ', '-'];
  let chars: Vec<char> = text.chars().collect();
  let mut out = String::with_capacity(text.len());
  let mut i = 0;
  while i < chars.len() {
    if brahmic::is_accent_char(chars[i])
      && chars.len() >= i + 1 + LITERAL_PREFIX.len() + 1
      && &chars[i + 1..i + 1 + LITERAL_PREFIX.len()] == LITERAL_PREFIX
      && chars[i + 1 + LITERAL_PREFIX.len()] == 'ᳶ'
    {
      let mut j = i + 1 + LITERAL_PREFIX.len();
      while j < chars.len() && chars[j] == 'ᳶ' {
        j += 1;
      }
      for c in &chars[i + 1..j] {
        out.push(*c);
      }
      out.push(chars[i]);
      i = j;
      continue;
    }
    out.push(chars[i]);
    i += 1;
  }
  out
}

/// Word counts for `get_word_count` when no WordCloud object is supplied:
/// counts `[\w']+` tokens (WordCloud's `\w[\w']+` tokenizer shape).
pub fn word_count(text: &str) -> HashMap<String, usize> {
  let mut counts: HashMap<String, usize> = HashMap::new();
  for m in Regex::new(r"\w[\w']+").unwrap().find_iter(text) {
    *counts.entry(m.as_str().to_string()).or_insert(0) += 1;
  }
  counts
}

/// Re-exported for shells that need scheme detection.
pub fn detect_script(text: &str) -> &'static str {
  sanscript::detect(text).as_str()
}

#[allow(dead_code)]
fn _transliterate_ref(text: &str, from: &str, to: &str) -> Result<String> {
  transliteration::transliterate(text, from, to)
}
