# T14 — src/logging.rs — tracing subscriber + atomic log rotation

> **Depends on**: T-workspace-scaffold.

## Goal

A `LogBuffer` struct that owns a `tracing_subscriber::fmt::layer()` writing to a chosen path, with size-capped atomic rotation. All five commands take `&LogBuffer` and emit structured events.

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

- [ ] LogBuffer uses tracing + tracing-subscriber, not a hand-rolled RFC 3339 formatter
- [ ] Atomic rotation (rename + fresh create) at >max_bytes
- [ ] Logging failures never propagate
- [ ] Single init per process (via OnceLock)

### Implementation

- `pub struct LogBuffer { path: PathBuf, max_bytes: u64 }` (default 100_000). `pub fn new(path: PathBuf) -> Self` and `pub fn with_max_bytes(self, n: u64) -> Self` for tests.
- `pub fn init(&self) -> Result<tracing_subscriber::layer::Layered, LogError>` uses `tracing_subscriber::fmt::layer()` with `json()` output, writes to a `tracing_appender::rolling::daily` (or a simple `MakeWriter` over the file). Keep it simple — `tracing_subscriber::fmt::layer().with_writer(move || open_or_rotate(&path, max_bytes))`.
- `open_or_rotate(path, max_bytes) -> File` — if `path` exists and `metadata().len() > max_bytes`, `fs::rename(path, with_extension(path, "old"))` (atomic on the same filesystem). Then `File::create(path)` (truncate). Return the file. Errors are swallowed — logging must never break the run. Use a `Mutex<File>` (or `tracing_appender::non_blocking::WorkerGuard`) to share the writer between events.
- Pre-init rotation: `pub fn rotate_if_needed(&self) -> Result<(), LogError>` for the `run` command to call once at startup. This is the explicit "size-capped atomic log rotation" the old plan called out — separate from the per-write check so a test can pre-create a >100_000-byte log and observe the rotation.
- The `tracing` import is the contract: `tracing::info!(target: "dev_path::logs::run", tier = ?tier, entries = path.len(), "path published")` — structured fields, stable target.
- Init must be exactly once per process. Use `OnceLock<tracing_subscriber::layer::Layered>` to enforce. Calling `LogBuffer::init` twice returns an error rather than re-initializing.

### Tests

- Create a LogBuffer pointing at a tempdir; init() returns Ok; emit `tracing::info!(field = value, "msg")`; the file contains the JSON line and the field is parseable.
- Pre-create a >100_000-byte log file at the target path; call `rotate_if_needed()`; the `.old` file exists with the original contents and the active file is fresh.
- Calling `init()` twice returns Err (rather than panicking).
- Log writes never fail the operation — wrap the write in `let _ = writeln!(...)` and verify the function still returns Ok.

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

- [ ] grep confirms no manual RFC 3339 formatter in src/logging.rs
- [ ] The rotate-at-startup test creates a >100_000-byte file and asserts the `.old` rotation happens

## After Completion

Update PROGRESS.md row for T14 to `[x]`.
Commit: `feat(logging): implement src/logging.rs — tracing subscriber + atomic log rotation`
