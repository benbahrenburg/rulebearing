//! The pull-request comment: the marker, the architecture diff, the fix for each new violation and
//! a receipt line.
//!
//! - Contract: [plan 0004 § 1.6](../../../docs/plans/pending/0004-wave-4-reach.md#16-interfaces-and-contracts-this-wave-freezes)
//!   (the comment body)
//! - Plan: [Wave 4, Step 6](../../../docs/plans/pending/0004-wave-4-reach.md#22-steps-for-sub-wave-4b-the-pull-request-app-and-the-azure-devops-extension)
//! - Decision: [ADR-0084](../../../docs/adr/0084-the-pull-request-comment-is-rendered-by-the-binary.md)
//! - Requirement: [FR-REACH-02](../../../docs/prd.md#fr-reach-02)
//!
//! The body holds what the design lists and nothing else. The front-ends that post it
//! (`frontends/github-pr-app`, `frontends/azure-devops-extension`) find their earlier comment by
//! [`MARKER`] and add nothing, so both platforms show the same text.

use std::fmt::Write as _;

use crate::diff::{Diff, Finding, cell, code, markdown_rows, side_text};

/// The first line of every comment: how a second run finds the first one's comment.
pub const MARKER: &str = "<!-- rulebearing:pr-comment v1 -->";

/// The longest body written, in bytes. GitHub refuses a comment over 65,536 characters.
pub const LIMIT: usize = 65_000;

/// Where `explain` is documented.
const EXPLAIN: &str = "https://benbahrenburg.github.io/rulebearing/cli.html#commands";

/// The rows each table and the fix list may show, tried in turn until the body fits [`LIMIT`].
const ROWS: [usize; 6] = [usize::MAX, 200, 50, 10, 1, 0];

/// What the receipt line says about the run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Receipt {
    /// The binary's version.
    pub version: String,
    /// Whether a side was read in source mode, so its edges are approximate.
    pub approximate: bool,
}

/// Prose from a rule, on one line, that cannot open an HTML comment or a tag.
fn prose(text: &str) -> String {
    cell(text).replace("\\|", "|").replace('<', "&lt;")
}

fn fix_block(out: &mut String, findings: &[Finding], rows: usize) {
    if findings.is_empty() {
        return;
    }
    out.push_str("\n### Fix\n\n");
    for f in findings.iter().take(rows) {
        let _ = writeln!(
            out,
            "- {} {}: {} ([explain]({EXPLAIN}): {})",
            code(&f.id),
            code(&f.rule),
            f.fix
                .as_deref()
                .map_or_else(|| "the rule has no `fix` text.".to_owned(), prose),
            code(&format!("rulebearing explain {}", f.rule)),
        );
    }
    if findings.len() > rows {
        let _ = writeln!(out, "\n{} more not shown.", findings.len() - rows);
    }
}

fn receipt_line(diff: &Diff, receipt: &Receipt) -> String {
    let mut line = format!("rulebearing {}", receipt.version);
    for (name, side) in [("base", &diff.base), ("head", &diff.head)] {
        if let Some(side) = side {
            let _ = write!(line, ", {name} {}", side_text(side));
        }
    }
    if receipt.approximate {
        line.push_str(", read in source mode, so its .NET edges are approximate");
    }
    line.push_str(".\n");
    line
}

