# dev-path-agent

A macOS user LaunchAgent that exports a complete developer PATH to launchd at login, so GUI apps (VS Code, Finder-launched IDEs, Slack) inherit the same PATH as a login terminal.

See [IMPLEMENTATION_PLAN.md](IMPLEMENTATION_PLAN.md) for the design and [AGENTS.md](AGENTS.md) for the dev-facing rules (architecture, lint profile, conventions). Reference materials: [rust-catchup-1.78-1.96.0.md](docs/dev/rust-catchup-1.78-1.96.0.md), [rust-counterintuitive-patterns.md](docs/dev/rust-counterintuitive-patterns.md) — read-only pattern sources, never vendored.
