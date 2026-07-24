# T05 — src/domain/error.rs — DomainError enum via thiserror

> **Depends on**: T-workspace-scaffold.

## Goal

The single domain error type. All other domain functions return `Result<_, DomainError>`. No `std::process`, no `std::env`, no I/O of any kind.

## Project Context

- Project: `dev-path-agent` — A Rust command-line tool and macOS user LaunchAgent that computes the user's
full development PATH (Homebrew, Rust/cargo, Go, Python/pyenv, Node/nodenv,
Bun, pnpm, .NET, Swift/swiftly, Android SDK, gcloud, Docker/OrbStack, TeX,
GPG, etc.) and publishes it to the launchd user session via
`launchctl setenv PATH`, so GUI applications launched from Finder/Dock inherit
the same PATH as a login shell.

PATH is computed in three fail-safe tiers: login-shell capture (with a hard
timeout and strict validation) → curated existence-filtered candidate list →
hardcoded safe fallback. The curated tier also dynamically discovers keg-only
Homebrew formulae (via the var/homebrew/linked marker directory, no subprocess)
so every brew-installed tool resolves without hardcoding formula names. The
`run` subcommand that launchd invokes always publishes something sane and
always exits 0.

The binary also installs itself: `install` renders the embedded plist template,
places files atomically, loads the agent with modern launchctl subcommands
(bootstrap/bootout/kickstart), verifies via `launchctl getenv PATH`, and rolls
back on failure. All launchctl interaction goes through a port trait that lives
with the consumer (the `run`/`install`/`uninstall`/`status` commands), not in
the adapter module — the consumer-owned port pattern from nick.md.

This is a single-crate binary, not a Cargo workspace. There is no `./crates/`
directory on purpose: the surface is one binary, the domain logic is small
enough that a `src/` tree at the repo root is the minimum practical layout per
nick.md. The internal layout still follows collapsed hexagonal / DDD-lite
(distinct `domain/`, `ports/`, `adapters/`, `application/` modules inside `src/`)
even though they share one crate — the symmetry is deliberate so a future
extraction into a `dev-path-core` library crate stays mechanical.

- Language: rust
- Architecture: modular

### Architecture: Modular

- Each module is self-contained with its own models, handlers, and storage
- Modules communicate through well-defined public interfaces
- Shared code goes in a `common/` or `shared/` module
- Prefer module-level encapsulation over cross-cutting layers

## Strategy: GSD (Get Stuff Done)

### Must-Haves

- [ ] Single DomainError type with all four variants
- [ ] thiserror-derived, no hand-rolled `impl Error`
- [ ] No I/O or env reads in the module
- [ ] Send + Sync + 'static

### Implementation

- Define `#[derive(Debug, thiserror::Error)] pub enum DomainError` with variants: `InvalidPathEntry { entry: String, reason: &'static str }` (caller passed a path that fails the builder's allow-list regex), `TierDegradation { from: Tier, to: Tier, reason: String }` (a runtime fallback happened, logged at WARN), `SanityCheckFailed { path_summary: String }` (the final PATH string for publication failed `/usr/bin` containment — fatal, but returns 0 from the run command after publishing the safe fallback), `MergeConflict { duplicate: String, sources: (Tier, Tier) }` (the merge logic detected the same entry present with conflicting sources — unwinnable, return Err).
- Each variant carries enough context to be useful in a `tracing` event but never includes the full PATH string (privacy: paths can leak project names). `Display` impls are short, one line each. `source()` is preserved through `#[from]` where appropriate.
- No `pub use` re-exports from outside `domain/`; this is the leaf error type and downstream layers add context via `anyhow::Error`.
- Provide a small `impl DomainError { pub fn category(&self) -> ErrorCategory }` returning one of `Configuration`, `Runtime`, `Invariant`, `External`. The CLI maps `Configuration` → exit 2, `Runtime` → exit 0 with logged warning (dev-path-agent is fail-safe), `Invariant` → exit 1, `External` → exit 0 with logged warning. (This is the boundary where domain errors get converted to exit codes — but the actual conversion lives in `commands/`, not here.)
- Unit tests for each variant's `Display` output (avoid `format!` panics by using `to_string()` on `&self`).

### Tests

- Each variant's Display is non-empty and < 140 chars.
- `category()` returns the right value for each variant.
- Trait `Send + Sync + 'static` is satisfied (crosses thread boundaries via tracing).

## Task kind: Infrastructure

This task creates or modifies CI/CD pipelines, deployment configs, container files, or build tooling.

Infrastructure rules:

- Config changes must be idempotent — safe to re-apply without side effects
- Lint workflow/config files (`actionlint`, `yamllint`, or equivalent) if tooling is available
- Verify the change in a branch or dry-run mode before finalising
- Document the deploy/run procedure in a README, RUNBOOK, or inline comment

## File Structure (Anti-Godfile)

- Keep each changed file focused on one primary responsibility.
- If this task introduces a new concern, create a focused module/file instead of extending an unrelated catch-all file.
- Do not expand `utils`, `helpers`, or `common` into multi-purpose dumping grounds.
- If a file is already overloaded, extract cohesive pieces before adding new behavior.

## Housekeeping: TODO / FIXME Sweep

Before running preflight, scan all files you created or modified in this task for
`TODO`, `FIXME`, `HACK`, `XXX`, and similar markers.

- **Resolve** any that fall within the scope of this task's goal.
- **Leave in place** any that reference work belonging to a later task or phase — but ensure they include a task reference (e.g. `// TODO(T07): wire up auth adapter`).
- **Remove** any placeholder markers that are no longer relevant after your implementation.

If none are found, move on.

## Preflight

```bash
cargo build --workspace && cargo test --workspace && cargo clippy --workspace --all-targets -- -W clippy::all -W clippy::pedantic -W clippy::nursery -W clippy::cargo -W clippy::perf -A clippy::module_name_repetitions -A clippy::must_use_candidate -A clippy::missing_errors_doc -A clippy::missing_panics_doc -A clippy::struct_excessive_bools -A clippy::multiple_crate_versions -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic -D clippy::indexing_slicing -D clippy::cast_ptr_alignment -D clippy::suspicious -D warnings && cargo audit
```

## Exit Criteria

- [ ] All code compiles without errors or warnings
- [ ] All tests pass
- [ ] Linter passes with no warnings
- [ ] `cargo audit` reports no vulnerabilities
- [ ] Implementation matches the goal described above
- [ ] No unresolved TODO/FIXME/HACK markers that belong to this task's scope

- [ ] Every variant has a non-trivial Display message
- [ ] grep confirms no use std::process and no use std::env in src/domain/error.rs

## After Completion

Update PROGRESS.md row for T05 to `[x]`.
Commit: `feat(domain-error): implement src/domain/error.rs — domainerror enum via thiserror`
