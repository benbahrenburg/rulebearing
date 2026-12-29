//! `rules.slices`: how the slices are made and what is required of them.
//!
//! - Source: [design § Slice rules](../../../docs/artifacts/design.md#slice-rules)
//! - Coverage: [`ArchUnitNET` § Slices](../../../docs/artifacts/archunitnet-0.13.4-coverage.md#slices-sliceruledefinition),
//!   [`ArchUnit` 1.5.1 coverage tab](../../../docs/artifacts/archunit-1.5.1-coverage.md)
//! - Decisions: [ADR-0034](../../../docs/adr/0034-slices-group-types-or-modules-and-segments.md),
//!   [ADR-0087](../../../docs/adr/0087-layers-by-name-and-a-graph-narrowed-by-type.md)
//! - Plan: [0006, Step 6](../../../docs/plans/pending/0006-java-archunit.md#step-6-layered-onion-modules-plantuml-considering-the-coding-rules-preset-6c)
//! - Requirements: [FR-RULE-04](../../../docs/prd.md#fr-rule-04), [FR-RULE-12](../../../docs/prd.md#fr-rule-12)
//!
//! ```yaml
//! rules:
//!   slices:
//!     - name: features-are-apart
//!       matching: "MyApp.Features.(*)"
//!       should: notDependOnEachOther
//!     - name: modules-keep-to-what-they-declare
//!       definedBy: { annotation: com.shop.AppModule, name: name }
//!       should:
//!         - respectAllowedDependencies: { fromAnnotation: allowedDependencies }
//!         - onlyDependThrough: { annotation: com.shop.AppModule, packages: exposedPackages }
//!         - beFreeOfCycles
//! ```

use std::collections::BTreeMap;

use chrono::NaiveDate;
use rb_model::Severity;
use rb_model::options::Patterns;
use serde_json::{Map, Value};

use crate::ConfigError;
use crate::elements::{
    Lifecycle, Meta, Objects, Selector, check_keys, invalid, opt_text, parse_selector, rule_map,
    text_list,
};
use crate::model::{GraphFilter, IgnoredEdges, Priority};

/// The keys of a slice rule beside its metadata.
pub(crate) const KEYS: &[&str] = &[
    "matching",
    "definedBy",
    "naming",
    "should",
    "considering",
    "ignoreDependency",
    "ignore",
    "where",
    "segments",
    "graph",
];

/// What puts a type or a module in a slice.
#[derive(Debug, Clone, PartialEq)]
pub enum SliceBy {
    /// `matching`: its namespace, dotted name or path.
    Matching(String),
    /// `definedBy.annotation`: every type with the annotation is the root of a slice that holds
    /// its package and those below it, and the element `name` of the annotation is the slice's
    /// name.
    Annotation {
        /// The annotation type's full name.
        annotation: String,
        /// The element that names the slice.
        name: String,
    },
    /// `definedBy.rootClasses`: the same, with the roots selected.
    RootClasses(Selector),
}

/// Which slices each slice may depend on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AllowedSlices {
    /// The names, by slice; a slice that is not a key may depend on none.
    Listed(BTreeMap<String, Vec<String>>),
    /// Those the element of the defining annotation lists.
    FromAnnotation(String),
}

/// What a slice lets the others use.
#[derive(Debug, Clone, PartialEq)]
pub enum ExposedTypes {
    /// The types a selector selects.
    Types(Objects),
    /// Those in packages these package identifiers name.
    Packages(Patterns),
    /// Those in the packages that the element of the target slice's defining annotation lists,
    /// as package identifiers.
    FromAnnotation(String),
}

/// What a slice rule requires of its slices.
#[derive(Debug, Clone, PartialEq)]
pub enum SliceCondition {
    /// No slice depends on another.
    NotDependOnEachOther,
    /// The slice graph has no cycle.
    BeFreeOfCycles,
    /// A slice depends only on those it is allowed to.
    RespectAllowedDependencies(AllowedSlices),
    /// A dependency on another slice is on a type it exposes.
    OnlyDependThrough(ExposedTypes),
}

