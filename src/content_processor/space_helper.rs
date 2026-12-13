//! Port of `md_curation.content_processor.space_helper`.

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

use crate::brahmic;
use crate::content_processor::footnote;
use crate::content_processor::ocr_helper;
use crate::transliteration;
use crate::Result;

pub fn remove_fake_linebreaks(content: &str) -> String {
  let content = FancyRegex::new(r"(?<=\n|^)([^#\-!<\s\[][^\n]+\S) ?\n(?=[^#\-\s>!<])")
    .unwrap()
    .replace_all(content, "$1 ")
    .into_owned();
  FancyRegex::new(r"(?<=\n|^)(>[^\n]+\S) ?\n(?=>)")
    .unwrap()
    .replace_all(&content, "$1 ")
    .into_owned()
}

fn toml_frontmatter_re() -> Regex {
  Regex::new(r"(?s)\A\+\+\+\r?\n(?:.*?\r?\n)?\+\+\+[ \t]*(?:\r?\n|$)").unwrap()
}

fn structural_start_re() -> FancyRegex {
  FancyRegex::new(
    r"^\s*(?:</?[A-Za-z][^>]*>|#{1,6}\s|>|\||[-*+]\s|\d+[.)]\s|\[\^[^\]]+\]:|```|~~~|(?P<hr>[-*_])(?:\s*(?P=hr)){2,}\s*$|\[\[[^\]]+\]\]\s*$)",
  )
  .unwrap()
}

fn no_join_prev_re() -> FancyRegex {
  FancyRegex::new(
    r"^\s*(?:</?[A-Za-z][^>]*>|#{1,6}\s|>|\||```|~~~|(?P<hr>[-*_])(?:\s*(?P=hr)){2,}\s*$|\[\[[^\]]+\]\]\s*$)",
  )
  .unwrap()
}

fn ind_cont_re() -> Regex {
  Regex::new(r"^[ \t]{2,}\S").unwrap()
}

fn hyphen_wrap_re() -> Regex {
  Regex::new(r"[\u0900-\u097FA-Za-z\u00C0-\u024F\u1E00-\u1EFF]-$").unwrap()
}

/// Port of `remove_fake_newlines_safe`.
pub fn remove_fake_newlines_safe(text: &str) -> String {
  if text.is_empty() {
    return text.to_string();
  }
  let fm = match toml_frontmatter_re().find(text) {
    Some(m) => &text[..m.end()],
    None => "",
  };
  let body = &text[fm.len()..];
  if body.is_empty() {
    return text.to_string();
  }
  let structural = structural_start_re();
  let no_join = no_join_prev_re();
  let mut out: Vec<String> = Vec::new();
  let mut in_fence = false;
  for raw_ln in body.split('\n') {
    let ln = raw_ln.strip_suffix('\r').unwrap_or(raw_ln).to_string();
    if Regex::new(r"^\s*(```|~~~)").unwrap().is_match(&ln) {
      in_fence = !in_fence;
      out.push(ln);
      continue;
    }
    if in_fence || out.is_empty() {
      out.push(ln);
      continue;
    }
    let prev = out.last().unwrap().clone();
    let can_join = !prev.trim().is_empty()
      && !ln.trim().is_empty()
      && !prev.ends_with("  ")
      && !prev.ends_with('\\')
      && !no_join.is_match(&prev).unwrap_or(false)
      && !structural.is_match(&ln).unwrap_or(false)
      && !ind_cont_re().is_match(&ln);
    if can_join {
      let p = prev.trim_end_matches(' ').to_string();
      let nxt = ln.trim_start_matches(' ');
      if hyphen_wrap_re().is_match(&p) && !p.ends_with("--") && !p.ends_with(" -") {
        let merged = format!("{p}{nxt}");
        *out.last_mut().unwrap() = merged;
      } else {
        let merged = format!("{p} {nxt}");
        *out.last_mut().unwrap() = merged;
      }
    } else {
      out.push(ln);
    }
  }
  format!("{fm}{}", out.join("\n"))
}

/// Port of `fix_indented_quotations`.
pub fn fix_indented_quotations(content: &str) -> Result<String> {
  let (mut content, definitions) = footnote::helper::extract_definitions(content)?;
  content = FancyRegex::new(r"(?<=\n|^)[ \t]+")
    .unwrap()
    .replace_all(&content, "> ")
    .into_owned();
  content = FancyRegex::new(r"(?<=\n|^)(>[^\n]+)\s*\n\n+(?=>)")
    .unwrap()
    .replace_all(&content, "$1  \n")
    .into_owned();
  footnote::helper::insert_definitions_near_use(&content, &definitions)
}

pub fn markdownify_newlines(text: &str) -> String {
  FancyRegex::new(r"(?<=\S)\n(?=\S)").unwrap().replace_all(text, "  \n").into_owned()
}

