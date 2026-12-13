"""Thin Python shell over the Rust core (`md_curation._core`)."""

from md_curation import _core


class Include(_core.Include):
  def __new__(
    cls,
    url,
    field_names=None,
    classes=None,
    title=None,
    h1_level=2,
    extra_attributes="",
    include_title=None,
    collapsed=False,
    unfilled=False,
    body=" ",
  ):
    return super().__new__(
      cls,
      url,
      field_names,
      classes,
      title,
      h1_level,
      extra_attributes,
      include_title,
      collapsed,
      unfilled,
      body,
    )