impl SliceCondition {
    /// The key, as written.
    pub fn key(&self) -> &'static str {
        match self {
            Self::NotDependOnEachOther => "notDependOnEachOther",
            Self::BeFreeOfCycles => "beFreeOfCycles",
            Self::RespectAllowedDependencies(_) => "respectAllowedDependencies",
            Self::OnlyDependThrough(_) => "onlyDependThrough",
        }
    }
}

/// Which dependencies on what is in no slice `respectAllowedDependencies` judges.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum SliceScope {
    /// None: only a dependency between two slices counts.
    #[default]
    Slices,
    /// Every one.
    All,
    /// Those on types in packages these package identifiers name.
    Packages(Patterns),
}

/// One slice rule.
#[derive(Debug, Clone, PartialEq)]
pub struct SliceRule {
    /// The name.
    pub name: String,
    /// The comment.
    pub comment: Option<String>,
    /// The fix text.
    pub fix: Option<String>,
    /// The severity.
    pub severity: Severity,
    /// How soon the rule's violations are read.
    pub priority: Option<Priority>,
    /// Who answers for the rule.
    pub owner: Option<String>,
    /// The last day the rule applies; the run fails the day after, as a dependency rule's does.
    pub expires: Option<NaiveDate>,
    /// The lifecycle fields, as a dependency rule's.
    pub lifecycle: Lifecycle,
    /// How the slices are made.
    pub by: SliceBy,
    /// The slice's name, with `$1` for the first part the pattern captured and `$@` for all of
    /// them joined by `:`; without it, the name is `$@`.
    pub naming: Option<String>,
    /// The conditions, every one of which must hold.
    pub should: Vec<SliceCondition>,
    /// What `respectAllowedDependencies` judges beside the dependencies between slices.
    pub considering: SliceScope,
    /// The dependencies between types (or modules, by path) that no condition sees.
    pub ignore_dependency: Vec<IgnoredEdges>,
    /// Slice names left out.
    pub ignore: Vec<String>,
    /// A pattern a slice name must match to take part.
    pub where_: Option<String>,
    /// Keep only the first this many segments of a slice name, so a package and everything
    /// below it form one slice: import-linter's `acyclic_siblings`, which `ArchUnitNET`'s
    /// patterns cannot say (a Rulebearing addition).
    pub segments: Option<usize>,
    /// The module imports taken out before the slices are joined (a Rulebearing addition,
    /// [ADR-0038](../../../docs/adr/0038-a-rule-narrows-the-graph-it-sees.md)); never
    /// `chainsThrough`, since a slice edge is one import.
    pub graph: Option<GraphFilter>,
    /// An empty slicing is not vacuous.
    pub allow_empty: bool,
}

impl SliceRule {
    /// The pattern, when the slices are made by one.
    pub fn matching(&self) -> Option<&str> {
        match &self.by {
            SliceBy::Matching(pattern) => Some(pattern),
            SliceBy::Annotation { .. } | SliceBy::RootClasses(_) => None,
        }
    }
}

/// A slice rule's `graph`, checked as a dependency rule's is, without `chainsThrough`.
fn slice_graph(value: &Value, name: &str, context: &str) -> Result<GraphFilter, ConfigError> {
    crate::normalize::check_graph(value, &format!("{context}.graph"))?;
    let mut graph: GraphFilter = serde_json::from_value(value.clone())
        .map_err(|e| invalid(context, format!("`graph`: {e}")))?;
    if graph.chains_through.is_some() {
        return Err(invalid(
            context,
            "`graph.chainsThrough` restricts the chains of a reachability rule; a slice edge is one import, so there is no chain to restrict",
        ));
    }
    if graph.reads_types() {
        return Err(invalid(
            context,
            "`graph.packages` and `graph.ignoreTypes` are a dependency rule's; a slice rule says the same with `considering` and `ignoreDependency`",
        ));
    }
    crate::normalize::normalise_graph(&mut graph);
    for (at, text) in crate::normalize::graph_patterns(&graph) {
        crate::pattern::matcher(text).map_err(|source| ConfigError::Pattern {
            rule: name.to_owned(),
            at: at.to_owned(),
            source,
        })?;
    }
    Ok(graph)
}

