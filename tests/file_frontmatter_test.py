import textwrap

from md_curation import markdownify_plain_text, unmarkdownify_linebreaks
from md_curation.content_processor import section_helper
from md_curation.file import MdFile, has_toml_frontmatter, order_metadata, parse_frontmatter_and_body


def test_parse_and_format_toml_frontmatter_and_tables():
  raw = textwrap.dedent('''\
    +++
    id = "sample"
    tags = ["A", "B"]

    [timing]
    month_number = 5

    [description]
    en = """Line 1
    "quoted" line 2"""
    +++

    ## Timing
    Everyday.
  ''')
  assert has_toml_frontmatter(raw)
  meta, body = MdFile.from_string(raw)
  assert meta["id"] == "sample"
  assert meta["timing"]["month_number"] == 5
  assert '"quoted" line 2' in meta["description"]["en"]
  assert "## Timing" in body

  # Ensure order_metadata keeps scalars before [table] keys so toml.dumps stays valid
  mixed = {"timing": {"a": 1}, "id": "x", "title": "My Title"}
  ordered = order_metadata(mixed)
  assert list(ordered.keys()) == ["title", "id", "timing"]
  dumped = MdFile.format_toml_md(mixed, "\n## Body\nHello")
  reloaded_meta, reloaded_body = parse_frontmatter_and_body(dumped)
  assert reloaded_meta == {"title": "My Title", "id": "x", "timing": {"a": 1}}
  assert "## Body" in reloaded_body


def test_section_helper_subsections_shift_and_lists():
  md = textwrap.dedent("""\
    +++
    title = "Event"
    +++

    ## Timing
    Every Ekadashi.

    ## Description (en)
    Intro paragraph.

    ### Subheading
    ```markdown
    ## Not a heading in code
    ```

    ## References
    ### Primary
    - Ref 1
    - Ref 2

    ### Secondary
    * Ref 3
  """)
  preamble, sections = section_helper.split_preamble_and_raw_sections(md, level=2)
  assert "title" in preamble
  assert [s.title for s in sections] == ["Timing", "Description (en)", "References"]

  desc_unfolded = section_helper.shift_heading_levels(sections[1].body, delta=-1)
  assert "\n## Subheading\n" in desc_unfolded
  assert "## Not a heading in code" in desc_unfolded
  assert section_helper.shift_heading_levels(desc_unfolded, delta=1) == sections[1].body

  _, ref_subs = sections[2].subsections(level=3)
  assert [s.title for s in ref_subs] == ["Primary", "Secondary"]
  assert section_helper.parse_bullet_list(ref_subs[0].body) == ["Ref 1", "Ref 2"]
  assert section_helper.parse_bullet_list(ref_subs[1].body) == ["Ref 3"]
  assert section_helper.format_bullet_list(["A", "B"]) == "- A\n- B"
  assert section_helper.format_section("Timing", "Daily", level=2) == "## Timing\nDaily"


def test_markdownify_and_unmarkdownify_linebreaks():
  src = "Line 1\nLine 2\n\nLine 3"
  md = markdownify_plain_text(src)
  assert md == "Line 1  \nLine 2  \n\nLine 3"
  assert unmarkdownify_linebreaks(md) == src
