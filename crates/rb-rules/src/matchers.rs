//! The restriction matchers: dependency-cruiser 18.2.0's `src/validate/matchers.mjs`, ported.
//!
//! - Specification: `test/validate/*.spec.mjs`, run unmodified by conformance gate 1 layer 2
//!   ([ADR-0009](../../../docs/adr/0009-conformance-suites-as-specification.md))
//! - Coverage: [coverage § Rules](../../../docs/artifacts/dependency-cruiser-18.2.0-coverage.md#rules)
//! - Decision: [ADR-0016](../../../docs/adr/0016-linear-time-regex-and-strict-compat.md)
//!   (captures substituted escaped)
//! - Plan: [Wave 1, Step 5](../../../docs/plans/implemented/0001-wave-1-typescript-parity.md#step-5-matchers-and-restriction-evaluation-1b)
//! - Requirement: [FR-RULE-01](../../../docs/prd.md#fr-rule-01)
//!
//! Each function keeps its upstream name in snake case and its upstream quirks. Two are worth
//! knowing: in `via` and `viaOnly`, a `pathNot` replaces the result of `path` rather than being
//! combined with it; and `ancestor` compares directories resolved against a working directory,
//! which here is a fixed virtual one deep enough that `../` never runs out of parents.
//!
//! **Cross-language keys** ([Wave 2, Step 8](../../../docs/plans/implemented/0002-wave-2-dotnet-python-element-rules.md#28-step-8-cross-language-rule-additions-per-language-dependencytypes-license-moreunstable-2d),
//! [FR-RULE-02](../../../docs/prd.md#fr-rule-02),
//! [design § Dependency rules](../../../docs/artifacts/design.md#dependency-rules-the-whole-of-dependency-cruiser-1820))
//! have no upstream. [`ModuleFacts`] indexes what they read about each module, from the document
//! alone: `language`, `namespaces[]` and `project` as the extractor wrote them, and the
//! assemblies of the types the code layer declares in the file. [`matches_cross_language`]
//! answers `language`, `namespace(Not)`, `project(Not)` and `assembly(Not)` for one side;
//! [`matches_dependency_kind`] answers `dependencyKind(Not)` over the edge. Every comparison is
//! a string the document carries; no language is special here
//! ([ADR-0010](../../../docs/adr/0010-crate-layout-and-extractor-boundary.md)).
//!
//! Which language records which property is data, the `records` table in
//! [`rb_config::capability`]. [`refuse_unrecorded`] refuses, before any evaluation, a rule whose
//! `from` or `to` narrows by a property a language that side can select does not record (a
//! `namespace` over TypeScript modules), unless the side's `language` key leaves that language
//! out ([ADR-0014](../../../docs/adr/0014-no-invented-cross-language-edges.md)): the key would
//! be false for every such module. `to` can select the targets of the edges from the modules
//! `from` can select, since no edge crosses languages.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use rb_config::Rule;
use rb_config::model::{CrossLanguageKeys, ToRestriction, ViaRestriction};
use rb_config::pattern::replace_group_placeholders;
use rb_model::options::Patterns;
use rb_model::{CodeLayer, DependencyType, Module};
use serde_json::Value;

use crate::js;
use crate::patterns;

/// A pattern as dependency-cruiser tests it: joined, and absent when empty (falsy).
pub fn pattern(patterns: Option<&Patterns>) -> Option<String> {
    pattern_ref(patterns).map(Cow::into_owned)
}

/// [`pattern`] without copying a single pattern: only a list is joined into a new string.
pub fn pattern_ref(patterns: Option<&Patterns>) -> Option<Cow<'_, str>> {
    let joined = match patterns? {
        Patterns::One(one) => Cow::Borrowed(one.as_str()),
        many @ Patterns::Many(_) => Cow::Owned(many.joined()),
    };
    (!joined.is_empty()).then_some(joined)
}

/// `replaceGroupPlaceholders(pattern, groups)`, borrowing the pattern when nothing can be
/// replaced: without groups, or without a `$`, which every placeholder starts with.
pub fn with_groups<'p>(pattern: &'p str, groups: &[String]) -> Cow<'p, str> {
    if groups.is_empty() || !pattern.contains('$') {
        Cow::Borrowed(pattern)
    } else {
        Cow::Owned(replace_group_placeholders(pattern, groups))
    }
}

/// dependency-cruiser's `DEPENDENCY_TYPE_DUPLICATES_THAT_MATTER`.
pub const DUPLICATES_THAT_MATTER: &[&str] = &[
    "core",
    "local",
    "localmodule",
    "npm",
    "npm-bundled",
    "npm-dev",
    "npm-no-pkg",
    "npm-optional",
    "npm-peer",
    "npm-unknown",
];

/// `propertyEquals(rule, dependency, property)`: when the rule names the property, the
/// dependency's value must be the same boolean.
pub fn property_equals(rule_value: Option<bool>, dependency: &Value, property: &str) -> bool {
    rule_value.is_none_or(|expected| dependency.get(property) == Some(&Value::Bool(expected)))
}

/// `propertyMatches(rule, dependency, ruleProperty, property)`.
pub fn property_matches(rule_value: Option<&Patterns>, dependency: &Value, property: &str) -> bool {
    pattern_ref(rule_value).is_none_or(|p| {
        js::truthy(dependency.get(property)) && patterns::test(&p, &js::text(dependency, property))
    })
}

/// `propertyMatchesNot(rule, dependency, ruleProperty, property)`.
pub fn property_matches_not(
    rule_value: Option<&Patterns>,
    dependency: &Value,
    property: &str,
) -> bool {
    pattern_ref(rule_value).is_none_or(|p| {
        js::truthy(dependency.get(property)) && !patterns::test(&p, &js::text(dependency, property))
    })
}

/// `matchesFromPath`.
pub fn matches_from_path(rule: &Rule, module: &Value) -> bool {
    pattern_ref(rule.from.path.as_ref())
        .is_none_or(|p| patterns::test(&p, &js::text(module, "source")))
}

/// `matchesFromPathNot`.
pub fn matches_from_path_not(rule: &Rule, module: &Value) -> bool {
    pattern_ref(rule.from.path_not.as_ref())
        .is_none_or(|p| !patterns::test(&p, &js::text(module, "source")))
}

/// `matchesModulePath`.
pub fn matches_module_path(rule: &Rule, module: &Value) -> bool {
    pattern_ref(rule.module.as_ref().and_then(|m| m.path.as_ref()))
        .is_none_or(|p| patterns::test(&p, &js::text(module, "source")))
}

/// `matchesModulePathNot`.
pub fn matches_module_path_not(rule: &Rule, module: &Value) -> bool {
    pattern_ref(rule.module.as_ref().and_then(|m| m.path_not.as_ref()))
        .is_none_or(|p| !patterns::test(&p, &js::text(module, "source")))
}

