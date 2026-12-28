//! Syntax kinds, Rowan language integration, and the private Logos lexer.

use core::fmt;
use core::fmt::Debug;
use core::fmt::Formatter;
use core::ops::Range;

use logos::BumpError;
use logos::Logos;

/// A lossless Rowan syntax kind.
///
/// Known TOML token and node kinds are exposed as documented associated
/// constants. Unknown raw values remain representable so Rowan conversion is
/// total and never relies on assertions, casts, transmutes, or unsafe code.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SyntaxKind(
  /// Exact raw Rowan kind value, including values unknown to this Taplo version.
  u16,
);

/// Define stable associated constants and matching importable constants from one raw-kind table.
macro_rules! define_syntax_kinds {
  ($(($name:ident, $raw:literal, $documentation:literal)),+ $(,)?) => {
    impl SyntaxKind {
      $(
        #[doc = $documentation]
        pub const $name: Self = Self($raw);
      )+

      /// Return the stable name of a known kind.
      const fn name(self) -> Option<&'static str> {
        match self {
          $(
            Self::$name => Some(stringify!($name)),
          )+
          _ => None,
        }
      }
    }

    /// Named syntax-kind constants for imports and pattern matching.
    pub mod kind {
      use super::SyntaxKind;

      $(
        #[doc = $documentation]
        pub const $name: SyntaxKind = SyntaxKind::$name;
      )+
    }
  };
}

define_syntax_kinds!(
  (WHITESPACE, 0, "Spaces or horizontal tabs."),
  (NEWLINE, 1, "One or more LF or CRLF line endings."),
  (COMMENT, 2, "A comment extending to the end of its source line."),
  (IDENT, 3, "A bare or normalized TOML key identifier."),
  (IDENT_WITH_GLOB, 4, "A key identifier containing glob syntax used by query parsing."),
  (PERIOD, 5, "A period separating dotted-key components."),
  (COMMA, 6, "A comma separating array values or inline-table entries."),
  (EQ, 7, "An equals sign separating a key and value."),
  (STRING, 8, "A basic string."),
  (MULTI_LINE_STRING, 9, "A multiline basic string."),
  (STRING_LITERAL, 10, "A literal string."),
  (MULTI_LINE_STRING_LITERAL, 11, "A multiline literal string."),
  (INTEGER, 12, "A decimal integer."),
  (INTEGER_HEX, 13, "A hexadecimal integer."),
  (INTEGER_OCT, 14, "An octal integer."),
  (INTEGER_BIN, 15, "A binary integer."),
  (FLOAT, 16, "A floating-point value."),
  (BOOL, 17, "A Boolean value."),
  (DATE_TIME_OFFSET, 18, "An offset date-time value."),
  (DATE_TIME_LOCAL, 19, "A local date-time value."),
  (DATE, 20, "A local date value."),
  (TIME, 21, "A local time value."),
  (BRACKET_START, 22, "An opening square bracket."),
  (BRACKET_END, 23, "A closing square bracket."),
  (BRACE_START, 24, "An opening brace."),
  (BRACE_END, 25, "A closing brace."),
  (ERROR, 26, "Unrecognized or syntactically invalid source text."),
  (KEY, 27, "A composite dotted key node."),
  (VALUE, 28, "A composite value node."),
  (TABLE_HEADER, 29, "A regular table header node."),
  (TABLE_ARRAY_HEADER, 30, "An array-of-tables header node."),
  (ENTRY, 31, "A key-value entry node."),
  (ARRAY, 32, "An array node."),
  (INLINE_TABLE, 33, "An inline-table node."),
  (ROOT, 34, "The document root node."),
);

impl SyntaxKind {
  /// Construct a syntax kind from any raw Rowan value.
  #[allow(
    clippy::single_call_fn,
    reason = "the public constructor is the lossless raw-kind boundary used by Rowan's Language conversion"
  )]
  #[must_use]
  pub const fn from_raw(raw: u16) -> Self {
    Self(raw)
  }

  /// Return this kind's exact raw Rowan value.
  #[allow(
    clippy::single_call_fn,
    reason = "the public raw-kind extractor completes the lossless Rowan interoperability contract for external consumers"
  )]
  #[must_use]
  pub const fn raw(self) -> u16 {
    self.0
  }
}

