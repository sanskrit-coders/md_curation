import logging

import regex

# Remove all handlers associated with the root logger object.

for handler in logging.root.handlers[:]:
  logging.root.removeHandler(handler)
logging.basicConfig(
  level=logging.DEBUG,
  format="%(levelname)s:%(asctime)s:%(module)s:%(lineno)d %(message)s")


def markdownify_plain_text(text_in):
  text = regex.sub(r"(?<=\S) *\n", r"  \n", text_in.strip())
  text = regex.sub(r"^ +", "", text, flags=regex.MULTILINE)
  text = regex.sub(r"^ +$", "", text, flags=regex.MULTILINE)
  return text


def unmarkdownify_linebreaks(text_in: str) -> str:
  """Strip Markdown line-break trailing spaces from each line while preserving paragraphs."""
  lines = (text_in or "").replace("\r\n", "\n").strip().splitlines()
  return "\n".join(line.rstrip() for line in lines)


