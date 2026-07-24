# T10 — src/adapters/system_launchctl.rs — SystemLaunchctl real impl

> **Depends on**: T-adapter-port-traits.

## Goal

The single production code path that shells out to launchctl. Implements the `Launchctl` trait using `std::process::Command`. All other modules must call this through the trait.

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

- [ ] All seven Launchctl methods implemented
- [ ] Per-method stderr capture for error messages
- [ ] No env reads in method bodies (binary path set in constructor)
- [ ] bootout of not-loaded agent is NOT special-cased — caller decides

### Implementation

- `pub struct SystemLaunchctl { binary: PathBuf }` — binary path is set once from `SystemEnv::launchctl_binary()` and stored. `pub fn new(binary: PathBuf) -> Self`.
- All seven methods build a `Command::new(&self.binary)`, set `Stdio::null()` on stdin, capture stdout, capture stderr. For `setenv` / `unsetenv` / `getenv`, the subcommand is `setenv` / `unsetenv` / `getenv` with the key (and value for setenv). For the agent methods, the target formatting is `gui/<uid>` and `gui/<uid>/<label>` — verify with a unit test that the formatting matches the contract.
- Domain targets: `setenv`, `unsetenv`, `getenv` use no target. `bootstrap` and `kickstart` use `gui/<uid>` as the target (sub-target is the plist path or the label). `bootout` and `print_agent` use `gui/<uid>/<label>` as the target.
- Error handling: on `io::Error` from `Command::spawn().wait()`, return `LaunchctlError::Spawn(e)`. On non-zero exit, return `LaunchctlError::NonZeroExit { subcommand, code, stderr }` where `stderr` is the captured stderr String (lossily converted from bytes). On success, return `Ok(())` (or `Ok(stdout_string)` for `getenv` / `print_agent`).
- Special case for `bootout` of a not-loaded agent: it returns `LaunchctlError::NonZeroExit` from launchctl. Do NOT swallow this in the adapter — the caller decides. The `install` command treats `NonZeroExit` from `bootout` as fine; the `uninstall` command does the same. Document this in the doc comment.
- For `getenv`, the success-path stdout is `KEY=value` if the key is set, empty if it is not. Parse the output: split on the first `=`, take the suffix. If the suffix is empty, return `Ok(None)`. If the line is empty entirely, return `Ok(None)`. If the line does not contain `=`, return `LaunchctlError::NonZeroExit { subcommand: "getenv", code: Some(1), stderr: "unexpected output".into() }`.
- Unit tests for the target string formatting (no process spawn needed) using a `MockCommandBuilder` test helper OR a direct string-formatting test on a private helper `fn format_target(uid: u32, label: Option<&str>) -> String`.

### Tests

- `format_target(501, None) == "gui/501"`.
- `format_target(501, Some("com.example.agent")) == "gui/501/com.example.agent"`.
- Integration test `tests/launchctl_stub.rs` uses a stub launchctl shell script that writes its argv to a file and exits 0. Setting `DEV_PATH_LAUNCHCTL` to the stub path and pointing `SystemLaunchctl::new` at it: `setenv("PATH", "/x")` causes the stub to log `setenv PATH /x`.
- Stub script that exits 1: `setenv` returns `LaunchctlError::NonZeroExit` with `code: Some(1)` and captured stderr.
- Stub script that doesn't exist: `setenv` returns `LaunchctlError::Spawn`.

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

- [ ] grep confirms no `std::process::Command::new` with launchctl outside this module
- [ ] Stub integration test passes and asserts both argv and error propagation

## After Completion

Update PROGRESS.md row for T10 to `[x]`.
Commit: `feat(adapter-system-launchctl): implement src/adapters/system_launchctl.rs — systemlaunchctl real impl`
