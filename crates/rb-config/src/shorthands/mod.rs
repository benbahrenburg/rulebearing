//! The `layers`, `onion` and `independence` shorthands, expanded into the rules they stand for.
//!
//! - Source: [design § Shorthands](../../../../docs/artifacts/design.md#shorthands)
//! - Plan: [Wave 1, Step 4](../../../../docs/plans/implemented/0001-wave-1-typescript-parity.md#step-4-config-convert-config-expand-config-lint-shorthands-1a)
//! - Requirement: [FR-RULE-07](../../../../docs/prd.md#fr-rule-07)
//!
//! `layers` lists path patterns from the highest layer to the lowest, as import-linter's layers
//! contract does. Each lower layer gets one rule forbidding it to depend on each higher layer,
//! named `<name>:<lower>-to-<higher>` with 1-based layer numbers. Named layers and `onion` are
//! `ArchUnit`'s, and [`layers`] and [`onion`] say what they become. `independence` takes a pattern
//! with exactly one capturing group and becomes one `$1` fence: a module in one group may not
//! depend on a module in another. `rulebearing config expand` prints the result.
//!
//! An entry's `priority` and lifecycle fields, `since`, `deprecated` and `replacedBy`
//! ([Wave 3, Step 12](../../../../docs/plans/implemented/0003-wave-3-operations-surface-inner-loop.md#23-steps-for-sub-wave-3c-presets-lifecycle-fields-snapshot-and-changelog)),
//! are copied onto every rule it expands to, as `comment` and `fix` are.

use serde_json::{Map, Value, json};

use crate::ConfigError;
use crate::model::{IndependenceShorthand, LayersShorthand, OnionShorthand, Priority};

pub mod layers;
pub mod onion;

/// Copies the priority and the lifecycle fields that are set onto an expanded rule.
fn lifecycle(
    rule: &mut Map<String, Value>,
    priority: Option<Priority>,
    fields: [&Option<String>; 3],
) {
    if let Some(priority) = priority {
        rule.insert("priority".into(), json!(priority));
    }
    for (key, value) in ["since", "deprecated", "replacedBy"]
        .into_iter()
        .zip(fields)
    {
        if let Some(value) = value {
            rule.insert(key.into(), json!(value));
        }
    }
}

/// The names of the rules one `layers` entry expands to; none when it cannot be expanded.
pub fn layer_rule_names(entry: &LayersShorthand) -> Vec<String> {
    let rules = layers::expand(entry).unwrap_or_default();
    rules
        .forbidden
        .iter()
        .chain(&rules.elements)
        .filter_map(|r| r.get("name").and_then(Value::as_str).map(str::to_owned))
        .collect()
}

/// The names of the rules one `onion` entry expands to; none when it cannot be expanded.
pub fn onion_rule_names(entry: &OnionShorthand) -> Vec<String> {
    onion::layers(entry).map_or_else(|_| Vec::new(), |l| layer_rule_names(&l))
}

/// The span of the first capturing group of a JavaScript pattern, and how many there are.
fn capture_groups(pattern: &str) -> (Option<(usize, usize)>, usize) {
    let bytes = pattern.as_bytes();
    let mut first_start = None;
    let mut first = None;
    let mut count = 0;
    let mut open: Vec<usize> = Vec::new();
    let mut in_class = false;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'[' if !in_class => in_class = true,
            b']' if in_class => in_class = false,
            b'(' if !in_class => {
                let capturing = bytes.get(i + 1) != Some(&b'?')
                    || (bytes.get(i + 2) == Some(&b'<')
                        && !matches!(bytes.get(i + 3), Some(b'=' | b'!')));
                if capturing {
                    count += 1;
                    first_start.get_or_insert(i);
                }
                open.push(i);
            }
            b')' if !in_class => {
                let closed = open.pop();
                if closed == first_start && first.is_none() {
                    first = first_start.map(|start| (start, i + 1));
                }
            }
            _ => {}
        }
        i += 1;
    }
    (first, count)
}

/// Expands one `independence` entry.
///
/// # Errors
/// [`ConfigError::Invalid`] when the pattern does not have exactly one capturing group.
pub fn expand_independence(entry: &IndependenceShorthand) -> Result<Value, ConfigError> {
    let (first, count) = capture_groups(&entry.pattern);
    let Some((start, end)) = first.filter(|_| count == 1) else {
        return Err(ConfigError::Invalid(format!(
            "independence `{}`: the pattern must have exactly one capturing group naming the module, found {count}",
            entry.name
        )));
    };
    let fence = format!("{}$1{}", &entry.pattern[..start], &entry.pattern[end..]);
    let mut rule = Map::new();
    rule.insert("name".into(), json!(entry.name));
    if let Some(comment) = &entry.comment {
        rule.insert("comment".into(), json!(comment));
    }
    if let Some(fix) = &entry.fix {
        rule.insert("fix".into(), json!(fix));
    }
    rule.insert(
        "severity".into(),
        json!(entry.severity.map_or("error", |s| s.as_str())),
    );
    rule.insert("from".into(), json!({ "path": entry.pattern }));
    rule.insert(
        "to".into(),
        json!({ "path": entry.pattern, "pathNot": fence }),
    );
    lifecycle(
        &mut rule,
        entry.priority,
        [&entry.since, &entry.deprecated, &entry.replaced_by],
    );
    if entry.allow_empty {
        rule.insert("allowEmpty".into(), json!(true));
    }
    if let Some(graph) = &entry.graph {
        rule.insert("graph".into(), json!(graph));
    }
    Ok(Value::Object(rule))
}

