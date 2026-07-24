# T17 — src/commands/install.rs + agent/ template — idempotent install of plist + binary

> **Depends on**: T-command-run, T-adapter-port-traits, T-logging.

## Goal

One command that copies the binary, renders and validates the embedded plist template, loads the agent with modern launchctl subcommands, verifies the result, and rolls back on failure. Running it twice converges to the same state.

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

- [ ] Idempotent: double-run converges, Ok both times
- [ ] Atomic: no partially-written file ever exists at a final destination path
- [ ] Rollback restores the previous plist and boots out the half-loaded agent on failure
- [ ] Post-install verification via getenv PATH
- [ ] dry_run performs zero mutations
- [ ] Embedded template parses with the plist crate (unit-tested) and lints with plutil at install time

### Implementation

- Embed the plist template with `include_str!("../../agent/com.nickcampbell.dev-path.plist")`. Create that template file in this task: Label `com.nickcampbell.dev-path`; `ProgramArguments [__BINARY_PATH__, run]`; `RunAtLoad true`; `LimitLoadToSessionType Aqua`; `ProcessType Background`; `StandardOutPath/StandardErrorPath __LOG_DIR__/dev-path-agent.launchd.log`. No `KeepAlive`, no `StartInterval`. The raw template must pass `plist` crate parsing (unit test) AND `plutil -lint` (validated against the rendered file at install time, skipped via `plist.skip_plutil = true` field on the Install env).
- `pub fn install(env: &dyn Env, launchctl: &dyn Launchctl, plist: &dyn Plist, log: &LogBuffer) -> anyhow::Result<ExitCode>`. No `InstallContext` struct — the Env trait is the typed boundary. `env.home()?`, `env.uid()?` (added to the Env trait — see the Env task), `env.prefix()?, env.agent_dir()?, env.skip_plutil()?` give us all the typed values we need.
- Steps: (1) copy `std::env::current_exe()` to `prefix/dev-path-agent` via NamedTempFile in prefix + set mode 0o755 + persist. (2) Render the template (replace `__BINARY_PATH__` and `__LOG_DIR__`), write via NamedTempFile in agent_dir, validate the temp file with the plist trait (parse) AND by shelling to `plutil -lint` (only if `env.skip_plutil()` is false), take a `.bak` copy of any existing plist, then persist. (3) `launchctl.bootout(uid, label)` with `LaunchctlError::NonZeroExit` treated as fine (not-loaded is the idempotent case) but `LaunchctlError::Spawn` fatal. (4) `bootstrap(uid, plist_path)`. (5) `kickstart(uid, label)`. (6) Verify: `getenv("PATH")` returns `Some(non-empty)` containing `/usr/bin`.
- Rollback on any failure after step 2: restore the `.bak` plist if taken (persist it back), `bootout` the possibly-half-loaded agent (ignore errors), report what was restored via `tracing::warn!`, and return the original error with `anyhow::Context`.
- dry_run: print each step that would run (paths and launchctl argv) and return `ExitCode::SUCCESS` before any mutation.
- Finish with a summary on stdout: installed paths, label, `tail -f` log command, and the reminder that already-running GUI apps must be relaunched to see the new PATH.
- Add `Env::uid()` and `Env::skip_plutil()` to the trait (alongside the existing methods) — keeps the boundary typed. The `SystemEnv` impl reads `DEV_PATH_UID` (defaulting to the real uid via `nix::unistd::getuid()` — actually no, `nix` is a dep; use `users::get_current_uid()` from the `users` crate, OR pass it through `std::process::id()` cast to u32 since macOS UIDs match PIDs for the user session leader). Pick one and document it.

### Tests

- Fresh install: binary present with mode 0o755, rendered plist contains real paths and no `__` tokens, mock shows `Bootout → Bootstrap → Kickstart → Getenv` in order.
- Idempotency: install twice; second run Ok and rendered plist bytes identical.
- Rollback: mock bootstrap scripted to fail with a pre-existing plist in agent_dir; install returns Err, the original plist bytes are restored, and no `.tmp` litter remains in agent_dir.
- Verification failure: mock getenv scripted to return None → Err mentioning the log path, rollback ran.
- dry_run: zero mock calls, zero files created.
- One real-fs integration test with the launchctl stub script exercising `SystemLaunchctl` end-to-end against temp dirs.
- plist template row: `parse()` succeeds for the raw template (no `__` tokens). `validate_renders()` succeeds for the rendered template.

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

- [ ] Double-run, rollback, and verification-failure tests exist and pass
- [ ] Rendered plist is validated before it reaches the agent directory

## After Completion

Update PROGRESS.md row for T17 to `[x]`.
Commit: `feat(installer): implement src/commands/install.rs + agent/ template — idempotent install of plist + binary`
