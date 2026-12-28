## Generated Markdown

Generated Markdown is not composed in this crate. `template docs gen` materializes the `[guidance.source]` branch, discovers `<guidance-source-repo>/<fragments-root>/**`, overlays optional `<consumer-repo>/docs/fragments/**`, validates and renders the complete plan, writes changed targets atomically, and cleans the temporary checkout.

Edit `docs/fragments/stask/AGENTS.md/*.md` and `docs/fragments/stask/README.md/*.md` relative to the repository being maintained. Then run `just gen-md`. Use `just migrate-md <PATH>` to split existing maintained Markdown into target-local fragment inputs.
