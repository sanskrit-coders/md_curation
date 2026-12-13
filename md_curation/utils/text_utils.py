"""Thin Python shell over the Rust core (`md_curation._core`)."""

from md_curation import _core

fix_lazy_anusvaara = _core.fix_lazy_anusvaara
remove_parenthized_text = _core.remove_parenthized_text
normalized_edit_distance = _core.normalized_edit_distance
edit_distance_match = _core.edit_distance_match
detect_vishvaasa_mods = _core.detect_vishvaasa_mods
fix_svara_duplicates = _core.fix_svara_duplicates
svara_post_yogavaaha = _core.svara_post_yogavaaha


def title_from_text(text, num_words=2, target_title_length=24, depunctuate=True, title_id=None, script="devanagari"):
  if script is None:
    script = _core.detect_script(text)
  return _core.title_from_text(text, num_words=num_words, target_title_length=target_title_length,
                               depunctuate=depunctuate, title_id=title_id, script=script)


def get_word_count(md_file, wc=None):
  (metadata, content) = md_file.read()
  if wc is None:
    return _core.word_count(content)
  return wc.process_text(content)


class _DevanagariSchemeShim:
  """Compatibility shim for `sanscript.SCHEMES[DEVANAGARI]` objects."""

  PATTERN_BASE_BLOCK = r"\u0900-ॿ"
  PATTERN_DANDAS = "।॥"
  PATTERN_DIGITS = "०-९"
  PATTERN_YOGAVAHA = "\u0900-\u0903\uA8F2-\uA8F7ᳩ-ᳶ"

  def remove_svaras(self, in_string):
    return _core.brahmic_remove_svaras(in_string)

  def remove_punctuation(self, in_string):
    return _core.brahmic_remove_punctuation(in_string)

  def remove_numerals(self, in_string):
    return _core.brahmic_remove_numerals(in_string)

  def dot_for_numeric_ids(self, in_string):
    return _core.brahmic_dot_for_numeric_ids(in_string)

  def fix_lazy_anusvaara(self, data_in, omit_sam=False, omit_yrl=False, ignore_padaanta=True):
    return _core.brahmic_fix_lazy_anusvaara(data_in, omit_sam=omit_sam, omit_yrl=omit_yrl,
                                            ignore_padaanta=ignore_padaanta)

  def replace_terminal_anusvaara(self, data_in):
    return _core.brahmic_replace_terminal_anusvaara(data_in)

  def get_numerals(self):
    return list(_core.numerals_for_script("devanagari"))

  def apply_roman_numerals(self, in_string):
    out_string = in_string
    for numeral, native_numeral in enumerate(self.get_numerals()):
      out_string = out_string.replace(str(native_numeral), str(numeral))
    return out_string


devanaaagari_scheme = _DevanagariSchemeShim()
