<!-- Do not edit; generated file. -->

## Parser and language server

Logos tokenizes the input and Rowan stores the lossless syntax tree. The parser is fallible and non-recursive, the source-preserving DOM is frozen and `Send + Sync`, and source formatting and rendering expose typed failures.

The language server has separate runtime contracts: native execution uses `ConcurrentServer` with `Arc` snapshots and `Send` request futures, while WebAssembly uses `LocalServer` with `Rc` ownership and local futures. Both share protocol lifecycle, ordered mutation barriers, immutable generation-checked snapshots, schema interpretation, and diagnostic behavior.

Repository-owned `just x` extensions run TOML 1.1 conformance, the complete Wasm feature matrix, JavaScript wrapper builds, and Taplo self-formatting. See the [`0.16` API guide](docs/migrations/0.16.md) and the [`0.17` lexer error migration](docs/migrations/0.17.md).
