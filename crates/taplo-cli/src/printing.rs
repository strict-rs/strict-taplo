use std::ops::Range;

use codespan_reporting::diagnostic::Diagnostic;
use codespan_reporting::diagnostic::Label;
use codespan_reporting::diagnostic::LabelStyle;
use codespan_reporting::files;
use codespan_reporting::files::SimpleFile;
use codespan_reporting::term;
use codespan_reporting::term::Styles;
use codespan_reporting::term::StylesWriter;
use codespan_reporting::term::termcolor::Ansi;
use itertools::Itertools as _;
use taplo::dom;
use taplo::dom::node::Key;
use taplo::parser;
use taplo::rowan::TextRange;
use taplo_common::environment::LocalEnvironment;
#[cfg(feature = "lint")]
use taplo_common::schema::NodeValidationError;
use tokio::io::AsyncWriteExt as _;

use crate::CliError;
use crate::LocalCommandFuture;
use crate::Taplo;

/// Render and write parser diagnostics for one source file.
pub(crate) fn print_parse_errors<'operation, E: LocalEnvironment>(
  taplo: &'operation Taplo<E>,
  file: &'operation SimpleFile<&str, &str>,
  errors: &'operation [parser::Diagnostic],
) -> LocalCommandFuture<'operation, Result<(), CliError>> {
  Box::pin(async move {
    let out = render_diagnostics(taplo.colors, file, &parse_error_diagnostics(errors)?)?;
    write_stderr(taplo, &out).await
  })
}

/// Render and write semantic diagnostics for one source file.
pub(crate) fn print_semantic_errors<'operation, E, I>(
  taplo: &'operation Taplo<E>,
  file: &'operation SimpleFile<&str, &str>,
  errors: I,
) -> LocalCommandFuture<'operation, Result<(), CliError>>
where
  E: LocalEnvironment,
  I: Iterator<Item = dom::Diagnostic> + 'operation,
{
  Box::pin(async move {
    let diagnostics = errors
      .map(|error| dom_error_diagnostic(&error))
      .collect::<Result<Vec<_>, _>>()?;
    let out = render_diagnostics(taplo.colors, file, &diagnostics)?;
    write_stderr(taplo, &out).await
  })
}

/// Render and write schema-validation diagnostics for one source file.
#[cfg(feature = "lint")]
#[allow(
  clippy::single_call_fn,
  reason = "This function renders schema-validation diagnostics and writes them to the error stream. The lint command calls it after \
            schema validation fails."
)]
pub(crate) fn print_schema_errors<'operation, E: LocalEnvironment>(
  taplo: &'operation Taplo<E>,
  file: &'operation SimpleFile<&str, &str>,
  errors: &'operation [NodeValidationError],
) -> LocalCommandFuture<'operation, Result<(), CliError>> {
  Box::pin(async move {
    let out = render_diagnostics(taplo.colors, file, &schema_error_diagnostics(errors)?)?;
    write_stderr(taplo, &out).await
  })
}

/// Write rendered diagnostics to the host error stream.
fn write_stderr<'operation, E: LocalEnvironment>(
  taplo: &'operation Taplo<E>,
  bytes: &'operation [u8],
) -> LocalCommandFuture<'operation, Result<(), CliError>> {
  Box::pin(async move {
    let mut stderr = taplo.env.stderr();
    stderr.write_all(bytes).await?;
    stderr.flush().await?;
    Ok(())
  })
}

/// Convert parser diagnostics into the codespan reporting model.
#[allow(
  clippy::single_call_fn,
  reason = "This function converts parser diagnostics into codespan diagnostics and keeps one per source range. The diagnostic tests call \
            it directly."
)]
pub(crate) fn parse_error_diagnostics(errors: &[parser::Diagnostic]) -> Result<Vec<Diagnostic<()>>, CliError> {
  errors
    .iter()
    .unique_by(|error| error.range())
    .map(|error| {
      Ok(Diagnostic::error().with_message("invalid TOML").with_labels(Vec::from([
        Label::primary((), std_range(error.range())?).with_message(error.message()),
      ])))
    })
    .collect()
}

