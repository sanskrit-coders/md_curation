//! Port of `md_curation.content_processor.quote_helper`.

use regex::Regex;

pub fn get_quote_level(line: &str) -> usize {
  match Regex::new(r"^(>\s*)+").unwrap().find(line) {
    Some(m) => m.as_str().matches('>').count(),
    None => 0,
  }
}

pub fn strip_quote_markers(line: &str) -> String {
  let mut line = line.to_string();
  loop {
    let stripped = line.trim_start().to_string();
    if let Some(rest) = stripped.strip_prefix('>') {
      line = rest.trim_start().to_string();
    } else {
      return line;
    }
  }
}

pub fn convert_markdown_to_latex_leftbar(content: &str) -> String {
  let mut latex_lines: Vec<String> = Vec::new();
  let mut current_level = 0usize;
  for line in content.split('\n') {
    let line_level = get_quote_level(line);
    while line_level < current_level {
      latex_lines.push(r"\end{leftbar}".to_string());
      current_level -= 1;
    }
    while line_level > current_level {
      latex_lines.push(r"\begin{leftbar}".to_string());
      current_level += 1;
    }
    latex_lines.push(strip_quote_markers(line));
  }
  while current_level > 0 {
    latex_lines.push(r"\end{leftbar}".to_string());
    current_level -= 1;
  }
  latex_lines.join("\n")
}