impl Debug for SyntaxKind {
  fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
    match self.name() {
      Some(name) => formatter.write_str(name),
      None => formatter.debug_tuple("SyntaxKind").field(&self.raw()).finish(),
    }
  }
}

impl From<SyntaxKind> for rowan::SyntaxKind {
  fn from(kind: SyntaxKind) -> Self {
    Self(kind.raw())
  }
}

/// Taplo's Rowan language marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Lang;

impl rowan::Language for Lang {
  type Kind = SyntaxKind;

  fn kind_from_raw(raw: rowan::SyntaxKind) -> Self::Kind {
    SyntaxKind::from_raw(raw.0)
  }

  fn kind_to_raw(kind: Self::Kind) -> rowan::SyntaxKind {
    kind.into()
  }
}

/// A typed Rowan syntax node.
pub type SyntaxNode = rowan::SyntaxNode<Lang>;
/// A typed Rowan syntax token.
pub type SyntaxToken = rowan::SyntaxToken<Lang>;
/// A typed Rowan syntax node or token.
pub type SyntaxElement = rowan::NodeOrToken<SyntaxNode, SyntaxToken>;

/// Why the private lexer produced no token at the current position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum LexFailure {
  /// No token pattern matched the source, or a string had no terminator.
  #[default]
  Unrecognized,
  /// Logos refused to extend a string token through its scanned terminator.
  Bump(BumpError),
}

/// Private Logos token vocabulary, intentionally separate from [`SyntaxKind`].
#[derive(Logos, Debug, Clone, Copy, PartialEq, Eq)]
#[logos(error = LexFailure)]
#[logos(subpattern leap_year = "(?:[0-9]{2}(?:0[48]|[2468][048]|[13579][26])|(?:[02468][048]|[13579][26])00)")]
#[logos(subpattern calendar = r"(?:[0-9]{4}-(?:(?:0[1-9]|1[0-2])-(?:0[1-9]|1\d|2[0-8])|(?:0[13-9]|1[0-2])-(?:29|30)|(?:0[13578]|1[02])-31)|(?&leap_year)-02-29)")]
#[logos(subpattern clock = r"(?:[01][0-9]|2[0-3]):[0-5][0-9](?::[0-5][0-9](?:[.,][0-9]+)?)?")]
#[logos(subpattern local = "(?&calendar)(?:T|t| )(?&clock)")]
enum LexToken {
  /// Spaces or horizontal tabs.
  #[regex(r"([ \t])+")]
  Whitespace,
  /// One or more line endings.
  #[regex(r"(\n|\r\n)+")]
  Newline,
  /// A comment through the end of its source line.
  #[regex(r"#[^\n\r]*", allow_greedy = true)]
  Comment,
  /// A bare identifier.
  #[regex(r"[A-Za-z0-9_-]+", priority = 2)]
  Ident,
  /// A query-only identifier containing glob syntax.
  #[regex(r"[*?A-Za-z0-9_-]+", priority = 1)]
  IdentWithGlob,
  /// A period.
  #[token(".")]
  Period,
  /// A comma.
  #[token(",")]
  Comma,
  /// An equals sign.
  #[token("=")]
  Eq,
  /// A basic string.
  #[regex(r#"""#, lex_string)]
  String,
  /// A multiline basic string.
  #[regex(r#"""""#, lex_multi_line_string)]
  MultiLineString,
  /// A literal string.
  #[regex(r#"'"#, lex_string_literal)]
  StringLiteral,
  /// A multiline literal string.
  #[regex(r#"'''"#, lex_multi_line_string_literal)]
  MultiLineStringLiteral,
  /// A decimal integer.
  #[regex(r"[+-]?[0-9_]+", priority = 4)]
  Integer,
  /// A hexadecimal integer.
  #[regex(r"0x[0-9A-Fa-f_]+")]
  IntegerHex,
  /// An octal integer.
  #[regex(r"0o[0-7_]+")]
  IntegerOct,
  /// A binary integer.
  #[regex(r"0b(0|1|_)+")]
  IntegerBin,
  /// A floating-point number.
  #[regex(r"[-+]?([0-9_]+(\.[0-9_]+)?([eE][+-]?[0-9_]+)?|nan|inf)", priority = 3)]
  Float,
  /// A Boolean.
  #[regex(r"true|false")]
  Bool,
  /// An offset date-time.
  #[regex(r"(?&local)(?:[Zz]|[+-](?:[01][0-9]|2[0-3]):[0-5][0-9])")]
  DateTimeOffset,
  /// A local date-time.
  #[regex("(?&local)")]
  DateTimeLocal,
  /// A local date.
  #[regex("(?&calendar)")]
  Date,
  /// A local time.
  #[regex("(?&clock)")]
  Time,
  /// An opening square bracket.
  #[token("[")]
  BracketStart,
  /// A closing square bracket.
  #[token("]")]
  BracketEnd,
  /// An opening brace.
  #[token("{")]
  BraceStart,
  /// A closing brace.
  #[token("}")]
  BraceEnd,
}

