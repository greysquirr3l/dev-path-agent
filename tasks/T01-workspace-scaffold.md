# T01 — Cargo project, single binary crate, edition 2024, MSRV pin

> **Depends on**: None.

## Goal

A compiling single-crate binary at the repo root with `edition = "2024"`, `rust-version = "1.96"`, and a green preflight. No application code yet — just the crate shell, .gitignore, README stub, and AGENTS.md.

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

- [ ] Single binary crate, edition 2024, rust-version = "1.96"
- [ ] Full nick.md clippy profile in Cargo.toml [lints.clippy] with the deny set
- [ ] Hexagonal layout (domain/ports/adapters/commands) visible in src/ tree
- [ ] Preflight chain fully green on the skeleton
- [ ] Initial git commit made

### Implementation

- `cargo init --name dev-path-agent` (binary crate, edition 2024) at the repo root. Do NOT create a Cargo workspace — this is a single-crate CLI, the minimum practical layout per nick.md. Add `[package] rust-version = "1.96"` so the MSRV-aware resolver (1.84+) picks compatible deps.
- Cargo.toml deps: `clap = { version = "4", features = ["derive"] }`, `thiserror`, `anyhow`, `tempfile`, `wait-timeout`, `plist`, `tracing`, `tracing-subscriber`. Dev-deps: `assert_cmd`, `predicates`, `tracing-test`. Add a `test-support` feature (no extra deps) so the `MockLaunchctl` adapter compiled under `#[cfg(any(test, feature = "test-support"))]` is reachable from integration tests too.
- Add `[lints.clippy]` table in Cargo.toml mirroring the preflight `lint` command: `all = { level = "warn", priority = -1 }`, `pedantic = { level = "warn", priority = -1 }`, `nursery = { level = "warn", priority = -1 }`, `cargo = { level = "warn", priority = -1 }`, `perf = { level = "warn", priority = -1 }`; `unwrap_used = "deny"`, `expect_used = "deny"`, `panic = "deny"`, `indexing_slicing = "deny"`, `cast_ptr_alignment = "deny"`, `suspicious = "deny"`. Plus `[lints.rust] unsafe_code = "deny"` — there is no `unsafe` in this codebase. `[profile.release] strip = true`, `lto = "thin"`, `codegen-units = 1`.
- Internal src/ layout (collapsed hexagonal / DDD-lite, single crate): `src/main.rs` (binary entry), `src/cli.rs` (clap derive, command structs), `src/commands/{run,print,install,uninstall,status}.rs`, `src/domain/{mod.rs, path.rs, error.rs, tier.rs}` (pure: VALUE OBJECTS + tier enum + merge logic), `src/ports/{mod.rs, launchctl.rs, plist.rs, env.rs}` (traits only — consumer-owned), `src/adapters/{mod.rs, system_launchctl.rs, plist_plist_crate.rs, fs.rs}` (concrete impls), `src/logging.rs` (tracing layer). `domain/` has zero `use std::process` and zero `use std::env`; `ports/` has only trait items; `adapters/` is the only place that shells out.
- `.gitignore`: `/target`, `.DS_Store`, `**/Library/LaunchAgents/**`, `*.bak`, `*.tmp`. Stub README.md (one paragraph — the docs task fills it in). Initial commit: `chore: scaffold dev-path-agent crate`.
- One smoke integration test `tests/cli.rs` using `assert_cmd`: `dev-path-agent --help` exits 0 and lists run, print, install, uninstall, status.

### Tests

- `cargo build`, `cargo test`, the full preflight `lint` command, `cargo fmt --all --check`, `cargo audit`, `cargo deny --all-features check` all exit 0.
- `assert_cmd` smoke test passes.
- `grep -rn 'unwrap()\|expect(\|panic!' src/` returns nothing in production code paths (tests may use `#[expect(clippy::unwrap_used, reason = "test-only")]`).
- `grep -rn '/Users/nickcampbell' src/ tests/ Cargo.toml` returns nothing.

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

- [ ] cargo build && cargo test && preflight lint && cargo fmt --all --check && cargo audit && cargo deny --all-features check all exit 0 on a clean checkout
- [ ] Module layout matches the hexagonal hint; domain/ has no std::process or std::env imports

## After Completion

Update PROGRESS.md row for T01 to `[x]`.
Commit: `feat(workspace-scaffold): implement cargo project, single binary crate, edition 2024, msrv pin`
