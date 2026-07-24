# dev-path-agent — Implementation Plan

## Overview

A Rust command-line tool and macOS user LaunchAgent that computes the user's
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

**Architecture**: modular
**Language**: rust

---

## Phases

### Phase 1 — Repository foundations

1. **T01 — Cargo project, single binary crate, edition 2024, MSRV pin**
   A compiling single-crate binary at the repo root with `edition = "2024"`, `rust-version = "1.96"`, and a green preflight. No application code yet — just the crate shell, .gitignore, README stub, and AGENTS.md.
2. **T02 — AGENTS.md — explicit, project-scoped agent instructions**
   An `AGENTS.md` at the repo root that pulls in nick.md's preferences, names the dev-path-agent-specific deviations (single-crate instead of `./crates/`, no `./crates/dev-path-agent/` subfolder), and gives the consumer-owned port pattern concretely.
   _Depends on: workspace-scaffold_
3. **T03 — deny.toml — advisories, licenses, bans, sources**
   A `deny.toml` at the repo root that runs in `cargo deny --all-features check` and catches the things `cargo audit` misses: license violations, banned crates, suspicious sources, duplicate versions.
   _Depends on: workspace-scaffold_
4. **T04 — GitHub Actions: full preflight on every push, auto-tag + release**
   Two workflows: ci.yml (replicates the local preflight on push/PR) and auto-tag + release.yml (the workflow_run pattern from nick.md so GITHUB_TOKEN tag pushes still trigger the release workflow).
   _Depends on: workspace-scaffold, deny-config_

### Phase 2 — Domain core

1. **T05 — src/domain/error.rs — DomainError enum via thiserror**
   The single domain error type. All other domain functions return `Result<_, DomainError>`. No `std::process`, no `std::env`, no I/O of any kind.
   _Depends on: workspace-scaffold_
2. **T06 — src/domain/path.rs — pure PATH builder with curated + extra-paths config**
   Pure, side-effect-free function that assembles a `Vec<PathBuf>` from a curated home-relative candidate list, an optional extra-paths config file, and guaranteed system directories. Pure except for read-only fs metadata checks; no env reads, no writes, no launchctl.
   _Depends on: domain-error_
3. **T07 — src/domain/tier.rs — Tier enum + merge() function**
   The `Tier` enum value object and the pure merge function that combines tier-1 (login-shell capture) entries with the curated tier-2 list while preserving user-configured order. Pure: no I/O, no env.
   _Depends on: domain-error_

### Phase 3 — Environment ingestion

1. **T08 — src/ports/ — consumer-owned port traits (Launchctl, Plist, Env)**
   Three port traits in `src/ports/`, declared consumer-side (the consumer is the `commands/` module). No impls in this task — just the trait surface and the matching recording mocks behind `#[cfg(any(test, feature = "test-support"))]`.
   _Depends on: domain-error_
2. **T09 — src/adapters/system_env.rs — SystemEnv real impl**
   The real `Env` impl that reads `HOME`, `SHELL`, `DEV_PATH_LAUNCHCTL`, `DEV_PATH_LOG`, `DEV_PATH_TIMEOUT`, `DEV_PATH_DRY_RUN` once and caches the parsed values. The single adapter boundary that touches env vars.
   _Depends on: adapter-port-traits_
3. **T10 — src/adapters/system_launchctl.rs — SystemLaunchctl real impl**
   The single production code path that shells out to launchctl. Implements the `Launchctl` trait using `std::process::Command`. All other modules must call this through the trait.
   _Depends on: adapter-port-traits_
4. **T11 — src/adapters/homebrew.rs — keg-only formula discovery via filesystem**
   Dynamically discover the bin directories of keg-only Homebrew formulae from the `<prefix>/var/homebrew/linked` marker directory. Pure filesystem stat, no subprocess. Output is appended to the curated builder's input list.
   _Depends on: adapter-port-traits_
