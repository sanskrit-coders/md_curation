//! Port of `md_curation.content_processor.ambuda_helper`.

use regex::Regex;

pub fn replace_tags(content: &str) -> String {
  let content = Regex::new(r"<error>[^<]*?</error>").unwrap().replace_all(content, "");
  Regex::new(r"<flag>([^<]*?)</flag>").unwrap().replace_all(&content, "$1[??]").into_owned()
}