pub fn dehyphenate_interline_words_devanagari(text: &str) -> String {
  let text = Regex::new(r"(ाह)-").unwrap().replace_all(text, "$1 - ").into_owned();
  FancyRegex::new(r"(?<=[ँ-९])\- (?=[क-९])").unwrap().replace_all(&text, "").into_owned()
}

pub fn make_md_verse_lines(text: &str) -> String {
  let text = FancyRegex::new(r"(?<=\n|^)([^#-*!<\[>\s][^\n]+\S) *\n+(?=[^#-*\s>!<\[>])")
    .unwrap()
    .replace_all(text, "$1  \n")
    .into_owned();
  let text = FancyRegex::new(r"॥ *(?=\n[^>]|$)")
    .unwrap()
    .replace_all(&text, "॥\n")
    .into_owned();
  Regex::new("\n\n\n+").unwrap().replace_all(&text, "\n\n").into_owned()
}

pub fn fix_danda_spaces(text: &str) -> String {
  let text = ocr_helper::fix_dandas(text);
  let text = Regex::new(r"([०-९।॥\.\d]*)॥\s*").unwrap().replace_all(&text, "$1॥\n\n").into_owned();
  let text = FancyRegex::new(r"([०-९।\.\d]*)।(?=\S)")
    .unwrap()
    .replace_all(&text, "$1। ")
    .into_owned();
  FancyRegex::new(r"। *(?=\n)").unwrap().replace_all(&text, "।  ").into_owned()
}

pub fn make_lines_end_with_pattern(content: &str, full_line_pattern: &str) -> Result<String> {
  let full_re = FancyRegex::new(full_line_pattern)?;
  let mut lines_out: Vec<String> = Vec::new();
  let mut last_line_complete = true;
  for raw_line in content.split('\n') {
    let line = raw_line.trim_end().to_string();
    if line.is_empty() {
      if last_line_complete {
        lines_out.push(line);
        continue;
      } else {
        continue;
      }
    }
    let current_line_complete = if line.starts_with('#') || Regex::new(r" *<").unwrap().is_match(&line) {
      true
    } else {
      fullmatch(&full_re, &line)
    };
    if !last_line_complete {
      let last = lines_out.last_mut().unwrap();
      *last = format!("{last} {line}");
    } else {
      lines_out.push(line);
    }
    last_line_complete = current_line_complete;
  }
  let content = lines_out.join("  \n");
  let re = FancyRegex::new(&format!(" *({full_line_pattern})"))?;
  Ok(re.replace_all(&content, "$1  \n").into_owned())
}

fn fullmatch(re: &FancyRegex, text: &str) -> bool {
  match re.captures(text) {
    Ok(Some(caps)) => caps.get(0).map(|m| m.start() == 0 && m.end() == text.len()).unwrap_or(false),
    _ => false,
  }
}

/// Port of `dehyphenate_sanskrit_verse_line_endings`.
pub fn dehyphenate_sanskrit_verse_line_endings(content: &str, script: &str) -> Result<String> {
  let mut text = transliteration::transliterate(content, script, "devanagari")?;
  fn nn_replacer(matched: &str, g1: &str, g2: &str) -> String {
    let _ = matched;
    let letters = brahmic::split_vyanjanas_and_svaras(g2, Some(r"\+\+\+\(.+?\)\+\+\+"));
    let first = letters.first().cloned().unwrap_or_default();
    let rest = brahmic::join_strings(&letters[1.min(letters.len())..]);
    format!("न्{first}{g1}{rest}")
  }
  fn generic_replacer(g1: &str, g2: &str) -> String {
    let letters = brahmic::split_vyanjanas_and_svaras(g2, Some(r"\+\+\+\(.+?\)\+\+\+"));
    let first = letters.first().cloned().unwrap_or_default();
    let rest = brahmic::join_strings(&letters[1.min(letters.len())..]);
    format!("{first}{g1}{rest}")
  }
  text = fancy_replace_groups(
    &text,
    r"-( *\n *)न्(न.)",
    &|caps| nn_replacer("", caps.g1, caps.g2),
  )?;
  text = FancyRegex::new(r"-( *\n *)स्(?=[तथस])")
    .unwrap()
    .replace_all(&text, "स्$1")
    .into_owned();
  text = FancyRegex::new(r"-( *\n *)श्(?=[चछश])")
    .unwrap()
    .replace_all(&text, "श्$1")
    .into_owned();
  text = FancyRegex::new(r"-( *\n *)ष्(?=[टठष])")
    .unwrap()
    .replace_all(&text, "ष्$1")
    .into_owned();
  text = FancyRegex::new(r"(?<=[ि-ौ])-( *\n *)र्(?=[गघङजझञदधनडढणबभमयलवह])")
    .unwrap()
    .replace_all(&text, "र्$1")
    .into_owned();
  for pat in [r"-( *\n *)(म.)", r"-( *\n *)(र[ि-ौ]?)"] {
    text = fancy_replace_groups(&text, pat, &|caps| generic_replacer(caps.g1, caps.g2))?;
  }
  transliteration::transliterate(&text, "devanagari", script)
}

