//! Byte-offset <-> char-offset conversion.
//!
//! The Python implementation works with `str` indices (Unicode code
//! points); Rust regex/scanner code works with byte offsets. All spans
//! crossing the Python boundary are converted with [`CharMap`].

/// Precomputed byte->char index map for one string.
pub struct CharMap {
  // byte_index_of_char[i] for i in 0..=n_chars (last = byte_len, sentinel)
  byte_index_of_char: Vec<usize>,
  byte_len: usize,
}

impl CharMap {
  pub fn new(text: &str) -> Self {
    let mut byte_index_of_char: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    byte_index_of_char.push(text.len());
    Self {
      byte_index_of_char,
      byte_len: text.len(),
    }
  }

  /// Char index corresponding to a byte index (byte index must be a char
  /// boundary; non-boundary values round down to the containing char).
  pub fn char_index(&self, byte_index: usize) -> usize {
    match self.byte_index_of_char.binary_search(&byte_index) {
      Ok(i) => i,
      Err(i) => i.saturating_sub(1),
    }
  }

  /// Byte index corresponding to a char index (clamped to the text).
  pub fn byte_index(&self, char_index: usize) -> usize {
    let idx = char_index.min(self.byte_index_of_char.len() - 1);
    self.byte_index_of_char[idx]
  }

  pub fn byte_len(&self) -> usize {
    self.byte_len
  }

  pub fn char_len(&self) -> usize {
    self.byte_index_of_char.len() - 1
  }
}

/// Char index of `byte_index` in `text`, computed by scanning (for one-off
/// conversions on short strings).
pub fn to_char_index(text: &str, byte_index: usize) -> usize {
  text[..byte_index.min(text.len())].chars().count()
}

/// Byte index of `char_index` in `text`.
pub fn to_byte_index(text: &str, char_index: usize) -> usize {
  text
    .char_indices()
    .nth(char_index)
    .map(|(i, _)| i)
    .unwrap_or(text.len())
}
