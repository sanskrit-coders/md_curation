"""Thin Python shell over the Rust core (`md_curation._core`)."""

from md_curation import _core


def remove_fake_linebreaks(content, *args, **kwargs):
  return _core.sp_remove_fake_linebreaks(content)


remove_fake_newlines_safe = _core.sp_remove_fake_newlines_safe


def fix_indented_quotations(content, *args, **kwargs):
  return _core.sp_fix_indented_quotations(content)


markdownify_newlines = _core.sp_markdownify_newlines


def dehyphenate_interline_words_devanAgarI(text):
  return _core.sp_dehyphenate_interline_words_devanagari(text)


dehyphenate_interline_words_devanagari = dehyphenate_interline_words_devanAgarI
make_md_verse_lines = _core.sp_make_md_verse_lines
fix_danda_spaces = _core.sp_fix_danda_spaces
make_lines_end_with_pattern = _core.sp_make_lines_end_with_pattern


def dehyphenate_sanskrit_verse_line_endings(content, script="devanagari"):
  return _core.sp_dehyphenate_sanskrit_verse_line_endings(content, script)


def make_paras(content, *args, **kwargs):
  return _core.sp_make_paras(content)


fix_markup = _core.sp_fix_markup
fix_ut_dharmashaastra_markup = _core.sp_fix_ut_dharmashaastra_markup
empty_line_around_quotes = _core.sp_empty_line_around_quotes
remove_excess_newlines = _core.sp_remove_excess_newlines