fn to_path(rule: &Rule, text: &str, groups: &[String]) -> bool {
    pattern_ref(rule.to.path.as_ref())
        .is_none_or(|p| patterns::test(&with_groups(&p, groups), text))
}

fn to_path_not(rule: &Rule, text: &str, groups: &[String]) -> bool {
    pattern_ref(rule.to.path_not.as_ref())
        .is_none_or(|p| !patterns::test(&with_groups(&p, groups), text))
}

/// `matchesToPath`: `to.path` against the dependency's `resolved`.
pub fn matches_to_path(rule: &Rule, dependency: &Value, groups: &[String]) -> bool {
    to_path(rule, &js::text(dependency, "resolved"), groups)
}

/// `matchToModulePath`: `to.path` against a module's `source`.
pub fn match_to_module_path(rule: &Rule, module: &Value, groups: &[String]) -> bool {
    to_path(rule, &js::text(module, "source"), groups)
}

/// `matchesToPathNot`.
pub fn matches_to_path_not(rule: &Rule, dependency: &Value, groups: &[String]) -> bool {
    to_path_not(rule, &js::text(dependency, "resolved"), groups)
}

/// `matchToModulePathNot`.
pub fn match_to_module_path_not(rule: &Rule, module: &Value, groups: &[String]) -> bool {
    to_path_not(rule, &js::text(module, "source"), groups)
}

/// `intersects(left, right)`.
fn intersects<'a>(left: impl IntoIterator<Item = &'a str>, right: &[DependencyType]) -> bool {
    left.into_iter()
        .any(|l| right.iter().any(|r| r.as_str() == l))
}

/// The strings of the dependency's `dependencyTypes`, as [`js::strings`] lists them.
fn types_of(dependency: &Value) -> impl Iterator<Item = &str> {
    js::array(dependency, "dependencyTypes")
        .iter()
        .filter_map(Value::as_str)
}

/// `matchesToDependencyTypes`.
pub fn matches_to_dependency_types(rule: &Rule, dependency: &Value) -> bool {
    rule.to
        .dependency_types
        .as_ref()
        .is_none_or(|types| intersects(types_of(dependency), types))
}

/// `matchesToDependencyTypesNot`.
pub fn matches_to_dependency_types_not(rule: &Rule, dependency: &Value) -> bool {
    rule.to
        .dependency_types_not
        .as_ref()
        .is_none_or(|types| !intersects(types_of(dependency), types))
}

fn step_has_any(step: &Value, types: &[DependencyType]) -> bool {
    let step_types = js::strings(step, "dependencyTypes");
    types.iter().any(|t| step_types.contains(&t.as_str()))
}

/// A quantifier over the steps of a cycle: `Array.prototype.some` or `every`.
type Quantifier = fn(&[Value], &dyn Fn(&Value) -> bool) -> bool;

fn via_matches(
    via: &ViaRestriction,
    cycle: &[Value],
    groups: &[String],
    some: Quantifier,
    every: Quantifier,
) -> bool {
    let name_matches = |p: &str| {
        let pattern = with_groups(p, groups).into_owned();
        move |step: &Value| patterns::test(&pattern, &js::text(step, "name"))
    };
    let mut result = true;
    if let Some(p) = pattern_ref(via.path.as_ref()) {
        result = some(cycle, &name_matches(&p));
    }
    if let Some(p) = pattern_ref(via.path_not.as_ref()) {
        result = !every(cycle, &name_matches(&p));
    }
    if let Some(types) = &via.dependency_types {
        result = result && some(cycle, &|step| step_has_any(step, types));
    }
    if let Some(types) = &via.dependency_types_not {
        result = result && !every(cycle, &|step| step_has_any(step, types));
    }
    result
}

fn any(items: &[Value], f: &dyn Fn(&Value) -> bool) -> bool {
    items.iter().any(f)
}

fn all(items: &[Value], f: &dyn Fn(&Value) -> bool) -> bool {
    items.iter().all(f)
}

/// `matchesToVia`: some step of the cycle matches (`pathNot`: not every step matches).
pub fn matches_to_via(rule: &Rule, dependency: &Value, groups: &[String]) -> bool {
    match (&rule.to.via, dependency.get("cycle")) {
        (Some(via), Some(Value::Array(cycle))) => via_matches(via, cycle, groups, any, all),
        _ => true,
    }
}

/// `matchesToViaOnly`: every step matches (`pathNot`: no step matches).
pub fn matches_to_via_only(rule: &Rule, dependency: &Value, groups: &[String]) -> bool {
    match (&rule.to.via_only, dependency.get("cycle")) {
        (Some(via), Some(Value::Array(cycle))) => via_matches(via, cycle, groups, all, any),
        _ => true,
    }
}

/// `matchesToIsMoreUnstable`, where a missing instability compares false either way.
pub fn matches_to_is_more_unstable(rule: &Rule, module: &Value, dependency: &Value) -> bool {
    let Some(more_unstable) = rule.to.more_unstable else {
        return true;
    };
    match (
        js::number(module, "instability"),
        js::number(dependency, "instability"),
    ) {
        (Some(from), Some(to)) => {
            if more_unstable {
                from < to
            } else {
                from >= to
            }
        }
        _ => false,
    }
}

/// `matchesMoreThanOneDependencyType`.
pub fn matches_more_than_one_dependency_type(rule: &Rule, dependency: &Value) -> bool {
    rule.to
        .more_than_one_dependency_type
        .is_none_or(|expected| {
            let count = js::strings(dependency, "dependencyTypes")
                .iter()
                .filter(|t| DUPLICATES_THAT_MATTER.contains(t))
                .count();
            expected == (count > 1)
        })
}

/// The virtual working directory `ancestor` resolves against; deep enough that a `../` chain in
/// a real repository never reaches the root, as dependency-cruiser's `process.cwd()` would not.
const VIRTUAL_CWD: &str = "/r/u/l/e/b/e/a/r/i/n/g/w/o/r/k/i/n/g/d/i/r";

/// Node's `path.posix.resolve(cwd, p)` followed by `dirname`, with a trailing `/`.
fn resolved_directory(path: &str) -> String {
    let joined = if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("{VIRTUAL_CWD}/{path}")
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in joined.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.pop();
    let dir = format!("/{}", parts.join("/"));
    format!("{dir}/")
}

