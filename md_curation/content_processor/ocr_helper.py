"""Thin Python shell over the Rust core (`md_curation._core`)."""

import os
import tempfile
from pathlib import Path

import regex

from md_curation import _core

LLM_PROOFREADING_STATE_SUMMARY = "LLM proofreading state"

_PAGE_ID_CORE_PATTERN = (
  r"[0-9]+[a-zA-Z]?"
  r"|(?=[ivxlcdmIVXLCDM]+\]\])(?i:m{0,4}(?:cm|cd|d?c{0,3})(?:xc|xl|l?x{0,3})(?:ix|iv|v?i{0,3}))"
)
_PAGE_MARKER_PATTERN = rf"\[\[P({_PAGE_ID_CORE_PATTERN})\]\]"
_PAGE_MARKER_RE = regex.compile(_PAGE_MARKER_PATTERN)
_UNSPACED_PAGE_MARKER_RE = regex.compile(rf"\S*({_PAGE_MARKER_PATTERN})\S*")

KANNADA_DIGIT_MAP = _core.ocr_kannada_digit_map()
KANNADA_SCRIPT_RE = "[\u0c80-\u0cff]"
KANNADA_ORNAMENT_RE = "[\u0c85-\u0cb9]"
SEAL_STAMP_GARBAGE_RE = (
  "[\u0980-\u0c7f\u0d00-\u0d7f\u0e00-\u0eff\u0f00-\u0fff"
  "\u0600-\u06ff\u0590-\u05ff\u1000-\u109f\u1200-\u137f\u1780-\u17ff"
  "\u3000-\u9fff\uac00-\ud7af\uf900-\ufaff]"
)

def get_gemini_flash_mangled_sanskrit_files(dir_path, regex_filter=r"\[\[[^\|]+\|(.+?)\]\]", regex_min=5, hyphenated_min=20):
  return _core.ocr_get_gemini_flash_mangled_sanskrit_files(str(dir_path), regex_filter, regex_min, hyphenated_min)


fix_iast_for_pdfs = _core.ocr_fix_iast_for_pdfs
fix_shuunya_ansvaaras = _core.ocr_fix_shuunya_ansvaaras
fix_google_ocr_devanaagarii = _core.ocr_fix_google_ocr_devanaagarii
fix_mid_shloka_empty_lines = _core.ocr_fix_mid_shloka_empty_lines
fix_dandas = _core.ocr_fix_dandas
fix_tables = _core.ocr_fix_tables
misc_manipravaala_typos = _core.ocr_misc_manipravaala_typos


def misc_sanskrit_typos(text, strict=False, *args, **kwargs):
  return _core.ocr_misc_sanskrit_typos(text, strict)


fix_line_end_dashes = _core.ocr_fix_line_end_dashes
fix_avagraha_quotations = _core.ocr_fix_avagraha_quotations
fix_hyphenation = _core.ocr_fix_hyphenation
fix_gemini_flash_errors = _core.ocr_fix_gemini_flash_errors
replace_casewise = _core.ocr_replace_casewise
fix_google_ocr_iast_iso = _core.ocr_fix_google_ocr_iast_iso
strip_word_continuation_dashes = _core.ocr_strip_word_continuation_dashes
fix_typos = _core.ocr_fix_typos
fix_foxit = _core.ocr_fix_foxit
fix_poppler_ocular = _core.ocr_fix_poppler_ocular
fix_dangling_maatraas = _core.ocr_fix_dangling_maatraas
fix_pandoc_md = _core.ocr_fix_pandoc_md


def _coerce_md_file(md_file):
  from md_curation.file import MdFile
  if isinstance(md_file, MdFile):
    return md_file
  return MdFile(file_path=str(md_file))


def strip_llm_proofreading_state(text):
  return _core.ocr_strip_llm_proofreading_state(text)


def get_llm_proofreading_state(md_file):
  md = _coerce_md_file(md_file)
  if not os.path.exists(md.file_path):
    return None
  return _core.ocr_get_llm_proofreading_state_path(md.file_path)


