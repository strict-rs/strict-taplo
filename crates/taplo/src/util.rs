//! Shared lexical, syntax-tree, and source-range utilities.
//!
//! This module owns TOML basic-string escape handling, source-character validation, syntax-tree
//! navigation and construction helpers, and range operations used by the parser, DOM, and
//! formatter. It does not own parsing or semantic DOM policy.

use itertools::process_results;
use rowan::CursorError;
use rowan::TextRange;
use rowan::TextSize;

use crate::syntax::SyntaxElement;
use crate::syntax::SyntaxKind;
use crate::syntax::SyntaxNode;

/// TOML basic-string escape encoding, decoding, and typed validation.
mod escape;
/// Fallible syntax-subtree copying into checked Rowan builders.
pub mod syntax;

pub use escape::EscapeError;
pub use escape::EscapeErrorKind;
pub use escape::check_escape;
pub use escape::escape;
pub use escape::unescape;

/// TOML character policy applied after lexical tokenization.
#[derive(Clone, Copy)]
pub(crate) enum CharacterPolicy {
  /// Comment or single-line literal-string characters.
  CommentOrLiteral,
  /// Single-line basic-string characters.
  BasicString,
  /// Multiline basic-string characters.
  MultilineBasicString,
  /// Multiline literal-string characters.
  MultilineLiteralString,
}

impl CharacterPolicy {
  /// Return whether one character satisfies this policy.
  fn permits(self, character: char) -> bool {
    match self {
      Self::CommentOrLiteral => character == '\t' || !character.is_control(),
      Self::BasicString => permits_basic_string(character),
      Self::MultilineBasicString => permits_multiline_basic_string(character),
      Self::MultilineLiteralString => is_multiline_whitespace(character) || !character.is_control(),
    }
  }
}

/// Return whether one character is permitted in a single-line basic string.
fn permits_basic_string(character: char) -> bool {
  character == '\t'
    || !(('\u{0000}'..='\u{0008}').contains(&character) || ('\u{000A}'..='\u{001F}').contains(&character) || character == '\u{007F}')
}

/// Return whether one character is TOML multiline whitespace.
const fn is_multiline_whitespace(character: char) -> bool {
  matches!(character, '\t' | '\n' | '\r')
}

/// Return whether one character is permitted in a multiline basic string.
#[allow(
  clippy::single_call_fn,
  reason = "the named rule states the multiline basic-string policy as multiline whitespace plus the basic-string set"
)]
fn permits_multiline_basic_string(character: char) -> bool {
  is_multiline_whitespace(character) || permits_basic_string(character)
}

/// Return every byte offset whose character violates the selected TOML policy.
pub(crate) fn validate_characters(source: &str, policy: CharacterPolicy) -> Result<(), Vec<usize>> {
  let invalid = source
    .char_indices()
    .filter_map(|(index, character)| (!policy.permits(character)).then_some(index))
    .collect::<Vec<_>>();
  if invalid.is_empty() { Ok(()) } else { Err(invalid) }
}

/// Borrowed-string operations for text with an optional single-character quote pair.
pub trait StrExt {
  /// Remove one matching pair of outer single or double quotes.
  ///
  /// Mismatched or absent delimiters leave the original slice unchanged. The returned slice
  /// preserves its interior verbatim; this operation does not decode escape sequences.
  #[must_use]
  fn strip_quotes(self) -> Self;
}

impl StrExt for &str {
  fn strip_quotes(self) -> Self {
    self
      .strip_prefix('"')
      .and_then(|interior| interior.strip_suffix('"'))
      .or_else(|| self.strip_prefix('\'').and_then(|interior| interior.strip_suffix('\'')))
      .unwrap_or(self)
  }
}

/// Utility extension methods for Syntax Nodes.
pub trait SyntaxExt {
  /// Return a syntax node that contains the given offset.
  ///
  /// # Errors
  ///
  /// Returns [`CursorError`] when Rowan cannot step to a descendant.
  fn find_node(&self, offset: TextSize, inclusive: bool) -> Result<Option<SyntaxNode>, CursorError>;

