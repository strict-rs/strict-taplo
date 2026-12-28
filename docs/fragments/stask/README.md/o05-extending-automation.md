## Extending Automation

Keep `just x toml-conformance`, `just x wasm-matrix`, `just x js-build`, and `just x taplo-self-format` registered together. Use each command’s `-- --help` for its arguments.

Add a local command with `template_stask::extension_command(...)`, assemble unique nested commands with `template_stask::registry(...)`, and dispatch into a consumer-owned enum and handler. Do not add a standard installed command set or move reusable behavior into this local crate.

Changes needed by more than one repository belong in the capability-owning `template-rs` crate and are exposed through `template-cli` when they are standard commands.
