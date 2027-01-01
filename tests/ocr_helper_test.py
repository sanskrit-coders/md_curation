from md_curation.content_processor.ocr_helper import (
  LLM_PROOFREADING_STATE_SUMMARY,
  add_index_pending_todo,
  align_entries_to_pages,
  audit_cross_file_pages,
  audit_proofread_dir,
  audit_sanskrit_markdown_hygiene_dir,
  clean_raw_ocr_for_ingest,
  complete_llm_proofreading,
  decolumnize_two_column_markdown,
  decolumnize_two_column_page,
  extract_page_segments,
  find_column_split_fraction,
  find_vertical_line_scrambles,
  get_llm_proofreading_state,
  get_gemini_flash_mangled_sanskrit_files,
  insert_page_markers_from_witness,
  remove_llm_proofreading_state,
  remove_pending_todo,
  reorder_page_entries_by_witness,
  scan_sanskrit_markdown_hygiene,
  segment_reference_entries,
  set_llm_proofreading_state,
  set_pending_todo,
  split_two_column_image,
  split_two_column_images,
  validate_proofread_markdown,
)
from md_curation.file import MdFile


def test_get_gemini_flash_mangled_sanskrit_files_filters_and_returns_paths(tmp_path):
  import pytest
  pytest.importorskip("doc_curation")
  matching = tmp_path / "matching.md"
  matching.write_text(
    "धर्म " + " ".join(f"पूर्व-पश्चिम{i}" for i in range(20))
    + " " + " ".join(f"[[ref{i}|text]]" for i in range(5)),
    encoding="utf-8",
  )
  too_few_links = tmp_path / "too-few-links.md"
  too_few_links.write_text(
    "धर्म " + " ".join(f"पूर्व-पश्चिम{i}" for i in range(20))
    + " [[one|link]]",
    encoding="utf-8",
  )
  hindi = tmp_path / "hindi.md"
  hindi.write_text(
    "यह है और वह में नहीं क्या तुम लोग अपनी हैं थी थे होगा"
    + " " + " ".join(f"पूर्व-पश्चिम{i}" for i in range(20))
    + " " + " ".join(f"[[ref{i}|text]]" for i in range(5)),
    encoding="utf-8",
  )

  assert get_gemini_flash_mangled_sanskrit_files(tmp_path) == [str(matching)]


def test_validate_proofread_markdown_clean_and_flags():
  doc = (
    "[[P10]] Intro text with [[Prefect*|Perfect]] flag and note.[^10_1]\n\n"
    "[^10_1]: Note citing MBh XII. 142. 364.\\*\n\n"
    "[[P11]] Second *italic* paragraph with [[??]] doubt."
  )
  report = validate_proofread_markdown(doc, expected_pages=[10, 11])
  assert report["ok"] is True
  assert report["missing_pages"] == []
  assert report["duplicate_pages"] == []
  assert report["out_of_order_pages"] == []
  assert report["fn_refs"] == 1
  assert report["fn_defs"] == 1
  assert report["flags"] == ["[[Prefect*|Perfect]]", "[[??]]"]


def test_validate_proofread_markdown_ignores_old_asterisk_but_flags_new():
  doc = (
    "[[P10]] [[*ocr garbage|clean text]] and [[Foo*]|Bar]] with[^*] stay valid.\n\n"
    "[^*]: Asterisk footnote text.\n\n"
    "***\n\n"
    "[[P11]] [[*ocr|*unbalanced]] still flags NEW.\n\n"
    "[[P12]] [[foo|*italic*]] stays valid.\n\n"
    "[[P13]] Named asterisk footnotes[^*a] and[^*c] stay valid.\n\n"
    "[^*a]: First named asterisk footnote.\n\n"
    "[^*c]: Second named asterisk footnote."
  )
  report = validate_proofread_markdown(doc, expected_pages=[10, 11, 12, 13])
  assert report["ok"] is False
  assert report["odd_asterisk_paragraphs"] == [4]


