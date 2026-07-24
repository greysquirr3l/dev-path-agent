# T06 — src/domain/path.rs — pure PATH builder with curated + extra-paths config

> **Depends on**: T-domain-error.

## Goal

Pure, side-effect-free function that assembles a `Vec<PathBuf>` from a curated home-relative candidate list, an optional extra-paths config file, and guaranteed system directories. Pure except for read-only fs metadata checks; no env reads, no writes, no launchctl.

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

- [ ] Pure function of (home, system_dirs, filesystem state): no env reads, no writes, no process spawns
- [ ] Existence-filtered, order-preserving, deduplicated output
- [ ] System directories always present regardless of home contents
- [ ] Optional extra-paths config honored; absence is not an error

### Implementation

- Public API: `pub fn build_path(home: &Path, system_dirs: &[PathBuf]) -> Result<Vec<PathBuf>, DomainError>`. The pure-domain signature takes an explicit `system_dirs` slice — the caller (the run command) resolves the hardcoded system list once and passes it in. This keeps the domain function side-effect-free except for `fs::metadata` existence checks.
- Curated candidates (relative to home, in priority order): `[".local/bin", "bin", ".cargo/bin", "go/bin", ".pyenv/shims", ".nodenv/shims", ".bun/bin", "Library/pnpm", ".dotnet/tools", ".swiftly/bin", ".deno/bin", ".orbstack/bin", "google-cloud-sdk/bin", "Library/Android/sdk/platform-tools"]`. Keep as a `const &[&str]` slice so the list is trivially auditable. The `homebrew::discover_keg_only_bins` task feeds additions in via a separate `Vec<PathBuf>` parameter so this module stays homebrew-agnostic.
- Optional extra-paths config: `pub fn read_extra_paths(home: &Path) -> Result<Vec<PathBuf>, DomainError>`. Read `home/.config/dev-path/extra-paths` (one directory per line): trim whitespace, skip blank lines, skip lines starting with `#`, expand a leading `~/` to the home path. A missing file is `Ok(vec![])`, not `Err`. Invalid lines produce `DomainError::InvalidPathEntry` with the offending line number.
- After the curated list, append the extra-paths entries, then `system_dirs` last (unconditionally, no existence check). Include a candidate only if `Path::is_dir()`. Deduplicate preserving first occurrence (`Vec<PathBuf>` + `HashSet<PathBuf>` seen-set).
- Hard-deny clippy lints: never use `&vec[i]` or `&s[0..n]`. Use `.get(i)` with explicit handling. Never use `.unwrap()` on a `Result`/`Option` — `.is_dir()` returns `bool`, no unwrap needed, but `fs::read_to_string` returns `Result` and must use `?`.

### Tests

- Empty fake home (a fresh tempdir): result still ends with the system directories and contains `/usr/bin` and `/bin`.
- Fake home with `.cargo/bin` and `go/bin` created: both appear, in curated order, before `/opt/homebrew/bin` (guard the assertion so it also passes on machines without `/opt/homebrew`).
- A directory listed in both the curated list and extra-paths appears exactly once.
- extra-paths containing a `~/tools` line (dir created in fake home) and a `# comment` line: `tools` included, comment ignored, blank line skipped, line trimmed.
- A nonexistent directory in extra-paths is silently excluded (no error).
- A malformed line in extra-paths (e.g. starts with a `~` but no path component) returns `DomainError::InvalidPathEntry` with line number.
- Output contains no `::`, no leading `:`, no trailing `:` (verified via join-then-assert).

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

- [ ] All seven test scenarios from test_hints exist and pass
- [ ] Candidate lists are const slices, trivially auditable

## After Completion

Update PROGRESS.md row for T06 to `[x]`.
Commit: `feat(domain-path-builder): implement src/domain/path.rs — pure path builder with curated + extra-paths config`
