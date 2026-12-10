//! Demonstrates the distinction between fatal tree construction failures, failed steps through a
//! constructed tree, and recoverable TOML diagnostics.

use taplo::parser::ParseFailure;
use taplo::parser::parse;
use taplo::rowan::CursorError;

/// Fatal failures this example can report.
#[derive(Debug, thiserror::Error)]
enum ExampleError {
  /// The lossless syntax tree could not be constructed.
  #[error(transparent)]
  Parse(#[from] ParseFailure),
  /// Rowan could not step to a syntax element while the DOM was constructed.
  #[error("failed to navigate the syntax tree: {0}")]
  Cursor(#[from] CursorError),
}

/// Parse one document, inspect its recoverable diagnostics, and freeze its DOM.
///
/// # Errors
///
/// Returns [`ExampleError::Parse`] when the lossless syntax tree cannot be constructed, or
/// [`ExampleError::Cursor`] when the DOM cannot be constructed from it.
fn main() -> Result<(), ExampleError> {
  const SOURCE: &str = "value = 1
value = 2

[table]
string = 'some string'";

  let parse_result = parse(SOURCE)?;

  // Recoverable syntax diagnostics are available separately from a fatal tree-construction
  // failure.
  let _syntax_diagnostics = parse_result.diagnostics();

  // DOM construction remains available for syntactically imperfect documents.
  let _root_node = parse_result.into_dom()?;

  Ok(())
}
