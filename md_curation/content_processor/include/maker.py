"""Thin Python shell over the Rust core (`md_curation._core`)."""

from bs4 import BeautifulSoup

from md_curation import _core


def static_include_path_maker(title, original_path, path_replacements={"content": "static", ".md": ""}, use_preexisting_file_with_prefix=True):
  return _core.inc_static_include_path_maker(title, original_path, path_replacements, use_preexisting_file_with_prefix)


def vishvAsa_include_maker(file_path, h1_level=4, classes=None, title=None, extra_attributes=None):
  return _core.inc_vishvAsa_include_maker(file_path, h1_level, classes, title, extra_attributes)


def init_word_title_maker(text_matched, index, file_title):
  return _core.inc_init_word_title_maker(text_matched, index, file_title)


def migrate_and_replace_texts(md_file, text_patterns, replacement_maker=vishvAsa_include_maker, migrated_text_processor=None, destination_path_maker=static_include_path_maker, title_maker=init_word_title_maker,
                              migration_mode="append", dry_run=False):
  return _core.inc_migrate_and_replace_texts(md_file, text_patterns, replacement_maker, migrated_text_processor, destination_path_maker, title_maker, migration_mode, dry_run)


def make_alt_include(url, file_path, target_dir, h1_level, source_dir, classes=["collapsed"], title=None):
  html = _core.inc_make_alt_include_html(url, file_path, target_dir, h1_level, source_dir, classes, title)
  if html is None:
    return None
  return BeautifulSoup(f"<body>{html}</body>", 'html.parser').select_one("div")
