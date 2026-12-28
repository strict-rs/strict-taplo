<!-- Do not edit; generated file. -->

# Repository Guidelines

## Read This First

- This file combines reusable fragments from the branch-tracked `[guidance.source]` in the effective template policy with maintainer overlays from `<consumer-repo>/docs/fragments/**`. The reusable input lives under `<guidance-source-repo>/<fragments-root>/**` in a separate checkout.
- Target filename directories inside the materialized guidance-source repository choose reusable outputs: `<guidance-source-repo>/<fragments-root>/AGENTS.md/*.md` contributes root guidance, `<guidance-source-repo>/<fragments-root>/crates/AGENTS.md/*.md` contributes members-directory guidance, and `<guidance-source-repo>/<fragments-root>/stask/AGENTS.md/*.md` contributes local-extension guidance. A consuming repository is not expected to contain a reusable `fragments/` directory.
- Reusable files inside `<guidance-source-repo>/<fragments-root>/<target-file>/**` use `<order>-<name>.md`. Target-local files inside `<consumer-repo>/docs/fragments/<target-file>/**` use `o<order>-<name>.md` for the dynamic tail or `s<slot>-o<order>-<name>.md` for explicit insertion after a reusable slot.
- Author target-local overlays against the composed output. Do not repeat reusable policy, ecosystem ownership, workflow rules, or cross-repository architecture in `<consumer-repo>/docs/fragments/**`.
- Edit the owning input in either `<guidance-source-repo>/<fragments-root>/**` or `<consumer-repo>/docs/fragments/**`, then regenerate in the consumer. Never hand-edit generated `AGENTS.md`, `README.md`, or nested generated Markdown.
- Standard `just` recipes are thin dispatchers to the installed `template` executable. Only repository-specific `just x <name>` extensions compile the local guarded `stask`.
- Lint, panic-free, coverage, mutation, generated-output, and ownership rules are design constraints. Do not weaken them or invent coverage-only scaffolding to clear a gate.

## Repository Mode and Ownership

This repository is a Rust workspace rooted at `Cargo.toml` and a consumer of the branch declared by `[template.source]` in the exact repository-root file `template.config.toml`. Workspace member placement comes from `[ecosystems.cargo.layout]`; the template default is `crates/<name>/`. CI is defined in `.github/workflows/ci.yml`, while shared policy files include `clippy.toml`, `rustfmt.toml`, `deny.toml`, `dupes.toml`, and `rust-toolchain.toml`.

- **Template-maintainer mode:** when a task explicitly changes shared template policy, installed automation, generated-document machinery, or managed artifacts, work in the owning `template-rs`, `rust-template`, or `agents-md-rs` repository rather than forking the behavior locally.
- **Product-repository mode:** otherwise, the repository's workspace crates and product content are the deliverables. Treat template machinery as support and use declared deviations or repository-specific extensions for genuine local differences.
- **Policy ownership.** `template.config.toml` selects the template and owns repository preferences, opt-outs, and deviations. The selected template publishes shared guidance, gates, artifact contracts, managed children, and plugins in `template-policy.toml`. In `strict-ecosystem.toml`, `repositories` records package availability by owner and stage, `distribution` selects sources for a consuming package's published dependencies, and `allowances` governs duplicate versions. Preserve the selected template branch independently of package sources.
- **Generated outputs.** Each active workspace writes reports under its own `cov/`. Badges live under `badges/`. Snapshots and compile diagnostics live beside the tests that own them. The baseline lint references are `template-lint.toml` and `template-clippy.toml`.
- **Dependencies.** Declare shared product dependencies in `[workspace.dependencies]` and use `.workspace = true` in members. Keep direct dependencies within the checkout on relative paths across workspace boundaries. Each populated Cargo root owns its patches, `Cargo.lock`, and `clippy.toml`. Run Cargo at the ordinary lockfile path for resolution, checks, and publication. Never redirect it to an alternate lockfile, including during bootstrap. Commit each product, private runner, and auxiliary workspace lock with its owner. Preserve an existing ignore only when the integrated upstream revision ignores that same path. Keep tracked locks tracked. An empty virtual product workspace has no lockfile.

## Visibility and Reachability Are Contracts