impl LexToken {
  /// Map every private lexer token to its public lossless syntax kind.
  const fn syntax_kind(self) -> SyntaxKind {
    match self {
      Self::Whitespace => SyntaxKind::WHITESPACE,
      Self::Newline => SyntaxKind::NEWLINE,
      Self::Comment => SyntaxKind::COMMENT,
      Self::Ident => SyntaxKind::IDENT,
      Self::IdentWithGlob => SyntaxKind::IDENT_WITH_GLOB,
      Self::Period => SyntaxKind::PERIOD,
      Self::Comma => SyntaxKind::COMMA,
      Self::Eq => SyntaxKind::EQ,
      Self::String => SyntaxKind::STRING,
      Self::MultiLineString => SyntaxKind::MULTI_LINE_STRING,
      Self::StringLiteral => SyntaxKind::STRING_LITERAL,
      Self::MultiLineStringLiteral => SyntaxKind::MULTI_LINE_STRING_LITERAL,
      Self::Integer => SyntaxKind::INTEGER,
      Self::IntegerHex => SyntaxKind::INTEGER_HEX,
      Self::IntegerOct => SyntaxKind::INTEGER_OCT,
      Self::IntegerBin => SyntaxKind::INTEGER_BIN,
      Self::Float => SyntaxKind::FLOAT,
      Self::Bool => SyntaxKind::BOOL,
      Self::DateTimeOffset => SyntaxKind::DATE_TIME_OFFSET,
      Self::DateTimeLocal => SyntaxKind::DATE_TIME_LOCAL,
      Self::Date => SyntaxKind::DATE,
      Self::Time => SyntaxKind::TIME,
      Self::BracketStart => SyntaxKind::BRACKET_START,
      Self::BracketEnd => SyntaxKind::BRACKET_END,
      Self::BraceStart => SyntaxKind::BRACE_START,
      Self::BraceEnd => SyntaxKind::BRACE_END,
    }
  }
}

/// Crate-private wrapper that keeps [`LexToken`] out of public APIs.
pub(crate) struct SyntaxLexer<'source> {
  /// Logos lexer over the private token vocabulary.
  inner: logos::Lexer<'source, LexToken>,
}

impl<'source> SyntaxLexer<'source> {
  /// Create a lexer for one source string.
  #[allow(
    clippy::single_call_fn,
    reason = "the constructor keeps the private Logos vocabulary behind the parser-facing lexer wrapper"
  )]
  pub(crate) fn new(source: &'source str) -> Self {
    Self {
      inner: LexToken::lexer(source),
    }
  }

  /// Advance to the next token, mapping it explicitly into [`SyntaxKind`].
  ///
  /// Source that matches no token is the recoverable `ERROR` kind. A token extension that Logos
  /// refused is a lexer failure and is returned as the error.
  pub(crate) fn next(&mut self) -> Option<Result<SyntaxKind, BumpError>> {
    self.inner.next().map(|result| match result {
      Ok(token) => Ok(token.syntax_kind()),
      Err(LexFailure::Unrecognized) => Ok(SyntaxKind::ERROR),
      Err(LexFailure::Bump(source)) => Err(source),
    })
  }

  /// Borrow the current token's source text.
  pub(crate) fn slice(&self) -> &'source str {
    self.inner.slice()
  }

  /// Return the current token's byte range.
  pub(crate) const fn span(&self) -> Range<usize> {
    self.inner.span()
  }

  /// Borrow unlexed source after the current token.
  pub(crate) fn remainder(&self) -> &'source str {
    self.inner.remainder()
  }
}

