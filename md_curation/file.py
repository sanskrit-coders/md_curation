"""Thin Python shell over the Rust core (`md_curation._core`)."""

# Re-exported for backwards compatibility (the pre-port module imported these
# at top level and downstream code relies on `md_curation.file.file_helper`).
from curation_utils import file_helper  # noqa: F401
from indic_transliteration import sanscript  # noqa: F401

from md_curation import _core

__all__ = ["MdFile", "CHUNK_SIZE", "order_metadata", "has_toml_frontmatter", "parse_frontmatter_and_body"]

MdFile = _core.MdFile
CHUNK_SIZE = 2000


def order_metadata(metadata):
  # Reorder via the Rust core round-trip (dict -> ordered dict).
  ordered = _core.order_metadata(metadata)
  return ordered


def has_toml_frontmatter(raw_text):
  return _core.has_toml_frontmatter(raw_text)


def parse_frontmatter_and_body(raw_text, frontmatter_type=None):
  return _core.parse_frontmatter_and_body(raw_text, frontmatter_type)
