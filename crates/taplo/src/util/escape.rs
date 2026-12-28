//! TOML basic-string escape encoding, decoding, and ordered typed validation.
//!
//! A private Logos vocabulary recognizes escapes without replacing the main TOML lexer. Public
//! helpers preserve UTF-8 byte offsets and distinguish unsupported, incomplete, and invalid
//! Unicode forms.

use core::fmt;
use core::fmt::Display;
use core::fmt::Formatter;
use std::char::from_u32;

use logos::Lexer;
use logos::Logos;
use thiserror::Error;

/// Escaping based on:
///
/// \b         - backspace       (U+0008)
/// \t         - tab             (U+0009)
/// \n         - linefeed        (U+000A)
/// \f         - form feed       (U+000C)
/// \r         - carriage return (U+000D)
/// \e         - escape          (U+001B)
/// \"         - quote           (U+0022)
/// \\         - backslash       (U+005C)
/// \xXX       - unicode         (U+00XX)
/// \uXXXX     - unicode         (U+XXXX)
/// \UXXXXXXXX - unicode         (U+XXXXXXXX)
#[derive(Logos, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Escape {
  /// Backspace escape.
  #[token(r#"\b"#)]
  Backspace,

  /// Horizontal-tab escape.
  #[token(r#"\t"#)]
  Tab,

  /// Escaped physical newline and surrounding whitespace.
  #[regex(r"\\[ \t]*\r?\n(?:[ \t]|\r?\n)*")]
  Newline,

  /// Escape control character.
  #[token(r"\e")]
  Esc,

  /// Line-feed escape.
  #[token(r#"\n"#)]
  LineFeed,

  /// Form-feed escape.
  #[token(r#"\f"#)]
  FormFeed,

  /// Carriage-return escape.
  #[token(r#"\r"#)]
  CarriageReturn,

  /// Double-quote escape.
  #[token(r#"\""#)]
  Quote,

  /// Backslash escape.
  #[token(r#"\\"#)]
  Backslash,

  /// Two-digit hexadecimal escape. Match malformed separators for typed diagnostics.
  #[regex(r"\\x[0-9A-Fa-f_]{2}")]
  Hex,

  /// Four-digit Unicode escape.
  #[regex(r"\\u[0-9A-Fa-f_]{4}")]
  Unicode,

  /// Eight-digit Unicode escape.
  #[regex(r"\\U[0-9A-Fa-f_]{8}")]
  UnicodeLarge,

  /// Backslash followed by an unsupported escape character.
  // Catch-all for an unrecognized escape (`\` + any char); lower priority than the
  // specific escape tokens above so those win when both match the same two characters.
  #[regex(r#"\\."#, priority = 2)]
  Unknown,
}

/// Category of a TOML basic-string escape failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EscapeErrorKind {
  /// The escape name is not part of TOML's supported vocabulary.
  UnknownSequence,
  /// A final backslash has no escape name or continuation line.
  TrailingBackslash,
  /// Unicode digits could not be decoded.
  InvalidUnicodeDigits,
  /// A decoded Unicode integer is not a scalar value.
  InvalidUnicodeScalar,
  /// A lexer token did not contain its required Unicode prefix and payload.
  InvalidTokenBoundary,
}

impl EscapeErrorKind {
  /// Return the stable reader-facing description of this failure category.
  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::UnknownSequence => "unknown escape sequence",
      Self::TrailingBackslash => "trailing backslash",
      Self::InvalidUnicodeDigits => "invalid Unicode escape digits",
      Self::InvalidUnicodeScalar => "invalid Unicode scalar value",
      Self::InvalidTokenBoundary => "invalid Unicode escape token",
    }
  }
}

impl Display for EscapeErrorKind {
  fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
    formatter.write_str(self.as_str())
  }
}

/// Typed TOML basic-string escape failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
#[error("{kind} at byte offset {offset}")]
pub struct EscapeError {
  /// Byte offset within the decoded string body.
  offset: usize,
  /// Stable failure category.
  kind:   EscapeErrorKind,
}

impl EscapeError {
  /// Return the byte offset within the decoded string body.
  #[must_use]
  pub const fn offset(self) -> usize {
    self.offset
  }

