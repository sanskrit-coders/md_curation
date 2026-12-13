//! Compatibility shim: the Devanagari scheme helpers live in the
//! `sanscript` crate (`sanscript::brahmic`); this module re-exports them
//! with the script-generic signatures md_curation call sites use.

use crate::error::Result;
use crate::transliteration;

pub use sanscript::brahmic::{
  is_accent_char, join_strings, remove_punctuation, remove_svaras, split_vyanjanas_and_svaras,
};

pub fn numerals_for_script(script: &str) -> Vec<char> {
  transliteration::numerals_for_script(script)
}

pub fn remove_numerals(text: &str, script: &str) -> String {
  transliteration::remove_numerals_for_script(text, script)
}

pub fn dot_for_numeric_ids(text: &str, script: &str) -> String {
  transliteration::dot_for_numeric_ids_for_script(text, script)
}

pub fn fix_lazy_anusvaara(text: &str, script: &str, omit_sam: bool, omit_yrl: bool) -> Result<String> {
  transliteration::fix_lazy_anusvaara_for_script(text, script, omit_sam, omit_yrl, true)
}

pub fn fix_lazy_anusvaara_full(
  text: &str,
  script: &str,
  omit_sam: bool,
  omit_yrl: bool,
  ignore_padaanta: bool,
) -> Result<String> {
  transliteration::fix_lazy_anusvaara_for_script(text, script, omit_sam, omit_yrl, ignore_padaanta)
}

pub fn replace_terminal_anusvaara(text: &str, script: &str) -> Result<String> {
  transliteration::replace_terminal_anusvaara_for_script(text, script)
}
