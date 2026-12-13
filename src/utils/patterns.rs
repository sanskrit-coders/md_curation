//! Port of `md_curation.utils.patterns` — regex pattern constants.
//!
//! Values are byte-identical to the Python module (including the
//! `\uXXXX` escapes in `DEVANAGARI`/`ACCENTS`, which the regex engine
//! interprets inside character classes).

pub const PATTERN_NUM_SUTRA: &str = r"(?<=\n)([०-९\.]+) +.+(?=\n|$)";
// Python: r"(\S.+)॥ *([०-९\d\.\-–]+) *॥"
pub const PATTERN_SUTRA_DANDA: &str = r"(\S.+)॥ *([०-९\d\.\-–]+) *॥";
pub const PATTERN_SHLOKA: &str = r"(?<=\n)([^#\s<>\[\(][^#<>]+?)॥\s*([०-९\d\.।]+)\s*॥.*?(?=\n|$)";
pub const PATTERN_2LINE_SHLOKA: &str = r"(?<=\n|^)([^#\s<>\[\(][ \S]+?)।  +\n([^#\s<>\[\(][ \S]+?)[।॥ ]+\s*([०-९\d\.\-]+)\s*[।॥ ].*?(?=\n|$)";
// Fix: the Python constant's third group ends with \s* before (?:[।॥ ]).*? — see below.
pub const PATTERN_2LINE_SHLOKA_NUM_END: &str = r"(?<=\n|^)([^#\s<>\[\(][ \S]+?)।?  +\n([^#\s<>\[\(][ \S]+?)\s*([०-९\d\.]+)\s*[।॥ ]*?(?=\n|$)";
pub const PATTERN_2LINE_SHLOKA_2LINE_SEP_NUM_END: &str = r"(?<=\n|^)([^#\s<>\[\(][ \S]+?)।? *\n\n([^#\s<>\[\(][ \S]+?)\s*([०-९\d\.]+)\s*[।॥ ]*?(?=\n|$)";
pub const PATTERN_2LINE_SHLOKA_NO_NUM: &str = r"(?<=\n|^)([^#\s<>\[\(][ \S]+?)।  +\n([^#\s<>\[\(][ \S]+?)[॥।].*?(?=\n|$)";
pub const PATTERN_4LINE_SHLOKA_2LINE_SEP_NUM_END: &str = r"(?<=\n|^)([^#\s<>\[\(][ \S]+?) *\n\n([^#\s<>\[\(][ \S]+?) *। *\n\n([^#\s<>\[\(][ \S]+?) *\n\n([^#\s<>\[\(][ \S]+?)\s*([०-९\d\.]+)\s*[।॥ ]*?(?=\n|$)";
pub const PATTERN_MULTI_LINE_SHLOKA_DOUBLE_DANDA: &str = r"(?<=\n|^)(([^#\s<>\[][ \S]+?)।?  +\n)+?([^#\s<>\[\(][ \S]+?)॥(.*?)(?=\n|$)";
pub const PATTERN_4LINE_SHLOKA: &str = r"(?<=\n|^)(([^#\s<>\[][ \S]+?)।?  +\n){3}([^#\s<>\[\(][ \S]+?)॥ *([०-९\d\.\-–]+) *॥?.*?(?=\n|$)";
pub const PATTERN_4LINE_SHLOKA_PRENUM: &str = r"(?<=\n|^)(?P<shloka_id>[०-९\d\.\-–]+) *(([^#\s<>\[][ \S]+?)।?  +\n){3}([^#\s<>\[\(][ \S]+?)॥ *(?=\n|$)";
// PATTERN_MULTI_LINE_SHLOKA is an f-string in Python: fr"(?<=\n|^)(([^#\s<>\[][ \S]+?)।?  +\n)+?([^#\s<>\[\(][ \S]+?)॥ *([०-९\d\.\-–]+) *॥?.*?(?=\n|$)"
pub const PATTERN_MULTI_LINE_SHLOKA: &str = r"(?<=\n|^)(([^#\s<>\[][ \S]+?)।?  +\n)+?([^#\s<>\[\(][ \S]+?)॥ *([०-९\d\.\-–]+) *॥?.*?(?=\n|$)";
pub const PATTERN_MULTI_LINE_SHLOKA_BOLDED: &str = r"(?<=\n|^)\*\*(([^#\s<>\[][ \S]+?)।?  +\n){1,3}([^#\s<>\[\(][ \S]+?)॥ *([०-९\d\.]+) *॥\*\*.*?(?=\n|$)";

