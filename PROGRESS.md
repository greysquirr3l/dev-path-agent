# dev-path-agent — Implementation Progress

> Orchestrator reads this file at the start of each loop iteration.
> Subagents update this file after completing a task.

## Status Legend

- `[ ]` — Not started
- `[~]` — In progress (claimed by a subagent)
- `[x]` — Completed
- `[!]` — Blocked / needs human input

---

## Phase 1 — Repository foundations

| Task | Status | Notes |
|---|---|---|
| T01 — Cargo project, single binary crate, edition 2024, MSRV pin | `[x]` | Cargo.toml + hexagonal src/ skeleton, full nick.md clippy profile, 3/3 tests pass, preflight green |
| T02 — AGENTS.md — explicit, project-scoped agent instructions | `[x]` | 9 sections including Reference materials, single-crate deviation justified, consumer-owned port pattern documented, full preflight lint command listed |
| T03 — deny.toml — advisories, licenses, bans, sources | `[x]` | deny.toml configured for cargo-deny 0.19.9; all four sections (advisories, bans, licenses, sources) pass |
| T04 — GitHub Actions: full preflight on every push, auto-tag + release | `[x]` | ci.yml + auto-tag.yml + release.yml; all actions SHA-pinned; workflow_run pattern wires auto-tag→release per nick.md; least-privilege permissions on every workflow |

---

## Phase 2 — Domain core

> Depends on: Phase 1 all complete

| Task | Status | Notes |
|---|---|---|
| T05 — src/domain/error.rs — DomainError enum via thiserror | `[x]` | Four variants (InvalidPathEntry, TierDegradation, SanityCheckFailed, MergeConflict) + ErrorCategory enum with stable lowercase Display; 4 unit tests pass |
| T06 — src/domain/path.rs — pure PATH builder with curated + extra-paths config | `[x]` | 14-entry curated list as const slice; extra-paths file reader with tilde/comment/blank handling; 9 unit tests cover all 7 test_hints scenarios; build_path is pure (no env/process I/O) |
| T07 — src/domain/tier.rs — Tier enum + merge() function | `[x]` | Tier enum with three variants + lowercase Display contract; merge() is pure (no fs::); select_tier() uses `Option::map_or`; SAFE_FALLBACK_PATH const with /usr/bin invariant; 8 unit tests pass |

---

## Phase 3 — Environment ingestion

> Depends on: Phase 2 all complete

| Task | Status | Notes |
|---|---|---|
| T08 — src/ports/ — consumer-owned port traits (Launchctl, Plist, Env) | `[x]` | Three traits declared consumer-side; MockLaunchctl/MockPlist/MockEnv recording adapters behind `#[cfg(any(test, feature = "test"))]`; 31 unit tests pass; full preflight green |
| T09 — src/adapters/system_env.rs — SystemEnv real impl | `[x]` | 7-method Env trait impl, all env reads in `from_env` only; 9 unit tests with process-wide ENV_LOCK for parallel test runner safety |
| T10 — src/adapters/system_launchctl.rs — SystemLaunchctl real impl | `[x]` | All 7 Launchctl methods implemented; `format_target` helper for gui/uid; per-method stderr capture; 9 tests (2 unit, 7 stub integration) including argv assertion and nonzero-exit error mapping; sole production site of `Command::new("launchctl")` |
| T11 — src/adapters/homebrew.rs — keg-only formula discovery via filesystem | `[x]` | detect_prefix checks /opt/homebrew then /usr/local; discover_keg_only_bins is infallible (returns empty Vec on any FS error); alias dedup by canonical target with unversioned-name preference via alphabetical sort; 8 tests cover linked/keg-only/no-bin-dir/alias-dedup/missing-prefix/missing-opt/merge scenarios |
| T12 — src/adapters/login_capture.rs — login-shell PATH capture with hard timeout | `[x]` | `wait_timeout::ChildExt` for hard timeout, kill+reap on timeout; strict validator rejects multi-line/oversized/disallowed-char/missing-usr_bin output; every failure path is `Ok(None)` + `tracing::warn!(reason=...)`, never `Err`; 9 unit tests incl. sub-5s hung-shell test and tracing WARN assertion |

---

## Phase 4 — Commands

> Depends on: Phase 3 all complete

