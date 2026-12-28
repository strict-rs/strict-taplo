//! Fallible operations for copying Taplo syntax into Rowan green-tree builders.
//!
//! These helpers preserve source node and token order while propagating Rowan builder protocol and
//! cursor failures instead of finalizing an invalid tree.

use rowan::BuildError;
use rowan::CursorError;
use rowan::GreenNodeBuilder;
use rowan::GreenToken;
use rowan::NodeOrToken;
use rowan::SyntaxKind;
use rowan::WalkEvent;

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

/// Append a syntax subtree, including attached trivia, without closing the caller's open nodes.
///
/// # Errors
///
/// Returns [`CopyError::Build`] when Rowan rejects a token or node construction operation, or
/// [`CopyError::Cursor`] when Rowan cannot step to the next source element.
#[allow(
  clippy::single_call_fn,
  reason = "this public operation lets callers append a complete subtree to their existing Rowan builder"
)]
pub fn add_all(node: &SyntaxNode, builder: &mut GreenNodeBuilder<'_>) -> Result<(), CopyError> {
  for step in node.try_preorder_with_tokens() {
    match step? {
      WalkEvent::Enter(NodeOrToken::Node(branch)) => builder.try_start_node(branch.kind().into())?,
      WalkEvent::Leave(NodeOrToken::Node(_)) => builder.try_finish_node()?,
      WalkEvent::Enter(NodeOrToken::Token(token)) => {
        let leaf = token.green();
        builder.try_token_with_trivia(
          leaf.kind(),
          leaf.text(),
          leaf.leading_trivia().iter().map(trivia_piece),
          leaf.trailing_trivia().iter().map(trivia_piece),
        )?;
      }
      WalkEvent::Leave(NodeOrToken::Token(_)) => {}
    }
  }
  Ok(())
}

/// Borrow a trivia token without folding its spelling into the adjacent token.
fn trivia_piece(piece: &GreenToken) -> (SyntaxKind, &str) {
  (piece.kind(), piece.text())
}

#[cfg(test)]
/// Syntax-subtree copy contracts.
mod tests {
  use rowan::BuildError;
  use rowan::CursorError;
  use rowan::GreenNode;
  use rowan::GreenNodeBuilder;
  use rowan::strict;
  use strict_test_support::ComparisonFailure;
  use strict_test_support::OptionFailure;
  use strict_test_support::PredicateFailure;
  use strict_test_support::ResultFailure;
  use strict_test_support::ensure_eq;
  use strict_test_support::ensure_ok;
  use strict_test_support::ensure_some;
  use strict_test_support::ensure_that;

  use super::CopyError;
  use super::add_all;
  use crate::parser::ParseFailure;
  use crate::parser::parse;
  use crate::syntax::SyntaxNode;
  use crate::syntax::kind::COMMENT;
  use crate::syntax::kind::IDENT;
  use crate::syntax::kind::KEY;
  use crate::syntax::kind::ROOT;
  use crate::syntax::kind::WHITESPACE;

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
    /// A builder rejected a source or destination event.
    #[error(transparent)]
    Event(#[from] BuildError),
    /// The source cursor could not be created or advanced.
    #[error(transparent)]
    Cursor(#[from] CursorError),
    /// Copying the selected subtree failed.
    #[error(transparent)]
    Tree(#[from] CopyError),
    /// The source tree was missing its key.
    #[error(transparent)]
    Key(#[from] OptionFailure<SyntaxNode>),
    /// The copied subtree lost structure or incorporated adjacent siblings.
    #[error(transparent)]
    Subtree(#[from] ComparisonFailure<GreenNode, GreenNode>),
  }

  /// Copy only the selected branch, including trivia attached to its token.
  #[test]
  fn subtree_copy_retains_attached_trivia_and_excludes_siblings() -> Result<(), TestError> {
    let mut source = strict::GreenNodeBuilder::new()?;
    source.start_node(ROOT.into())?;
    source.start_node(KEY.into())?;
    source.token_with_trivia(IDENT.into(), "name", [(WHITESPACE.into(), " ")], [(COMMENT.into(), "#tail")])?;
    source.finish_node()?;
    source.token(WHITESPACE.into(), "  ")?;
    source.finish_node()?;
    let root = SyntaxNode::try_new_root(source.finish()?)?;
    let key = ensure_some(root.try_first_child()?, "the source must contain a key")?;
    let mut destination = GreenNodeBuilder::try_new()?;
    add_all(&key, &mut destination)?;
    ensure_eq(
      destination.try_finish()?,
      key.green().to_owned(),
      "the copy must contain only the key and its attached trivia",
    )
    .map(drop)?;
    Ok(())
  }

  #[test]
  fn subtree_copy_preserves_nested_tokens_and_the_callers_builder_frame() -> Result<(), TestError> {
    let source = "alpha = [1, { beta = true }]\n";
    let parsed = ensure_ok(parse(source), "the copied syntax fixture must parse")?;
    let syntax = ensure_ok(parsed.into_syntax(), "the copied syntax fixture must expose its root")?;
    let mut root_builder = ensure_ok(GreenNodeBuilder::try_new(), "the root-level destination builder must be allocated")?;
    let root_copy = add_all(&syntax, &mut root_builder);
    let copied = root_builder.try_finish();
    let mut nested_builder = ensure_ok(GreenNodeBuilder::try_new(), "the nested destination builder must be allocated")?;
    let opened = nested_builder.try_start_node(syntax.kind().into());
    let nested_copy = add_all(&syntax, &mut nested_builder);
    let enclosing = nested_builder.try_finish_node();
    let nested = nested_builder.try_finish();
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
