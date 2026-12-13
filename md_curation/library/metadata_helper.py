"""Thin Python shell over the Rust core (`md_curation._core`).

`fix_field_values` talks to Google Sheets and stays here as Python.
"""

import logging

from indic_transliteration import sanscript

from md_curation import _core

ensure_ordinal_in_title = _core.meta_ensure_ordinal_in_title
pad_title_numbering = _core.meta_pad_title_numbering
set_filename_from_title = _core.meta_set_filename_from_title
move_file = _core.meta_move_file
truncate_file_name = _core.meta_truncate_file_name
get_title_from_filename = _core.meta_get_title_from_filename
get_index_from_filename = _core.meta_get_index_from_filename
set_title_from_filename = _core.meta_set_title_from_filename
set_index_from_filename = _core.meta_set_index_from_filename
prepend_file_index_to_title = _core.meta_prepend_file_index_to_title
strip_index_from_title = _core.meta_strip_index_from_title
add_init_words_to_title = _core.meta_add_init_words_to_title
transliterate_title = _core.meta_transliterate_title
remove_post_numeric_title_text = _core.meta_remove_post_numeric_title_text
remove_adhyaaya_word_from_title = _core.meta_remove_adhyaaya_word_from_title
set_title_from_content = _core.meta_set_title_from_content
get_metadata_field_values = _core.meta_get_metadata_field_values
shloka_title_maker = _core.meta_shloka_title_maker
copy_metadata_and_filename = _core.meta_copy_metadata_and_filename
add_value_to_field = _core.meta_add_value_to_field
iti_naama_title_extractor = _core.meta_iti_naama_title_extractor
iti_saptamii_title_extractor = _core.meta_iti_saptamii_title_extractor
standardize_metadata = _core.meta_standardize_metadata
title_from_text = _core.meta_title_from_text


def fix_field_values(md_files,
                     spreadhsheet_id, worksheet_name, id_column, value_column,
                     md_file_to_id, md_frontmatter_field_name="title", google_key='/home/vvasuki/gitland/vvasuki-git/sysconf/kunchikA/google/proofing/service_account_key.json', post_process_fn=None,
                     dry_run=False):
  logging.info("Fixing titles of %d files", len(md_files))
  from curation_utils.google import sheets
  doc_data = sheets.IndexSheet(spreadhsheet_id=spreadhsheet_id, worksheet_name=worksheet_name, google_key=google_key,
                               id_column=id_column)
  for md_file in md_files:
    logging.debug(md_file.file_path)
    adhyaaya_id = md_file_to_id(md_file)
    if adhyaaya_id != None:
      logging.debug(adhyaaya_id)
      value = doc_data.get_value(adhyaaya_id, column_name=value_column)
      if post_process_fn is not None:
        value = post_process_fn(value)
      if value != None:
        md_file.set_frontmatter_field_value(field_name=md_frontmatter_field_name, value=value, overwrite=True, dry_run=dry_run)
