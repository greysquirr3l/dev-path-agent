# Security

## Surface

`dev-path-agent` is a local CLI plus a per-user macOS LaunchAgent. There is
no network listener, no HTTP server, no remote API call anywhere in it. It
has no web-facing surface at all.

## Privilege level

Every subcommand — `run`, `print`, `install`, `uninstall`, `status` —
operates at the current user's own privilege level. Nothing in this tool
requires or requests `sudo`. The plist it installs is a per-user LaunchAgent
under `~/Library/LaunchAgents`, loaded into the `gui/<uid>` launchd domain —
not a system-wide LaunchDaemon under `/Library/LaunchDaemons`, which would
require root to install and would apply to every user on the machine.

## Bounding box

What the tool can do, and nothing more:

- Read and write files under the invoking user's own home directory:
  `~/Library/Application Support/dev-path-agent` (installed binary),
  `~/Library/LaunchAgents` (the plist), `~/Library/Logs` (structured JSON
  log and raw launchd stdout/stderr), and the optional
  `~/.config/dev-path/extra-paths` config file.
- Invoke `launchctl` (`setenv`, `unsetenv`, `getenv`, `bootstrap`, `bootout`,
  `kickstart`, `print`), always scoped to the current user's `gui/<uid>`
  session — never the system domain, never another user's session.
- Invoke `plutil -lint` to validate the rendered plist before it's written,
  at install time only.

What it cannot do: touch any other user's session or files, modify a
system-level launchd domain, escalate privilege, or write to any path the
invoking user doesn't already own. There is no code path that constructs a
`sudo` invocation or targets `/Library/LaunchDaemons`.

## Threat model

`~/.config/dev-path/extra-paths` is user-controlled and can add arbitrary
directories to PATH, ahead of the hardcoded system directories. This is
deliberate — it is the entire point of the file, the customization
mechanism described in the README — not a vulnerability introduced by this
tool. The direct implication: anyone (or anything) able to write to that
file, running as the invoking user, can shadow any command normally resolved
from PATH for that user's GUI session. This is exactly the same trust model
a shell's own `PATH` already has; `dev-path-agent` doesn't widen it, it just
publishes the result to `launchd` as well.

The same reasoning applies to the curated home-relative candidate
directories (`~/.local/bin`, `~/bin`, `~/.cargo/bin`, etc.): this tool trusts
the user's own home directory the same way an interactive shell already
does. It does not add write access anywhere that shell-based PATH resolution
didn't already implicitly trust.

## Supply chain

`cargo audit` and `cargo-deny` (configuration in `deny.toml`, checking
advisories, licenses, bans, and sources) run in CI on every push. See
`deny.toml` at the repo root for the exact policy.

## Secrets and privacy

There are no credentials, API keys, or auth tokens anywhere in this tool's
design — nothing to leak.

The one privacy-relevant design choice: the full computed PATH is
deliberately never written to the log file in full. A PATH can reveal
installed tooling and home-directory usernames (`/Users/<name>/...` appears
in almost every entry). The log records only a blake3 hash of the PATH and
its entry count (`tier=curated-only entries=71 path_hash=...`), enough to
confirm a run happened and roughly what it produced, without persisting the
PATH's contents to disk.
