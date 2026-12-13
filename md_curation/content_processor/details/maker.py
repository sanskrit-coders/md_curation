"""Thin Python shell over the Rust core (`md_curation._core`)."""

import regex

from md_curation import _core
from md_curation.content_processor import section_helper
from md_curation.content_processor.details.common import count_details_tags
from md_curation.utils import patterns

interleave_from_file = _core.interleave_from_file
pattern_to_details = _core.pattern_to_details
paragraphs_to_details = _core.paragraphs_to_details
sections_to_details = _core.sections_to_details
shlokas_to_details = _core.shlokas_to_details
shlokas_to_muula_viprastuti_details = _core.shlokas_to_muula_viprastuti_details
translation_details = _core.translation_details
wrap_into_detail = _core.wrap_into_detail
non_detail_parts_to_detail = _core.non_detail_parts_to_detail
extract_paired_details = _core.extract_paired_details

_FRONTMATTER_RE = regex.compile(r"\A\+\+\+\r?\n[\s\S]*?\r?\n\+\+\+[ \t]*(?:\r?\n|\Z)|\A---\r?\n[\s\S]*?\r?\n---[ \t]*(?:\r?\n|\Z)")


def generic_sanskrit_vipra_mUla(content, start_text=None,
                               vishvaasa_title="विश्वास-प्रस्तुतिः",
                               muula_title="मूलम्",
                               split_sentences=True,
                               to_us_accents=False,
                               unaccented_vishvaasa_title=None,
                               vishvaasa_preprocessor=None):
  return _core.generic_sanskrit_vipra_mula(
    content, start_text, vishvaasa_title, muula_title, split_sentences,
    to_us_accents, unaccented_vishvaasa_title, vishvaasa_preprocessor)


def interleave_paired_mUla_commentary(
  target_content,
  source_content,
  commentary_title,
  variant_mUla_title=None,
  source_mUla_title="मूलम्",
  source_commentary_title="व्याख्या",
  target_mUla_title="मूलम्",
  mUla_clean_fn=None,
  commentary_clean_fn=None,
  pair_transform_fn=None,
  mUla_same_fn=None,
  insert_into_empty_headings=True,
  commentary_attributes_str=None,
):
  return _core.interleave_paired_mula_commentary(
    target_content, source_content, commentary_title, variant_mUla_title,
    source_mUla_title, source_commentary_title, target_mUla_title,
    mUla_clean_fn, commentary_clean_fn, pair_transform_fn, mUla_same_fn,
    insert_into_empty_headings, commentary_attributes_str)


def interleave_paired_mUla_commentary_file(
  target_md_file,
  source_file,
  commentary_title,
  variant_mUla_title=None,
  source_mUla_title="मूलम्",
  source_commentary_title="व्याख्या",
  target_mUla_title="मूलम्",
  mUla_clean_fn=None,
  commentary_clean_fn=None,
  pair_transform_fn=None,
  mUla_same_fn=None,
  insert_into_empty_headings=True,
  commentary_attributes_str=None,
  remove_from_source=True,
  delete_empty_source=True,
  dry_run=False,
):
  return _core.interleave_paired_mula_commentary_file(
    target_md_file, source_file, commentary_title, variant_mUla_title,
    source_mUla_title, source_commentary_title, target_mUla_title,
    mUla_clean_fn, commentary_clean_fn, pair_transform_fn, mUla_same_fn,
    insert_into_empty_headings, commentary_attributes_str,
    remove_from_source, delete_empty_source, dry_run)


def _split_frontmatter(content):
  match = _FRONTMATTER_RE.match(content or "")
  if match is None:
    return "", content or ""
  return match.group(0), (content or "")[match.end():]


def _check_details_balanced(text, label="content"):
  """Raise ValueError if `<details` and `</details>` counts disagree."""
  opens, closes = count_details_tags(text)
  if opens != closes:
    raise ValueError(
      f"Unbalanced <details> tags in {label}: {opens} open vs {closes} close."
    )


def _find_empty_leaf_heading_ends(content, detail_spans):
  """Return end offsets of headings with no content or subheadings before the next <=-level heading."""
  def _in_details(pos):
    return any(s <= pos < e for s, e in detail_spans)

  headings = [
    (h.start, h.end, h.level)
    for h in section_helper.find_headings(
      content,
      allow_leading_whitespace=True,
      skip_details=True,
      skip_frontmatter=False,
    )
    if not _in_details(h.start)
  ]
  empty_ends = []
  for idx, (_, h_end, level) in enumerate(headings):
    limit = len(content)
    for j in range(idx + 1, len(headings)):
      if headings[j][2] <= level:
        limit = headings[j][0]
        break
    if any(not (e <= h_end or s >= limit) for s, e in detail_spans):
      continue
    if not content[h_end:limit].strip():
      empty_ends.append(h_end)
  return empty_ends


def _remove_spans_preserving_spacing(text, spans):
  """Remove non-overlapping character spans and collapse extra blank lines."""
  if not spans:
    return text
  out = []
  pos = 0
  for s, e in sorted(spans):
    if s > pos:
      out.append(text[pos:s])
    pos = max(pos, e)
  if pos < len(text):
    out.append(text[pos:])
  cleaned = regex.sub(r"\n{3,}", "\n\n", "".join(out)).strip()
  return f"{cleaned}\n" if cleaned else ""
