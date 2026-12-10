"""Tests for md_curation.content_processor.commentary.variant_merger."""
import json

from md_curation.content_processor.commentary import variant_merger as vm
from md_curation.content_processor.details import common as dc


def _host(*verses):
  """Build a tiny host file from verse strings (VP + mūlam per verse)."""
  parts = ["+++\ntitle = \"test\"\n+++\n"]
  for v in verses:
    parts.append("<details open><summary>विश्वास-प्रस्तुतिः</summary>\n\n%s</details>" % v)
    parts.append("<details><summary>मूलम्</summary>\n\n%s</details>" % v)
  return "\n  \n\n".join(parts) + "\n"


def _variant(*blocks):
  out = []
  for n, b in enumerate(blocks, start=1):
    out.append("## १.%d\n\n%s" % (n, b))
  return "\n".join(out) + "\n"


def _balanced(text):
  assert dc.has_balanced_details(text), "unbalanced <details> tags"


def test_identical_verses_get_no_alt():
  host = _host("यद् योगिभिः पूज्यते हरिः ॥ १ ॥")
  var = _variant("यद् योगिभिः पूज्यते हरिः ॥ १ ॥")
  canon = vm.parse_canon_text(host, "01.md")
  variant = vm.parse_variant_text(var)
  al = vm.align_verses(canon, variant)
  assert len(al.pairs) == 1 and not al.var_only and not al.canon_only
  assert vm.build_alt_map(al, canon, variant) == {}
  out = vm.insert_alternate_mulas(host, [(0, canon[0])], {}, vm.VariantConfig())
  assert out == host


def test_sandhi_difference_gets_alt_and_wrapper():
  host = _host("सङ्क्षोभयामास कथं संसारम् ॥ २ ॥")
  var = _variant("संक्षोभयामास कथं संसारम् ॥ २ ॥")
  canon = vm.parse_canon_text(host, "01.md")
  variant = vm.parse_variant_text(var)
  al = vm.align_verses(canon, variant)
  assert len(al.pairs) == 1
  altmap = vm.build_alt_map(al, canon, variant)
  assert list(altmap) == [0]
  out = vm.insert_alternate_mulas(host, [(0, canon[0])], altmap, vm.VariantConfig())
  _balanced(out)
  assert out.count("<summary>सर्वाष् टीकाः</summary>") == 1
  assert out.count("मूलम् (indike-पाठः)") == 1
  assert "संक्षोभयामास" in out
  # Canonical mūlam untouched.
  assert out.count("सङ्क्षोभयामास") == 2  # VP + mūlam


def test_speaker_labels_carried_into_alt():
  host = _host("मार्कण्डेय उवाच ।\nततस्ते मुनयः सर्वे ॥ ३ ॥")
  var = _variant("मार्कण्डेय उवाच", "ततस्ते मुनयः सर्वे ॥ ३ ॥")
  canon = vm.parse_canon_text(host, "01.md")
  variant = vm.parse_variant_text(var)
  assert len(variant) == 1
  assert "मार्कण्डेय उवाच" in variant[0].alt_text
  # Identical apart from the daṇḍa after उवाच → still differs → alt kept.
  altmap = vm.build_alt_map(vm.align_verses(canon, variant), canon, variant)
  assert list(altmap) == [0]


def test_split_variant_merges_into_single_alt():
  host = _host("पादोऽयमाद्यः ।\nपादो द्वितीयोऽत्र ॥ १ ॥")
  var = _variant("पादोऽयमाद्यः ।", "पादो द्वितीयोऽत्र वै ॥ १ ॥")
  canon = vm.parse_canon_text(host, "01.md")
  variant = vm.parse_variant_text(var)
  al = vm.align_verses(canon, variant)
  assert al.pairs == {0: [0, 1]}, al.pairs
  assert not al.var_only
  altmap = vm.build_alt_map(al, canon, variant)
  assert list(altmap) == [0]
  assert "वै" in altmap[0]


