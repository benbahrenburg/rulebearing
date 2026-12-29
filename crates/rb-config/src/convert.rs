//! `config convert` and `config expand`.
//!
//! - Source: [design § The native format](../../../docs/artifacts/design.md#the-native-format)
//!   ("native to dependency-cruiser is lossy and says exactly what it dropped; dependency-cruiser
//!   to native is lossless"), [§ Shorthands](../../../docs/artifacts/design.md#shorthands)
//! - Decision: [ADR-0005](../../../docs/adr/0005-native-config-superset-and-compat.md)
//! - Plan: [Wave 1, Step 4](../../../docs/plans/implemented/0001-wave-1-typescript-parity.md#step-4-config-convert-config-expand-config-lint-shorthands-1a)
//! - Requirement: [FR-CFG-05](../../../docs/prd.md#fr-cfg-05)
//!
//! Both work on one file as written, not on the merged result of its `extends` chain, so a
//! converted file still extends what it extended. The chain is read only to see which sides of a
//! rule it supplies. dependency-cruiser to native moves the rule
//! lists under `rules.dependencies` and changes nothing else; native to dependency-cruiser
//! substitutes `defines`, expands the shorthands, and drops what dependency-cruiser has no place
//! for, listing every drop.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use serde_json::{Map, Value};

use crate::normalize::{CROSS_LANGUAGE_KEYS, EDGE_KEYS, GRAPH_KEY, NATIVE_RULE_KEYS};
use crate::{ConfigError, LoadOptions, defines, extends, load, native, shorthands};

/// Something native-to-dependency-cruiser conversion left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dropped {
    /// Where it was, as a key path.
    pub at: String,
    /// Why dependency-cruiser cannot hold it.
    pub reason: String,
}

/// dependency-cruiser to native: lossless.
pub fn to_native(dependency_cruiser: &Map<String, Value>) -> Map<String, Value> {
    native::from_canonical(dependency_cruiser)
}

/// Native to dependency-cruiser: lossy, with the list of what was dropped.
///
/// # Errors
/// [`ConfigError`] when the native file is malformed or a define cannot be evaluated.
pub fn to_dependency_cruiser(
    native_file: &Map<String, Value>,
    base_dir: &Path,
) -> Result<(Map<String, Value>, Vec<Dropped>), ConfigError> {
    let mut canonical = native::to_canonical(native_file)?;
    let inherited = Inherited::read(&canonical, base_dir)?;
    let mut dropped = Vec::new();
    if canonical.contains_key("defines") {
        defines::apply_defines(&mut canonical, base_dir)?;
        canonical.remove("defines");
        dropped.push(Dropped {
            at: "defines".into(),
            reason: "substituted into the patterns; dependency-cruiser has no defines".into(),
        });
    }
    let shorthand = |key: &str| canonical.contains_key(key);
    if shorthand("layers") || shorthand("onion") || shorthand("independence") {
        shorthands::expand(&mut canonical)?;
        dropped.push(Dropped {
            at: "rules.layers, rules.onion, rules.independence".into(),
            reason: "expanded into forbidden rules".into(),
        });
    }
    drop_native_families(&mut canonical, &mut dropped);
    drop_baseline_fields(&mut canonical, &mut dropped);
    if let Some(Value::Object(languages)) = canonical.remove("languages") {
        for language in languages.keys() {
            dropped.push(Dropped {
                at: format!("languages.{language}"),
                reason: "dependency-cruiser reads TypeScript and JavaScript only".into(),
            });
        }
    }
    if canonical.remove("telemetry").is_some() {
        dropped.push(Dropped {
            at: "telemetry".into(),
            reason: "Rulebearing's usage-counts opt-in; dependency-cruiser counts nothing".into(),
        });
    }
    if canonical.remove("$schema").is_some() {
        dropped.push(Dropped {
            at: "$schema".into(),
            reason: "points at the native schema".into(),
        });
    }
    if let Some(Value::String(one)) = canonical.get("extends").cloned()
        && one.starts_with("rulebearing:")
    {
        canonical.remove("extends");
        dropped.push(Dropped {
            at: format!("extends[{one}]"),
            reason: "a Rulebearing preset; expand it with `rulebearing config expand` first".into(),
        });
    }
    if let Some(Value::Array(entries)) = canonical.get_mut("extends") {
        entries.retain(|entry| {
            let native_preset = entry
                .as_str()
                .is_some_and(|e| e.starts_with("rulebearing:"));
            if native_preset {
                dropped.push(Dropped {
                    at: format!("extends[{}]", entry.as_str().unwrap_or_default()),
                    reason:
                        "a Rulebearing preset; expand it with `rulebearing config expand` first"
                            .into(),
                });
            }
            !native_preset
        });
        if entries.is_empty() {
            canonical.remove("extends");
        }
    }
    for list in ["forbidden", "allowed", "required"] {
        if let Some(Value::Array(rules)) = canonical.get_mut(list) {
            drop_cross_language_rules(rules, list, &mut dropped);
            drop_project_scope_rules(rules, list, &mut dropped);
            for rule in rules.iter_mut() {
                let Value::Object(rule) = rule else { continue };
                let name = rule
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("unnamed")
                    .to_owned();
                for key in NATIVE_RULE_KEYS {
                    if rule.remove(*key).is_some() {
                        dropped.push(Dropped {
                            at: format!("{list}[{name}].{key}"),
                            reason: "a Rulebearing rule field".into(),
                        });
                    }
                }
                write_required_sides(rule, list, &inherited, &mut dropped);
            }
        }
    }
    Ok((canonical, dropped))
}