  /// Return the stable failure category.
  #[must_use]
  pub const fn kind(self) -> EscapeErrorKind {
    self.kind
  }
}

/// Escape values in a given string.
#[must_use]
pub fn escape(source: &str) -> String {
  let mut escaped = String::with_capacity(source.len());

  for character in source.chars() {
    match character {
      '\u{0008}' => escaped.push_str(r"\b"),
      '\u{0009}' => escaped.push_str(r"\t"),
      '\u{000A}' => escaped.push_str(r"\n"),
      '\u{000C}' => escaped.push_str(r"\f"),
      '\u{000D}' => escaped.push_str(r"\r"),
      '\u{0022}' => escaped.push_str(r#"\""#),
      '\u{005C}' => escaped.push_str(r"\\"),
      '\u{0000}'..='\u{0007}' | '\u{000B}' | '\u{000E}'..='\u{001F}' | '\u{007F}' => {
        let code_point = u32::from(character);
        escaped.push_str(r"\u00");
        escaped.push(hexadecimal_digit((code_point >> 4) & 0x0F));
        escaped.push(hexadecimal_digit(code_point & 0x0F));
      }
      _ => {
        escaped.push(character);
      }
    }
  }

  escaped
}

/// Render one four-bit value as an uppercase hexadecimal digit.
fn hexadecimal_digit(nibble: u32) -> char {
  char::from_digit(nibble, 16).map_or('0', |digit| digit.to_ascii_uppercase())
}

/// Decode a recognized escape once for validation and rendering. A continuation emits no scalar.
fn decode_escape(escape: Escape, text: &str, offset: usize) -> Result<Option<char>, EscapeError> {
  Ok(Some(match escape {
    Escape::Backspace => '\u{0008}',
    Escape::Tab => '\t',
    Escape::LineFeed => '\n',
    Escape::FormFeed => '\u{000C}',
    Escape::CarriageReturn => '\r',
    Escape::Esc => '\u{001B}',
    Escape::Quote => '"',
    Escape::Backslash => '\\',
    Escape::Newline => return Ok(None),
    Escape::Hex => decode_unicode::<2>(text.strip_prefix(r"\x"), offset)?,
    Escape::Unicode => decode_unicode::<4>(text.strip_prefix(r"\u"), offset)?,
    Escape::UnicodeLarge => decode_unicode::<8>(text.strip_prefix(r"\U"), offset)?,
    Escape::Unknown => {
      return Err(EscapeError {
        offset,
        kind: EscapeErrorKind::UnknownSequence,
      });
    }
  }))
}

/// Decode every supported TOML basic-string escape sequence.
///
/// # Errors
///
/// Returns [`EscapeError`] when an explicit escape sequence is unsupported or
/// does not encode a Unicode scalar value.
pub fn unescape(source: &str) -> Result<String, EscapeError> {
  let mut new_s = String::with_capacity(source.len());
  let mut lexer: Lexer<'_, Escape> = Lexer::new(source);

  while let Some(token_result) = lexer.next() {
    // Unrecognized non-escape input is passed through verbatim.
    let Ok(escape) = token_result else {
      if lexer.slice() == "\\" {
        return Err(EscapeError {
          offset: lexer.span().start,
          kind:   EscapeErrorKind::TrailingBackslash,
        });
      }
      new_s.push_str(lexer.slice());
      continue;
    };
    if let Some(character) = decode_escape(escape, lexer.slice(), lexer.span().start)? {
      new_s.push(character);
    }
  }

  new_s.push_str(lexer.remainder());
  Ok(new_s)
}

/// Validate escapes without allocating a decoded string.
///
/// # Errors
///
/// Returns every typed invalid escape in source order.
#[allow(
  clippy::single_call_fn,
  reason = "The public validator collects every failure without allocating the decoded string or stopping at the first error."
)]
pub fn check_escape(source: &str) -> Result<(), Vec<EscapeError>> {
  let mut lexer: Lexer<'_, Escape> = Lexer::new(source);
  let mut invalid = Vec::new();

  while let Some(token_result) = lexer.next() {
    // Unrecognized non-escape input is not an escape error.
    let Ok(escape) = token_result else {
      if lexer.slice() == "\\" {
        invalid.push(EscapeError {
          offset: lexer.span().start,
          kind:   EscapeErrorKind::TrailingBackslash,
        });
      }
      continue;
    };
    if let Err(error) = decode_escape(escape, lexer.slice(), lexer.span().start) {
      invalid.push(error);
    }
  }

  if invalid.is_empty() { Ok(()) } else { Err(invalid) }
}