def set_llm_proofreading_state(md_file, state_text, dry_run=False):
  md = _coerce_md_file(md_file)
  return _core.ocr_set_llm_proofreading_state_path(md.file_path, state_text, dry_run)


def remove_llm_proofreading_state(md_file, dry_run=False):
  md = _coerce_md_file(md_file)
  if not os.path.exists(md.file_path):
    return False
  return _core.ocr_remove_llm_proofreading_state_path(md.file_path, dry_run)


def complete_llm_proofreading(md_file, proofreader_name, dry_run=False):
  name = "" if proofreader_name is None else str(proofreader_name).strip()
  if not name:
    raise ValueError("proofreader_name must be non-empty")
  md = _coerce_md_file(md_file)
  return _core.ocr_complete_llm_proofreading_path(md.file_path, name, dry_run)


def clean_raw_ocr_for_ingest(text, *, extra_watermarks=(), strip_asterisks=True, strip_headings=True, escape_brackets_and_pipes=True, unwrap_latin_hyphens=True):
  return _core.ocr_clean_raw_ocr_for_ingest(
    text,
    extra_watermarks=list(extra_watermarks),
    strip_asterisks=strip_asterisks,
    strip_headings=strip_headings,
    escape_brackets_and_pipes=escape_brackets_and_pipes,
    unwrap_latin_hyphens=unwrap_latin_hyphens,
  )


def format_pending_todo_block(done_summary="", pending_summary=""):
  return _core.ocr_format_pending_todo_block(done_summary, pending_summary)


def strip_pending_todo(text):
  return _core.ocr_strip_pending_todo(text)


def set_pending_todo_in_text(content, done_summary="", pending_summary=""):
  return _core.ocr_set_pending_todo_in_text(content, done_summary, pending_summary)


def set_pending_todo(md_file, done_summary="", pending_summary="", dry_run=False):
  md = _coerce_md_file(md_file)
  return _core.ocr_set_pending_todo_path(md.file_path, done_summary, pending_summary, dry_run)


def remove_pending_todo(md_file, dry_run=False):
  md = _coerce_md_file(md_file)
  if not os.path.exists(md.file_path):
    return False
  return _core.ocr_remove_pending_todo_path(md.file_path, dry_run)


def add_index_pending_todo(index_md_file, item_name, note, dry_run=False):
  md = _coerce_md_file(index_md_file)
  return _core.ocr_add_index_pending_todo_path(md.file_path, item_name, note, dry_run)


def convert_legacy_pending_todo_blockquotes(text):
  return _core.ocr_convert_legacy_pending_todo_blockquotes(text)


def validate_proofread_markdown(text, *, expected_pages=None, ignore_html_tags=(), check_headings=False, ignore_unspaced_page_markers=False, strict_markers=False, check_vertical_scrambles=False):
  return _core.ocr_validate_proofread_markdown(
    text, expected_pages=expected_pages,
    ignore_html_tags=list(ignore_html_tags),
    check_headings=check_headings,
    ignore_unspaced_page_markers=ignore_unspaced_page_markers,
    strict_markers=strict_markers,
    check_vertical_scrambles=check_vertical_scrambles)


def audit_proofread_dir(dir_path, *, ignore_html_tags=("details", "summary", "img", "br"), check_headings=False, ignore_unspaced_page_markers=False, strict_markers=False, check_vertical_scrambles=False, include_index_files=False, skip_dir_names=("local",)):
  return _core.ocr_audit_proofread_dir(
    str(dir_path), ignore_html_tags=list(ignore_html_tags),
    check_headings=check_headings,
    ignore_unspaced_page_markers=ignore_unspaced_page_markers,
    strict_markers=strict_markers,
    check_vertical_scrambles=check_vertical_scrambles,
    include_index_files=include_index_files,
    skip_dir_names=list(skip_dir_names))


def audit_cross_file_pages(dir_path, *, expected_start=None, expected_end=None, include_index_files=False, skip_dir_names=("local",)):
  return _core.ocr_audit_cross_file_pages(
    str(dir_path), expected_start=expected_start, expected_end=expected_end,
    include_index_files=include_index_files,
    skip_dir_names=list(skip_dir_names))


