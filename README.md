# dev-path-agent

A macOS user LaunchAgent and CLI that publishes a complete developer PATH to
the launchd user session at login, so GUI apps launched from Finder or the
Dock (VS Code, Slack, IntelliJ, anything not started from a terminal) see the
same PATH as a login shell.

## Why

macOS GUI apps are launched by `launchd`, not by your shell. `launchd`'s user
session starts with a minimal PATH — it never sources `.zshrc`, `.bashrc`, or
any shell init file. Anything installed via Homebrew, `rustup`, `pyenv`,
`nodenv`, `nvm`-style shims, or a language-specific package manager is
invisible to a GUI app until something tells `launchd` otherwise.

`dev-path-agent` computes a full developer PATH and publishes it with
`launchctl setenv PATH <value>`, which sets an environment variable in the
current user's `gui/<uid>` launchd session. Every process `launchd` starts
afterward — including GUI apps — inherits it.

## Install

```
cargo build --release
./target/release/dev-path-agent install
```

`install` copies the release binary to
`~/Library/Application Support/dev-path-agent/dev-path-agent`, renders and
validates a `LaunchAgent` plist, writes it to
`~/Library/LaunchAgents/com.nickcampbell.dev-path.plist`, and loads it into
the current user's launchd session. It runs the agent once immediately
(`RunAtLoad`) and verifies the PATH was actually published before reporting
success. Running `install` again is safe — it converges to the same state
rather than erroring or duplicating anything.

## Uninstall

```
./target/release/dev-path-agent uninstall
```

Unloads the agent, removes the plist (and its `.bak` backup, if any) and the
installed binary's prefix directory, and clears the launchd PATH override
with `launchctl unsetenv PATH`. Safe to run even if nothing is installed.
Log files under `~/Library/Logs` are left in place.

## How PATH is computed

PATH is built in three tiers, each one a fallback for the one before it. The
tier actually used on a given run is logged, never silently swallowed:

1. **`login-plus-curated`** — a real login shell (`$SHELL -l -c 'printf %s
   "$PATH"'`) is captured under a hard timeout (`DEV_PATH_TIMEOUT`, default
   10s) and validated strictly (single line, non-empty, under 8000 bytes,
   contains `/usr/bin`, restricted character set). If it passes, its entries
   are merged first with the curated list below.
2. **`curated-only`** — used when capture fails, times out, or fails
   validation. An existence-filtered list of common tool directories under
   `$HOME` (cargo, go, pyenv, nodenv, Homebrew, etc.), the optional
   `~/.config/dev-path/extra-paths` file, hardcoded system directories, and
   dynamically discovered keg-only Homebrew formula `bin` directories.