/// Decode the Unicode payload of one lexer-proven escape token.
fn decode_unicode<const WIDTH: usize>(payload: Option<&str>, offset: usize) -> Result<char, EscapeError> {
  let digits = payload.filter(|spelling| spelling.len() == WIDTH).ok_or(EscapeError {
    offset,
    kind: EscapeErrorKind::InvalidTokenBoundary,
  })?;
  let code_point = u32::from_str_radix(digits, 16).map_err(|_parse_error| EscapeError {
    offset,
    kind: EscapeErrorKind::InvalidUnicodeDigits,
  })?;
  from_u32(code_point).ok_or(EscapeError {
    offset,
    kind: EscapeErrorKind::InvalidUnicodeScalar,
  })
}

#[cfg(test)]
/// Escape round-trip, continuation, offset, and failure-ordering contracts.
mod tests {
  use core::fmt::Debug;

  use logos::Logos as _;
  use strict_test_support::ComparisonFailure;
  use strict_test_support::PredicateFailure;
  use strict_test_support::ensure_eq;
  use strict_test_support::ensure_that;

  use super::Escape;
  use super::EscapeError;
  use super::EscapeErrorKind;
  use super::check_escape;
  use super::decode_escape;
  use super::escape;
  use super::unescape;

  /// A native string-decoding outcome.
  type Decoded = Result<String, EscapeError>;
  /// Exact decoding comparisons, including every result in a scenario.
  type DecodeComparison<const N: usize> = ComparisonFailure<[Decoded; N], [Decoded; N]>;

  /// Round-trip every supported control escape and preserve ordinary source text.
  #[test]
  fn escapes_and_decodes_supported_characters() -> Result<(), PredicateFailure<(String, Decoded)>> {
    let original = "\u{0000}\u{0007}\u{0008}\t\n\u{000b}\u{000c}\r\u{001f}\"\\plain\u{007f}";
    let encoded = escape(original);
    let decoded = unescape(&encoded);
    ensure_that(
      (encoded, decoded),
      "escaping must preserve the exact value and encode every forbidden control",
      |observed| {
        observed.0 == r#"\u0000\u0007\b\t\n\u000B\f\r\u001F\"\\plain\u007F"# && observed.1.as_ref().is_ok_and(|value| value == original)
      },
    )
    .map(drop)
  }

  /// Decode Unicode escapes together with a whitespace-trimming CRLF continuation.
  #[test]
  fn decodes_unicode_and_line_continuations() -> Result<(), DecodeComparison<1>> {
    ensure_eq(
      [unescape("caf\\u00E9\\\r\n  au\\U00000020lait")],
      [Ok(String::from("caf\u{e9}au lait"))],
      "Unicode escapes and CRLF continuation must retain Unicode scalar values",
    )
    .map(drop)
  }

  /// Elide physical LF and CRLF continuations without consuming ordinary whitespace.
  #[test]
  fn line_continuations_elide_following_indentation_only() -> Result<(), impl Debug> {
    ensure_eq(
      [
        unescape("left\\\n \t right"),
        unescape("left\\\r\n\t  right"),
        unescape("left\\  \t\r\n  \n\t\r\n right"),
        unescape("left  right"),
        unescape(r"left\n  right"),
      ],
      [
        Ok(String::from("leftright")),
        Ok(String::from("leftright")),
        Ok(String::from("leftright")),
        Ok(String::from("left  right")),
        Ok(String::from("left\n  right")),
      ],
      "physical continuations must elide indentation while ordinary spaces and escaped newlines remain",
    )
    .map(drop)
    .map_err(Box::new)
  }

