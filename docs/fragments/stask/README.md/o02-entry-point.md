## Entry Point

Invoke repository extensions as `just x <name>`. The `RunnerMode::Stask` guard rejects direct unguarded execution unless `STASK_VIA_JUST=1` or `CI` is present.

Installed commands use the independent `RunnerMode::Installed` identity and may be invoked directly as `template <command>`. Installed color policy uses `TEMPLATE_COLOR`; extension-runner color policy uses `STASK_COLOR`; both may fall back to `CARGO_TERM_COLOR`.
