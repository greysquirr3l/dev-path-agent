# T12 — src/adapters/login_capture.rs — login-shell PATH capture with hard timeout

> **Depends on**: T-adapter-port-traits.

## Goal

Best-effort capture of the PATH a real login shell produces, with a hard timeout and strict validation. The user shell config (nvm, pyenv init, custom exports) is reflected without being trusted blindly.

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

- [ ] Hard timeout enforced; hung shells are killed and reaped, never orphaned
- [ ] Strict validation: invalid capture yields `Ok(None)`, never a bad PATH
- [ ] Shell and timeout are parameters — the module reads no env vars itself
- [ ] Validation failures log via `tracing::warn!` with a `reason` field

### Implementation

- Public API: `pub fn capture_login_path(shell: &Path, timeout: Duration) -> Result<Option<String>, DomainError>`. The caller (run command) decides the shell via `SystemEnv::shell()`. None (Ok None) means 'no capture available' — callers never treat it as fatal.
- Invocation: `Command::new(shell).args(["-l", "-c", "printf %s \"$PATH\""])` with `Stdio::null()` on stdin, piped stdout, null stderr. The `printf %s` (no newline) is the contract — if the shell adds a newline, validation rejects it.
- Timeout: spawn the child, use `wait-timeout` (the `child.wait_timeout(timeout)`). On `None` (still running), `child.kill()` and `child.wait()` to reap, return `Ok(None)`. Read stdout only after a successful in-time exit.
- Validate before returning `Ok(Some(_))`: exit status success, non-empty, contains `/usr/bin`, single line (no `\n` or `\r`), under 8000 bytes, every char in `[A-Za-z0-9 ~/:._+@%-]`. Any failure → `Ok(None)`. Logged via `tracing::warn!` with the field `reason` so audits can see why the capture failed.
- A nonexistent or non-executable shell must return `Ok(None)` (spawn error handled), never panic. A spawned shell that exits non-zero returns `Ok(None)`.
- Tests use fake shell scripts (chmod 755 via `std::os::unix::fs::PermissionsExt`) in a tempdir — no env mutation needed since the function takes the shell as a parameter.

### Tests

- Fake shell that prints a valid PATH: `Ok(Some(path))` returned.
- Fake shell that execs `sleep 60`: returns `Ok(None)` in roughly the timeout (use `Duration::from_millis(500)` and assert elapsed < 5s).
- Fake shell printing garbage with newlines, or a value missing /usr/bin: `Ok(None)`.
- Nonexistent shell path: `Ok(None)`, no panic.
- Fake shell exiting nonzero: `Ok(None)`.
- System shell hook test: `tracing` emits a `WARN` event with `reason = "..."` when validation fails (verified via `tracing-test`).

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

- [ ] The hung-shell test completes in under 5 seconds
- [ ] No code path can return `Ok(Some(_))` for an unvalidated output

## After Completion

Update PROGRESS.md row for T12 to `[x]`.
Commit: `feat(login-capture): implement src/adapters/login_capture.rs — login-shell path capture with hard timeout`
