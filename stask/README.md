<!-- Do not edit; generated file. -->

# stask

This crate is the consumer-compiled repository-specific extension seam. It exposes only the guarded `x` router; every standard repository workflow is provided by the installed `template` binary and reached through the root `justfile`.

`template-stask` tests the shared runner. This crate tests registration and dispatch of the repository commands.

## Entry Point

Invoke repository extensions as `just x <name>`. The `RunnerMode::Stask` guard rejects direct unguarded execution unless `STASK_VIA_JUST=1` or `CI` is present.

Installed commands use the independent `RunnerMode::Installed` identity and may be invoked directly as `template <command>`. Installed color policy uses `TEMPLATE_COLOR`; extension-runner color policy uses `STASK_COLOR`; both may fall back to `CARGO_TERM_COLOR`.

## Generated Markdown

Generated Markdown is not composed in this crate. `template docs gen` materializes the `[guidance.source]` branch, discovers `<guidance-source-repo>/<fragments-root>/**`, overlays optional `<consumer-repo>/docs/fragments/**`, validates and renders the complete plan, writes changed targets atomically, and cleans the temporary checkout.

Edit `docs/fragments/stask/AGENTS.md/*.md` and `docs/fragments/stask/README.md/*.md` relative to the repository being maintained. Then run `just gen-md`. Use `just migrate-md <PATH>` to split existing maintained Markdown into target-local fragment inputs.

## Source Map

```text
stask/
|-- Cargo.toml          # private workspace, runner dependencies, patches, and lints
|-- Cargo.lock          # resolved runner graph
|-- clippy.toml         # runner lint baseline and graph-specific allowances
|-- README.md           # generated from branch guidance plus local overlays
|-- AGENTS.md           # generated maintainer guidance
`-- src/
    |-- lib.rs          # local registry composition
    |-- main.rs         # thin call to stask::run()
    `-- extensions.rs   # repository-specific just-x registry
```

## Extending Automation

Keep `just x toml-conformance`, `just x wasm-matrix`, `just x js-build`, and `just x taplo-self-format` registered together. Use each command’s `-- --help` for its arguments.

Add a local command with `template_stask::extension_command(...)`, assemble unique nested commands with `template_stask::registry(...)`, and dispatch into a consumer-owned enum and handler. Do not add a standard installed command set or move reusable behavior into this local crate.

Changes needed by more than one repository belong in the capability-owning `template-rs` crate and are exposed through `template-cli` when they are standard commands.

## Workspace Setup

The root `justfile` dispatches standard workflows to the installed `template` executable. `just x` selects `stask/Cargo.toml` and compiles the private runner against a published `template-stask`. Declare extension dependencies directly in that manifest. When a handler uses `template-core`, select the same release and registry as the runner. Refresh and commit `stask/Cargo.lock` with the manifest.

Run `just init` once to install developer tools and the `template precommit` hook launcher.
