//! Shared panic-free parser projections for core behavior tests.

use rowan::CursorError;
use strict_test_support::ResultFailure;
use strict_test_support::ensure_ok;

use crate::dom::Node;
use crate::parser::Parse;
use crate::parser::ParseFailure;
use crate::parser::parse;

/// Native failure from parsing one source fixture or publishing its DOM.
#[derive(Debug, thiserror::Error)]
pub(crate) enum DomFixtureFailure {
  /// The source fixture's syntax tree could not be constructed.
  #[error(transparent)]
  Parse(#[from] ResultFailure<ParseFailure>),
  /// The parsed fixture's syntax tree could not be navigated while its DOM was built.
  #[error(transparent)]
  Dom(#[from] ResultFailure<CursorError>),
}

/// Parse one source fixture and publish its immutable semantic DOM.
pub(crate) fn parse_dom(source: &str, context: &'static str) -> Result<Node, DomFixtureFailure> {
  let parsed = ensure_ok(parse(source), context)?;
  Ok(ensure_ok(parsed.into_dom(), context)?)
}

/// Parse one source fixture and publish its DOM beside the parse that produced it.
pub(crate) fn parse_with_dom(source: &str, context: &'static str) -> Result<(Parse, Node), DomFixtureFailure> {
  let parsed = ensure_ok(parse(source), context)?;
  let root = ensure_ok(parsed.clone().into_dom(), context)?;
  Ok((parsed, root))
}