/// `ignoreDependency`: `{ from, to }` entries, patterns over type full names (module paths for a
/// language whose slices hold modules).
pub(crate) fn ignored_dependencies(
    map: &Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<Vec<IgnoredEdges>, ConfigError> {
    let Some(value) = map.get(key) else {
        return Ok(Vec::new());
    };
    crate::normalize::check_ignored(
        &Value::Object(map.clone()),
        key,
        context,
        "the type that depends, the one it depends on, or both",
    )?;
    let mut entries: Vec<IgnoredEdges> = serde_json::from_value(value.clone())
        .map_err(|e| invalid(context, format!("`{key}`: {e}")))?;
    for (at, entry) in entries.iter_mut().enumerate() {
        for (side, patterns) in [("from", &mut entry.from), ("to", &mut entry.to)] {
            if let Some(patterns) = patterns {
                let joined = patterns.joined();
                crate::pattern::matcher(&joined).map_err(|source| ConfigError::Pattern {
                    rule: context.to_owned(),
                    at: format!("{key}[{at}].{side}"),
                    source,
                })?;
                *patterns = Patterns::One(joined);
            }
        }
    }
    Ok(entries)
}

/// A list of package identifiers, each one `ArchUnit` would accept.
pub(crate) fn package_identifiers(value: &Value, context: &str) -> Result<Patterns, ConfigError> {
    let identifiers = text_list(value, context)?;
    if identifiers.is_empty() {
        return Err(invalid(context, "names no package"));
    }
    for identifier in &identifiers {
        rb_model::package_identifier::to_regex(identifier).map_err(|e| invalid(context, e))?;
    }
    Ok(Patterns::Many(identifiers))
}

/// The one string at `key` of `map`, required.
fn required_text(
    map: &Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<String, ConfigError> {
    opt_text(map, key, context)?.ok_or_else(|| invalid(context, format!("`{key}` is required")))
}

/// `definedBy`.
fn defined_by(value: &Value, context: &str) -> Result<SliceBy, ConfigError> {
    let Value::Object(map) = value else {
        return Err(invalid(
            context,
            "must be `{ annotation, name }` or `{ rootClasses: <selector> }`",
        ));
    };
    if let Some(roots) = map.get("rootClasses") {
        check_keys(map, &["rootClasses"], context)?;
        return parse_selector(roots, &format!("{context}.rootClasses")).map(SliceBy::RootClasses);
    }
    check_keys(map, &["annotation", "name", "rootClasses"], context)?;
    Ok(SliceBy::Annotation {
        annotation: required_text(map, "annotation", context)?,
        name: opt_text(map, "name", context)?.unwrap_or_else(|| "name".to_owned()),
    })
}

/// The annotation that defines the slices, which a condition reading an element of it needs.
fn defining_annotation<'a>(by: &'a SliceBy, context: &str) -> Result<&'a str, ConfigError> {
    match by {
        SliceBy::Annotation { annotation, .. } => Ok(annotation),
        SliceBy::Matching(_) | SliceBy::RootClasses(_) => Err(invalid(
            context,
            "reads an element of the annotation that defines the slices, so the rule needs `definedBy: { annotation: … }`",
        )),
    }
}

