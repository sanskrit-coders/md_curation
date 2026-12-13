"""Thin Python shell over the Rust core (`md_curation._core`)."""

from md_curation import _core

IncludeHeadingIssue = _core.IncludeHeadingIssuePy
IncludeHeadingChange = _core.IncludeHeadingChangePy
IncludeHeadingFixReport = _core.IncludeHeadingFixReportPy

include_emits_heading_title = _core.inc_include_emits_heading_title


def _pop_known(kwargs, names, defaults):
  return {k: kwargs.pop(k, defaults[k]) for k in names}


def audit_include_heading_levels_in_content(content, file_path, *, hugo_base_dir="/home/vvasuki/gitland/vishvAsa", fix_deep=True, fix_shallow_titles=True, fix_top_h1_mirrors=False, b_bracket_predicate=None, _caches=None, **kwargs):
  return _core.inc_audit_include_heading_levels_in_content(
    content, file_path, hugo_base_dir=hugo_base_dir, fix_deep=fix_deep,
    fix_shallow_titles=fix_shallow_titles, fix_top_h1_mirrors=fix_top_h1_mirrors,
    b_bracket_predicate=b_bracket_predicate)


def fix_include_heading_levels_in_content(content, file_path, *, hugo_base_dir="/home/vvasuki/gitland/vishvAsa", fix_deep=True, fix_shallow_titles=True, fix_top_h1_mirrors=False, b_bracket_predicate=None, sync_prefill=True, _caches=None, **kwargs):
  return _core.inc_fix_include_heading_levels_in_content(
    content, file_path, hugo_base_dir=hugo_base_dir, fix_deep=fix_deep,
    fix_shallow_titles=fix_shallow_titles, fix_top_h1_mirrors=fix_top_h1_mirrors,
    b_bracket_predicate=b_bracket_predicate, sync_prefill=sync_prefill)


def audit_include_heading_levels(dir_paths, hugo_base_dir="/home/vvasuki/gitland/vishvAsa", *, exclude_dir_names=(".git", "public", "themes", "resources", "node_modules"), exclude_dir_prefixes=("build_",), exclude_path_substrings=(), **kwargs):
  known = _pop_known(kwargs, ["fix_deep", "fix_shallow_titles", "fix_top_h1_mirrors", "b_bracket_predicate"],
                     {"fix_deep": True, "fix_shallow_titles": True, "fix_top_h1_mirrors": False, "b_bracket_predicate": None})
  kwargs.pop("_caches", None)
  return _core.inc_audit_include_heading_levels(
    dir_paths, hugo_base_dir=hugo_base_dir,
    exclude_dir_names=list(exclude_dir_names),
    exclude_dir_prefixes=list(exclude_dir_prefixes),
    exclude_path_substrings=list(exclude_path_substrings), **known)


def fix_include_heading_levels(dir_paths, hugo_base_dir="/home/vvasuki/gitland/vishvAsa", *, dry_run=False, propagate_transitive=False, exclude_dir_names=(".git", "public", "themes", "resources", "node_modules"), exclude_dir_prefixes=("build_",), exclude_path_substrings=(), **kwargs):
  known = _pop_known(kwargs, ["fix_deep", "fix_shallow_titles", "fix_top_h1_mirrors", "b_bracket_predicate", "sync_prefill"],
                     {"fix_deep": True, "fix_shallow_titles": True, "fix_top_h1_mirrors": False, "b_bracket_predicate": None, "sync_prefill": True})
  return _core.inc_fix_include_heading_levels(
    dir_paths, hugo_base_dir=hugo_base_dir, dry_run=dry_run,
    propagate_transitive=propagate_transitive,
    exclude_dir_names=list(exclude_dir_names),
    exclude_dir_prefixes=list(exclude_dir_prefixes),
    exclude_path_substrings=list(exclude_path_substrings), **known)