/// `matchesAncestor`: the dependency sits in a folder above the module's.
pub fn matches_ancestor(rule: &Rule, module: &Value, dependency: &Value) -> bool {
    let Some(ancestor) = rule.to.ancestor else {
        return true;
    };
    if js::truthy(dependency.get("coreModule")) || js::truthy(dependency.get("couldNotResolve")) {
        return false;
    }
    let module_dir = resolved_directory(&js::text(module, "source"));
    let dependency_dir = resolved_directory(&js::text(dependency, "resolved"));
    let is_ancestor =
        module_dir.starts_with(&dependency_dir) && module_dir.len() > dependency_dir.len();
    is_ancestor == ancestor
}

/// What the cross-language keys read about one module.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    /// `language`, as the document spells it.
    pub language: Option<String>,
    /// `namespaces[]`, absent when the module carries none.
    pub namespaces: Option<Vec<String>>,
    /// `project`.
    pub project: Option<String>,
    /// The distinct `assembly` of every code-layer type declared in the module's file, sorted;
    /// empty when the code layer places no type there.
    pub assemblies: Vec<String>,
}

/// [`Facts`] for every module of a document, by `source`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModuleFacts {
    by_source: BTreeMap<String, Facts>,
    type_edges: crate::graph::types::TypeEdges,
}

impl ModuleFacts {
    /// Indexes the modules, joining the code layer's types to the files that declare them (a
    /// partial type's `files[]` included).
    pub fn new(modules: &[Module], code: Option<&CodeLayer>) -> Self {
        let mut assemblies: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for ty in code.map(|c| c.types.as_slice()).unwrap_or_default() {
            let Some(assembly) = ty.assembly.as_deref() else {
                continue;
            };
            for file in ty.location.file.iter().chain(&ty.files) {
                assemblies.entry(file).or_default().insert(assembly);
            }
        }
        let by_source = modules
            .iter()
            .map(|m| {
                let facts = Facts {
                    language: m.language.map(|l| l.as_str().to_owned()),
                    namespaces: m.namespaces.clone(),
                    project: m.project.clone(),
                    assemblies: assemblies
                        .get(m.source.as_str())
                        .map(|a| a.iter().map(|s| (*s).to_owned()).collect())
                        .unwrap_or_default(),
                };
                (m.source.clone(), facts)
            })
            .collect();
        Self {
            by_source,
            type_edges: crate::graph::types::TypeEdges::default(),
        }
    }

    /// Adds the dependencies between types behind each edge, which `graph.ignoreTypes` reads.
    #[must_use]
    pub fn with_type_edges(mut self, modules: &[Module], code: Option<&CodeLayer>) -> Self {
        if let Some(code) = code {
            self.type_edges = crate::graph::types::TypeEdges::new(modules, code);
        }
        self
    }

    /// The dependencies between types behind each edge; none unless they were asked for.
    pub fn type_edges(&self) -> &crate::graph::types::TypeEdges {
        &self.type_edges
    }

    /// Whether the module at `source` is in a package that a `graph.packages` identifier names.
    /// One the loader could not read matches nothing.
    pub fn is_in_packages(&self, source: &str, packages: &Patterns) -> bool {
        let namespaces = self
            .get(source)
            .and_then(|f| f.namespaces.as_deref())
            .unwrap_or_default();
        packages.as_slice().iter().any(|identifier| {
            rb_model::package_identifier::to_regex(identifier)
                .is_ok_and(|regex| namespaces.iter().any(|n| patterns::test(&regex, n)))
        })
    }

    /// Adds or replaces one module's facts.
    pub fn insert(&mut self, source: impl Into<String>, facts: Facts) {
        self.by_source.insert(source.into(), facts);
    }

    /// The facts of the module at `source`.
    pub fn get(&self, source: &str) -> Option<&Facts> {
        self.by_source.get(source)
    }
}

/// `key` against one optional string: the value must be present and match.
fn one_matches(p: Option<&Patterns>, value: Option<&str>) -> bool {
    pattern_ref(p).is_none_or(|p| value.is_some_and(|v| patterns::test(&p, v)))
}

/// `keyNot` against one optional string: the value must be present and not match.
fn one_matches_not(p: Option<&Patterns>, value: Option<&str>) -> bool {
    pattern_ref(p).is_none_or(|p| value.is_some_and(|v| !patterns::test(&p, v)))
}

/// `key` against a list: the list must be present and one entry match.
fn any_matches(p: Option<&Patterns>, values: Option<&[String]>) -> bool {
    pattern_ref(p).is_none_or(|p| values.is_some_and(|v| v.iter().any(|x| patterns::test(&p, x))))
}

/// `keyNot` against a list: the list must be present and no entry match.
fn none_matches(p: Option<&Patterns>, values: Option<&[String]>) -> bool {
    pattern_ref(p).is_none_or(|p| values.is_some_and(|v| !v.iter().any(|x| patterns::test(&p, x))))
}

/// `language`, `namespace(Not)`, `project(Not)` and `assembly(Not)` of one side against the
/// module's facts. A module with no facts, or without the property a key reads, matches neither
/// the key nor its `Not` form.
pub fn matches_cross_language(keys: &CrossLanguageKeys, facts: Option<&Facts>) -> bool {
    let language = facts.and_then(|f| f.language.as_deref());
    let namespaces = facts.and_then(|f| f.namespaces.as_deref());
    let project = facts.and_then(|f| f.project.as_deref());
    let assemblies = facts
        .map(|f| f.assemblies.as_slice())
        .filter(|a| !a.is_empty());
    keys.language.as_ref().is_none_or(|wanted| {
        language.is_some_and(|l| wanted.as_slice().iter().any(|w| w.as_str() == l))
    }) && any_matches(keys.namespace.as_ref(), namespaces)
        && none_matches(keys.namespace_not.as_ref(), namespaces)
        && one_matches(keys.project.as_ref(), project)
        && one_matches_not(keys.project_not.as_ref(), project)
        && any_matches(keys.assembly.as_ref(), assemblies)
        && none_matches(keys.assembly_not.as_ref(), assemblies)
}

/// `to.dependencyKind` and `to.dependencyKindNot` against the edge's `dependencyKind`; an edge
/// without one matches neither.
pub fn matches_dependency_kind(to: &ToRestriction, kind: Option<&str>) -> bool {
    to.dependency_kind.as_ref().is_none_or(|wanted| {
        kind.is_some_and(|k| wanted.as_slice().iter().any(|w| w.as_str() == k))
    }) && to.dependency_kind_not.as_ref().is_none_or(|unwanted| {
        kind.is_some_and(|k| !unwanted.as_slice().iter().any(|w| w.as_str() == k))
    })
}

/// The languages a side can select: those of `present` its `language` key allows.
fn side_languages(
    keys: &CrossLanguageKeys,
    present: &BTreeSet<rb_model::Language>,
) -> BTreeSet<rb_model::Language> {
    present
        .iter()
        .copied()
        .filter(|l| {
            keys.language
                .as_ref()
                .is_none_or(|w| w.as_slice().contains(l))
        })
        .collect()
}

