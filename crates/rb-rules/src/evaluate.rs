//! The engine entry point: one graph document and one configuration in, the annotated document,
//! the violations, the vacuous rules and the per-rule statistics out.
//!
//! - Contract: [Wave 1 plan § 1.5](../../../docs/plans/implemented/0001-wave-1-typescript-parity.md#15-interfaces-and-contracts-frozen-by-this-wave)
//!   (`evaluate(doc, cfg, opts) -> Evaluation`)
//! - Decisions: [ADR-0007](../../../docs/adr/0007-vacuous-rules-fail-by-default.md) (liveness),
//!   [ADR-0015](../../../docs/adr/0015-stable-violation-id.md) (ids),
//!   [ADR-0004](../../../docs/adr/0004-graph-document-is-cruise-result-superset.md) (additions)
//! - Plan: [Wave 1, Steps 5 to 7](../../../docs/plans/implemented/0001-wave-1-typescript-parity.md#step-7-liveness-severity-ids-receipts-expires-ratchets-1b)
//! - Requirements: [FR-CORE-04](../../../docs/prd.md#fr-core-04), [FR-CORE-05](../../../docs/prd.md#fr-core-05),
//!   [FR-RULE-01](../../../docs/prd.md#fr-rule-01), [FR-CFG-07](../../../docs/prd.md#fr-cfg-07)
//!
//! The stages are dependency-cruiser's `analyze`, in its order: cycles, dependents, orphans,
//! reachability, instability, `focus`, validation, known violations, folders, summary. Rulebearing
//! adds four things after them, none of which changes a dependency-cruiser field: the stable id,
//! `fix` and decision token on each violation; liveness (a rule whose selecting side matches no
//! module is vacuous); expiry of rules and known violations; and the per-rule statistics
//! `rules --json` prints.
//!
//! The stages that read or write one module at a time (the conversion to and from JSON values,
//! the cycle search, the dependents, the verdicts, the statistics) run in parallel with rayon;
//! every result is collected or written back in module order, so the output is the sequential
//! one byte for byte. That keeps a `guard --watch` re-check inside its budget
//! ([NFR-PERF-03](../../../docs/prd.md#nfr-perf-03);
//! [Wave 3, Step 16](../../../docs/plans/implemented/0003-wave-3-operations-surface-inner-loop.md#24-steps-for-sub-wave-3d---mode-source-guard---watch-the-2-s-proof)).

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use rayon::prelude::*;
use rb_config::model::{DependencyRules, Family, GraphFilter, Rules};
use rb_config::{Config, Rule, decision_token};
use rb_model::options::Patterns;
use rb_model::violation_id::violation_id;
use rb_model::{
    ExpiredEntry, Folder, GraphDocument, Module, Severity, Summary, VacuousRule, Violation,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::derive::{self, DependentsWhen};
use crate::folders::folders;
use crate::graph::filters::{Filter, add_focus};
use crate::graph::view::{self, View};
use crate::js;
use crate::known::KnownSet;
use crate::matchers::{ModuleFacts, matches_from_cross_language, pattern_ref};
use crate::patterns;
use crate::summarize::{
    advised_exit_code, options_used, rule_set_used, summarize_folders, summarize_modules,
    summarize_projects, violation_stats,
};
use crate::validate::{validate_dependency, validate_module};

/// Why the engine could not evaluate.
#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    /// The annotated graph did not convert back into the document types.
    #[error("the annotated graph is not a valid document: {0}")]
    Document(#[from] serde_json::Error),
    /// An element, slice or diagram rule cannot be evaluated as written (exit 3).
    #[error(transparent)]
    Element(#[from] crate::elements::ElementError),
}

/// How to evaluate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvalOptions {
    /// Report rules whose selecting side matches nothing ([ADR-0007](../../../docs/adr/0007-vacuous-rules-fail-by-default.md)).
    pub liveness: bool,
    /// Validate against the rules; `false` marks everything valid, as dependency-cruiser without
    /// a rule set does.
    pub validate: bool,
    /// Compute instability and folders (`--metrics`); a folder-scoped or `moreUnstable` rule
    /// turns it on regardless, as upstream's `shouldCalculateMetrics` does.
    pub metrics: bool,
    /// The day `expires` is compared against.
    pub today: NaiveDate,
    /// The positional arguments, for `optionsUsed.args`.
    pub args: Vec<String>,
    /// The options for `optionsUsed`, already normalised by the caller.
    pub options_used: Map<String, Value>,
}

impl Default for EvalOptions {
    fn default() -> Self {
        Self {
            liveness: true,
            validate: true,
            metrics: false,
            today: NaiveDate::MIN,
            args: Vec::new(),
            options_used: Map::new(),
        }
    }
}

/// What one rule matched, for `rules --json`, `explain` and liveness.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleStats {
    /// The rule name (`allowed[n]` for an `allowed` entry).
    pub name: String,
    /// Which list the rule is in.
    pub family: Family,
    /// Modules the selecting side matches.
    pub from_matches: usize,
    /// Dependencies (or, for a reachability or required rule, modules) `to.path` matches.
    pub to_matches: usize,
    /// Violations of the rule in the summary.
    pub violations: usize,
}

/// A rule or known violation past its `expires` date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Expired {
    /// The rule, or the known violation's id or `from -> to`.
    pub name: String,
    /// The last day it applied.
    pub expires: NaiveDate,
    /// `rule` or `knownViolation`.
    pub kind: String,
}

impl Expired {
    /// The entry `summary.expired[]` carries
    /// ([ADR-0031](../../../docs/adr/0031-a-saved-result-carries-what-the-exit-code-counts.md)).
    pub fn entry(&self) -> ExpiredEntry {
        ExpiredEntry {
            name: self.name.clone(),
            expires: self.expires.format("%Y-%m-%d").to_string(),
            kind: self.kind.clone(),
        }
    }
}

/// The result of an evaluation.
#[derive(Debug, Clone, PartialEq)]
pub struct Evaluation {
    /// The annotated document, summary included.
    pub document: GraphDocument,
    /// Rules whose selecting side matched nothing, with liveness on and no `allowEmpty`.
    pub vacuous: Vec<VacuousRule>,
    /// Per-rule statistics, in rule order.
    pub rule_stats: Vec<RuleStats>,
    /// Rules and known violations past their date; each fails the run.
    pub expired: Vec<Expired>,
    /// The indices into `config.known_violations` of the entries no violation matched, expired or
    /// not: what `baseline --baseline-mode shrink-only` removes and fails on.
    pub unmatched_known: Vec<usize>,
}

impl Evaluation {
    /// `summary.violations`.
    pub fn violations(&self) -> &[Violation] {
        &self.document.summary.violations
    }

    /// The error-severity violation count plus the expired entries: what the exit code counts
    /// ([ADR-0008](../../../docs/adr/0008-exit-code-contract.md)).
    pub fn error_count(&self) -> u64 {
        self.document.summary.error + self.expired.len() as u64
    }
}

/// Clears what an earlier evaluation wrote, so a saved graph is evaluated as if just extracted:
/// the validity, rule matches, derivations, filters' marks, the folder and project layers and the
/// summary. Shared by the command line's `--graph` and the playground, so both read a pasted
/// graph alike ([plan 0004, Step 2](../../../docs/plans/pending/0004-wave-4-reach.md#21-steps-for-sub-wave-4a-docs-site-playground-cookbook-live-tables)).
pub fn reset(document: &mut GraphDocument) {
    for module in &mut document.modules {
        module.valid = true;
        module.rules = None;
        module.dependents = None;
        module.orphan = None;
        module.reachable = None;
        module.reaches = None;
        module.instability = None;
        module.matches_focus = None;
        module.matches_reaches = None;
        module.matches_highlight = None;
        for dependency in &mut module.dependencies {
            dependency.valid = true;
            dependency.rules = None;
            dependency.circular = false;
            dependency.cycle = None;
            dependency.instability = None;
        }
    }
    document.folders = None;
    document.projects = None;
    document.summary = rb_model::Summary::default();
}

/// Whether a rule needs metrics: `to.moreUnstable`, `scope: folder` or `scope: project`.
pub fn needs_metrics(rules: &DependencyRules) -> bool {
    rules
        .forbidden
        .iter()
        .chain(&rules.allowed)
        .any(|r| r.to.more_unstable.is_some() || r.is_folder_scope() || r.is_project_scope())
}

/// `shouldCalculateMetrics`: metrics are computed when `--metrics` asks (`flag`), when the
/// reporter is `metrics`, when the reporter's own options set `showMetrics: true`, or when a rule
/// needs them ([`needs_metrics`]), as dependency-cruiser's option normalisation decides. Shared by
/// the command line and the playground
/// ([Wave 4, Step 2](../../../docs/plans/pending/0004-wave-4-reach.md#21-steps-for-sub-wave-4a-docs-site-playground-cookbook-live-tables)).
pub fn wants_metrics(config: &rb_config::Config, flag: bool, output_type: &str) -> bool {
    let reporter_shows = config
        .options
        .reporter_options
        .as_ref()
        .and_then(|r| r.get(output_type))
        .and_then(|r| r.get("showMetrics"))
        == Some(&serde_json::Value::Bool(true));
    flag || output_type == "metrics" || reporter_shows || needs_metrics(&config.rules.dependencies)
}

/// Whether any dependency rule carries a cross-language key, so the module facts are needed.
pub fn uses_cross_language(rules: &DependencyRules) -> bool {
    rules
        .forbidden
        .iter()
        .chain(&rules.allowed)
        .chain(&rules.required)
        .any(|r| !r.from.cross.written().is_empty() || !r.to.additions().is_empty())
}