/// Parsed shorthands and the rules they expand to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Expanded {
    /// The `layers` entries.
    pub layers: Vec<LayersShorthand>,
    /// The `onion` entries.
    pub onion: Vec<OnionShorthand>,
    /// The `independence` entries.
    pub independence: Vec<IndependenceShorthand>,
}

/// Takes the shorthand `key` out of a canonical configuration.
fn take<T: serde::de::DeserializeOwned>(
    canonical: &mut Map<String, Value>,
    key: &str,
) -> Result<Vec<T>, ConfigError> {
    canonical
        .remove(key)
        .map(serde_json::from_value)
        .transpose()
        .map_err(|e| ConfigError::Invalid(format!("`rules.{key}`: {e}")))
        .map(Option::unwrap_or_default)
}

/// Appends rules to the list `key` of a canonical configuration.
fn append(canonical: &mut Map<String, Value>, key: &str, rules: Vec<Value>) {
    if rules.is_empty() {
        return;
    }
    match canonical.get_mut(key) {
        Some(Value::Array(list)) => list.extend(rules),
        _ => {
            canonical.insert(key.into(), Value::Array(rules));
        }
    }
}

/// Removes `layers`, `onion` and `independence` from a canonical configuration and appends
/// their expansion to `forbidden` and `elements`.
///
/// # Errors
/// [`ConfigError::Invalid`] for a malformed entry.
pub fn expand(canonical: &mut Map<String, Value>) -> Result<Expanded, ConfigError> {
    let found = Expanded {
        layers: take(canonical, "layers")?,
        onion: take(canonical, "onion")?,
        independence: take(canonical, "independence")?,
    };
    let mut added = layers::Rules::default();
    let from_onions = found
        .onion
        .iter()
        .map(onion::layers)
        .collect::<Result<Vec<_>, _>>()?;
    for entry in found.layers.iter().chain(&from_onions) {
        let rules = layers::expand(entry)?;
        added.forbidden.extend(rules.forbidden);
        added.elements.extend(rules.elements);
    }
    for entry in &found.independence {
        added.forbidden.push(expand_independence(entry)?);
    }
    append(canonical, "forbidden", added.forbidden);
    append(canonical, "elements", added.elements);
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::LayerEntry;

    fn expand_layers(entry: &LayersShorthand) -> Vec<Value> {
        layers::expand(entry).unwrap_or_default().forbidden
    }

    fn layers(names: &[&str]) -> LayersShorthand {
        LayersShorthand {
            name: "clean".into(),
            comment: Some("adr:0001".into()),
            fix: Some("invert it".into()),
            severity: None,
            layers: names
                .iter()
                .map(|s| LayerEntry::Path((*s).to_owned()))
                .collect(),
            allow_empty: true,
            graph: None,
            ..LayersShorthand::default()
        }
    }

    #[test]
    fn lifecycle_fields_are_copied_onto_every_expanded_rule() -> Result<(), ConfigError> {
        let layered = LayersShorthand {
            since: Some("1.0.0".into()),
            deprecated: Some("2.0.0".into()),
            replaced_by: Some("new-layers".into()),
            ..layers(&["^a/", "^b/", "^c/"])
        };
        let rules = expand_layers(&layered);
        assert_eq!(rules.len(), 3);
        for rule in &rules {
            assert_eq!(rule["since"], "1.0.0");
            assert_eq!(rule["deprecated"], "2.0.0");
            assert_eq!(rule["replacedBy"], "new-layers");
        }
        assert_eq!(
            layer_rule_names(&layered),
            ["clean:2-to-1", "clean:3-to-1", "clean:3-to-2"]
        );
        let plain = expand_layers(&layers(&["^a/", "^b/"]));
        assert!(plain[0].get("since").is_none() && plain[0].get("replacedBy").is_none());
        let entry = IndependenceShorthand {
            name: "apart".into(),
            pattern: "^src/([^/]+)/".into(),
            deprecated: Some("2.0.0".into()),
            ..IndependenceShorthand::default()
        };
        let rule = expand_independence(&entry)?;
        assert_eq!(rule["deprecated"], "2.0.0");
        assert!(rule.get("since").is_none());
        Ok(())
    }

    #[test]
    fn layers_give_one_rule_per_lower_to_higher_pair() {
        let rules = expand_layers(&layers(&["^src/Web/", "^src/Application/", "^src/Domain/"]));
        let pairs: Vec<(String, String, String)> = rules
            .iter()
            .map(|r| {
                (
                    r["name"].as_str().unwrap_or_default().to_owned(),
                    r["from"]["path"].as_str().unwrap_or_default().to_owned(),
                    r["to"]["path"].as_str().unwrap_or_default().to_owned(),
                )
            })
            .collect();
        assert_eq!(
            pairs,
            [
                (
                    "clean:2-to-1".into(),
                    "^src/Application/".into(),
                    "^src/Web/".into()
                ),
                (
                    "clean:3-to-1".into(),
                    "^src/Domain/".into(),
                    "^src/Web/".into()
                ),
                (
                    "clean:3-to-2".into(),
                    "^src/Domain/".into(),
                    "^src/Application/".into()
                ),
            ]
        );
        assert_eq!(rules[0]["severity"], "error");
        assert_eq!(rules[0]["fix"], "invert it");
        assert_eq!(rules[0]["allowEmpty"], true);
        assert!(rules[0].get("graph").is_none());
        assert!(expand_layers(&layers(&["^a/"])).is_empty());
    }

    #[test]
    fn shorthands_copy_graph_to_every_rule() -> Result<(), ConfigError> {
        let graph = crate::model::GraphFilter {
            modules_not: Some(rb_model::options::Patterns::One("^ns/".into())),
            ..crate::model::GraphFilter::default()
        };
        let layered = LayersShorthand {
            graph: Some(graph.clone()),
            ..layers(&["^a/", "^b/", "^c/"])
        };
        let rules = expand_layers(&layered);
        assert_eq!(rules.len(), 3);
        for rule in &rules {
            assert_eq!(rule["graph"], json!({ "modulesNot": "^ns/" }));
        }
        let entry = IndependenceShorthand {
            name: "i".into(),
            pattern: "^f/([^/]+)/".into(),
            graph: Some(graph),
            ..IndependenceShorthand::default()
        };
        assert_eq!(
            expand_independence(&entry)?["graph"],
            json!({ "modulesNot": "^ns/" })
        );
        Ok(())
    }

    #[test]
    fn independence_is_one_dollar_one_fence() -> Result<(), ConfigError> {
        let entry = IndependenceShorthand {
            name: "features".into(),
            comment: None,
            fix: None,
            severity: None,
            pattern: "^apps/web/src/features/([^/]+)/".into(),
            allow_empty: false,
            graph: None,
            ..IndependenceShorthand::default()
        };
        let rule = expand_independence(&entry)?;
        assert_eq!(rule["from"]["path"], "^apps/web/src/features/([^/]+)/");
        assert_eq!(rule["to"]["pathNot"], "^apps/web/src/features/$1/");
        assert!(rule.get("comment").is_none());
        assert!(rule.get("graph").is_none());
        Ok(())
    }

    #[test]
    fn independence_needs_exactly_one_group() {
        for pattern in ["^a/", "^(a)/(b)/", "^(?:a)/"] {
            let entry = IndependenceShorthand {
                name: "x".into(),
                pattern: pattern.into(),
                ..IndependenceShorthand::default()
            };
            assert!(expand_independence(&entry).is_err(), "{pattern}");
        }
        assert_eq!(capture_groups(r"^\(x\)/([a(]+)/"), (Some((7, 14)), 1));
        assert_eq!(capture_groups("((a))").1, 2);
        assert_eq!(capture_groups("(?<n>a)"), (Some((0, 7)), 1));
    }

    #[test]
    fn expand_moves_shorthands_into_forbidden() -> Result<(), ConfigError> {
        let mut canonical = match json!({
            "forbidden": [{ "name": "existing" }],
            "layers": [{ "name": "l", "layers": ["^a/", "^b/"] }],
            "independence": [{ "name": "i", "pattern": "^f/([^/]+)/" }]
        }) {
            Value::Object(m) => m,
            _ => Map::new(),
        };
        let expanded = expand(&mut canonical)?;
        assert_eq!(expanded.layers.len(), 1);
        assert_eq!(expanded.independence.len(), 1);
        assert_eq!(canonical["forbidden"].as_array().map(Vec::len), Some(3));
        assert!(!canonical.contains_key("layers"));
        let mut empty = Map::new();
        empty.insert(
            "layers".into(),
            json!([{ "name": "l", "layers": ["^a/", "^b/"] }]),
        );
        expand(&mut empty)?;
        assert_eq!(empty["forbidden"].as_array().map(Vec::len), Some(1));
        let mut bad = Map::new();
        bad.insert("layers".into(), json!([{ "nope": 1 }]));
        assert!(expand(&mut bad).is_err());
        Ok(())
    }
}