def scan_sanskrit_markdown_hygiene(text, *, skip_mulam=True, min_long_word_len=38):
  return _core.ocr_scan_sanskrit_markdown_hygiene(text, skip_mulam=skip_mulam, min_long_word_len=min_long_word_len)


def audit_sanskrit_markdown_hygiene_dir(dir_path, *, skip_mulam=True, min_long_word_len=38, include_index_files=False, skip_dir_names=("local",)):
  return _core.ocr_audit_sanskrit_markdown_hygiene_dir(
    str(dir_path), skip_mulam=skip_mulam, min_long_word_len=min_long_word_len,
    include_index_files=include_index_files,
    skip_dir_names=list(skip_dir_names))


find_vertical_line_scrambles = _core.ocr_find_vertical_line_scrambles
detect_faux_bold_stuttering = _core.ocr_detect_faux_bold_stuttering
clean_faux_bold_stuttering = _core.ocr_clean_faux_bold_stuttering


def assess_ocr_quality(text, *, min_chars_per_page=80, allow_cjk_or_arabic=False, max_stray_script_chars=3, soft_cap_ratio=0.20):
  return _core.ocr_assess_ocr_quality(
    text, min_chars_per_page=min_chars_per_page,
    allow_cjk_or_arabic=allow_cjk_or_arabic,
    max_stray_script_chars=max_stray_script_chars,
    soft_cap_ratio=soft_cap_ratio)


normalize_ocr_line = _core.ocr_normalize_ocr_line
longest_increasing_page_sequence = _core.ocr_longest_increasing_page_sequence


def is_running_header_line(line, *, book_running_headers=(), topic_running_headers=(), header_slop=12):
  return _core.ocr_is_running_header_line(
    line, book_running_headers=list(book_running_headers),
    topic_running_headers=list(topic_running_headers),
    header_slop=header_slop)


def strip_running_header_affix(line, *, book_running_headers=(), max_affix_slop=10):
  return _core.ocr_strip_running_header_affix(
    line, book_running_headers=list(book_running_headers),
    max_affix_slop=max_affix_slop)


def split_glued_page_numbers(lines, *, book_running_headers=(), topic_running_headers=(), max_page, digit_map=None, small_page_threshold=18):
  return _core.ocr_split_glued_page_numbers(
    list(lines), max_page,
    book_running_headers=list(book_running_headers),
    topic_running_headers=list(topic_running_headers),
    digit_map=digit_map,
    small_page_threshold=small_page_threshold)


def detect_page_number_map(lines, start_ln, end_ln, *, book_running_headers=(), topic_running_headers=(), max_page, digit_map=None, exclude_lns=None, small_page_threshold=18, header_slop=12):
  return _core.ocr_detect_page_number_map(
    list(lines), start_ln, end_ln, max_page,
    book_running_headers=list(book_running_headers),
    topic_running_headers=list(topic_running_headers),
    digit_map=digit_map,
    exclude_lns=list(exclude_lns) if exclude_lns is not None else None,
    small_page_threshold=small_page_threshold,
    header_slop=header_slop)


def is_garbage_ocr_line(line, *, near_header=False, garbage_char_pattern=None, script_char_pattern=None, script_hit_min=6, single_ornament_pattern=None):
  return _core.ocr_is_garbage_ocr_line(
    line, near_header=near_header,
    garbage_char_pattern=garbage_char_pattern,
    script_char_pattern=script_char_pattern,
    script_hit_min=script_hit_min,
    single_ornament_pattern=single_ornament_pattern)


extract_page_segments = _core.ocr_extract_page_segments


def decolumnize_two_column_page(text, *, split_col=None, min_gap_spaces=4, column_pipe=True, unwrap_latin_hyphens=False):
  return _core.ocr_decolumnize_two_column_page(
    text, split_col=split_col, min_gap_spaces=min_gap_spaces,
    column_pipe=column_pipe, unwrap_latin_hyphens=unwrap_latin_hyphens)


