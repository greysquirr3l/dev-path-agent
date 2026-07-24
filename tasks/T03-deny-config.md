# T03 — deny.toml — advisories, licenses, bans, sources

> **Depends on**: T-workspace-scaffold.

## Goal

A `deny.toml` at the repo root that runs in `cargo deny --all-features check` and catches the things `cargo audit` misses: license violations, banned crates, suspicious sources, duplicate versions.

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

- [ ] deny.toml present at repo root
- [ ] Advisories fetch enabled (no stale cache)
- [ ] License allow-list with the listed 9 licenses + no-copyleft stance
- [ ] Sources restricted to crates.io
- [ ] Pre-commit reminder comment about the stale-cache caveat

### Implementation

- Pin a fresh advisory database URL: `db = { url = "https://github.com/rustsec/advisory-db", rev = "HEAD", fetch = true }`. The `fetch = true` is the explicit fix for the stale-cache gotcha nick.md calls out — running locally without `fetch = true` can hide advisories that CI catches.
- `[licenses]` block: `version = 2`, `allow = ["MIT", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Unicode-DFS-2016", "Zlib", "CC0-1.0"]`, `confidence_threshold = 0.8`. Add `copyleft = "deny"` if the project's license stance is no-copyleft — rationale: dev-path-agent is MIT itself. Add `unlicensed = "deny"`.
- `[bans]` block: `multiple-versions = "warn"` (the resolution tree shouldn't have dups; warn rather than deny because transitive deps may collide, but investigate each). `wildcards = "deny"`. `banned = []` initially but list `openssl` as a soft notice (the plist crate has no native-tls dep, so OpenSSL should not appear — `notice = "avoid pure-openssl deps; use rustls where possible"`).
- `[sources]` block: `unknown-registry = "deny"`, `unknown-git = "warn"`, `allow-registry = ["https://github.com/rust-lang/crates.io-index"]`, `allow-git = []`.
- `[advisories]` block: `ignore = []` initially; revisions-list mode by default. Comment near the top: "if removing an `ignore` entry, re-run with network access first — local cache may be stale (see nick.md → cargo-deny advisory database gotcha)."
- Run `cargo deny --all-features check` after writing the file and confirm exit 0. Add a comment in the file listing the exact command (`cargo deny --all-features check`) so future readers know what to invoke.

### Tests

- `cargo deny --all-features check` exits 0 on a clean checkout.
- Running `cargo deny check` (without `--all-features`) also exits 0 AND produces zero `advisory-not-detected` warnings (i.e. the fresh fetch is working).
- Two runs in a row with no network show the second run is reproducible (cached advisories are enough).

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

- [ ] cargo deny --all-features check exits 0
- [ ] deny.toml explicitly enables advisory fetch (db.fetch = true)

## After Completion

Update PROGRESS.md row for T03 to `[x]`.
Commit: `feat(deny-config): implement deny.toml — advisories, licenses, bans, sources`