/// Advance `total_len` by one UTF-8 character length without overflow.
const fn advance_len(total_len: &mut usize, character: char) -> bool {
  let Some(next) = total_len.checked_add(character.len_utf8()) else {
    return false;
  };
  *total_len = next;
  true
}

/// Advance `quote_count` by one without overflow.
const fn advance_quote_count(quote_count: &mut usize) -> bool {
  let Some(next) = quote_count.checked_add(1) else {
    return false;
  };
  *quote_count = next;
  true
}

/// Scan a basic string through its unescaped terminator.
#[allow(
  clippy::single_call_fn,
  reason = "the named Logos callback owns byte-checked escape parity and basic-string termination"
)]
fn lex_string(lexer: &mut logos::Lexer<'_, LexToken>) -> Result<(), LexFailure> {
  let mut escaped = false;
  let mut total_len = 0;

  for character in lexer.remainder().chars() {
    if !advance_len(&mut total_len, character) {
      return Err(LexFailure::Unrecognized);
    }

    if character == '\\' {
      escaped = !escaped;
      continue;
    }

    if character == '"' && !escaped {
      return lexer.bump(total_len).map_err(LexFailure::Bump);
    }

    escaped = false;
  }

  Err(LexFailure::Unrecognized)
}

/// Scan a multiline basic string through its complete quote run.
#[allow(
  clippy::single_call_fn,
  reason = "the named Logos callback owns multiline basic-string escape parity and legal closing quote runs"
)]
fn lex_multi_line_string(lexer: &mut logos::Lexer<'_, LexToken>) -> Result<(), LexFailure> {
  let mut total_len = 0;
  let mut quote_count = 0;
  let mut escaped = false;
  let mut quotes_found = false;

  for character in lexer.remainder().chars() {
    if quotes_found && character != '"' {
      if quote_count >= 6 {
        return Err(LexFailure::Unrecognized);
      }
      return lexer.bump(total_len).map_err(LexFailure::Bump);
    }
    if quotes_found {
      if !advance_quote_count(&mut quote_count) || !advance_len(&mut total_len, character) {
        return Err(LexFailure::Unrecognized);
      }
      continue;
    }

    if !advance_len(&mut total_len, character) {
      return Err(LexFailure::Unrecognized);
    }

    if character == '\\' {
      quote_count = 0;
      escaped = !escaped;
      continue;
    }

    if character == '"' && !escaped {
      if !advance_quote_count(&mut quote_count) {
        return Err(LexFailure::Unrecognized);
      }
    } else {
      quote_count = 0;
    }

    if quote_count == 3 {
      quotes_found = true;
    }

    escaped = false;
  }

  if !quotes_found || quote_count >= 6 {
    return Err(LexFailure::Unrecognized);
  }

  lexer.bump(total_len).map_err(LexFailure::Bump)
}

/// Scan a literal string through its closing quote.
#[allow(
  clippy::single_call_fn,
  reason = "the named Logos callback owns UTF-8-safe literal-string termination without escape semantics"
)]
fn lex_string_literal(lexer: &mut logos::Lexer<'_, LexToken>) -> Result<(), LexFailure> {
  let mut total_len = 0;

  for character in lexer.remainder().chars() {
    if !advance_len(&mut total_len, character) {
      return Err(LexFailure::Unrecognized);
    }

    if character == '\'' {
      return lexer.bump(total_len).map_err(LexFailure::Bump);
    }
  }

  Err(LexFailure::Unrecognized)
}

/// Scan a multiline literal string through its complete quote run.
#[allow(
  clippy::single_call_fn,
  reason = "the named Logos callback owns multiline literal-string content quotes and terminator bounds"
)]
fn lex_multi_line_string_literal(lexer: &mut logos::Lexer<'_, LexToken>) -> Result<(), LexFailure> {
  let mut total_len = 0;
  let mut quote_count = 0;
  let mut quotes_found = false;

  for character in lexer.remainder().chars() {
    if quotes_found {
      if character != '\'' {
        return lexer.bump(total_len).map_err(LexFailure::Bump);
      }
      if quote_count > 4 || !advance_quote_count(&mut quote_count) || !advance_len(&mut total_len, character) {
        return Err(LexFailure::Unrecognized);
      }
      continue;
    }

    if !advance_len(&mut total_len, character) {
      return Err(LexFailure::Unrecognized);
    }

    if character == '\'' {
      if !advance_quote_count(&mut quote_count) {
        return Err(LexFailure::Unrecognized);
      }
    } else {
      quote_count = 0;
    }

    if quote_count == 3 {
      quotes_found = true;
    }
  }

  if !quotes_found {
    return Err(LexFailure::Unrecognized);
  }

  lexer.bump(total_len).map_err(LexFailure::Bump)
}