/// Convert one semantic diagnostic into the codespan reporting model.
#[allow(
  clippy::single_call_fn,
  reason = "This function assigns the message and labels for each semantic diagnostic variant. The diagnostic tests call it for each \
            variant."
)]
pub(crate) fn dom_error_diagnostic(error: &dom::Diagnostic) -> Result<Diagnostic<()>, CliError> {
  Ok(match *error {
    dom::Diagnostic::ConflictingKeys {
      ref key,
      ref other,
    } => keyed_diagnostic(
      error,
      key_label(LabelStyle::Primary, key, "duplicate key")?,
      key_label(LabelStyle::Secondary, other, "duplicate found here")?,
    ),
    dom::Diagnostic::ExpectedTable {
      ref not_table,
      ref required_by,
    } => keyed_diagnostic(
      error,
      key_label(LabelStyle::Primary, not_table, "expected table")?,
      key_label(LabelStyle::Secondary, required_by, "required by this key")?,
    ),
    dom::Diagnostic::ExpectedArrayOfTables {
      ref not_array_of_tables,
      ref required_by,
    } => keyed_diagnostic(
      error,
      key_label(LabelStyle::Primary, not_array_of_tables, "expected array of tables")?,
      key_label(LabelStyle::Secondary, required_by, "required by this key")?,
    ),
    dom::Diagnostic::InvalidEscapeSequence {
      ref string,
    } => Diagnostic::error().with_message(error.to_string()).with_labels(Vec::from([
      Label::primary((), std_range(string.text_range())?).with_message("the string contains invalid escape sequences")
    ])),
    dom::Diagnostic::MalformedScalar(ref malformed) => {
      Diagnostic::error()
        .with_message(error.to_string())
        .with_labels(Vec::from([
          Label::primary((), std_range(malformed.syntax().text_range())?).with_message("the scalar value is malformed")
        ]))
    }
    dom::Diagnostic::UnexpectedSyntax {
      ref syntax,
    } => {
      Diagnostic::error().with_message("unexpected syntax").with_labels(Vec::from([
        Label::primary((), std_range(syntax.text_range())?).with_message("unexpected syntax")
      ]))
    }
  })
}

/// Convert schema-validation failures into the codespan reporting model.
#[cfg(feature = "lint")]
#[allow(
  clippy::single_call_fn,
  reason = "This function flattens the source ranges of every schema failure into one diagnostic list."
)]
pub(crate) fn schema_error_diagnostics(errors: &[NodeValidationError]) -> Result<Vec<Diagnostic<()>>, CliError> {
  errors
    .iter()
    .map(|error| message_diagnostics(&error.message, error.text_ranges()))
    .collect::<Result<Vec<_>, _>>()
    .map(|groups| groups.into_iter().flatten().collect())
}

/// Render one diagnostic for each source range attached to a message.
#[cfg(feature = "lint")]
#[allow(
  clippy::single_call_fn,
  reason = "This function creates one diagnostic per source range for a single message. The diagnostic tests call it with explicit and \
            empty range lists."
)]
pub(crate) fn message_diagnostics(message: &str, ranges: impl IntoIterator<Item = TextRange>) -> Result<Vec<Diagnostic<()>>, CliError> {
  ranges
    .into_iter()
    .map(|range| {
      Ok(
        Diagnostic::error()
          .with_message(message)
          .with_labels(Vec::from([Label::primary((), std_range(range)?).with_message(message)])),
      )
    })
    .collect()
}

/// Render codespan diagnostics into ANSI or plain bytes.
pub(crate) fn render_diagnostics(
  colors: bool,
  file: &SimpleFile<&str, &str>,
  diagnostics: &[Diagnostic<()>],
) -> Result<Vec<u8>, files::Error> {
  let config = term::Config::default();
  let mut output = Vec::<u8>::new();
  if colors {
    let styles = Styles::default();
    for diagnostic in diagnostics {
      term::emit_to_write_style(&mut StylesWriter::new(Ansi::new(&mut output), &styles), &config, file, diagnostic)?;
    }
  } else {
    for diagnostic in diagnostics {
      term::emit_to_io_write(&mut output, &config, file, diagnostic)?;
    }
  }
  Ok(output)
}

/// Build a two-location semantic diagnostic.
fn keyed_diagnostic(error: &dom::Diagnostic, primary: Option<Label<()>>, secondary: Option<Label<()>>) -> Diagnostic<()> {
  Diagnostic::error()
    .with_message(error.to_string())
    .with_labels(primary.into_iter().chain(secondary).collect())
}