| Task | Status | Notes |
|---|---|---|
| T13 — src/cli.rs + src/main.rs — clap derive skeleton, env wiring | `[x]` | `main.rs` constructs `SystemEnv`/`SystemLaunchctl` once, threads `&dyn Env`/`&dyn Launchctl` through `Cli::run` into all 5 command stubs; `Plist` deliberately deferred to T17 (marked with `TODO(T17)`); fixed a real clap-derive bug where `default_value_t` on `dry_run: bool` broke both the bare `--dry-run` flag and the `DEV_PATH_DRY_RUN=1` env fallback — switched to `ArgAction::SetTrue` + `BoolishValueParser` |
| T14 — src/logging.rs — tracing subscriber + atomic log rotation | `[x]` | `LogBuffer::init()` installs a JSON `tracing` subscriber exactly once (`OnceLock` guard); `RotatingWriter` rotates on the held fd's own metadata (not a path stat, since rename doesn't invalidate an open fd); `rotate_if_needed()` handles pre-init rotation; every I/O failure swallowed, never propagated; 6 tests incl. a self-re-exec test to isolate the process-global tracing dispatcher from `login_capture`'s `#[traced_test]` tests |
| T15 — src/commands/run.rs — fail-safe PATH publication with tiered fallback | `[ ]` | |
| T16 — src/commands/print.rs — pure, no-side-effects PATH print | `[ ]` | |
| T17 — src/commands/install.rs + agent/ template — idempotent install of plist + binary | `[ ]` | |
| T18 — src/commands/uninstall.rs — clean, idempotent removal | `[ ]` | |
| T19 — src/commands/status.rs — agent loaded state + current launchd PATH | `[ ]` | |

---

## Phase 5 — End-to-end and docs

> Depends on: Phase 4 all complete

| Task | Status | Notes |
|---|---|---|
| T20 — Live end-to-end verification on the real machine | `[ ]` | |
| T21 — README + docs/ — usage, behavior, limitations, ARCHITECTURE, SECURITY | `[ ]` | |
| T22 — Integration wiring audit | `[ ]` | |
| T23 — Stub and placeholder cleanup | `[ ]` | |

---

## Accumulated Learnings

> Subagents append discoveries here after each task.
> The orchestrator reads this section at the start of every iteration
> to avoid repeating past mistakes.

- T01: The `Cargo.toml [lints.clippy]` table needs explicit `priority = -N` on every group AND every individual lint to avoid `clippy::lint_groups_priority` errors. Groups at `-1`, allow-pedantic lints at `-2`, deny lints at `-3` works. Without these priorities, `-D warnings` elevates lint-group priority conflicts to errors even when the lint itself is `allow`.
- T01: `assert_cmd::Command::cargo_bin(...).unwrap()` is forbidden by the hard-deny clippy lints even in tests. Use `.expect("reason")` and apply `#![allow(clippy::expect_used, ...)]` at the test-module level with `reason = "test-only: ..."`. The plan's rule "Tests MAY unwrap" is satisfied via this `#[allow]` pattern, not via raw `.unwrap()`.
- T01: When the preflight command ends with `-D warnings`, lints that are `allow` in `[lints.clippy]` are still subject to it — but only when the lint priority is misconfigured. With correct priorities, the `allow` entries take effect.
- T01: The `Cargo.toml` lints table mirrors the preflight `lint` command but is NOT a 1:1 substitute. The lints table sets defaults; the command-line flags override. Both must agree on the deny set.
- T01: The `clippy::missing_const_for_fn` lint fires on every `pub fn -> ReturnType` whose body has no allocations. Trivial stubs in `commands/*.rs` (the T01 placeholders for T15-T19) are `pub const fn` so the lint passes.
- T01: The `doc_markdown` pedantic lint requires backticks on identifier-looking words in doc comments (`LaunchAgent`, `LaunchAgents`). Bare words fail.
- T01: `missing_errors_doc` requires `# Errors` doc sections on functions that return `Result`. Stub functions in commands/ and the port traits all need them.
- T01: The plan's preflight command in `wiggum-plan.toml` includes `-A clippy::multiple_crate_versions` because transitive deps (e.g. `syn` 2.x and 3.x) coexist. Without the command-line allow, the lint fires from `-D warnings` and breaks preflight.
- T12: `wait_timeout::ChildExt::wait_timeout` plus `child.kill()`/`child.wait()` on the `None` (still-running) branch reaps the process cleanly — no orphaned children in tests. Read stdout only *after* confirming in-time success, avoiding a pipe-buffer deadlock. `#[traced_test]` + `logs_contain(...)` (from `tracing-test`) is the working pattern for asserting `tracing::warn!` fields fire.
- Orchestrator note: T01-T11 had accumulated `#[allow(clippy::expect_used, clippy::unwrap_used, reason = "...")]` on every test module — forbidden by project convention (only `#[expect(...)]` is allowed). Fixed codebase-wide; discovered that `#[expect]` requires the lint to actually fire in scope, so modules using only `.expect()` and never raw `.unwrap()` must list only `clippy::expect_used`, and two domain test modules (`error.rs`, `tier.rs`) needed no suppression at all. Watch for this pattern recurring in future task subagents that copy-paste the old template.
- T13: `#[arg(long, env = "...", default_value_t = false)]` on a `bool` field switches clap-derive from `ArgAction::SetTrue` (bare-flag inference) to `ArgAction::Set`, which then rejects both a bare `--dry-run` and boolish env values like `DEV_PATH_DRY_RUN=1`. Use `action = clap::ArgAction::SetTrue` + `value_parser = clap::builder::BoolishValueParser::new()` instead for any bool flag with an env fallback.
- T14: `tracing`'s global dispatcher is process-wide, so any test calling `LogBuffer::init()` races every other test in the same `cargo test` binary that also claims a global subscriber (e.g. `login_capture`'s `#[traced_test]` tests). Fixed by re-executing just that one test in a filtered child process (`Command::new(current_exe()).arg("--exact").arg(test_name)`) so it's guaranteed to be the sole claimant regardless of test scheduling. Any future test that needs `tracing::subscriber::set_global_default` should follow the same pattern rather than relying on test ordering.

