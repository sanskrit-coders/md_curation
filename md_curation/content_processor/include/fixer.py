"""Thin Python shell over the Rust core (`md_curation._core`)."""

import regex

from md_curation import _core

DEFAULT_SARVA_TITLE = "सर्वाष् टीकाः"
DEFAULT_VP_TITLE = "विश्वास-प्रस्तुतिः"
DEFAULT_SARVA_SEGMENT = "/sarvASh_TIkAH/"
DEFAULT_VP_SEGMENT = "/vishvAsa-prastutiH/"
DEFAULT_SARVA_HOST_SEGMENT = "/sarva-prastutiH/"
DEFAULT_SARVA_TITLE_ALIASES = frozenset({"सर्वाः टीकाः", "सर्वाष्टीकाः", "सर्वाः टीकाः।", "सर्वाष् टीकाः।"})
DEFAULT_VP_TITLE_ALIASES = frozenset({"विश्वासप्रस्तुतिः", "विश्वासः प्रस्तुतिः"})

_DEFAULT_EXCLUDE_DIR_NAMES = (".git", "public", "themes", "resources", "node_modules")
_DEFAULT_EXCLUDE_DIR_PREFIXES = ("build_",)

_LOADING_SUFFIX_RE = regex.compile(r"\s*(?:\.\.\.|…)\{Loading\}(?:\.\.\.|…)\s*$")
_LEADING_LOADING_HEADING_RE = regex.compile(
  r"\A\s*(#{1,6})\s+([^\n]*?(?:\.\.\.|…)\{Loading\}(?:\.\.\.|…))\s*(?:\n+|$)"
)
_ASCII_TO_DEVA_DIGITS = str.maketrans("0123456789", "०१२३४५६७८९")
_VP_ID_TOKEN_PATTERN = r"[०-९0-9]+[अ-हa-z]?(?:[._-][०-९0-9]+[अ-हa-z]?)*"
_VP_STRICT_TITLE_RE = regex.compile(rf"^{regex.escape(DEFAULT_VP_TITLE)}(?:\s*-\s*{_VP_ID_TOKEN_PATTERN})?$")
_VP_TITLE_WITH_ID_PREFIX_RE = regex.compile(
  rf"^{regex.escape(DEFAULT_VP_TITLE)}\s*-\s*([०-९0-9]+[अ-हa-z]?(?:[._-][०-९0-9]+[अ-हa-z]?)*)(?:\s+.*)?$"
)
_LEADING_ID_RE = regex.compile(r"^([०-९0-9]+[अ-हa-z]?(?:[._-][०-९0-9]+[अ-हa-z]?)*)(?:\s|$)")
_URL_BASENAME_ID_RE = regex.compile(r"^(\d+[a-z]?(?:[_.-]\s*\d+[a-z]?)*)(?:_|$)")

VpIncludeTitleViolation = _core.VpIncludeTitleViolationPy
VpIncludeTitleAuditReport = _core.VpIncludeTitleAuditReportPy
IncludeTitleChange = _core.IncludeTitleChangePy
IncludeTitleFixReport = _core.IncludeTitleFixReportPy


def fix_include_titles_in_content(
  content,
  file_path="",
  *,
  sarva_title=DEFAULT_SARVA_TITLE,
  vp_title=DEFAULT_VP_TITLE,
  sarva_segment=DEFAULT_SARVA_SEGMENT,
  vp_segment=DEFAULT_VP_SEGMENT,
  sarva_title_aliases=DEFAULT_SARVA_TITLE_ALIASES,
  vp_title_aliases=DEFAULT_VP_TITLE_ALIASES,
  extra_wrong_sarva_titles=(),
  fix_sarva_includetitle_true=True,
  fix_sarva_includetitle_false=False,
  fix_missing_sarva_title=True,
  overwrite_custom_sarva_titles=False,
  collapse_sarva_leaves=True,
  ensure_sarva_collapsed=False,
  fix_missing_vp_title=False,
  enforce_sarva_vp_title_id_only=False,
  sarva_host_segment=DEFAULT_SARVA_HOST_SEGMENT,
  fix_nested_vp_missing_includetitle=True,
  fix_nested_vp_includetitle_true=False,
  unwrap_nested_vp_details=True,
  update_prefill_wrappers=True,
  url_filter=None,
  require_balanced_tags=True,
):
  return _core.inc_fix_include_titles_in_content(
    content, file_path,
    sarva_title=sarva_title, vp_title=vp_title,
    sarva_segment=sarva_segment, vp_segment=vp_segment,
    sarva_title_aliases=list(sarva_title_aliases),
    vp_title_aliases=list(vp_title_aliases),
    extra_wrong_sarva_titles=list(extra_wrong_sarva_titles),
    fix_sarva_includetitle_true=fix_sarva_includetitle_true,
    fix_sarva_includetitle_false=fix_sarva_includetitle_false,
    fix_missing_sarva_title=fix_missing_sarva_title,
    overwrite_custom_sarva_titles=overwrite_custom_sarva_titles,
    collapse_sarva_leaves=collapse_sarva_leaves,
    ensure_sarva_collapsed=ensure_sarva_collapsed,
    fix_missing_vp_title=fix_missing_vp_title,
    enforce_sarva_vp_title_id_only=enforce_sarva_vp_title_id_only,
    sarva_host_segment=sarva_host_segment,
    fix_nested_vp_missing_includetitle=fix_nested_vp_missing_includetitle,
    fix_nested_vp_includetitle_true=fix_nested_vp_includetitle_true,
    unwrap_nested_vp_details=unwrap_nested_vp_details,
    update_prefill_wrappers=update_prefill_wrappers,
    url_filter=url_filter,
    require_balanced_tags=require_balanced_tags)


def fix_include_titles(
  dir_paths,
  *,
  dry_run=False,
  file_name_filter=None,
  propagate_transitive=False,
  hugo_base_dir="/home/vvasuki/gitland/vishvAsa",
  transitive_roots=None,
  exclude_dir_names=_DEFAULT_EXCLUDE_DIR_NAMES,
  exclude_dir_prefixes=_DEFAULT_EXCLUDE_DIR_PREFIXES,
  **kwargs,
):
  return _core.inc_fix_include_titles(
    dir_paths,
    dry_run=dry_run,
    file_name_filter=file_name_filter,
    propagate_transitive=propagate_transitive,
    hugo_base_dir=hugo_base_dir,
    transitive_roots=transitive_roots,
    exclude_dir_names=list(exclude_dir_names),
    exclude_dir_prefixes=list(exclude_dir_prefixes),
    **kwargs)


def audit_vp_include_titles_in_content(
  content,
  file_path="",
  *,
  vp_title=DEFAULT_VP_TITLE,
  vp_segment=DEFAULT_VP_SEGMENT,
  sarva_host_segment=DEFAULT_SARVA_HOST_SEGMENT,
):
  return _core.inc_audit_vp_include_titles_in_content(
    content, file_path,
    vp_title=vp_title, vp_segment=vp_segment,
    sarva_host_segment=sarva_host_segment)


def audit_vp_include_titles(
  dir_paths,
  *,
  file_name_filter=None,
  exclude_dir_names=_DEFAULT_EXCLUDE_DIR_NAMES,
  exclude_dir_prefixes=_DEFAULT_EXCLUDE_DIR_PREFIXES,
  **kwargs,
):
  return _core.inc_audit_vp_include_titles(
    dir_paths,
    file_name_filter=file_name_filter,
    exclude_dir_names=list(exclude_dir_names),
    exclude_dir_prefixes=list(exclude_dir_prefixes),
    **kwargs)