/// Convert the first source range for one key into an optional label.
fn key_label(style: LabelStyle, key: &Key, message: &str) -> Result<Option<Label<()>>, CliError> {
  key
    .text_ranges()
    .next()
    .map(|text_range| std_range(text_range).map(|host_range| Label::new(style, (), host_range).with_message(message)))
    .transpose()
}

/// Convert a Rowan text range into host-sized diagnostic offsets.
fn std_range(range: TextRange) -> Result<Range<usize>, CliError> {
  let start_offset = u32::from(range.start());
  let end_offset = u32::from(range.end());
  let start = usize::try_from(start_offset).map_err(|source| CliError::CoordinateOverflow {
    offset: start_offset,
    source,
  })?;
  let end = usize::try_from(end_offset).map_err(|source| CliError::CoordinateOverflow {
    offset: end_offset,
    source,
  })?;
  Ok(start..end)
}

#[cfg(test)]
mod tests {
  use std::fmt::Debug;
  #[cfg(feature = "lint")]
  use std::iter::empty;
  use std::slice::from_ref;
  use std::string::FromUtf8Error;

  use codespan_reporting::diagnostic::Diagnostic;
  use codespan_reporting::diagnostic::LabelStyle;
  use codespan_reporting::files;
  use codespan_reporting::files::SimpleFile;
  use strict_test_support::PredicateFailure;
  use strict_test_support::ensure_that;
  use taplo::dom;
  use taplo::parser;
  use taplo::parser::Parse;
  use taplo::parser::ParseFailure;
  #[cfg(feature = "lint")]
  use taplo::rowan::TextRange;
  #[cfg(feature = "lint")]
  use taplo::rowan::TextSize;
  use taplo::syntax::SyntaxElement;
  use thiserror::Error;

  use super::dom_error_diagnostic;
  #[cfg(feature = "lint")]
  use super::message_diagnostics;
  use super::parse_error_diagnostics;
  use super::render_diagnostics;
  #[cfg(feature = "lint")]
  use super::schema_error_diagnostics;
  use crate::CliError;

  /// ANSI control-sequence prefix expected only from colored rendering.
  const ESC: &str = "\u{1b}[";

