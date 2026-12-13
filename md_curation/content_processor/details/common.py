"""Thin Python shell over the Rust core (`md_curation._core`)."""

import logging

from md_curation import _core

DetailBlock = _core.DetailBlock
DetailTitleCapture = _core.DetailTitleCapture

check_details_balanced = _core.check_details_balanced
count_details_tags = _core.count_details_tags
find_detail_captures_by_title_id = _core.find_detail_captures_by_title_id
get_detail_int_map = _core.get_detail_int_map
get_js_include_spans = _core.get_js_include_spans
get_top_level_detail_spans = _core.get_top_level_detail_spans
has_balanced_details = _core.has_balanced_details
is_js_include_open_tag = _core.is_js_include_open_tag
normalize_details_spacing = _core.normalize_details_spacing
parse_details = _core.parse_details
parse_top_level_details = _core.parse_top_level_details
remove_details = _core.remove_details
replace_detail_blocks = _core.replace_detail_blocks
split_details_and_gaps = _core.split_details_and_gaps
transform_outside_spans = _core.transform_outside_spans
transform_top_level_details = _core.transform_top_level_details

# Legacy compiled regexes retained for bs4-era helper modules that import
# them from this module (include/seeker.py).
import regex as _regex

_DETAIL_TAG_RE = _regex.compile(r"</details\s*>|<details\b([^>]*)>", flags=_regex.IGNORECASE)
_DIV_TAG_RE = _regex.compile(r"<div\b[^>]*>|</div>", flags=_regex.IGNORECASE)
_JS_INCLUDE_CLASS_RE = _regex.compile(
  r"""\bclass=(?:"[^"]*\bjs_include\b[^"]*"|'[^']*\bjs_include\b[^']*'|js_include\b)""",
  flags=_regex.IGNORECASE,
)
_SUMMARY_RE = _regex.compile(r"<summary\b[^>]*>(.*?)</summary\s*>", flags=_regex.DOTALL | _regex.IGNORECASE)
_OPEN_DETAIL_TAG_RE = _regex.compile(r"<details\b", flags=_regex.IGNORECASE)


def _denumerify(title):
  import regex
  from md_curation.utils import patterns
  title = regex.sub(patterns.ALL_DIGITS, "", title)
  title = regex.sub("[ -]*$", "", title)
  return title


def _get_number(title):
  import regex
  from md_curation.utils import patterns
  matches = regex.findall(f"{patterns.ALL_DIGITS}+", title)
  if len(matches) > 0:
    return matches[-1]
  else:
    return None


def _normalize_spaces(content):
  import regex
  content = regex.sub(r"(?<=\n)(<\w+)", r"\n\n\1", content)
  content = regex.sub(r"\n *\n *\s+", "\n\n", content)
  return content


def _remap_source_matches(source_map, dest_matches):
  if len(dest_matches) != len(source_map):
    logging.info(f"Skipping re-indexing. Lengths do not match. {len(dest_matches)} != {len(source_map)}")
    return source_map

  source_match_map_new = {}
  successful_mappings = 0

  source_values = source_map.values()
  for dest_match, source_value in zip(dest_matches, source_values):
    index_src = _core.detect_script(dest_match.group(1))
    index_str = _core.transliterate(dest_match.group(1), index_src, "iast")

    if not index_str.isnumeric():
      logging.warning("Could not get numeric index for: %s. Skipping this entry.", dest_match.group())
      continue

    index = int(index_str)

    if index in source_match_map_new:
      logging.warning("Duplicate index %d found in destination matches. Overwriting previous value.", index)

    source_match_map_new[index] = source_value
    successful_mappings += 1

  if successful_mappings != len(source_map):
    logging.error("Re-indexing failed. The original map will be used.")
    return source_map

  logging.info("Successfully re-indexed %d out of %d entries.", successful_mappings, len(source_map))
  return source_match_map_new
