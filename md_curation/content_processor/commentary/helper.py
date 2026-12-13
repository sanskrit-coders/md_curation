"""Thin Python shell over the Rust core (`md_curation._core`)."""

import regex

from indic_transliteration import sanscript

from md_curation import _core
from md_curation.utils import patterns

DEFAULT_AVATARIKA_PATTERNS = (
  r"अवतारिका",
  r"विनियोग(?!सङ्ग्रह|संग्रह)",
  r"प्रस्तावः",
  r"भूमिका",
  r"^विषयः$",
  r"^त्रिभुवनः\s*-\s*Note$",
)

DEFAULT_LEADING_COMPATIBLE_PATTERNS = (
  r"^मूलम्\s*[\(\-]\s*संयुक्तम्",
  r"^संयुक्त-मूलम्$",
  r"विस्तारः",
  r"^विश्वास-टिप्पनी(?:\s*-\s*.*)?$",
)

_MULA_OR_PADA_RE = regex.compile(r"^(?:मूलम्(?:\s*$|\s*-\s*(?!संयुक्तम्))|पद-?पाठः)")
_FRONTMATTER_RE = regex.compile(r"\A(?:\+\+\+.*?^\+\+\+|---.*?^---)\s*", flags=regex.DOTALL | regex.MULTILINE)
_INCLUDE_TITLE_VP_RE = regex.compile(r"title=[\"'][^\"']*विश्वास-प्रस्तुति")


class PrastutiItem(_core.PrastutiItemPy):
  """One top-level ``विश्वास-प्रस्तुतिः`` unit (inline ``<details>`` or external ``js_include``) in document order."""


def separate_parts(content, exclusion_pattern, inclusion_pattern=None, replacement=r"\1\n\n<details><summary>मूलम्</summary>\n\n\2\n</details>\n\n"):
  if inclusion_pattern is None:
    inclusion_pattern = f"[{patterns.DEVANAGARI}]"
  return _core.ch_separate_parts(content, exclusion_pattern, inclusion_pattern, replacement)


def transliterate_init_ids(content, id_pattern=r"॥ *([०-९]+) *॥", source_script=sanscript.DEVANAGARI, dest_script=sanscript.IAST):
  return _core.ch_transliterate_init_ids(content, id_pattern, source_script, dest_script)


def merge_adjacent_detail_wrappers(content, wrapper_names=("सर्वाष् टीकाः",), skip_js_includes=True):
  return _core.ch_merge_adjacent_detail_wrappers(content, list(wrapper_names), skip_js_includes)


def wrap_commentaries_in_details(
  content,
  block_name="सर्वाष् टीकाः",
  exclude=("विश्वास-प्रस्तुतिः",),
  avatarika_block_name=None,
  avatarika_patterns=DEFAULT_AVATARIKA_PATTERNS,
  leading_compatible_patterns=DEFAULT_LEADING_COMPATIBLE_PATTERNS,
  skip_js_includes=True,
  exclude_open_patterns=(),
  vp_pattern=r"विश्वास-प्रस्तुति",
  merge_adjacent_wrappers=False,
):
  return _core.ch_wrap_commentaries_in_details(
    content, block_name, list(exclude), avatarika_block_name,
    list(avatarika_patterns), list(leading_compatible_patterns),
    skip_js_includes, list(exclude_open_patterns), vp_pattern,
    merge_adjacent_wrappers)


def wrap_vedic_details(content, *args, **kwargs):
  return _core.ch_wrap_vedic_details(content)


def collapse_details_to_end(content, title="द्राविडी", title_pattern=None, separator="\n\n"):
  return _core.ch_collapse_details_to_end(content, title, title_pattern, separator)


def extract_prastuti_incipit(body, num_words=2, target_title_length=15, strip_svaras=False):
  return _core.ch_extract_prastuti_incipit(body, num_words, target_title_length, strip_svaras)


def add_verse_ids_to_prastuti(
  content,
  base_title="विश्वास-प्रस्तुतिः",
  num_words=2,
  target_title_length=15,
  include_incipit=True,
  replace_existing=False,
  metadata=None,
  sequential_ids=False,
  strip_svaras=False,
  preserve_paren_pattern=None,
):
  return _core.ch_add_verse_ids_to_prastuti(
    content, base_title, num_words, target_title_length, include_incipit,
    replace_existing, sequential_ids, strip_svaras, preserve_paren_pattern)


def iter_prastuti_sequence(content, base_title="विश्वास-प्रस्तुतिः", include_url_substrings=("vishvAsa-prastutiH/", "sarva-prastutiH/")):
  return _core.ch_iter_prastuti_sequence(content, base_title, list(include_url_substrings))


def find_interleaved_includes_in_vp_span(content, start_inline_idx, end_inline_idx, base_title="विश्वास-प्रस्तुतिः", include_url_substrings=("vishvAsa-prastutiH/", "sarva-prastutiH/")):
  return _core.ch_find_interleaved_includes_in_vp_span(content, start_inline_idx, end_inline_idx, base_title, list(include_url_substrings))


def split_vp_span_by_ext_includes(content, start_inline_idx, end_inline_idx, base_title="विश्वास-प्रस्तुतिः", include_url_substrings=("vishvAsa-prastutiH/", "sarva-prastutiH/")):
  return _core.ch_split_vp_span_by_ext_includes(content, start_inline_idx, end_inline_idx, base_title, list(include_url_substrings))


def move_detail_to_matching_file(dest_dir, source_file, dest_id_maker=None, dest_pattern=None, dest_title_pattern="मूलम्", source_pattern=r"(?<=\n|^)([\d०-९೦-೯]+).+\n", overwrite_pattern=None, overwrite_mode=None, dry_run=False, source_title_id_pattern=None, dest_body_pattern=r"॥ *[०-९]+ *॥"):
  return _core.ch_move_detail_to_matching_file(dest_dir, source_file, dest_id_maker, dest_pattern, dest_title_pattern, source_pattern, overwrite_pattern, overwrite_mode, dry_run, source_title_id_pattern, dest_body_pattern)


def upsert_detail_before_anchor(md_text, summary_title, body_text, anchor_title="मूलम्", fallback_position="start"):
  return _core.ch_upsert_detail_before_anchor(md_text, summary_title, body_text, anchor_title, fallback_position)


def reorder_cluster_details_before_anchor(body_text, titles_before=("English",), anchor_title="मूलम्", cluster_boundary_prefix="विश्वास-प्रस्तुतिः", wrapper_title="सर्वाष् टीकाः"):
  return _core.ch_reorder_cluster_details_before_anchor(body_text, list(titles_before), anchor_title, cluster_boundary_prefix, wrapper_title)
