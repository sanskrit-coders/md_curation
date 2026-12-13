"""Thin Python shell over the Rust core (`md_curation._core`)."""

from md_curation import _core

Footnote = _core.Footnote

REF_PATTERN = _core.REF_PATTERN
DEFINITION_PATTERN = _core.DEFINITION_PATTERN

transform_footnote_marks = _core.transform_footnote_marks
define_footnotes_near_use = _core.define_footnotes_near_use
insert_definitions_near_use = _core.insert_definitions_near_use
extract_definitions = _core.extract_definitions
transform_definitions = _core.transform_definitions
to_latex_footnotes = _core.to_latex_footnotes
fix_intra_word_footnotes = _core.fix_intra_word_footnotes
fix_plain_footnotes = _core.fix_plain_footnotes
to_plain_footnotes = _core.to_plain_footnotes
fix_sup_footnotes = _core.fix_sup_footnotes
get_max_index = _core.get_max_index
inline_comments_to_footnotes = _core.inline_comments_to_footnotes
comments_to_footnotes = _core.comments_to_footnotes
split_clean_definition_group = _core.split_clean_definition_group
fix_ambuda_footnote_definition_groups = _core.fix_ambuda_footnote_definition_groups
insert_page_breaks = _core.insert_page_breaks
add_page_id_to_ref_ids = _core.add_page_id_to_ref_ids
make_ids_unique_per_def = _core.make_ids_unique_per_def
add_for_links = _core.add_for_links


def fix_footnotes_llm(content):
  return content


PLAIN_FN_REF_GUTEN = r"\[\\\[(\d+)\\\]\]\(#Foot.+?\)"
PLAIN_FN_DEF_GUTEN = r"\[\\\[(\d+)\\\]\]\(#FN.+?\)"
PLAIN_FN_REF_2SQ = r"\[\\?\[(\d+)\\?\]\]\(#.+?\)"
PLAIN_FN_DEF_2SQ = r"(?<=\n)\[\\?\[(\d+)\\?\]\]\(#.+?\)"