5. **T12 — src/adapters/login_capture.rs — login-shell PATH capture with hard timeout**
   Best-effort capture of the PATH a real login shell produces, with a hard timeout and strict validation. The user shell config (nvm, pyenv init, custom exports) is reflected without being trusted blindly.
   _Depends on: adapter-port-traits_

### Phase 4 — Commands

1. **T13 — src/cli.rs + src/main.rs — clap derive skeleton, env wiring**
   The clap `Parser` with all five subcommands, the `DryRun` newtype, and the `main.rs` wiring that constructs the `SystemEnv` and dispatches to each command's `run(&dyn Env, &dyn Launchctl, &dyn Plist) -> ExitCode`.
   _Depends on: adapter-system-env, adapter-system-launchctl_
2. **T14 — src/logging.rs — tracing subscriber + atomic log rotation**
   A `LogBuffer` struct that owns a `tracing_subscriber::fmt::layer()` writing to a chosen path, with size-capped atomic rotation. All five commands take `&LogBuffer` and emit structured events.
   _Depends on: workspace-scaffold_
3. **T15 — src/commands/run.rs — fail-safe PATH publication with tiered fallback**
   The subcommand launchd executes at login: merge login-shell capture with the curated builder, sanity-check, publish via the Launchctl port, log the outcome, and exit 0 on every path — including total failure, where a hardcoded safe PATH is published instead.
   _Depends on: domain-path-builder, domain-merge-tier, homebrew-discovery, login-capture, adapter-system-launchctl, logging_
4. **T16 — src/commands/print.rs — pure, no-side-effects PATH print**
   Compute the same PATH the `run` command would publish, print it to stdout with the tier info to stderr, and never touch launchctl or the log file.
   _Depends on: command-run, logging_
5. **T17 — src/commands/install.rs + agent/ template — idempotent install of plist + binary**
   One command that copies the binary, renders and validates the embedded plist template, loads the agent with modern launchctl subcommands, verifies the result, and rolls back on failure. Running it twice converges to the same state.
   _Depends on: command-run, adapter-port-traits, logging_
6. **T18 — src/commands/uninstall.rs — clean, idempotent removal**
   Boot the agent out, remove every installed file, clear the launchd PATH override, and succeed even when nothing is installed.
   _Depends on: installer, logging_
7. **T19 — src/commands/status.rs — agent loaded state + current launchd PATH**
   Print whether the agent is loaded and what PATH launchd currently holds. Useful for `dev-path-agent status` and for the e2e tests.
   _Depends on: installer, logging_

### Phase 5 — End-to-end and docs

1. **T20 — Live end-to-end verification on the real machine**
   Prove the whole chain works on the actual machine: build release, install for real, confirm launchd holds the full developer PATH, and record the evidence.
   _Depends on: command-uninstall, command-status_
2. **T21 — README + docs/ — usage, behavior, limitations, ARCHITECTURE, SECURITY**
   Reader-facing docs that let someone install, verify, customize, and remove the agent without reading the source.
   _Depends on: e2e-verify_
3. **T22 — Integration wiring audit**
   Verify all components are properly connected and wired together. AI-generated code often creates modules that compile but aren't actually integrated into the application — this task catches those gaps.
   _Depends on: readme-docs_
4. **T23 — Stub and placeholder cleanup**
   Find and replace all stub implementations, placeholder code, TODO markers, and unimplemented functions. AI-generated code frequently leaves behind placeholder implementations that compile but don't actually work.
   _Depends on: integration-wiring_

---

## Preflight Commands

```bash
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -W clippy::all -W clippy::pedantic -W clippy::nursery -W clippy::cargo -W clippy::perf -A clippy::module_name_repetitions -A clippy::must_use_candidate -A clippy::missing_errors_doc -A clippy::missing_panics_doc -A clippy::struct_excessive_bools -A clippy::multiple_crate_versions -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic -D clippy::indexing_slicing -D clippy::cast_ptr_alignment -D clippy::suspicious -D warnings
```

---

_Generated by [wiggum](https://github.com/greysquirr3l/wiggum)._
