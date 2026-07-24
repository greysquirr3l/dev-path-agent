# T15 — src/commands/run.rs — fail-safe PATH publication with tiered fallback

> **Depends on**: T-domain-path-builder, T-domain-merge-tier, T-homebrew-discovery, T-login-capture, T-adapter-system-launchctl, T-logging.

## Goal

The subcommand launchd executes at login: merge login-shell capture with the curated builder, sanity-check, publish via the Launchctl port, log the outcome, and exit 0 on every path — including total failure, where a hardcoded safe PATH is published instead.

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

- [ ] Returns ExitCode::SUCCESS on every code path, including sabotage and setenv failure
- [ ] Three-tier degradation with the tier recorded in the log
- [ ] Exactly one setenv call per run, none in dry-run
- [ ] Size-capped atomic log rotation; logging failures never propagate
- [ ] Path never appears in the log — only a blake3 hash

### Implementation

- `pub fn run(env: &dyn Env, launchctl: &dyn Launchctl, plist: &dyn Plist, log: &LogBuffer) -> anyhow::Result<ExitCode>`. The function signature takes the typed boundary ports — no env reads, no direct launchctl calls. The `print` subcommand is a thin wrapper that calls the same internal `compute_path` and writes to stdout instead of publishing.
- Internal `compute_path(env: &dyn Env) -> Result<PathPlan, DomainError>` — pure orchestration. Steps: (1) capture login path via `capture_login_path(&env.shell()?, env.timeout_secs()? + extra)`. (2) build curated list via `domain::path::build_path(&env.home()?, &system_dirs)`. (3) discover keg-only bins via `homebrew::with_brew(&env.home()?, curated)`. (4) merge via `domain::tier::merge`. (5) select tier via `domain::tier::select_tier`. (6) sanity check: if the resulting PATH string does not contain `/usr/bin`, force the safe fallback and tier `SafeFallback`. PATH plan struct: `PathPlan { entries: Vec<PathBuf>, tier: Tier }`.
- Publish: `launchctl.setenv("PATH", &path_string)` from `&PathPlan`. If setenv errors, log via `tracing::error!` and still return `ExitCode::SUCCESS`. dry_run: skip setenv, print the PATH to stdout as `tier=<tier> entries=<n> path=<path_string>`.
- System dirs `const SYSTEM_DIRS: &[&str] = &["/usr/local/bin", "/System/Cryptexes/App/usr/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin", "/Library/Apple/usr/bin"]` lives in `src/commands/run.rs` (or `src/constants.rs` if you want it shared). Resolved to `PathBuf` once and passed to `build_path`.
- Log the chosen tier via `tracing::info!(target: "dev_path::logs::run", tier = %plan.tier, entries = plan.entries.len(), "path published")`. Log the published path with a `path_hash = blake3::hash(path_string)` instead of the path itself (privacy).
- All tests drive `run` directly with `MockLaunchctl` and `MockEnv`, fake shells as in the capture tests. The `MockEnv` is from `src/ports/env.rs` and returns scripted values.

### Tests

- Happy path: MockLaunchctl records exactly one `LaunchctlCall::Setenv { key: "PATH", value: v }` where v contains the fake home's `.cargo/bin` and `/usr/bin`; tier logged as login-plus-curated.
- Capture failure (garbage fake shell): setenv still called with curated output; tier curated-only; returns ExitCode::SUCCESS.
- Sabotage: home pointing at a nonexistent dir AND a broken shell — setenv called with `SAFE_FALLBACK_PATH`; tier safe-fallback; returns ExitCode::SUCCESS.
- Mock setenv scripted to fail: still returns ExitCode::SUCCESS, log contains the error.
- dry_run: zero MockLaunchctl calls, PATH on stdout.
- Log rotation: pre-create a >100_000-byte log; after a run, `<log>.old` exists and the new log is one line.
- tracing events: assert via `tracing_test::traced_test` that the run emits a `dev_path::logs::run` event with `tier = "curated-only"` (or whichever).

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

- [ ] Sabotage tests prove setenv is still attempted with a PATH containing /usr/bin when every upstream input is broken
- [ ] No env reads outside the SystemEnv adapter (or the `&dyn Env` boundary)
- [ ] Log assertions via tracing-test prove the tier and entry count are emitted with the right target

## After Completion

Update PROGRESS.md row for T15 to `[x]`.
Commit: `feat(command-run): implement src/commands/run.rs — fail-safe path publication with tiered fallback`