def test_validate_proofread_markdown_detects_all_issue_types():
  bad = (
    "[[P12]] Text[[P12]]: with ([[P13]] and says[^12_1]: and [[CONT_HYPH]] <br> and *unclosed\n\n"
    "[[P11]] Out of order and orphan[^12_2].\n\n"
    "[^12_1]: 1. Duplicated prefix\n\n"
    "[^12_9]: Never referenced\n\n"
    "<details><summary>मूलम्</summary>\ntext\n</details>"
  )
  report = validate_proofread_markdown(bad, expected_pages=[10, 11, 12, 13], ignore_html_tags=("details", "summary"))
  assert report["ok"] is False
  assert report["missing_pages"] == ["10"]
  assert report["duplicate_pages"] == ["12"]
  assert report["out_of_order_pages"] == [11]
  assert report["unspaced_page_markers"] == ["Text[[P12]]:", "([[P13]]"]
  assert report["leftover_tags"] == ["[[CONT_HYPH]]"]
  assert report["missing_defs"] == ["12_2"]
  assert report["orphan_defs"] == ["12_1", "12_9"]
  assert report["duplicate_fn_prefixes"] == ["1"]
  assert report["html_tags"] == ["<br>"]
  assert report["odd_asterisk_paragraphs"] == [1]


def test_validate_proofread_markdown_check_headings_opt_in():
  bad_headings = (
    "## Jump\n\n"
    "[[P10]] First paragraph.\n\n"
    "#### Skipped H3\n\n"
    "Valid paragraph.\n"
  )
  default_report = validate_proofread_markdown(bad_headings, expected_pages=[10])
  assert default_report["ok"] is True
  assert "heading_issues" not in default_report

  strict_report = validate_proofread_markdown(bad_headings, expected_pages=[10], check_headings=True)
  assert strict_report["ok"] is False
  assert any("LEVEL_JUMP" in issue for issue in strict_report["heading_issues"])

  clean_headings = (
    "## Top Section\n\n"
    "[[P10]] First paragraph.\n\n"
    "### Subsection\n\n"
    "Valid paragraph.\n"
  )
  clean_report = validate_proofread_markdown(clean_headings, expected_pages=[10], check_headings=True)
  assert clean_report["ok"] is True
  assert clean_report["heading_issues"] == []


def test_validate_proofread_markdown_roman_duplicate_defs_and_brackets():
  roman_doc = (
    "[[Pi]] Preface start.\n\n"
    "[[Piv]] Continued preface with [[|inserted]] and [[noise|]] and [[??]]."
  )
  roman_report = validate_proofread_markdown(roman_doc, expected_pages=["i", "iv"])
  assert roman_report["ok"] is True
  assert roman_report["found_pages"] == ["i", "iv"]
  assert roman_report["illegible_spans"] == ["[[??]]"]

  bad_roman = "[[Piv]] Page four.\n\n[[Piii]] Out of order."
  bad_roman_report = validate_proofread_markdown(bad_roman)
  assert bad_roman_report["ok"] is False
  assert bad_roman_report["out_of_order_pages"] == ["iii"]

  bad_doc = (
    "[[P10]]Text with [[same|same]] and [[|]] and [[a|b[^10_1]]] "
    "and [[outer [[inner|y]]|z]] and [[unclosed.\n\n"
    "[^10_1]: First def.\n\n"
    "[^10_1]: Duplicate def."
  )
  bad_report = validate_proofread_markdown(bad_doc)
  assert bad_report["ok"] is False
  assert bad_report["unspaced_page_markers"] == ["[[P10]]Text"]
  assert bad_report["duplicate_defs"] == ["10_1"]
  assert bad_report["self_identical_corrections"] == ["[[same|same]]"]
  assert bad_report["both_empty_corrections"] == ["[[|]]"]
  assert bad_report["nested_marker_corrections"] == ["[[a|b[^10_1]]]", "[[outer [[inner|y]]|z]]"]
  assert len(bad_report["unclosed_brackets"]) == 1

  ignored_spacing = validate_proofread_markdown("[[P10]]Text.", ignore_unspaced_page_markers=True)
  assert ignored_spacing["ok"] is True
  assert ignored_spacing["unspaced_page_markers"] == ["[[P10]]Text."]


