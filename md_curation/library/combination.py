"""Thin Python shell over the Rust core (`md_curation._core`)."""

from indic_transliteration import sanscript

from md_curation import _core

# Re-exported for backwards compatibility; implementation lives in
# md_curation.content_processor.commentary.multi_merger (phase-2 Python).
from md_curation.content_processor.commentary.multi_merger import merge_translations, remove_spurious_mula_variants, prune_index_only_dirs, dedupe_vr_blocks, cleanup_grouping_artifacts, scan_grouping_artifacts, split_grouped_translations, align_parallel_units, transfer_nukta_marks  # noqa: F401

__all__ = ["merge_translations", "remove_spurious_mula_variants", "prune_index_only_dirs", "dedupe_vr_blocks", "cleanup_grouping_artifacts", "scan_grouping_artifacts", "split_grouped_translations", "align_parallel_units", "transfer_nukta_marks"]


def combine_select_files_in_dir(md_file, source_fnames, title_format="## %s\n", dry_run=False):
  return _core.comb_combine_select_files_in_dir(md_file, source_fnames, title_format, dry_run)


def combine_parts(dir_path, pattern=r"(?P<name>.+?)[-_]*part[-_]*(?P<part_id>\d+).md", dry_run=False):
  return _core.comb_combine_parts(dir_path, pattern, dry_run)


def combine_files_in_dir(md_file, title_format="## %s\n", dry_run=False):
  return _core.comb_combine_files_in_dir(md_file, title_format, dry_run)


def combine_to_details(source_paths_or_content, dest_path, source_path_to_title=None, mode="overwrite", default_script=sanscript.DEVANAGARI, dravidian_titles=False, dry_run=False):
  return _core.comb_combine_to_details(source_paths_or_content, dest_path, source_path_to_title, mode, default_script, dravidian_titles, dry_run)


def make_full_text_md(source_dir, omit_pattern=None, overwrite=True, dry_run=False):
  return _core.comb_make_full_text_md(source_dir, omit_pattern, overwrite, dry_run)