/// The keys the files in `extends` give each named rule, by list and name; `None` when one of
/// them cannot be read here.
struct Inherited(Option<BTreeMap<(String, String), BTreeSet<String>>>);

impl Inherited {
    fn read(canonical: &Map<String, Value>, base_dir: &Path) -> Result<Self, ConfigError> {
        let mut keys: BTreeMap<_, BTreeSet<String>> = BTreeMap::new();
        for spec in extends::entries(canonical)? {
            let Ok((base, _)) = load::merged_after(&spec, base_dir, &LoadOptions::default(), &[])
            else {
                return Ok(Self(None));
            };
            for list in ["forbidden", "required"] {
                let rules = base.get(list).and_then(Value::as_array);
                for rule in rules.into_iter().flatten().filter_map(Value::as_object) {
                    if let Some(name) = rule.get("name").and_then(Value::as_str) {
                        keys.entry((list.to_owned(), name.to_owned()))
                            .or_default()
                            .extend(rule.keys().cloned());
                    }
                }
            }
        }
        Ok(Self(Some(keys)))
    }
}

/// Writes the sides the native format lets a rule leave out and dependency-cruiser's schema
/// requires. `{}` selects what an absent side does, so nothing is dropped and nothing is reported.
///
/// dependency-cruiser merges a named rule over the one it extends key by key, so a side the
/// extended rule has is left to it: `{}` there would replace it and match everything.
fn write_required_sides(
    rule: &mut Map<String, Value>,
    list: &str,
    inherited: &Inherited,
    dropped: &mut Vec<Dropped>,
) {
    let name = rule.get("name").and_then(Value::as_str).unwrap_or_default();
    // `allowed` entries and unnamed rules are never merged.
    let merges = list != "allowed" && !name.is_empty();
    let key = (list.to_owned(), name.to_owned());
    let from_base = inherited.0.as_ref().and_then(|keys| keys.get(&key));
    let has = |rule: &Map<String, Value>, side: &str| {
        rule.contains_key(side) || (merges && from_base.is_some_and(|keys| keys.contains(side)))
    };
    let sides: &[&str] = match list {
        "required" => &["to"],
        _ if has(rule, "module") => &["from"],
        _ => &["from", "to"],
    };
    for side in sides {
        if has(rule, side) {
            continue;
        }
        if merges && inherited.0.is_none() {
            dropped.push(Dropped {
                at: format!("{list}[{}].{side}", key.1),
                reason: "absent here, and `extends` cannot be read to see whether it has the rule; dependency-cruiser refuses the rule if neither file has it, so write `{}` for every module".into(),
            });
            continue;
        }
        rule.insert((*side).to_owned(), Value::Object(Map::new()));
    }
}