#[cfg(test)]
/// Raw-kind stability and private lexer behavior contracts.
mod tests {
  use core::fmt::Debug;
  use core::iter::from_fn;

  use logos::BumpError;
  use strict_test_support::ComparisonFailure;
  use strict_test_support::ensure_eq;
  use strict_test_support::ensure_that;

  use super::SyntaxKind;
  use super::SyntaxLexer;

  /// Every kind the private lexer produced, or the failure that stopped it.
  type LexedKinds = Result<Vec<SyntaxKind>, BumpError>;

  /// Collect the public kinds produced by the private lexer.
  fn kinds(source: &str) -> LexedKinds {
    let mut lexer = SyntaxLexer::new(source);
    from_fn(|| lexer.next()).collect()
  }

  /// Report whether lexing finished and produced at least one error token.
  fn has_error_token(lexed: &LexedKinds) -> bool {
    lexed.as_ref().is_ok_and(|tokens| tokens.contains(&SyntaxKind::ERROR))
  }

  /// Native lexed outcome paired with its exact expected outcome.
  type SingleKindObservation = (LexedKinds, LexedKinds);

  /// Native operands retained when one-token lexing differs.
  type SingleKindFailure = ComparisonFailure<LexedKinds, LexedKinds>;

  /// Require one isolated source fragment to produce exactly one kind.
  fn ensure_single_kind(source: &str, expected: SyntaxKind, message: &'static str) -> Result<SingleKindObservation, SingleKindFailure> {
    ensure_eq(kinds(source), Ok(vec![expected]), message)
  }