def test_llm_proofreading_state_and_proofreader_metadata_lifecycle(tmp_path):
  toml_path = tmp_path / "chapter.md"
  MdFile(file_path=str(toml_path), frontmatter_type=MdFile.TOML).dump_to_file(
    metadata={"title": "Chapter 18", "proofreader": "Existing Model"},
    content="[[P641]] Body text.\n",
    dry_run=False,
  )

  set_llm_proofreading_state(toml_path, "- Status: in progress (`[[P641]]` done)", dry_run=False)
  assert LLM_PROOFREADING_STATE_SUMMARY in toml_path.read_text(encoding="utf-8")
  assert get_llm_proofreading_state(toml_path) == "- Status: in progress (`[[P641]]` done)"

  # Active LLM proofreading state block must not trigger raw-HTML or bracket false positives.
  _, raw_content = MdFile(file_path=str(toml_path)).read()
  report = validate_proofread_markdown(raw_content, expected_pages=[641])
  assert report["ok"] is True
  assert report["has_llm_proofreading_state"] is True
  assert report["duplicate_pages"] == []

  # Updating state replaces in place without removing body.
  set_llm_proofreading_state(toml_path, "- Status: p. 650 next", dry_run=False)
  assert get_llm_proofreading_state(toml_path) == "- Status: p. 650 next"
  assert toml_path.read_text(encoding="utf-8").count(LLM_PROOFREADING_STATE_SUMMARY) == 1

  # Completion removes state and deduplicates scalar/list proofreader metadata.
  complete_llm_proofreading(toml_path, "Gemini 4 Hydrogen", dry_run=False)
  complete_llm_proofreading(toml_path, "Gemini 4 Hydrogen", dry_run=False)
  assert get_llm_proofreading_state(toml_path) is None
  meta, body = MdFile(file_path=str(toml_path)).read()
  assert meta["proofreader"] == ["Existing Model", "Gemini 4 Hydrogen"]
  assert body.strip() == "[[P641]] Body text."
  assert remove_llm_proofreading_state(toml_path, dry_run=False) is False

  # YAML frontmatter file should work equally cleanly.
  yaml_path = tmp_path / "yaml_doc.md"
  MdFile(file_path=str(yaml_path), frontmatter_type=MdFile.YAML).dump_to_file(
    metadata={"title": "Yaml Doc"},
    content="[[Pi]] Frontmatter.",
    dry_run=False,
  )
  set_llm_proofreading_state(yaml_path, "- Step 1", dry_run=False)
  complete_llm_proofreading(yaml_path, "Claude Sonnet 4", dry_run=False)
  ymeta, _ = MdFile(file_path=str(yaml_path)).read()
  assert ymeta["proofreader"] == ["Claude Sonnet 4"]


def test_llm_state_rejects_markdown_content_as_path(tmp_path, monkeypatch):
  import pytest

  monkeypatch.chdir(tmp_path)
  bogus_content = "+++\ntitle = \"Test\"\n+++\n> Source: `a/b/c.pdf`\n"
  with pytest.raises(ValueError, match="Invalid Markdown file path"):
    set_llm_proofreading_state(bogus_content, "- Step 1", dry_run=False)
  with pytest.raises(ValueError, match="Invalid Markdown file path"):
    get_llm_proofreading_state(bogus_content)
  with pytest.raises(ValueError, match="Invalid Markdown file path"):
    set_llm_proofreading_state("<details><summary>LLM proofreading state</summary>a/b</details>", "- Step 1", dry_run=False)
  assert list(tmp_path.iterdir()) == []