- Treat an apparently unused item as an ownership question first. Check crate façades, downstream crates, installed command registration, extension registries, generated providers, tests, examples, fragment guidance, and known external consumers before changing visibility or deleting it.
- Local source reachability alone is not enough to retire a deliberate public API, but `pub` is not a permanent exemption from dead-code review. Every exported item must have a verified consumer contract, supported extension seam, or documented integration role.
- Remove definite reset residue once its replacement and consumers are established. Do not leave obsolete aliases, re-export preludes, disconnected modules, mirrored standard commands, or stale error variants behind after a refactor.
- When public documentation links an internal item, resolve the underlying ownership boundary: make a genuine consumer contract public with all signature types, or keep the implementation private and document the public façade.
- Verify visibility changes with the full documentation and lint gates when command execution is authorized.

## Architecture: Installed Workflows and Local Extensions

The installed `template` executable is the sole standard command surface. The root `justfile` is the stable repository-facing index.

Reusable behavior belongs to the crate that owns its domain:

- `template-core` owns generic command, process, filesystem, repository-path, Git, output, temporary-workspace, hook, and runner capabilities.
- `template-schema` owns versioned declarations and lossless parsing for `template.config.toml`. Use the shared Taplo validation and typed TOML decoding in `template_schema::toml` from Template `0.18` onward. On the `0.17` line, the same capability lives in `template_core::toml`.
- `template-schema-engine` owns interpretation, validation, compatibility, planning, migration, and artifact reconciliation.
- `agentic-plugin` owns marketplace JSON and discovery-link mechanics; `template-docs-engine` owns Markdown discovery, migration, rendering, and generation.
- `template-cargo` owns ordinary Rust/Cargo developer workflows against already-converged files; `template-repo-analyzer` owns read-only facts and reports.
- `template-lifecycle` owns update phase ordering and failure propagation; `template-cli` owns installed parsing, standard composition, and user-facing reporting.
- `template-stask` owns only controlled registration and guarded execution of repository-specific `x` extensions.
- `rust-template` owns concrete Rust template policy and recipes. `<guidance-source-repo>/<fragments-root>/**` owns reusable Rust guidance content (for the standard source, `agents-md-rs/fragments/**`), while `<consumer-repo>/docs/fragments/**` owns only that repository's maintainer overlays.

Never put reusable workflow logic in a consumer `justfile`, shell script, or local `stask`. Add reusable behavior to its owner, expose complete standard behavior through `template-cli`, and keep project-only automation behind `x`.

Treat disconnected modules and command groups as architectural findings, then resolve them completely: reconnect live behavior through the correct façade or remove proven obsolete residue together with its tests, docs, errors, and dependencies. Do not add compatibility wiring or keep ghost APIs merely to silence diagnostics.

## Repository Workflows

Keep recipes, shell snippets, and CI YAML thin. Repository analysis is read-only. `template-cargo` owns Cargo metadata, package selection, and argument forwarding. Preserve the caller's directory when routing paths through recipes and local extensions.

### Template update contract