  /// Native failures at the byte-rendering and text-decoding boundaries.
  #[derive(Debug, Error)]
  enum RenderingError {
    /// Codespan rendering failed.
    #[error(transparent)]
    Render(#[from] files::Error),
    /// Rendered bytes could not be decoded as UTF-8.
    #[error(transparent)]
    Utf8(#[from] FromUtf8Error),
  }

  /// Render complete diagnostics through the public byte boundary.
  fn render(source: &str, diagnostics: &[Diagnostic<()>], colored: bool) -> Result<String, RenderingError> {
    Ok(String::from_utf8(render_diagnostics(
      colored,
      &SimpleFile::new("test.toml", source),
      diagnostics,
    )?)?)
  }

  /// Complete ordered diagnostic collection returned by the CLI mapping boundary.
  type MappedDiagnostics = Result<Vec<Diagnostic<()>>, CliError>;

  /// Complete parse and host-diagnostic mapping observations.
  #[derive(Debug)]
  struct ParseDiagnostics {
    /// Native parser result, including recoverable syntax diagnostics.
    parsed: Result<Parse, ParseFailure>,
    /// Mapping attempted when a tree could be constructed.
    mapped: Option<MappedDiagnostics>,
  }

  /// Parse one fixture and retain both native results.
  fn parse_diagnostics(source: &str) -> ParseDiagnostics {
    let parsed = parser::parse(source);
    let mapped = parsed.as_ref().ok().map(|parse| parse_error_diagnostics(parse.diagnostics()));
    ParseDiagnostics {
      parsed,
      mapped,
    }
  }

  /// Complete parsed syntax diagnostics, DOM owner, and semantic validation result.
  type Validation = (Vec<parser::Diagnostic>, dom::Node, Result<(), Vec<dom::Diagnostic>>);

  /// DOM validation and the selected diagnostic converted for rendering.
  #[derive(Debug)]
  struct DomDiagnostic {
    /// Syntax and semantic evidence owned by the fixture.
    validation: Result<Validation, CliError>,
    /// Selected native semantic diagnostic's host representation.
    mapped:     Option<Result<Diagnostic<()>, CliError>>,
  }

  /// Parse one fixture and expose its syntax root through the CLI's typed failure.
  fn syntax_root(source: &str) -> Result<SyntaxElement, CliError> {
    Ok(parser::parse(source)?.into_syntax()?.into())
  }

  /// Select a semantic diagnostic only from a syntax-clean fixture while retaining the complete
  /// source evidence.
  fn select_dom_diagnostic(source: &str, selected: impl Fn(&dom::Diagnostic) -> bool) -> DomDiagnostic {
    let validation = parser::parse(source).map_err(CliError::from).and_then(|parse| {
      let diagnostics = parse.diagnostics().to_vec();
      let root = parse.into_dom()?;
      let result = root.validate();
      Ok((diagnostics, root, result))
    });
    let mapped = validation
      .as_ref()
      .ok()
      .filter(|observed| observed.0.is_empty())
      .and_then(|observed| observed.2.as_ref().err())
      .and_then(|errors| errors.iter().find(|error| selected(error)))
      .map(dom_error_diagnostic);
    DomDiagnostic {
      validation,
      mapped,
    }
  }

  /// Require a selected structural diagnostic to retain both source labels and its full native
  /// evidence.
  fn ensure_two_label_diagnostic(
    source: &str,
    selected: impl Fn(&dom::Diagnostic) -> bool,
    expected: &str,
  ) -> Result<DomDiagnostic, Box<PredicateFailure<DomDiagnostic>>> {
    ensure_that(
      select_dom_diagnostic(source, selected),
      "the structural diagnostic must retain its header, offender, and requirer labels",
      |actual| {
        actual.validation.as_ref().is_ok_and(|parsed| parsed.0.is_empty())
          && actual.mapped.as_ref().is_some_and(|result| {
            result
              .as_ref()
              .is_ok_and(|diagnostic| diagnostic.message == expected && diagnostic.labels.len() == 2)
          })
      },
    )
    .map_err(Box::new)
  }

  #[test]
  fn parse_errors_map_to_invalid_toml_diagnostics() -> Result<(), impl Debug> {
    ensure_that(
      parse_diagnostics("x = "),
      "parse failures must map to a primary invalid-TOML diagnostic carrying the parser message",
      |actual| {
        let Some(Ok(ref diagnostics)) = actual.mapped else {
          return false;
        };
        let Some(diagnostic) = diagnostics.first() else {
          return false;
        };
        actual.parsed.as_ref().is_ok_and(|parse| !parse.diagnostics().is_empty())
          && diagnostic.message == "invalid TOML"
          && diagnostic
            .labels
            .first()
            .is_some_and(|label| label.style == LabelStyle::Primary && !label.message.is_empty())
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  #[test]
  fn clean_source_yields_no_parse_diagnostics() -> Result<(), impl Debug> {
    ensure_that(
      parse_diagnostics("x = 1\n"),
      "clean source must retain an empty parser and host diagnostic collection",
      |actual| {
        actual.parsed.as_ref().is_ok_and(|parse| parse.diagnostics().is_empty())
          && actual
            .mapped
            .as_ref()
            .is_some_and(|result| result.as_ref().is_ok_and(Vec::is_empty))
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  #[test]
  fn parse_errors_with_identical_ranges_dedup_to_one() -> Result<(), impl Debug> {
    let parsed = parser::parse("x = ");
    let errors = parsed
      .as_ref()
      .ok()
      .and_then(|parse| parse.diagnostics().first())
      .map(|error| [*error; 2]);
    let mapped = errors.as_ref().map(|diagnostics| parse_error_diagnostics(diagnostics));
    ensure_that(
      (parsed, errors, mapped),
      "identical parser ranges must produce exactly one diagnostic",
      |actual| {
        actual
          .2
          .as_ref()
          .is_some_and(|result| result.as_ref().is_ok_and(|diagnostics| diagnostics.len() == 1))
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  #[test]
  fn parse_errors_with_distinct_ranges_stay_separate() -> Result<(), impl Debug> {
    let parsed = parser::parse("x = @\ny = $\n");
    let errors = parsed.as_ref().ok().and_then(|parse| {
      parse.diagnostics().first().and_then(|first| {
        parse
          .diagnostics()
          .iter()
          .find(|error| error.range() != first.range())
          .map(|second| [*first, *second])
      })
    });
    let mapped = errors.as_ref().map(|diagnostics| parse_error_diagnostics(diagnostics));
    ensure_that(
      (parsed, errors, mapped),
      "distinct parser ranges must remain two separate diagnostics",
      |actual| {
        actual
          .2
          .as_ref()
          .is_some_and(|result| result.as_ref().is_ok_and(|diagnostics| diagnostics.len() == 2))
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  #[test]
  fn colored_rendering_emits_ansi_styles() -> Result<(), impl Debug> {
    let diagnostics = parse_diagnostics("x = ");
    let rendered = diagnostics
      .mapped
      .as_ref()
      .and_then(|mapped| mapped.as_ref().ok())
      .map(|mapped| render("x = ", mapped, true));
    ensure_that(
      (diagnostics, rendered),
      "colored parse diagnostics must retain their header and ANSI styles",
      |actual| {
        actual.1.as_ref().is_some_and(|result| {
          result
            .as_ref()
            .is_ok_and(|text| text.contains(ESC) && text.contains("invalid TOML"))
        })
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  #[test]
  fn plain_rendering_carries_text_without_ansi_styles() -> Result<(), impl Debug> {
    let diagnostics = parse_diagnostics("x = ");
    let rendered = diagnostics
      .mapped
      .as_ref()
      .and_then(|mapped| mapped.as_ref().ok())
      .map(|mapped| render("x = ", mapped, false));
    ensure_that(
      (diagnostics, rendered),
      "plain parse diagnostics must retain their header without ANSI styles",
      |actual| {
        actual.1.as_ref().is_some_and(|result| {
          result
            .as_ref()
            .is_ok_and(|text| !text.contains(ESC) && text.contains("invalid TOML"))
        })
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  #[test]
  fn conflicting_keys_diagnostic_carries_both_labels() -> Result<(), impl Debug> {
    let observed = select_dom_diagnostic("a = 1\na = 2\n", |diagnostic| {
      matches!(diagnostic, dom::Diagnostic::ConflictingKeys { .. })
    });
    ensure_that(observed, "conflicting keys must retain both labeled occurrences in primary-then-secondary order", |actual| {
    actual.mapped.as_ref().is_some_and(|result| result.as_ref().is_ok_and(|diagnostic| diagnostic.message == "conflicting keys"
      && matches!(diagnostic.labels.as_slice(), [primary, secondary] if primary.style == LabelStyle::Primary && secondary.style == LabelStyle::Secondary)))
  }).map(drop).map_err(Box::new)
  }

  #[test]
  fn conflicting_keys_render_names_file_line_and_roles() -> Result<(), impl Debug> {
    let source = "a = 1\na = 2\n";
    let observed = select_dom_diagnostic(source, |diagnostic| matches!(diagnostic, dom::Diagnostic::ConflictingKeys { .. }));
    let rendered = observed
      .mapped
      .as_ref()
      .and_then(|result| result.as_ref().ok())
      .map(|diagnostic| render(source, from_ref(diagnostic), false));
    ensure_that(
      (observed, rendered),
      "conflicting-key rendering must retain the header, file line, both roles, and plain presentation",
      |actual| {
        let Some(Ok(ref text)) = actual.1 else {
          return false;
        };
        ["conflicting keys", "test.toml:2:", "duplicate key", "duplicate found here"]
          .iter()
          .all(|part| text.contains(part))
          && !text.contains(ESC)
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  #[test]
  fn expected_table_diagnostic_labels_offender_and_requirer() -> Result<(), impl Debug> {
    ensure_two_label_diagnostic(
      "a = 1\n[a.b]\n",
      |diagnostic| matches!(diagnostic, dom::Diagnostic::ExpectedTable { .. }),
      "expected table",
    )
    .map(drop)
  }

  #[test]
  fn expected_array_of_tables_diagnostic_labels_offender_and_requirer() -> Result<(), impl Debug> {
    ensure_two_label_diagnostic(
      "a = 1\n[[a]]\n",
      |diagnostic| matches!(diagnostic, dom::Diagnostic::ExpectedArrayOfTables { .. }),
      "expected array of tables",
    )
    .map(drop)
  }

  #[test]
  fn unexpected_syntax_renders_instead_of_panicking() -> Result<(), impl Debug> {
    let parsed = syntax_root("a = 1").map(|syntax| dom::Diagnostic::UnexpectedSyntax {
      syntax,
    });
    let mapped = parsed.as_ref().ok().map(dom_error_diagnostic);
    let rendered = mapped
      .as_ref()
      .and_then(|result| result.as_ref().ok())
      .map(|diagnostic| render("a = 1", from_ref(diagnostic), false));
    ensure_that(
      (parsed, mapped, rendered),
      "unexpected syntax must retain its single source label and render its diagnostic header",
      |actual| {
        actual.1.as_ref().is_some_and(|result| {
          result
            .as_ref()
            .is_ok_and(|diagnostic| diagnostic.message == "unexpected syntax" && diagnostic.labels.len() == 1)
        }) && actual
          .2
          .as_ref()
          .is_some_and(|result| result.as_ref().is_ok_and(|text| text.contains("unexpected syntax")))
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  #[test]
  fn invalid_escape_sequence_diagnostic_labels_the_string() -> Result<(), impl Debug> {
    let parsed = syntax_root("a = 1").map(|string| dom::Diagnostic::InvalidEscapeSequence {
      string,
    });
    let mapped = parsed.as_ref().ok().map(dom_error_diagnostic);
    ensure_that(
      (parsed, mapped),
      "invalid escapes must retain their diagnostic message and offending string label",
      |actual| {
        actual.1.as_ref().is_some_and(|result| {
          result
            .as_ref()
            .is_ok_and(|diagnostic| diagnostic.message == "the string contains invalid escape sequence(s)" && diagnostic.labels.len() == 1)
        })
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  #[test]
  fn syntaxless_keys_degrade_to_labelless_diagnostic() -> Result<(), impl Debug> {
    use taplo::dom::node::Key;
    let error = dom::Diagnostic::ConflictingKeys {
      key:   Key::new("a"),
      other: Key::new("a"),
    };
    let mapped = dom_error_diagnostic(&error);
    let rendered = mapped
      .as_ref()
      .ok()
      .map(|diagnostic| render("a = 1", from_ref(diagnostic), false));
    ensure_that(
      (error, mapped, rendered),
      "syntaxless keys must retain a renderable conflicting-keys header with no fabricated source labels",
      |actual| {
        actual.1.as_ref().is_ok_and(|diagnostic| diagnostic.labels.is_empty())
          && actual
            .2
            .as_ref()
            .is_some_and(|result| result.as_ref().is_ok_and(|text| text.contains("conflicting keys")))
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  #[cfg(feature = "lint")]
  #[test]
  fn message_diagnostics_yield_one_per_range() -> Result<(), impl Debug> {
    let ranges = [
      TextRange::new(TextSize::from(0), TextSize::from(1)),
      TextRange::new(TextSize::from(2), TextSize::from(3)),
    ];
    let mapped = message_diagnostics("value mismatch", ranges);
    ensure_that(
      (ranges, mapped),
      "message diagnostics must preserve one primary diagnostic per input range",
      |actual| {
        let Ok(ref diagnostics) = actual.1 else {
          return false;
        };
        diagnostics.len() == actual.0.len()
          && diagnostics.iter().zip([0..1, 2..3]).all(|(diagnostic, expected)| {
            diagnostic.message == "value mismatch"
              && matches!(diagnostic.labels.as_slice(), [label] if label.style == LabelStyle::Primary
                && label.range == expected && label.message == diagnostic.message)
          })
      },
    )
    .map(drop)
    .map_err(Box::new)
  }

  #[cfg(feature = "lint")]
  #[test]
  fn empty_schema_errors_yield_no_diagnostics() -> Result<(), impl Debug> {
    let observed = [message_diagnostics("msg", empty::<TextRange>()), schema_error_diagnostics(&[])];
    ensure_that(
      observed,
      "empty message ranges and schema failures must produce empty diagnostic collections",
      |actual| actual.iter().all(|result| result.as_ref().is_ok_and(Vec::is_empty)),
    )
    .map(drop)
    .map_err(Box::new)
  }
}
