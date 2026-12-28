//! # About
//!
//! The main purpose of the library is to provide tools for analyzing TOML data where the
//! layout must be preserved and the original position of every parsed token must be known. It can
//! also format TOML documents.
//!
//! It uses [Rowan](::rowan) for the syntax tree, and every character is preserved from the input,
//! including all comments and white space.
//!
//! A [DOM](dom) can be constructed for data-oriented analysis where each node wraps a part of the
//! syntax tree with additional information and functionality.
//!
//! # Features
//!
//! - **serde**: Support for [serde](https://serde.rs) serialization of the DOM nodes.
//! - **schema**: Enable JSON-schema generation for formatter configuration.
//!
//! # Usage
//!
//! A TOML document has to be parsed with [parse](parser::parse) first, it
//! will build a syntax tree that can be traversed.
//!
//! If there were no syntax errors during parsing, then a [`dom::Node`]
//! can be constructed. It will build a DOM tree and validate the TOML document according
//! to the specification. A DOM tree can be constructed even with syntax errors present, however
//! parts of it might be missing.
//!
//! ```
//! use strict_test_support::ensure_that;
//! use taplo::parser::parse;
//!
//! # fn main() -> Result<(), impl core::fmt::Debug> {
//! const SOURCE: &str = "value = 1
//! value = 2
//!
//! [table]
//! string = 'some string'";
//!
//! // Building the DOM steps through the syntax tree, so `into_dom` reports a failed step as a
//! // `rowan::CursorError`.
//! let observed = parse(SOURCE).map(|parsed| {
//!   let dom = parsed.clone().into_dom().map(|root| {
//!     let validation = root.validate();
//!     (root, validation)
//!   });
//!   (parsed, dom)
//! });
//!
//! // Check for syntax errors.
//! // These are not carried over to DOM errors.
//! // In this example "value" is a duplicate key, so semantic validation fails.
//! ensure_that(
//!   observed,
//!   "the source must parse cleanly and report the duplicate key",
//!   |result| {
//!     result.as_ref().is_ok_and(|value| {
//!       value.0.diagnostics().is_empty() && value.1.as_ref().is_ok_and(|dom| dom.1.is_err())
//!     })
//!   },
//! )
//! .map(drop)
//! .map_err(Box::new)
//! # }
//! ```

use std::collections::HashMap as StandardHashMap;
use std::collections::HashSet as StandardHashSet;
use std::collections::hash_map::RandomState;

/// Immutable semantic TOML values, diagnostics, queries, rendering, and source-preserving rewrites.
pub mod dom;
/// Source-preserving formatting for parsed syntax trees and semantic DOM values.
pub mod formatter;
/// Lossless TOML parsing with ordered recoverable diagnostics and fatal builder failures.
pub mod parser;
/// Stable syntax kinds, typed Rowan aliases, and the private Logos-backed lexer.
pub mod syntax;
/// Escape decoding, syntax-tree operations, character validation, and source-range helpers.
pub mod util;

pub use rowan;

/// Workspace hash map using the standard randomized hasher.
pub type HashMap<K, V> = StandardHashMap<K, V, RandomState>;
/// Workspace hash set using the standard randomized hasher.
pub type HashSet<V> = StandardHashSet<V, RandomState>;

#[cfg(test)]
/// Shared panic-free syntax and DOM construction for sibling core tests.
pub mod test_support;

#[cfg(test)]
/// Cross-module parser, formatter, fixture, and property contracts.
mod tests {
  use core::fmt::Debug;
  use std::ffi::OsStr;
  use std::fs::read_dir;
  use std::fs::read_to_string;
  use std::io::Error as IoError;
  use std::path::Path;
  use std::path::PathBuf;
  use std::str::FromStr as _;

  use proptest::collection;
  use proptest::strict::ensure_property;
  use strict_test_support::PredicateFailure;
  use strict_test_support::ensure_that;

  #[cfg(feature = "serde")]
  use crate::dom::Diagnostic;
  use crate::dom::Keys;
  #[cfg(feature = "serde")]
  use crate::dom::Node;
  use crate::dom::node::Integer;
  use crate::dom::node::IntegerValue;
  use crate::dom::rewrite::EditOutcome;
  use crate::dom::rewrite::ExactPath;
  use crate::dom::rewrite::Rewrite;
  use crate::dom::rewrite::ValueFragment;
  use crate::formatter;
  use crate::formatter::Options;
  #[cfg(feature = "serde")]
  use crate::parser::Parse;
  use crate::parser::parse;
  #[cfg(feature = "serde")]
  use crate::test_support::DomFixtureFailure;
  use crate::test_support::parse_with_dom;