fn has_placeholder(p: &str) -> bool {
    p.as_bytes()
        .windows(2)
        .any(|w| w[0] == b'$' && w[1].is_ascii_digit())
}

/// What a rule's statistics count, with its patterns joined once.
struct Probe<'r> {
    rule: &'r Rule,
    /// The selecting side: `module` for dependents and required rules, else `from`.
    path: Option<Cow<'r, str>>,
    path_not: Option<Cow<'r, str>>,
    /// `to.path`, absent when the rule has none or it holds a placeholder, which cannot be
    /// counted without a `from`; nothing is counted then.
    to_path: Option<Cow<'r, str>>,
    /// `to.pathNot`, left out when it holds a placeholder.
    to_path_not: Option<Cow<'r, str>>,
    /// Whether `to.path` counts modules (a reachability or required rule) rather than
    /// dependencies.
    on_modules: bool,
}

impl<'r> Probe<'r> {
    fn new(rule: &'r Rule, family: Family) -> Self {
        let (path, path_not) = match &rule.module {
            Some(m) => (
                pattern_ref(m.path.as_ref()),
                pattern_ref(m.path_not.as_ref()),
            ),
            None => (
                pattern_ref(rule.from.path.as_ref()),
                pattern_ref(rule.from.path_not.as_ref()),
            ),
        };
        let unplaced = |p: Option<&'r Patterns>| pattern_ref(p).filter(|p| !has_placeholder(p));
        Self {
            rule,
            path,
            path_not,
            to_path: unplaced(rule.to.path.as_ref()),
            to_path_not: unplaced(rule.to.path_not.as_ref()),
            on_modules: rule.to.reachable.is_some() || family == Family::Required,
        }
    }

    /// Whether the selecting side matches the module whose `source` is `source`; then the
    /// cross-language keys of `from`, which the loader allows only where `from` selects.
    fn selects(&self, module: &Value, source: &str, facts: &ModuleFacts) -> bool {
        self.path.as_ref().is_none_or(|p| patterns::test(p, source))
            && self
                .path_not
                .as_ref()
                .is_none_or(|p| !patterns::test(p, source))
            && matches_from_cross_language(self.rule, module, facts)
    }

    /// Whether `to.path` matches `text` and `to.pathNot` does not.
    fn counts(&self, text: &str) -> bool {
        self.to_path
            .as_ref()
            .is_some_and(|p| patterns::test(p, text))
            && self
                .to_path_not
                .as_ref()
                .is_none_or(|p| !patterns::test(p, text))
    }
}

/// For each probe, the modules its selecting side matches and the dependencies (or, for a
/// probe on modules, the modules) its `to.path` matches: one pass over the graph for every
/// rule, each module read once, in parallel. The counts are sums, so the order does not
/// matter.
fn match_counts(
    probes: &[Probe<'_>],
    modules: &[Value],
    facts: &ModuleFacts,
) -> Vec<(usize, usize)> {
    let zero = || vec![(0, 0); probes.len()];
    // A project-scoped rule's patterns name projects, so it counts each module by its project
    // and each edge by its target's ([ADR-0066](../../../docs/adr/0066-project-scope-and-the-project-layer.md)).
    let project_of: std::collections::HashMap<&str, &str> =
        if probes.iter().any(|p| p.rule.is_project_scope()) {
            modules
                .iter()
                .filter_map(|m| Some((js::str_of(m, "source")?, js::str_of(m, "project")?)))
                .collect()
        } else {
            std::collections::HashMap::new()
        };
    modules
        .par_iter()
        .fold(zero, |mut counts, module| {
            let source = js::text(module, "source");
            let project = js::str_of(module, "project");
            for (probe, count) in probes.iter().zip(counts.iter_mut()) {
                let subject = if probe.rule.is_project_scope() {
                    project
                } else {
                    Some(source.as_ref())
                };
                let Some(subject) = subject else { continue };
                count.0 += usize::from(probe.selects(module, subject, facts));
                if probe.on_modules {
                    count.1 += usize::from(probe.counts(subject));
                }
            }
            // A probe without `to.path` counts nothing here at once, so every module's
            // dependencies are read whatever the probes ask.
            for dependency in js::array(module, "dependencies") {
                let resolved = js::text(dependency, "resolved");
                for (probe, count) in probes.iter().zip(counts.iter_mut()) {
                    if probe.on_modules {
                        continue;
                    }
                    let target = if probe.rule.is_project_scope() {
                        project_of.get(resolved.as_ref()).copied()
                    } else {
                        Some(resolved.as_ref())
                    };
                    if let Some(target) = target {
                        count.1 += usize::from(probe.counts(target));
                    }
                }
            }
            counts
        })
        .reduce(zero, |mut left, right| {
            for (l, r) in left.iter_mut().zip(right) {
                l.0 += r.0;
                l.1 += r.1;
            }
            left
        })
}

fn kind_of(value: &Value) -> Option<&str> {
    js::str_of(value, "type")
}

/// The `dependencyKind` of each `wanted` edge, by `(source, resolved)`; of two edges with the
/// same ends, the later one's. Only the modules a wanted edge starts at are read.
fn edge_kinds<'w, 'm>(
    modules: &'m [Value],
    wanted: &[(&'w str, &'w str)],
) -> HashMap<(&'w str, &'w str), &'m str> {
    let mut by_from: HashMap<&'w str, HashSet<&'w str>> = HashMap::new();
    for (from, to) in wanted {
        by_from.entry(from).or_default().insert(to);
    }
    let mut kinds = HashMap::new();
    for module in modules {
        let source = js::text(module, "source");
        let Some((&from, tos)) = by_from.get_key_value(source.as_ref()) else {
            continue;
        };
        for dependency in js::array(module, "dependencies") {
            if let Some(kind) = js::str_of(dependency, "dependencyKind")
                && let Some(&to) = tos.get(js::text(dependency, "resolved").as_ref())
            {
                kinds.insert((from, to), kind);
            }
        }
    }
    kinds
}

/// The `fix` and the comment (for its decision token) a `not-in-allowed` violation of the module
/// at `from` carries. `allowed` is one rule to dependency-cruiser (its violations all name
/// `not-in-allowed`), and none of its entries matched the edge; the entries whose `from` selects
/// the module are the ones that say what it may depend on, so the first of those with a `fix`
/// applies and gives both. When none of them has one, the text is the rule set's: each entry's
/// `fix`, once, in order, joined by a space, which together say what the list allows; and the
/// comment is the first entry's, as before any entry's `fix` was read.
fn allowed_fix<'r>(
    rules: &'r DependencyRules,
    from: &str,
    facts: &ModuleFacts,
) -> (Option<String>, Option<&'r str>) {
    let module = json!({ "source": from });
    if let Some(entry) = rules.allowed.iter().find(|r| {
        r.meta.fix.is_some() && Probe::new(r, Family::Allowed).selects(&module, from, facts)
    }) {
        return (entry.meta.fix.clone(), entry.meta.comment.as_deref());
    }
    let mut fixes: Vec<&str> = Vec::new();
    for fix in rules.allowed.iter().filter_map(|r| r.meta.fix.as_deref()) {
        if !fixes.contains(&fix) {
            fixes.push(fix);
        }
    }
    (
        (!fixes.is_empty()).then(|| fixes.join(" ")),
        rules
            .allowed
            .first()
            .and_then(|r| r.meta.comment.as_deref()),
    )
}

/// Adds the stable id, the `fix` and the decision token to each violation.
fn annotate(
    violations: &mut [Value],
    modules: &[Value],
    rules: &DependencyRules,
    facts: &ModuleFacts,
) {
    let ends: Vec<(String, String, String, bool)> = violations
        .iter()
        .map(|violation| {
            let name = violation
                .get("rule")
                .map(|r| js::text(r, "name").into_owned())
                .unwrap_or_default();
            let edge = matches!(
                kind_of(violation),
                Some("dependency" | "cycle" | "instability")
            );
            (
                name,
                js::text(violation, "from").into_owned(),
                js::text(violation, "to").into_owned(),
                edge,
            )
        })
        .collect();
    // Only an edge violation reads a kind, so only the edges of those are looked up.
    let wanted: Vec<(&str, &str)> = ends
        .iter()
        .filter(|(_, _, _, edge)| *edge)
        .map(|(_, from, to, _)| (from.as_str(), to.as_str()))
        .collect();
    let kinds = edge_kinds(modules, &wanted);
    for (violation, (name, from, to, edge)) in violations.iter_mut().zip(&ends) {
        let kind = if *edge {
            kinds
                .get(&(from.as_str(), to.as_str()))
                .copied()
                .unwrap_or_default()
        } else {
            ""
        };
        js::set(violation, "id", json!(violation_id(name, from, to, kind)));
        let rule = rules
            .forbidden
            .iter()
            .chain(&rules.required)
            .find(|r| r.name() == name);
        let (fix, comment) = match rule {
            Some(rule) => (rule.meta.fix.clone(), rule.meta.comment.as_deref()),
            None if name == "not-in-allowed" => allowed_fix(rules, from, facts),
            None => (None, None),
        };
        if let Some(fix) = fix {
            js::set(violation, "fix", json!(fix));
        }
        if let Some(token) = comment.and_then(decision_token) {
            js::set(violation, "decision", json!(token));
        }
    }
}

