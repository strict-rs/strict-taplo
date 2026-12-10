//! Native Taplo CLI process boundary.

use std::io;
use std::io::Write;
use std::process::ExitCode;

use clap::Parser as _;
use taplo_cli::CliError;
use taplo_cli::LocalCommandFuture;
use taplo_cli::Taplo;
use taplo_cli::args::Colors;
use taplo_cli::args::TaploArgs;
use taplo_common::environment::native::NativeEnvironment;
use taplo_common::log::setup_stderr_logging;
use tracing::Instrument as _;

#[tokio::main]
async fn main() -> ExitCode {
  match run().await {
    Ok(()) => ExitCode::SUCCESS,
    Err(error) => {
      if let Err(render_error) = write_cli_error(&mut io::stderr().lock(), &error) {
        tracing::error!(%render_error, "failed to render CLI error");
      }
      ExitCode::FAILURE
    }
  }
}

/// Render one typed CLI failure at the native binary boundary.
#[allow(
  clippy::single_call_fn,
  reason = "This function writes the `error: ` prefix, the message and a newline to any writer. The binary's tests pass an in-memory \
            writer and a rejecting writer to it."
)]
fn write_cli_error(writer: &mut impl Write, error: &CliError) -> io::Result<()> {
  writer.write_all(b"error: ")?;
  writer.write_all(error.to_string().as_bytes())?;
  writer.write_all(b"\n")
}

/// Parse, initialize, and execute one native CLI invocation.
#[allow(
  clippy::single_call_fn,
  reason = "This function owns argument parsing, logging setup and command execution for one invocation. `main` maps its result to the \
            exit code."
)]
fn run() -> LocalCommandFuture<'static, Result<(), CliError>> {
  Box::pin(async {
    let cli = TaploArgs::parse();
    let environment = NativeEnvironment::new()?;
    setup_stderr_logging(&environment, cli.log_spans, cli.verbose, match cli.colors {
      Colors::Auto => None,
      Colors::Always => Some(true),
      Colors::Never => Some(false),
    })?;

    Taplo::new(environment)?
      .execute(cli)
      .instrument(tracing::info_span!("taplo"))
      .await
  })
}

#[cfg(test)]
mod tests {
  use std::io;
  use std::io::Write;

  use strict_test_support::PredicateFailure;
  use strict_test_support::ensure_that;
  use taplo_cli::CliError;
  use taplo_cli::CliFailure;

  use super::write_cli_error;

  /// Complete typed error, write result, and bytes observed at the binary boundary.
  type ErrorRendering = (CliError, io::Result<()>, Vec<u8>);

  /// Complete typed error and the write result returned by a rejecting writer.
  type RejectedRendering = (CliError, io::Result<()>);

  /// Writer that rejects every byte sequence.
  struct RejectingWriter;

  impl Write for RejectingWriter {
    fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
      Err(io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
      Ok(())
    }
  }

  #[test]
  fn typed_cli_errors_render_with_a_stable_boundary_prefix() -> Result<(), Box<PredicateFailure<ErrorRendering>>> {
    let mut output = Vec::new();
    let error = CliError::from(CliFailure::NoQueryMatches);
    let written = write_cli_error(&mut output, &error);
    let accepted = ensure_that(
      (error, written, output),
      "the in-memory CLI writer must accept the rendered error",
      |rendering| rendering.1.is_ok(),
    )
    .map_err(Box::new)?;
    ensure_that(
      accepted,
      "the binary boundary must preserve the typed error and stable prefix",
      |rendering| rendering.2 == b"error: the query matched no values\n",
    )
    .map(drop)
    .map_err(Box::new)
  }

  #[test]
  fn cli_error_rendering_propagates_writer_failure() -> Result<(), Box<PredicateFailure<RejectedRendering>>> {
    let error = CliError::from(CliFailure::NoQueryMatches);
    let written = write_cli_error(&mut RejectingWriter, &error);
    ensure_that(
      (error, written),
      "the binary boundary must not hide an output failure",
      |rendering| {
        rendering
          .1
          .as_ref()
          .is_err_and(|failure| failure.kind() == io::ErrorKind::BrokenPipe)
      },
    )
    .map(drop)
    .map_err(Box::new)
  }
}