def test_audit_proofread_dir_skips_local_and_tracks_state(tmp_path):
  (tmp_path / "_index.md").write_text("+++\ntitle = \"Vol\"\n+++\n", encoding="utf-8")
  (tmp_path / "local").mkdir()
  (tmp_path / "local" / "notes.md").write_text("<bad>", encoding="utf-8")

  clean = tmp_path / "01_clean.md"
  MdFile(file_path=str(clean), frontmatter_type=MdFile.TOML).dump_to_file(
    metadata={"title": "01", "proofreader": ["Model A"]},
    content="<details><summary>LLM proofreading state</summary>\n\n- Resume at [[P2]]\n\n</details>\n\n[[P1]] Clean.",
    dry_run=False,
  )
  bad = tmp_path / "02_bad.md"
  MdFile(file_path=str(bad), frontmatter_type=MdFile.TOML).dump_to_file(
    metadata={"title": "02"},
    content="[[P2]] Unclosed [[oops",
    dry_run=False,
  )

  audit = audit_proofread_dir(tmp_path)
  assert sorted(audit.keys()) == ["01_clean.md", "02_bad.md"]
  assert audit["01_clean.md"]["ok"] is True
  assert audit["01_clean.md"]["has_llm_proofreading_state"] is True
  assert audit["01_clean.md"]["proofreaders"] == ["Model A"]
  assert audit["02_bad.md"]["ok"] is False
  assert len(audit["02_bad.md"]["unclosed_brackets"]) == 1

  with_index = audit_proofread_dir(tmp_path, include_index_files=True)
  assert "_index.md" in with_index


def test_validate_proofread_markdown_strict_markers_and_unbracketed_pipes(tmp_path):
  doc = (
    "[[P10]] Vessel [[madant],|madantī,]] with [[foo [1]|foo 1]] and [[a|b|c]].\n\n"
    "[[P11]] Clean [[|inserted]] edit vs [[noise|]] and [[blank| ]] deletions.\n\n"
    "O | Fire and Patnivat|\n"
    "| stray border line\n\n"
    "| Col A | Col B |\n"
    "| --- | --- |\n"
    "| ok [[x|y]] | ok [[|z]] |\n\n"
    "Escaped \\| pipe, inline `a | b` and ``c | d``, and <img alt=\"x|y\"> stay clean.\n\n"
    "```text\n"
    "raw | code | pipe\n"
    "```"
  )
  default_rep = validate_proofread_markdown(doc, expected_pages=[10, 11], ignore_html_tags=("img",))
  assert default_rep["ok"] is True
  assert default_rep["inner_bracket_corrections"] == ["[[madant],|madantī,]]", "[[foo [1]|foo 1]]"]
  assert default_rep["multi_pipe_corrections"] == ["[[a|b|c]]"]
  assert default_rep["empty_right_corrections"] == ["[[noise|]]", "[[blank| ]]"]
  assert default_rep["unbracketed_pipes"] == [
    "L5: O | Fire and Patnivat|",
    "L6: | stray border line",
  ]

  strict_rep = validate_proofread_markdown(doc, expected_pages=[10, 11], ignore_html_tags=("img",), strict_markers=True)
  assert strict_rep["ok"] is False

  clean_strict = validate_proofread_markdown(
    "[[P10]] Clean [[madant!|madantī]] and [[|added]].\n\n"
    "| A | B |\n|---|---|\n| 1 | 2 |\n",
    expected_pages=[10],
    strict_markers=True,
  )
  assert clean_strict["ok"] is True

  f = tmp_path / "strict_fail.md"
  MdFile(file_path=str(f), frontmatter_type=MdFile.TOML).dump_to_file(
    metadata={"title": "Strict"},
    content="[[P10]] Stray | pipe.",
    dry_run=False,
  )
  assert audit_proofread_dir(tmp_path)["strict_fail.md"]["ok"] is True
  assert audit_proofread_dir(tmp_path, strict_markers=True)["strict_fail.md"]["ok"] is False


