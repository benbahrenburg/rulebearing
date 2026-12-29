//! One module per subcommand.
//!
//! - Plan: [Wave 1 § 2](../../../../docs/plans/implemented/0001-wave-1-typescript-parity.md#2-lead-developer-section-step-by-step-implementation)
//! - Plan: [Wave 2, Step 12](../../../../docs/plans/implemented/0002-wave-2-dotnet-python-element-rules.md#212-step-12-agent-subcommands-2g)
//!   (`docs`, `propose`, `place`, `decisions`, `test --generate`)
//! - Plan: [Wave 3, Step 4](../../../../docs/plans/implemented/0003-wave-3-operations-surface-inner-loop.md#21-steps-for-sub-wave-3a-cache---affected-diff---exit-code-mode-strict)
//!   (`diff`)
//! - Plan: [Wave 3, Step 8](../../../../docs/plans/implemented/0003-wave-3-operations-surface-inner-loop.md#22-steps-for-sub-wave-3b-the-remaining-reporters-and-the-sidecar)
//!   (`wrap-html`)
//! - Plan: [Wave 3, Steps 12 and 13](../../../../docs/plans/implemented/0003-wave-3-operations-surface-inner-loop.md#23-steps-for-sub-wave-3c-presets-lifecycle-fields-snapshot-and-changelog)
//!   (`rules --unused`, `snapshot`, `changelog`)
//! - Plan: [Wave 4, Step 6](../../../../docs/plans/pending/0004-wave-4-reach.md#22-steps-for-sub-wave-4b-the-pull-request-app-and-the-azure-devops-extension)
//!   (`pr-comment`)
//! - Requirement: [FR-CLI-01](../../../../docs/prd.md#fr-cli-01), [FR-CLI-07](../../../../docs/prd.md#fr-cli-07)

pub mod adopt;
pub mod attest;
pub mod baseline;
pub mod can_import;
pub mod catalogue;
pub mod changelog;
pub mod config;
pub mod count;
pub mod cruise;
pub mod decisions;
pub mod diff;
pub mod docs;
pub mod explain;
pub mod fix_plan;
pub mod fleet;
pub mod fmt;
pub mod generate;
pub mod guard;
pub mod hooks;
pub mod impact;
pub mod import;
pub mod init;
pub mod init_graph;
pub mod init_java;
pub mod place;
pub mod pr_comment;
pub use rb_rules::plain;
pub mod propose;
pub mod query;
pub mod rules;
pub mod snapshot;
pub mod summary;
pub mod test_rules;
pub mod wrap_html;
