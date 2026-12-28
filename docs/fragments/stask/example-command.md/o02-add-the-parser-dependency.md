## Add the parser dependency

Reuse the dependencies in the independent `stask/Cargo.toml` when adding a command beside the TOML, Wasm, JavaScript, and formatting commands. Keep `publish = false` on the runner. Match the `template-core` release used by `template-stask`. Use the same `bpaf` source as `template-core` so the runner accepts the parser's `OptionParser` type. Use `thiserror` for typed registration errors. Check the selected versions on `cargo-strict` before refreshing `stask/Cargo.lock`. The product's stage does not change these sources.

```toml
[dependencies]
bpaf = { version = "0.10.2", registry = "cargo-strict", default-features = false }
template-core = { version = "0.18.0", registry = "cargo-strict" }
template-stask = { version = "0.18.0", registry = "cargo-strict" }
thiserror = { version = "2.1.2", registry = "cargo-strict" }
```
