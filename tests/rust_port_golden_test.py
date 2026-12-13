"""Golden tests promoted from the Rust-port differential harness (diff_md1).

Expected values were verified byte-identical against the pre-port Python
implementations during migration; they now pin the Rust-backed behavior.
"""

import pytest

from md_curation import _core, table_to_spreadsheet as tbl
from md_curation.utils import patterns, text_utils

pytest.importorskip("md_curation._core")


PATTERNS_GOLDEN = {'ACCENTS': '[\\u1CD0-\\u1CE8\\u1CF9\\u1CFA\\uA8E0-\\uA8F1\\u0951-\\u0954\\u0957]', 'ALL_DIGITS': '[०-९\\d೦-೯]', 'DEVANAGARI': '\\u0900-ॿ', 'DEVANAGARI_BLOCK': '\\u0900-ॿ[\\u0900-ॿ\\u1CD0-\\u1CE8\\u1CF9\\u1CFA\\uA8E0-\\uA8F1\\u0951-\\u0954\\u0957\\.\\(\\)\\[\\],;+\\*_\\-:\'\\"#$\\^/%@~!&= \\t\\d]*', 'DEVANAGARI_LINE_SYMBOLS': '[\\u0900-ॿ\\u1CD0-\\u1CE8\\u1CF9\\u1CFA\\uA8E0-\\uA8F1\\u0951-\\u0954\\u0957\\.\\(\\)\\[\\],;+\\*_\\-:\'\\"#$\\^/%@~!&= \\t\\d]', 'DEVANAGARI_OR_LATIN_WORD': '[\\u0900-\\u097F\\w]+', 'FOOTNOTE_DEFINITION': '\\n(\\[\\^.+?\\]):[\\s\\S]+?(?=[\\n\\[])', 'JS_COMMENTS': '\\+\\+\\+\\([\\s\\S]+?\\)\\+\\+\\+', 'LOWER_CASE_ISO': '[a-zāīūṛr̥ēōṅñṇṭḍṣśḷṁṃḥḻṉṟäü]', 'NON_DEV_PUNCT': '[\\.\\(\\)\\[\\],;+\\*_\\-:\'\\"#$\\^/%@~!&=]', 'PATTERN_2LINE_SHLOKA': '(?<=\\n|^)([^#\\s<>\\[\\(][ \\S]+?)।  +\\n([^#\\s<>\\[\\(][ \\S]+?)[।॥ ]+\\s*([०-९\\d\\.\\-]+)\\s*[।॥ ].*?(?=\\n|$)', 'PATTERN_2LINE_SHLOKA_2LINE_SEP_NUM_END': '(?<=\\n|^)([^#\\s<>\\[\\(][ \\S]+?)।? *\\n\\n([^#\\s<>\\[\\(][ \\S]+?)\\s*([०-९\\d\\.]+)\\s*[।॥ ]*?(?=\\n|$)', 'PATTERN_2LINE_SHLOKA_NO_NUM': '(?<=\\n|^)([^#\\s<>\\[\\(][ \\S]+?)।  +\\n([^#\\s<>\\[\\(][ \\S]+?)[॥।].*?(?=\\n|$)', 'PATTERN_2LINE_SHLOKA_NUM_END': '(?<=\\n|^)([^#\\s<>\\[\\(][ \\S]+?)।?  +\\n([^#\\s<>\\[\\(][ \\S]+?)\\s*([०-९\\d\\.]+)\\s*[।॥ ]*?(?=\\n|$)', 'PATTERN_4LINE_SHLOKA': '(?<=\\n|^)(([^#\\s<>\\[][ \\S]+?)।?  +\\n){3}([^#\\s<>\\[\\(][ \\S]+?)॥ *([०-९\\d\\.\\-–]+) *॥?.*?(?=\\n|$)', 'PATTERN_4LINE_SHLOKA_2LINE_SEP_NUM_END': '(?<=\\n|^)([^#\\s<>\\[\\(][ \\S]+?) *\\n\\n([^#\\s<>\\[\\(][ \\S]+?) *। *\\n\\n([^#\\s<>\\[\\(][ \\S]+?) *\\n\\n([^#\\s<>\\[\\(][ \\S]+?)\\s*([०-९\\d\\.]+)\\s*[।॥ ]*?(?=\\n|$)', 'PATTERN_4LINE_SHLOKA_PRENUM': '(?<=\\n|^)(?P<shloka_id>[०-९\\d\\.\\-–]+) *(([^#\\s<>\\[][ \\S]+?)।?  +\\n){3}([^#\\s<>\\[\\(][ \\S]+?)॥ *(?=\\n|$)', 'PATTERN_BOLDED_QUOTED_SHLOKA': '(?<=\\n\\n|^)\\> \\*\\*([\\s\\S]+?[०-९ ]+॥.*)(?=\\n\\n)', 'PATTERN_BOLD_LINES': '(?<=\\n\\n|^)\\*\\*([^*]+?)()\\*\\*(?= *\\n\\n)', 'PATTERN_DANDA_END_SHLOKA': '(?<=\\n|^)([^#\\s<>\\[\\(][ \\S।॥]+?[।॥\\s]*){1,4}॥\\s*([०-९\\d\\.]+)\\s*॥', 'PATTERN_MULTI_LINE_SHLOKA': '(?<=\\n|^)(([^#\\s<>\\[][ \\S]+?)।?  +\\n)+?([^#\\s<>\\[\\(][ \\S]+?)॥ *([०-९\\d\\.\\-–]+) *॥?.*?(?=\\n|$)', 'PATTERN_MULTI_LINE_SHLOKA_BOLDED': '(?<=\\n|^)\\*\\*(([^#\\s<>\\[][ \\S]+?)।?  +\\n){1,3}([^#\\s<>\\[\\(][ \\S]+?)॥ *([०-९\\d\\.]+) *॥\\*\\*.*?(?=\\n|$)', 'PATTERN_MULTI_LINE_SHLOKA_DOUBLE_DANDA': '(?<=\\n|^)(([^#\\s<>\\[][ \\S]+?)।?  +\\n)+?([^#\\s<>\\[\\(][ \\S]+?)॥(.*?)(?=\\n|$)', 'PATTERN_NUM_SUTRA': '(?<=\\n)([०-९\\.]+) +.+(?=\\n|$)', 'PATTERN_SHLOKA': '(?<=\\n)([^#\\s<>\\[\\(][^#<>]+?)॥\\s*([०-९\\d\\.।]+)\\s*॥.*?(?=\\n|$)', 'PATTERN_SUTRA_DANDA': '(\\S.+)॥ *([०-९\\d\\.\\-–]+) *॥', 'PUNCT': '[।॥[\\.\\(\\)\\[\\],;+\\*_\\-:\'\\"#$\\^/%@~!&=]]', 'TAMIL': '[ஂ-௺]', 'TAMIL_BLOCK': '(?<=^|\\n)([^\\n]*[ஂ-௺][^\\n]*\\n)+(?=$|\\n)', 'TAMIL_ENG_DIGITS': '[ஂ-௺0-9]', 'UPPER_CASE_ISO': '[A-ZĀĪŪṚR̥ĒŌṄÑṆṬḌṢŚḶṀṂḤḺṈṞÜ]'}