- Apply the selected branch snapshot without merging its history. Preserve every field of `[template.source]` the caller did not override.
- Validate schema compatibility, repository identity, normalized sources and paths, cross-section policy, and every static plan before target writes.
- Preserve target-owned source, layout, opt-outs, deviations, inactive ecosystems, comments, and unrelated formatting during template-owned adoption.
- Follow upstream formatting by default for maintained forks in both stages, including incognito checkouts. Preserve upstream configuration, including its absence. Use the ecosystem style for those forks only on explicit opt-in. For a fork whose upstream is no longer maintained, default to the ecosystem style.
- For initial releases, check both registry indexes before selecting a dependency source. Only compatible published packages and their required companions can satisfy a caller. An unpublished branch or a legacy `strict` release cannot establish availability. Report a failed lookup without switching registries.
- Select providers at each managed root. Upgrade products use `cargo-upgrade` when available and retain an applicable upstream source for strict-only packages. Strict products and independent runners prefer `cargo-strict` and use `cargo-upgrade` for compatible upgrade-only providers.
- During the registry split, combine each repository's work into one bootstrap commit and release group per stage. Verify each package's prerequisites and resume dependent packages from the same commit. Wait for the full provider group before updating consumers. Only after bootstrap finishes on both registries may each stage combine its remaining changes in one post-bootstrap commit and release group. A private runner or lockfile update alone requires no product release.
- Reusable upgrade libraries retain compatible upstream declarations for external dependencies. Declare fork-specific APIs and coordinated siblings directly. Apply `[distribution.<stage>.<consumer>]` by consuming package and actual dependency name behind any alias. Preserve features, targets, and dependency kinds. A rule alone cannot establish availability.
- Refresh each affected lockfile recursively after static, transition, or legacy-patch changes and again after later dependency or patch changes. Check resolved sources before dynamic reconciliation, managed children, plugins, and guidance. Derive catalog allowances by package presence in each root, even at one version. Review additional duplicates separately.
- Preserve versionless private paths and keep registry coordinates on distributable dependencies. First-party packages publish only to `cargo-strict` unless the maintainer selects another destination. The `just publish` recipe forwards the caller's directory, destination, and package selection.
- Patch each original incoming source at the resolving root. Trace the actual dependencies of the product, private runner, and auxiliary workspaces separately, including inherited Cargo settings. A dependency's patches do not reach its consumers. For a source change, use the normalized package and existing callers to check exchanged types, shared runtimes, and a single provider for each `links` value across optional integrations.
- Use Cargo's verified upload and index confirmation for ordinary releases. Do not create a consumer, download the package again, compare caches, or repeat integrity checks. If delivery is uncertain, reconcile the exact index record before retrying. When inputs conflict, identify which contents changed and how that affects the operation.
- Preserve the previous template source until reconciliation, cleanup, and guidance generation succeed. Retire legacy `[workspace.metadata.config]` and `rust-template.url` inputs only after semantic equivalence and successful migration. Never create a second source authority.
- Keep individual writes atomic and reruns convergent. Clean up every allocated workspace and preserve both errors when an operation and its cleanup fail.

### Managed and generated surfaces

- Use declared target entries, overrides, opt-outs, and deviations for managed files. Keep local edits in managed children. Change shared child declarations in template policy and linked plugin manifests in their own repository.
- Validate all marketplace and discovery links before writing. Preserve unrelated entries and unknown JSON fields, reject unsafe or occupied paths, and converge to a no-op on repeat.
- The template selects the branch-tracked `[guidance.source]`. The target owns `[guidance].regenerate`. A resolved commit records what ran and never replaces the branch selection.
- Before removing duplicate guidance, identify the surviving passage for the same readers. Preserve each distinct condition, exception, example, and rationale. Keep shared rules in reusable fragments and local differences in consumer overlays.

### Gate selection

- Run the full-workspace `just fmt`, `just lint`, and `just test-all` gates for normal code changes. Scoped checks provide diagnostic evidence only.
- Finish all known repairs affecting a check's inputs before rerunning it. Use nightly Rustfmt, respecting a dated nightly pin. Reserve `just ci` for automation and run `just hack` only with explicit authorization.
- Let the caller select compact output for an invocation. Keep persistent Cargo and `uv` commands free of output suppression and frozen resolution defaults. Preserve machine-readable output, progress, and actionable failures on their intended channels.
- Inspect real coverage results for touched files. Fix structural duplication at its owner. Never add filler tests, static exclusions, or ignore files to hide findings.
- Run mutation workflows only with explicit authorization. Keep cfg-aware applicability consistent across local and fleet execution.

## Implementation Constraints

- Follow the workspace formatter and lint policy exactly.
- Prefer descriptive snake_case for modules, files, and functions; use CamelCase for types and traits; use SCREAMING_SNAKE_CASE for constants.
- Markdown prose and bullets stay unwrapped; do not hard-wrap `.md` documentation.

### Engineering quality and performance

Choose the most efficient implementation that preserves required behavior, safety, architectural ownership, and failure semantics. Compare algorithmic complexity, peak live memory, allocations, resource lifetimes, and redundant work alongside source structure. When the tradeoff depends on the workload, state what remains uncertain and use representative measurements when authorized.

Use heuristic metrics to direct engineering review. Inspect the decisions within a branch, the cost of each operation, and what repeats as inputs grow. Never add runtime work, unnecessary abstraction, duplicated logic, or weaker guarantees solely to meet a numerical threshold. Preserve hard gates and fix the underlying design when a gate fails.

### Lint policy is absolute

**The workspace lint policies are not adjustable.** When a deny-level lint fires never silence at the call site, never propose downgrading the lint, never relax `Cargo.toml`/`clippy.toml`. If the clean fix is substantially larger than the immediate task, surface that to the user with a concrete proposal; do not paper over it with a shim.

### Look one layer upstream

