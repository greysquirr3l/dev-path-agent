# T09 — src/adapters/system_env.rs — SystemEnv real impl

> **Depends on**: T-adapter-port-traits.

## Goal

The real `Env` impl that reads `HOME`, `SHELL`, `DEV_PATH_LAUNCHCTL`, `DEV_PATH_LOG`, `DEV_PATH_TIMEOUT`, `DEV_PATH_DRY_RUN` once and caches the parsed values. The single adapter boundary that touches env vars.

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

- [ ] SystemEnv reads each env var at most once (in `from_env`)
- [ ] Method bodies have zero env reads
- [ ] Defaults match the contract: shell = /bin/zsh, timeout = 10s, launchctl = /bin/launchctl, log = ~/Library/Logs/dev-path-agent.log
- [ ] dry_run is bool-only via explicit string match

### Implementation

- `pub struct SystemEnv { home: PathBuf, shell: PathBuf, launchctl_binary: PathBuf, log_path: PathBuf, timeout: Duration, dry_run: bool }` — all values parsed at construction, stored by value. `DryRun` defaults to `false`; only set `true` when `DEV_PATH_DRY_RUN == "1"` or `"true"` (case-insensitive). All other env vars are read with `std::env::var`, missing keys → `EnvError::Missing("HOME")` etc.
- `pub fn from_env() -> Result<SystemEnv, EnvError>` — the constructor. Order: read HOME (required), read SHELL (default `/bin/zsh`), read DEV_PATH_LAUNCHCTL (default `/bin/launchctl`), read DEV_PATH_LOG (default `home.join("Library/Logs/dev-path-agent.log")`), read DEV_PATH_TIMEOUT (default 10s, parse as `u64`), read DEV_PATH_DRY_RUN (default false). On any parse failure, return `EnvError::Parse`. Never fall back silently — the caller decides how to handle missing env.
- `impl Env for SystemEnv` — each method just clones the stored value. `home` returns `Ok(self.home.clone())`, etc. No env reads in the method bodies.
- `#[cfg(test)] mod tests` with one test that sets the env vars once, constructs `SystemEnv::from_env`, and asserts the parsed values. Use `std::env::set_var` / `remove_var` with a mutex so tests don't race.

### Tests

- Setting HOME=/tmp/x and SHELL=/bin/bash, constructing SystemEnv → home and shell are populated correctly.
- DEV_PATH_TIMEOUT=garbage returns EnvError::Parse.
- Default timeout is 10 seconds when the env var is unset.
- DEV_PATH_DRY_RUN=1 produces dry_run=true; DEV_PATH_DRY_RUN=false produces dry_run=false.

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

- [ ] grep confirms zero `std::env::var` calls outside `from_env`
- [ ] All defaults are documented in a doc comment on the struct

## After Completion

Update PROGRESS.md row for T09 to `[x]`.
Commit: `feat(adapter-system-env): implement src/adapters/system_env.rs — systemenv real impl`