  /// Hex escapes encode independent Unicode scalars, even when their values exceed ASCII.
  #[test]
  fn decode_short_escapes_and_reject_incomplete_digits() -> Result<(), impl Debug> {
    let encoded = r"\e\x00\x7F\x80\xC3\xA9\xff";
    let malformed = [(r"\x", 0), (r"\xA", 0), (r"\xAB\xGG", 4), (r"\ ", 0)];
    ensure_eq(
      (
        unescape(encoded),
        check_escape(encoded),
        malformed.map(|(text, _)| (unescape(text), check_escape(text))),
      ),
      (
        Ok(String::from("\u{1B}\0\u{7f}\u{80}\u{c3}\u{a9}\u{ff}")),
        Ok(()),
        malformed.map(|(_, offset)| {
          let error = EscapeError {
            offset,
            kind: EscapeErrorKind::UnknownSequence,
          };
          (Err(error), Err(vec![error]))
        }),
      ),
      "decoding and validation agree on each strict escape and retain the first invalid offset",
    )
    .map(drop)
    .map_err(Box::new)
  }

  /// Locate an unsupported escape by its UTF-8 byte offset.
  #[test]
  fn reports_unknown_escape_at_byte_offset() -> Result<(), DecodeComparison<1>> {
    ensure_eq(
      [unescape("\u{e9}\\q")],
      [Err(EscapeError {
        offset: 2,
        kind:   EscapeErrorKind::UnknownSequence,
      })],
      "unknown escapes must retain their UTF-8 byte offset and native category",
    )
    .map(drop)
  }

  /// Classify and locate a terminal backslash consistently in decoding and validation.
  #[test]
  fn reports_a_trailing_backslash_in_decode_and_validation() -> Result<(), impl Debug> {
    ensure_that(
      (unescape("value\\"), check_escape("value\\")),
      "decoding and validation must reject the same final backslash exactly once",
      |observed| {
        let expected = EscapeError {
          offset: 5,
          kind:   EscapeErrorKind::TrailingBackslash,
        };
        observed.0 == Err(expected) && observed.1 == Err(vec![expected])
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  /// Equal scalars retain their lexical forms until the decoder consumes them.
  #[test]
  fn numeric_escape_widths_are_distinct() -> Result<(), impl Debug> {
    let source = r"\x41\u0041\U00000041";
    let tokens = Escape::lexer(source).spanned().collect::<Vec<_>>();
    ensure_eq(
      (tokens, unescape(source), decode_escape(Escape::Hex, r"\u0041", 7)),
      (
        vec![
          (Ok(Escape::Hex), 0..4),
          (Ok(Escape::Unicode), 4..10),
          (Ok(Escape::UnicodeLarge), 10..20),
        ],
        Ok(String::from("AAA")),
        Err(EscapeError {
          offset: 7,
          kind:   EscapeErrorKind::InvalidTokenBoundary,
        }),
      ),
      "the lexer selects the numeric form and the decoder rejects a mismatched prefix",
    )
    .map(drop)
    .map_err(Box::new)
  }

  /// Keep malformed digits, non-scalar Unicode, and token-boundary failures distinct.
  #[test]
  fn distinguishes_invalid_unicode_failures() -> Result<(), impl Debug> {
    ensure_that(
      (
        [unescape("\\u____"), unescape("\\uD800")],
        decode_escape(Escape::Unicode, "00E9", 7),
      ),
      "Unicode failures must distinguish invalid digits, scalars, and supplied token boundaries",
      |observed| {
        observed.0
          == [
            Err(EscapeError {
              offset: 0,
              kind:   EscapeErrorKind::InvalidUnicodeDigits,
            }),
            Err(EscapeError {
              offset: 0,
              kind:   EscapeErrorKind::InvalidUnicodeScalar,
            }),
          ]
          && observed.1
            == Err(EscapeError {
              offset: 7,
              kind:   EscapeErrorKind::InvalidTokenBoundary,
            })
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  /// Return every escape failure in source order with its original byte coordinate.
  #[test]
  fn collects_escape_failures_in_source_order() -> Result<(), impl Debug> {
    ensure_eq(
      check_escape("\\q ok \\u____ \\z"),
      Err(vec![
        EscapeError {
          offset: 0,
          kind:   EscapeErrorKind::UnknownSequence,
        },
        EscapeError {
          offset: 6,
          kind:   EscapeErrorKind::InvalidUnicodeDigits,
        },
        EscapeError {
          offset: 13,
          kind:   EscapeErrorKind::UnknownSequence,
        },
      ]),
      "all escape failures must remain ordered and precisely located",
    )
    .map(drop)
    .map_err(Box::new)
  }
}
