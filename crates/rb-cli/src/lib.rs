//! `rulebearing`: the command-line tool.
//!
//! - Architecture: [`docs/architecture.md#outputs-and-ci-contract`](../../../docs/architecture.md#outputs-and-ci-contract),
//!   [`#agent-surface`](../../../docs/architecture.md#agent-surface)
//! - Decisions: [ADR-0008](../../../docs/adr/0008-exit-code-contract.md),
//!   [ADR-0021](../../../docs/adr/0021-agent-surface-cli-first.md)
//! - Plans: [Wave 1](../../../docs/plans/implemented/0001-wave-1-typescript-parity.md) onward
//! - Requirements: [FR-CLI-01](../../../docs/prd.md#fr-cli-01) to [FR-CLI-08](../../../docs/prd.md#fr-cli-08)
//!
//! This library holds the dispatch and the exit-code table so the binary, the tests and the Node
//! binding (`rb-node`, [ADR-0010](../../../docs/adr/0010-crate-layout-and-extractor-boundary.md))
//! share one implementation; `main.rs` only moves bytes to the process.
//!
//! | Module | Does |
//! | --- | --- |
//! | [`affected`] | `--affected`: the changed files and the modules that reach them |
//! | [`api`] | dependency-cruiser's programmatic API, for the Node binding |
//! | [`cache`] | the worktree-aware graph cache the query commands read, and `cruise --cache` |
//! | [`cli`] | every flag, declared once |
//! | [`cmd`] | one module per subcommand |
//! | [`pipeline`] | the five stages as one call |
//! | [`plugin`] | `-T plugin:<path>`, a reporter run in the sandbox |
//! | [`configure`] | the configuration and the flags laid over it |
//! | [`context`] | the working directory, the clock, the terminal |
//! | [`exit`] | the exit-code table |
//! | `git` | every `git` the crate starts, without a hook's repository variables under test |
//! | [`graphviz`] | GraphViz' `dot`, for `x-dot-webpage` only ([ADR-0053](../../../docs/adr/0053-x-dot-webpage-draws-with-graphviz-dot.md)) |
//! | [`progress`] | `--progress` |
//! | [`protocol`] | the conformance harness's `validate` and `report` |
//! | [`serve`] | `serve --mcp` and `serve --lsp` over one warm graph |
//! | [`usage`] | usage counts: counted and printed, never sent ([ADR-0076](../../../docs/adr/0076-usage-counts-are-counted-and-printed-but-not-sent.md)) |

pub mod affected;
pub mod api;
pub mod cache;
pub mod cli;
pub mod cmd;
pub mod configure;
pub mod context;
pub mod exit;
pub mod git;
pub mod graphviz;
pub mod pipeline;
pub mod plugin;
pub mod progress;
pub mod protocol;
pub mod ratchets;
pub mod serve;
pub mod usage;
pub mod value;

use std::fmt::Write as _;

use clap::{CommandFactory as _, FromArgMatches as _, Parser};

use crate::cli::{Cli, Command, UsageCounts};
pub use crate::context::Context;
pub use crate::exit::RunExit;

/// Subcommands later waves deliver, with the wave. Asking for one says so and exits 2, so no
/// pipeline mistakes a missing command for a passing gate.
pub const LATER: &[(&str, u8)] = &[];

/// What a run printed and how it exited; separated from `main` so the dispatch is unit-tested.
#[derive(Debug, PartialEq, Eq)]
pub struct Outcome {
    /// Text for stdout.
    pub stdout: String,
    /// Text for stderr.
    pub stderr: String,
    /// Process exit code.
    pub code: u8,
}

impl Outcome {
    /// A successful run that printed `stdout`.
    pub fn printed(stdout: impl Into<String>) -> Self {
        Self {
            stdout: stdout.into(),
            stderr: String::new(),
            code: RunExit::Violations(0).code(),
        }
    }

    /// A failed run.
    pub fn failed(code: RunExit, stderr: impl Into<String>) -> Self {
        Self {
            stdout: String::new(),
            stderr: stderr.into(),
            code: code.code(),
        }
    }
}

