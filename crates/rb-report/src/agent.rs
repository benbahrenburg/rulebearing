//! `agent`: violations shaped for a model, grouped by rule, cheapest fix first, token-budgeted.
//!
//! - Contract: [Wave 1 plan § 1.5](../../../docs/plans/implemented/0001-wave-1-typescript-parity.md#15-interfaces-and-contracts-frozen-by-this-wave)
//!   (the shape, fix-cost ordering, `--max-findings`)
//! - Source: [design § Precision an agent can act on](../../../docs/artifacts/design.md#precision-an-agent-can-act-on),
//!   [design § The agentic engineering hat](../../../docs/artifacts/design.md#the-agentic-engineering-hat-turn-two)
//! - Decision: [ADR-0021](../../../docs/adr/0021-agent-surface-cli-first.md)
//! - Requirement: [FR-OUT-02](../../../docs/prd.md#fr-out-02)
//!
//! Each violation carries `cost`: `edgesToMove` (one for a dependency, the steps of the cycle or
//! the reachability path, zero for a module finding) plus `targetFanIn` (how many modules depend on
//! the target), summed into `score`. Violations are ordered by `score`, then `from` and `to`; rules
//! by their cheapest violation, then `priority`, then name. `maxFindings` caps each rule's shown violations; `count`
//! keeps the total and `budget.truncated` says whether anything was cut.
//!
//! When a language was read in source mode (`summary.inspected.<language>.mode` is `source`),
//! the report opens with `approximate`, a sentence saying the findings are namespace-level and
//! compiled mode is the gate, and each finding on an edge marked `approximate` carries
//! `approximate: true`
//! ([Wave 3 § 1.4](../../../docs/plans/implemented/0003-wave-3-operations-surface-inner-loop.md#the-inner-loop-on-a-large-net-solution),
//! [ADR-0011](../../../docs/adr/0011-read-dotnet-assemblies-not-source.md)).
//!
//! A finding on a declared edge carries `declared: true` and `declaredKind` beside its
//! `dependencyKind` ([ADR-0078](../../../docs/adr/0078-fleet-and-declared-edges.md),
//! `crate::declared`). A rule found by name in `summary.ruleSetUsed` gives its group its `fix`
//! and decision. `not-in-allowed` names the `allowed` list, whose entries have no name: its group
//! takes the `fix` and decision of its cheapest violation, each of which carries the text of the
//! entry that applies to it, and a finding whose own `fix` differs carries it
//! ([reporters.md § `allowed` and `fix`](../../../docs/reporters.md#allowed-and-fix)).

use std::collections::HashMap;

use serde_json::{Map, Value, json};

use crate::{Edges, Rendered, find_rule, priority, severity, text};

/// The default number of violations shown per rule.
pub const DEFAULT_MAX_FINDINGS: usize = 5;

fn fan_in(result: &Value) -> HashMap<String, usize> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for module in result
        .get("modules")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        for d in module
            .get("dependencies")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            *counts.entry(text(d, "resolved")).or_default() += 1;
        }
    }
    counts
}

/// The header of a report whose graph was read, in part, from source.
pub const APPROXIMATE: &str = "approximate: .NET was read from source (--mode source), so its findings are namespace-level and may miss or add an edge a build would not; compiled mode is the gate";

fn read_from_source(summary: &Value) -> bool {
    summary
        .get("inspected")
        .and_then(Value::as_object)
        .is_some_and(|languages| {
            languages
                .values()
                .any(|r| r.get("mode").and_then(Value::as_str) == Some("source"))
        })
}

fn steps(v: &Value, key: &str) -> usize {
    v.get(key).and_then(Value::as_array).map_or(0, Vec::len)
}

