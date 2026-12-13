"""Thin Python shell over the Rust core (`md_curation._core`)."""

from md_curation import _core

get_quote_level = _core.qh_get_quote_level
strip_quote_markers = _core.qh_strip_quote_markers
convert_markdown_to_latex_leftbar = _core.qh_convert_markdown_to_latex_leftbar