def test_split_canon_attaches_merge_to_first_only():
  host = _host("प्रथमः पादोऽत्र वर्तते ।", "द्वितीयः पादोऽत्र वर्तते ॥ १ ॥")
  var = _variant("प्रथमः पादोऽत्र वर्तते ।\nद्वितीयः पादोऽत्र वै ॥ १ ॥")
  canon = vm.parse_canon_text(host, "01.md")
  variant = vm.parse_variant_text(var)
  assert len(variant) == 1
  al = vm.align_verses(canon, variant)
  assert al.pairs.get(0) == [0], al.pairs
  assert 1 in al.canon_only
  altmap = vm.build_alt_map(al, canon, variant)
  assert list(altmap) == [0]


def test_colophon_and_title_drops():
  host = _host(
    "इति श्रीग्रन्थे प्रथमोऽध्यायः ॥ १ ॥",
    "यद् योगिभिः पूज्यते हरिः ॥ २ ॥",
  )
  var = _variant(
    "कालिकापुराणम्",
    "श्रीगणेशाय नमः",
    "इति श्रीग्रन्थे प्रथमोऽध्यायः ॥ १ ॥",
    "४ ॥",
    "यद् योगिभिः पूज्यते हरिः ॥ २ ॥",
  )
  cfg = vm.VariantConfig(title_drops=frozenset(["कालिकापुराणम्", "श्रीगणेशाय नमः"]))
  canon = vm.parse_canon_text(host, "01.md", cfg)
  variant = vm.parse_variant_text(var, cfg)
  assert len(variant) == 1, [v.alt_text for v in variant]
  al = vm.align_verses(canon, variant, cfg)
  # Colophon mūlam is pre-excluded; the verse pairs; debris never surfaces.
  assert al.pairs == {1: [0]}, al.pairs
  assert 0 in al.canon_only


def test_variant_only_verse_gets_new_cluster():
  host = _host("प्रथमः श्लोकः ॥ १ ॥", "तृतीयः श्लोकः ॥ ३ ॥")
  cfg = vm.VariantConfig()
  canon = vm.parse_canon_text(host, "01.md", cfg)
  variant = vm.parse_variant_text(
    _variant("प्रथमः श्लोकः ॥ १ ॥", "मध्यमः श्लोकोऽत्र ॥ २ ॥", "तृतीयः श्लोकः ॥ ३ ॥"), cfg
  )
  al = vm.align_verses(canon, variant, cfg)
  assert al.var_only == [1], al
  out = vm.insert_variant_only_clusters(host, canon, [(0, variant[1].alt_text)], cfg)
  _balanced(out)
  assert out.count("<summary>विश्वास-प्रस्तुतिः</summary>") == 3
  assert out.count("मूलम् (indike-पाठः)") == 1
  # Sequential position: new cluster sits between the two canonical ones.
  assert out.index("मध्यमः") > out.index("प्रथमः")
  assert out.index("मध्यमः") < out.index("तृतीयः")


def test_wrap_bare_verses_and_strays():
  host = (
    "+++\ntitle = \"०१\"\n+++\n\n"
    "<details><summary>मूलम्</summary>\n\nपूर्वं श्लोकः\n</details>\n"
    "३ ॥\n\n"
    "मार्कण्डेय उवाच\n\n"
    "नवीनः श्लोकोऽत्र वर्तते ॥ २ ॥\n\n"
    "<details open><summary>विश्वास-प्रस्तुतिः</summary>\n\nअग्रिमः ॥ ३ ॥</details>\n\n"
    "<details><summary>मूलम्</summary>\n\nअग्रिमः ॥ ३ ॥</details>\n\n"
    "<details><summary>मूलम्</summary>\n\nपरः श्लोकः ॥ ४ ॥</details>\n"
    "(\n"
  )
  new_text, report = vm.wrap_bare_verses(host)
  _balanced(new_text)
  # Bare verse became VP + mūlam with the speaker merged in ...
  assert new_text.count("<summary>विश्वास-प्रस्तुतिः</summary>") == 2
  assert "मार्कण्डेय उवाच\nनवीनः श्लोकोऽत्र वर्तते ॥ २ ॥" in new_text
  # ... the stray number and paren were re-attached, not clustered ...
  assert report["appended"] == ["३॥", "("]
  assert "३॥</details>" in new_text
  assert "परः श्लोकः ॥ ४ ॥ (" in new_text
  # ... and wrapping is idempotent.
  new_text2, report2 = vm.wrap_bare_verses(new_text)
  assert new_text2 == new_text
  assert report2["wrapped"] == [] and report2["appended"] == []