/// Writes a report to `-` (stdout, collected in `stdout`) or to a file under the working
/// directory, creating its folder.
///
/// # Errors
/// A message naming the file when it cannot be written.
pub fn write_output(
    ctx: &Context<'_>,
    to: &str,
    text: &str,
    stdout: &mut String,
) -> Result<(), String> {
    if to == "-" || to.is_empty() {
        stdout.push_str(text);
        return Ok(());
    }
    let path = ctx.resolve(to);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    std::fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Dispatches the command line in `ctx`.
pub fn run_in(ctx: &mut Context<'_>, args: &[String]) -> Outcome {
    if args.is_empty() {
        return Outcome::printed(help());
    }
    if let Some((name, wave)) = LATER
        .iter()
        .find(|(n, _)| args.first().map(String::as_str) == Some(*n))
    {
        return Outcome::failed(
            RunExit::Untrustworthy,
            format!(
                "rulebearing {name}: arrives in wave {wave}; see docs/plans/pending/ for the plan that delivers it\n"
            ),
        );
    }
    let command_line = std::iter::once("rulebearing".to_owned()).chain(args.iter().cloned());
    let parsed = Cli::command()
        .try_get_matches_from(command_line)
        .and_then(|mut matches| {
            // The name first: reading the matches into `Cli` takes the subcommand out of them.
            let name = matches.subcommand_name().map(str::to_owned);
            Cli::from_arg_matches_mut(&mut matches).map(|cli| (cli, name))
        });
    let (cli, name) = match parsed {
        Ok(parsed) => parsed,
        Err(error) => {
            let text = error.render().to_string();
            return match error.kind() {
                clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion => {
                    Outcome::printed(text)
                }
                _ => Outcome::failed(RunExit::InvalidConfig, text),
            };
        }
    };
    let Some(command) = cli.command else {
        return match cli.usage_counts {
            Some(UsageCounts::Print) => usage::print(ctx),
            None => Outcome::failed(
                RunExit::InvalidConfig,
                Cli::command()
                    .error(
                        clap::error::ErrorKind::MissingSubcommand,
                        "a subcommand or --usage-counts is required",
                    )
                    .render()
                    .to_string(),
            ),
        };
    };
    let mut outcome = dispatch(ctx, command);
    if let Some(name) = &name {
        usage::finish(ctx, name, &mut outcome);
    }
    outcome
}

/// Runs one subcommand.
fn dispatch(ctx: &mut Context<'_>, command: Command) -> Outcome {
    match command {
        Command::Cruise(a) => cmd::cruise::run(ctx, &a),
        Command::Fmt(a) => cmd::fmt::run(ctx, &a),
        Command::Fleet(a) => cmd::fleet::run(ctx, &a),
        Command::Rules(a) => cmd::rules::run(ctx, &a),
        Command::Explain(a) => cmd::explain::run(ctx, &a),
        Command::Test(a) => cmd::test_rules::run(ctx, &a),
        Command::CanImport(a) => cmd::can_import::run(ctx, &a),
        Command::Count(a) => cmd::count::run(ctx, &a),
        Command::Serve(a) => {
            let mut output = Vec::new();
            let mut log = Vec::new();
            let origin = serve::Origin::of(ctx);
            let mut input = std::io::BufReader::new(&mut *ctx.stdin);
            let code = serve::run(origin, &a, &mut input, &mut output, &mut log);
            Outcome {
                stdout: String::from_utf8_lossy(&output).into_owned(),
                stderr: String::from_utf8_lossy(&log).into_owned(),
                code,
            }
        }
        Command::Query(a) => cmd::query::run(ctx, &a),
        Command::Config(c) => cmd::config::run(ctx, &c),
        Command::Hooks(c) => cmd::hooks::run(ctx, &c),
        Command::Guard(a) => cmd::guard::once(ctx, &a),
        Command::Summary(a) => cmd::summary::run(ctx, &a),
        Command::Impact(a) => cmd::impact::run(ctx, &a),
        Command::Place(a) => cmd::place::run(ctx, &a),
        Command::Fix(a) => cmd::fix_plan::run(ctx, &a),
        Command::Propose(a) => cmd::propose::run(ctx, &a),
        Command::Docs(a) => cmd::docs::run(ctx, &a),
        Command::Decisions(a) => cmd::decisions::run(ctx, &a),
        Command::Attest(a) => cmd::attest::run(ctx, &a),
        Command::Init(a) => cmd::init::run(ctx, &a),
        Command::Adopt(a) => cmd::adopt::run(ctx, &a),
        Command::Baseline(a) => cmd::baseline::run(ctx, &a),
        Command::Diff(a) => cmd::diff::run(ctx, &a),
        Command::PrComment(a) => cmd::pr_comment::run(ctx, &a),
        Command::Snapshot(a) => cmd::snapshot::run(ctx, &a),
        Command::Changelog(a) => cmd::changelog::run(ctx, &a),
        Command::Import(c) => cmd::import::run(ctx, &c),
        Command::WrapHtml(a) => cmd::wrap_html::run(ctx, &a),
        Command::Validate(a) => match protocol_input(ctx, &a) {
            Ok(text) => protocol::validate(&ctx.cwd, &text),
            Err(e) => Outcome::failed(
                RunExit::Untrustworthy,
                format!("rulebearing validate: cannot read the request: {e}\n"),
            ),
        },
        Command::Report(a) => match protocol_input(ctx, &a) {
            Ok(text) => {
                protocol::report(&ctx.cwd, a.output_type.as_deref().unwrap_or("err"), &text)
            }
            Err(e) => Outcome::failed(
                RunExit::Untrustworthy,
                format!("rulebearing report: cannot read the request: {e}\n"),
            ),
        },
    }
}

/// A protocol request: the `--input` file when given, else stdin.
fn protocol_input(ctx: &mut Context<'_>, args: &cli::ProtocolArgs) -> std::io::Result<String> {
    match &args.input {
        Some(file) => std::fs::read_to_string(ctx.resolve(file)),
        None => ctx.read_stdin(),
    }
}

/// Runs a command line that streams standard input to standard output (`wrap-html`) straight
/// through the process's streams, so an input of any size is never held in memory; `None` for
/// every other command line, which [`run_with_input`] then runs.
pub fn run_streaming(
    args: &[String],
    stdin: &mut dyn std::io::Read,
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
) -> Option<u8> {
    let command_line = std::iter::once("rulebearing".to_owned()).chain(args.iter().cloned());
    match Cli::try_parse_from(command_line).ok()?.command? {
        Command::Serve(serve) => {
            let (today, timestamp) = context::clock();
            let origin = serve::Origin {
                cwd: std::env::current_dir().unwrap_or_default(),
                today,
                timestamp,
            };
            let mut input = std::io::BufReader::new(stdin);
            Some(serve::run(origin, &serve, &mut input, stdout, stderr))
        }
        Command::WrapHtml(_) => Some(match cmd::wrap_html::stream(stdin, stdout) {
            Ok(()) => RunExit::Violations(0).code(),
            Err(e) => {
                let _ = std::io::Write::write_all(stderr, cmd::wrap_html::failure(&e).as_bytes());
                RunExit::Untrustworthy.code()
            }
        }),
        _ => None,
    }
}

/// Runs a command line that lives as long as its standard input (`guard --watch`), with the
/// process's own streams: a thread reads standard input to its end and the command stops then.
/// `None` for every other command line. The caller must not hold standard input's lock.
pub fn run_daemon(args: &[String]) -> Option<u8> {
    use std::io::{IsTerminal as _, Read as _};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let command_line = std::iter::once("rulebearing".to_owned()).chain(args.iter().cloned());
    let Some(Command::Guard(guard)) = Cli::try_parse_from(command_line).ok()?.command else {
        return None;
    };
    if !guard.watch {
        return None;
    }
    let closed = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&closed);
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin();
        let mut buffer = [0_u8; 4096];
        while matches!(stdin.read(&mut buffer), Ok(n) if n > 0) {}
        signal.store(true, Ordering::SeqCst);
    });
    let (today, timestamp) = context::clock();
    let mut empty: &[u8] = &[];
    let mut ctx = Context {
        cwd: std::env::current_dir().unwrap_or_default(),
        stdin: &mut empty,
        today,
        timestamp,
        color_terminal: std::io::stdout().is_terminal(),
        warm: None,
        usage: crate::usage::Recorder::default(),
    };
    let stop = || closed.load(Ordering::SeqCst);
    Some(cmd::guard::run(
        &mut ctx,
        &guard,
        &stop,
        &mut std::io::stderr(),
    ))
}

