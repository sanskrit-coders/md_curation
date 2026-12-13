"""Thin Python shell over the Rust core (`md_curation._core`)."""

from md_curation import _core

remove_non_content_text = _core.strip_remove_non_content_text
get_comparison_text = _core.strip_get_comparison_text
