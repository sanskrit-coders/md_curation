"""Thin Python shell over the Rust core (`md_curation._core`).

`to_soup` / `from_soup_tag` operate on BeautifulSoup tags and therefore
stay here as bs4 glue over the core `Detail` type.
"""

import logging

from bs4 import BeautifulSoup

from md_curation import _core


class Detail(_core.Detail):
  def __str__(self):
    return f"{self.title}: {self.content}"

  def to_soup(self, attributes_str=None):
    return BeautifulSoup(self.to_md_html(attributes_str=attributes_str), 'html.parser')

  @classmethod
  def from_soup_tag(cls, detail_tag):
    if detail_tag is None or detail_tag.name != "details":
      return None
    title = detail_tag.select_one("summary").text.strip()
    detail_text = "".join([x.text for x in list(detail_tag.children)[1:]]).strip()
    return Detail(title=title, content=detail_text)


# Suppress the unused-import warning for the logging reference above
# (kept for parity with the original module's warning on unknown types).
_ = logging