/// Leaves out the rule families and the list dependency-cruiser has no key for, by name, so that
/// every key left is one its schema accepts.
fn drop_native_families(canonical: &mut Map<String, Value>, dropped: &mut Vec<Dropped>) {
    if let Some(Value::Array(ratchets)) = canonical.remove("ratchets") {
        for ratchet in ratchets {
            let name = ratchet.get("name").and_then(Value::as_str).unwrap_or("?");
            dropped.push(Dropped {
                at: format!("rules.ratchets[{name}]"),
                reason: "dependency-cruiser has no ratchets; count them with `rulebearing count`"
                    .into(),
            });
        }
    }
    for family in ["elements", "slices", "diagrams"] {
        if let Some(Value::Array(rules)) = canonical.remove(family) {
            for rule in rules {
                let name = rule.get("name").and_then(Value::as_str).unwrap_or("?");
                dropped.push(Dropped {
                    at: format!("rules.{family}[{name}]"),
                    reason: "dependency-cruiser has dependency rules only".into(),
                });
            }
        }
    }
    if canonical.remove("allowEmpty").is_some() {
        dropped.push(Dropped {
            at: "allowEmpty".into(),
            reason: "dependency-cruiser has no liveness check, so a rule that matches nothing passes there"
                .into(),
        });
    }
}

/// Leaves the baseline entries dependency-cruiser can match: one without both ends goes whole, and
/// the others lose the fields its schema refuses.
fn drop_baseline_fields(canonical: &mut Map<String, Value>, dropped: &mut Vec<Dropped>) {
    let Some(Value::Array(entries)) = canonical
        .get_mut("options")
        .and_then(|options| options.get_mut("knownViolations"))
    else {
        return;
    };
    let mut index = 0;
    entries.retain_mut(|entry| {
        let at = format!("options.knownViolations[{index}]");
        index += 1;
        let Value::Object(entry) = entry else {
            return true;
        };
        if !(entry.contains_key("from") && entry.contains_key("to")) {
            dropped.push(Dropped {
                at,
                reason: "dependency-cruiser matches an entry by `from` and `to`, not by `id`, so the whole entry is left out and its violation counts again".into(),
            });
            return false;
        }
        for key in ["id", "expires", "owner", "reason"] {
            if entry.remove(key).is_some() {
                dropped.push(Dropped {
                    at: format!("{at}.{key}"),
                    reason: "a Rulebearing baseline field".into(),
                });
            }
        }
        true
    });
}

/// Leaves out every project-scoped rule: dependency-cruiser's `scope` is `module` or `folder`,
/// and a project is neither ([ADR-0066](../../../docs/adr/0066-project-scope-and-the-project-layer.md)).
fn drop_project_scope_rules(rules: &mut Vec<Value>, list: &str, dropped: &mut Vec<Dropped>) {
    rules.retain(|rule| {
        if rule.get("scope").and_then(Value::as_str) != Some("project") {
            return true;
        }
        let name = rule.get("name").and_then(Value::as_str).unwrap_or("unnamed");
        dropped.push(Dropped {
            at: format!("{list}[{name}]"),
            reason: "`scope: project` is a Rulebearing addition; dependency-cruiser compares modules or folders, so the whole rule is left out".into(),
        });
        false
    });
}

/// Leaves out every rule a cross-language key narrows: without the key the rule would match
/// more, so the whole rule goes, never the key alone.
fn drop_cross_language_rules(rules: &mut Vec<Value>, list: &str, dropped: &mut Vec<Dropped>) {
    rules.retain(|rule| {
        let keys: Vec<String> = ["from", "to"]
            .iter()
            .flat_map(|side| {
                rule.get(*side).map_or_else(Vec::new, |value| {
                    CROSS_LANGUAGE_KEYS
                        .iter()
                        .chain(EDGE_KEYS)
                        .filter(|k| value.get(**k).is_some())
                        .map(|k| format!("{side}.{k}"))
                        .collect()
                })
            })
            .collect();
        let mut keys = keys;
        if rule.get(GRAPH_KEY).is_some() {
            keys.push(GRAPH_KEY.to_owned());
        }
        if keys.is_empty() {
            return true;
        }
        let name = rule.get("name").and_then(Value::as_str).unwrap_or("unnamed");
        dropped.push(Dropped {
            at: format!("{list}[{name}]"),
            reason: format!(
                "narrowed by {}, a Rulebearing addition; without it the rule would match more, so the whole rule is left out",
                keys.join(", ")
            ),
        });
        false
    });
}

