## Tests, fixtures, benches

- Keep parser examples in `src/parser.rs` and formatting cases in `src/formatter.rs`. Cross-module corpus and property tests belong in `src/lib.rs`.
- Read the packaged `test-data/invalid/` and `test-data/valid/` fixtures in sorted order at runtime. Require both corpora to be nonempty. Each invalid fixture must produce a syntax or semantic diagnostic, and every valid fixture must remain clean.
- Strict property tests execute through `proptest::strict::ensure_property` and cover parse/format/reparse stability, semantic path round trips, and non-overlapping rewrite application.
- Both Criterion targets read `test-data/example.toml` from this crate. Profile `parse-toml` and `toml-dom` at 100 Hz on Unix and keep both registrations on other hosts.
- Run one test: `cargo test -p taplo <name>`.
