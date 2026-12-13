"""Thin Python shell over the Rust core (`md_curation._core`)."""

from md_curation import _core

__all__ = [
  "MarkdownTable",
  "clean_cell",
  "convert_markdown_tables",
  "main",
  "parse_markdown_tables",
]

MarkdownTable = _core.MarkdownTable
clean_cell = _core.clean_cell
parse_markdown_tables = _core.parse_markdown_tables
convert_markdown_tables = _core.convert_markdown_tables


def main(argv=None):
  return _core.table_main(argv)


if __name__ == "__main__":
  raise SystemExit(main())