  /// Find the deepest node that contains the given offset.
  ///
  /// # Errors
  ///
  /// Returns [`CursorError`] when Rowan cannot step to a descendant.
  fn find_node_deep(&self, offset: TextSize, inclusive: bool) -> Result<Option<SyntaxNode>, CursorError> {
    let mut node = self.find_node(offset, inclusive)?;
    while let Some(ref syntax_node) = node {
      let new_node = syntax_node.find_node(offset, inclusive)?;
      if new_node.is_some() {
        node = new_node;
      } else {
        break;
      }
    }

    Ok(node)
  }

  /// Find a node or token by its kind.
  ///
  /// # Errors
  ///
  /// Returns [`CursorError`] when Rowan cannot step to a descendant.
  fn find(&self, kind: SyntaxKind) -> Result<Option<SyntaxElement>, CursorError>;
}

impl SyntaxExt for SyntaxNode {
  fn find_node(&self, offset: TextSize, inclusive: bool) -> Result<Option<SyntaxNode>, CursorError> {
    process_results(self.descendants(), |descendants| {
      descendants.skip(1).find(|descendant| {
        let range = descendant.text_range();
        (inclusive && range.contains_inclusive(offset)) || range.contains(offset)
      })
    })
  }

  fn find(&self, kind: SyntaxKind) -> Result<Option<SyntaxElement>, CursorError> {
    process_results(self.descendants_with_tokens(), |mut elements| {
      elements.find(|element| element.kind() == kind)
    })
  }
}

/// Return one range covering every supplied range, or [`None`] for an empty input.
#[allow(
  clippy::single_call_fn,
  reason = "the public utility defines empty-input and covering-range semantics for source-backed semantic paths"
)]
#[must_use]
pub fn try_join_ranges<I: IntoIterator<Item = TextRange>>(ranges: I) -> Option<TextRange> {
  ranges.into_iter().fold(None, |covered, range| {
    covered.map_or(Some(range), |previous| Some(range.cover(previous)))
  })
}

/// Return whether two source ranges share content, contain one another, or meet at an endpoint.
///
/// Endpoint contact counts as overlap for formatter error protection; only strictly separated
/// ranges return `false`.
#[allow(
  clippy::single_call_fn,
  reason = "the public predicate names the formatter's endpoint-inclusive source-range protection policy"
)]
#[must_use]
pub fn overlaps(range: TextRange, other: TextRange) -> bool {
  range.contains_range(other)
    || other.contains_range(range)
    || range.contains(other.start())
    || range.contains(other.end())
    || other.contains(range.start())
    || other.contains(range.end())
}

#[cfg(test)]
/// Character, string, syntax-navigation, and range utility contracts.
mod tests {
  use core::fmt::Debug;

  use rowan::TextRange;
  use rowan::TextSize;
  use strict_test_support::ComparisonFailure;
  use strict_test_support::PredicateFailure;
  use strict_test_support::ensure_eq;
  use strict_test_support::ensure_that;

  use super::CharacterPolicy;
  use super::StrExt as _;
  use super::SyntaxExt as _;
  use super::overlaps;
  use super::try_join_ranges;
  use super::validate_characters;
  use crate::parser::Parse;
  use crate::parser::ParseFailure;
  use crate::parser::parse;
  use crate::syntax::SyntaxKind;

  /// Ordered validation results for every character-policy polarity.
  type CharacterResults = [Result<(), Vec<usize>>; 8];
  /// Source-range joins and intrinsic overlap predicates.
  type RangeResults = ([Option<TextRange>; 2], [bool; 3]);