fn stats_and_liveness(
    rules: &DependencyRules,
    modules: &[Value],
    violations: &[Value],
    liveness: bool,
    facts: &ModuleFacts,
) -> (Vec<RuleStats>, Vec<VacuousRule>) {
    let mut stats = Vec::new();
    let mut vacuous = Vec::new();
    let mut edges = None;
    let lists: [(Family, &[Rule]); 3] = [
        (Family::Forbidden, &rules.forbidden),
        (Family::Allowed, &rules.allowed),
        (Family::Required, &rules.required),
    ];
    let probes: Vec<Probe<'_>> = lists
        .iter()
        .flat_map(|(family, list)| list.iter().map(|rule| Probe::new(rule, *family)))
        .collect();
    let mut counts = match_counts(&probes, modules, facts).into_iter();
    for (family, list) in lists {
        for (index, rule) in list.iter().enumerate() {
            let name = if family == Family::Allowed {
                format!("allowed[{index}]")
            } else {
                rule.name().to_owned()
            };
            let (from_matches, to_matches) = counts.next().unwrap_or_default();
            let count = violations
                .iter()
                .filter(|v| v.get("rule").and_then(|r| js::str_of(r, "name")) == Some(rule.name()))
                .count();
            if liveness && from_matches == 0 && !rule.meta.allow_empty {
                vacuous.push(VacuousRule::new(
                    name.clone(),
                    if rule.module.is_some() {
                        "module"
                    } else {
                        "from"
                    },
                ));
            }
            // An `ignore` entry that matches no edge excuses nothing any more (ADR-0038).
            if let Some(filter) = rule.graph.as_ref().filter(|g| !g.ignore.is_empty())
                && liveness
                && !rule.meta.allow_empty
            {
                let all = edges.get_or_insert_with(|| view::edges(modules));
                for at in View::new(filter).unmatched(all.iter().copied()) {
                    vacuous.push(VacuousRule::new(
                        name.clone(),
                        format!("graph.ignore[{at}]"),
                    ));
                }
            }
            if let Some(filter) = rule.graph.as_ref().filter(|g| !g.ignore_types.is_empty())
                && liveness
                && !rule.meta.allow_empty
            {
                for at in facts.type_edges().unmatched(&filter.ignore_types) {
                    vacuous.push(VacuousRule::new(
                        name.clone(),
                        format!("graph.ignoreTypes[{at}]"),
                    ));
                }
            }
            stats.push(RuleStats {
                name,
                family,
                from_matches,
                to_matches,
                violations: count,
            });
        }
    }
    (stats, vacuous)
}

/// Every rule of every family past its `expires` date: the dependency rules, then the element,
/// slice and diagram rules, each in the order written.
fn expired_rules(rules: &Rules, today: NaiveDate) -> Vec<Expired> {
    let dependency = rules
        .dependencies
        .forbidden
        .iter()
        .chain(&rules.dependencies.allowed)
        .chain(&rules.dependencies.required)
        .map(|r| (r.name(), r.meta.expires));
    let families = rules
        .elements
        .iter()
        .map(|r| (r.name.as_str(), r.expires))
        .chain(rules.slices.iter().map(|r| (r.name.as_str(), r.expires)))
        .chain(rules.diagrams.iter().map(|r| (r.name.as_str(), r.expires)));
    dependency
        .chain(families)
        .filter_map(|(name, expires)| {
            expires.filter(|e| today > *e).map(|expires| Expired {
                name: name.to_owned(),
                expires,
                kind: "rule".into(),
            })
        })
        .collect()
}

/// The `focus` filter as `addFocus` reads it: present only when `focus.path` is set.
fn focus_filter(options: &rb_config::model::Options) -> Option<Filter> {
    options
        .focus
        .as_ref()
        .and_then(|f| f.path.clone())
        .map(|path| Filter {
            path: Some(path),
            depth: options.focus.as_ref().and_then(|f| f.depth),
        })
}

/// Merges each module's and each dependency's verdict into it; with `validate` off, every
/// verdict is `{ "valid": true }`.
///
/// Every verdict reads the module as it was before any verdict was merged: a module's own
/// verdict does not change what its dependencies match, so each module's verdicts are computed
/// first and merged after, one module per task, in parallel.
fn add_validations(
    modules: &mut [Value],
    rules: &DependencyRules,
    validate: bool,
    facts: &ModuleFacts,
) {
    modules.par_iter_mut().for_each(|module| {
        let (verdict, verdicts) = if validate {
            let verdicts: Vec<Value> = js::array(module, "dependencies")
                .iter()
                .map(|dependency| validate_dependency(rules, module, dependency, facts))
                .collect();
            (validate_module(rules, module, facts), verdicts)
        } else {
            (json!({ "valid": true }), Vec::new())
        };
        merge(module, verdict);
        if let Some(Value::Array(dependencies)) = module.get_mut("dependencies") {
            if validate {
                for (dependency, verdict) in dependencies.iter_mut().zip(verdicts) {
                    merge(dependency, verdict);
                }
            } else {
                for dependency in dependencies.iter_mut() {
                    merge(dependency, json!({ "valid": true }));
                }
            }
        }
    });
}

/// Merges the keys of `verdict` into `target` when both are objects.
fn merge(target: &mut Value, verdict: Value) {
    if let (Value::Object(target), Value::Object(verdict)) = (target, verdict) {
        target.extend(verdict);
    }
}

/// The facts the rules read; none when no rule reads any, since reading them takes a walk.
fn facts_for(
    rules: &DependencyRules,
    document: &GraphDocument,
) -> Result<ModuleFacts, EngineError> {
    let narrowed = |reads: fn(&GraphFilter) -> bool| {
        rules
            .forbidden
            .iter()
            .filter_map(|r| r.graph.as_ref())
            .any(reads)
    };
    let mut facts = ModuleFacts::default();
    if uses_cross_language(rules) || narrowed(|g| g.packages.is_some()) {
        crate::matchers::refuse_unrecorded(rules, &document.modules)?;
        facts = ModuleFacts::new(&document.modules, document.code.as_ref());
    }
    if narrowed(|g| !g.ignore_types.is_empty()) {
        facts = facts.with_type_edges(&document.modules, document.code.as_ref());
    }
    Ok(facts)
}