/// `respectAllowedDependencies`.
fn allowed_slices(
    value: &Value,
    by: &SliceBy,
    context: &str,
) -> Result<AllowedSlices, ConfigError> {
    let Value::Object(map) = value else {
        return Err(invalid(
            context,
            "must map each slice to those it may depend on, or be `{ fromAnnotation: <element> }`",
        ));
    };
    if map.contains_key("fromAnnotation") {
        check_keys(map, &["fromAnnotation"], context)?;
        defining_annotation(by, context)?;
        return required_text(map, "fromAnnotation", context).map(AllowedSlices::FromAnnotation);
    }
    map.iter()
        .map(|(slice, targets)| {
            Ok((
                slice.clone(),
                text_list(targets, &format!("{context}.{slice}"))?,
            ))
        })
        .collect::<Result<_, _>>()
        .map(AllowedSlices::Listed)
}

/// `onlyDependThrough`.
fn exposed_types(value: &Value, by: &SliceBy, context: &str) -> Result<ExposedTypes, ConfigError> {
    let map = value.as_object();
    if let Some(map) = map.filter(|m| m.contains_key("annotation")) {
        check_keys(map, &["annotation", "packages"], context)?;
        let written = required_text(map, "annotation", context)?;
        let defining = defining_annotation(by, context)?;
        if written != defining {
            return Err(invalid(
                context,
                format!(
                    "reads `{written}`, but the slices are defined by `{defining}`; name that one"
                ),
            ));
        }
        return required_text(map, "packages", context).map(ExposedTypes::FromAnnotation);
    }
    if let Some(map) = map.filter(|m| m.contains_key("packages")) {
        check_keys(map, &["packages"], context)?;
        return package_identifiers(&map["packages"], &format!("{context}.packages"))
            .map(ExposedTypes::Packages);
    }
    parse_selector(value, context)
        .map(|selector| ExposedTypes::Types(Objects::Selector(Box::new(selector))))
}

/// One item of `should`.
fn condition(value: &Value, by: &SliceBy, context: &str) -> Result<SliceCondition, ConfigError> {
    const EVERY: &str =
        "notDependOnEachOther, beFreeOfCycles, respectAllowedDependencies or onlyDependThrough";
    let unknown = |key: &str| {
        invalid(
            context,
            format!("`{key}` is not a slice condition; use {EVERY}"),
        )
    };
    match value {
        Value::String(key) => match key.as_str() {
            "notDependOnEachOther" => Ok(SliceCondition::NotDependOnEachOther),
            "beFreeOfCycles" => Ok(SliceCondition::BeFreeOfCycles),
            "respectAllowedDependencies" | "onlyDependThrough" => {
                Err(invalid(context, format!("`{key}` needs a value")))
            }
            other => Err(unknown(other)),
        },
        Value::Object(map) if map.len() == 1 => {
            let (key, value) = map.iter().next().ok_or_else(|| unknown(""))?;
            let here = format!("{context}.should.{key}");
            match key.as_str() {
                "respectAllowedDependencies" => {
                    allowed_slices(value, by, &here).map(SliceCondition::RespectAllowedDependencies)
                }
                "onlyDependThrough" => {
                    exposed_types(value, by, &here).map(SliceCondition::OnlyDependThrough)
                }
                other => Err(unknown(other)),
            }
        }
        _ => Err(invalid(
            context,
            format!("`should` must be {EVERY}, or a list of them"),
        )),
    }
}

/// `should`: one condition or a list of them.
fn conditions(
    value: &Value,
    by: &SliceBy,
    context: &str,
) -> Result<Vec<SliceCondition>, ConfigError> {
    let items = match value {
        Value::Array(items) => items.as_slice(),
        other => std::slice::from_ref(other),
    };
    if items.is_empty() {
        return Err(invalid(
            context,
            "`should` lists no condition; use notDependOnEachOther, beFreeOfCycles or both",
        ));
    }
    items
        .iter()
        .map(|item| condition(item, by, context))
        .collect()
}