/// The comment body for `diff`: at most [`LIMIT`] bytes, the tables shortened to fit and saying so.
pub fn render(diff: &Diff, receipt: &Receipt) -> String {
    let receipt = receipt_line(diff, receipt);
    if diff.is_empty() {
        return format!(
            "{MARKER}\nNo new violations, and no change to the architecture.\n\n{receipt}"
        );
    }
    let mut body = String::new();
    for rows in ROWS {
        body = format!("{MARKER}\n{}", markdown_rows(diff, rows));
        fix_block(&mut body, &diff.new_violations, rows);
        let _ = write!(body, "\n{receipt}");
        if body.len() <= LIMIT {
            break;
        }
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::{Edge, Side, markdown};
    use rb_model::Severity;

    fn finding(n: usize, fix: Option<&str>) -> Finding {
        Finding {
            id: format!("RB-{n:08}"),
            rule: "no-db".into(),
            severity: Severity::Error,
            from: format!("src/a{n}.ts"),
            to: "src/db.ts".into(),
            line: Some(1),
            column: None,
            fix: fix.map(str::to_owned),
        }
    }

    fn receipt() -> Receipt {
        Receipt {
            version: "1.2.3".into(),
            approximate: false,
        }
    }

    #[test]
    fn the_marker_is_a_contract() {
        assert_eq!(MARKER, "<!-- rulebearing:pr-comment v1 -->");
    }

    #[test]
    fn no_change_is_one_line_and_the_receipt() {
        let diff = Diff::default().with_sides(
            Side {
                revision: Some("main".into()),
                sha: Some("abc".into()),
            },
            Side::default(),
        );
        assert_eq!(
            render(&diff, &receipt()),
            "<!-- rulebearing:pr-comment v1 -->\nNo new violations, and no change to the architecture.\n\nrulebearing 1.2.3, base `main` at `abc`.\n"
        );
    }

    #[test]
    fn the_body_is_the_marker_the_diff_the_fixes_and_the_receipt() {
        let diff = Diff {
            new_violations: vec![
                finding(1, Some("Call the\nservice | not <!-- the db")),
                finding(2, None),
            ],
            ..Diff::default()
        };
        let body = render(
            &diff,
            &Receipt {
                approximate: true,
                ..receipt()
            },
        );
        let expected = format!(
            "{MARKER}\n{}\n### Fix\n\n- `RB-00000001` `no-db`: Call the service | not &lt;!-- the db ([explain]({EXPLAIN}): `rulebearing explain no-db`)\n- `RB-00000002` `no-db`: the rule has no `fix` text. ([explain]({EXPLAIN}): `rulebearing explain no-db`)\n\nrulebearing 1.2.3, read in source mode, so its .NET edges are approximate.\n",
            markdown(&diff)
        );
        assert_eq!(body, expected);
    }

    #[test]
    fn a_change_without_a_new_violation_has_no_fix_block() {
        let diff = Diff {
            resolved_violations: vec![finding(1, Some("x"))],
            ..Diff::default()
        };
        let body = render(&diff, &receipt());
        assert!(body.contains("### Resolved violations"));
        assert!(!body.contains("### Fix"));
    }

    #[test]
    fn a_large_diff_is_shortened_to_fit_with_its_counts_whole() {
        let diff = Diff {
            new_violations: (0..3000)
                .map(|n| finding(n, Some("Use the service")))
                .collect(),
            added_edges: (0..5000)
                .map(|n| Edge {
                    from: format!("src/a{n}.ts"),
                    to: "src/db.ts".into(),
                    line: None,
                    column: None,
                })
                .collect(),
            ..Diff::default()
        };
        let body = render(&diff, &receipt());
        assert!(body.len() <= LIMIT, "{}", body.len());
        assert!(body.contains("3000 new violations"));
        assert!(body.contains("5000 edges added"));
        assert!(body.contains("\n2800 more not shown.\n"));
        assert!(body.contains("\n4800 more not shown.\n"));
        assert!(body.ends_with("rulebearing 1.2.3.\n"));
        assert_eq!(body, render(&diff, &receipt()), "two runs differ");
    }

    #[test]
    fn rows_too_long_to_show_are_all_left_out() {
        let mut long = finding(1, None);
        long.from = "x".repeat(LIMIT);
        let diff = Diff {
            new_violations: vec![long],
            ..Diff::default()
        };
        let body = render(&diff, &receipt());
        assert!(body.len() <= LIMIT);
        assert!(body.contains("1 more not shown."));
    }
}
