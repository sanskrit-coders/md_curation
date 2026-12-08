"""Minimal BeautifulSoup tag helpers used by md_curation."""

from bs4.element import NavigableString, Tag


def is_prev_sibling(prev_tag, next_tag):
  """Return True if ``prev_tag`` is the immediate non-whitespace sibling before ``next_tag``."""
  if not prev_tag or not next_tag:
    return False
  for sib in next_tag.previous_siblings:
    if sib == prev_tag:
      return True
    if isinstance(sib, Tag):
      return False
    if isinstance(sib, NavigableString) and sib.strip():
      return False
  return False


def empty_tag(tag):
  """Remove all children from a BeautifulSoup Tag."""
  for child in list(tag.children):
    if isinstance(child, Tag):
      child.decompose()
    else:
      child.extract()