/// One violation as a finding: its rule's name and severity, its score, and the finding; `None`
/// for an `ignore` violation.
fn finding(
    index: &Edges<'_>,
    fan: &HashMap<String, usize>,
    v: &Value,
) -> Option<(String, String, u64, Value)> {
    let sev = severity(v);
    if sev == "ignore" {
        return None;
    }
    let from = text(v, "from");
    let to = text(v, "to");
    let edges = match v.get("type").and_then(Value::as_str) {
        Some("module") => 0,
        Some("cycle") => steps(v, "cycle"),
        Some("reachability") => steps(v, "via"),
        _ => 1,
    };
    let target_fan_in = if v.get("type").and_then(Value::as_str) == Some("module") {
        0
    } else {
        fan.get(&to).copied().unwrap_or(0)
    };
    let score = (edges + target_fan_in) as u64;
    let (line, column) = index
        .position(&from, &to)
        .map_or((Value::Null, Value::Null), |(l, c)| (json!(l), json!(c)));
    let found = index.get(&from, &to);
    let mut finding = json!({
        "id": v.get("id").cloned().unwrap_or(Value::Null),
        "from": from, "to": to, "line": line, "column": column,
        "member": Value::Null,
        "dependencyKind": found.and_then(|d| d.get("dependencyKind").cloned()).unwrap_or(Value::Null),
        "cost": { "edgesToMove": edges, "targetFanIn": target_fan_in, "score": score }
    });
    if found
        .and_then(|d| d.get("approximate"))
        .and_then(Value::as_bool)
        == Some(true)
        && let Some(object) = finding.as_object_mut()
    {
        object.insert("approximate".into(), json!(true));
    }
    if crate::declared::on_one_edge(v)
        && let Some(kinds) = index.declared(&from, &to)
        && let Some(object) = finding.as_object_mut()
    {
        object.insert("declared".into(), json!(true));
        if !kinds.is_empty() {
            object.insert("declaredKind".into(), json!(kinds.join(", ")));
        }
    }
    let name = v.get("rule").map(|r| text(r, "name")).unwrap_or_default();
    Some((name, sev, score, finding))
}

/// One finding with its weight and its violation's own `fix` and decision token.
type Weighed = (u64, Value, Option<String>, Option<String>);

/// One rule's findings: name, severity, and each finding with its weight.
type Group = (String, String, Vec<Weighed>);

