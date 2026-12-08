"""Unit tests for LIS page-number extraction, running-header handling, and garbage filtering."""

from md_curation.content_processor import ocr_helper

BOOK = "ಭಗವದ್ಗೀತೆಯ ಉಪನ್ಯಾಸಗಳು"
TOPIC = "ಪೀಠಿಕೆ"
KN = ocr_helper.KANNADA_DIGIT_MAP


def kn_garbage_kwargs():
  return {
    "garbage_char_pattern": ocr_helper.SEAL_STAMP_GARBAGE_RE,
    "script_char_pattern": ocr_helper.KANNADA_SCRIPT_RE,
    "single_ornament_pattern": ocr_helper.KANNADA_ORNAMENT_RE,
  }


def test_longest_increasing_page_sequence_drops_noise():
  cands = [(2, 20), (4, 21), (6, 22), (7, 21), (9, 19)]
  assert ocr_helper.longest_increasing_page_sequence(cands) == [(2, 20), (4, 21), (6, 22)]
  assert ocr_helper.longest_increasing_page_sequence([]) == []
  assert ocr_helper.longest_increasing_page_sequence([(1, 5)]) == [(1, 5)]
  assert ocr_helper.longest_increasing_page_sequence([(1, 3), (2, 2), (3, 1)]) in (
    [(1, 3)],
    [(2, 2)],
    [(3, 1)],
  )


def test_normalize_ocr_line():
  assert ocr_helper.normalize_ocr_line("a‌b c") == "ab c"
  assert ocr_helper.normalize_ocr_line("||") == "॥"
  assert ocr_helper.normalize_ocr_line("a|b") == "a।b"
  assert ocr_helper.normalize_ocr_line("foo** bar") == "foo bar"
  assert ocr_helper.normalize_ocr_line("  a   b\tc ") == "a b c"


def test_is_running_header_line_exact_and_fuzzy():
  assert ocr_helper.is_running_header_line(BOOK, book_running_headers={BOOK})
  assert ocr_helper.is_running_header_line(TOPIC, topic_running_headers={TOPIC})
  assert not ocr_helper.is_running_header_line(
    "ಧರ್ಮದ ಮಾತುಗಳು", book_running_headers={BOOK}
  )
  assert ocr_helper.is_running_header_line(
    "॥ " + BOOK + " ॥", book_running_headers={BOOK}
  )
  long_line = BOOK + " ಕುರಿತು ಬಹಳ ವಿಸ್ತಾರವಾದ ವಿವರಣೆಯನ್ನು ಇಲ್ಲಿ ನೀಡಲಾಗಿದೆ"
  assert not ocr_helper.is_running_header_line(long_line, book_running_headers={BOOK})


def test_strip_running_header_affix():
  assert (
    ocr_helper.strip_running_header_affix("ಮಾತುಗಳು " + BOOK, book_running_headers={BOOK})
    == "ಮಾತುಗಳು"
  )
  assert (
    ocr_helper.strip_running_header_affix(BOOK + " ಭಾಗ", book_running_headers={BOOK})
    == "ಭಾಗ"
  )
  body = BOOK + " ಕುರಿತು ಬಹಳ ವಿಸ್ತಾರವಾದ ವಿವರಣೆಯನ್ನು ಇಲ್ಲಿ ನೀಡಲಾಗಿದೆ"
  assert ocr_helper.strip_running_header_affix(body, book_running_headers={BOOK}) == body


def test_split_glued_page_numbers_kannada():
  lines = [
    BOOK,
    "ಧರ್ಮ ಹೀಗೆ ಹೇಳುತ್ತದೆ.೪೨೬",
    "ಕೆಲವು ಮಾತುಗಳು ಇವೆ",
    "೪.೨೭",
    TOPIC,
    "ಶ್ಲೋಕ ೫",
    "ಮತ್ತಷ್ಟು ಮಾತುಗಳು ದೂರದಲ್ಲಿ ಇವೆ",
    "ಕಥೆ ಮುಗಿಯಿತು.೫",
  ]
  out = ocr_helper.split_glued_page_numbers(
    lines,
    book_running_headers={BOOK},
    topic_running_headers={TOPIC},
    max_page=600,
    digit_map=KN,
  )
  assert out == [
    BOOK,
    "ಧರ್ಮ ಹೀಗೆ ಹೇಳುತ್ತದೆ.",
    "೪೨೬",
    "ಕೆಲವು ಮಾತುಗಳು ಇವೆ",
    "೪೨೭",
    TOPIC,
    "ಶ್ಲೋಕ ೫",
    "ಮತ್ತಷ್ಟು ಮಾತುಗಳು ದೂರದಲ್ಲಿ ಇವೆ",
    "ಕಥೆ ಮುಗಿಯಿತು.೫",
  ]


def test_split_glued_page_numbers_ascii():
  out = ocr_helper.split_glued_page_numbers(
    ["TITLE", "Some sentence here.42"], book_running_headers={"TITLE"}, max_page=100
  )
  assert out == ["TITLE", "Some sentence here.", "42"]


def test_detect_page_number_map_ignores_verses_noise_and_catalog():
  lines = [
    BOOK,
    "೨೦",
    "ಧರ್ಮದ ಮಾತುಗಳು ಇವೆ",
    "೨೧",
    "೫",
    "೨೨",
    "೨೧",
    "೯೯",
  ]
  got = ocr_helper.detect_page_number_map(
    lines,
    1,
    8,
    book_running_headers={BOOK},
    topic_running_headers=set(),
    max_page=60,
    digit_map=KN,
    exclude_lns={8},
  )
  assert got == {2: 20, 4: 21, 6: 22}


def test_detect_page_number_map_ascii_without_digit_map():
  lines = ["Chapter One", "20", "some body text here", "21"]
  got = ocr_helper.detect_page_number_map(
    lines, 1, 4, book_running_headers={"Chapter One"}, max_page=100
  )
  assert got == {2: 20, 4: 21}


def test_is_garbage_ocr_line_kannada_pipeline():
  kw = kn_garbage_kwargs()
  assert ocr_helper.is_garbage_ocr_line("", **kw) is True
  assert ocr_helper.is_garbage_ocr_line("!!!", **kw) is True
  assert ocr_helper.is_garbage_ocr_line("ವ", **kw) is True
  assert ocr_helper.is_garbage_ocr_line("وو", **kw) is True
  assert ocr_helper.is_garbage_ocr_line("ಧರ್ಮಕ್ಷೇತ್ರೇ ಕುರುಕ್ಷೇತ್ರೇ", **kw) is False
  assert ocr_helper.is_garbage_ocr_line("(12-15)", **kw) is False
  assert ocr_helper.is_garbage_ocr_line("This is a long English sentence here", **kw) is False
  assert ocr_helper.is_garbage_ocr_line("abc", near_header=True, **kw) is True
  assert ocr_helper.is_garbage_ocr_line("abcdefghijklmnop", **kw) is False


def test_is_garbage_ocr_line_defaults():
  assert ocr_helper.is_garbage_ocr_line("") is True
  assert ocr_helper.is_garbage_ocr_line("!!!") is True
  assert ocr_helper.is_garbage_ocr_line("hello world") is False