/// * instead of {1,4} would lead to timeouts.
pub const PATTERN_DANDA_END_SHLOKA: &str = r"(?<=\n|^)([^#\s<>\[\(][ \S।॥]+?[।॥\s]*){1,4}॥\s*([०-९\d\.]+)\s*॥";

pub const PATTERN_BOLDED_QUOTED_SHLOKA: &str = r"(?<=\n\n|^)\> \*\*([\s\S]+?[०-९ ]+॥.*)(?=\n\n)";
pub const PATTERN_BOLD_LINES: &str = r"(?<=\n\n|^)\*\*([^*]+?)()\*\*(?= *\n\n)";

pub const FOOTNOTE_DEFINITION: &str = r"\n(\[\^.+?\]):[\s\S]+?(?=[\n\[])";

pub const JS_COMMENTS: &str = r"\+\+\+\([\s\S]+?\)\+\+\+";

/// `DevanagariScheme.PATTERN_BASE_BLOCK` in indic_transliteration.
pub const DEVANAGARI: &str = r"\u0900-ॿ";
pub const DEVANAGARI_OR_LATIN_WORD: &str = r"[\u0900-\u097F\w]+";
// Devanagari patterns — see sanscript.brahmic.DevanagariScheme
pub const ALL_DIGITS: &str = r"[०-९\d೦-೯]";
pub const LOWER_CASE_ISO: &str = "[a-zāīūṛr̥ēōṅñṇṭḍṣśḷṁṃḥḻṉṟäü]";
pub const UPPER_CASE_ISO: &str = "[A-ZĀĪŪṚR̥ĒŌṄÑṆṬḌṢŚḶṀṂḤḺṈṞÜ]";
/// `accent.ACCENTS_PATTERN` in indic_transliteration.
pub const ACCENTS: &str = r"[\u1CD0-\u1CE8\u1CF9\u1CFA\uA8E0-\uA8F1\u0951-\u0954\u0957]";
pub const NON_DEV_PUNCT: &str = r##"[\.\(\)\[\],;+\*_\-:'\"#$\^/%@~!&=]"##;
// devanagari block, accents, punctuations, spaces, digits
pub const DEVANAGARI_LINE_SYMBOLS: &str =
  r##"[\u0900-ॿ\u1CD0-\u1CE8\u1CF9\u1CFA\uA8E0-\uA8F1\u0951-\u0954\u0957\.\(\)\[\],;+\*_\-:'\"#$\^/%@~!&= \t\d]"##;
// DEVANAGARI_BLOCK = f"{DEVANAGARI}{DEVANAGARI_LINE_SYMBOLS}*" — note DEVANAGARI
// here is the bare range text (not bracketed), as in Python.
pub const DEVANAGARI_BLOCK: &str = concat!(
  r"\u0900-ॿ",
  r##"[\u0900-ॿ\u1CD0-\u1CE8\u1CF9\u1CFA\uA8E0-\uA8F1\u0951-\u0954\u0957\.\(\)\[\],;+\*_\-:'\"#$\^/%@~!&= \t\d]*"##
);
pub const PUNCT: &str = r##"[।॥[\.\(\)\[\],;+\*_\-:'\"#$\^/%@~!&=]]"##;

pub const TAMIL: &str = "[ஂ-௺]";
pub const TAMIL_ENG_DIGITS: &str = "[ஂ-௺0-9]"; // \d matches ०-९ in py, but not in intellij!
pub const TAMIL_BLOCK: &str = r"(?<=^|\n)([^\n]*[ஂ-௺][^\n]*\n)+(?=$|\n)";