  /// Preserve every known raw assignment and round-trip unknown Rowan kinds without loss.
  #[test]
  fn raw_kind_conversion_is_total_and_stable() -> Result<(), impl Debug> {
    let known = [
      SyntaxKind::WHITESPACE,
      SyntaxKind::NEWLINE,
      SyntaxKind::COMMENT,
      SyntaxKind::IDENT,
      SyntaxKind::IDENT_WITH_GLOB,
      SyntaxKind::PERIOD,
      SyntaxKind::COMMA,
      SyntaxKind::EQ,
      SyntaxKind::STRING,
      SyntaxKind::MULTI_LINE_STRING,
      SyntaxKind::STRING_LITERAL,
      SyntaxKind::MULTI_LINE_STRING_LITERAL,
      SyntaxKind::INTEGER,
      SyntaxKind::INTEGER_HEX,
      SyntaxKind::INTEGER_OCT,
      SyntaxKind::INTEGER_BIN,
      SyntaxKind::FLOAT,
      SyntaxKind::BOOL,
      SyntaxKind::DATE_TIME_OFFSET,
      SyntaxKind::DATE_TIME_LOCAL,
      SyntaxKind::DATE,
      SyntaxKind::TIME,
      SyntaxKind::BRACKET_START,
      SyntaxKind::BRACKET_END,
      SyntaxKind::BRACE_START,
      SyntaxKind::BRACE_END,
      SyntaxKind::ERROR,
      SyntaxKind::KEY,
      SyntaxKind::VALUE,
      SyntaxKind::TABLE_HEADER,
      SyntaxKind::TABLE_ARRAY_HEADER,
      SyntaxKind::ENTRY,
      SyntaxKind::ARRAY,
      SyntaxKind::INLINE_TABLE,
      SyntaxKind::ROOT,
    ];
    let unknown = SyntaxKind::from_raw(u16::MAX);
    let rendered = format!("{unknown:?}");
    ensure_that(
      (known, unknown, rendered),
      "known kinds must retain assignments and unknown kinds must round-trip visibly",
      |observed| {
        observed.0.map(SyntaxKind::raw)
          == [
            0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33,
            34,
          ]
          && observed.1.raw() == u16::MAX
          && observed.2.contains("65535")
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  /// Map every lexical token class explicitly into its public syntax kind.
  #[test]
  fn private_lexer_maps_every_token_class() -> Result<(), impl Debug> {
    let isolated = [
      ensure_single_kind(" \t", SyntaxKind::WHITESPACE, "horizontal whitespace must remain one token"),
      ensure_single_kind("\r\n\n", SyntaxKind::NEWLINE, "CRLF and LF runs must remain newline tokens"),
      ensure_single_kind("# comment", SyntaxKind::COMMENT, "comments must extend through line content"),
      ensure_single_kind("bare-key", SyntaxKind::IDENT, "bare keys must remain identifiers"),
      ensure_single_kind(
        "*?key",
        SyntaxKind::IDENT_WITH_GLOB,
        "glob key segments must retain their query kind",
      ),
      ensure_single_kind(".", SyntaxKind::PERIOD, "period punctuation must retain its kind"),
      ensure_single_kind(",", SyntaxKind::COMMA, "comma punctuation must retain its kind"),
      ensure_single_kind("=", SyntaxKind::EQ, "equals punctuation must retain its kind"),
      ensure_single_kind("\"value\"", SyntaxKind::STRING, "basic strings must retain their kind"),
      ensure_single_kind(
        "\"\"\"value\"\"\"",
        SyntaxKind::MULTI_LINE_STRING,
        "multiline basic strings must retain their kind",
      ),
      ensure_single_kind("'value'", SyntaxKind::STRING_LITERAL, "literal strings must retain their kind"),
      ensure_single_kind(
        "'''value'''",
        SyntaxKind::MULTI_LINE_STRING_LITERAL,
        "multiline literal strings must retain their kind",
      ),
      ensure_single_kind("+12_345", SyntaxKind::INTEGER, "decimal integers must retain their kind"),
      ensure_single_kind("0xCA_FE", SyntaxKind::INTEGER_HEX, "hexadecimal integers must retain their kind"),
      ensure_single_kind("0o7_55", SyntaxKind::INTEGER_OCT, "octal integers must retain their kind"),
      ensure_single_kind("0b10_01", SyntaxKind::INTEGER_BIN, "binary integers must retain their kind"),
      ensure_single_kind("-1.25e+3", SyntaxKind::FLOAT, "finite floats must retain their kind"),
      ensure_single_kind("inf", SyntaxKind::FLOAT, "special floats must retain their kind"),
      ensure_single_kind("false", SyntaxKind::BOOL, "Booleans must retain their kind"),
      ensure_single_kind(
        "1979-05-27T07:32:00Z",
        SyntaxKind::DATE_TIME_OFFSET,
        "offset date-times must retain their kind",
      ),
      ensure_single_kind(
        "1979-05-27 07:32:00",
        SyntaxKind::DATE_TIME_LOCAL,
        "local date-times must retain their kind",
      ),
      ensure_single_kind("1979-05-27", SyntaxKind::DATE, "local dates must retain their kind"),
      ensure_single_kind("07:32:00.5", SyntaxKind::TIME, "local times must retain their kind"),
      ensure_single_kind("[", SyntaxKind::BRACKET_START, "opening brackets must retain their kind"),
      ensure_single_kind("]", SyntaxKind::BRACKET_END, "closing brackets must retain their kind"),
      ensure_single_kind("{", SyntaxKind::BRACE_START, "opening braces must retain their kind"),
      ensure_single_kind("}", SyntaxKind::BRACE_END, "closing braces must retain their kind"),
    ];
    let mixed = kinds("key = [true, \"\u{503c}\"] # comment\r\n");
    ensure_that(
      (isolated, mixed),
      "isolated classes and mixed Unicode token boundaries must retain their public kinds",
      |observed| {
        observed.0.iter().all(Result::is_ok)
          && observed.1.as_deref()
            == Ok(
              [
                SyntaxKind::IDENT,
                SyntaxKind::WHITESPACE,
                SyntaxKind::EQ,
                SyntaxKind::WHITESPACE,
                SyntaxKind::BRACKET_START,
                SyntaxKind::BOOL,
                SyntaxKind::COMMA,
                SyntaxKind::WHITESPACE,
                SyntaxKind::STRING,
                SyntaxKind::BRACKET_END,
                SyntaxKind::WHITESPACE,
                SyntaxKind::COMMENT,
                SyntaxKind::NEWLINE,
              ]
              .as_slice(),
            )
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  /// Calendar classification respects all four digits, including leap-year centuries.
  #[test]
  fn early_years_require_four_digits_and_a_valid_leap_day() -> Result<(), impl Debug> {
    let cases = [
      ("0001-01-01T00:00:00Z", SyntaxKind::DATE_TIME_OFFSET),
      ("1979-05-27T07:32Z", SyntaxKind::DATE_TIME_OFFSET),
      ("1979-05-27 07:32-07:00", SyntaxKind::DATE_TIME_OFFSET),
      ("1979-05-27t07:32", SyntaxKind::DATE_TIME_LOCAL),
      ("07:32", SyntaxKind::TIME),
      ("0042-12-31 23:59:59", SyntaxKind::DATE_TIME_LOCAL),
      ("0004-02-29", SyntaxKind::DATE),
      ("0400-02-29", SyntaxKind::DATE),
      ("0800-02-29T00:00:00Z", SyntaxKind::DATE_TIME_OFFSET),
      ("2000-02-29", SyntaxKind::DATE),
      ("0001-02-29", SyntaxKind::IDENT),
      ("0100-02-29", SyntaxKind::IDENT),
      ("1900-02-29", SyntaxKind::IDENT),
      ("001-01-01", SyntaxKind::IDENT),
    ];
    ensure_that(
      cases.map(|(text, expected)| (text, kinds(text), expected)),
      "a zero-padded year may start a date, but invalid dates keep their bare-key interpretation",
      |cases_with_kinds| cases_with_kinds.iter().all(|case| case.1.as_deref() == Ok([case.2].as_slice())),
    )
    .map(drop)
    .map_err(Box::new)
  }

  /// Distinguish escaped quotes from valid multiline basic-string terminators.
  #[test]
  fn multiline_basic_strings_respect_escape_parity() -> Result<(), impl Debug> {
    ensure_that(
      [
        kinds("\"\"\"value\\\\\"\"\""),
        kinds("\"\"\"value\\\"\"\""),
        kinds("\"\"\"prefix\"\"\\\\\"suffix\"\"\""),
      ],
      "multiline terminators must distinguish even and odd backslash runs",
      |observed| {
        let [ref even, ref odd, ref broken] = *observed;
        even.as_deref() == Ok([SyntaxKind::MULTI_LINE_STRING].as_slice())
          && has_error_token(odd)
          && broken.as_deref() == Ok([SyntaxKind::MULTI_LINE_STRING].as_slice())
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  /// Accept legal content-quote runs and reject six-quote multiline terminators.
  #[test]
  fn multiline_quote_runs_accept_only_toml_terminators() -> Result<(), impl Debug> {
    ensure_that(
      [
        kinds("\"\"\"value\"\"\"\"\""),
        kinds("'''value'''''"),
        kinds("\"\"\"value\"\"\"\"\"\""),
        kinds("\"\"\"value\"\"\"\"\"\"tail"),
        kinds("'''value''''''"),
      ],
      "legal content quotes must remain strings while six-quote closing runs must be rejected",
      |observed| {
        let [ref basic, ref literal, ref too_many, ref followed, ref literal_many] = *observed;
        basic.as_deref() == Ok([SyntaxKind::MULTI_LINE_STRING].as_slice())
          && literal.as_deref() == Ok([SyntaxKind::MULTI_LINE_STRING_LITERAL].as_slice())
          && [too_many, followed, literal_many].into_iter().all(has_error_token)
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  /// Produce error tokens for unterminated strings and unrecognized source bytes.
  #[test]
  fn lexer_reports_unterminated_and_unrecognized_input() -> Result<(), impl Debug> {
    let unterminated = [
      "value = \"unterminated\\", "value = 'unterminated", "value = \"\"\"unterminated", "value = '''unterminated",
    ]
    .map(kinds);
    let unrecognized = kinds("value = @");
    ensure_that(
      (unterminated, unrecognized),
      "unterminated strings and unrecognized bytes must retain error tokens",
      |observed| {
        observed.0.iter().all(has_error_token)
          && observed.1.as_deref()
            == Ok(
              [
                SyntaxKind::IDENT,
                SyntaxKind::WHITESPACE,
                SyntaxKind::EQ,
                SyntaxKind::WHITESPACE,
                SyntaxKind::ERROR,
              ]
              .as_slice(),
            )
      },
    )
    .map(drop)
    .map_err(Box::new)
  }
}
