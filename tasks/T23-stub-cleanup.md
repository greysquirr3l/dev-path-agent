# T23 — Stub and placeholder cleanup

> **Depends on**: T-integration-wiring.

## Goal

Find and replace all stub implementations, placeholder code, TODO markers, and unimplemented functions. AI-generated code frequently leaves behind placeholder implementations that compile but don't actually work.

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

- [ ] No todo!() / unimplemented!() / NotImplementedError remaining in production code
- [ ] No functions that just return default/dummy values as placeholders
- [ ] No TODO/FIXME comments for work that should have been done in earlier tasks
- [ ] All code paths are reachable and functional

### Implementation

- Run a grep search for each stub pattern across the entire codebase.
- For each match, either implement the functionality or remove the dead code.
- Resolve or remove TODO/FIXME comments in `src/` before completing this task.
- Search for: `todo!()`
- Search for: `unimplemented!()`
- Search for: `panic!("not implemented")`
- Search for: `panic!("unimplemented")`
- Search for: `// TODO`
- Search for: `// FIXME`
- Search for: `// HACK`
- Search for: `// XXX`
- Search for: `Default::default() // placeholder`
- Search for: `unreachable!("stub")`

### Tests

- After cleanup, run the full test suite to confirm no test was relying on stub behavior.
- Add tests for any functions that were previously stubbed but are now implemented.

## Task kind: Audit

This task performs a security, dependency, or quality audit and produces a **findings document**.

Audit rules:

- Run the audit tool(s) listed in the task goal
- Document every finding: severity, location, and recommended fix — do not silently suppress warnings
- For security audits: cross-reference findings against the OWASP Top 10 checklist
- Produce a findings document at a well-defined path before marking this task complete
- The deliverable is the findings document, not a code feature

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

- [ ] grep for stub patterns returns zero matches in src/ (excluding tests)
- [ ] All previously-stubbed functions now have real implementations with tests
- [ ] Test suite passes with full coverage of formerly-stubbed code paths

## After Completion

Update PROGRESS.md row for T23 to `[x]`.
Commit: `feat(stub-cleanup): implement stub and placeholder cleanup`
