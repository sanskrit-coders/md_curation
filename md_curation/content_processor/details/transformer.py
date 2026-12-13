"""Thin Python shell over the Rust core (`md_curation._core`).

The bs4 tag-callback helpers (`transform_detail_tags_with_soup`,
`adjascent_inserter`, `open_attribute_fixer`, `detail_content_replacer_soup`,
`_rearrange_adjacent_details`) operate on BeautifulSoup tags and stay here
as Python glue.
"""

import dataclasses  # noqa: F401  (kept for parity with the original module)

from bs4.element import PageElement

from md_curation import _core
from md_curation.content_processor.details.common import (
  DetailBlock,
  _normalize_spaces,
)
from md_curation.content_processor.details.model import Detail


def transform_details_with_soup(content, content_str_transformer=None, title_transformer=None, title_pattern=None, start_string=None, details_css="body>details", *args, **kwargs):
  return _core.transform_details_with_soup(
    content, content_str_transformer, title_transformer, title_pattern,
    start_string, details_css, *args, **kwargs)


def open_attribute_fixer(detail_tag, *args, **kwargs):
  if "open" in detail_tag.attrs:
    detail_tag["open"] = ""


def transform_detail_tags_with_soup(content, transformer, title_pattern=None, details_css="body>details", *args, **kwargs):
  import regex
  from md_curation import content_processor
  # Stray usage of < can fool the soup parser. Hence the below.
  if "details" not in content:
    return content
  soup = content_processor._soup_from_content(content=content, metadata=kwargs.get('metadata', None))
  if soup is None:
    return content
  details = soup.select(details_css)

  details = sorted(
    details,
    key=lambda tag: len(list(tag.parents)),
    reverse=True
  )

  for detail_tag in list(details):
    if detail_tag.parent is None:
      # detail_tag.decompose() may have been called.
      continue
    detail = Detail.from_soup_tag(detail_tag=detail_tag)
    if title_pattern is None or regex.fullmatch(title_pattern, detail.title):
      transformer(detail_tag, *args, **kwargs)
  return content_processor._make_content_from_soup(soup=soup)


def detail_remover(content, title_pattern=None, *args, **kwargs):
  return _core.detail_remover(content, title_pattern, kwargs.get("details_css", "body>details"))


def adjascent_inserter(detail_tag, metadata, neighbor_maker, inserter=PageElement.insert_after):
  detail = Detail.from_soup_tag(detail_tag=detail_tag)
  neighbor = neighbor_maker(detail)
  if neighbor is None:
    return
  inserter(detail_tag, "\n\n")
  inserter(detail_tag, neighbor)
  inserter(detail_tag, "\n\n")


def add_detail_footnotes(content, remove_detail=False, *args, **kwargs):
  return _core.add_detail_footnotes(content, remove_detail)


def details_to_latex(content, *args, **kwargs):
  return _core.details_to_latex(content)


def dedetailsify(content, title_pattern=None, title_maker=None, *args, **kwargs):
  return _core.dedetailsify(content, title_pattern, title_maker)


def transliterate_details(content, source_script, dest_script="devanagari", title=None):
  return _core.transliterate_details(content, source_script, dest_script, title)


def restore_mUla(content, title_pattern="विश्वास-प्रस्तुतिः", start_text=None):
  return _core.restore_mula(content, title_pattern, start_text)


def insert_duplicate_adjascent(content, old_title_pattern="मूलम्(.*)", new_title=r"विश्वास-प्रस्तुतिः\1", inserter=PageElement.insert_before, content_transformer=lambda x: x, *args, **kwargs):
  return _core.insert_duplicate_adjascent(content, old_title_pattern, new_title, inserter, content_transformer)


def insert_adjascent_element(content, metadata, title, new_element, inserter=PageElement.insert_after):
  return _core.insert_adjascent_element(content, metadata, title, new_element, inserter)


def remove_adjascent_duplicates(content):
  return _core.remove_adjascent_duplicates(content)


def rearrange_details(content, metadata, titles, *args, if_adjacent=False, **kwargs):
  return _core.rearrange_details(content, titles, if_adjacent, metadata)


def _rearrange_adjacent_details(soup, details, titles):
  """Reorder only directly-adjacent details, in place (bs4 glue)."""
  from bs4 import NavigableString
  from md_curation import content_processor

  def _title(tag):
    summary = tag.select_one("summary")
    return summary.text.strip() if summary is not None else ""

  def _gap_is_blank(a, b):
    sib = a.next_sibling
    while sib is not None and sib is not b:
      if not (isinstance(sib, NavigableString) and not str(sib).strip()):
        return False
      sib = sib.next_sibling
    return sib is b

  runs, cur = [], []
  for tag in details:
    if _title(tag) in titles and cur and _gap_is_blank(cur[-1], tag):
      cur.append(tag)
    elif _title(tag) in titles:
      if cur:
        runs.append(cur)
      cur = [tag]
    else:
      if cur:
        runs.append(cur)
        cur = []
  if cur:
    runs.append(cur)
  changed = False
  for run in runs:
    ordered = sorted(run, key=lambda t: titles.index(_title(t)))
    if [id(t) for t in ordered] == [id(t) for t in run]:
      continue
    parent = run[0].parent
    nxt = run[-1].next_sibling
    for tag in run:
      tag.extract()
    for tag in ordered:
      if nxt is not None:
        nxt.insert_before(tag)
      else:
        parent.append(tag)
    changed = True
  if changed:
    return _normalize_spaces(content_processor._make_content_from_soup(soup=soup))
  return content_processor._make_content_from_soup(soup=soup)


def _shift_detail_block(blk, offset):
  return DetailBlock(
    start=offset + blk.start,
    end=offset + blk.end,
    attrs=blk.attrs,
    title=blk.title,
    body=blk.body,
    body_start=offset + blk.body_start,
    close_start=offset + blk.close_start,
    raw=blk.raw,
    title_raw=blk.title_raw,
    body_raw=blk.body_raw,
    open_end=offset + blk.open_end,
    depth=blk.depth,
    has_children=blk.has_children,
    has_summary=blk.has_summary,
  )


def merge_details(content, titles):
  return _core.merge_details(content, titles)


def lift_details_out_of_wrapper(content, titles, wrapper_title="सर्वाष् टीकाः"):
  return _core.lift_details_out_of_wrapper(content, titles, wrapper_title)


def merge_successive(content, title_filter=".*", top_level_only=True):
  return _core.merge_successive(content, title_filter, top_level_only)


def bold_detail_headings(content, title_pattern=None, suffix="", skip_js_includes=True, recursive=False):
  return _core.bold_detail_headings(content, title_pattern, suffix, skip_js_includes, recursive)


def set_id_from_neighbor(content, target_title_pattern=".*", ref_title_pattern="मूलम्.+", seek_before=True, metadata=None):
  return _core.set_id_from_neighbor(content, target_title_pattern, ref_title_pattern, seek_before, metadata)


def autonumber_details(content, title_filter=".*", number_pattern=None, script="devanagari"):
  return _core.autonumber_details(content, title_filter, number_pattern, script)


def detail_content_replacer_soup(detail_tag, replacement):
  summary = detail_tag.select_one("summary")
  detail = Detail.from_soup_tag(detail_tag=detail_tag)
  for x in summary.find_next_siblings():
    x.extract()
  for x in detail_tag.contents:
    from bs4 import NavigableString
    if isinstance(x, NavigableString):
      x.extract()
  if callable(replacement):
    replacement = replacement(detail.content)
  summary.insert_after(f"\n\n{replacement}\n")