struct Groups<'a> {
  #[allow(dead_code)]
  all: &'a str,
  g1: &'a str,
  g2: &'a str,
}

// Run a 2-group fancy-regex replacement with a closure over the groups.
fn fancy_replace_groups<F>(text: &str, pattern: &str, f: &F) -> Result<String>
where
  F: Fn(Groups<'_>) -> String,
{
  let re = FancyRegex::new(pattern)?;
  let mut out = String::new();
  let mut last = 0usize;
  let mut pos = 0usize;
  while pos <= text.len() {
    let Some(m) = re.find_from_pos(text, pos)? else { break };
    let caps = re.captures_from_pos(text, m.start())?.unwrap();
    let groups = Groups {
      all: m.as_str(),
      g1: caps.get(1).unwrap().as_str(),
      g2: caps.get(2).map(|g| g.as_str()).unwrap_or(""),
    };
    out.push_str(&text[last..m.start()]);
    out.push_str(&f(groups));
    last = m.end();
    pos = m.end().max(m.start() + 1);
    if pos > text.len() {
      break;
    }
  }
  out.push_str(&text[last..]);
  Ok(out)
}

pub fn make_paras(content: &str) -> String {
  let mut lines_out: Vec<String> = vec![String::new()];
  let line_re = |pat: &str, s: &str| fullmatch(&FancyRegex::new(pat).unwrap(), s);
  for raw_line in content.lines() {
    let line = raw_line.trim_end().to_string();
    let previous_line = lines_out.last().unwrap().clone();
    if line.is_empty() {
      lines_out.push(line);
    } else if line_re(r"^[#>\-\+\*].+", &line) {
      if !line_re(r"^[#>\-\*].+", &previous_line) {
        lines_out.push(String::new());
      }
      lines_out.push(line);
    } else if line_re(r".+[\.।॥]", &previous_line) {
      lines_out.push(String::new());
      lines_out.push(line);
    } else {
      if !line_re(r"^[#>\-\*].+", &previous_line)
        && !line_re(r".+[.।॥] *", &previous_line)
        && !previous_line.trim().is_empty()
      {
        let merged = format!("{previous_line} {line}").trim().to_string();
        *lines_out.last_mut().unwrap() = merged;
      } else {
        lines_out.push(line);
      }
    }
  }
  lines_out.join("\n")
}

pub fn fix_markup(text: &str) -> String {
  let text = text.replace("****", "");
  let text = Regex::new(r"\*\*([ \t\.–,;\-\(\)]+)\*\*").unwrap().replace_all(&text, "$1").into_owned();
  Regex::new(r"\*([ \t\.–,;\-\(\)]+)\*").unwrap().replace_all(&text, "$1").into_owned()
}

pub fn fix_ut_dharmashaastra_markup(c: &str) -> String {
  let mut c = c.replace('‘', "ऽ");
  c = Regex::new(r"\n\t+").unwrap().replace_all(&c, "\n> ").into_owned();
  c = Regex::new(r#"<span style="text\-decoration\:underline\;">(.+?)</span>"#)
    .unwrap()
    .replace_all(&c, "<u>$1</u>")
    .into_owned();
  c = Regex::new(r"\n\*\*(\s+)").unwrap().replace_all(&c, "\n$1**").into_owned();
  c = FancyRegex::new(r"\*\* *(\n+)\*\*(?=.+\*\*\n)")
    .unwrap()
    .replace_all(&c, "  \n")
    .into_owned();
  c = FancyRegex::new(r"(?<=[^:])\n+[\t ]+").unwrap().replace_all(&c, "\n> ").into_owned();
  for _ in 1..20 {
    c = Regex::new(r"\n(>.+)\n\n+>").unwrap().replace_all(&c, "\n$1  \n>").into_owned();
  }
  c
}

pub fn empty_line_around_quotes(content: &str, after_too: bool) -> String {
  let content = Regex::new(r"((\n|^)[^^>\n].+\n)>")
    .unwrap()
    .replace_all(content, "$1\n\n>")
    .into_owned();
  if after_too {
    return FancyRegex::new(r"(>.+\n)(?=[^^>\n])")
      .unwrap()
      .replace_all(&content, "$1\n\n")
      .into_owned();
  }
  content
}

pub fn remove_excess_newlines(content: &str) -> String {
  Regex::new("\n *\n *\n+").unwrap().replace_all(content, "\n\n").into_owned()
}
