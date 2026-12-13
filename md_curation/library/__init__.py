"""Thin Python shell over the Rust core (`md_curation._core`).

`apply_function`, `_takes_file_path`, `dump_word_cloud` and
`dump_matching_files` are Python orchestration and stay here.
"""

import inspect
import logging
import os
from pathlib import Path

from indic_transliteration import sanscript

from md_curation import _core
from md_curation.file import MdFile
from md_curation.utils import text_utils

# First-parameter names identifying callbacks that want a file path (str)
# rather than an MdFile object - e.g. add_pada(file_in, ...).
_PATH_LIKE_PARAMS = frozenset(
  ["file_in", "file_path", "filepath", "path", "filename", "file_name"]
)


def _takes_file_path(fn):
  """Check if ``fn`` expects a file path (rather than MdFile) as 1st arg.

  Established codebase convention names that argument ``md_file``
  (or ``self``/``md_files``); path-style callbacks (e.g. ``add_pada``,
  ``set_ids_for_file``) name it ``file_in``/``file_path``/... or annotate
  it with ``str``/``Path``.
  """
  try:
    params = list(inspect.signature(fn).parameters.values())
  except (ValueError, TypeError):
    return False
  positional = [p for p in params
                if p.kind in (inspect.Parameter.POSITIONAL_ONLY,
                              inspect.Parameter.POSITIONAL_OR_KEYWORD)]
  if not positional:
    return False
  first = positional[0]
  if first.annotation in (str, Path, os.PathLike):
    return True
  return first.name in _PATH_LIKE_PARAMS


def import_md_recursive(source_dir, file_extension, source_format=None, dry_run=False):
  return _core.lib_import_md_recursive(source_dir, file_extension, source_format, dry_run)


def apply_function(fn, dir_path, file_pattern="**/*.md", file_name_filter=None, start_file=None, end_file=None, silent_iteration=True, *args,
                   **kwargs):
  if not silent_iteration:
    logging.debug(list(Path(dir_path).glob(file_pattern)))
  if os.path.isfile(dir_path):
    logging.warning("Got a file actually. processing it!")
    md_files = [MdFile(file_path=dir_path)]
  else:
    md_files = get_md_files_from_path(dir_path=dir_path, file_pattern=file_pattern,
                                      file_name_filter=file_name_filter)
  start_file_reached = False

  logging.info("Processing %d files.", len(md_files))
  from tqdm import tqdm
  results_map = {}
  for md_file in tqdm(md_files, desc="Processing files"):
    tqdm.write(f"Processing {md_file.file_path}")
    if start_file is not None and not start_file_reached:
      if start_file.startswith("/"):
        matched = str(md_file.file_path) == start_file
      else:
        matched = os.path.basename(md_file.file_path) == start_file
      if not matched:
        continue
      else:
        start_file_reached = True
    # Process every file, including those without a frontmatter title: the
    # transform may well be what adds one. Callbacks that need a title should
    # check `md_file.get_title() is None` themselves.
    if logging.getLogger().isEnabledFor(logging.DEBUG) and not md_file.has_title():
      logging.debug("No title for %s - processing anyway.", md_file.file_path)
    if _takes_file_path(fn):
      result = fn(md_file.file_path, *args, **kwargs)
    else:
      result = fn(md_file, *args, **kwargs)
    results_map[md_file.file_path] = result
    if end_file is not None:
      if end_file.startswith("/"):
        end_matched = str(md_file.file_path) == end_file
      else:
        end_matched = os.path.basename(md_file.file_path) == end_file
      if end_matched:
        break
  return results_map


def get_audio_file_urls(md_files):
  return _core.lib_get_audio_file_urls(md_files)


def make_per_src_folder_content_files(dest_path, main_source_path, aux_source_list, source_script=sanscript.DEVANAGARI, h1_level=3, dry_run=False):
  return _core.lib_make_per_src_folder_content_files(dest_path, main_source_path, aux_source_list, source_script, h1_level, dry_run)


def dump_word_cloud(src_path, dest_path, stop_words=None, font_path='siddhanta'):
  from collections import Counter
  from md_curation.utils import patterns
  from wordcloud import WordCloud, STOPWORDS
  if stop_words is not None:
    stop_words = set(stop_words)
    stop_words.update(STOPWORDS)
  wc = WordCloud(width=1600, height=800, font_path=font_path, stopwords=stop_words, regexp=patterns.DEVANAGARI_OR_LATIN_WORD)
  counts_map = apply_function(fn=text_utils.get_word_count, dir_path=src_path, wc=wc)
  counts = Counter()
  for file_path, file_counts in counts_map.items():
    counts.update(file_counts)
  wc.generate_from_frequencies(counts)
  if not dest_path.startswith("/"):
    dest_path = os.path.join(src_path, dest_path)
  os.makedirs(os.path.dirname(dest_path), exist_ok=True)
  wc.to_file(dest_path)
  return counts


def list_matching_files(dir_path, content_condition=None, file_pattern="**/*.md", file_name_filter=None):
  return _core.lib_list_matching_files(dir_path, content_condition, file_pattern, file_name_filter)


def list_files_with_missing_details(src_dir, detail_title, expected_detail_count=1):
  return _core.lib_list_files_with_missing_details(src_dir, detail_title, expected_detail_count)


def dump_matching_files(dir_path, content_condition=None, file_pattern="**/*.md", file_name_filter=None):
  matches = list_matching_files(dir_path=dir_path, content_condition=content_condition, file_pattern=file_pattern, file_name_filter=file_name_filter)
  MdFile(file_path=os.path.join(dir_path, "file_list.md")).dump_to_file(metadata={"title": "File list"}, content="\n".join(matches), dry_run=False)


def get_md_files_from_path(dir_path, file_pattern="**/*.md", file_name_filter=lambda x: True):
  return _core.lib_get_md_files_from_path(str(dir_path), file_pattern, file_name_filter)
