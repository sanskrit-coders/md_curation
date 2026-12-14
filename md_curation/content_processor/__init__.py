"""Thin Python shell over the Rust core (`md_curation._core`).

The BeautifulSoup helpers (`_soup_from_content`, `_make_content_from_soup`)
stay here as bs4 glue.
"""

import logging

import regex
from bs4 import BeautifulSoup, NavigableString
from indic_transliteration import sanscript

from md_curation import _core

# Mute markdown-it core and individual rule loggers (code, fence, blockquote, etc.)
markdown_loggers = [
  "markdown_it", "code", "fence", "blockquote", "hr",
  "list", "reference", "html_block", "heading"
]

for name in markdown_loggers:
  logger = logging.getLogger(name)
  logger.setLevel(logging.WARNING)
  logger.propagate = False


def transliterate(text, source_script=sanscript.IAST, dest_script=sanscript.DEVANAGARI, aksharamukha_pre_options=None, aksharamukha_post_options=None, *args, **kwargs):
  if source_script.lower().startswith("tamil"):
    if source_script.lower() == sanscript.TAMIL_SUB:
      text = sanscript.SCHEMES[sanscript.TAMIL].transliterate_subscripted(text=text, _to=dest_script)
      c = _core.transliterate(text, "tamil", dest_script)
    elif aksharamukha_pre_options is not None or aksharamukha_post_options is not None:
      from indic_transliteration import aksharamukha_helper
      if dest_script in [sanscript.OPTITRANS]:
        c = aksharamukha_helper.transliterate_tamil(text=text, dest_script=sanscript.DEVANAGARI, aksharamukha_pre_options=aksharamukha_pre_options, aksharamukha_post_options=aksharamukha_post_options or ())
        c = sanscript.transliterate(data=c, _from=sanscript.DEVANAGARI, _to=dest_script)
      else:
        c = aksharamukha_helper.transliterate_tamil(text=text, dest_script=dest_script.capitalize(), aksharamukha_pre_options=aksharamukha_pre_options, aksharamukha_post_options=aksharamukha_post_options or ())
    else:
      c = _core.transliterate(text, "tamil", dest_script)
  else:
    return _core.transliterate(text, source_script, dest_script)
  if dest_script == sanscript.DEVANAGARI:
    c = regex.sub("(?<=[ँ-ॿ]):", "-", c)
    c = regex.sub(r"\\?[\|।] *\\?[\|।]", "॥", c)
    c = regex.sub(r"\\?[\|।]", "।", c)
  return c


def separate_tamil(text, *args, **kwargs):
  return _core.separate_tamil(text)


def replace_texts(md_file, patterns, replacement, flags=0, dry_run=False):
  logging.info("Processing %s", md_file.file_path)
  [metadata, content] = md_file.read()
  if flags:
    for text_pattern in patterns:
      content = regex.sub(text_pattern, replacement, content, flags=flags)
  else:
    content = _core.replace_texts_content(content, patterns, replacement)
  md_file.replace_content_metadata(new_content=content, dry_run=dry_run)


def _make_content_from_soup(soup):
  new_content = ""
  for x in soup.select_one("body").contents:
    if isinstance(x, NavigableString):
      x = str(x).replace("<", "&lt;")
    new_content = new_content + str(x)
  new_content = new_content.replace("&amp;", "&").replace("&gt;", ">").replace("open=\"\"", "open")
  new_content = regex.sub("(?<=</(details|div)>)\n?(?=<(details|div))", "\n\n", new_content)
  new_content = regex.sub("\n\n+", "\n\n", new_content)
  return new_content

def _soup_from_content(content, metadata=None):
  strange_lt_sign = regex.search("<(?! *[/dsiahfu!])", content)
  if strange_lt_sign is not None:
    if metadata is None:
      metadata = {}
      metadata['_file_path'] = "UNK"
    logging.warning(f"Not confident about content in {metadata['_file_path']} at {strange_lt_sign.start()}, before {content[strange_lt_sign.start():strange_lt_sign.start()+16]} - returning")
    return None
  soup = BeautifulSoup(f"<body>{content}</body>", features="html.parser")
  return soup


fix_special_tags = _core.fix_special_tags
remove_links = _core.remove_links
fix_bold_italics = _core.fix_bold_italics
fix_private_use_roman = _core.fix_private_use_roman


def get_quasi_section_int_map(content, pattern, use_ordinal=False):
  return _core.get_quasi_section_int_map(content, pattern, use_ordinal)


def extract_codeblock(text: str, index: int = 0) -> str:
  return _core.extract_codeblock(text, index)
