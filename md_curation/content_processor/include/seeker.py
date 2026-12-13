"""Thin Python shell over the Rust core (`md_curation._core`)."""

import argparse
import logging  # noqa: F401

import regex
from md_curation.content_processor.details import common as details_common

from md_curation import _core

_DIV_TAG_RE = details_common._DIV_TAG_RE
_DETAILS_TAG_RE = details_common._DETAIL_TAG_RE
_OPEN_DIV_RE = regex.compile(r"<div\b[^>]*>", regex.S | regex.IGNORECASE)
_TAG_BALANCE_RE = regex.compile(r"<(/?)(details|div)\b[^>]*>", regex.S | regex.IGNORECASE)
_ATTR_URL_RE = regex.compile(r"""\burl=["']([^"']+)["']""", regex.IGNORECASE)
_EXTERNAL_URL_RE = regex.compile(r"^(?:https?:|mailto:|javascript:|#)", regex.IGNORECASE)
_JS_INCLUDE_CLASS_RE = details_common._JS_INCLUDE_CLASS_RE
is_js_include_open_tag = details_common.is_js_include_open_tag
_OPEN_TAG_ATTR_RE = regex.compile(r"""([A-Za-z_:][A-Za-z0-9_.:-]*)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+)))?""")
_FENCED_CODE_RE = regex.compile(
  r"(?ms)^[ \t]*(?P<fence>\x60{3,}|~{3,})[^\n]*\r?\n.*?(?:^[ \t]*(?P=fence)(?:\x60|~)*[ \t]*(?:\r?\n|\Z)|\Z)"
)
_INLINE_CODE_RE = regex.compile(
  r"(?s)(?P<ticks>\x60+)(?![\x60])(?:(?!\r?\n[ \t]*\r?\n).)*?(?<![\x60])(?P=ticks)(?![\x60])"
)
_HTML_CODE_RE = regex.compile(r"(?is)<(pre|code)\b[^>]*>.*?</\1>")

JsIncludeBlock = _core.JsIncludeBlock
BrokenInclude = _core.BrokenIncludePy
TagBalanceIssue = _core.TagBalanceIssuePy
IncludeAuditReport = _core.IncludeAuditReportPy

get_code_spans = _core.inc_get_code_spans
parse_open_tag_attrs = _core.inc_parse_open_tag_attrs
format_open_tag = _core.inc_format_open_tag
set_tag_attr = _core.inc_set_tag_attr
set_collapsed_class = _core.inc_set_collapsed_class
attrs_to_dict = _core.inc_attrs_to_dict
parse_js_includes = _core.inc_parse_js_includes
get_js_include_spans = _core.inc_get_js_include_spans_seeker
innermost_js_include = _core.inc_innermost_js_include
file_path_from_url = _core.inc_file_path_from_url
resolve_hugo_include_file_path = _core.inc_resolve_hugo_include_file_path
resolve_include_file_path = _core.inc_resolve_include_file_path
diagnose_include_url = _core.inc_diagnose_include_url
check_tag_balance = _core.inc_check_tag_balance
has_balanced_divs = _core.inc_has_balanced_divs
has_balanced_tags = _core.inc_has_balanced_tags
audit_includes_in_content = _core.inc_audit_includes_in_content
audit_includes = _core.inc_audit_includes


def get_tag_attr(attrs_or_tag, name):
  if isinstance(attrs_or_tag, str):
    return _core.inc_get_tag_attr_from_tag(attrs_or_tag, name)
  return _core.inc_get_tag_attr(attrs_or_tag, name)


def extract_include_url(open_tag_or_block):
  """Return the ``url`` attribute from a ``<div class='js_include' ...>`` tag or :class:`JsIncludeBlock`."""
  if isinstance(open_tag_or_block, JsIncludeBlock):
    return open_tag_or_block.url or None
  return get_tag_attr(open_tag_or_block, "url")


def main(argv=None) -> int:
  parser = argparse.ArgumentParser(description="Audit Hugo js_include URLs and <details>/<div> balance.")
  parser.add_argument("paths", nargs="+", help="Root directories or Markdown files to scan.")
  parser.add_argument("--hugo-base-dir", default="/home/vvasuki/gitland/vishvAsa", help="Parent directory of Hugo site repos.")
  parser.add_argument("--url-prefix", default=None, help="Optional URL prefix filter (e.g. /vedAH).")
  parser.add_argument("--permissive", action="store_true", help="Allow legacy .md/non-.md cross-tree fallback.")
  parser.add_argument("--no-tag-check", action="store_true", help="Skip <details>/<div> balance check.")
  args = parser.parse_args(argv)
  report = audit_includes(
    args.paths,
    hugo_base_dir=args.hugo_base_dir,
    url_prefix=args.url_prefix,
    strict=not args.permissive,
    check_tags=not args.no_tag_check,
  )
  print(f"Scanned {report.scanned_files} Markdown files.")
  print(f"Broken includes: {len(report.broken_includes)}")
  for item in report.broken_includes:
    print(f"  [{item.reason}] {item.file_path}:{item.line_number} -> {item.url}")
  if not args.no_tag_check:
    print(f"Unbalanced files: {len(report.unbalanced_files)}")
    for item in report.unbalanced_files:
      print(f"  details_delta={item.details_delta}, div_delta={item.div_delta}, underflow={item.underflow}: {item.file_path}")
  return 1 if report.broken_includes else 0


if __name__ == "__main__":
  raise SystemExit(main())