def test_find_column_split_fraction_and_split_two_column_image(tmp_path):
  import pytest
  pytest.importorskip("PIL")
  from PIL import Image, ImageDraw

  w, h = 1000, 800
  im = Image.new("L", (w, h), 255)
  draw = ImageDraw.Draw(im)
  # Draw off-center text columns leaving the bright gutter around x = 425..475 (mid 0.45).
  draw.rectangle([30, 80, 420, 740], fill=40)
  draw.rectangle([485, 80, 960, 740], fill=40)

  frac = find_column_split_fraction(im)
  assert 0.42 <= frac <= 0.485

  p1 = tmp_path / "p-001.png"
  p2 = tmp_path / "p-002.png"
  im.save(p1)
  im.save(p2)

  left_im, right_im = split_two_column_image(p1)
  assert left_im.width < w and right_im.width < w
  assert left_im.height == h and right_im.height == h

  out_dir = tmp_path / "cols"
  pairs = split_two_column_images(tmp_path, out_dir)
  assert len(pairs) == 2
  assert pairs[0][0].name == "p-001_c1.png" and pairs[0][0].is_file()
  assert pairs[1][1].name == "p-002_c2.png" and pairs[1][1].is_file()


def test_decolumnize_two_column_page_and_markdown():
  single_page = (
    "सरोजकलिका [[a|b]] by भास्वत् | सिद्धान्तबिन्दु [[c|d]]\n"
    "धर्म and पूर्व-पश्चिम Con-     | — by पुरुषोत्तम.\n"
    "tains notes.                     \n"
    "                                 | Appendix note."
  )
  decol = decolumnize_two_column_page(single_page, unwrap_latin_hyphens=True)
  assert decol == (
    "सरोजकलिका [[a|b]] by भास्वत्\n"
    "धर्म and पूर्व-पश्चिम Contains notes.\n\n"
    "सिद्धान्तबिन्दु [[c|d]]\n"
    "— by पुरुषोत्तम.\n"
    "Appendix note."
  )

  space_aligned = (
    "Agniṣṭoma, 1133               Āgrayaṇa, 1106\n"
    "                               continued on right\n"
    "Agnihotra, 998"
  )
  assert decolumnize_two_column_page(space_aligned) == (
    "Agniṣṭoma, 1133\n"
    "Agnihotra, 998\n\n"
    "Āgrayaṇa, 1106\n"
    "continued on right"
  )

  multi_page = (
    "[[P1143]]\n"
    "Left 1          Right 1\n\n"
    "[[P1144]]\n"
    "Left 2 | Right 2"
  )
  assert decolumnize_two_column_markdown(multi_page) == (
    "[[P1143]]\n"
    "Left 1\n\n"
    "Right 1\n\n"
    "[[P1144]]\n"
    "Left 2\n\n"
    "Right 2"
  )


