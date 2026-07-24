# T08 — src/ports/ — consumer-owned port traits (Launchctl, Plist, Env)

> **Depends on**: T-domain-error.

## Goal

Three port traits in `src/ports/`, declared consumer-side (the consumer is the `commands/` module). No impls in this task — just the trait surface and the matching recording mocks behind `#[cfg(any(test, feature = "test-support"))]`.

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

- [ ] Three traits declared in `src/ports/` (Launchctl, Plist, Env)
- [ ] Recording mocks for each behind the test-support feature
- [ ] LaunchctlError, PlistError, EnvError defined with thiserror
- [ ] All traits are object-safe (Send + Sync + 'static)

### Implementation

- `src/ports/launchctl.rs` declares `pub trait Launchctl` with the seven methods: `setenv(&self, key: &str, value: &str) -> Result<(), LaunchctlError>`, `unsetenv(&self, key: &str) -> Result<(), LaunchctlError>`, `getenv(&self, key: &str) -> Result<Option<String>, LaunchctlError>`, `bootstrap(&self, uid: u32, plist: &Path) -> Result<(), LaunchctlError>`, `bootout(&self, uid: u32, label: &str) -> Result<(), LaunchctlError>`, `kickstart(&self, uid: u32, label: &str) -> Result<(), LaunchctlError>`, `print_agent(&self, uid: u32, label: &str) -> Result<String, LaunchctlError>`. All `Send + Sync` (sync port, but the trait is owned by a function that may be called from a tokio context in the future).
- `LaunchctlError` lives in the same `ports/launchctl.rs` module — it's the contract surface, not an implementation detail. Variants: `Spawn(io::Error)`, `NonZeroExit { subcommand: String, code: Option<i32>, stderr: String }`. `thiserror`-derived.
- `pub enum LaunchctlCall` (in same module, under `#[cfg(any(test, feature = "test-support"))]`) with variants: `Setenv { key: String, value: String }`, `Unsetenv { key: String }`, `Getenv { key: String }`, `Bootstrap { uid: u32, plist: PathBuf }`, `Bootout { uid: u32, label: String }`, `Kickstart { uid: u32, label: String }`, `PrintAgent { uid: u32, label: String }`. `PartialEq + Eq + Clone + Debug` so test assertions are ergonomic.
- `pub struct MockLaunchctl` (same module, under `#[cfg(any(test, feature = "test-support"))]`) — `Mutex<Vec<LaunchctlCall>>` for the recorded calls, plus `Mutex<Option<LaunchctlError>>` per method for scripted failures (`fail_setenv: Option<LaunchctlError>`, etc.) and a `Mutex<Option<String>>` for scripted `getenv` returns. `Default` impl seeds all fields to empty.
- `src/ports/plist.rs` declares `pub trait Plist { fn parse(&self, bytes: &[u8]) -> Result<PList, PlistError>; fn validate_renders(&self, bytes: &[u8]) -> Result<(), PlistError>; }`. `PList` is a newtype around the parsed representation; `PlistError` is `thiserror`-derived with `Parse(String)`, `Lint(NonZeroExit)` (the plutil exit), `LintMissing(String)`. The mock implementation `MockPlist` records calls and returns scripted results.
- `src/ports/env.rs` declares `pub trait Env { fn home(&self) -> Result<PathBuf, EnvError>; fn shell(&self) -> Result<PathBuf, EnvError>; fn launchctl_binary(&self) -> Result<PathBuf, EnvError>; fn log_path(&self, default: &Path) -> Result<PathBuf, EnvError>; fn timeout_secs(&self) -> Result<Duration, EnvError>; fn dry_run(&self) -> Result<bool, EnvError>; }`. This is the typed boundary — `main.rs` reads env vars once and returns a `&dyn Env` to the rest of the app. `EnvError` is `thiserror`-derived (`Missing(&'static str)`, `Parse(std::num::ParseIntError)`).
- All three traits' real impls (`SystemLaunchctl`, `PlistPlistCrate`, `SystemEnv`) live in `src/adapters/`. Build a `mod.rs` that re-exports the traits only — adapter modules `pub use` from their respective port modules.

### Tests

- The mock launchctl's `setenv` call records `LaunchctlCall::Setenv { key, value }` in the call Vec.
- Scripted `fail_bootstrap = Some(LaunchctlError::NonZeroExit { ... })` returns the error verbatim from the matching method.
- Recording mock is `Send + Sync` — confirms with a static_assertion style test.
- Trait sanity: `fn _assert_send_sync<T: Send + Sync>() {}; _assert_send_sync::<dyn Launchctl>();` compiles inside a `#[cfg(test)]` test.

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

- [ ] grep confirms SystemLaunchctl / SystemEnv / PlistPlistCrate impls are NOT in this task — only trait declarations
- [ ] All traits compile with `dyn Trait` usage (proves object-safety)

## After Completion

Update PROGRESS.md row for T08 to `[x]`.
Commit: `feat(adapter-port-traits): implement src/ports/ — consumer-owned port traits (launchctl, plist, env)`
