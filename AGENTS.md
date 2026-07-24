# AGENTS.md

## Project

dev-path-agent — A Rust command-line tool and macOS user LaunchAgent that computes the user's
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

## Setup commands

- Build: `cargo build --workspace`
- Test: `cargo test --workspace`
- Lint: `cargo clippy --workspace --all-targets -- -W clippy::all -W clippy::pedantic -W clippy::nursery -W clippy::cargo -W clippy::perf -A clippy::module_name_repetitions -A clippy::must_use_candidate -A clippy::missing_errors_doc -A clippy::missing_panics_doc -A clippy::struct_excessive_bools -A clippy::multiple_crate_versions -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic -D clippy::indexing_slicing -D clippy::cast_ptr_alignment -D clippy::suspicious -D warnings`

## Architecture: Modular

- Each module is self-contained with its own models, handlers, and storage
- Modules communicate through well-defined public interfaces
- Shared code goes in a `common/` or `shared/` module
- Prefer module-level encapsulation over cross-cutting layers

## Code style

- Language: rust
- Strategy: GSD — focus on must-haves, no gold-plating

## Rules

- Rust edition 2024, stable toolchain only (currently 1.96.x). No nightly features. Pin `rust-version = "1.96"` in Cargo.toml so the MSRV-aware resolver (1.84+) picks compatible deps.

- Production code MUST NOT use `.unwrap()`, `.expect()`, or `panic!()` on `Result`/`Option`. Hard-deny `clippy::unwrap_used`, `clippy::expect_used`, `clippy::panic` in Cargo.toml `[lints.clippy]` (see scaffold task). Use `?`, `match`, `if let`/`let else`, `.ok_or(.Never)` patterns, or explicit error returns. Tests MAY unwrap where truly unavoidable — the deny lints cover that case with `#[expect(clippy::unwrap_used, reason = "test-only")]`. Never use `#[allow(clippy::...)]`.

- Production code MUST NOT use index slicing that can panic (`&vec[i]`, `&s[0..n]`, `arr[i] = ...`). Use `.get(...)` / `.get_mut(...)` with explicit handling. Hard-deny `clippy::indexing_slicing`.

- Use `thiserror` for the domain error type (`dev_path::domain::error::DomainError`) and for adapter errors (`dev_path::adapters::launchctl::LaunchctlError`, `dev_path::adapters::plist::PlistError`). Use `anyhow` (with `.context()`) only at the binary boundary in `main.rs` and the top-level command handlers.

- Use the `tracing` crate + `tracing-subscriber` for `src/logging.rs` — NOT a hand-rolled RFC 3339 formatter. `tracing` ships stable, integrates with the rest of the Rust ecosystem, and gives us structured fields (`tier = "curated-only"`, `entries = 27`) for free. The hand-rolled formatter the old plan called out is over-engineering and conflicts with the standard `tracing` ecosystem.

- All launchctl interaction goes through the consumer-owned port trait `dev_path::ports::launchctl::Launchctl` (declared in the `ports/` module, not in the adapter module). The concrete adapter `SystemLaunchctl` lives in `src/adapters/launchctl.rs` and implements the trait; it does not re-export it. The `MockLaunchctl` recording adapter lives in `src/ports/launchctl.rs` behind `#[cfg(any(test, feature = "test-support"))]` and the `test-support` feature is declared in `Cargo.toml`.

- Production code never calls `std::process::Command::new("launchctl")` outside the one real adapter implementation. The launchctl binary path is read once in `SystemLaunchctl::new` from `DEV_PATH_LAUNCHCTL` env var (the only permitted env read in the adapter module; tests use the override to point at a stub script).

- Never hardcode `/Users/nickcampbell`. Resolve the home directory once at startup in `main.rs` (via `std::env::home_dir` or the `HOME` env var) and pass it down as a `&Path` parameter; library modules never read env vars themselves.

- All writes to final destinations are atomic: `tempfile::NamedTempFile` created IN the destination directory, write, set permissions (`.set_permissions(...)` on the tempfile), then `.persist()` over the final name. Never write partial content to a final path.