def test_extract_page_segments_and_witness_alignment():
  sample = "Intro prelude.\n\n[[P10]] Page ten text [[P11]] Page eleven text."
  prelude, segs = extract_page_segments(sample)
  assert prelude == "Intro prelude.\n\n"
  assert segs == [("10", " Page ten text "), ("11", " Page eleven text.")]
  assert prelude + "".join(f"[[P{pid}]]{body}" for pid, body in segs) == sample

  witness_raw = (
    "सरोजकलिका by भास्वत्कविरत्न.\n"
    "Dis-\nsertations on dharma.\n\n"
    "स्मृतिचन्द्रिका by वामदेवभट्टाचार्य.\n\n"
    "होरिलस्मृति m. in स्मृतिसारोद्धार.\n"
  )
  entries = segment_reference_entries(witness_raw, unwrap_latin_hyphens=True)
  assert entries == [
    "सरोजकलिका by भास्वत्कविरत्न. Dissertations on dharma.",
    "स्मृतिचन्द्रिका by वामदेवभट्टाचार्य.",
    "होरिलस्मृति m. in स्मृतिसारोद्धार.",
  ]

  noisy_ocr = (
    "[[P100]] सरोजकालिका by भास्वत्कविरत्न dissertatians on dharma.\n\n"
    "[[P101]] (long continuation of page 100 entry)\n\n"
    "[[P102]] स्मृतीचन्द्रिका by वामदेवभट्टाचार्य | होरिलस्मृति स्मृतिसारोद्धार"
  )
  alignments = align_entries_to_pages(entries, noisy_ocr)
  assert [a["page_id"] for a in alignments] == ["100", "102", "102"]

  annotated, summary = insert_page_markers_from_witness(entries, noisy_ocr)
  assert summary["skipped_pages"] == ["101"]
  assert summary["assigned_pages"] == ["100", "102"]
  rep = validate_proofread_markdown(annotated, expected_pages=[100, 102], strict_markers=True)
  assert rep["ok"] is True

  scrambled_ocr = [
    "स्मृतिसारोद्धार होरिलस्मृति",
    "सरोजकालिका भास्वत्कविरत्न",
    "extra orphan noise",
    "स्मृतीचन्द्रिका वामदेवभट्टाचार्य",
  ]
  reordered = reorder_page_entries_by_witness(scrambled_ocr, entries)
  assert reordered["ordered_ocr_blocks"] == [
    "सरोजकालिका भास्वत्कविरत्न",
    "स्मृतीचन्द्रिका वामदेवभट्टाचार्य",
    "स्मृतिसारोद्धार होरिलस्मृति",
  ]
  assert reordered["unmatched_ocr"] == [2]
  assert reordered["unmatched_witness"] == []


def test_validate_proofread_markdown_ignores_tag_and_code_asterisks():
  doc = (
    '[[P10]] Text mentioning `foo*bar` and '
    '<div class="js_include" detailsPattern="^विश्वास-प्रस्तुतिः.*" url="/x">\n'
    '</div>'
  )
  rep = validate_proofread_markdown(doc, expected_pages=[10], ignore_html_tags=("div",))
  assert rep["ok"] is True
  assert rep["odd_asterisk_paragraphs"] == []


def test_scan_sanskrit_markdown_hygiene_and_dir(tmp_path):
  import pytest
  pytest.importorskip("doc_curation")
  clean_md = tmp_path / "clean.md"
  clean_md.write_text(
    '+++\ntitle = "श्रीवेङ्कटेशभट्टविरचितबौधायनीयप्रयोगरत्नमाला"\n+++\n\n'
    '<details><summary>मूलम्</summary>\n'
    + "क" * 42
    + "\nಕन्नड\n</details>\n\n"
    '<div class="js_include" url="/x">\n'
    + "ख" * 42
    + "\n</div>\n\n"
    "धर्मार्थ-कामाः सफलाः।\n",
    encoding="utf-8",
  )
  dirty_md = tmp_path / "dirty.md"
  dirty_md.write_text(
    "+++\ntitle = \"Dirty\"\n+++\n\n"
    "Line five clean.\n"
    "Line six has ಕन्नड bleed.\n"
    "Line seven has [[??]] doubt and "
    + ("अ" * 40)
    + ".\n",
    encoding="utf-8",
  )

  clean_rep = scan_sanskrit_markdown_hygiene(clean_md.read_text(encoding="utf-8"))
  assert clean_rep["ok"] is True

  dir_rep = audit_sanskrit_markdown_hygiene_dir(tmp_path)
  assert dir_rep["clean.md"]["ok"] is True
  d_bad = dir_rep["dirty.md"]
  assert d_bad["ok"] is False
  assert d_bad["non_dev_indic"][0]["line"] == 6
  assert d_bad["uncertain_markers"][0]["line"] == 7
  assert d_bad["long_tokens"][0]["line"] == 7