/// The top-level help.
pub fn help() -> String {
    let mut command = <Cli as clap::CommandFactory>::command();
    command.render_help().to_string()
}

/// Dispatches the command line in the process's environment.
pub fn run_with_input(args: &[String], stdin: &mut dyn std::io::Read) -> Outcome {
    use std::io::IsTerminal as _;
    let (today, timestamp) = context::clock();
    let mut ctx = Context {
        cwd: std::env::current_dir().unwrap_or_default(),
        stdin,
        today,
        timestamp,
        color_terminal: std::io::stdout().is_terminal(),
        warm: None,
        usage: crate::usage::Recorder::from_env(),
    };
    run_in(&mut ctx, args)
}

/// Kept for callers that pass no stdin.
pub fn run(args: &[String]) -> Outcome {
    let mut empty: &[u8] = &[];
    run_with_input(args, &mut empty)
}

/// Every subcommand name `--help` lists, then the later-wave ones.
pub fn subcommands() -> Vec<String> {
    let command = <Cli as clap::CommandFactory>::command();
    let mut names: Vec<String> = command
        .get_subcommands()
        .filter(|c| !c.is_hide_set())
        .map(|c| c.get_name().to_owned())
        .collect();
    names.extend(LATER.iter().map(|(n, _)| (*n).to_owned()));
    let _ = names.iter().fold(String::new(), |mut s, n| {
        let _ = write!(s, "{n} ");
        s
    });
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn protocol_requests_come_from_input_or_stdin() {
        let dir = std::env::temp_dir().join(format!("rb-protocol-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let request = r#"{"result":{"modules":[],"summary":{"violations":[],"error":0,"warn":0,"info":0,"ignore":0,"totalCruised":0,"totalDependenciesCruised":0,"optionsUsed":{}}},"options":null}"#;
        let file = dir.join("request.json");
        let _ = std::fs::write(&file, request);
        let path = file.to_string_lossy().into_owned();
        let from_file = run(&args(&["report", "-T", "json", "--input", &path]));
        let from_stdin = run_with_input(&args(&["report", "-T", "json"]), &mut request.as_bytes());
        assert_eq!(from_file.code, 0, "{}", from_file.stderr);
        assert_eq!(from_file.stdout, from_stdin.stdout);
        let missing = run(&args(&[
            "report",
            "-T",
            "json",
            "--input",
            "/no/such/request.json",
        ]));
        assert_eq!(missing.code, 2);
        assert!(
            missing.stderr.contains("cannot read the request"),
            "{}",
            missing.stderr
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn version_and_help_exit_zero() {
        let v = run(&args(&["--version"]));
        assert_eq!(v.code, 0);
        assert!(v.stdout.starts_with("rulebearing "));
        let h = run(&args(&["--help"]));
        assert_eq!(h.code, 0);
        assert!(h.stdout.contains("cruise"));
        assert!(h.stdout.contains("Exit codes"));
        assert_eq!(run(&[]).code, 0);
    }

    #[test]
    fn serve_is_a_subcommand_now() {
        // Wave 3 delivered serve: with no input it ends at once, having answered nothing.
        let o = run(&args(&["serve", "--mcp"]));
        assert_eq!(o.code, 0, "{}", o.stderr);
        assert!(o.stdout.is_empty());
        assert!(LATER.is_empty());
        assert!(subcommands().contains(&"cruise".to_owned()));
        assert!(subcommands().contains(&"serve".to_owned()));
    }

    #[test]
    fn unknown_subcommands_and_flags_are_invalid() {
        assert_eq!(run(&args(&["frobnicate"])).code, 3);
        assert_eq!(run(&args(&["cruise", "--no-such-flag"])).code, 3);
        let neither = run(&args(&["--"]));
        assert_eq!(neither.code, 3);
        assert!(
            neither
                .stderr
                .contains("a subcommand or --usage-counts is required"),
            "{}",
            neither.stderr
        );
    }

    #[test]
    fn usage_counts_print_and_a_counted_command_go_through_the_dispatch() {
        let dir = std::env::temp_dir().join(format!("rb-lib-usage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(dir.join(".git"));
        let _ = std::fs::write(
            dir.join("rulebearing.yaml"),
            "telemetry: { enabled: true }\nforbidden: []\n",
        );
        let mut empty: &[u8] = &[];
        let mut ctx = Context {
            cwd: dir.clone(),
            stdin: &mut empty,
            today: chrono::NaiveDate::from_ymd_opt(2026, 10, 11).unwrap_or_default(),
            timestamp: String::new(),
            color_terminal: false,
            warm: None,
            usage: usage::Recorder::default(),
        };
        let printed = run_in(&mut ctx, &args(&["--usage-counts", "print"]));
        assert_eq!(printed.code, 0, "{}", printed.stderr);
        assert!(printed.stdout.contains("\"period\": \"2026-10\""));
        assert!(!dir.join(".graph").exists(), "print writes nothing");
        let rules = run_in(&mut ctx, &args(&["rules"]));
        assert!(
            rules.stderr.contains("usage counts are on"),
            "{}",
            rules.stderr
        );
        let counted =
            std::fs::read_to_string(dir.join(".graph/usage/2026-10.json")).unwrap_or_default();
        assert!(counted.contains("\"rules\": 1"), "{counted}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn outcomes() {
        assert_eq!(Outcome::printed("x").code, 0);
        assert_eq!(Outcome::failed(RunExit::InvalidConfig, "e").code, 3);
    }
}
