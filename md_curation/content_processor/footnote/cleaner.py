"""Thin Python shell over the Rust core (`md_curation._core`)."""

import regex

from md_curation import _core

DEF_LINE_RE = regex.compile(r"^(\[\^?[^\]\n:]+\]):(.*)$")
BRACKET_REF_RE = regex.compile(r"\[(\^?[^\]\n:]+?)\](?!:)")
PLAIN_NUM_RE = regex.compile(r"[०-९\d]+(?:\s*,\s*[०-९\d]+)*")
VERSE_NUM_RE = regex.compile(r"॥[^॥\n]*॥")
INLINE_DEF_RE = regex.compile(r"\[(\^?[^\]\n:]+)\]:")
STAR_BARE_RE = regex.compile(r"^\* (\S.*)$")
LIST_MARKER_RE = regex.compile(r"^(\* |\- |\+ |\d+[.)] )")

key_of = _core.cleaner_key_of
parse_details = _core.cleaner_parse_details
line_depths = _core.cleaner_line_depths
innermost_block = _core.cleaner_innermost_block
own_para = _core.cleaner_own_para
collect_refs = _core.cleaner_collect_refs
collect_bare_defs = _core.cleaner_collect_bare_defs
collect_gap_defs = _core.cleaner_collect_gap_defs
collect_inside_defs = _core.cleaner_collect_inside_defs
monotone_match = _core.cleaner_monotone_match
match_dangling_footnotes_sequentially = _core.match_dangling_footnotes_sequentially
match_dangling_star_footnotes = _core.match_dangling_star_footnotes
match_cross_file_footnotes = _core.match_cross_file_footnotes
match_lone_footnotes_in_directory = _core.match_lone_footnotes_in_directory
process_file = _core.cleaner_process_file


def is_star_key(key):
  return key == "*"
