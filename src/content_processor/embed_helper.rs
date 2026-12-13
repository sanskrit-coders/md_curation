//! Port of `md_curation.content_processor.embed_helper`.

use fancy_regex::Regex as FancyRegex;
use regex::Regex;

pub fn set_audio_caption_from_filename(text: &str, prefix: &str) -> String {
  // Python: (?<=audioEmbed.+/)([^/]+?).mp3" +caption=".*?"
  let pattern = concat!(r#"(?<=audioEmbed.+/)([^/]+?).mp3" +"#, r#"caption=".*?" "#);
  let pattern = pattern.trim_end();
  let re = FancyRegex::new(pattern).unwrap();
  re.replace_all(text, |caps: &fancy_regex::Captures<'_>| {
    let g1 = caps.get(1).unwrap().as_str();
    format!(
      "{}.mp3\" caption=\"{} - {}\"",
      g1,
      prefix,
      g1.replace("__", " - ").replace('_', " ")
    )
  })
  .into_owned()
}

pub fn remove_embeds(content: &str) -> String {
  let content = Regex::new(r"<div[^>]+(audio|video)Embed[^>]*>[^<]*</div>")
    .unwrap()
    .replace_all(content, "");
  Regex::new(r"<div[^>]+(audio|video)Embed[^>]*/>").unwrap().replace_all(&content, "").into_owned()
}