def test_audit_cross_file_pages_detects_boundary_gap_and_duplicates(tmp_path):
  (tmp_path / "_index.md").write_text('+++\ntitle = "Book"\n+++\n', encoding="utf-8")
  (tmp_path / "01.md").write_text('+++\ntitle = "Ch1"\n+++\n\n[[P1]] A\n\n[[P2]] B\n', encoding="utf-8")
  (tmp_path / "02.md").write_text('+++\ntitle = "Ch2"\n+++\n\n[[P3]] C\n\n[[P4]] D\n', encoding="utf-8")
  clean = audit_cross_file_pages(tmp_path)
  assert clean["ok"] is True
  assert clean["total_pages"] == 4
  assert clean["missing_pages"] == []
  assert clean["duplicate_pages"] == {}
  assert clean["out_of_order_files"] == []

  # Drop trailing page of 01.md (boundary gap invisible to per-file audit) and duplicate P3
  (tmp_path / "01.md").write_text('+++\ntitle = "Ch1"\n+++\n\n[[P1]] A\n', encoding="utf-8")
  (tmp_path / "03.md").write_text('+++\ntitle = "Ch3"\n+++\n\n[[P3]] Dup\n', encoding="utf-8")
  broken = audit_cross_file_pages(tmp_path)
  assert broken["ok"] is False
  assert broken["missing_pages"] == [2]
  assert broken["duplicate_pages"] == {3: ["02.md", "03.md"]}
  assert broken["out_of_order_files"] == ["03.md"]


def test_find_vertical_line_scrambles_detects_interleaves_and_avoids_false_positives():
  scrambled = (
    '+++\ntitle = "Test"\n+++\n\n'
    "<details><summary>LLM proofreading state</summary>\n\n"
    "- Note: raw had text. words on p. 1\n\n"
    "</details>\n\n"
    "[[P1]] Even in respect of order, there Apart from those which\n"
    "are more than on any other religious text. words and versions. have been examined.\n\n"
    "[[P2]] He is one whose A devotee worships in The world and of The senses, "
    "while the A seeker studies the The Antahkarana.\n\n"
    "[[P3]] The control of Mind is swayed by senses. passions is difficult, "
    "and he will practise Yoga.\nafter sufficient effort in śāstra. hence he succeeds.\n"
  )
  hits = find_vertical_line_scrambles(scrambled)
  matches = [(h["kind"], h["match"], h["line"]) for h in hits]

  assert ("phrase_restart", "there Apart from", 11) in matches
  assert ("stranded_period", "text. words", 12) in matches
  assert ("stranded_period", "versions. have", 12) in matches
  assert ("phrase_restart", "whose A devotee", 14) in matches
  assert ("phrase_restart", "in The world", 14) in matches
  assert ("phrase_restart", "of The senses", 14) in matches
  assert ("phrase_restart", "the A seeker", 14) in matches
  assert ("phrase_restart", "the The Antahkarana", 14) in matches
  assert ("phrase_restart", "of Mind is", 16) in matches
  assert ("stranded_period", "senses. passions", 16) in matches
  assert ("stranded_period", "Yoga. after", 16) in matches
  assert ("stranded_period", "śāstra. hence", 17) in matches


def test_find_vertical_line_scrambles_zero_false_positives_on_clean_prose():
  clean = (
    '+++\ntitle = "Clean"\n+++\n\n'
    "## Section. iv and Heading\n\n"
    "[[P1]] Common abbreviations like e.g. this, i.e. that, etc. and others, vs. them, "
    "pp. ten, cf. above, ch. iii, vol. ii, no. five, Dr. who, Mr. and Mrs. who, "
    "Prof. who, Sr. monk, Jr. was, St. and Pt. who, Sri. who, viz. the Self, "
    "et al. have shown, ed. by him, fn. says, Ref. shows, Sec. deals, Fig. illustrates.\n\n"
    "[[P2]] The grace of God is infinite, the culture of India is ancient, "
    "the nature of Mind is fickle, and knowledge of Brahman is liberating as He is "
    "known by His grace in The Bhagavadgita and of A Passage to India.\n\n"
    "[[P3]] Fixed typos [[text. words|text. Words]] and [[whose A devotee|whose devotee]] "
    "plus inline `code. lower` and [site](https://example.org/foo.bar) stay clean.\n\n"
    "| Col 1 | Col 2 |\n"
    "| --- | --- |\n"
    "| table. row | whose A cell |\n\n"
    "```text\n"
    "raw. lower and whose A code\n"
    "```\n"
  )
  assert find_vertical_line_scrambles(clean) == []