Diagnostics are symptoms, not architecture. Before fixing a compile warning, Clippy warning, mutation survivor, coverage gap, generated-code lint, or test-fixture lint locally, identify the upstream owner of the shape: generator, macro expansion, parser model, API boundary, feature split, build workflow, or test harness.

- Do not rationalize new `#[allow]` / `#[expect]`, lint-policy changes, static exclusions, generated-output edits, compatibility shims, or non-idiomatic test fixtures because the current stage or command is narrower, the allowance was pre-existing, or the problematic code is generated.
- Code written during any stage must already align with the stricter end-state. If generated code or macro output triggers a lint, refactor the generator or expansion strategy so the generated code is clean.
- When tests need unusual macro or parser input, feed that input as parser data, expansion snapshots, typed compile diagnostics over generated temporary crates, or another non-production harness boundary instead of leaving non-idiomatic compiled tests that require allowances.
- Do not use "input data" or "compile-fail fixture" as an escape hatch. Negative compiler behavior is a valid behavior to test, but checked-in compile-failing Rust source is suspected architectural debt until proven otherwise. Keep a compile-diagnostic `.rs` fixture only when full `rustc` integration is the behavior under test, and normalize or delete incidental non-idiomatic syntax inside those fixtures.
- Preferred loop: identify the upstream owner, refactor there, add positive and negative behavior tests or expansion/workflow snapshots that pin the real contract, then remove the local lint debt.

Common things that fail to compile here but compile elsewhere:

- **`#[allow(...)]` / `#[expect(...)]`** — forbidden in sources, with two narrow exceptions. `#[allow(clippy::single_call_fn, reason = "...")]` is permitted on a function or method where a named helper genuinely improves structure. A first-party platform crate whose complete package-local lint catalog deliberately selects `unsafe_code = "deny"` may attach `#[allow(unsafe_code, reason = "...")]` to one individual unsafe block for one irreducible audited operation; never attach it to a crate, module, type, trait, implementation, function, or method. Both exceptions require a semantically and contextually relevant reason. Fix the underlying issue rather than reaching for either exception when the boundary is not essential.
- **Panic-free everywhere — no test / debug / "production" carve-out.** Every runtime panic vector is forbidden in all code, tests included.
- **No `as` casts** — `as_conversions = "deny"`. Use `From` / `TryFrom` / `u64::try_from(...)`.
- **No raw arithmetic that may overflow** — `arithmetic_side_effects = "deny"` blocks `+` / `-` / `*` on integers. Use `checked_add` / `saturating_sub` / `wrapping_mul` and choose the operation that matches the domain semantics.
- **No `Box<dyn Trait>` / `&dyn Trait`** in most positions — static dispatch via generics / `impl Trait` is preferred (`borrowed_box`, `vec_box`, `redundant_allocation`, etc.).
- **No `async_trait`** — stdlib async-in-trait is stable since 2024 edition.
- **Disallowed identifiers / names / methods / types** are specified in `clippy.toml`.
- **Mod files:** `mod_module_files = "deny"` — use `foo.rs`, not `foo/mod.rs`.
- **Doc requirements:** `missing_docs = "deny"` for every `pub` item, and `missing_docs_in_private_items = "deny"` so private items carry doc comments too; `missing_errors_doc` / `missing_panics_doc` / `missing_safety_doc` for fns. Every fallible `pub fn` needs a `# Errors` section.

### Error model

- Use typed errors via `thiserror`.
- Wrapping third-party errors is fine when the dependency's own error is a real typed error. Reusable crates should keep their own error enums; local `stask` code should map those errors at the adapter boundary so command behavior and diagnostics stay stable.

## Testing Contract