def test_patterns_constants():
  for name, expected in PATTERNS_GOLDEN.items():
    assert getattr(patterns, name) == expected, name


TU_CASES = [('fix_lazy_anusvaara', {'text': 'saṁskṛtam saṁgacchati ग्रामं गच्छति', 'script': 'devanagari'}, 'saṁskṛtam saṁgacchati ग्रामं गच्छति'), ('fix_lazy_anusvaara', {'text': 'संस्कृतम्', 'script': 'devanagari'}, 'संस्कृतम्'), ('fix_lazy_anusvaara', {'text': 'a [[old|saṁskṛtam]] b', 'script': 'devanagari', 'preserve_brackets': True}, 'a [[old|saṁskṛtam]] b'), ('remove_parenthized_text', {'text': 'a [x] b +++(gloss (in) ner)+++ c (paren) d'}, 'a  b  c  d'), ('title_from_text', {'text': 'विद्या धर्मशास्त्रस्य चरमं रहस्यम् अस्ति'}, 'विद्या धर्मशास्त्रस्य'), ('title_from_text', {'text': 'saṁskṛtam vidyā dharmasya', 'num_words': 2, 'target_title_length': 24, 'script': 'iast'}, 'sam̐skṛtam vidyā'), ('title_from_text', {'text': '', 'title_id': 'x1'}, 'x1 None'), ('title_from_text', {'text': 'एकः लम्बः शीर्षकः अत्र अस्ति इति', 'num_words': 5, 'target_title_length': 10}, 'एकः लम्बः'), ('detect_vishvaasa_mods', {'content': '**bold** - <details>'}, (True, 0.85)), ('detect_vishvaasa_mods', {'content': '+++(x)+++'}, (True, 1.0)), ('fix_svara_duplicates', {'text': 'क॑॑क॒॒x'}, 'क॑क॒x'), ('svara_post_yogavaaha', {'text': 'क॑ं क॒ः'}, 'क॑ं क॒ः')]


@pytest.mark.parametrize("fname,kwargs,expected", TU_CASES)
def test_text_utils_golden(fname, kwargs, expected):
  assert getattr(text_utils, fname)(**kwargs) == expected


NED_CASES = [('saṁskṛtam', 'samskrta', {}, 0.333, (False, 0.333)), ('vidyā', 'vidya', {'strip_svaras': True}, 0.2, (False, 0.2)), ('धर्मः', 'धर्म', {}, 0.2, (False, 0.2)), ('', '', {}, 0.0, (True, 0.0)), ('कृष्ण', 'krishna', {}, 1.0, (False, 1.0))]


@pytest.mark.parametrize("a,b,kw,exp_ned,exp_match", NED_CASES)
def test_edit_distance_golden(a, b, kw, exp_ned, exp_match):
  assert text_utils.normalized_edit_distance(a, b, **kw) == exp_ned
  assert text_utils.edit_distance_match(a, b, **kw) == exp_match


def test_tables_golden():
  md = '# T\n\n| Name | Value |\n| --- | --- |\n| a **b** | `x|y` |\n| [link](u) | &amp; |\n\n```md\n| not | table |\n| --- | --- |\n```\n\ntext\n\n| A | B |\n|:---|---:|\n| 1 | 2 |\n| 3 |\n'
  assert tbl.convert_markdown_tables(md, table_index=1) == '[[data]]\nName = "a b"\nValue = "x|y"\n\n[[data]]\nName = "link"\nValue = "&"\n'
  assert tbl.convert_markdown_tables(md, table_index=2) == '[[data]]\nA = "1"\nB = "2"\n\n[[data]]\nA = "3"\nB = ""\n'
  for cell, expected in {'a **b** c': 'a b c', '`code | x`': 'code | x', '[t](u) ![alt](i)': 't alt', '<br> x &nbsp; y': 'x y', '__u__ *i*': 'u i', 'a\\|b': 'a\\|b'}.items():
    assert tbl.clean_cell(cell) == expected
