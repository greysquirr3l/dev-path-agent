# T02 — AGENTS.md — explicit, project-scoped agent instructions

> **Depends on**: T-workspace-scaffold.

## Goal

An `AGENTS.md` at the repo root that pulls in nick.md's preferences, names the dev-path-agent-specific deviations (single-crate instead of `./crates/`, no `./crates/dev-path-agent/` subfolder), and gives the consumer-owned port pattern concretely.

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

- [ ] AGENTS.md present at repo root
- [ ] Architecture section explicitly justifies the single-crate deviation
- [ ] Consumer-owned port pattern documented with a code example
- [ ] Reference materials listed by filename

### Implementation

- Sections: Project purpose (one-paragraph, the elevator pitch); Architecture (single binary crate, hexagonal layout inside src/, the consumer-owned port pattern with a code example); Build and test (`cargo build`, `cargo test`, `cargo clippy --workspace --all-targets -- -D warnings -W clippy::pedantic -W clippy::nursery -W clippy::cargo -W clippy::perf` — the full preflight lint); Conventions (no .unwrap/.expect in production, thiserror in domain/ports/adapters, anyhow in main.rs/commands, tracing for structured logs, atomic file writes via NamedTempFile + persist, idempotent operations); Reference materials (list rust-catchup-1.78-1.96.0.md and rust-counterintuitive-patterns.md as read-only pattern sources, never vendored as deps).
- Reference the AGENTS.md from README.md with a short pointer so future readers find it.
- Keep it terse and factual. No marketing language. The doc is for agents, not for marketing.

### Tests

- Every command in AGENTS.md is copy-paste runnable (`cargo build`, `cargo test`, the full preflight lint).
- grep confirms AGENTS.md references rust-catchup-1.78-1.96.0.md and rust-counterintuitive-patterns.md by filename.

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

- [ ] AGENTS.md contains all seven sections listed in the hints
- [ ] Every command shown is runnable and matches the preflight config

## After Completion

Update PROGRESS.md row for T02 to `[x]`.
Commit: `feat(agents-md): implement agents.md — explicit, project-scoped agent instructions`
