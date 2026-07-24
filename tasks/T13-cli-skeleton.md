# T13 — src/cli.rs + src/main.rs — clap derive skeleton, env wiring

> **Depends on**: T-adapter-system-env, T-adapter-system-launchctl.

## Goal

The clap `Parser` with all five subcommands, the `DryRun` newtype, and the `main.rs` wiring that constructs the `SystemEnv` and dispatches to each command's `run(&dyn Env, &dyn Launchctl, &dyn Plist) -> ExitCode`.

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

- [ ] Five subcommands parseable via clap derive
- [ ] main.rs constructs SystemEnv, SystemLaunchctl, PlistPlistCrate once
- [ ] Each command is a stub returning ExitCode::SUCCESS
- [ ] dry_run flag reads from CLI arg OR env var

### Implementation

- `src/cli.rs` defines `#[derive(Parser)] pub struct Cli { #[command(subcommand)] pub command: Command }` and `#[derive(Subcommand)] pub enum Command { Run(CliRun), Print(CliPrint), Install(CliInstall), Uninstall(CliUninstall), Status(CliStatus) }`. Each CliRun/Print/etc. is a flat struct with `#[command(flatten)] common: CommonOpts` where `CommonOpts { dry_run: bool }`. Add `#[arg(long, env = "DEV_PATH_DRY_RUN", default_value_t = false)]` to `dry_run` so clap does the env read directly.
- `pub struct CliRun { #[command(flatten)] common: CommonOpts }` — Run/Print have no options beyond dry_run. Install/Uninstall add `--prefix` and `--agent-dir` with env fallbacks (`DEV_PATH_PREFIX`, `DEV_PATH_AGENT_DIR`). Status has no options.
- `src/main.rs` uses `anyhow::Result<ExitCode>` as the return type. `Cli::parse()` reads clap, then `Cli::dispatch(command, &env, &launchctl, &plist) -> ExitCode` is the actual dispatch. Each command's `pub fn run(&self, env: &dyn Env, launchctl: &dyn Launchctl, plist: &dyn Plist, log: &LogBuffer) -> ExitCode` lives in `src/commands/<name>.rs`.
- Construct the `SystemEnv::from_env()` once at startup. `SystemLaunchctl::new(env.launchctl_binary()?)` once. `PlistPlistCrate::new()` once. Pass `&dyn` references to the command handlers. main.rs maps errors via `anyhow::Context` and returns the appropriate exit code.
- No business logic in this task — the five command handlers are stubs that print `not implemented` to stderr and return `ExitCode::SUCCESS`. The point is to get the dispatch wired and the smoke test green.

### Tests

- Full preflight chain green.
- `dev-path-agent --help` lists all five subcommands.
- `dev-path-agent install --help` shows `--prefix`, `--agent-dir`, `--dry-run` flags.
- Dry-run flag is read from CLI arg OR DEV_PATH_DRY_RUN env var (assert both via `assert_cmd` with `env("DEV_PATH_DRY_RUN", "1")`).
- test_hints / stubs compile with zero `#[allow]` attributes — entirely empty handlers.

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

- [ ] grep confirms no business logic in cli.rs / main.rs — only wiring
- [ ] All five commands visible in --help

## After Completion

Update PROGRESS.md row for T13 to `[x]`.
Commit: `feat(cli-skeleton): implement src/cli.rs + src/main.rs — clap derive skeleton, env wiring`
