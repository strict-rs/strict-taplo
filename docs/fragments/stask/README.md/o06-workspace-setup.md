## Workspace Setup

The root `justfile` dispatches standard workflows to the installed `template` executable. `just x` selects `stask/Cargo.toml` and compiles the private runner against a published `template-stask`. Declare extension dependencies directly in that manifest. When a handler uses `template-core`, select the same release and registry as the runner. Refresh and commit `stask/Cargo.lock` with the manifest.

Run `just init` once to install developer tools and the `template precommit` hook launcher.
