"""Thin Python shell over the Rust core (`md_curation._core`)."""

import logging

# Remove all handlers associated with the root logger object.
for handler in logging.root.handlers[:]:
  logging.root.removeHandler(handler)
logging.basicConfig(
  level=logging.DEBUG,
  format="%(levelname)s:%(asctime)s:%(module)s:%(lineno)d %(message)s")

from md_curation import _core

markdownify_plain_text = _core.markdownify_plain_text
unmarkdownify_linebreaks = _core.unmarkdownify_linebreaks
