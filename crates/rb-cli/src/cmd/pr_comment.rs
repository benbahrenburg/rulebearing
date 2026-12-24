//! `rulebearing pr-comment`: the body of the pull-request comment, for a front-end to post.
//!
//! - Contract: [plan 0004 § 1.6](../../../../docs/plans/pending/0004-wave-4-reach.md#16-interfaces-and-contracts-this-wave-freezes)
//! - Plan: [Wave 4, Step 6](../../../../docs/plans/pending/0004-wave-4-reach.md#22-steps-for-sub-wave-4b-the-pull-request-app-and-the-azure-devops-extension)
//! - Decisions: [ADR-0084](../../../../docs/adr/0084-the-pull-request-comment-is-rendered-by-the-binary.md),
//!   [ADR-0015](../../../../docs/adr/0015-stable-violation-id.md)
//! - Requirement: [FR-REACH-02](../../../../docs/prd.md#fr-reach-02)
//!
//! The comparison is `diff --base`'s ([`crate::cmd::diff`]): the same configuration on both sides,
//! the same cached base graph. [`rb_report::pr_comment`] writes the text. The command reads and
//! prints; it sends nothing. It is a report, so it exits 0 whatever it found; the gate is `cruise`.

use clap::Args;
use rb_report::pr_comment::{self, Receipt};

use crate::cli::ConfigArgs;
use crate::cmd::diff::{self, DiffArgs};
use crate::context::Context;
use crate::exit::RunExit;
use crate::{Outcome, write_output};

/// The exit codes of `pr-comment`, printed under its help.
pub const PR_COMMENT_EXIT_CODES: &str = "Exit codes:
  0       the comment was written, whatever it reports
  2       the revision is unknown, or a side cannot be cruised
  3       the configuration or the command line is invalid";

/// `pr-comment`.
#[derive(Debug, Clone, Default, Args)]
#[command(after_help = PR_COMMENT_EXIT_CODES)]
pub struct PrCommentArgs {
    /// The files, directories and globs to cruise on both sides (default: the working directory)
    #[arg(value_name = "FILES-OR-DIRECTORIES")]
    pub paths: Vec<String>,
    /// The revision the change is compared with: the pull request's target branch, or a commit
    #[arg(long, value_name = "REF", required = true)]
    pub base: String,
    /// One configuration, from the working tree, for both sides
    #[command(flatten)]
    pub config: ConfigArgs,
    /// File to write the comment to; - for stdout
    #[arg(short = 'f', long, value_name = "FILE", default_value = "-")]
    pub output_to: String,
    /// Check the base out and extract it even when the cache holds its graph, and do not write
    /// the entry
    #[arg(long)]
    pub no_cache: bool,
}

/// Runs `pr-comment`.
pub fn run(ctx: &mut Context<'_>, args: &PrCommentArgs) -> Outcome {
    let comparison = DiffArgs {
        inputs: args.paths.clone(),
        config: args.config.clone(),
        no_cache: args.no_cache,
        ..DiffArgs::default()
    };
    let (diff, approximate) = match diff::against_base(ctx, &comparison, &args.base) {
        Ok(found) => found,
        Err(mut outcome) => {
            outcome.stderr =
                outcome
                    .stderr
                    .replacen("rulebearing diff:", "rulebearing pr-comment:", 1);
            return outcome;
        }
    };
    let receipt = Receipt {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        approximate,
    };
    let mut stdout = String::new();
    let body = pr_comment::render(&diff, &receipt);
    if let Err(message) = write_output(ctx, &args.output_to, &body, &mut stdout) {
        return Outcome::failed(
            RunExit::Untrustworthy,
            format!("rulebearing pr-comment: {message}\n"),
        );
    }
    Outcome {
        stdout,
        stderr: String::new(),
        code: 0,
    }
}
