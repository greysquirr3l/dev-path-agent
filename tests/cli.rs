// tests/cli.rs — assert_cmd smoke test: `--help` lists all five subcommands.
//
// The plan's hard-deny stance (unwrap_used, expect_used) applies to production
// code; tests may panic on setup failures that indicate a broken build
// environment. The module-level allow documents the rationale per the project
// rules.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "test-only: setup failures here mean the binary is not built, not a runtime bug"
)]

use assert_cmd::Command;

fn dev_path_agent() -> Command {
    Command::cargo_bin("dev-path-agent")
        .expect("dev-path-agent binary must be built before integration tests run")
}

#[test]
fn help_lists_all_five_subcommands() {
    let out = dev_path_agent()
        .arg("--help")
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();

    let help = String::from_utf8(out).expect("help is utf-8");

    for sub in ["run", "print", "install", "uninstall", "status"] {
        assert!(
            help.contains(sub),
            "--help output must list `{sub}`; got:\n{help}"
        );
    }
}

#[test]
fn dry_run_via_env_var_accepted() {
    // clap reads DEV_PATH_DRY_RUN via #[arg(env = ...)] on the CommonOpts
    // field. We don't assert anything about the value — just that the
    // command parses and exits 0 with dry-run on a no-op stub.
    dev_path_agent()
        .env("DEV_PATH_DRY_RUN", "1")
        .arg("status")
        .assert()
        .success();
}

#[test]
fn all_subcommands_parse() {
    for sub in ["run", "print", "install", "uninstall", "status"] {
        dev_path_agent().arg(sub).assert().success();
    }
}
