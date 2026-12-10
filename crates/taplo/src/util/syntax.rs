//! Fallible operations for copying Taplo syntax into Rowan green-tree builders.
//!
//! These helpers preserve source node and token order while propagating Rowan builder protocol and
//! cursor failures instead of finalizing an invalid tree.

use rowan::BuildError;
use rowan::CursorError;
use rowan::GreenNodeBuilder;
use rowan::NodeOrToken;

use crate::syntax::SyntaxNode;

/// Failure to copy a syntax subtree into a green builder.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CopyError {
  /// Rowan rejected a token or node construction operation on the destination builder.
  #[error("failed to construct the copied syntax tree: {0}")]
  Build(#[from] BuildError),
  /// Rowan could not step to the next element of the source subtree.
  #[error("failed to navigate the source syntax tree: {0}")]
  Cursor(#[from] CursorError),
}

/// Append a syntax subtree to a protocol-checked green builder.
///
/// # Errors
///
/// Returns [`CopyError::Build`] when Rowan rejects a token or node construction operation, or
/// [`CopyError::Cursor`] when Rowan cannot step to the next source element.
#[allow(
  clippy::single_call_fn,
  reason = "the recursive public helper preserves syntax order while propagating every Rowan builder protocol and cursor failure"
)]
pub fn add_all(node: &SyntaxNode, builder: &mut GreenNodeBuilder<'_>) -> Result<(), CopyError> {
  builder.start_node(node.kind().into())?;

  for step in node.children_with_tokens() {
    match step? {
      NodeOrToken::Node(child_node) => add_all(&child_node, builder)?,
      NodeOrToken::Token(token) => builder.token(token.kind().into(), token.text())?,
    }
  }

  Ok(builder.finish_node()?)
}

#[cfg(test)]
/// Syntax-subtree copy contracts.
mod tests {
  use rowan::BuildError;
  use rowan::CursorError;
  use rowan::GreenNode;
  use rowan::GreenNodeBuilder;
  use strict_test_support::PredicateFailure;
  use strict_test_support::ResultFailure;
  use strict_test_support::ensure_ok;
  use strict_test_support::ensure_that;

  use super::CopyError;
  use super::add_all;
  use crate::parser::ParseFailure;
  use crate::parser::parse;
  use crate::syntax::SyntaxNode;

  /// Source root, root-level copy, and nested copy outcomes retained across one check.
  type CopyObservation = (
    SyntaxNode,
    Result<(), CopyError>,
    Result<GreenNode, BuildError>,
    Result<(), BuildError>,
    Result<(), CopyError>,
    Result<(), BuildError>,
    Result<GreenNode, BuildError>,
  );

  /// Native fixture and assertion failures for the subtree-copy contract.
  #[derive(Debug, thiserror::Error)]
  enum TestError {
    /// The copied syntax fixture could not be parsed.
    #[error(transparent)]
    Parse(#[from] ResultFailure<ParseFailure>),
    /// The parsed fixture's root cursor could not be created.
    #[error(transparent)]
    Syntax(#[from] ResultFailure<CursorError>),
    /// A destination builder could not be allocated.
    #[error(transparent)]
    Builder(#[from] ResultFailure<BuildError>),
    /// A copy did not preserve its source or the caller's builder frame.
    #[error(transparent)]
    Copy(#[from] Box<PredicateFailure<CopyObservation>>),
  }

  #[test]
  fn subtree_copy_preserves_nested_tokens_and_the_callers_builder_frame() -> Result<(), TestError> {
    let source = "alpha = [1, { beta = true }]\n";
    let parsed = ensure_ok(parse(source), "the copied syntax fixture must parse")?;
    let syntax = ensure_ok(parsed.into_syntax(), "the copied syntax fixture must expose its root")?;
    let mut root_builder = ensure_ok(GreenNodeBuilder::new(), "the root-level destination builder must be allocated")?;
    let root_copy = add_all(&syntax, &mut root_builder);
    let copied = root_builder.finish();
    let mut nested_builder = ensure_ok(GreenNodeBuilder::new(), "the nested destination builder must be allocated")?;
    let opened = nested_builder.start_node(syntax.kind().into());
    let nested_copy = add_all(&syntax, &mut nested_builder);
    let enclosing = nested_builder.finish_node();
    let nested = nested_builder.finish();
    ensure_that(
      (syntax, root_copy, copied, opened, nested_copy, enclosing, nested),
      "subtree copies must preserve exact source and caller-owned builder frames",
      |value| {
        value.1 == Ok(())
          && value.2.as_ref().is_ok_and(|green| green.to_string() == source)
          && value.3 == Ok(())
          && value.4 == Ok(())
          && value.5 == Ok(())
          && value.6.as_ref().is_ok_and(|green| green.to_string() == source)
      },
    )
    .map(drop)
    .map_err(Box::new)?;
    Ok(())
  }
}
