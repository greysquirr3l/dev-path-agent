# T21 — README + docs/ — usage, behavior, limitations, ARCHITECTURE, SECURITY

> **Depends on**: T-e2e-verify.

## Goal

Reader-facing docs that let someone install, verify, customize, and remove the agent without reading the source.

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

- [ ] README, docs/ARCHITECTURE.md, docs/SECURITY.md all present
- [ ] Install, uninstall, customization, limitations, and troubleshooting sections in README
- [ ] DEV_PATH_* override table complete and accurate against the code
- [ ] All commands reference the com.nickcampbell.dev-path label consistently

### Implementation

- README.md sections: What it does and why (GUI apps don't inherit shell PATH; launchctl setenv fixes the user session); Install (cargo build --release && ./target/release/dev-path-agent install) and Uninstall; How PATH is computed (three tiers: login-shell capture → curated list → safe fallback, with the full curated list); Customization (`~/.config/dev-path/extra-paths` format with an example, `DEV_PATH_*` environment overrides table); Limitations (already-running apps must be relaunched; setenv applies to the launchd user session only, not sudo/system daemons; shell-config changes are picked up at next login or via kickstart); Troubleshooting (log locations, dev-path-agent status, launchctl print, kickstart); Alternatives considered (`launchctl config user path` needs sudo and a reboot and applies system-wide — deliberately not used). Pointer to AGENTS.md for the dev-facing rules.
- docs/ARCHITECTURE.md: the single-crate layout, the hexagonal modules inside src/, the consumer-owned port pattern, the failure-tier cascade diagram. Brief — this is a reference, not a tutorial.
- docs/SECURITY.md: the security model (no web-facing surface, no privilege escalation, no sudo-touching); the bounding box (dev-path-agent can only modify the launchd user session, can only write to user-owned paths, can only execute the commands blessed by the plist template); the threat model (a malicious `~/.config/dev-path/extra-paths` directory can shadow any PATH entry — that's a user choice, document it). Reference the deny.toml and the cargo audit + cargo-deny pipeline as the supply-chain defense.
- Include the exact one-liner for applying changes without logging out: `launchctl kickstart -k gui/$UID/com.nickcampbell.dev-path`.
- Keep it factual and terse. No marketing language.

### Tests

- Every command shown in the README is copy-paste runnable (correct paths, correct label).
- docs/ARCHITECTURE.md hex layout matches the actual src/ tree.
- docs/SECURITY.md's bounding box matches the actual capabilities (no overclaiming).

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

- [ ] A reader could install, customize, verify, and remove the agent using only the README
- [ ] ARCHITECTURE.md's hex layout matches src/ tree
- [ ] SECURITY.md's bounding box is precise and matches the actual code

## After Completion

Update PROGRESS.md row for T21 to `[x]`.
Commit: `feat(readme-docs): implement readme + docs/ — usage, behavior, limitations, architecture, security`