## Codebase State

> Subagents update this section after completing each task.
> Describe what now exists, what is wired up, and what key decisions were made.
> A fresh agent should be able to orient from this section alone.

### After T14

- `src/logging.rs` is real: `LogBuffer::new(path)` / `.with_max_bytes(n)` / `.rotate_if_needed()` / `.init()`. `init()` installs `tracing_subscriber::registry().with(fmt::layer().json().with_writer(RotatingWriter))` as the process-global default, guarded by a `OnceLock<()>` so a second call returns `LogError::AlreadyInitialized` instead of panicking or silently re-initializing. Rotation is atomic (`fs::rename` to `.old` + fresh `File::create`) and happens two ways: explicitly via `rotate_if_needed()` (for `run` to call once at startup) and per-write inside `RotatingWriter`, which checks the *held file descriptor's* metadata rather than re-stat'ing the path. `LogBuffer` is not yet wired into any of the five commands — that lands with T15-T19 as each command adopts it.

### After T13

- `main.rs` constructs `SystemEnv::from_env()` and `SystemLaunchctl::new(env.launchctl_binary()?)` once, both under `anyhow::Context`, then calls `cli.run(&env, &launchctl)`. `Cli::run(&self, env: &dyn Env, launchctl: &dyn Launchctl) -> anyhow::Result<ExitCode>` dispatches to the five command stubs, all of which now take `(&dyn Env, &dyn Launchctl, [dry_run: bool])` and still just return `ExitCode::SUCCESS`. `Plist` has no real adapter yet — that's T17's job; two `TODO(T17)` markers note the exact call sites where it plugs in. `dry_run` uses `action = clap::ArgAction::SetTrue` + `value_parser = clap::builder::BoolishValueParser::new()`, not `default_value_t` (which silently breaks both the bare flag and the boolish env fallback).

### After T12

- `capture_login_path(shell: &Path, timeout: Duration) -> Result<Option<String>, DomainError>` in `src/adapters/login_capture.rs` is real. Runs `<shell> -l -c 'printf %s "$PATH"'`, hard-kills on timeout via `wait_timeout`, validates strictly (single line, `/usr/bin` present, allowed charset, length cap), and collapses every failure mode to `Ok(None)` with a `tracing::warn!` audit trail. No env reads in this module — shell/timeout are caller-supplied parameters. The `run` command (T15) will call this as tier 1 of the fallback chain.

### After T01

- Cargo project compiles cleanly. Single binary crate `dev-path-agent` with library target `dev_path` so tests reach internal modules.
- Edition 2024, rust-version 1.96.
- `[lints.clippy]` table mirrors the plan's full nick.md profile with the hard-deny stance.
- Hexagonal src/ layout visible: `src/{cli.rs, main.rs, lib.rs, logging.rs, commands/{run,print,install,uninstall,status}.rs, domain/{error,path,tier}.rs, ports/{env,launchctl,plist}.rs, adapters/{system_env,system_launchctl,homebrew,login_capture}.rs}`. All module-level `pub mod` declarations wire everything.
- `tests/cli.rs` has 3 smoke tests: `--help` lists all five subcommands, dry-run env var accepted, all subcommands parse and exit 0.
- `lib.rs` re-exports the `Cli` and all subcommand modules so the binary and tests share the dispatch.
- Stubs for `Launchctl`, `Plist`, `Env` port traits and `DomainError` are present (T08 and T05 will replace them).
- Stubs for the five commands return `ExitCode::SUCCESS` (T15-T19 will replace them).
- No business logic in `cli.rs`/`main.rs`; just wiring.