def test_validate_proofread_markdown_check_vertical_scrambles_opt_in(tmp_path):
  doc = "[[P1]] The commentaries on this religious text. words have many versions.\n"

  # Backward-compatible default: disabled and key omitted
  default_rep = validate_proofread_markdown(doc, expected_pages=[1])
  assert default_rep["ok"] is True
  assert "vertical_line_scrambles" not in default_rep

  # Opt-in enabled: flags scramble and fails ok
  enabled_rep = validate_proofread_markdown(doc, expected_pages=[1], check_vertical_scrambles=True)
  assert enabled_rep["ok"] is False
  assert len(enabled_rep["vertical_line_scrambles"]) == 1
  assert enabled_rep["vertical_line_scrambles"][0]["match"] == "text. words"

  # Clean doc passes with empty list when enabled
  clean_rep = validate_proofread_markdown(
    "[[P1]] The grace of God is supreme (e.g. in this world).\n",
    expected_pages=[1],
    check_vertical_scrambles=True,
  )
  assert clean_rep["ok"] is True
  assert clean_rep["vertical_line_scrambles"] == []

  md_path = tmp_path / "01.md"
  MdFile(file_path=str(md_path), frontmatter_type=MdFile.TOML).dump_to_file(
    metadata={"title": "01"},
    content=doc,
    dry_run=False,
  )
  assert audit_proofread_dir(tmp_path)["01.md"]["ok"] is True
  assert audit_proofread_dir(tmp_path, check_vertical_scrambles=True)["01.md"]["ok"] is False


def test_clean_raw_ocr_for_ingest_and_pending_todo_lifecycle(tmp_path):
  raw = (
    "\ufeffhttp\\://acharya.org\n"
    "# Stray Heading\n\n"
    "Word *bold* \\- \\# [[bad]] [^1] | pipe\n\n"
    "phi-\nlosophy <tag> eGangotri\n\n\n\nend.\n"
  )
  cleaned = clean_raw_ocr_for_ingest(raw, extra_watermarks=["eGangotri"])
  assert "acharya.org" not in cleaned
  assert "eGangotri" not in cleaned
  assert "*" not in cleaned
  assert "# Stray" not in cleaned
  assert "Stray Heading" in cleaned
  assert "[ [bad] ]" in cleaned
  assert "[ ^1]" in cleaned
  assert "|" not in cleaned
  assert "philosophy &lt;tag&gt;" in cleaned

  doc_path = tmp_path / "doc.md"
  doc_path.write_text(
    f'+++\ntitle = "Sample"\n+++\n\n> **Source**: `vv-pdfs:sample.pdf`\n\n{cleaned}\n',
    encoding="utf-8",
  )
  set_pending_todo(doc_path, pending_summary="Sanskrit proofread pending.")
  txt = doc_path.read_text(encoding="utf-8")
  assert txt.find("> **Source**:") < txt.find("<details><summary>TODO: Pending</summary>") < txt.find("Stray Heading")
  rep = audit_proofread_dir(tmp_path, strict_markers=False, check_headings=True)
  assert rep["doc.md"]["ok"] is True

  assert remove_pending_todo(doc_path) is True
  assert remove_pending_todo(doc_path) is False

  idx = tmp_path / "_index.md"
  idx.write_text('+++\ntitle = "Idx"\n+++\n', encoding="utf-8")
  assert add_index_pending_todo(idx, "doc.md", "proofread pending") is True
  assert add_index_pending_todo(idx, "doc.md", "proofread pending") is False
  assert add_index_pending_todo(idx, "doc2.md", "headings pending") is True
  idx_txt = idx.read_text(encoding="utf-8")
  assert idx_txt.count("<details><summary>TODO: Pending</summary>") == 1
  assert "`doc.md`" in idx_txt and "`doc2.md`" in idx_txt