/// `considering`, which only `respectAllowedDependencies` reads.
fn scope(
    map: &Map<String, Value>,
    should: &[SliceCondition],
    context: &str,
) -> Result<SliceScope, ConfigError> {
    let Some(value) = map.get("considering") else {
        return Ok(SliceScope::Slices);
    };
    if !should
        .iter()
        .any(|c| matches!(c, SliceCondition::RespectAllowedDependencies(_)))
    {
        return Err(invalid(
            context,
            "`considering` says which dependencies `respectAllowedDependencies` judges, which the rule does not require; remove it",
        ));
    }
    match value {
        Value::String(s) if s == "slices" => Ok(SliceScope::Slices),
        Value::String(s) if s == "all" => Ok(SliceScope::All),
        Value::Object(m) if m.len() == 1 && m.contains_key("packages") => {
            package_identifiers(&m["packages"], &format!("{context}.considering.packages"))
                .map(SliceScope::Packages)
        }
        _ => Err(invalid(
            context,
            "`considering` must be `slices`, `all` or `{ packages: [<package identifier>] }`",
        )),
    }
}

/// How the slices are made: exactly one of `matching` and `definedBy`.
fn by(map: &Map<String, Value>, context: &str) -> Result<SliceBy, ConfigError> {
    let matching = opt_text(map, "matching", context)?;
    match (matching, map.get("definedBy")) {
        (Some(pattern), None) => Ok(SliceBy::Matching(pattern)),
        (None, Some(value)) => {
            if let Some(key) = ["segments", "graph"].iter().find(|k| map.contains_key(**k)) {
                return Err(invalid(
                    context,
                    format!(
                        "`{key}` belongs to `matching`; a slice of `definedBy` is a package and those below it"
                    ),
                ));
            }
            defined_by(value, &format!("{context}.definedBy"))
        }
        (Some(_), Some(_)) => Err(invalid(
            context,
            "`matching` and `definedBy` both say what a slice is; keep one",
        )),
        (None, None) => Err(invalid(
            context,
            "`matching` is required, for example \"MyApp.(*)\", or `definedBy`",
        )),
    }
}

/// Parses `rules.slices`.
///
/// # Errors
/// [`ConfigError::Invalid`] naming the rule and the key.
pub fn parse_slices(value: &Value) -> Result<Vec<SliceRule>, ConfigError> {
    let Value::Array(items) = value else {
        return Err(ConfigError::Invalid("rules.slices must be a list".into()));
    };
    items
        .iter()
        .enumerate()
        .map(|(index, item)| parse_slice(item, index))
        .collect()
}

