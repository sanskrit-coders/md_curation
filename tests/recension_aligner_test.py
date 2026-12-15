"""Tests for Rust-backed md_curation.content_processor.commentary.recension_aligner."""
from pathlib import Path

from md_curation.content_processor.commentary import recension_aligner as ra
from md_curation.content_processor.details import common as dc


def test_transliterate_preserving_urls():
  inp = "ನೋಡಿ https://kn.wikipedia.org/wiki/ಸಂವತ್ಸರಗಳು ಮತ್ತು ನಮಃ."
  out = ra.transliterate_preserving_urls(inp, from_scheme="kannada", to_scheme="devanagari")
  assert "https://kn.wikipedia.org/wiki/ಸಂವತ್ಸರಗಳು" in out
  assert "नमः." in out


def test_merge_bilingual_quote_tree_and_idempotency(tmp_path: Path):
  src = tmp_path / "src" / "01_parva"
  tgt = tmp_path / "tgt" / "01_parva"
  src.mkdir(parents=True)
  tgt.mkdir(parents=True)

  (src / "001.md").write_text(
    '+++\ntitle = "001"\n+++\n'
    '<details><summary>ಪ್ರವೇಶ</summary>\nignored\n</details>\n'
    '<details><summary>ಸಾರ</summary>\nಸಾರಾಂಶ.\n</details>\n\n'
    '>ವೈಶಂಪಾಯನ ಉವಾಚ\nನಾರಾಯಣಂ ನಮಸ್ಕೃತ್ಯ ನರಂ ಚೈವ ನರೋತ್ತಮಮ್ ।\n> \n'
    'ನಾರಾಯಣನಿಗೆ ನಮಸ್ಕಾರ[^1].\n\n'
    '<details><summary>ಸಮಾಪ್ತಿ</summary>\nಇತಿ ಪ್ರಥಮೋಽಧ್ಯಾಯಃ\nಇದು ಮೊದಲ ಅಧ್ಯಾಯವು.\n</details>\n\n'
    '[^1]: ವಿಷ್ಣು.\n',
    encoding="utf-8",
  )

  host_orig = (
    '+++\ntitle = "001"\n+++\n'
    '<details><summary>सर्वाष् टीकाः</summary>\n\n'
    '<details><summary>भागसूचना</summary>\n१\n</details>\n</details>\n\n'
    '<details open><summary>विश्वास-प्रस्तुतिः</summary>\n\n'
    'नारायणं नमस्कृत्य नरं चैव नरोत्तमम्।\n</details>\n\n'
    '<details><summary>सर्वाष् टीकाः</summary>\n\n'
    '<details><summary>मूलम् (गोरक्षपुर-पाठः)</summary>\n\n'
    'नारायणं नमस्कृत्य नरं चैव नरोत्तमम्।\n</details>\n\n'
    '<details><summary>मूलम् (समाप्तिः) (गोरक्षपुर-पाठः)</summary>\n\n'
    'इति प्रथमोऽध्यायः।\n</details>\n</details>\n'
  )
  (tgt / "001.md").write_text(host_orig, encoding="utf-8")

  st_dry = ra.merge_bilingual_quote_tree(tmp_path / "src", tmp_path / "tgt", dry_run=True)
  assert st_dry["matched_units"] == 1
  assert (tgt / "001.md").read_text(encoding="utf-8") == host_orig

  st = ra.merge_bilingual_quote_tree(tmp_path / "src", tmp_path / "tgt", dry_run=False)
  assert st["files_updated"] == 1
  out = (tgt / "001.md").read_text(encoding="utf-8")
  assert "<summary>BM Ramesh - सारः</summary>" in out
  assert "<summary>BM Ramesh</summary>" in out
  assert "<summary>BM Ramesh (समाप्तिः)</summary>" in out
  assert "[^bmr_01_001_1_1]: विष्णु." in out
  assert dc.has_balanced_details(out)

  # Second run is idempotent.
  st2 = ra.merge_bilingual_quote_tree(tmp_path / "src", tmp_path / "tgt", dry_run=False)
  assert st2["files_updated"] == 0


def test_merge_mula_commentary_dir(tmp_path: Path):
  sarva = tmp_path / "sarva"
  nk = tmp_path / "nk"
  sarva.mkdir()
  nk.mkdir()

  (sarva / "001.md").write_text(
    '+++\ntitle = "001"\n+++\n\n'
    '<details open><summary>विश्वास-प्रस्तुतिः</summary>\n\n'
    'धर्मक्षेत्रे कुरुक्षेत्रे समवेता युयुत्सवः ॥ १ ॥\n</details>\n\n'
    '<details><summary>मूलम्</summary>\n\n'
    'धर्मक्षेत्रे कुरुक्षेत्रे समवेता युयुत्सवः ॥ १ ॥\n</details>\n\n'
    '<details open><summary>विश्वास-प्रस्तुतिः</summary>\n\n'
    'मामकाः पाण्डवाश्चैव किमकुर्वत सञ्जय ॥ २ ॥\n</details>\n\n'
    '<details><summary>मूलम्</summary>\n\n'
    'मामकाः पाण्डवाश्चैव किमकुर्वत सञ्जय ॥ २ ॥\n</details>\n',
    encoding="utf-8",
  )

  (nk / "001.md").write_text(
    '+++\ntitle = "001"\n+++\n'
    '<details open><summary>मूलम् - 001</summary>\n\n'
    'धर्मक्षेत्रे कुरुक्षेत्रे समवेता युयुत्सवः॥१॥\n</details>\n\n'
    '<details><summary>नील-कण्ठ–चतुर्-धरः - 001</summary>\n\n'
    'टीका १॥\n</details>\n\n'
    '<details open><summary>मूलम् - 002</summary>\n\n'
    'मामकाः पाण्डवाश्चैव किमकुर्वताहो सञ्जय॥२॥\n</details>\n\n'
    '<details><summary>नील-कण्ठ–चतुर्-धरः - 002</summary>\n\n'
    'टीका २॥\n</details>\n\n'
    '<details open><summary>मूलम् - 003</summary>\n\n'
    'अधिकः श्लोकः कश्चन पठ्यते अत्र नूतनः॥३॥\n</details>\n',
    encoding="utf-8",
  )

  st = ra.merge_mula_commentary_dir(sarva, nk, dry_run=False)
  assert st["comm_matched"] == 2
  assert st["mula_diffs"] == 1
  assert st["extra_clusters"] == 1

  out = (sarva / "001.md").read_text(encoding="utf-8")
  assert out.count("<summary>सर्वाष् टीकाः</summary>") == 3
  assert out.count("<summary>मूलम् (नील-कण्ठ-पाठः)</summary>") == 2
  assert out.count("<summary>विश्वास-प्रस्तुतिः - अधिकः पाठः (नील-कण्ठ-पाठः)</summary>") == 1
  assert dc.has_balanced_details(out)