3. **`safe-fallback`** — used only if PATH computation fails outright (for
   example `HOME` can't be resolved) or a final sanity check finds `/usr/bin`
   missing from the computed result. A hardcoded floor:
   `/usr/local/bin:/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin:/sbin`.

The `run` subcommand (what `launchd` invokes) always exits 0, on every tier,
including total failure. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for
the full curated candidate list, the Homebrew discovery mechanism, and the
module layout.

To see what would be published without touching launchd, run:

```
./target/release/dev-path-agent print
```

`print` computes the same PATH `run` would publish, writes it to stdout and
the chosen tier plus entry count to stderr, and has zero side effects.

## Customization

### `~/.config/dev-path/extra-paths`

An optional file, one directory per line. Lines starting with `#` and blank
lines are ignored. `~/` is expanded to the home directory. Non-existent
directories are silently skipped. Lines longer than 4096 characters are
rejected.

```
# ~/.config/dev-path/extra-paths
~/projects/internal-tool/bin
/opt/company-toolchain/bin
```

Entries here are added to the curated tier, after the built-in candidate
list and before the hardcoded system directories.

### Environment variables

All flags below also accept these as environment variables — useful for
`install`/`uninstall` in scripts, or for overriding paths in a sandboxed test
run.

| Variable | Purpose | Default |
|---|---|---|
| `DEV_PATH_DRY_RUN` | Skip mutations; print what would happen | `false` |
| `DEV_PATH_PREFIX` | Override install prefix | `~/Library/Application Support/dev-path-agent` |
| `DEV_PATH_AGENT_DIR` | Override LaunchAgents directory | `~/Library/LaunchAgents` |
| `DEV_PATH_LAUNCHCTL` | Override the launchctl binary path | `/bin/launchctl` |
| `DEV_PATH_LOG` | Override the structured JSON log path | `~/Library/Logs/dev-path-agent.log` |
| `DEV_PATH_TIMEOUT` | Login-shell capture hard timeout, in seconds (integer) | `10` |
| `DEV_PATH_UID` | Override the resolved UID (integer) | real current UID |
| `DEV_PATH_SKIP_PLUTIL` | Skip `plutil -lint` validation of the rendered plist at install time | `false` |

`DEV_PATH_DRY_RUN` accepts boolish values, case-insensitive:
`1`/`0`, `true`/`false`, `yes`/`no`, `on`/`off`.

`SHELL` (the standard, non-prefixed Unix environment variable) is also read
once, to determine which login shell to capture from. Defaults to `/bin/zsh`
if unset.

Flags:

```
dev-path-agent run       [--dry-run]
dev-path-agent print     [--dry-run]           # accepted, no effect: print is already read-only
dev-path-agent install   [--dry-run] [--prefix <path>] [--agent-dir <path>]
dev-path-agent uninstall [--dry-run] [--prefix <path>] [--agent-dir <path>]
dev-path-agent status
```

## Limitations

- **Already-running GUI apps don't pick up a new PATH.** `launchctl setenv`
  only affects processes `launchd` starts *after* the call. Relaunch the app
  to see the change.
- **`setenv` is scoped to the launchd user session.** It has no effect on
  `sudo`, system daemons (`launchd`'s system domain), other users' sessions,
  or a Terminal's own interactive shell (your shell already builds its own
  PATH from your shell config).
- **Changes to shell config (`.zshrc`, `.cargo/env`, etc.) aren't picked up
  automatically.** The published PATH reflects whatever `run` computed at the
  time it last executed — normally at login. To apply changes immediately
  without logging out:

  ```
  launchctl kickstart -k gui/$UID/com.nickcampbell.dev-path
  ```

## Troubleshooting

Check whether the agent is loaded and what PATH it currently holds:

```
./target/release/dev-path-agent status
```

Inspect the loaded LaunchAgent directly:

```
launchctl print gui/$UID/com.nickcampbell.dev-path
```

Logs:

- `~/Library/Logs/dev-path-agent.log` — structured JSON, one event per line
  (`tier`, `entries`, `path_hash` — the PATH itself is never logged in full).
- `~/Library/Logs/dev-path-agent.launchd.log` — raw stdout/stderr from the
  launchd-invoked process.

Force an immediate re-run after a shell config change, without logging out:

```
launchctl kickstart -k gui/$UID/com.nickcampbell.dev-path
```

## Alternatives considered

`launchctl config user path <value>` sets a system-wide user PATH override.
It requires `sudo`, requires a reboot to take effect, and applies to every
user on the machine, not just the one running the command.
`dev-path-agent` deliberately uses `launchctl setenv` in the per-user
`gui/<uid>` session instead: no `sudo`, effective at next login (or
immediately via `kickstart -k` above), scoped to a single user.

## Development

See [AGENTS.md](AGENTS.md) for contributor rules — build/test/lint commands,
code style, and the consumer-owned port pattern. Architecture details are in
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md); the security model is in
[docs/SECURITY.md](docs/SECURITY.md). Live install evidence from this
machine is in [docs/e2e-verification.md](docs/e2e-verification.md).