/// A string field of a violation.
fn own(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// Renders `agent`.
pub fn render(result: &Value, max_findings: usize) -> Rendered {
    let summary = result.get("summary").cloned().unwrap_or(Value::Null);
    let rule_set = summary.get("ruleSetUsed");
    let fan = fan_in(result);
    let index = Edges::of(result);
    let mut groups: Vec<Group> = Vec::new();
    for v in summary
        .get("violations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some((name, sev, score, finding)) = finding(&index, &fan, v) else {
            continue;
        };
        let weighed = (score, finding, own(v, "fix"), own(v, "decision"));
        match groups.iter_mut().find(|(n, _, _)| *n == name) {
            Some((_, _, list)) => list.push(weighed),
            None => groups.push((name, sev, vec![weighed])),
        }
    }
    for (_, _, list) in &mut groups {
        list.sort_by(|(a, x, _, _), (b, y, _, _)| {
            a.cmp(b)
                .then_with(|| text(x, "from").cmp(&text(y, "from")))
                .then_with(|| text(x, "to").cmp(&text(y, "to")))
        });
    }
    groups.sort_by(|(na, _, a), (nb, _, b)| {
        let min = |l: &Vec<Weighed>| l.first().map_or(u64::MAX, |(s, _, _, _)| *s);
        min(a)
            .cmp(&min(b))
            .then_with(|| priority(rule_set, na).cmp(&priority(rule_set, nb)))
            .then_with(|| na.cmp(nb))
    });
    let mut truncated = false;
    let rules: Vec<Value> = groups
        .into_iter()
        .map(|(name, sev, list)| {
            let count = list.len();
            let rule = find_rule(rule_set, &name);
            let comment = rule.and_then(|r| r.get("comment")).and_then(Value::as_str);
            // A rule found by name gives its own `fix` and decision. A violation of `allowed`
            // names no rule (`not-in-allowed`): the engine put the text of the entry that applies
            // on each violation, and the cheapest one's is the rule's here.
            let fix = match rule {
                Some(rule) => rule.get("fix").and_then(Value::as_str).map(str::to_owned),
                None => list.first().and_then(|(_, _, fix, _)| fix.clone()),
            };
            let decision = match rule {
                Some(_) => comment.and_then(crate::decision),
                None => list
                    .first()
                    .and_then(|(_, _, _, decision)| decision.clone()),
            };
            let shown: Vec<Value> = list
                .into_iter()
                .take(max_findings)
                .map(|(_, mut finding, own_fix, _)| {
                    // A violation whose own `fix` differs from the rule's (another `allowed`
                    // entry applies to it) carries its own.
                    if let Some(own_fix) = own_fix.filter(|f| Some(f) != fix.as_ref())
                        && let Some(object) = finding.as_object_mut()
                    {
                        object.insert("fix".into(), json!(own_fix));
                    }
                    finding
                })
                .collect();
            truncated |= shown.len() < count;
            let fix = fix.map_or(Value::Null, Value::String);
            let decision = decision.map_or(Value::Null, Value::String);
            let mut out = Map::new();
            out.insert("name".into(), json!(name));
            out.insert("severity".into(), json!(sev));
            out.insert("count".into(), json!(count));
            out.insert("shown".into(), json!(shown.len()));
            out.insert("fix".into(), fix);
            out.insert("decision".into(), decision);
            out.insert("violations".into(), Value::Array(shown));
            Value::Object(out)
        })
        .collect();
    let mut report = Map::new();
    if read_from_source(&summary) {
        report.insert("approximate".into(), json!(APPROXIMATE));
    }
    let body = json!({
        "inspected": summary.get("inspected").cloned().unwrap_or_else(|| json!({})),
        "vacuousRules": summary.get("vacuousRules").cloned().unwrap_or_else(|| json!([])),
        "rules": rules,
        "budget": { "maxFindings": max_findings, "truncated": truncated }
    });
    if let Value::Object(fields) = body {
        report.extend(fields);
    }
    let mut output = serde_json::to_string_pretty(&Value::Object(report)).unwrap_or_default();
    output.push('\n');
    Rendered {
        output,
        exit_code: crate::advised_count(&summary),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grouped_cost_ordered_and_budgeted() -> Result<(), serde_json::Error> {
        let result = json!({
            "modules": [
                { "source": "a", "dependencies": [{ "resolved": "hub", "line": 3, "column": 1, "dependencyKind": "import" }, { "resolved": "leaf", "line": 4, "column": 1 }] },
                { "source": "b", "dependencies": [{ "resolved": "hub" }] },
                { "source": "c", "dependencies": [{ "resolved": "hub" }] }
            ],
            "summary": {
                "error": 3, "inspected": { "typescript": { "files": 3, "assemblies": 0, "modules": 5 } },
                "violations": [
                    { "type": "dependency", "from": "a", "to": "hub", "id": "RB-1", "rule": { "name": "z-rule", "severity": "error" } },
                    { "type": "dependency", "from": "b", "to": "hub", "id": "RB-2", "rule": { "name": "z-rule", "severity": "error" } },
                    { "type": "dependency", "from": "a", "to": "leaf", "id": "RB-3", "rule": { "name": "a-rule", "severity": "error" } },
                    { "type": "module", "from": "o", "to": "o", "rule": { "name": "orphans", "severity": "warn" } },
                    { "type": "module", "from": "q", "to": "q", "rule": { "name": "quiet", "severity": "ignore" } }
                ],
                "ruleSetUsed": { "forbidden": [{ "name": "z-rule", "comment": "why plan:wave-1", "fix": "move" }] }
            }
        });
        let out = render(&result, 1);
        let report: Value = serde_json::from_str(&out.output)?;
        let names: Vec<&str> = report["rules"]
            .as_array()
            .map(|r| r.iter().filter_map(|x| x["name"].as_str()).collect())
            .unwrap_or_default();
        assert_eq!(names, ["orphans", "a-rule", "z-rule"], "cheapest first");
        let z = &report["rules"][2];
        assert_eq!(z["count"], 2);
        assert_eq!(z["shown"], 1);
        assert_eq!(z["fix"], "move");
        assert_eq!(z["decision"], "plan:wave-1");
        assert_eq!(
            z["violations"][0]["cost"],
            json!({ "edgesToMove": 1, "targetFanIn": 3, "score": 4 })
        );
        assert_eq!(z["violations"][0]["line"], 3);
        assert_eq!(z["violations"][0]["dependencyKind"], "import");
        assert_eq!(z["violations"][0]["member"], Value::Null);
        assert_eq!(
            report["budget"],
            json!({ "maxFindings": 1, "truncated": true })
        );
        assert_eq!(report["inspected"]["typescript"]["files"], 3);
        assert_eq!(out.exit_code, 3);
        let cycle = json!({ "summary": { "violations": [{ "type": "cycle", "from": "a", "to": "b", "cycle": [{ "name": "b" }, { "name": "a" }], "rule": { "name": "c", "severity": "error" } },
                                                         { "type": "reachability", "from": "a", "to": "b", "via": [{ "name": "b" }], "rule": { "name": "r", "severity": "info" } }] } });
        let report: Value = serde_json::from_str(&render(&cycle, DEFAULT_MAX_FINDINGS).output)?;
        assert_eq!(
            report["rules"][0]["violations"][0]["cost"]["edgesToMove"],
            1
        );
        assert_eq!(
            report["rules"][1]["violations"][0]["cost"]["edgesToMove"],
            2
        );
        assert_eq!(report["budget"]["truncated"], false);
        assert!(
            report.get("approximate").is_none(),
            "compiled mode has no header"
        );
        Ok(())
    }

    #[test]
    fn priority_orders_rules_that_cost_the_same() -> Result<(), serde_json::Error> {
        let violation = |rule: &str, kind: &str| json!({ "type": kind, "from": "a", "to": "b", "rule": { "name": rule, "severity": "error" } });
        let result = json!({ "summary": {
            "violations": [
                violation("a-low", "module"), violation("b-none", "module"),
                violation("c-medium", "module"), violation("d-high", "module"),
                violation("e-high-dearer", "dependency"),
            ],
            "ruleSetUsed": {
                "forbidden": [
                    { "name": "a-low", "priority": "low" }, { "name": "b-none" },
                    { "name": "c-medium", "priority": "medium" },
                    { "name": "e-high-dearer", "priority": "high" },
                ],
                "elements": [{ "name": "d-high", "priority": "high" }],
            }
        } });
        let report: Value = serde_json::from_str(&render(&result, 1).output)?;
        let names: Vec<&str> = report["rules"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| r["name"].as_str())
            .collect();
        assert_eq!(
            names,
            ["d-high", "b-none", "c-medium", "a-low", "e-high-dearer"]
        );
        Ok(())
    }

    #[test]
    fn not_in_allowed_takes_the_fix_its_violations_carry() -> Result<(), serde_json::Error> {
        let result = json!({
            "modules": [
                { "source": "a", "dependencies": [{ "resolved": "x" }] },
                { "source": "b", "dependencies": [{ "resolved": "x" }, { "resolved": "y" }] }
            ],
            "summary": {
                "error": 3,
                "violations": [
                    { "type": "dependency", "from": "b", "to": "y", "rule": { "name": "not-in-allowed", "severity": "error" },
                      "fix": "B imports only z.", "decision": "adr:0002" },
                    { "type": "dependency", "from": "a", "to": "x", "rule": { "name": "not-in-allowed", "severity": "error" },
                      "fix": "A imports only y.", "decision": "adr:0001" },
                    { "type": "dependency", "from": "b", "to": "x", "rule": { "name": "not-in-allowed", "severity": "error" },
                      "fix": "B imports only z.", "decision": "adr:0002" },
                    { "type": "dependency", "from": "a", "to": "y", "rule": { "name": "named", "severity": "error" },
                      "fix": "Its own." }
                ],
                "ruleSetUsed": {
                    "forbidden": [{ "name": "named", "fix": "The rule's.", "comment": "adr:0009" }],
                    "allowed": [{ "from": {}, "to": { "path": "z" }, "fix": "B imports only z." }]
                }
            }
        });
        let report: Value = serde_json::from_str(&render(&result, DEFAULT_MAX_FINDINGS).output)?;
        let allowed = &report["rules"][1];
        assert_eq!(allowed["name"], "not-in-allowed");
        assert_eq!(
            allowed["fix"], "B imports only z.",
            "the cheapest violation's"
        );
        assert_eq!(allowed["decision"], "adr:0002");
        let findings = allowed["violations"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let own: Vec<(&str, Option<&str>)> = findings
            .iter()
            .map(|f| (f["from"].as_str().unwrap_or_default(), f["fix"].as_str()))
            .collect();
        assert_eq!(
            own,
            [("b", None), ("a", Some("A imports only y.")), ("b", None)],
            "only a finding whose fix differs carries its own"
        );
        let named = &report["rules"][0];
        assert_eq!(named["fix"], "The rule's.", "a named rule gives its own");
        assert_eq!(named["decision"], "adr:0009");
        assert_eq!(named["violations"][0]["fix"], "Its own.");
        let bare = json!({ "summary": { "violations": [
            { "type": "dependency", "from": "a", "to": "x", "rule": { "name": "not-in-allowed", "severity": "error" } }
        ] } });
        let report: Value = serde_json::from_str(&render(&bare, DEFAULT_MAX_FINDINGS).output)?;
        assert_eq!(report["rules"][0]["fix"], Value::Null);
        assert_eq!(report["rules"][0]["decision"], Value::Null);
        assert!(report["rules"][0]["violations"][0].get("fix").is_none());
        Ok(())
    }

    #[test]
    fn a_finding_on_a_declared_edge_says_so() -> Result<(), serde_json::Error> {
        let result = json!({
            "modules": [{ "source": "a", "dependencies": [
                { "resolved": "b", "dependencyKind": "declared", "declared": true, "declaredKind": "http" },
                { "resolved": "c", "dependencyKind": "declared", "declared": true }
            ] }],
            "summary": { "violations": [
                { "type": "dependency", "from": "a", "to": "b", "rule": { "name": "r", "severity": "error" } },
                { "type": "dependency", "from": "a", "to": "c", "rule": { "name": "r", "severity": "error" } },
                { "type": "cycle", "from": "a", "to": "b", "cycle": [{ "name": "b" }, { "name": "a" }], "rule": { "name": "s", "severity": "error" } }
            ] }
        });
        let report: Value = serde_json::from_str(&render(&result, DEFAULT_MAX_FINDINGS).output)?;
        let r = &report["rules"].as_array().cloned().unwrap_or_default();
        let found = |rule: &str, to: &str| -> Value {
            r.iter()
                .filter(|g| g["name"] == rule)
                .flat_map(|g| g["violations"].as_array().cloned().unwrap_or_default())
                .find(|f| f["to"] == to)
                .unwrap_or_default()
        };
        assert_eq!(found("r", "b")["declared"], true);
        assert_eq!(found("r", "b")["declaredKind"], "http");
        assert_eq!(found("r", "b")["dependencyKind"], "declared");
        assert_eq!(found("r", "c")["declared"], true);
        assert!(found("r", "c").get("declaredKind").is_none(), "no kind");
        assert!(
            found("s", "b").get("declared").is_none(),
            "a cycle is not one edge"
        );
        Ok(())
    }

    #[test]
    fn a_source_mode_report_says_it_is_approximate() -> Result<(), serde_json::Error> {
        let result = json!({
            "modules": [{ "source": "A.cs", "dependencies": [{ "resolved": "B.cs", "line": 2, "column": 5, "dependencyKind": "field", "approximate": true }] }],
            "summary": {
                "error": 1,
                "inspected": { "dotnet": { "files": 2, "assemblies": 0, "modules": 2, "mode": "source" } },
                "violations": [{ "type": "dependency", "from": "A.cs", "to": "B.cs", "rule": { "name": "r", "severity": "error" } }]
            }
        });
        let output = render(&result, DEFAULT_MAX_FINDINGS).output;
        assert!(
            output.starts_with("{\n  \"approximate\": \"approximate: "),
            "{output}"
        );
        let report: Value = serde_json::from_str(&output)?;
        assert_eq!(report["approximate"], APPROXIMATE);
        assert_eq!(report["rules"][0]["violations"][0]["approximate"], true);
        assert_eq!(
            report["rules"][0]["violations"][0]["dependencyKind"],
            "field"
        );
        Ok(())
    }
}
