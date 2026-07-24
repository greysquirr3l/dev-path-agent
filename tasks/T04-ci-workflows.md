# T04 — GitHub Actions: full preflight on every push, auto-tag + release

> **Depends on**: T-workspace-scaffold, T-deny-config.

## Goal

Two workflows: ci.yml (replicates the local preflight on push/PR) and auto-tag + release.yml (the workflow_run pattern from nick.md so GITHUB_TOKEN tag pushes still trigger the release workflow).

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

- [ ] ci.yml runs the full preflight chain (fmt + build + test + clippy + audit + deny)
- [ ] auto-tag.yml + release.yml use the workflow_run pattern from nick.md
- [ ] All actions pinned to SHAs
- [ ] Least-privilege permissions on every workflow

### Implementation

- .github/workflows/ci.yml triggers on push and pull_request. Uses `dtolnay/rust-toolchain@stable` with `rust: 1.96.0` pinned. Steps: checkout, install Rust 1.96.0, cache `~/.cargo/registry` and `~/.cargo/git` and `target/`, install `cargo-deny` (`taiki-e/install-action@cargo-deny`), `cargo fmt --all --check`, `cargo build --workspace`, `cargo test --workspace`, `cargo clippy --workspace --all-targets --` (the full preflight lint command pasted verbatim), `cargo audit`, `cargo deny --all-features check` (this is the fresh-advisory-fetch run, the one that catches what local cache misses). Add `--locked` to test/build to catch lockfile drift.
- .github/workflows/auto-tag.yml triggers on `workflow_run: workflows: [ci], types: [completed]`. Resolve-tag job: pull the SHA from `github.event.workflow_run.head_sha`, run `git tag v$(cargo metadata --no-deps --format-version=1 | jq -r '.packages[0].version')` (or read from Cargo.toml via a simple grep), `git push origin <tag>`. Use `contents: write` permissions. Pin the action to a SHA, not a tag.
- .github/workflows/release.yml triggers on `workflow_run: workflows: [auto-tag.yml], types: [completed]`. Build a release binary on `macos-latest` (the target audience), upload as a release artifact. Pin actions to SHAs.
- The auto-tag → release pattern is the explicit fix for the GITHUB_TOKEN tag-push loop-prevention gotcha in nick.md. The `pull_request_target` / `workflow_run` security guidance from nick.md is also relevant: auto-tag and release must use `permissions: contents: write` ONLY, not `pull-requests: write` or `packages: write`, following least-privilege.
- Add deny.toml check to the lint job as a separate step so a config change breaks the build separately from a code change.

### Tests

- ci.yml YAML parses (`yamllint` or `python -c 'import yaml; yaml.safe_load(open(".github/workflows/ci.yml"))'`).
- Denial step in ci.yml runs `cargo deny --all-features check`.
- auto-tag.yml and release.yml reference each other via `workflow_run` (verified by grep).
- No workflow uses `pull_request_target` with untrusted `head_ref`/`head_repo` checkout.
- All `uses:` lines pin to a 40-char SHA, not a mutable tag.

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

- [ ] YAML parses for all three workflow files
- [ ] release.yml has on: workflow_run explicitly pointing at auto-tag.yml

## After Completion

Update PROGRESS.md row for T04 to `[x]`.
Commit: `feat(ci-workflows): implement github actions: full preflight on every push, auto-tag + release`