def test_audit_spillover_direction():
  canon = [
    vm.CanonMula("01.md", 0, full="स्वपाठोऽयमत्र वर्तते ।", verse="स्वपाठोऽयमत्र वर्तते ।"),
    vm.CanonMula("01.md", 1, full="परपाठोऽप्यत्र वर्तते ॥ २ ॥", verse="परपाठोऽप्यत्र वर्तते ॥ २ ॥"),
  ]
  variant = [
    vm.VariantVerse(1, 1, alt_text="स्वपाठोऽयमत्र वर्तते ।\nपरपाठोऽप्यत्र वर्तते ॥ २ ॥",
                    verse_text="स्वपाठोऽयमत्र वर्तते ।\nपरपाठोऽप्यत्र वर्तते ॥ २ ॥"),
    vm.VariantVerse(1, 2, alt_text="परपाठोऽप्यत्र वर्तते ॥ २ ॥\nस्वपाठोऽयमत्र वर्तते ।",
                    verse_text="परपाठोऽप्यत्र वर्तते ॥ २ ॥\nस्वपाठोऽयमत्र वर्तते ।"),
  ]
  al = vm.VariantAlignment(pairs={0: [0], 1: [1]}, canon_only=[], var_only=[])
  flags = vm.audit_alignment(al, canon, variant, window=10)
  assert flags["forward"] == [(0, 1, "परपाठोऽप्य")]
  assert [(c, n) for c, n, _ in flags["backward"]] == [(1, 0)]
  assert flags["backward"][0][2].startswith("स्वपाठो")
  # Identical alts raise no flags.
  ideal = vm.VariantAlignment(pairs={0: [0]}, canon_only=[], var_only=[])
  one = [vm.VariantVerse(1, 1, alt_text="स्वपाठोऽयमत्र वर्तते ।", verse_text="स्वपाठोऽयमत्र वर्तते ।")]
  assert vm.audit_alignment(ideal, canon[:1], one) == {"forward": [], "backward": []}


def test_end_to_end_directory(tmp_path):
  host = _host("यद् योगिभिः पूज्यते हरिः ॥ १ ॥", "ततस्ते मुनयः सर्वे ॥ २ ॥")
  (tmp_path / "01.md").write_text(host, encoding="utf-8")
  (tmp_path / "_index.md").write_text("+++\ntitle = \"x\"\n+++\n", encoding="utf-8")
  var = _variant(
    "यद् योगिभिः पूज्यते हरिः ॥ १ ॥",
    "ततस्ते मुनयः सर्वे वै ॥ २ ॥",
    "अत्राधिकः श्लोकः ॥ ३ ॥",
  )
  cfg = vm.VariantConfig(source="indike")
  new_texts, report = vm.interleave_directory(str(tmp_path), var, cfg)
  assert set(new_texts) == {"01.md"}
  _balanced(new_texts["01.md"])
  assert report["canon_blocks"] == 2
  assert report["paired"] == 2
  assert report["alt_blocks"] == 1
  assert len(report["variant_only_inserted"]) == 1
  assert report["variant_only_inserted"][0][:2] == (1, 3)
  assert report["source"] == "indike"
  # Dry run writes nothing.
  assert (tmp_path / "01.md").read_text(encoding="utf-8") == host
  # CLI --apply writes files (variant file lives outside the host dir).
  var_dir = tmp_path / "var"
  var_dir.mkdir()
  var_file = var_dir / "var.md"
  var_file.write_text(var, encoding="utf-8")
  report_file = tmp_path / "report.json"
  assert (
    vm.main(
      [
        "--host-dir", str(tmp_path),
        "--variant", str(var_file),
        "--report", str(report_file),
        "--apply",
      ]
    )
    == 0
  )
  assert (tmp_path / "01.md").read_text(encoding="utf-8") == new_texts["01.md"]
  assert json.loads(report_file.read_text(encoding="utf-8"))["paired"] == 2