- Every state-changing operation is idempotent: running `install` or `uninstall` twice in a row must succeed and produce the same end state as running it once. The homebrew discovery and PATH merge are also idempotent (deterministic iteration, no sets that change order).

- Tests must never touch the real launchd session, the real `~/Library/LaunchAgents`, or the real `$HOME`. Unit tests use the `MockLaunchctl` recording adapter and `tempfile::tempdir()` homes; integration tests point `DEV_PATH_LAUNCHCTL` at a stub script and `HOME` at a tempdir.

- The `run` subcommand must exit 0 on every code path, including total failure — launchd must never see the agent as crashed. The `tracing` log line `tier = curated-only` (or `login-plus-curated` / `safe-fallback`) is the only evidence of which tier ran.

- Lints are configured in `Cargo.toml` `[lints.clippy]` (the modern style, not `.clippy.toml`). The full table mirrors the preflight `lint` command. Project-wide hard-deny set: `unwrap_used`, `expect_used`, `panic`, `indexing_slicing`, `cast_ptr_alignment`, `suspicious`. `#[allow(clippy::...)]` is forbidden — use `#[expect(clippy::..., reason = "...")]` for justified exceptions only.

- Use `LazyLock`/`LazyCell` (stable since 1.80) instead of `lazy_static!`. The plan's constant slices (curated PATH candidates, system dirs, fallback PATH) are `const` slices already — no lazy initialization needed.

- Prefer RPIT capture syntax `-> impl Trait + use<..>` (1.82+; mandatory under edition 2024 default) for functions that return concrete iterators / builders. Prefer `if let` chains (1.88, 2024 edition) over nested `if let Some(...) { if let Ok(...) { ... } }`.

- Use `is_multiple_of` (1.87+) over `% n == 0` to avoid `clippy::manual_is_multiple_of`.

- If `get_errors` (Pylance/VSC) disagrees with the compiler's actual lint output, trust the compiler: run `RUSTC_WRAPPER= SCCACHE_DISABLE=1 cargo clippy -p <crate> -- -D warnings` from the terminal. sccache can fail with permission errors in this environment.

- Keep the dependency tree small: `clap` (derive feature), `thiserror`, `anyhow`, `tracing`, `tracing-subscriber`, `tempfile`, `wait-timeout`, `plist`. Dev-deps: `assert_cmd`, `predicates`, `tracing-test` (for log assertions in tests). Justify any addition in the task notes.

## Testing instructions

- Run `cargo test --workspace` before committing
- Every new public function needs at least one test
- Fix all test failures before marking a task complete

## Claude hooks

A `.claude/settings.json` is generated alongside these files. It registers a
`PreCompact` hook that blocks context compression while any task is in the `[~]`
(in-progress) state, preventing the loss of mid-task context.

- Do **not** delete or edit `.claude/settings.json` manually
- The hook exit-code controls: `0` = safe to compact, `1` = blocked
- If you need to override, close the `[~]` task first (mark it `[!]` or `[x]`)

## Commit conventions

- Use conventional commits: `feat:`, `fix:`, `refactor:`, `test:`, `docs:`
- Focus commit messages on user impact, not file counts or line numbers

## Reference materials

Read-only pattern sources at the repo root. **Never vendored as dependencies** — refer to them mentally when designing new code, but do not `include_str!` them or copy snippets wholesale.

- [rust-catchup-1.78-1.96.0.md](docs/dev/rust-catchup-1.78-1.96.0.md) — Rust 1.78 → 1.96 changelog callouts that affect this codebase (edition 2024, RPIT capture, `if let` chains, `is_multiple_of`, LazyLock stabilization, etc.).
- [rust-counterintuitive-patterns.md](docs/dev/rust-counterintuitive-patterns.md) — Patterns that look idiomatic but trip lints or break in subtle ways (e.g. `assert_eq!(a, b)` argument order for clippy, `String::from_str` vs `parse`, etc.).

If a task would benefit from consulting one of these, do so BEFORE writing code. They are not exhaustive — when in doubt, trust the compiler and clippy over the references.

---

_Generated by [wiggum](https://github.com/greysquirr3l/wiggum)._