fn parse_slice(item: &Value, index: usize) -> Result<SliceRule, ConfigError> {
    let (map, name, context) = rule_map(item, "slices", index)?;
    check_keys(map, &crate::elements::family_keys("slices"), &context)?;
    let meta = Meta::parse(map, &context)?;
    let by = by(map, &context)?;
    let graph = map
        .get("graph")
        .map(|value| slice_graph(value, &name, &context))
        .transpose()?;
    let segments = match map.get("segments") {
        None => None,
        Some(value) => Some(
            value
                .as_u64()
                .filter(|n| *n > 0)
                .and_then(|n| usize::try_from(n).ok())
                .ok_or_else(|| invalid(&context, "`segments` must be a whole number from 1"))?,
        ),
    };
    let naming = opt_text(map, "naming", &context)?;
    if naming.is_some() && matches!(by, SliceBy::Annotation { .. }) {
        return Err(invalid(
            &context,
            "`naming` and `definedBy.name` both name the slices; keep `definedBy.name`",
        ));
    }
    let should = conditions(map.get("should").unwrap_or(&Value::Null), &by, &context)?;
    let considering = scope(map, &should, &context)?;
    let ignore = map
        .get("ignore")
        .map(|v| text_list(v, &format!("{context}.ignore")))
        .transpose()?
        .unwrap_or_default();
    Ok(SliceRule {
        comment: meta.comment,
        fix: meta.fix,
        severity: meta.severity,
        priority: meta.priority,
        owner: meta.owner,
        expires: meta.expires,
        lifecycle: meta.lifecycle,
        allow_empty: meta.allow_empty,
        where_: opt_text(map, "where", &context)?,
        ignore_dependency: ignored_dependencies(map, "ignoreDependency", &context)?,
        name,
        by,
        naming,
        should,
        considering,
        ignore,
        segments,
        graph,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn one(extra: &Value) -> Result<SliceRule, String> {
        let mut rule = json!({ "name": "m" });
        for (key, value) in extra.as_object().into_iter().flatten() {
            rule[key] = value.clone();
        }
        parse_slices(&json!([rule]))
            .map_err(|e| e.to_string())?
            .pop()
            .ok_or_else(|| "no rule".to_owned())
    }

    fn refused(extra: &Value) -> String {
        one(extra).err().unwrap_or_default()
    }

    #[test]
    fn a_module_rule_parses_in_full() -> Result<(), String> {
        let rule = one(&json!({
            "definedBy": { "annotation": "a.Module" },
            "priority": "high",
            "considering": { "packages": ["a.."] },
            "ignoreDependency": [{ "from": ["^a", "^b"], "to": "^c" }],
            "should": [
                "beFreeOfCycles",
                { "respectAllowedDependencies": { "fromAnnotation": "allowed" } },
                { "onlyDependThrough": { "annotation": "a.Module", "packages": "exposed" } },
            ],
        }))?;
        assert_eq!(
            rule.by,
            SliceBy::Annotation {
                annotation: "a.Module".into(),
                name: "name".into()
            }
        );
        assert_eq!(rule.matching(), None);
        assert_eq!(rule.priority, Some(Priority::High));
        assert_eq!(
            rule.considering,
            SliceScope::Packages(Patterns::Many(vec!["a..".into()]))
        );
        assert_eq!(
            rule.ignore_dependency[0].from,
            Some(Patterns::One("^a|^b".into()))
        );
        let keys: Vec<&str> = rule.should.iter().map(SliceCondition::key).collect();
        assert_eq!(
            keys,
            [
                "beFreeOfCycles",
                "respectAllowedDependencies",
                "onlyDependThrough"
            ]
        );
        assert_eq!(
            rule.should[1],
            SliceCondition::RespectAllowedDependencies(AllowedSlices::FromAnnotation(
                "allowed".into()
            ))
        );
        assert_eq!(
            rule.should[2],
            SliceCondition::OnlyDependThrough(ExposedTypes::FromAnnotation("exposed".into()))
        );
        Ok(())
    }

    #[test]
    fn a_pattern_a_map_and_a_selector_parse() -> Result<(), String> {
        let rule = one(&json!({
            "matching": "a.(*)..",
            "naming": "Module $1",
            "considering": "all",
            "should": [
                { "respectAllowedDependencies": { "x": ["y"], "y": [] } },
                { "onlyDependThrough": { "packages": "..api.." } },
                { "onlyDependThrough": { "kind": "interface" } },
                "notDependOnEachOther",
            ],
        }))?;
        assert_eq!(rule.matching(), Some("a.(*).."));
        assert_eq!(rule.naming.as_deref(), Some("Module $1"));
        assert_eq!(rule.considering, SliceScope::All);
        assert_eq!(
            rule.should[0],
            SliceCondition::RespectAllowedDependencies(AllowedSlices::Listed(BTreeMap::from([
                ("x".into(), vec!["y".into()]),
                ("y".into(), vec![]),
            ])))
        );
        assert_eq!(
            rule.should[1],
            SliceCondition::OnlyDependThrough(ExposedTypes::Packages(Patterns::Many(vec![
                "..api..".into()
            ])))
        );
        assert!(matches!(
            rule.should[2],
            SliceCondition::OnlyDependThrough(ExposedTypes::Types(_))
        ));
        assert_eq!(rule.should[3].key(), "notDependOnEachOther");
        let roots = one(&json!({
            "definedBy": { "rootClasses": { "kind": "type" } }, "naming": "$1", "should": "beFreeOfCycles",
        }))?;
        assert!(matches!(roots.by, SliceBy::RootClasses(_)));
        assert_eq!(roots.considering, SliceScope::Slices);
        let written = json!({
            "matching": "a.(*)", "considering": "slices",
            "should": { "respectAllowedDependencies": {} },
        });
        assert_eq!(one(&written)?.considering, SliceScope::Slices);
        Ok(())
    }

    #[test]
    fn what_a_slice_rule_cannot_mean_is_refused() {
        let cycles = "beFreeOfCycles";
        let by = json!({ "annotation": "a.M" });
        for (rule, says) in [
            (json!({ "should": cycles }), "`matching` is required"),
            (
                json!({ "matching": "a.(*)", "definedBy": by, "should": cycles }),
                "keep one",
            ),
            (
                json!({ "definedBy": "a.M", "should": cycles }),
                "definedBy: must be",
            ),
            (
                json!({ "definedBy": {}, "should": cycles }),
                "`annotation` is required",
            ),
            (
                json!({ "definedBy": { "annotation": "a.M", "other": 1 }, "should": cycles }),
                "`other` is not a key",
            ),
            (
                json!({ "definedBy": { "rootClasses": { "kind": "type" }, "name": "x" }, "should": cycles }),
                "`name` is not a key",
            ),
            (
                json!({ "definedBy": by, "segments": 1, "should": cycles }),
                "`segments` belongs to `matching`",
            ),
            (
                json!({ "definedBy": by, "graph": {}, "should": cycles }),
                "`graph` belongs to `matching`",
            ),
            (
                json!({ "definedBy": by, "naming": "$1", "should": cycles }),
                "keep `definedBy.name`",
            ),
            (
                json!({ "matching": "a.(*)", "considering": "all", "should": cycles }),
                "`considering` says which",
            ),
            (
                json!({ "matching": "a.(*)", "considering": "none", "should": { "respectAllowedDependencies": {} } }),
                "`considering` must be",
            ),
            (
                json!({ "matching": "a.(*)", "considering": { "packages": [] }, "should": { "respectAllowedDependencies": {} } }),
                "names no package",
            ),
            (
                json!({ "matching": "a.(*)", "should": { "onlyDependThrough": { "packages": "a...b" } } }),
                "a...b",
            ),
            (
                json!({ "matching": "a.(*)", "should": { "respectAllowedDependencies": [] } }),
                "must map each slice",
            ),
            (
                json!({ "matching": "a.(*)", "should": { "respectAllowedDependencies": { "fromAnnotation": "x" } } }),
                "needs `definedBy",
            ),
            (
                json!({ "definedBy": by, "should": { "onlyDependThrough": { "annotation": "a.Other", "packages": "x" } } }),
                "defined by `a.M`",
            ),
            (
                json!({ "matching": "a.(*)", "should": "onlyDependThrough" }),
                "`onlyDependThrough` needs a value",
            ),
            (
                json!({ "matching": "a.(*)", "should": "beCyclic" }),
                "`beCyclic` is not a slice condition",
            ),
            (
                json!({ "matching": "a.(*)", "should": { "beCyclic": true } }),
                "`beCyclic` is not a slice condition",
            ),
            (
                json!({ "matching": "a.(*)", "should": 7 }),
                "`should` must be",
            ),
            (
                json!({ "matching": "a.(*)", "should": cycles, "ignoreDependency": [{}] }),
                "neither `from` nor `to`",
            ),
            (
                json!({ "matching": "a.(*)", "should": cycles, "ignoreDependency": [{ "to": "(" }] }),
                "ignoreDependency[0].to",
            ),
        ] {
            let message = refused(&rule);
            assert!(message.contains(says), "{rule}\n  {message}\n  not: {says}");
        }
    }
}
