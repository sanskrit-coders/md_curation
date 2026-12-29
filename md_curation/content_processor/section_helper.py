"""Thin Python shell over the Rust core (`md_curation._core`).

`section_headings_to_details` maps the bs4 `inserter` argument onto the
core's Before/After enum (custom inserters are rejected).
"""

from bs4.element import PageElement

from md_curation import _core

Section = _core.Section
HeadingMatch = _core.HeadingMatch
RawSection = _core.RawSection

get_lines_till_section = _core.get_lines_till_section
reduce_section_depth = _core.reduce_section_depth
convert_heading_style = _core.convert_heading_style
replace_standalone_dash_lines_with_underscores = _core.replace_standalone_dash_lines_with_underscores
get_sections = _core.get_sections
get_section = _core.get_section
repeat_sections_to_bold = _core.repeat_sections_to_bold
split_to_sections = _core.split_to_sections
get_section_lines = _core.get_section_lines
get_section_title = _core.get_section_title
get_init_content_lines = _core.get_init_content_lines
drop_sections = _core.drop_sections
deromanize_section_numbers = _core.deromanize_section_numbers
denumerify_section_titles = _core.denumerify_section_titles
add_init_words_to_section_titles = _core.add_init_words_to_section_titles
autonumber_section_lines = _core.autonumber_section_lines
autonumber = _core.autonumber
create_sections_from_terminal_digits = _core.create_sections_from_terminal_digits
section_hash_by_index = _core.section_hash_by_index
merge_sections = _core.merge_sections
section_contents_to_details = _core.section_contents_to_details
headings_to_bold = _core.headings_to_bold
fix_headers = _core.fix_headers
parse_outline_blocks = _core.parse_outline_blocks
prose_tokens_without_headings = _core.prose_tokens_without_headings
audit_headings = _core.audit_headings
apply_heading_outline = _core.apply_heading_outline
find_headings = _core.find_headings
split_raw_sections = _core.split_raw_sections
split_preamble_and_raw_sections = _core.split_preamble_and_raw_sections
strip_headings = _core.strip_headings
bold_to_headings = _core.bold_to_headings
shift_heading_levels = _core.shift_heading_levels
parse_bullet_list = _core.parse_bullet_list
format_bullet_list = _core.format_bullet_list
format_section = _core.format_section


def section_headings_to_details(content, prev_detail_title="मूलम्(.*)", title="विषयः", inserter=PageElement.insert_after):
  if inserter is PageElement.insert_after:
    inserter_after = True
  elif inserter is PageElement.insert_before:
    inserter_after = False
  else:
    raise TypeError("custom bs4 inserters are not supported by the Rust core; "
                    "pass PageElement.insert_after or PageElement.insert_before")
  return _core.section_headings_to_details(content, prev_detail_title, title, inserter_after)