def decolumnize_two_column_markdown(text, **kwargs):
  return _core.ocr_decolumnize_two_column_markdown(
    text,
    split_col=kwargs.get("split_col"),
    min_gap_spaces=kwargs.get("min_gap_spaces", 4),
    column_pipe=kwargs.get("column_pipe", True),
    unwrap_latin_hyphens=kwargs.get("unwrap_latin_hyphens", False))


def segment_reference_entries(text, *, unwrap_latin_hyphens=False):
  return _core.ocr_segment_reference_entries(text, unwrap_latin_hyphens=unwrap_latin_hyphens)


def align_entries_to_pages(entries, ocr_text, *, step_cost=0.01, skip_penalty=0.08, min_score=0.35):
  return _core.ocr_align_entries_to_pages(
    list(entries), ocr_text, step_cost=step_cost,
    skip_penalty=skip_penalty, min_score=min_score)


def insert_page_markers_from_witness(entries, ocr_text, **kwargs):
  return _core.ocr_insert_page_markers_from_witness(
    list(entries), ocr_text,
    step_cost=kwargs.get("step_cost", 0.01),
    skip_penalty=kwargs.get("skip_penalty", 0.08),
    min_score=kwargs.get("min_score", 0.35))


def reorder_page_entries_by_witness(ocr_blocks, witness_entries, *, min_score=0.25):
  return _core.ocr_reorder_page_entries_by_witness(
    list(ocr_blocks), list(witness_entries), min_score=min_score)


def _image_path_for(image_or_path):
  """Return (path_str, cleanup_path_or_None) for a path or PIL Image input."""
  if isinstance(image_or_path, (str, Path)):
    return str(image_or_path), None
  fd, tmp = tempfile.mkstemp(suffix=".png")
  os.close(fd)
  image_or_path.save(tmp)
  return tmp, tmp


def find_column_split_fraction(image_or_path, *, search_range=(0.42, 0.58), y_range=(0.12, 0.90)):
  path_str, cleanup = _image_path_for(image_or_path)
  try:
    return _core.ocr_find_column_split_fraction_in_file(path_str)
  finally:
    if cleanup is not None:
      os.unlink(cleanup)


def split_two_column_image(image_path, output_dir=None, *, gutter=None, overlap=0.02, margin_x=0.02, y_crop=(0.0, 1.0), suffix_format="_c{col}.png"):
  path_str, cleanup = _image_path_for(image_path)
  try:
    if output_dir is None:
      with tempfile.TemporaryDirectory() as tmp_dir:
        left_s, right_s = _core.ocr_split_two_column_image_to_dir(
          path_str, tmp_dir, gutter=gutter, overlap=overlap,
          margin_x=margin_x, y_crop=y_crop, suffix_format=suffix_format)
        from PIL import Image
        return Image.open(left_s).copy(), Image.open(right_s).copy()
    left_s, right_s = _core.ocr_split_two_column_image_to_dir(
      path_str, str(output_dir), gutter=gutter, overlap=overlap,
      margin_x=margin_x, y_crop=y_crop, suffix_format=suffix_format)
    return Path(left_s), Path(right_s)
  finally:
    if cleanup is not None:
      os.unlink(cleanup)


def split_two_column_images(image_paths_or_dir, output_dir, *, extensions=(".png", ".jpg", ".jpeg", ".tif", ".tiff", ".webp"), **kwargs):
  opts = dict(
    gutter=kwargs.get("gutter"),
    overlap=kwargs.get("overlap", 0.02),
    margin_x=kwargs.get("margin_x", 0.02),
    y_crop=kwargs.get("y_crop", (0.0, 1.0)),
    suffix_format=kwargs.get("suffix_format", "_c{col}.png"),
  )
  if isinstance(image_paths_or_dir, (str, Path)):
    pairs = _core.ocr_split_two_column_images_from_dir(
      str(image_paths_or_dir), str(output_dir),
      extensions=list(extensions), **opts)
  else:
    pairs = _core.ocr_split_two_column_images_from_list(
      [str(p) for p in image_paths_or_dir], str(output_dir), **opts)
  return [(Path(a), Path(b)) for a, b in pairs]