  /// Return sorted native directory outcomes for every TOML fixture.
  #[allow(
    clippy::single_call_fn,
    reason = "Discovery sorts TOML paths and preserves directory entry failures before any corpus observer reads a file."
  )]
  fn fixture_paths(directory: &str) -> Result<Vec<Result<PathBuf, IoError>>, IoError> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("test-data").join(directory);
    read_dir(root).map(|entries| {
      let mut paths = entries
        .filter_map(|entry| match entry {
          Ok(value) => {
            let path = value.path();
            (path.extension() == Some(OsStr::new("toml"))).then_some(Ok(path))
          }
          Err(error) => Some(Err(error)),
        })
        .collect::<Vec<_>>();
      paths.sort_by(|left, right| left.as_ref().ok().cmp(&right.as_ref().ok()));
      paths
    })
  }

  /// One entry retains the path even if reading fails and the source even if validation fails.
  type Fixture<T> = Result<(PathBuf, Result<(String, T), IoError>), IoError>;

  /// Directory errors remain distinct from individual entry and file errors.
  type Corpus<T> = Result<Vec<Fixture<T>>, IoError>;

  /// A failed corpus assertion retains the same per-file evidence as a successful check.
  type CorpusCheck<T> = Result<Corpus<T>, Box<PredicateFailure<Corpus<T>>>>;

  /// Run every check before judging the complete, nonempty corpus.
  fn ensure_corpus<T: Debug>(
    directory: &str,
    context: &'static str,
    inspect: impl Fn(&str) -> T,
    accepts: impl Fn(&T) -> bool,
  ) -> CorpusCheck<T> {
    let observe = |path: PathBuf| {
      let document = read_to_string(&path).map(|source| {
        let observation = inspect(&source);
        (source, observation)
      });
      (path, document)
    };
    let corpus = fixture_paths(directory).map(|paths| paths.into_iter().map(|pending| pending.map(observe)).collect::<Vec<_>>());
    ensure_that(corpus, context, |observed| {
      let Ok(ref fixtures) = *observed else {
        return false;
      };
      !fixtures.is_empty()
        && fixtures
          .iter()
          .all(|fixture| matches!(*fixture, Ok((_, Ok((_, ref actual)))) if accepts(actual)))
    })
    .map_err(Box::new)
  }

  /// A malformed document must still produce a tree and expose at least one diagnostic.
  fn check_diagnostics(directory: &str, expect_clean: bool, context: &'static str) -> Result<impl Debug, impl Debug> {
    ensure_corpus(
      directory,
      context,
      |source| {
        parse_with_dom(source, "the corpus fixture must parse and publish its DOM").map(|(parsed, dom)| {
          let validation = dom.validate();
          (parsed, dom, validation)
        })
      },
      |outcome| matches!(*outcome, Ok((ref parsed, _, ref validation)) if (parsed.diagnostics().is_empty() && validation.is_ok()) == expect_clean),
    )
  }

  /// Require every invalid fixture to produce syntax or semantic evidence of rejection.
  #[test]
  fn invalid_corpus_produces_syntax_or_semantic_diagnostics() -> Result<(), impl Debug> {
    check_diagnostics(
      "invalid",
      false,
      "every invalid fixture must produce syntax or semantic diagnostics",
    )
    .map(drop)
  }

  /// Require every valid fixture to remain clean through parsing and DOM validation.
  #[test]
  fn valid_corpus_is_syntax_and_semantically_clean() -> Result<(), impl Debug> {
    check_diagnostics(
      "valid",
      true,
      "every valid fixture must remain free of syntax and semantic diagnostics",
    )
    .map(drop)
  }

  /// Parse, DOM, validation, and JSON semantic observations for one rendering.
  #[cfg(feature = "serde")]
  type SemanticDocument = (
    Parse,
    Node,
    Result<(), Vec<Diagnostic>>,
    Result<serde_json::Value, serde_json::Error>,
  );

  /// Observe each independent document-validity channel without consuming earlier evidence.
  #[cfg(feature = "serde")]
  fn semantic_document(source: &str) -> Result<SemanticDocument, DomFixtureFailure> {
    parse_with_dom(source, "the semantic fixture must parse and publish its DOM").map(|(parsed, dom)| {
      let validation = dom.validate();
      let semantics = serde_json::to_value(&dom);
      (parsed, dom, validation, semantics)
    })
  }

  /// Require representative valid documents to preserve semantics through both rendering paths.
  #[cfg(feature = "serde")]
  #[test]
  fn valid_corpus_formats_idempotently_and_round_trips_semantically() -> Result<(), impl Debug> {
    let reparse = |text: String| {
      let parsed = semantic_document(&text);
      (text, parsed)
    };
    ensure_corpus(
      "valid",
      "every valid corpus fixture must preserve validity, semantics, and formatting idempotence",
      |source| {
        let initial = semantic_document(source)?;
        let formatted = formatter::format(source, &Options::default()).map(reparse);
        let again = formatted
          .as_ref()
          .ok()
          .map(|first_pass| formatter::format(&first_pass.0, &Options::default()));
        let rendered = initial.1.to_toml(false, false).map(reparse);
        Ok::<_, DomFixtureFailure>((initial, formatted, again, rendered))
      },
      |observed| {
        let Ok((ref initial, Ok((ref text, Ok(ref formatted))), Some(Ok(ref again)), Ok((_, Ok(ref rendered))))) = *observed else {
          return false;
        };
        let Ok(ref expected) = initial.3 else {
          return false;
        };
        text == again
          && [initial, formatted, rendered].into_iter().all(|document| {
            document.0.diagnostics().is_empty() && document.2.is_ok() && document.3.as_ref().is_ok_and(|value| value == expected)
          })
      },
    )
    .map(drop)
  }

  /// Require formatting to preserve valid generated documents and reach a fixed point.
  #[test]
  fn parse_format_reparse_is_stable() -> Result<(), impl Debug> {
    let values = collection::vec(i16::MIN..=i16::MAX, 0..24);
    ensure_property(
      &values,
      "generated documents parse, format, reparse, and format idempotently",
      |generated_values| {
        let source = generated_values
          .iter()
          .enumerate()
          .fold(String::new(), |mut document, (index, integer)| {
            document.push_str("key_");
            document.push_str(&index.to_string());
            document.push('=');
            document.push_str(&integer.to_string());
            document.push('\n');
            document
          });
        let initial = parse(&source);
        let fixture_formatted = formatter::format(&source, &Options::default()).map(|text| {
          let reparsed = parse_with_dom(&text, "the formatted document must parse and publish its DOM");
          let again = formatter::format(&text, &Options::default());
          (text, reparsed, again)
        });
        ensure_that(
          (generated_values, source, initial, fixture_formatted),
          "formatting must preserve syntax, semantics, and its fixed point",
          |observed| {
            observed.2.as_ref().is_ok_and(|parsed| parsed.diagnostics().is_empty())
              && matches!(observed.3, Ok((ref text, Ok((ref parsed, ref dom)), Ok(ref again)))
                if parsed.diagnostics().is_empty() && dom.validate().is_ok() && again == text)
          },
        )
        .map_err(Box::new)
      },
    )
    .map(drop)
  }

  /// Require decoded semantic paths to locate their generated source values exactly.
  #[test]
  fn query_paths_round_trip_generated_nested_tables() -> Result<(), impl Debug> {
    let input = (collection::vec(0_u8..16, 1..6), i64::MIN..=-1_i64);
    ensure_property(
      &input,
      "generated dotted paths round-trip through parsing and immutable DOM lookup",
      |(segments, value)| {
        let path = segments
          .iter()
          .map(|segment| format!("key_{segment}"))
          .collect::<Vec<_>>()
          .join(".");
        let source = format!("[{path}]\nleaf = {value}\n");
        let fixture_parsed = parse_with_dom(&source, "the generated document must parse and publish its DOM");
        let full_path = Keys::from_str(&format!("{path}.leaf"));
        ensure_that(
          (segments, value, source, fixture_parsed, full_path),
          "generated paths must retain syntax, semantic validity, and their exact signed value",
          |observed| {
            matches!(*observed, (_, expected, _, Ok((ref parsed, ref root)), Ok(ref keys))
              if parsed.diagnostics().is_empty() && root.validate().is_ok()
                && root.path(keys).and_then(|node| node.as_integer().map(Integer::value)) == Some(IntegerValue::Negative(expected)))
          },
        )
        .map_err(Box::new)
      },
    )
    .map(drop)
  }

  /// Require disjoint source rewrites to remain atomic, ordered, and idempotent.
  #[test]
  fn non_overlapping_rewrites_preserve_unedited_source() -> Result<(), impl Debug> {
    let values = (3_i64..10_000_i64, 3_i64..10_000_i64);
    ensure_property(
      &values,
      "disjoint replacements preserve intervening source and commit idempotently",
      |(first, second)| {
        let first_source = format!("-{first}");
        let second_source = format!("-{second}");
        let fragments = [ValueFragment::parse(&first_source), ValueFragment::parse(&second_source)];
        let expected = format!("first = {first_source}\n# retained between edits\nsecond = {second_source}\n");
        let observed = Rewrite::parse("first = 1\n# retained between edits\nsecond = 2\n").map(|mut rewrite| {
          let [ref first_fragment, ref second_fragment] = fragments;
          let first_edit = first_fragment
            .as_ref()
            .ok()
            .map(|fragment| rewrite.replace_value(&ExactPath::from_segments(["first"]), fragment));
          let second_edit = second_fragment
            .as_ref()
            .ok()
            .map(|fragment| rewrite.replace_value(&ExactPath::from_segments(["second"]), fragment));
          let rendered = rewrite.render();
          let first_commit = rewrite.commit();
          let committed_source = rewrite.source().to_owned();
          let repeated_commit = rewrite.commit();
          (
            rewrite,
            [first_edit, second_edit],
            rendered,
            first_commit,
            committed_source,
            repeated_commit,
          )
        });
        ensure_that(
          (fragments, expected, observed),
          "replacement, rendering, and both commits must preserve all unedited source",
          |subject| {
            matches!(subject.2, Ok((ref rewrite, [Some(Ok(EditOutcome::Replaced)), Some(Ok(EditOutcome::Replaced))],
              Ok(ref rendered), Ok(()), ref committed, Ok(())))
              if rendered == &subject.1 && committed == &subject.1 && rewrite.source() == subject.1)
          },
        )
        .map_err(Box::new)
      },
    )
    .map(drop)
  }
}