/// Runs the whole analysis.
///
/// # Errors
/// [`EngineError::Document`] if the annotated graph does not convert back into document types,
/// which would be a bug in the engine rather than in the input; [`EngineError::Element`] for a
/// rule that cannot be evaluated as written (an element, slice or diagram rule, or a dependency
/// rule narrowing by a property its languages do not record).
#[expect(
    clippy::too_many_lines,
    reason = "the engine's stages in dependency-cruiser's order, then the ArchUnitNET families"
)]
pub fn evaluate(
    document: GraphDocument,
    config: &Config,
    opts: &EvalOptions,
) -> Result<Evaluation, EngineError> {
    let rules = &config.rules.dependencies;
    let options = &config.options;
    let skip = options.skip_analysis_not_in_rules.unwrap_or(false);
    let metrics = opts.metrics || needs_metrics(rules);
    let focus = focus_filter(&config.options);
    let families = !config.rules.elements.is_empty()
        || !config.rules.slices.is_empty()
        || !config.rules.diagrams.is_empty();
    let facts = facts_for(rules, &document)?;
    let element_input = families.then(|| GraphDocument {
        modules: document.modules.clone(),
        code: document.code.clone(),
        ..GraphDocument::default()
    });
    let GraphDocument {
        modules,
        revision_data,
        code,
        ..
    } = document;
    // Each module is converted, and its typed form dropped, on its own task.
    let mut modules: Vec<Value> = modules
        .into_par_iter()
        .map(|module| serde_json::to_value(&module))
        .collect::<Result<_, _>>()?;

    let when = DependentsWhen {
        skip,
        metrics,
        reaches: options.reaches.is_some(),
        focus: focus.is_some(),
        force: options.force_derive_dependents.unwrap_or(false),
    };
    // Cycles and dependents each read only what the other does not write, so both are found
    // at once and written after, which is what running them in turn writes.
    let (cycles, dependents) = rayon::join(
        || derive::find_cycles(&modules, "source", "resolved", skip, rules),
        || derive::find_dependents(&modules, when, rules),
    );
    derive::add_cycles(&mut modules, cycles);
    derive::add_dependents(&mut modules, dependents);
    derive::orphans(&mut modules, skip, rules);
    derive::reachables(&mut modules, rules);
    if metrics {
        derive::module_metrics(&mut modules);
    }
    if let Some(focus) = &focus {
        modules = add_focus(modules, focus);
    }
    add_validations(&mut modules, rules, opts.validate, &facts);
    let mut expired = expired_rules(&config.rules, opts.today);
    let mut known = if config.options.ignore_known == Some(false) {
        // No entry applies, so a date past does not fail the run either.
        KnownSet::new(&config.known_violations, opts.today, &mut Vec::new()).matching_only()
    } else {
        KnownSet::new(&config.known_violations, opts.today, &mut expired)
    };
    known.soften_modules(&mut modules);

    let folder_values = if metrics {
        folders(&modules, skip, rules)
    } else {
        Vec::new()
    };
    // The project layer, when metrics are on and some module belongs to a project (ADR-0066).
    let project_values = if metrics {
        crate::projects::projects(&modules, skip, rules)
    } else {
        Vec::new()
    };
    let mut violations = summarize_modules(&modules, Some(rules));
    violations.extend(summarize_folders(&folder_values, Some(rules)));
    violations.extend(summarize_projects(&project_values, Some(rules)));
    violations.sort_by(crate::compare::compare_violations);
    known.observe(&violations);
    annotate(&mut violations, &modules, rules, &facts);
    let (rule_stats, mut vacuous) =
        stats_and_liveness(rules, &modules, &violations, opts.liveness, &facts);
    if let Some(input) = &element_input {
        let (mut found, empty) = crate::families::evaluate(input, config)?;
        known.soften_violations(&mut found);
        violations.extend(found);
        if opts.liveness {
            vacuous.extend(empty);
        }
    }

    let stats = violation_stats(&violations);
    let count = |k: &str| stats.get(k).and_then(Value::as_u64).unwrap_or(0);
    let in_use = config.known_violations_given || !config.known_violations.is_empty();
    let baseline_stale = in_use.then(|| known.unmatched().len() as u64);
    let severity = config
        .options
        .baseline
        .as_ref()
        .and_then(|b| b.stale_entries_severity)
        .map(Severity::as_str);
    let mut used = rule_set_used(rules);
    used.extend(crate::families::rule_set_used(&config.rules));
    let summary = Summary {
        violations: violations
            .into_iter()
            .map(serde_json::from_value)
            .collect::<Result<_, _>>()?,
        error: count("error"),
        warn: count("warn"),
        info: count("info"),
        ignore: Some(count("ignore")),
        baseline_size: in_use.then_some(config.known_violations.len() as u64),
        baseline_stale,
        advised_exit_code: Some(advised_exit_code(count("error"), baseline_stale, severity)),
        total_cruised: modules.len() as u64,
        total_dependencies_cruised: Some(
            modules
                .iter()
                .map(|m| js::array(m, "dependencies").len() as u64)
                .sum(),
        ),
        rule_set_used: (!used.is_empty()).then_some(used),
        options_used: options_used(&opts.options_used, &opts.args),
        vacuous_rules: (!vacuous.is_empty()).then(|| vacuous.clone()),
        expired: (!expired.is_empty()).then(|| expired.iter().map(Expired::entry).collect()),
        // `environment`, `inspected` and `ratchets` belong to the command line.
        ..Summary::default()
    };
    let modules: Vec<Module> = modules
        .into_par_iter()
        .map(serde_json::from_value)
        .collect::<Result<_, _>>()?;
    let folders: Option<Vec<Folder>> = if metrics {
        Some(
            folder_values
                .into_iter()
                .map(serde_json::from_value)
                .collect::<Result<_, _>>()?,
        )
    } else {
        None
    };
    let projects: Option<Vec<Folder>> = if project_values.is_empty() {
        None
    } else {
        Some(
            project_values
                .into_iter()
                .map(serde_json::from_value)
                .collect::<Result<_, _>>()?,
        )
    };
    Ok(Evaluation {
        document: GraphDocument {
            modules,
            folders,
            projects,
            summary,
            revision_data,
            code,
        },
        vacuous,
        rule_stats,
        expired,
        unmatched_known: known.unmatched(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rb_model::{Dependency, DependencyKind, DependencyType, ModuleSystem, Severity};

    #[test]
    fn reset_clears_every_earlier_evaluation() {
        let rule = rb_model::RuleSummary {
            name: "r".into(),
            severity: rb_model::Severity::Error,
        };
        let mut dependency = Dependency::new("b", "b", ModuleSystem::Es6);
        dependency.valid = false;
        dependency.rules = Some(vec![rule.clone()]);
        dependency.circular = true;
        dependency.cycle = Some(Vec::new());
        dependency.instability = Some(0.5);
        let mut module = Module::new("a");
        module.valid = false;
        module.rules = Some(vec![rule]);
        module.dependents = Some(vec!["c".into()]);
        module.orphan = Some(true);
        module.reachable = Some(Vec::new());
        module.reaches = Some(Vec::new());
        module.instability = Some(1.0);
        module.matches_focus = Some(true);
        module.matches_reaches = Some(true);
        module.matches_highlight = Some(true);
        module.dependencies = vec![dependency];
        let mut document = GraphDocument {
            modules: vec![module],
            folders: Some(Vec::new()),
            projects: Some(Vec::new()),
            summary: rb_model::Summary {
                error: 3,
                ..rb_model::Summary::default()
            },
            ..GraphDocument::default()
        };
        reset(&mut document);
        let mut expected_dependency = Dependency::new("b", "b", ModuleSystem::Es6);
        expected_dependency.valid = true;
        let mut expected = Module::new("a");
        expected.valid = true;
        expected.dependencies = vec![expected_dependency];
        assert_eq!(document.modules, [expected]);
        assert_eq!(document.folders, None);
        assert_eq!(document.projects, None);
        assert_eq!(document.summary, rb_model::Summary::default());
    }

    fn baseline_run(options: &Value) -> Result<rb_model::Summary, EngineError> {
        let mut config = config(json!({
            "forbidden": [{ "name": "no-b", "severity": "error", "from": {}, "to": { "path": "^b" } }],
            "options": options,
        }));
        config.options.ignore_known = options.get("ignoreKnown").and_then(Value::as_bool);
        let mut module = Module::new("a");
        module.dependencies = vec![edge("b")];
        let document = GraphDocument {
            modules: vec![module, Module::new("b")],
            ..GraphDocument::default()
        };
        let options = EvalOptions {
            today: today(),
            ..EvalOptions::default()
        };
        Ok(evaluate(document, &config, &options)?.document.summary)
    }

    fn known(from: &str) -> Value {
        json!({ "type": "dependency", "from": from, "to": "b",
            "rule": { "name": "no-b", "severity": "error" } })
    }

    #[test]
    fn the_summary_carries_the_baseline_counts_and_the_advised_code() -> Result<(), EngineError> {
        // No baseline: only the advised code, equal to the error count.
        let none = baseline_run(&json!({}))?;
        assert_eq!(
            (
                none.baseline_size,
                none.baseline_stale,
                none.advised_exit_code
            ),
            (None, None, Some(1))
        );
        // An empty list is in use, as upstream's truthy check has it.
        let empty = baseline_run(&json!({ "knownViolations": [] }))?;
        assert_eq!(
            (empty.baseline_size, empty.baseline_stale),
            (Some(0), Some(0))
        );
        // One entry softens the violation, one is stale; warn does not count it.
        let two = json!([known("a"), known("gone")]);
        let warn = baseline_run(&json!({ "knownViolations": two }))?;
        assert_eq!(
            (
                warn.error,
                warn.baseline_size,
                warn.baseline_stale,
                warn.advised_exit_code
            ),
            (0, Some(2), Some(1), Some(0))
        );
        for (severity, expected) in [("error", 1), ("warn", 0), ("info", 0), ("ignore", 0)] {
            let run = baseline_run(&json!({ "knownViolations": two,
                "baseline": { "staleEntriesSeverity": severity } }))?;
            assert_eq!(run.advised_exit_code, Some(expected), "{severity}");
        }
        Ok(())
    }

    #[test]
    fn ignore_known_false_keeps_the_severity_and_still_counts_stale_entries()
    -> Result<(), EngineError> {
        let run = baseline_run(&json!({ "knownViolations": [known("a"), known("gone")],
            "ignoreKnown": false }))?;
        assert_eq!(
            (run.error, run.ignore, run.baseline_stale),
            (1, Some(0), Some(1))
        );
        let on = baseline_run(&json!({ "knownViolations": [known("a")], "ignoreKnown": true }))?;
        assert_eq!(
            (on.error, on.ignore, on.baseline_stale),
            (0, Some(1), Some(0))
        );
        Ok(())
    }

    #[test]
    fn ignore_known_false_does_not_fail_a_run_on_an_expired_entry() -> Result<(), EngineError> {
        let mut entry = known("a");
        entry["expires"] = json!("2000-01-01");
        let off = baseline_run(&json!({ "knownViolations": [entry], "ignoreKnown": false }))?;
        assert_eq!(off.expired, None);
        let on = baseline_run(&json!({ "knownViolations": [entry] }))?;
        assert_eq!(on.expired.map(|e| e.len()), Some(1));
        Ok(())
    }

    #[test]
    fn the_baseline_counts_serialise_the_same_twice() -> Result<(), Box<dyn std::error::Error>> {
        let options = json!({ "knownViolations": [known("a"), known("gone")],
            "baseline": { "staleEntriesSeverity": "error" } });
        let first = serde_json::to_string(&baseline_run(&options)?)?;
        assert_eq!(first, serde_json::to_string(&baseline_run(&options)?)?);
        assert!(
            first.contains(
                r#""baselineSize":2,"baselineStale":1,"advisedExitCode":1,"totalCruised""#
            )
        );
        Ok(())
    }

    fn config(value: Value) -> Config {
        let map = match value {
            Value::Object(map) => map,
            _ => serde_json::Map::new(),
        };
        rb_config::load::from_canonical(map, rb_config::CompatMode::Native).unwrap_or_default()
    }

    fn edge(to: &str) -> Dependency {
        Dependency {
            dependency_types: vec![DependencyType::Local],
            followable: true,
            dependency_kind: Some(DependencyKind::Import),
            line: Some(1),
            column: Some(1),
            ..Dependency::new(format!("./{to}"), to, ModuleSystem::Es6)
        }
    }

    fn document() -> GraphDocument {
        let module = |source: &str, deps: &[&str]| Module {
            dependencies: deps.iter().map(|d| edge(d)).collect(),
            ..Module::new(source)
        };
        GraphDocument {
            modules: vec![
                module("apps/web/a.ts", &["apps/api/b.ts", "packages/x.ts"]),
                module("apps/api/b.ts", &["apps/web/a.ts"]),
                module("packages/x.ts", &[]),
                module("lonely.ts", &[]),
            ],
            ..GraphDocument::default()
        }
    }

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 9, 22).unwrap_or_default()
    }

    #[test]
    fn a_fence_with_captures_ids_fix_and_decision() -> Result<(), EngineError> {
        let cfg = config(json!({ "forbidden": [{
            "name": "no-cross-app", "severity": "error", "comment": "Apps share packages only. adr:0003",
            "fix": "Move the code into packages/*.",
            "from": { "path": "^apps/([^/]+)/" }, "to": { "path": "^apps/([^/]+)/", "pathNot": "^apps/$1/" }
        }] }));
        let result = evaluate(
            document(),
            &cfg,
            &EvalOptions {
                today: today(),
                ..EvalOptions::default()
            },
        )?;
        let v = result.violations();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].from, "apps/api/b.ts");
        assert_eq!(v[0].fix.as_deref(), Some("Move the code into packages/*."));
        assert_eq!(v[0].decision.as_deref(), Some("adr:0003"));
        assert_eq!(
            v[0].id.as_deref(),
            Some(violation_id("no-cross-app", "apps/api/b.ts", "apps/web/a.ts", "import").as_str())
        );
        assert_eq!(result.document.summary.error, 2);
        assert_eq!(result.error_count(), 2);
        assert!(result.vacuous.is_empty());
        assert_eq!(result.rule_stats[0].from_matches, 2);
        assert_eq!(result.rule_stats[0].violations, 2);
        let a = &result.document.modules[0];
        assert!(!a.dependencies[0].valid);
        assert!(a.dependencies[0].circular, "a and b form a cycle");
        assert_eq!(result.document.summary.total_cruised, 4);
        assert_eq!(result.document.summary.total_dependencies_cruised, Some(3));
        Ok(())
    }

    #[test]
    fn liveness_and_allow_empty() -> Result<(), EngineError> {
        let cfg = config(json!({ "forbidden": [
            { "name": "dead", "from": { "path": "^nowhere/" }, "to": {} },
            { "name": "opted-out", "allowEmpty": true, "from": { "path": "^nowhere/" }, "to": {} },
            { "name": "dependents", "from": {}, "module": { "path": "^nowhere", "numberOfDependentsLessThan": 1 } }
        ] }));
        let result = evaluate(document(), &cfg, &EvalOptions::default())?;
        let names: Vec<(&str, &str)> = result
            .vacuous
            .iter()
            .map(|v| (v.name.as_str(), v.side.as_str()))
            .collect();
        assert_eq!(names, [("dead", "from"), ("dependents", "module")]);
        assert_eq!(
            result.document.summary.vacuous_rules.as_ref().map(Vec::len),
            Some(2)
        );
        let off = evaluate(
            document(),
            &cfg,
            &EvalOptions {
                liveness: false,
                ..EvalOptions::default()
            },
        )?;
        assert!(off.vacuous.is_empty());
        Ok(())
    }

    #[test]
    fn orphans_and_known_violations() -> Result<(), EngineError> {
        let cfg = config(json!({
            "forbidden": [
                { "name": "no-orphans", "severity": "error", "from": { "orphan": true }, "to": {} },
                { "name": "no-circular", "severity": "error", "from": {}, "to": { "circular": true } }
            ],
            "options": { "knownViolations": [
                { "type": "module", "from": "lonely.ts", "to": "lonely.ts", "rule": { "name": "no-orphans", "severity": "error" } },
                { "id": violation_id("no-circular", "apps/web/a.ts", "apps/api/b.ts", "import") },
                { "id": "RB-00000000", "expires": "2020-01-01" }
            ] }
        }));
        let result = evaluate(
            document(),
            &cfg,
            &EvalOptions {
                today: today(),
                ..EvalOptions::default()
            },
        )?;
        let severities: Vec<(String, Severity)> = result
            .violations()
            .iter()
            .map(|v| (v.from.clone(), v.rule.severity))
            .collect();
        assert!(severities.contains(&("lonely.ts".into(), Severity::Ignore)));
        // The softened edge of the cycle sorts after the other edge, which is the same cycle, so
        // only the error survives deduplication, as in dependency-cruiser.
        assert!(severities.contains(&("apps/api/b.ts".into(), Severity::Error)));
        let softened = &result.document.modules[0].dependencies[0];
        assert_eq!(
            softened.rules.as_ref().map(|r| r[0].severity),
            Some(Severity::Ignore)
        );
        assert_eq!(result.expired.len(), 1);
        assert_eq!(result.expired[0].kind, "knownViolation");
        assert_eq!(result.error_count(), result.document.summary.error + 1);
        Ok(())
    }

    #[test]
    fn expired_rules_fail_the_day_after() -> Result<(), EngineError> {
        let cfg = config(
            json!({ "forbidden": [{ "name": "temp", "expires": "2026-09-21", "from": {}, "to": {} }] }),
        );
        let result = evaluate(
            document(),
            &cfg,
            &EvalOptions {
                today: today(),
                ..EvalOptions::default()
            },
        )?;
        assert_eq!(
            result.expired,
            [Expired {
                name: "temp".into(),
                expires: NaiveDate::from_ymd_opt(2026, 9, 21).unwrap_or_default(),
                kind: "rule".into()
            }]
        );
        assert_eq!(
            result.document.summary.expired,
            Some(vec![ExpiredEntry {
                name: "temp".into(),
                expires: "2026-09-21".into(),
                kind: "rule".into()
            }]),
            "the saved result carries it, so fmt --exit-code counts it (ADR-0031)"
        );
        let on_the_day = evaluate(
            document(),
            &cfg,
            &EvalOptions {
                today: NaiveDate::from_ymd_opt(2026, 9, 21).unwrap_or_default(),
                ..EvalOptions::default()
            },
        )?;
        assert!(on_the_day.expired.is_empty());
        assert_eq!(on_the_day.document.summary.expired, None);
        Ok(())
    }

    #[test]
    fn expired_element_slice_and_diagram_rules_fail_too() -> Result<(), EngineError> {
        let cfg = config(json!({
            "forbidden": [{ "name": "dep", "expires": "2026-09-20", "from": {}, "to": {} }],
            "elements": [
                { "name": "el", "expires": "2026-09-21", "select": { "kind": "class" }, "should": { "beSealed": true } },
                { "name": "el-live", "expires": "2026-09-22", "select": { "kind": "class" }, "should": { "beSealed": true } }
            ],
            "slices": [{ "name": "sl", "expires": "2026-01-01", "matching": "src/(*)/", "should": "beFreeOfCycles" }],
            "diagrams": [{ "name": "dg", "expires": "2025-12-31", "select": { "kind": "type" }, "adhereTo": "d.puml" }]
        }));
        assert_eq!(cfg.rules.elements.len(), 2, "the configuration loads");
        let expired: Vec<(String, String)> = expired_rules(&cfg.rules, today())
            .into_iter()
            .map(|e| (e.name, e.expires.format("%Y-%m-%d").to_string()))
            .collect();
        assert_eq!(
            expired,
            [
                ("dep".to_owned(), "2026-09-20".to_owned()),
                ("el".to_owned(), "2026-09-21".to_owned()),
                ("sl".to_owned(), "2026-01-01".to_owned()),
                ("dg".to_owned(), "2025-12-31".to_owned()),
            ],
            "every family, in order; `el-live` expires today and still applies"
        );
        // Through the engine, an expired slice rule is counted by the exit code.
        let slice_only = config(json!({
            "slices": [{ "name": "sl", "expires": "2026-01-01", "matching": "apps/(*)/", "should": "beFreeOfCycles", "allowEmpty": true }]
        }));
        let result = evaluate(
            document(),
            &slice_only,
            &EvalOptions {
                today: today(),
                ..EvalOptions::default()
            },
        )?;
        assert_eq!(result.expired.len(), 1);
        assert_eq!(result.expired[0].name, "sl");
        assert!(result.error_count() >= 1);
        Ok(())
    }

    #[test]
    fn folder_rules_turn_metrics_on() -> Result<(), EngineError> {
        let cfg = config(
            json!({ "forbidden": [{ "name": "folder-cycles", "scope": "folder", "severity": "error", "from": {}, "to": { "circular": true } }] }),
        );
        assert!(needs_metrics(&cfg.rules.dependencies));
        let result = evaluate(document(), &cfg, &EvalOptions::default())?;
        assert!(result.document.folders.is_some());
        assert!(result.document.modules[0].instability.is_some());
        assert!(
            result
                .violations()
                .iter()
                .any(|v| v.rule.name == "folder-cycles")
        );
        Ok(())
    }

    #[test]
    fn without_validation_everything_is_valid() -> Result<(), EngineError> {
        let cfg = config(
            json!({ "forbidden": [{ "name": "all", "severity": "error", "from": {}, "to": {} }] }),
        );
        let result = evaluate(
            document(),
            &cfg,
            &EvalOptions {
                validate: false,
                liveness: false,
                ..EvalOptions::default()
            },
        )?;
        assert!(result.violations().is_empty());
        assert!(result.document.modules.iter().all(|m| m.valid));
        Ok(())
    }

    #[test]
    fn allowed_rules_and_required_rules() -> Result<(), EngineError> {
        let cfg = config(json!({
            "allowed": [{ "fix": "Only import packages.", "from": {}, "to": { "path": "^packages/" } }],
            "allowedSeverity": "error",
            "required": [{ "name": "needs-packages", "severity": "warn", "module": { "path": "^apps/api" }, "to": { "path": "^packages/" } }]
        }));
        let result = evaluate(document(), &cfg, &EvalOptions::default())?;
        let names: Vec<&str> = result
            .violations()
            .iter()
            .map(|v| v.rule.name.as_str())
            .collect();
        assert!(names.contains(&"not-in-allowed"));
        assert!(names.contains(&"needs-packages"));
        let allowed = result
            .violations()
            .iter()
            .find(|v| v.rule.name == "not-in-allowed");
        assert_eq!(
            allowed.and_then(|v| v.fix.as_deref()),
            Some("Only import packages.")
        );
        assert_eq!(result.rule_stats[0].name, "allowed[0]");
        assert_eq!(result.rule_stats[1].to_matches, 1);
        Ok(())
    }

    /// The `fix` and decision of each `not-in-allowed` violation, by its `from`.
    type AllowedText = (String, Option<String>, Option<String>);

    fn allowed_texts(allowed: &Value) -> Result<Vec<AllowedText>, EngineError> {
        let cfg = config(json!({ "allowed": allowed, "allowedSeverity": "error" }));
        let result = evaluate(document(), &cfg, &EvalOptions::default())?;
        Ok(result
            .violations()
            .iter()
            .filter(|v| v.rule.name == "not-in-allowed")
            .map(|v| (v.from.clone(), v.fix.clone(), v.decision.clone()))
            .collect())
    }

    #[test]
    fn a_not_in_allowed_violation_carries_the_fix_of_the_entry_that_applies()
    -> Result<(), EngineError> {
        // apps/web/a.ts -> apps/api/b.ts and apps/api/b.ts -> apps/web/a.ts match no entry.
        let texts = allowed_texts(&json!([
            { "from": { "path": "^packages/" }, "to": {}, "fix": "Packages import anything." },
            { "from": { "path": "^apps/web/" }, "to": { "path": "^packages/" },
              "fix": "The web app imports packages only.", "comment": "Web reads packages. adr:0042" },
            { "from": { "path": "^apps/api/" }, "to": { "path": "^packages/" } },
            { "from": { "path": "^apps/" }, "to": { "path": "^nothing/" }, "fix": "Apps import packages." }
        ]))?;
        assert_eq!(
            texts,
            [
                (
                    "apps/api/b.ts".to_owned(),
                    Some("Apps import packages.".to_owned()),
                    None
                ),
                (
                    "apps/web/a.ts".to_owned(),
                    Some("The web app imports packages only.".to_owned()),
                    Some("adr:0042".to_owned())
                ),
            ],
            "the first entry selecting the module that has a fix, not the first entry"
        );
        // No entry selecting the module has a fix: the rule set's text, every entry's fix once,
        // in order, and the decision of the first entry.
        let texts = allowed_texts(&json!([
            { "from": { "path": "^packages/" }, "to": {}, "comment": "adr:0001" },
            { "from": { "path": "^lonely" }, "to": {}, "fix": "Lonely imports anything.", "comment": "adr:0002" },
            { "from": { "path": "^apps/" }, "to": { "path": "^packages/" } },
            { "from": { "path": "^packages/" }, "to": {}, "fix": "Packages import anything." },
            { "from": { "path": "^lone" }, "to": {}, "fix": "Lonely imports anything." }
        ]))?;
        assert_eq!(texts.len(), 2);
        for (from, fix, decision) in &texts {
            assert_eq!(
                fix.as_deref(),
                Some("Lonely imports anything. Packages import anything."),
                "{from}"
            );
            assert_eq!(decision.as_deref(), Some("adr:0001"), "{from}");
        }
        // No entry has a fix: none, and the decision of the first entry.
        let texts = allowed_texts(&json!([
            { "from": { "path": "^packages/" }, "to": {}, "comment": "adr:0007" },
            { "from": { "path": "^apps/" }, "to": { "path": "^packages/" }, "comment": "adr:0008" }
        ]))?;
        assert_eq!(texts.len(), 2);
        for (from, fix, decision) in &texts {
            assert_eq!(fix.as_deref(), None, "{from}");
            assert_eq!(decision.as_deref(), Some("adr:0007"), "{from}");
        }
        Ok(())
    }

    #[test]
    fn only_not_in_allowed_reads_the_allowed_entries() {
        let cfg = config(json!({
            "allowed": [{ "from": {}, "to": { "path": "^packages/" }, "fix": "Only import packages.", "comment": "adr:0042" }],
            "allowedSeverity": "error"
        }));
        let rules = &cfg.rules.dependencies;
        let mut violations = vec![
            json!({ "type": "dependency", "from": "apps/web/a.ts", "to": "apps/api/b.ts",
                    "rule": { "name": "some-other-rule", "severity": "error" } }),
            json!({ "type": "dependency", "from": "apps/web/a.ts", "to": "apps/api/b.ts",
                    "rule": { "name": "not-in-allowed", "severity": "error" } }),
        ];
        annotate(&mut violations, &[], rules, &ModuleFacts::default());
        assert!(violations[0].get("fix").is_none(), "{}", violations[0]);
        assert!(violations[0].get("decision").is_none(), "{}", violations[0]);
        assert_eq!(violations[1]["fix"], json!("Only import packages."));
        assert_eq!(violations[1]["decision"], json!("adr:0042"));
    }

    #[test]
    fn an_allowed_entry_selects_by_the_cross_language_keys_of_its_from() -> Result<(), EngineError>
    {
        let mut document = document();
        for module in &mut document.modules {
            module.language = Some(rb_model::Language::Typescript);
        }
        let cfg = config(json!({ "allowed": [
            { "from": { "language": "python" }, "to": {}, "fix": "Python imports anything." },
            { "from": { "language": "typescript", "path": "^apps/" }, "to": { "path": "^packages/" },
              "fix": "TypeScript apps import packages." }
        ], "allowedSeverity": "error" }));
        let result = evaluate(document, &cfg, &EvalOptions::default())?;
        let fixes: Vec<Option<&str>> = result
            .violations()
            .iter()
            .filter(|v| v.rule.name == "not-in-allowed")
            .map(|v| v.fix.as_deref())
            .collect();
        assert_eq!(fixes, [Some("TypeScript apps import packages."); 2]);
        Ok(())
    }

    #[test]
    fn known_violations_soften_only_their_own_kind() -> Result<(), EngineError> {
        let cfg = config(json!({
            "forbidden": [
                { "name": "no-orphans", "severity": "error", "from": { "orphan": true }, "to": {} },
                { "name": "no-packages", "severity": "error", "from": {}, "to": { "path": "^packages/" } }
            ],
            "options": { "knownViolations": [
                { "type": "module", "from": "lonely.ts", "to": "lonely.ts", "rule": { "name": "other", "severity": "error" } },
                { "type": "module", "from": "elsewhere.ts", "to": "elsewhere.ts", "rule": { "name": "no-orphans", "severity": "error" } },
                { "type": "dependency", "from": "lonely.ts", "to": "lonely.ts", "rule": { "name": "no-orphans", "severity": "error" } },
                { "type": "module", "from": "apps/web/a.ts", "to": "packages/x.ts", "rule": { "name": "no-packages", "severity": "error" } },
                { "id": "RB-00000000", "expires": "2026-09-22" }
            ] }
        }));
        let result = evaluate(
            document(),
            &cfg,
            &EvalOptions {
                today: today(),
                ..EvalOptions::default()
            },
        )?;
        let found: Vec<(&str, &str, Severity)> = result
            .violations()
            .iter()
            .map(|v| (v.rule.name.as_str(), v.from.as_str(), v.rule.severity))
            .collect();
        assert_eq!(
            found,
            [
                ("no-orphans", "lonely.ts", Severity::Error),
                ("no-packages", "apps/web/a.ts", Severity::Error),
            ]
        );
        assert_eq!(result.document.summary.ignore, Some(0));
        assert!(
            result.expired.is_empty(),
            "an entry expiring today still applies today"
        );
        Ok(())
    }

    #[test]
    fn element_violations_are_baselined_and_stale_entries_are_named() -> Result<(), EngineError> {
        let class = |full: &str, file: &str, sealed: bool| {
            json!({ "fullName": full, "name": full.rsplit('.').next().unwrap_or(full), "namespace": "S",
                    "kind": "class", "language": "dotnet", "file": file, "sealed": sealed })
        };
        let code: rb_model::CodeLayer = serde_json::from_value(json!({ "types": [
            class("S.A", "a.cs", false), class("S.B", "b.cs", false), class("S.C", "c.cs", true)
        ] }))?;
        let document = GraphDocument {
            code: Some(code),
            ..GraphDocument::default()
        };
        let cfg = config(json!({
            "elements": [{ "name": "sealed", "fix": "Seal it.",
                "select": { "kind": "class" }, "should": { "beSealed": true } }],
            "options": { "knownViolations": [
                { "type": "element", "rule": { "name": "sealed" }, "to": "S.A" },
                { "id": violation_id("sealed", "b.cs", "S.B", "beSealed") },
                { "type": "element", "rule": { "name": "sealed" }, "to": "S.Gone" }
            ] }
        }));
        let result = evaluate(
            document,
            &cfg,
            &EvalOptions {
                today: today(),
                liveness: false,
                ..EvalOptions::default()
            },
        )?;
        let found: Vec<(&str, Severity)> = result
            .violations()
            .iter()
            .map(|v| (v.to.as_str(), v.rule.severity))
            .collect();
        assert_eq!(
            found,
            [("S.A", Severity::Ignore), ("S.B", Severity::Ignore)]
        );
        let summary = &result.document.summary;
        assert_eq!((summary.error, summary.ignore), (0, Some(2)));
        assert_eq!(result.unmatched_known, [2]);
        assert_eq!(
            summary
                .rule_set_used
                .as_ref()
                .and_then(|r| r.get("elements"))
                .cloned(),
            Some(json!([{ "name": "sealed", "severity": "error", "fix": "Seal it." }]))
        );
        Ok(())
    }

    #[test]
    fn a_configuration_of_diagram_rules_alone_is_evaluated()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = std::env::temp_dir().join(format!("rb-diagram-only-{}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        std::fs::write(
            folder.join("d.puml"),
            "@startuml\n[A] <<S.A.*>>\n[B] <<S.B.*>>\n[A] --> [B]\n@enduml\n",
        )?;
        let class = |full: &str, namespace: &str, target: &str| {
            json!({ "fullName": full, "name": full.rsplit('.').next().unwrap_or(full),
                    "namespace": namespace, "kind": "class", "language": "dotnet", "file": "a.cs",
                    "dependencies": [{ "target": target, "kind": "field" }] })
        };
        let run = |code: Value| -> Result<Vec<String>, Box<dyn std::error::Error>> {
            let document = GraphDocument {
                code: Some(serde_json::from_value(code)?),
                ..GraphDocument::default()
            };
            let mut cfg = config(json!({
                "diagrams": [{ "name": "drawn", "select": { "kind": "class" }, "adhereTo": "d.puml" }]
            }));
            assert_eq!(cfg.rules.diagrams.len(), 1, "the configuration loads");
            assert!(cfg.rules.elements.is_empty() && cfg.rules.slices.is_empty());
            cfg.files = vec![folder.join("rulebearing.yaml")];
            let options = EvalOptions {
                liveness: false,
                ..EvalOptions::default()
            };
            Ok(evaluate(document, &cfg, &options)?
                .violations()
                .iter()
                .map(|v| format!("{} {}", v.rule.name, v.to))
                .collect())
        };
        // A depends on B as drawn; B depends on A, which the diagram does not draw.
        let drawn = run(
            json!({ "types": [class("S.A.X", "S.A", "S.B.Y"), class("S.B.Y", "S.B", "S.B.Y")] }),
        );
        let undrawn = run(
            json!({ "types": [class("S.A.X", "S.A", "S.B.Y"), class("S.B.Y", "S.B", "S.A.X")] }),
        );
        std::fs::remove_dir_all(&folder)?;
        assert_eq!(drawn?, Vec::<String>::new());
        assert_eq!(undrawn?, ["drawn S.B.Y"]);
        Ok(())
    }

    #[test]
    fn slice_rules_see_the_module_layer() -> Result<(), EngineError> {
        let module = |source: &str, deps: &[&str]| Module {
            language: Some(rb_model::Language::Typescript),
            dependencies: deps.iter().map(|d| edge(d)).collect(),
            ..Module::new(source)
        };
        let document = GraphDocument {
            modules: vec![
                module("src/features/a/x.ts", &["src/features/b/y.ts"]),
                module("src/features/b/y.ts", &[]),
            ],
            ..GraphDocument::default()
        };
        let cfg = config(json!({ "slices": [{ "name": "apart",
            "matching": "src/features/(**)//", "should": "notDependOnEachOther" }] }));
        let result = evaluate(
            document,
            &cfg,
            &EvalOptions {
                liveness: false,
                ..EvalOptions::default()
            },
        )?;
        let found: Vec<(&str, &str)> = result
            .violations()
            .iter()
            .map(|v| (v.rule.name.as_str(), v.from.as_str()))
            .collect();
        assert_eq!(found, [("apart", "a")]);
        Ok(())
    }

    /// `rb-cli` skips the re-summary when a report filters and collapses nothing; that is only
    /// sound while it gives back the engine's own document, for every kind of rule.
    #[test]
    fn the_unfiltered_report_is_the_engine_s_document() -> Result<(), EngineError> {
        for rules in [
            json!({ "forbidden": [
                { "name": "no-cross-app", "severity": "error", "comment": "adr:0003", "fix": "Move it.",
                  "from": { "path": "^apps/([^/]+)/" }, "to": { "path": "^apps/([^/]+)/", "pathNot": "^apps/$1/" } },
                { "name": "no-circular", "severity": "warn", "from": {}, "to": { "circular": true } },
                { "name": "no-orphans", "severity": "info", "from": { "orphan": true }, "to": {} }
            ] }),
            json!({ "allowed": [{ "from": {}, "to": { "path": "^packages/" } }], "allowedSeverity": "warn" }),
            json!({ "forbidden": [{ "name": "folders", "scope": "folder", "severity": "error",
                "from": { "path": "^apps/" }, "to": { "moreUnstable": true } }] }),
            json!({ "forbidden": [{ "name": "f", "severity": "error", "from": {}, "to": { "path": "^apps/api" } }],
                "options": { "knownViolations": [{ "from": "apps/web/a.ts", "to": "apps/api/b.ts",
                    "rule": { "name": "f", "severity": "error" } }] } }),
            json!({ "forbidden": [{ "name": "f", "severity": "warn", "from": {}, "to": { "path": "^packages/" } }],
                "slices": [{ "name": "apps", "matching": "apps/(*)/", "should": "notDependOnEachOther" }] }),
        ] {
            let cfg = config(rules.clone());
            let result = evaluate(
                document(),
                &cfg,
                &EvalOptions {
                    liveness: false,
                    today: today(),
                    args: vec!["apps".into()],
                    ..EvalOptions::default()
                },
            )?;
            let rewrapped = crate::rewrap::rewrap(
                result.document.clone(),
                &crate::rewrap::FormatOptions::default(),
                Some(&cfg.rules.dependencies),
            )?;
            assert_eq!(rewrapped, result.document, "{rules}");
        }
        Ok(())
    }

    #[test]
    fn metrics_are_needed_only_for_instability_and_folders() {
        let plain = config(
            json!({ "forbidden": [{ "name": "p", "from": {}, "to": { "circular": true } }] }),
        );
        assert!(!needs_metrics(&plain.rules.dependencies));
        let unstable =
            config(json!({ "allowed": [{ "from": {}, "to": { "moreUnstable": true } }] }));
        assert!(needs_metrics(&unstable.rules.dependencies));
        let project = config(
            json!({ "forbidden": [{ "name": "p", "scope": "project", "from": {}, "to": { "circular": true } }] }),
        );
        assert!(needs_metrics(&project.rules.dependencies));
    }

    #[test]
    fn metrics_follow_the_flag_the_reporter_and_the_rules() {
        let mut plain = config(
            json!({ "forbidden": [{ "name": "p", "from": {}, "to": { "circular": true } }] }),
        );
        plain.options.reporter_options =
            Some(json!({ "dot": { "showMetrics": true }, "ddot": { "showMetrics": "yes" } }));
        assert!(wants_metrics(&plain, true, "err"), "the flag");
        assert!(wants_metrics(&plain, false, "metrics"), "the reporter");
        assert!(wants_metrics(&plain, false, "dot"), "showMetrics: true");
        assert!(!wants_metrics(&plain, false, "ddot"), "only true counts");
        assert!(!wants_metrics(&plain, false, "err"));
        let unstable =
            config(json!({ "allowed": [{ "from": {}, "to": { "moreUnstable": true } }] }));
        assert!(wants_metrics(&unstable, false, "err"), "a rule needs them");
    }

    #[test]
    fn the_summary_counts_each_severity_and_records_the_options() -> Result<(), EngineError> {
        let cfg = config(json!({ "forbidden": [
            { "name": "w", "severity": "warn", "from": {}, "to": { "path": "^packages/" } },
            { "name": "i", "severity": "info", "from": {}, "to": { "path": "^apps/api" } }
        ] }));
        let result = evaluate(
            document(),
            &cfg,
            &EvalOptions {
                args: vec!["apps".into(), "packages".into()],
                options_used: json!({ "outputType": "json", "progress": "none" })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                ..EvalOptions::default()
            },
        )?;
        let summary = &result.document.summary;
        assert_eq!(
            (summary.error, summary.warn, summary.info, summary.ignore),
            (0, 1, 1, Some(0))
        );
        assert_eq!(
            Value::Object(summary.options_used.clone()),
            json!({ "outputType": "json", "args": "apps packages" })
        );
        Ok(())
    }

    #[test]
    fn rule_set_used_only_when_there_are_rules() -> Result<(), EngineError> {
        let bare = evaluate(document(), &config(json!({})), &EvalOptions::default())?;
        assert_eq!(bare.document.summary.rule_set_used, None);
        assert_eq!(bare.document.folders, None, "no metrics, no folders");
        let ruled = evaluate(
            document(),
            &config(json!({ "forbidden": [{ "name": "p", "from": {}, "to": {} }] })),
            &EvalOptions::default(),
        )?;
        assert!(ruled.document.summary.rule_set_used.is_some());
        Ok(())
    }

    #[test]
    fn module_facts_are_built_only_for_cross_language_rules() {
        let rule = |value: Value| -> Rule { serde_json::from_value(value).unwrap_or_default() };
        let plain = || rule(json!({ "from": { "path": "^a" }, "to": { "circular": true } }));
        assert!(!uses_cross_language(&DependencyRules {
            forbidden: vec![plain()],
            allowed: vec![plain()],
            required: vec![plain()],
            ..DependencyRules::default()
        }));
        for (list, value) in [
            (
                "forbidden",
                json!({ "from": { "language": "dotnet" }, "to": {} }),
            ),
            (
                "allowed",
                json!({ "from": {}, "to": { "namespace": "^A" } }),
            ),
            (
                "required",
                json!({ "from": {}, "to": { "dependencyKind": "body" } }),
            ),
            (
                "forbidden",
                json!({ "from": {}, "to": { "dependencyKindNot": "body" } }),
            ),
        ] {
            let mut rules = DependencyRules::default();
            match list {
                "forbidden" => rules.forbidden.push(rule(value.clone())),
                "allowed" => rules.allowed.push(rule(value.clone())),
                _ => rules.required.push(rule(value.clone())),
            }
            assert!(uses_cross_language(&rules), "{list}: {value}");
        }
    }

    #[test]
    fn placeholders_are_a_dollar_and_a_digit() {
        assert!(has_placeholder("^apps/$1/"));
        assert!(!has_placeholder("^apps/v2/"));
        assert!(!has_placeholder("x$|^$a"));
        assert!(!has_placeholder("$"));
    }

    fn to_matches(rule: &Rule, family: Family, modules: &[Value]) -> usize {
        match_counts(
            &[Probe::new(rule, family)],
            modules,
            &ModuleFacts::default(),
        )[0]
        .1
    }

    fn selects(rule: &Rule, module: &Value, facts: &ModuleFacts) -> bool {
        let counts = match_counts(
            &[Probe::new(rule, Family::Forbidden)],
            std::slice::from_ref(module),
            facts,
        );
        counts[0].0 == 1
    }

    #[test]
    fn stats_count_selected_modules_and_matched_targets() {
        let modules: Vec<Value> = document()
            .modules
            .iter()
            .filter_map(|m| serde_json::to_value(m).ok())
            .collect();
        let rule = |value: Value| -> Rule { serde_json::from_value(value).unwrap_or_default() };
        let fence = rule(
            json!({ "from": {}, "to": { "path": "^(apps|packages)/", "pathNot": "^apps/api" } }),
        );
        assert_eq!(to_matches(&fence, Family::Forbidden, &modules), 2);
        let captured = rule(
            json!({ "from": {}, "to": { "path": "^(apps|packages)/", "pathNot": "^apps/$1" } }),
        );
        assert_eq!(
            to_matches(&captured, Family::Forbidden, &modules),
            3,
            "a pathNot with a placeholder cannot be counted without a from, so it is left out"
        );
        assert_eq!(
            to_matches(
                &rule(json!({ "from": {}, "to": { "path": "^$1" } })),
                Family::Forbidden,
                &modules
            ),
            0
        );
        // Dependencies for a dependency rule; modules for reachability and required rules.
        let apps_or_lonely = rule(json!({ "from": {}, "to": { "path": "^(apps|lonely)" } }));
        assert_eq!(to_matches(&apps_or_lonely, Family::Forbidden, &modules), 2);
        assert_eq!(to_matches(&apps_or_lonely, Family::Required, &modules), 3);
        let reachable =
            rule(json!({ "from": {}, "to": { "path": "^(apps|lonely)", "reachable": true } }));
        assert_eq!(to_matches(&reachable, Family::Forbidden, &modules), 3);

        let not_api =
            rule(json!({ "from": { "path": "^apps/", "pathNot": "^apps/api" }, "to": {} }));
        assert!(selects(&not_api, &modules[0], &ModuleFacts::default()));
        assert!(!selects(&not_api, &modules[1], &ModuleFacts::default()));
        assert!(!selects(&not_api, &modules[2], &ModuleFacts::default()));
        let module_not = rule(json!({ "module": { "pathNot": "^apps/" }, "to": {} }));
        assert!(!selects(&module_not, &modules[0], &ModuleFacts::default()));
        assert!(selects(&module_not, &modules[3], &ModuleFacts::default()));
    }

    #[test]
    fn edge_kinds_are_looked_up_for_the_wanted_edges_only() {
        let modules = vec![
            json!({ "source": "a", "dependencies": [
                { "resolved": "b", "dependencyKind": "import" },
                { "resolved": "c", "dependencyKind": "body" },
                { "resolved": "b", "dependencyKind": "field" }
            ] }),
            json!({ "source": "b", "dependencies": [{ "resolved": "a" }] }),
            json!({ "source": "a", "dependencies": [{ "resolved": "c", "dependencyKind": "call" }] }),
            json!({ "source": "c", "dependencies": [{ "resolved": "a", "dependencyKind": "import" }] }),
        ];
        let kinds = edge_kinds(&modules, &[("a", "b"), ("a", "c"), ("b", "a"), ("z", "a")]);
        let mut found: Vec<(&str, &str, &str)> =
            kinds.iter().map(|((f, t), k)| (*f, *t, *k)).collect();
        found.sort_unstable();
        assert_eq!(
            found,
            [("a", "b", "field"), ("a", "c", "call")],
            "the later edge of two with the same ends wins; an edge without a kind has none"
        );
        assert!(edge_kinds(&modules, &[]).is_empty());
    }

    /// The counts `rules --json` printed before they were taken in one pass: each rule over
    /// the whole graph on its own.
    fn reference_counts(rule: &Rule, family: Family, modules: &[Value]) -> (usize, usize) {
        use crate::matchers::pattern;
        let (path, path_not) = match &rule.module {
            Some(m) => (pattern(m.path.as_ref()), pattern(m.path_not.as_ref())),
            None => (
                pattern(rule.from.path.as_ref()),
                pattern(rule.from.path_not.as_ref()),
            ),
        };
        let from = modules
            .iter()
            .filter(|m| {
                let source = js::text(m, "source");
                path.as_ref().is_none_or(|p| patterns::test(p, &source))
                    && path_not
                        .as_ref()
                        .is_none_or(|p| !patterns::test(p, &source))
            })
            .count();
        let Some(to_path) = pattern(rule.to.path.as_ref()).filter(|p| !has_placeholder(p)) else {
            return (from, 0);
        };
        let to_not = pattern(rule.to.path_not.as_ref()).filter(|p| !has_placeholder(p));
        let ok = |text: &str| {
            patterns::test(&to_path, text)
                && to_not.as_ref().is_none_or(|p| !patterns::test(p, text))
        };
        let to = if rule.to.reachable.is_some() || family == Family::Required {
            modules
                .iter()
                .filter(|m| ok(&js::text(m, "source")))
                .count()
        } else {
            modules
                .iter()
                .flat_map(|m| js::array(m, "dependencies"))
                .filter(|d| ok(&js::text(d, "resolved")))
                .count()
        };
        (from, to)
    }

    proptest::proptest! {
        /// One pass over the graph counts what each rule counted over it alone.
        #[test]
        fn match_counts_are_each_rules_own(
            specs in proptest::collection::vec(
                (0usize..4, 0usize..4, 0usize..5, 0usize..4, proptest::bool::ANY, proptest::bool::ANY, 0usize..3),
                1..5
            ),
            graph in proptest::collection::vec(
                (0usize..4, proptest::collection::vec(0usize..4, 0..4)),
                0..6
            )
        ) {
            const FROM: [Option<&str>; 4] = [None, Some("^a"), Some("b/"), Some("")];
            const TO: [Option<&str>; 5] = [None, Some("^a"), Some("y$"), Some("^$1"), Some("a|b")];
            const NAMES: [&str; 4] = ["a/x", "b/y", "ab", "c"];
            let keys = |pairs: [(&str, Option<&str>); 2]| -> Value {
                pairs
                    .into_iter()
                    .filter_map(|(key, value)| value.map(|v| (key.to_owned(), json!(v))))
                    .collect::<Map<String, Value>>()
                    .into()
            };
            let rule = |(path, not, to, to_not, module, reachable, _): (usize, usize, usize, usize, bool, bool, usize)| {
                let side = keys([("path", FROM[path]), ("pathNot", FROM[not])]);
                let mut value = json!({ "from": if module { json!({}) } else { side.clone() },
                    "to": keys([("path", TO[to]), ("pathNot", TO[to_not])]) });
                if module {
                    value["module"] = side;
                }
                if reachable {
                    value["to"]["reachable"] = json!(false);
                }
                serde_json::from_value::<Rule>(value)
            };
            let family = |at: usize| [Family::Forbidden, Family::Allowed, Family::Required][at];
            let mut rules: Vec<(Rule, Family)> = Vec::new();
            for spec in &specs {
                let parsed = rule(*spec);
                proptest::prop_assert!(parsed.is_ok(), "{:?}", parsed);
                rules.extend(parsed.ok().map(|r| (r, family(spec.6))));
            }
            let modules: Vec<Value> = graph
                .iter()
                .map(|(source, to)| {
                    let dependencies: Vec<Value> =
                        to.iter().map(|t| json!({ "resolved": NAMES[*t] })).collect();
                    json!({ "source": NAMES[*source], "dependencies": dependencies })
                })
                .collect();
            let probes: Vec<Probe<'_>> = rules.iter().map(|(r, f)| Probe::new(r, *f)).collect();
            let ours = match_counts(&probes, &modules, &ModuleFacts::default());
            let theirs: Vec<(usize, usize)> =
                rules.iter().map(|(r, f)| reference_counts(r, *f, &modules)).collect();
            proptest::prop_assert_eq!(ours, theirs);
        }
    }

    #[test]
    fn focus_narrows_the_graph() -> Result<(), EngineError> {
        let cfg = config(json!({ "options": { "focus": "^packages/" } }));
        let result = evaluate(document(), &cfg, &EvalOptions::default())?;
        let sources: Vec<&str> = result
            .document
            .modules
            .iter()
            .map(|m| m.source.as_str())
            .collect();
        assert_eq!(sources, ["apps/web/a.ts", "packages/x.ts"]);
        assert_eq!(result.document.modules[1].matches_focus, Some(true));
        Ok(())
    }
}
