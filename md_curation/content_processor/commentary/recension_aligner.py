"""Fast Rust-backed cross-script & cross-recension Sanskrit alignment and interleaving."""
from __future__ import annotations

import os
from typing import Sequence

from md_curation import _core


def transliterate_preserving_urls(
  text: str,
  from_scheme: str = "kannada",
  to_scheme: str = "devanagari",
) -> str:
  """Transliterate Indic prose across scripts while leaving ``http(s)://...`` URLs verbatim."""
  return _core.recension_transliterate_preserving_urls(text, from_scheme, to_scheme)


def merge_bilingual_quote_parva(
  src_dir: str | os.PathLike[str],
  target_dir: str | os.PathLike[str],
  *,
  parva_num: int = 1,
  summary_title: str = "BM Ramesh",
  saara_source_title: str = "ಸಾರ",
  saara_dest_title: str = "BM Ramesh - सारः",
  samapti_source_title: str = "ಸಮಾಪ್ತಿ",
  samapti_dest_title: str = "BM Ramesh (समाप्तिः)",
  skip_source_titles: Sequence[str] | None = None,
  fn_prefix_base: str = "bmr",
  source_script: str = "kannada",
  dest_script: str = "devanagari",
  dry_run: bool = False,
) -> dict[str, int]:
  """Align a single parva/directory of ``> quote`` + translation files into a ``sarva-prastutiH`` directory."""
  return _core.recension_merge_bilingual_quote_parva(
    os.fspath(src_dir),
    os.fspath(target_dir),
    parva_num,
    summary_title,
    saara_source_title,
    saara_dest_title,
    samapti_source_title,
    samapti_dest_title,
    list(skip_source_titles) if skip_source_titles is not None else None,
    fn_prefix_base,
    source_script,
    dest_script,
    dry_run,
  )


def merge_bilingual_quote_tree(
  src_root: str | os.PathLike[str],
  target_root: str | os.PathLike[str],
  *,
  summary_title: str = "BM Ramesh",
  saara_source_title: str = "ಸಾರ",
  saara_dest_title: str = "BM Ramesh - सारः",
  samapti_source_title: str = "ಸಮಾಪ್ತಿ",
  samapti_dest_title: str = "BM Ramesh (समाप्तिः)",
  skip_source_titles: Sequence[str] | None = None,
  fn_prefix_base: str = "bmr",
  source_script: str = "kannada",
  dest_script: str = "devanagari",
  dry_run: bool = False,
) -> dict[str, int]:
  """Align paired numbered parva directories from ``src_root`` into ``target_root`` in parallel."""
  return _core.recension_merge_bilingual_quote_tree(
    os.fspath(src_root),
    os.fspath(target_root),
    summary_title,
    saara_source_title,
    saara_dest_title,
    samapti_source_title,
    samapti_dest_title,
    list(skip_source_titles) if skip_source_titles is not None else None,
    fn_prefix_base,
    source_script,
    dest_script,
    dry_run,
  )


def merge_mula_commentary_dir(
  sarva_dir: str | os.PathLike[str],
  comm_dir: str | os.PathLike[str],
  *,
  mula_alt_title: str = "मूलम् (नील-कण्ठ-पाठः)",
  extra_vp_title: str = "विश्वास-प्रस्तुतिः - अधिकः पाठः (नील-कण्ठ-पाठः)",
  comm_title: str = "नील-कण्ठ–चतुर्-धरः",
  wrapper_title: str = "सर्वाष् टीकाः",
  dry_run: bool = False,
) -> dict[str, int]:
  """Interleave a 1:1 ``मूलम्`` + commentary directory into an unwrapped ``sarva-prastutiH`` directory."""
  return _core.recension_merge_mula_commentary_dir(
    os.fspath(sarva_dir),
    os.fspath(comm_dir),
    mula_alt_title,
    extra_vp_title,
    comm_title,
    wrapper_title,
    dry_run,
  )