  #[test]
  fn character_policies_accept_their_whitespace_and_report_exact_invalid_bytes() -> Result<(), impl Debug> {
    let observed: CharacterResults = [
      (CharacterPolicy::CommentOrLiteral, "text\t\u{00e9}"),
      (CharacterPolicy::BasicString, "text\t\u{00e9}"),
      (CharacterPolicy::MultilineBasicString, "text\t\r\n\u{00e9}"),
      (CharacterPolicy::MultilineLiteralString, "text\t\r\n\u{00e9}"),
      (CharacterPolicy::CommentOrLiteral, "a\n\u{0000}"),
      (CharacterPolicy::BasicString, "a\n\u{007f}"),
      (CharacterPolicy::MultilineBasicString, "a\n\u{0000}"),
      (CharacterPolicy::MultilineLiteralString, "a\n\u{0000}"),
    ]
    .map(|(policy, source)| validate_characters(source, policy));
    ensure_eq(
      observed,
      [
        Ok(()),
        Ok(()),
        Ok(()),
        Ok(()),
        Err(vec![1, 2]),
        Err(vec![1, 2]),
        Err(vec![2]),
        Err(vec![2]),
      ],
      "character policies must accept supported whitespace and return every invalid byte in order",
    )
    .map(drop)
    .map_err(Box::new)
  }

  #[test]
  fn quote_stripping_requires_one_matching_outer_pair() -> Result<(), impl Debug> {
    ensure_eq(
      [
        "\"double\"".strip_quotes(),
        "'single'".strip_quotes(),
        "\"mismatch'".strip_quotes(),
        "\"unterminated".strip_quotes(),
        "plain".strip_quotes(),
      ],
      ["double", "single", "\"mismatch'", "\"unterminated", "plain"],
      "matching quote pairs must expose their interior and all other forms must retain their original slice",
    )
    .map(drop)
    .map_err(Box::new)
  }

  #[test]
  fn syntax_navigation_distinguishes_deep_containment_boundaries_and_kind_lookup()
  -> Result<(), PredicateFailure<Result<Parse, ParseFailure>>> {
    ensure_that(
      parse("alpha = [1]\n"),
      "syntax navigation must preserve kinds, deepest containment, and endpoint boundaries",
      |parsed| {
        let Ok(ref value) = *parsed else {
          return false;
        };

        let Ok(syntax) = value.clone().into_syntax() else {
          return false;
        };
        let value_offset = TextSize::new(9);
        let Ok(Some(array)) = syntax.find(SyntaxKind::ARRAY) else {
          return false;
        };
        let array_end = array.text_range().end();
        array.kind() == SyntaxKind::ARRAY
          && array.to_string() == "[1]"
          && matches!(
            syntax.find_node_deep(value_offset, false),
            Ok(Some(ref deepest)) if deepest.text_range().contains(value_offset) && deepest.find_node(value_offset, false) == Ok(None)
          )
          && syntax.find_node(array_end, false) == Ok(None)
          && matches!(syntax.find_node(array_end, true), Ok(Some(_)))
          && syntax.find_node(syntax.text_range().end(), true) == Ok(None)
          && syntax.find_node(TextSize::new(99), true) == Ok(None)
      },
    )
    .map(drop)
  }

  #[test]
  fn range_utilities_join_empty_and_covering_inputs_and_treat_only_strict_separation_as_disjoint()
  -> Result<(), ComparisonFailure<RangeResults, RangeResults>> {
    let first = TextRange::new(TextSize::new(1), TextSize::new(3));
    let touching = TextRange::new(TextSize::new(3), TextSize::new(5));
    let contained = TextRange::new(TextSize::new(2), TextSize::new(3));
    let separated = TextRange::new(TextSize::new(4), TextSize::new(6));
    ensure_eq(
      ([try_join_ranges(Vec::<TextRange>::new()), try_join_ranges([touching, first])], [
        overlaps(first, touching),
        overlaps(first, contained),
        overlaps(first, separated),
      ]),
      ([None, Some(TextRange::new(TextSize::new(1), TextSize::new(5)))], [
        true, true, false,
      ]),
      "joins must preserve absence and covering endpoints while overlap accepts contact and rejects separation",
    )
    .map(drop)
  }
}