- Keep each test in the source file of the module that it covers, in an inline `#[cfg(test)] mod tests`. Put a test of several modules one level up, in the source file of the module that can reach all of them.
- Use clear test names such as `detects_overflow` or `adds_small_values`.
- Put executable examples in public API docs so `just test-doc` exercises them.
- **Tests are panic-free** (assertion macros, `unwrap`, `expect`, `panic!`, `proptest!` / `prop_assert*` / `prop_assume!`, etc., are all banned). Use the `strict-test-support` `ensure*` helpers and return their concrete typed assertion failures, or compose heterogeneous failures in a test-owned `thiserror` enum. `TestFailure` owns fixture failures; it is not a conversion target for generic assertion failures.
- **Assertions preserve native subjects.** Use `ensure_eq` / `ensure_ne` for native comparisons and `ensure_that` to inspect a complete subject by reference. Success retains the original values; failures retain those same values in `ComparisonFailure` / `PredicateFailure`. `ensure_some` / `ensure_ok` preserve native absence and errors through `OptionFailure` / `ResultFailure`. Reserve `ensure` / `ensure_all` for intrinsically boolean inputs; pass an owned iterator to `ensure_all` and preserve its `CheckBatch` or `CheckBatchFailure`, including accepted checks and the native remainder. Keep richer values, prior observations, and resource owners intact through composed checks. Only the terminal `#[test]` or doctest return adapts completed successful checks to `()` with `.map(drop)`; helpers return their complete typed outcomes and failures.
- **Property tests** declare the strict `proptest` fork directly: build strategies and combinators through `proptest`, then execute them through `proptest::strict::ensure_property`. Use the generic `strict_test_support::ensure*` assertions inside the property closure and preserve their native failures through the runner's typed result contract. The strict runner is deterministically seeded; `just fuzz` reruns the suite with a random seed for an exploratory entropy run.
- **Snapshot tests** temporarily go through `strict_test_support::ensure_snapshot` (`snapbox`'s Result-based `Assert::try_eq` behind the vocabulary), comparing rendered text against committed `tests/snapshots/<name>.snap` files. Refresh stale snapshots with `just snap-update` and review the rewritten files with `git diff`.
- **Compile-diagnostics tests** declare the strict `trybuild` fork directly: create one mutable `trybuild::TestCases`, register both `pass` and `compile_fail` cases, and return its explicit typed `run()` result. Compare compile-fail fixtures against adjacent `.stderr` snapshots and require pass fixtures to compile and run cleanly. Refresh compiler diagnostics with `TRYBUILD=overwrite` and review the rewritten `.stderr` files with `git diff`; keep this signal separate from `SNAPSHOTS` because diagnostics churn with toolchain releases.
- **Macro tests** call the parsing, validation, and expansion of a procedural macro as ordinary functions over `proc_macro2` tokens, with quoted input, in the modules that own those functions. Test the applied macro in the crate that the generated code names. That crate declares `extern crate self as <name>;` so that the generated paths resolve inside it.

### Coverage and test quality

Coverage is a backstop; meaningful behavior tests are the obligation. Every file you create or touch is in scope, including pre-existing gaps in that file. Write positive and negative coverage for every behavior first, then use coverage output to find missed paths.

The numeric target is above 90% on every coverage measure — the `regions`, `functions`, `lines`, and (when the active mode measures them) `branches` columns `just coverage` reports. The workspace `TOTAL` row must clear 90% on every measured column. `just coverage --per-file` also enforces per-file backstops; `just ci` runs both the normal per-file coverage gate and the per-feature union coverage gate where the template exposes them. Those per-file floors are deliberately below the 90% target at demonstrated-achievable thresholds for irreducible artifact gaps, but the design target remains 90%+ for every file.

- **The percentage never justifies these — each one outranks a higher number.** While pushing coverage up you may not:
  - invent test-only machinery (classifier enums, comparison wrappers, discriminant helpers) whose only purpose is to dodge a `matches!` / `if let` dead arm;
  - reformat code solely to move llvm-cov's line attribution (e.g. collapsing a multi-line `ensure(\n …,\n)?` onto one line just to relocate the `?` region);
  - add an assertion that asserts nothing meaningful, or pin an incidental implementation detail, to move the number;
  - delete or weaken a meaningful test to lift a file's percentage;
  - drop or weaken a typed error, a portability guard/skip, or an idiomatic panic-free assertion (`matches!` on a non-`PartialEq` typed error or `bpaf::ParseFailure`, or an exhaustive match forced by the no-`_` `wildcard_enum_match_arm` rule) to make a branch reachable;
  - relax the lint policy, the `dupes.toml` thresholds, or add an `#[allow]`-based coverage exclusion.

Some gaps are irreducible without one of the above: `matches!` / `if let` on non-`PartialEq` types leaves a never-taken arm; code that spawns or `execv`s (the coverage runner spawning `llvm-cov`, the pre-commit-hook bin's `main` + re-exec, the core precommit handoff) cannot instrument itself; deliberate git-availability portability skips leave a dead branch. When a file's only remaining gap is one of these, leave it at the per-file floor and stop — that is exactly what the lower per-file floor exists for. Reach for the clean levers first: exact-value comparisons (`==` on tuples / arrays / `Vec`s, or deriving `PartialEq` on a comparable type) instead of an always-true `matches!`; a tail `ensure(...)` instead of a redundant `ensure(...)?; Ok(())`; extracting a pure decision from an I/O wrapper and testing it directly (the `duplication::classify_exit` / `cyclomatic::evaluate` pattern).
- **Both polarities, every live behavior.** Every supported behavior gets a positive *and* a negative test: what does happen (this input yields this result, this branch is taken, this `Ok` is returned) and what does not (this invalid input is rejected, this guard fires, this `Err` variant is returned). Negative tests are for still-supported behavior, invalid inputs, compatibility contracts, safety boundaries, and regression-prone invariants. They are not a license to preserve tests for deleted features.
- **Mutation applicability is behavior.** When mutation tooling filters cfg-inactive source, build feature matrices, or forwards work into distributed/fleet runners, tests must cover both included and excluded paths using real command/config inputs. Assert that active, unknown, or any-target-active cfg contexts stay in scope, and that source is excluded only when manifest declarations, Cargo config, env rustflags, and target cfg facts make it provably inactive for the run.
- **Do not test ghosts.** When removing any capability or behavior, delete its behavior tests and documentation with it. This applies across product APIs, workflow surfaces, file formats, generated artifacts, dependencies, integrations, commands, flags, and pipelines. Do not add assertions that a removed thing is absent or that a deleted path does not run unless that absence is itself a live user-facing contract, and name that contract in the test. A test that exists only to prove a non-existent thing remains non-existent is fake rigor.
- **No coverage-gaming, no filler.** Each test asserts a real, observable behavioral contract. A test that exercises code only to move the number, asserts nothing meaningful, or pins an incidental implementation detail is worse than no test — it locks in noise and has to be rewritten later. Write the test the behavior deserves and let coverage follow.

## Generated Artifacts and Hooks

- Run the repository's real workflows, preserve unrelated changes, and report generated changes. A dirty worktree does not justify substituting a check-only command.
- Validate and render all guidance targets before writing changed files. Unchanged inputs must produce byte-identical documents. Preserve unrelated content at occupied companion paths.
- Keep ignored reports under `cov/` out of Git. Regenerate the complete badge set and live toolchain references at their owners. Review snapshot and compiler-diagnostic changes.
- Verify explicitly before committing. The installed hook generates configured guidance and stages only the files it changes and changed Template badges in one operation. It skips an empty staging pass, never repeats verification or generates badges, and requires no local coverage reports.
- The hook must fail clearly if the installed executable is unavailable. Never fall back to a local build or legacy `stask`.

## Commit & Pull Request Guidelines

- **Subject:** `type(scope): structural imperative description/summary`. `type` is one of `feat` / `fix` / `refactor` / `docs` / `test` / `build` / `ci` / `perf` / `style` / `revert`; `scope` is required. Append `!` for a breaking change. **`chore` is never valid** — pick the precise type (dep bump → `build`, CI tweak → `ci`, doc edit → `docs`, formatting-only → `style`).
- **Body:** 1 to 5 sections. Each section starts with a plain-text heading line (no `#` markers, no trailing colon, no underline) immediately followed by 3 to 5 bullet list items (no blank line between heading and bullets). Sections are separated from each other by exactly one blank line. No prose paragraphs — bullets only. Do not pad to multiple sections artificially; one section is fine for small changes. Pass the message to `git commit -m` using a quoted heredoc.
- **PRs** should explain the change, note affected crates or tooling, link related issues when relevant, and list the commands you ran (typically `just ci`). Update `README.md` or automation docs when workflow or policy changes.
- **Commit framing:** foreground the repository's product/API behavior when a staged change mixes product changes with template-update fallout. Treat `stask/`, coverage, badges, mutation, duplication, and workflow artifacts as supporting context unless the commit's primary purpose is genuinely template automation. When the template is the product, lead with its policy, installed workflow, update semantics, managed files or generated-document behavior. Put supporting renames, dependency rewiring, lockfile changes and generated fallout in the last section.

## Auto-import

@./Cargo.toml
@./rust-toolchain.toml
@./rustfmt.toml
@./clippy.toml
@./deny.toml
@./dupes.toml
@./justfile
