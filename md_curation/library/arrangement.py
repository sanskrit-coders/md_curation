"""Thin Python shell over the Rust core (`md_curation._core`)."""

from indic_transliteration import sanscript

from md_curation import _core
from md_curation.file import MdFile

defolderify_single_md_dirs = _core.arr_defolderify_single_md_dirs
shift_contents = _core.arr_shift_contents
shift_details = _core.arr_shift_details
shift_indices = _core.arr_shift_indices
remove_file_by_index = _core.arr_remove_file_by_index
get_sub_path_to_reference_map = _core.arr_get_sub_path_to_reference_map
get_md_level = _core.arr_get_md_level
get_sub_path_id = _core.arr_get_sub_path_id
migrate = _core.arr_migrate
make_include_files = _core.arr_make_include_files
get_parent_md = _core.arr_get_parent_md
migrate_and_include = _core.arr_migrate_and_include
fix_mistaken_nines = _core.arr_fix_mistaken_nines
highlight_out_of_order_files = _core.arr_highlight_out_of_order_files
natural_sort_key = _core.arr_natural_sort_key
rename_subfolders = _core.arr_rename_subfolders


def get_index_to_md(dir_path, index_position=0):
  # NOTE: the Rust core indexes by the filename index only; the historical
  # `index_position` argument is accepted for signature compatibility.
  return _core.arr_get_index_to_md(dir_path)


def fix_index_files(dir_path, frontmatter_type=MdFile.TOML, transliteration_target=sanscript.DEVANAGARI, overwrite=False, dry_run=False):
  return _core.arr_fix_index_files(dir_path, frontmatter_type, transliteration_target, overwrite, dry_run)


def stage_md_files(source_dir, tmp_path):
  return _core.arr_stage_md_files(source_dir, str(tmp_path))
