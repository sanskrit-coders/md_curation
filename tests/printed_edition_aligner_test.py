"""Tests for Rust-backed printed-edition Mūlam+Ṭīkā extractor & pratīka Viterbi aligner."""

from md_curation.content_processor.commentary import sarva_merger


def test_split_fused_mula_tika_line():
  mula_stream = (
    "aSezajagadDitAnuSAsanaSrutinikaraSirasisamaDigatoyamarTa"
    "jIvaparamAtmayATAtmyajJAnapUrvakavarRASramaDarmetikartavyatAka"
  )
  pure = sarva_merger.split_fused_mula_tika_line(
    "अशेषजगद्धितानुशासनश्रुतिनिकरशिरसि समधिगतोऽयमर्थः ॥",
    mula_stream,
    cursor=0,
  )
  assert pure["kind"] == "MULA"
  assert pure["tika_part"] == ""

  fused = sarva_merger.split_fused_mula_tika_line(
    "अशेषजगद्धितानुशासनश्रुतिनिकरशिरसि समधिगतोऽयमर्थः ॥ ततोपि पक्षत्रयोपन्यास इति निर्वाहो वरम् । कस्यचिन्मतस्यार्थसिद्धत्वाद् अवान्तरविभागस्य कल्प्यत्वोपपत्तेः ।",
    mula_stream,
    cursor=0,
  )
  assert fused["kind"] == "FUSED"
  assert "समधिगतोऽयमर्थः" in fused["mula_part"]
  assert fused["tika_part"].startswith("ततोपि")

  tika = sarva_merger.split_fused_mula_tika_line(
    "अथ प्रथमश्लोकार्थमीषद्विस्तरेण वदन् प्राकरणिकमर्थं प्रतिजानीते ।",
    mula_stream,
    cursor=0,
  )
  assert tika["kind"] == "TIKA"


def test_extract_sanskrit_pratika_signals_sandhi_fused():
  sig1 = sarva_merger.extract_sanskrit_pratika_signals("अथ घटकश्रुतिमाह य आत्मनीति ।")
  flat1 = [c for grp in sig1["leadin_pratika_groups"] for c in grp]
  assert any("Atmani" in c for c in flat1), flat1

  sig2 = sarva_merger.extract_sanskrit_pratika_signals("प्रथमं जीवात्मस्वरूपमाह जीवात्मेति ।")
  flat2 = [c for grp in sig2["leadin_pratika_groups"] for c in grp]
  assert "jIvAtma" in flat2, flat2

  sig3 = sarva_merger.extract_sanskrit_pratika_signals("तस्मान्न भवदुक्तस्योपायतेत्यत्राह अस्येति ।")
  flat3 = [c for grp in sig3["leadin_pratika_groups"] for c in grp]
  assert "asya" in flat3, flat3


def test_separate_page_footnotes_keeps_sandwiched_hyphen_tika():
  lines = [
    (1, "वेदार्थसंग्रहः"),
    (2, "अथ प्रथमश्लोकार्थमीषद्विस्तरेण वदन् प्रतिजानीते । समधिगतः"),
    (3, "१. अपार्थ-पा०"),
    (4, "सम्यगधिगतः, अनधीत-"),
    (5, "1. रामा. सु. ४२-३३."),
    (6, "2. भार. १-१-२६."),
  ]
  body, fns = sarva_merger.separate_page_footnotes(lines)
  assert any("सम्यगधिगतः, अनधीत-" in s for _, s in body)
  assert len(fns) == 3
  assert any("अपार्थ-पा०" in s for _, s in fns)


def test_split_quote_safe_danda_segments():
  txt = 'तत्र प्रमाणमाह "तमेवं विद्वान् अमृत इह भवति । नान्यः पन्थाः ॥" इति । ततः परम् आह ||'
  segs = sarva_merger.split_quote_safe_danda_segments(txt)
  assert len(segs) == 2
  assert "नान्यः पन्थाः" in segs[0]
  assert segs[1].endswith("॥")


def test_extract_and_align_printed_edition_end_to_end():
  host_mulas = [
    "अशेषचिदचिद्वस्तुशेषिणे शेषशायिने । निर्मलानन्तकल्याणनिधये विष्णवे नमः ॥",
    "तत्त्वमसि । अयमात्मा ब्रह्म ।",
    "य आत्मनि तिष्ठन्न् आत्मनोऽन्तरो यमात्मा न वेद ।",
    "एष सर्वभूतान्तरात्मापहतपाप्मा दिव्यो देव एको नारायणः ।",
  ]
  src = """वेदार्थसंग्रहः
१
अशेषचिदचिद्वस्तुशेषिणे शेषशायिने । निर्मलानन्तकल्याणनिधये विष्णवे नमः ॥
वरदं द्विरदाद्रिशेखरं कमलाया दयितं दयानिधिम् ॥ १ ॥
अशेषेत्यादि श्लोकद्वयेन प्रारिप्सितप्रकरणाविघ्नपरिसमाप्त्यर्थं मङ्गलमाचरति ।
१. आरिप्सित - पा०
तात्पर्यदीपिकायुक्तः
२
तत्त्वमसि । अयमात्मा ब्रह्म ।
य आत्मनि तिष्ठन्न् आत्मनोऽन्तरो यमात्मा न वेद ।
एष सर्वभूतान्तरात्मापहतपाप्मा दिव्यो देव एको नारायणः ।
उक्तार्थविषयाणि तानि वाक्यान्याह तत्त्वमसीति । षड्विधतात्पर्यलिङ्गोपेतत्वात् तत् प्रथममुक्तम् ।
अथ घटकश्रुतिमाह य आत्मनीति । देवताविशेषनिर्णयार्थमाह एष इति ।
1. छा. उ. ६-९-४.
2. सु. उ. ७.
"""
  res = sarva_merger.align_printed_edition_to_clusters(
    src,
    host_mulas,
    header_pattern=r"(?:वेदार्थसंग्रहः|तात्पर्यदीपिकायुक्तः)",
    pin_first_before="अशेषेत्यादि",
  )
  assert res["num_pages"] == 2
  assert res["mula_cursor_final"] == res["mula_stream_len"]
  by_cl = res["by_cluster"]
  assert set(by_cl.keys()) == {0, 1, 2, 3}
  assert "वरदं द्विरदाद्रिशेखरं" in " ".join(by_cl[0])
  assert "तत्त्वमसीति" in " ".join(by_cl[1])
  assert "आत्मनीति" in " ".join(by_cl[2])
  assert "एष इति" in " ".join(by_cl[3])