/// The first key of `keys` whose property a language of `languages` does not record.
fn unrecorded_key(
    keys: &[&'static str],
    languages: &BTreeSet<rb_model::Language>,
) -> Option<(&'static str, rb_model::Language, &'static str)> {
    keys.iter().find_map(|key| {
        let property = rb_config::capability::ModuleProperty::of_key(key)?;
        languages.iter().find_map(|language| {
            match rb_config::capability::records(*language, property) {
                rb_config::capability::Recorded::No(why) => Some((*key, *language, why)),
                rb_config::capability::Recorded::Yes(_) => None,
            }
        })
    })
}

/// Refuses a dependency rule that narrows `from` or `to` by a module property a language that
/// side can select does not record, unless the side's `language` key leaves the language out
/// ([ADR-0014](../../../docs/adr/0014-no-invented-cross-language-edges.md); the `records` table
/// of [`rb_config::capability`]). `from` can select the modules of every language present in
/// the document; `to` the targets of the edges from those modules; `to.dependencyKind` reads the
/// edges, which the extractor of `from`'s language writes. Modules without a language (core and
/// external modules no extractor analysed) take no part.
///
/// # Errors
/// [`crate::elements::ElementError::Unrecorded`] naming the rule, the side, the key and the
/// language.
pub fn refuse_unrecorded(
    rules: &rb_config::model::DependencyRules,
    modules: &[Module],
) -> Result<(), crate::elements::ElementError> {
    let present: BTreeSet<rb_model::Language> = modules.iter().filter_map(|m| m.language).collect();
    let language_of: BTreeMap<&str, rb_model::Language> = modules
        .iter()
        .filter_map(|m| m.language.map(|l| (m.source.as_str(), l)))
        .collect();
    let lists: [(&str, &[Rule]); 3] = [
        ("forbidden", &rules.forbidden),
        ("allowed", &rules.allowed),
        ("required", &rules.required),
    ];
    for (list, rules) in lists {
        for (index, rule) in rules.iter().enumerate() {
            let from_keys = rule.from.cross.written();
            let to_keys = rule.to.additions();
            let by_packages = rule.graph.as_ref().is_some_and(|g| g.packages.is_some());
            if from_keys.is_empty() && to_keys.is_empty() && !by_packages {
                continue;
            }
            let name = if list == "allowed" {
                format!("allowed[{index}]")
            } else {
                rule.name().to_owned()
            };
            let from = side_languages(&rule.from.cross, &present);
            // `graph.packages` reads both ends of an edge, and drops every edge from a module
            // that has no package.
            if by_packages && let Some((_, language, why)) = unrecorded_key(&["namespace"], &from) {
                return Err(crate::elements::ElementError::Unanswerable {
                    rule: name,
                    key: "graph.packages".to_owned(),
                    language: language.as_str().to_owned(),
                    why: why.to_owned(),
                });
            }
            let reached: BTreeSet<rb_model::Language> = modules
                .iter()
                .filter(|m| m.language.is_some_and(|l| from.contains(&l)))
                .flat_map(|m| &m.dependencies)
                .filter_map(|d| language_of.get(d.resolved.as_str()).copied())
                .collect();
            let to = side_languages(&rule.to.cross, &reached);
            let (edge_keys, target_keys): (Vec<&'static str>, Vec<&'static str>) = to_keys
                .into_iter()
                .partition(|k| k.starts_with("dependencyKind"));
            let found = [
                ("from", &from_keys, &from),
                ("to", &target_keys, &to),
                ("to", &edge_keys, &from),
            ]
            .into_iter()
            .find_map(|(side, keys, languages)| {
                unrecorded_key(keys, languages).map(|hit| (side, hit))
            });
            if let Some((side, (key, language, why))) = found {
                return Err(crate::elements::ElementError::Unrecorded {
                    rule: name,
                    side: side.to_owned(),
                    key: key.to_owned(),
                    language: language.as_str().to_owned(),
                    why: why.to_owned(),
                });
            }
        }
    }
    Ok(())
}

/// The cross-language keys of `from` against the module.
pub fn matches_from_cross_language(rule: &Rule, module: &Value, facts: &ModuleFacts) -> bool {
    matches_cross_language(&rule.from.cross, facts.get(&js::text(module, "source")))
}

/// The cross-language keys of `to` against the dependency's target module and the edge.
pub fn matches_to_cross_language(rule: &Rule, dependency: &Value, facts: &ModuleFacts) -> bool {
    matches_dependency_kind(&rule.to, js::str_of(dependency, "dependencyKind"))
        && matches_cross_language(&rule.to.cross, facts.get(&js::text(dependency, "resolved")))
}

/// dependency-cruiser's `extractGroups(rule.from, source)`.
pub fn from_groups(rule: &Rule, source: &str) -> Vec<String> {
    pattern_ref(rule.from.path.as_ref()).map_or_else(Vec::new, |p| patterns::groups(&p, source))
}

/// `extractGroups(rule.module, source)`.
pub fn module_groups(rule: &Rule, source: &str) -> Vec<String> {
    pattern_ref(rule.module.as_ref().and_then(|m| m.path.as_ref()))
        .map_or_else(Vec::new, |p| patterns::groups(&p, source))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rule(value: Value) -> Rule {
        serde_json::from_value(value).unwrap_or_default()
    }

    #[test]
    fn ancestor_follows_the_upstream_spec() {
        let r = rule(json!({ "from": {}, "to": { "ancestor": true } }));
        let check = |from: &str, to: &str, extra: Value| {
            let mut dependency = json!({ "resolved": to });
            if let (Value::Object(d), Value::Object(e)) = (&mut dependency, extra) {
                d.extend(e);
            }
            matches_ancestor(&r, &json!({ "source": from }), &dependency)
        };
        assert!(check(
            "src/aap/noot/pinda.mjs",
            "src/aap/chimpansee.mjs",
            json!({})
        ));
        assert!(check("src/brs/thing.mjs", "../../outside.mjs", json!({})));
        assert!(check("intheroot.mjs", "../abovetheroot.mjs", json!({})));
        assert!(check("src/index.mjs", "intheroot.mjs", json!({})));
        assert!(!check("src/index.mjs", "fs", json!({ "coreModule": true })));
        assert!(!check(
            "src/index.mjs",
            "fs",
            json!({ "couldNotResolve": true })
        ));
        assert!(!check(
            "src/aap/chimpansee.ts",
            "src/aap/oerangutan.ts",
            json!({})
        ));
        assert!(!check(
            "src/aap/chimpansee.ts",
            "src/aap/noot/pinda.ts",
            json!({})
        ));
        assert!(!check("aap.ts", "src/aap/chimpansee.ts", json!({})));
        let not = rule(json!({ "from": {}, "to": { "ancestor": false } }));
        assert!(matches_ancestor(
            &not,
            &json!({ "source": "a.ts" }),
            &json!({ "resolved": "b/c.ts" })
        ));
        assert!(matches_ancestor(&rule(json!({})), &json!({}), &json!({})));
        assert_eq!(resolved_directory("/x/y.ts"), "/x/");
    }

    #[test]
    fn property_equality_needs_the_same_boolean() {
        assert!(property_equals(None, &json!({}), "circular"));
        assert!(property_equals(
            Some(true),
            &json!({ "circular": true }),
            "circular"
        ));
        assert!(
            !property_equals(Some(false), &json!({}), "circular"),
            "undefined !== false"
        );
        assert!(!property_equals(
            Some(true),
            &json!({ "circular": "true" }),
            "circular"
        ));
    }

    #[test]
    fn property_patterns_need_a_value() {
        let p = Patterns::One("^MIT$".into());
        assert!(property_matches(None, &json!({}), "license"));
        assert!(property_matches(
            Some(&p),
            &json!({ "license": "MIT" }),
            "license"
        ));
        assert!(!property_matches(Some(&p), &json!({}), "license"));
        assert!(!property_matches(
            Some(&p),
            &json!({ "license": "GPL" }),
            "license"
        ));
        assert!(property_matches_not(
            Some(&p),
            &json!({ "license": "GPL" }),
            "license"
        ));
        assert!(!property_matches_not(Some(&p), &json!({}), "license"));
        assert!(!property_matches_not(
            Some(&p),
            &json!({ "license": "MIT" }),
            "license"
        ));
        assert!(property_matches_not(None, &json!({}), "license"));
        assert_eq!(pattern(Some(&Patterns::Many(vec![]))), None);
    }

    #[test]
    fn a_single_pattern_is_borrowed_and_a_list_joined() {
        let one = Patterns::One("^src/".into());
        assert!(matches!(
            pattern_ref(Some(&one)),
            Some(Cow::Borrowed("^src/"))
        ));
        let many = Patterns::Many(vec!["^a".into(), "^b".into()]);
        assert_eq!(pattern_ref(Some(&many)).as_deref(), Some("^a|^b"));
        assert_eq!(pattern(Some(&many)).as_deref(), Some("^a|^b"));
        assert_eq!(pattern_ref(Some(&Patterns::One(String::new()))), None);
        assert_eq!(pattern_ref(Some(&Patterns::Many(vec![]))), None);
        assert_eq!(pattern_ref(None), None);
    }

    #[test]
    fn dependency_types_are_read_from_the_dependency() {
        let r = rule(
            json!({ "from": {}, "to": { "dependencyTypes": ["npm"], "dependencyTypesNot": ["core"] } }),
        );
        let npm = json!({ "dependencyTypes": ["local", "npm"] });
        let core = json!({ "dependencyTypes": ["core", 3] });
        assert!(matches_to_dependency_types(&r, &npm));
        assert!(!matches_to_dependency_types(&r, &core));
        assert!(matches_to_dependency_types_not(&r, &npm));
        assert!(!matches_to_dependency_types_not(&r, &core));
        assert!(!matches_to_dependency_types(&r, &json!({})));
        assert_eq!(types_of(&core).collect::<Vec<_>>(), ["core"]);
    }

    proptest::proptest! {
        /// `with_groups` is `replaceGroupPlaceholders`, borrowing exactly when nothing changes.
        #[test]
        fn with_groups_is_replace_group_placeholders(
            pattern in "[a-z$0-9^/.]{0,12}",
            groups in proptest::collection::vec("[a-z./]{0,4}", 0..4)
        ) {
            let ours = with_groups(&pattern, &groups);
            proptest::prop_assert_eq!(ours.as_ref(), replace_group_placeholders(&pattern, &groups));
            proptest::prop_assert_eq!(
                matches!(ours, Cow::Borrowed(_)),
                groups.is_empty() || !pattern.contains('$')
            );
        }
    }

    #[test]
    fn paths_with_captures() {
        let r = rule(
            json!({ "from": { "path": "^src/([^/]+)/", "pathNot": "^src/x/" },
                             "to": { "path": "^src/$1/", "pathNot": "^src/$1/private" } }),
        );
        let groups = from_groups(&r, "src/a/b.ts");
        assert_eq!(groups, ["src/a/", "a"]);
        assert!(matches_from_path(&r, &json!({ "source": "src/a/b.ts" })));
        assert!(!matches_from_path(&r, &json!({ "source": "lib/a/b.ts" })));
        assert!(!matches_from_path_not(
            &r,
            &json!({ "source": "src/x/b.ts" })
        ));
        assert!(matches_from_path_not(
            &r,
            &json!({ "source": "src/a/b.ts" })
        ));
        assert!(matches_to_path(
            &r,
            &json!({ "resolved": "src/a/c.ts" }),
            &groups
        ));
        assert!(!matches_to_path(
            &r,
            &json!({ "resolved": "src/b/c.ts" }),
            &groups
        ));
        assert!(!matches_to_path_not(
            &r,
            &json!({ "resolved": "src/a/private.ts" }),
            &groups
        ));
        assert!(matches_to_path_not(
            &r,
            &json!({ "resolved": "src/a/c.ts" }),
            &groups
        ));
        assert!(match_to_module_path(
            &r,
            &json!({ "source": "src/a/c.ts" }),
            &groups
        ));
        assert!(match_to_module_path_not(
            &r,
            &json!({ "source": "src/a/c.ts" }),
            &groups
        ));
        assert!(!match_to_module_path_not(
            &r,
            &json!({ "source": "src/a/private.ts" }),
            &groups
        ));
        assert!(
            !matches_from_path(&r, &json!({})),
            "a missing source tests as \"undefined\""
        );
    }

    #[test]
    fn module_paths() {
        let r = rule(json!({ "module": { "path": "^m", "pathNot": "^mx" } }));
        assert!(matches_module_path(&r, &json!({ "source": "m.ts" })));
        assert!(!matches_module_path(&r, &json!({ "source": "a.ts" })));
        assert!(!matches_module_path_not(&r, &json!({ "source": "mx.ts" })));
        assert!(matches_module_path_not(&r, &json!({ "source": "m.ts" })));
        assert_eq!(
            module_groups(&rule(json!({ "module": { "path": "^(m)" } })), "m"),
            ["m", "m"]
        );
        assert!(module_groups(&r, "m").is_empty());
        let none = rule(json!({}));
        assert!(matches_module_path(&none, &json!({})));
        assert!(matches_module_path_not(&none, &json!({})));
    }

    #[test]
    fn dependency_types() {
        let r = rule(
            json!({ "to": { "dependencyTypes": ["npm", "core"], "dependencyTypesNot": ["type-only"] } }),
        );
        assert!(matches_to_dependency_types(
            &r,
            &json!({ "dependencyTypes": ["npm"] })
        ));
        assert!(!matches_to_dependency_types(
            &r,
            &json!({ "dependencyTypes": ["local"] })
        ));
        assert!(!matches_to_dependency_types(
            &r,
            &json!({ "dependencyTypes": [] })
        ));
        assert!(matches_to_dependency_types_not(
            &r,
            &json!({ "dependencyTypes": ["npm"] })
        ));
        assert!(!matches_to_dependency_types_not(
            &r,
            &json!({ "dependencyTypes": ["local", "type-only"] })
        ));
        let none = rule(json!({}));
        assert!(matches_to_dependency_types(&none, &json!({})));
        assert!(matches_to_dependency_types_not(&none, &json!({})));
    }

    #[test]
    fn more_than_one_dependency_type_counts_only_the_ones_that_matter() {
        let yes = rule(json!({ "to": { "moreThanOneDependencyType": true } }));
        let no = rule(json!({ "to": { "moreThanOneDependencyType": false } }));
        let twice = json!({ "dependencyTypes": ["npm", "npm-dev"] });
        let aliased = json!({ "dependencyTypes": ["local", "aliased", "type-only"] });
        assert!(matches_more_than_one_dependency_type(&yes, &twice));
        assert!(!matches_more_than_one_dependency_type(&yes, &aliased));
        assert!(matches_more_than_one_dependency_type(&no, &aliased));
        assert!(!matches_more_than_one_dependency_type(&no, &twice));
        assert!(matches_more_than_one_dependency_type(
            &rule(json!({})),
            &twice
        ));
    }

    #[test]
    fn instability() {
        let more = rule(json!({ "to": { "moreUnstable": true } }));
        let less = rule(json!({ "to": { "moreUnstable": false } }));
        let m = json!({ "instability": 0.2 });
        let d = json!({ "instability": 0.8 });
        assert!(matches_to_is_more_unstable(&more, &m, &d));
        assert!(!matches_to_is_more_unstable(&more, &d, &m));
        assert!(
            !matches_to_is_more_unstable(&more, &m, &m),
            "equally unstable is not more unstable"
        );
        assert!(matches_to_is_more_unstable(&less, &d, &m));
        assert!(matches_to_is_more_unstable(&less, &m, &m));
        assert!(!matches_to_is_more_unstable(&less, &m, &d));
        assert!(!matches_to_is_more_unstable(&more, &json!({}), &d));
        assert!(matches_to_is_more_unstable(
            &rule(json!({})),
            &json!({}),
            &json!({})
        ));
    }

    fn dotnet_facts() -> Facts {
        Facts {
            language: Some("dotnet".into()),
            namespaces: Some(vec!["App.Web".into(), "App.Web.Controllers".into()]),
            project: Some("src/Web/Web.csproj".into()),
            assemblies: vec!["App.Web".into()],
        }
    }

    fn keys(value: Value) -> CrossLanguageKeys {
        serde_json::from_value(value).unwrap_or_default()
    }

    #[test]
    fn each_cross_language_key_is_a_table() {
        let web = dotnet_facts();
        let bare = Facts::default();
        let empty_namespaces = Facts {
            namespaces: Some(Vec::new()),
            ..Facts::default()
        };
        // (keys, facts, expected): each key and its Not form, matching, not matching, and
        // against a module that does not carry the property.
        let cases = [
            (json!({}), Some(&bare), true),
            (json!({}), None, true),
            (json!({ "language": "dotnet" }), Some(&web), true),
            (
                json!({ "language": ["python", "dotnet"] }),
                Some(&web),
                true,
            ),
            (json!({ "language": "python" }), Some(&web), false),
            (json!({ "language": "dotnet" }), Some(&bare), false),
            (json!({ "language": "dotnet" }), None, false),
            (json!({ "namespace": "^App\\.Web$" }), Some(&web), true),
            (json!({ "namespace": "Controllers$" }), Some(&web), true),
            (json!({ "namespace": "^App\\.Domain" }), Some(&web), false),
            (json!({ "namespace": "." }), Some(&bare), false),
            (json!({ "namespace": "." }), Some(&empty_namespaces), false),
            (json!({ "namespaceNot": "^App\\.Domain" }), Some(&web), true),
            (json!({ "namespaceNot": "Controllers$" }), Some(&web), false),
            (json!({ "namespaceNot": "." }), Some(&bare), false),
            (
                json!({ "namespaceNot": "." }),
                Some(&empty_namespaces),
                true,
            ),
            (json!({ "project": "Web\\.csproj$" }), Some(&web), true),
            (json!({ "project": "Domain" }), Some(&web), false),
            (json!({ "project": "." }), Some(&bare), false),
            (json!({ "projectNot": "Domain" }), Some(&web), true),
            (json!({ "projectNot": "^src/Web/" }), Some(&web), false),
            (json!({ "projectNot": "." }), Some(&bare), false),
            (json!({ "assembly": "^App\\.Web$" }), Some(&web), true),
            (json!({ "assembly": "^Web$" }), Some(&web), false),
            (json!({ "assembly": "." }), Some(&bare), false),
            (json!({ "assemblyNot": "^App\\.Domain$" }), Some(&web), true),
            (json!({ "assemblyNot": "Web" }), Some(&web), false),
            (json!({ "assemblyNot": "." }), Some(&bare), false),
            (
                json!({ "language": "dotnet", "namespace": "Web", "project": "Web", "assembly": "Web" }),
                Some(&web),
                true,
            ),
            (
                json!({ "language": "dotnet", "namespace": "Web", "project": "Web", "assembly": "Domain" }),
                Some(&web),
                false,
            ),
        ];
        for (value, facts, expected) in cases {
            assert_eq!(
                matches_cross_language(&keys(value.clone()), facts),
                expected,
                "{value} against {facts:?}"
            );
        }
    }

    #[test]
    fn dependency_kind_is_a_table() {
        let to =
            |value: Value| -> ToRestriction { serde_json::from_value(value).unwrap_or_default() };
        let cases = [
            (json!({}), None, true),
            (
                json!({ "dependencyKind": "inherits" }),
                Some("inherits"),
                true,
            ),
            (
                json!({ "dependencyKind": ["inherits", "implements"] }),
                Some("implements"),
                true,
            ),
            (json!({ "dependencyKind": "inherits" }), Some("body"), false),
            (json!({ "dependencyKind": "inherits" }), None, false),
            (json!({ "dependencyKindNot": "body" }), Some("field"), true),
            (
                json!({ "dependencyKindNot": ["body", "field"] }),
                Some("field"),
                false,
            ),
            (json!({ "dependencyKindNot": "body" }), None, false),
            (
                json!({ "dependencyKind": "import", "dependencyKindNot": "call" }),
                Some("import"),
                true,
            ),
        ];
        for (value, kind, expected) in cases {
            assert_eq!(
                matches_dependency_kind(&to(value.clone()), kind),
                expected,
                "{value} against {kind:?}"
            );
        }
    }

    #[test]
    fn module_facts_join_the_code_layer() -> Result<(), serde_json::Error> {
        let modules: Vec<Module> = serde_json::from_value(json!([
            { "source": "src/Web/Home.cs", "language": "dotnet", "project": "src/Web/Web.csproj", "namespaces": ["App.Web"], "dependencies": [], "valid": true },
            { "source": "src/Web/Part.cs", "language": "dotnet", "dependencies": [], "valid": true },
            { "source": "web/a.ts", "language": "typescript", "dependencies": [], "valid": true },
            { "source": "System.Runtime", "dependencies": [], "valid": true }
        ]))?;
        let code: CodeLayer = serde_json::from_value(json!({ "types": [
            { "fullName": "App.Web.Home", "name": "Home", "kind": "class", "language": "dotnet", "file": "src/Web/Home.cs", "assembly": "App.Web", "files": ["src/Web/Part.cs"] },
            { "fullName": "App.Web.Other", "name": "Other", "kind": "class", "language": "dotnet", "file": "src/Web/Home.cs", "assembly": "App.Web.Views" },
            { "fullName": "System.Object", "name": "Object", "kind": "unavailable", "language": "dotnet", "referenced": true }
        ] }))?;
        let facts = ModuleFacts::new(&modules, Some(&code));
        assert_eq!(
            facts.get("src/Web/Home.cs"),
            Some(&Facts {
                language: Some("dotnet".into()),
                namespaces: Some(vec!["App.Web".into()]),
                project: Some("src/Web/Web.csproj".into()),
                assemblies: vec!["App.Web".into(), "App.Web.Views".into()],
            })
        );
        assert_eq!(
            facts.get("src/Web/Part.cs").map(|f| f.assemblies.clone()),
            Some(vec!["App.Web".to_owned()]),
            "a partial type's other file declares it too"
        );
        assert_eq!(
            facts.get("web/a.ts").and_then(|f| f.language.as_deref()),
            Some("typescript")
        );
        assert_eq!(facts.get("System.Runtime"), Some(&Facts::default()));
        assert_eq!(facts.get("nowhere"), None);
        let without_code = ModuleFacts::new(&modules, None);
        assert!(
            without_code
                .get("src/Web/Home.cs")
                .is_some_and(|f| f.assemblies.is_empty())
        );
        let mut added = ModuleFacts::default();
        added.insert("x", dotnet_facts());
        assert_eq!(added.get("x"), Some(&dotnet_facts()));
        Ok(())
    }

    #[test]
    fn each_side_reads_its_own_module() {
        let r = rule(json!({
            "from": { "language": "dotnet", "namespace": "^App\\.Web" },
            "to": { "assembly": "^App\\.Infrastructure$", "dependencyKind": ["inherits", "implements"] }
        }));
        let mut facts = ModuleFacts::default();
        facts.insert("Web/Home.cs", dotnet_facts());
        facts.insert(
            "Infra/Repo.cs",
            Facts {
                assemblies: vec!["App.Infrastructure".into()],
                ..Facts::default()
            },
        );
        let from = json!({ "source": "Web/Home.cs" });
        let edge = |to: &str, kind: &str| json!({ "resolved": to, "dependencyKind": kind });
        assert!(matches_from_cross_language(&r, &from, &facts));
        assert!(!matches_from_cross_language(
            &r,
            &json!({ "source": "Infra/Repo.cs" }),
            &facts
        ));
        assert!(matches_to_cross_language(
            &r,
            &edge("Infra/Repo.cs", "inherits"),
            &facts
        ));
        assert!(!matches_to_cross_language(
            &r,
            &edge("Infra/Repo.cs", "body"),
            &facts
        ));
        assert!(!matches_to_cross_language(
            &r,
            &edge("Web/Home.cs", "inherits"),
            &facts
        ));
    }

    #[test]
    fn via_and_via_only() {
        let cycle = json!({ "cycle": [
            { "name": "a.ts", "dependencyTypes": ["import"] },
            { "name": "b.ts", "dependencyTypes": ["import", "type-only"] }
        ] });
        let via = |v: Value| rule(json!({ "to": { "via": v } }));
        let only = |v: Value| rule(json!({ "to": { "viaOnly": v } }));
        assert!(matches_to_via(&via(json!("^b")), &cycle, &[]));
        assert!(!matches_to_via(&via(json!("^c")), &cycle, &[]));
        assert!(matches_to_via(
            &via(json!({ "pathNot": "^a" })),
            &cycle,
            &[]
        ));
        assert!(!matches_to_via(
            &via(json!({ "pathNot": "ts$" })),
            &cycle,
            &[]
        ));
        assert!(matches_to_via(
            &via(json!({ "dependencyTypes": ["type-only"] })),
            &cycle,
            &[]
        ));
        assert!(!matches_to_via(
            &via(json!({ "dependencyTypes": ["require"] })),
            &cycle,
            &[]
        ));
        assert!(matches_to_via(
            &via(json!({ "dependencyTypesNot": ["type-only"] })),
            &cycle,
            &[]
        ));
        assert!(!matches_to_via(
            &via(json!({ "dependencyTypesNot": ["import"] })),
            &cycle,
            &[]
        ));
        assert!(
            matches_to_via(&via(json!("^c")), &json!({}), &[]),
            "no cycle, no restriction"
        );
        assert!(matches_to_via_only(&only(json!("ts$")), &cycle, &[]));
        assert!(!matches_to_via_only(&only(json!("^a")), &cycle, &[]));
        assert!(matches_to_via_only(
            &only(json!({ "pathNot": "^c" })),
            &cycle,
            &[]
        ));
        assert!(!matches_to_via_only(
            &only(json!({ "pathNot": "^a" })),
            &cycle,
            &[]
        ));
        assert!(matches_to_via_only(
            &only(json!({ "dependencyTypes": ["import"] })),
            &cycle,
            &[]
        ));
        assert!(!matches_to_via_only(
            &only(json!({ "dependencyTypes": ["type-only"] })),
            &cycle,
            &[]
        ));
        assert!(matches_to_via_only(
            &only(json!({ "dependencyTypesNot": ["require"] })),
            &cycle,
            &[]
        ));
        assert!(!matches_to_via_only(
            &only(json!({ "dependencyTypesNot": ["type-only"] })),
            &cycle,
            &[]
        ));
        assert!(matches_to_via_only(&only(json!("^a")), &json!({}), &[]));
        // pathNot replaces the result of path, as upstream does.
        assert!(matches_to_via(
            &via(json!({ "path": "^c", "pathNot": "^a" })),
            &cycle,
            &[]
        ));
        let captured = rule(json!({ "to": { "via": "^$1" } }));
        assert!(matches_to_via(&captured, &cycle, &["x".into(), "b".into()]));
    }

    /// A .NET file, a Python module importing a core module, a TypeScript module importing
    /// another, and a core module with no language.
    fn mixed() -> Vec<Module> {
        let module = |source: &str, language: Option<rb_model::Language>, to: &[&str]| {
            let mut m = Module::new(source);
            m.language = language;
            m.dependencies = to
                .iter()
                .map(|t| rb_model::Dependency::new("x", *t, rb_model::ModuleSystem::Es6))
                .collect();
            m
        };
        vec![
            module("src/A.cs", Some(rb_model::Language::Dotnet), &[]),
            module("app/core.py", Some(rb_model::Language::Python), &["os"]),
            module("os", Some(rb_model::Language::Python), &[]),
            module(
                "src/a.ts",
                Some(rb_model::Language::Typescript),
                &["src/b.ts", "fs"],
            ),
            module("src/b.ts", Some(rb_model::Language::Typescript), &[]),
            module("fs", None, &[]),
        ]
    }

    fn refusal(rules: Value, modules: &[Module]) -> Option<(String, String, String, String)> {
        let map = match rules {
            Value::Object(map) => map,
            _ => serde_json::Map::new(),
        };
        let rules = rb_config::load::from_canonical(map, rb_config::CompatMode::Native)
            .unwrap_or_default()
            .rules
            .dependencies;
        match refuse_unrecorded(&rules, modules) {
            Err(crate::elements::ElementError::Unrecorded {
                rule,
                side,
                key,
                language,
                why,
            }) => {
                assert!(!why.is_empty());
                Some((rule, side, key, language))
            }
            Err(other) => Some((
                other.to_string(),
                String::new(),
                String::new(),
                String::new(),
            )),
            Ok(()) => None,
        }
    }

    fn named(
        rule: &str,
        side: &str,
        key: &str,
        language: &str,
    ) -> (String, String, String, String) {
        (rule.into(), side.into(), key.into(), language.into())
    }

    #[test]
    fn a_graph_by_packages_is_refused_over_a_language_without_namespaces() {
        let modules = mixed();
        let rule = |from: Value| {
            json!({ "forbidden": [{ "name": "r", "from": from, "to": {},
                "graph": { "packages": ["app.."] } }] })
        };
        let refused = refusal(rule(json!({})), &modules).map(|r| r.0);
        assert!(
            refused.as_deref().is_some_and(|m| m.contains("`r`")
                && m.contains("graph.packages")
                && m.contains("typescript")),
            "{refused:?}"
        );
        assert_eq!(
            refusal(rule(json!({ "language": ["dotnet", "python"] })), &modules),
            None
        );
    }

    #[test]
    fn a_key_a_language_does_not_record_is_refused_unless_the_side_leaves_it_out() {
        let modules = mixed();
        let forbid = |from: Value, to: Value| json!({ "forbidden": [{ "name": "r", "from": from, "to": to }] });
        assert_eq!(
            refusal(forbid(json!({ "namespace": "^App" }), json!({})), &modules),
            Some(named("r", "from", "namespace", "typescript"))
        );
        assert_eq!(
            refusal(
                forbid(
                    json!({ "language": ["dotnet", "python"], "namespace": "^App" }),
                    json!({})
                ),
                &modules
            ),
            None
        );
        assert_eq!(
            refusal(
                forbid(
                    json!({ "language": "python", "assemblyNot": "X" }),
                    json!({})
                ),
                &modules
            ),
            Some(named("r", "from", "assemblyNot", "python"))
        );
        assert_eq!(
            refusal(
                forbid(json!({ "language": "dotnet", "assembly": "X" }), json!({})),
                &modules
            ),
            None
        );
        assert_eq!(
            refusal(
                forbid(json!({ "language": "python" }), json!({ "project": "app" })),
                &modules
            ),
            None,
            "a Python module's targets are Python modules"
        );
        assert_eq!(
            refusal(
                forbid(
                    json!({ "language": "typescript" }),
                    json!({ "projectNot": "app" })
                ),
                &modules
            ),
            Some(named("r", "to", "projectNot", "typescript")),
            "a TypeScript module's targets are TypeScript modules, or core modules without a language"
        );
        assert_eq!(
            refusal(
                forbid(json!({}), json!({ "language": "dotnet", "namespace": "X" })),
                &modules
            ),
            None
        );
        assert_eq!(
            refusal(
                forbid(json!({}), json!({ "dependencyKind": "import" })),
                &modules
            ),
            None,
            "every extractor records the edge kind"
        );
        assert_eq!(
            refusal(
                forbid(json!({ "language": "typescript" }), json!({})),
                &modules
            ),
            None,
            "language is recorded everywhere"
        );
    }

    #[test]
    fn allowed_rules_later_rules_and_absent_languages_are_judged_too() {
        let modules = mixed();
        let forbid = |from: Value, to: Value| json!({ "forbidden": [{ "name": "r", "from": from, "to": to }] });
        let allowed = json!({ "allowed": [{ "from": { "project": "x" }, "to": {} }] });
        assert_eq!(
            refusal(allowed, &modules),
            Some(named("allowed[0]", "from", "project", "typescript"))
        );
        let second = json!({ "forbidden": [
            { "name": "fine", "from": { "language": "dotnet", "namespace": "x" }, "to": {} },
            { "name": "q", "from": {}, "to": { "namespaceNot": "x" } }
        ] });
        assert_eq!(
            refusal(second, &modules),
            Some(named("q", "to", "namespaceNot", "typescript"))
        );
        // Without TypeScript in the run, nothing is refused.
        let dotnet_and_python: Vec<Module> = modules
            .iter()
            .filter(|m| m.language != Some(rb_model::Language::Typescript))
            .cloned()
            .collect();
        assert_eq!(
            refusal(
                forbid(
                    json!({ "namespace": "^App" }),
                    json!({ "namespaceNot": "x" })
                ),
                &dotnet_and_python
            ),
            None
        );
        assert_eq!(
            refusal(forbid(json!({ "project": "^App" }), json!({})), &[]),
            None,
            "an empty document can select nothing"
        );
    }
}
