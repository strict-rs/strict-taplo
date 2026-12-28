<!-- Do not edit; generated file. -->

# Worked `just x` Extension Command

The template ships with an intentionally empty repository-specific extension registry. Standard workflows remain owned by the installed `template` binary; `just x` is the only consumer-compiled command seam.

This example adds `just x release-notes -- --since <REF>` without changing the `justfile`, the installed catalog, or any reusable workflow crate.

## Add the parser dependency

Reuse the dependencies in the independent `stask/Cargo.toml` when adding a command beside the TOML, Wasm, JavaScript, and formatting commands. Keep `publish = false` on the runner. Match the `template-core` release used by `template-stask`. Use the same `bpaf` source as `template-core` so the runner accepts the parser's `OptionParser` type. Use `thiserror` for typed registration errors. Check the selected versions on `cargo-strict` before refreshing `stask/Cargo.lock`. The product's stage does not change these sources.

```toml
[dependencies]
bpaf = { version = "0.10.2", registry = "cargo-strict", default-features = false }
template-core = { version = "0.18.0", registry = "cargo-strict" }
template-stask = { version = "0.18.0", registry = "cargo-strict" }
thiserror = { version = "2.1.2", registry = "cargo-strict" }
```

## Register the command

Add the parser, command variant, and handler to the existing registry in `stask/src/extensions.rs`. Keep the existing commands and their tests. The example shows the new command in isolation.

```rust
//! Consumer-owned registry for `just x <name>` commands.

use bpaf::Parser as _;
use bpaf::construct;
use bpaf::long;
use template_core::cli::output::plain;
use template_stask::ExtensionCommandRegistrationError;
use template_stask::ExtensionCommandSet;
use template_stask::RegistryError;

/// Arguments accepted by the release-note extension.
#[derive(Clone, Debug)]
pub struct ReleaseNotes {
  /// Base Git reference to compare against.
  since: String,
}

/// Every repository-specific extension command.
#[derive(Clone, Debug)]
pub enum ProjectCommand {
  /// Generate release notes from Git history.
  ReleaseNotes(ReleaseNotes),
}

/// Registration failures retain the parser or registry that was rejected.
#[derive(Debug, thiserror::Error)]
pub enum RegistrationError {
  /// The release-note parser could not be registered.
  #[error(transparent)]
  Parser(Box<ExtensionCommandRegistrationError<ReleaseNotes, ProjectCommand>>),
  /// The extension router could not be built.
  #[error(transparent)]
  Registry(Box<RegistryError<ProjectCommand>>),
}

/// Build the repository extension registry.
///
/// # Errors
///
/// Returns a typed metadata or duplicate-name error before runner construction.
pub fn commands() -> Result<ExtensionCommandSet, RegistrationError> {
  let since = long("since")
    .help("Base Git reference to compare against")
    .argument::<String>("REF")
    .fallback("HEAD".to_owned());
  let options = construct!(ReleaseNotes {
    since
  })
  .to_options();
  let release_notes = template_stask::extension_command(
    "release-notes",
    "Generate release notes from Git history",
    options,
    ProjectCommand::ReleaseNotes,
  )
  .map_err(|error| RegistrationError::Parser(Box::new(error)))?;

  template_stask::registry(
    "strict-taplo extensions",
    vec![release_notes],
    |command, context| match command {
      ProjectCommand::ReleaseNotes(ReleaseNotes {
        since,
      }) => context.stdout(&plain(format!(
        "building release notes since {since} from {}",
        context.invocation_dir().display()
      ))),
    },
  )
  .map_err(RegistrationError::Registry)
}
```

## Run the extension

The existing recipe forwards the directory from which `just` was invoked and places extension-owned dashed options after the passthrough separator:

```bash
just x release-notes -- --since v1.2.0
```

Per-command help and parser failures use the shared `bpaf` renderer:

```bash
just x release-notes -- --help
```

Direct `stask` invocation remains guarded. Use `just x` locally; CI may invoke the extension runner with its existing `CI` signal.