/// `config expand`: the native file with `defines` substituted and the shorthands expanded, so
/// nothing is hidden.
///
/// # Errors
/// See [`to_dependency_cruiser`].
pub fn expand(
    native_file: &Map<String, Value>,
    base_dir: &Path,
) -> Result<Map<String, Value>, ConfigError> {
    let mut canonical = native::to_canonical(native_file)?;
    defines::apply_defines(&mut canonical, base_dir)?;
    canonical.remove("defines");
    shorthands::expand(&mut canonical)?;
    Ok(native::from_canonical(&canonical))
}

/// Writes a configuration as YAML (the native default) or JSON.
///
/// # Errors
/// [`ConfigError::Invalid`] when serialisation fails.
pub fn render(value: &Map<String, Value>, yaml: bool) -> Result<String, ConfigError> {
    if yaml {
        crate::yaml::to_string(value).map_err(|e| ConfigError::Invalid(e.to_string()))
    } else {
        serde_json::to_string_pretty(value)
            .map(|mut s| {
                s.push('\n');
                s
            })
            .map_err(|e| ConfigError::Invalid(e.to_string()))
    }
}

/// Renders the drop list for the terminal.
pub fn describe(dropped: &[Dropped]) -> String {
    if dropped.is_empty() {
        return "nothing dropped\n".to_owned();
    }
    let mut out = format!(
        "dropped {} item(s) dependency-cruiser cannot hold:\n",
        dropped.len()
    );
    for d in dropped {
        let _ = writeln!(out, "  {}: {}", d.at, d.reason);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn object(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            _ => Map::new(),
        }
    }

    #[test]
    fn dependency_cruiser_to_native_and_back_is_identity() -> Result<(), ConfigError> {
        let dc = object(json!({
            "extends": "dependency-cruiser/configs/recommended",
            "forbidden": [{ "name": "a", "severity": "error", "from": { "path": ["x", "y"] }, "to": { "circular": true } }],
            "allowed": [{ "from": {}, "to": { "path": "z" } }],
            "allowedSeverity": "info",
            "required": [{ "name": "r", "module": { "path": "m" }, "to": { "path": "t" } }],
            "options": { "tsConfig": { "fileName": "tsconfig.json" }, "doNotFollow": "node_modules" }
        }));
        let native_file = to_native(&dc);
        assert!(native_file.contains_key("rules"));
        let (back, dropped) = to_dependency_cruiser(&native_file, Path::new("."))?;
        assert!(dropped.is_empty(), "{dropped:?}");
        assert_eq!(back, dc);
        let one = object(json!({ "extends": "rulebearing:typescript" }));
        let (back, dropped) = to_dependency_cruiser(&to_native(&one), Path::new("."))?;
        assert!(!back.contains_key("extends"));
        assert_eq!(dropped.len(), 1);
        Ok(())
    }

    #[test]
    fn native_to_dependency_cruiser_says_what_it_dropped() -> Result<(), ConfigError> {
        let native_file = object(json!({
            "$schema": "s",
            "extends": ["rulebearing:recommended"],
            "telemetry": { "enabled": true },
            "languages": { "dotnet": { "solution": "a.sln" } },
            "rules": {
                "dependencies": { "forbidden": [{ "name": "a", "fix": "f", "examples": { "allowed": [] }, "owner": "o", "expires": "2030-01-01", "since": "1.0.0", "allowEmpty": true, "from": {}, "to": {} }] },
                "ratchets": [{ "name": "r", "from": {}, "to": {}, "budget": "b.json" }],
                "layers": [{ "name": "l", "layers": ["^a/", "^b/"] }]
            }
        }));
        let (dc, dropped) = to_dependency_cruiser(&native_file, Path::new("."))?;
        let at: Vec<&str> = dropped.iter().map(|d| d.at.as_str()).collect();
        for expected in [
            "rules.ratchets[r]",
            "languages.dotnet",
            "$schema",
            "extends[rulebearing:recommended]",
            "forbidden[a].fix",
            "forbidden[a].examples",
            "forbidden[a].owner",
            "forbidden[a].expires",
            "forbidden[a].since",
            "forbidden[a].allowEmpty",
            "rules.layers, rules.onion, rules.independence",
            "telemetry",
        ] {
            assert!(at.contains(&expected), "{expected} in {at:?}");
        }
        assert_eq!(dc["forbidden"].as_array().map(Vec::len), Some(2));
        assert!(!dc.contains_key("extends"));
        assert!(!dc.contains_key("telemetry"));
        assert!(describe(&dropped).contains("dropped 12"));
        assert_eq!(describe(&[]), "nothing dropped\n");
        Ok(())
    }

    /// Every top-level key left is one dependency-cruiser's schema has, so it can load the file.
    #[test]
    fn native_families_and_the_liveness_list_are_dropped_by_name() -> Result<(), ConfigError> {
        let native_file = object(json!({
            "allowEmpty": ["a"],
            "rules": {
                "dependencies": { "forbidden": [{ "name": "a", "from": {}, "to": {} }] },
                "elements": [
                    { "name": "e", "select": { "kind": "class" }, "should": { "bePublic": true } },
                    { "name": "e2", "select": { "kind": "class" }, "should": { "bePublic": true } }
                ],
                "slices": [{ "name": "s", "matching": "App.(*)", "should": "beFreeOfCycles" }],
                "diagrams": [{ "name": "d", "select": { "kind": "type" }, "adhereTo": "a.puml" }]
            }
        }));
        let (dc, dropped) = to_dependency_cruiser(&native_file, Path::new("."))?;
        assert_eq!(dc.keys().collect::<Vec<_>>(), ["forbidden"]);
        let at: Vec<&str> = dropped.iter().map(|d| d.at.as_str()).collect();
        assert_eq!(
            at,
            [
                "rules.elements[e]",
                "rules.elements[e2]",
                "rules.slices[s]",
                "rules.diagrams[d]",
                "allowEmpty"
            ]
        );
        Ok(())
    }

    #[test]
    fn a_baseline_entry_keeps_only_what_dependency_cruiser_matches() -> Result<(), ConfigError> {
        let native_file = object(json!({ "options": { "knownViolations": [
            { "id": "RB-00000001", "rule": { "name": "a" }, "from": "x.ts" },
            { "id": "RB-00000002", "rule": { "name": "a" }, "to": "y.ts" },
            { "id": "RB-00000003", "rule": { "name": "a" }, "from": "x.ts", "to": "y.ts",
              "type": "dependency", "expires": "2099-12-31", "owner": "o", "reason": "r" }
        ] } }));
        let (dc, dropped) = to_dependency_cruiser(&native_file, Path::new("."))?;
        assert_eq!(
            dc["options"]["knownViolations"],
            json!([{ "rule": { "name": "a" }, "from": "x.ts", "to": "y.ts", "type": "dependency" }])
        );
        let at: Vec<&str> = dropped.iter().map(|d| d.at.as_str()).collect();
        assert_eq!(
            at,
            [
                "options.knownViolations[0]",
                "options.knownViolations[1]",
                "options.knownViolations[2].id",
                "options.knownViolations[2].expires",
                "options.knownViolations[2].owner",
                "options.knownViolations[2].reason"
            ]
        );
        Ok(())
    }

    /// dependency-cruiser's schema requires `module` and `from` of a dependents rule, `module` and
    /// `to` of a `required` one, and `from` and `to` of every other.
    #[test]
    fn a_side_left_out_is_written_empty_where_dependency_cruiser_requires_it()
    -> Result<(), ConfigError> {
        let native_file = object(json!({ "rules": { "dependencies": {
            "forbidden": [
                { "name": "hub", "module": { "path": "^src/", "numberOfDependentsMoreThan": 40 } },
                { "name": "cycle", "to": { "circular": true } },
                { "name": "orphan", "from": { "orphan": true } },
                { "name": "kept", "module": { "numberOfDependentsLessThan": 2 }, "from": { "path": "^a" } }
            ],
            "allowed": [{ "from": { "path": "^a" } }],
            "required": [{ "name": "r", "module": { "path": "^m" } }]
        } } }));
        let (dc, dropped) = to_dependency_cruiser(&native_file, Path::new("."))?;
        assert!(dropped.is_empty(), "{dropped:?}");
        assert_eq!(
            Value::Object(dc),
            json!({
                "forbidden": [
                    { "name": "hub", "module": { "path": "^src/", "numberOfDependentsMoreThan": 40 }, "from": {} },
                    { "name": "cycle", "from": {}, "to": { "circular": true } },
                    { "name": "orphan", "from": { "orphan": true }, "to": {} },
                    { "name": "kept", "module": { "numberOfDependentsLessThan": 2 }, "from": { "path": "^a" } }
                ],
                "allowed": [{ "from": { "path": "^a" }, "to": {} }],
                "required": [{ "name": "r", "module": { "path": "^m" }, "to": {} }]
            })
        );
        Ok(())
    }

    /// A patch of an extended rule keeps that rule's sides: `{}` would replace them.
    #[test]
    fn a_side_the_extended_rule_has_is_left_to_it() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("rb-convert-sides-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        std::fs::write(
            dir.join("base.json"),
            json!({
                "forbidden": [
                    { "name": "edge", "from": { "path": "^a" }, "to": { "path": "^b" } },
                    { "name": "hub", "module": { "numberOfDependentsMoreThan": 4 }, "from": { "path": "^a" } },
                    { "name": "half", "from": { "path": "^a" } }
                ],
                "required": [{ "name": "must", "module": { "path": "^m" }, "to": { "path": "^t" } }]
            })
            .to_string(),
        )?;
        let file = |extends: Value| {
            object(json!({ "extends": extends, "rules": { "dependencies": {
                "forbidden": [
                    { "name": "edge", "severity": "warn" },
                    { "name": "hub", "severity": "warn" },
                    { "name": "half", "severity": "warn" },
                    { "name": "new", "to": { "circular": true } },
                    { "to": { "path": "^c" } }
                ],
                "allowed": [{ "to": { "path": "^d" } }],
                "required": [{ "name": "must", "severity": "warn" }]
            } } }))
        };
        let read = to_dependency_cruiser(&file(json!("./base.json")), &dir);
        let unread = to_dependency_cruiser(&file(json!(["./base.json", "./missing.json"])), &dir);
        std::fs::remove_dir_all(&dir)?;

        let (dc, dropped) = read?;
        assert!(dropped.is_empty(), "{dropped:?}");
        assert_eq!(
            dc["forbidden"],
            json!([
                { "name": "edge", "severity": "warn" },
                { "name": "hub", "severity": "warn" },
                { "name": "half", "severity": "warn", "to": {} },
                { "name": "new", "from": {}, "to": { "circular": true } },
                { "from": {}, "to": { "path": "^c" } }
            ])
        );
        assert_eq!(
            dc["allowed"],
            json!([{ "from": {}, "to": { "path": "^d" } }])
        );
        assert_eq!(
            dc["required"],
            json!([{ "name": "must", "severity": "warn" }])
        );

        // With a file missing, a named rule is left as written and each absent side is reported.
        let (dc, dropped) = unread?;
        assert_eq!(
            dc["forbidden"][3],
            json!({ "name": "new", "to": { "circular": true } })
        );
        assert_eq!(
            dc["forbidden"][4],
            json!({ "from": {}, "to": { "path": "^c" } })
        );
        assert_eq!(
            dc["allowed"],
            json!([{ "from": {}, "to": { "path": "^d" } }])
        );
        let at: Vec<&str> = dropped.iter().map(|d| d.at.as_str()).collect();
        assert_eq!(
            at,
            [
                "forbidden[edge].from",
                "forbidden[edge].to",
                "forbidden[hub].from",
                "forbidden[hub].to",
                "forbidden[half].from",
                "forbidden[half].to",
                "forbidden[new].from",
                "required[must].to"
            ]
        );
        Ok(())
    }

    /// The preset is dropped from `extends`, so a patch of its rule has no sides left. Written as
    /// `{}` they would match everything; left out, dependency-cruiser refuses the file by name.
    #[test]
    fn a_patch_of_a_dropped_preset_s_rule_does_not_widen_it() -> Result<(), ConfigError> {
        let native_file = object(json!({
            "extends": "rulebearing:recommended",
            "rules": { "dependencies": { "forbidden": [{ "name": "no-circular", "severity": "warn" }] } }
        }));
        let (dc, _) = to_dependency_cruiser(&native_file, Path::new("."))?;
        assert_eq!(
            dc["forbidden"],
            json!([{ "name": "no-circular", "severity": "warn" }])
        );
        Ok(())
    }

    #[test]
    fn a_rule_with_cross_language_keys_is_dropped_whole() -> Result<(), ConfigError> {
        let native_file = object(json!({ "rules": { "dependencies": {
            "forbidden": [
                { "name": "web-not-infra", "from": { "language": "dotnet", "namespace": "^Web" }, "to": { "dependencyKind": "inherits" } },
                { "name": "kept", "from": { "path": "^a" }, "to": { "path": "^b" } }
            ],
            "allowed": [{ "from": {}, "to": { "assemblyNot": "^Legacy" } }]
        } } }));
        let (dc, dropped) = to_dependency_cruiser(&native_file, Path::new("."))?;
        assert_eq!(
            dc["forbidden"],
            json!([{ "name": "kept", "from": { "path": "^a" }, "to": { "path": "^b" } }])
        );
        assert_eq!(dc["allowed"], json!([]));
        let described: Vec<(&str, &str)> = dropped
            .iter()
            .map(|d| (d.at.as_str(), d.reason.as_str()))
            .collect();
        assert_eq!(described.len(), 2);
        assert_eq!(described[0].0, "forbidden[web-not-infra]");
        assert!(
            described[0]
                .1
                .starts_with("narrowed by from.language, from.namespace, to.dependencyKind,"),
            "{}",
            described[0].1
        );
        assert_eq!(described[1].0, "allowed[unnamed]");
        assert!(described[1].1.contains("to.assemblyNot"));
        Ok(())
    }

    #[test]
    fn a_rule_with_graph_is_dropped_whole() -> Result<(), ConfigError> {
        let native_file = object(json!({ "rules": { "dependencies": { "forbidden": [
            { "name": "narrowed", "from": { "path": "^a" }, "to": { "path": "^b", "reachable": true }, "graph": { "chainsThrough": "^a" } },
            { "name": "both", "from": { "language": "python" }, "to": {}, "graph": { "modulesNot": "^n" } },
            { "name": "kept", "from": { "path": "^a" }, "to": { "path": "^b" } }
        ] } } }));
        let (dc, dropped) = to_dependency_cruiser(&native_file, Path::new("."))?;
        assert_eq!(
            dc["forbidden"],
            json!([{ "name": "kept", "from": { "path": "^a" }, "to": { "path": "^b" } }])
        );
        let described: Vec<(&str, &str)> = dropped
            .iter()
            .map(|d| (d.at.as_str(), d.reason.as_str()))
            .collect();
        assert_eq!(described.len(), 2);
        assert_eq!(described[0].0, "forbidden[narrowed]");
        assert!(
            described[0]
                .1
                .starts_with("narrowed by graph, a Rulebearing addition"),
            "{}",
            described[0].1
        );
        assert!(
            described[1]
                .1
                .starts_with("narrowed by from.language, graph,"),
            "{}",
            described[1].1
        );
        Ok(())
    }

    #[test]
    fn a_project_scope_rule_is_dropped_whole() -> Result<(), ConfigError> {
        let native_file = object(json!({ "rules": { "dependencies": { "forbidden": [
            { "name": "projects", "scope": "project", "from": { "path": "^Web" }, "to": { "path": "^Core" } },
            { "name": "folders", "scope": "folder", "from": { "path": "^a" }, "to": { "circular": true } }
        ] } } }));
        let (dc, dropped) = to_dependency_cruiser(&native_file, Path::new("."))?;
        assert_eq!(
            dc["forbidden"],
            json!([{ "name": "folders", "scope": "folder", "from": { "path": "^a" }, "to": { "circular": true } }])
        );
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].at, "forbidden[projects]");
        assert!(
            dropped[0]
                .reason
                .starts_with("`scope: project` is a Rulebearing addition")
        );
        Ok(())
    }

    #[test]
    fn expand_shows_the_shorthands_as_rules() -> Result<(), ConfigError> {
        let native_file = object(
            json!({ "rules": { "independence": [{ "name": "i", "pattern": "^f/([^/]+)/" }] } }),
        );
        let expanded = expand(&native_file, Path::new("."))?;
        assert_eq!(
            expanded["rules"]["dependencies"]["forbidden"][0]["to"]["pathNot"],
            "^f/$1/"
        );
        let yaml = render(&expanded, true)?;
        assert!(yaml.contains("pathNot"));
        let json_text = render(&expanded, false)?;
        assert!(json_text.ends_with("}\n"));
        Ok(())
    }
}
