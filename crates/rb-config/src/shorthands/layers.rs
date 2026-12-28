//! The `layers` shorthand: a list of paths from the highest layer to the lowest, or named layers
//! with what may access them and what they may access.
//!
//! - Source: [design § Shorthands](../../../../docs/artifacts/design.md#shorthands)
//! - Plan: [0006, Step 6](../../../../docs/plans/pending/0006-java-archunit.md#step-6-layered-onion-modules-plantuml-considering-the-coding-rules-preset-6c)
//! - Decision: [ADR-0087](../../../../docs/adr/0087-layers-by-name-and-a-graph-narrowed-by-type.md)
//! - Requirements: [FR-RULE-07](../../../../docs/prd.md#fr-rule-07),
//!   [FR-RULE-12](../../../../docs/prd.md#fr-rule-12)
//! - Specification: `ArchUnit` 1.5.1 `library/Architectures.java` (`LayeredArchitecture`)
//!
//! | Written on layer `L` | Expands to |
//! | --- | --- |
//! | `mayOnlyBeAccessedByLayers: [A]` | `<name>:L-accessed-by-O` for every other layer `O`; `<name>:L-accessed-by-others` for code in no layer, unless `considering: layers` |
//! | `mayNotBeAccessedByAnyLayer: true` | the same with no `A` |
//! | `mayOnlyAccessLayers: [A]` | `<name>:L-accesses-O` and `<name>:L-accesses-others`, the same way |
//! | `mayNotAccessAnyLayer: true` | the same with no `A` |
//! | nothing, on a layer that is not `optional` | when no rule above selects it, `<name>:L-is-not-empty`, which is vacuous while the layer is empty |
//! | `complete: true`, on the shorthand | `<name>:every-type-is-in-a-layer`, or `every-module-…` when the layers are paths |
//!
//! `language` is copied to every rule: `from.language` of a dependency rule, `select.language` of an
//! element rule. A repository with a language that has no packages needs it, because a rule over
//! packages has no answer there ([ADR-0014](../../../../docs/adr/0014-no-invented-cross-language-edges.md)).
//!
//! Code may be in two layers. What is also in `L` or in an allowed layer is allowed, so a rule
//! leaves those out (`namespaceNot`) unless the two patterns cannot match one text.

use std::collections::BTreeSet;

use rb_model::options::Patterns;
use rb_model::package_identifier;
use serde_json::{Map, Value, json};

use crate::ConfigError;
use crate::model::{Considering, GraphFilter, LayerEntry, LayersShorthand, NamedLayer};

/// The rules one entry stands for.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rules {
    /// Dependency rules.
    pub forbidden: Vec<Value>,
    /// Element rules.
    pub elements: Vec<Value>,
}

/// The name an expanded rule gives code in no layer.
const OTHERS: &str = "others";

/// What a layer is matched by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    /// The package or namespace.
    Namespace,
    /// The module's path.
    Path,
}

/// A named layer, checked.
struct Layer<'a> {
    written: &'a NamedLayer,
    by: By,
    patterns: Vec<String>,
}

fn invalid(entry: &LayersShorthand, message: impl std::fmt::Display) -> ConfigError {
    ConfigError::Invalid(format!("rules.layers[{}]: {message}", entry.name))
}

/// The regular expressions of package identifiers.
fn packages(entry: &LayersShorthand, written: &Patterns) -> Result<Vec<String>, ConfigError> {
    written
        .as_slice()
        .iter()
        .map(|p| package_identifier::to_regex(p).map_err(|e| invalid(entry, e)))
        .collect()
}

/// The regular expressions of `packages`, which refuses a package identifier: as an expression,
/// `com.shop..` asks for two characters more, so the layer would hold other packages than meant.
fn expressions(entry: &LayersShorthand, written: &Patterns) -> Result<Vec<String>, ConfigError> {
    let is_identifier =
        |p: &&String| p.contains("..") && !p.contains(['^', '$', '\\', '[', '(', '|', '+', '?']);
    match written.as_slice().iter().find(is_identifier) {
        Some(p) => Err(invalid(
            entry,
            format!(
                "`{p}` is a package identifier where a regular expression is read; write `package: {p}`"
            ),
        )),
        None => Ok(written.as_slice().to_vec()),
    }
}

impl<'a> Layer<'a> {
    fn new(entry: &LayersShorthand, written: &'a NamedLayer) -> Result<Self, ConfigError> {
        let name = &written.name;
        let (by, patterns) = match (&written.package, &written.packages, &written.path) {
            (Some(p), None, None) => (By::Namespace, packages(entry, p)?),
            (None, Some(p), None) => (By::Namespace, expressions(entry, p)?),
            (None, None, Some(p)) => (By::Path, p.as_slice().to_vec()),
            _ => {
                return Err(invalid(
                    entry,
                    format!(
                        "layer `{name}` needs exactly one of `package` (package identifiers), `packages` (regular expressions over the package) and `path`"
                    ),
                ));
            }
        };
        if patterns.is_empty() {
            return Err(invalid(entry, format!("layer `{name}` lists no pattern")));
        }
        for (written_twice, list, flag) in [
            (
                written.may_only_be_accessed_by_layers.is_some()
                    && written.may_not_be_accessed_by_any_layer,
                "mayOnlyBeAccessedByLayers",
                "mayNotBeAccessedByAnyLayer",
            ),
            (
                written.may_only_access_layers.is_some() && written.may_not_access_any_layer,
                "mayOnlyAccessLayers",
                "mayNotAccessAnyLayer",
            ),
        ] {
            if written_twice {
                return Err(invalid(
                    entry,
                    format!("layer `{name}` has both `{list}` and `{flag}`; keep one"),
                ));
            }
        }
        Ok(Self {
            written,
            by,
            patterns,
        })
    }

    fn name(&self) -> &str {
        &self.written.name
    }

    /// The layers that may access it, when that is restricted.
    fn accessed_by(&self) -> Option<&[String]> {
        if self.written.may_not_be_accessed_by_any_layer {
            return Some(&[]);
        }
        self.written.may_only_be_accessed_by_layers.as_deref()
    }

    /// The layers it may access, when that is restricted.
    fn accesses(&self) -> Option<&[String]> {
        if self.written.may_not_access_any_layer {
            return Some(&[]);
        }
        self.written.may_only_access_layers.as_deref()
    }

    /// Whether something may be in both layers.
    fn may_overlap(&self, other: &Self) -> bool {
        self.by != other.by
            || self.patterns.iter().any(|a| {
                other.patterns.iter().any(|b| {
                    let (a, b) = (literal_prefix(a), literal_prefix(b));
                    a.starts_with(&b) || b.starts_with(&a)
                })
            })
    }
}

/// The text everything a pattern matches starts with; empty when that cannot be said.
fn literal_prefix(pattern: &str) -> String {
    let Some(rest) = pattern.strip_prefix('^') else {
        return String::new();
    };
    // An alternative outside a group starts anew.
    let mut depth = 0_i32;
    let mut escaped = false;
    for c in rest.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            '|' if depth <= 0 => return String::new(),
            _ => {}
        }
    }
    let mut out = String::new();
    let mut chars = rest.chars().peekable();
    while let Some(c) = chars.next() {
        let literal = match c {
            '\\' => match chars.next() {
                Some(next) if !next.is_ascii_alphanumeric() => next,
                _ => break,
            },
            c if c.is_alphanumeric() || matches!(c, '_' | '-' | '/' | '@') => c,
            _ => break,
        };
        // A repeated character may be absent.
        if matches!(chars.peek(), Some('*' | '?' | '{')) {
            break;
        }
        out.push(literal);
    }
    out
}

/// One side of a dependency rule: in `inside`, in none of `outside`.
fn side(inside: Option<&Layer<'_>>, outside: &[&Layer<'_>]) -> Value {
    let mut map = Map::new();
    let mut put = |key: &str, patterns: Vec<&str>| match patterns.as_slice() {
        [] => {}
        [one] => {
            map.insert(key.into(), json!(one));
        }
        many => {
            map.insert(key.into(), json!(many));
        }
    };
    let of = |layers: &[&Layer<'_>], by: By| -> Vec<String> {
        layers
            .iter()
            .filter(|l| l.by == by)
            .flat_map(|l| l.patterns.clone())
            .collect()
    };
    for (by, key, not) in [
        (By::Path, "path", "pathNot"),
        (By::Namespace, "namespace", "namespaceNot"),
    ] {
        let within = of(inside.as_slice(), by);
        put(key, within.iter().map(String::as_str).collect());
        let without = of(outside, by);
        put(not, without.iter().map(String::as_str).collect());
    }
    Value::Object(map)
}

/// The metadata every expanded rule starts with, and the name it is told apart by.
fn rule(entry: &LayersShorthand, suffix: &str) -> Map<String, Value> {
    let mut rule = Map::new();
    rule.insert("name".into(), json!(format!("{}:{suffix}", entry.name)));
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
    rule
}

/// The dependency rule `suffix` from `from` to `to`.
fn forbidden(
    entry: &LayersShorthand,
    suffix: &str,
    mut from: Value,
    to: Value,
    allow_empty: bool,
    graph: Option<&GraphFilter>,
) -> Value {
    let mut rule = rule(entry, suffix);
    if let Some(language) = &entry.language {
        from["language"] = json!(language);
    }
    rule.insert("from".into(), from);
    rule.insert("to".into(), to);
    super::lifecycle(
        &mut rule,
        entry.priority,
        [&entry.since, &entry.deprecated, &entry.replaced_by],
    );
    if entry.allow_empty || allow_empty {
        rule.insert("allowEmpty".into(), json!(true));
    }
    if let Some(graph) = graph {
        rule.insert("graph".into(), json!(graph));
    }
    Value::Object(rule)
}

/// A list of paths: one rule per lower-to-higher pair.
fn ranked(entry: &LayersShorthand, paths: &[&String]) -> Vec<Value> {
    let mut rules = Vec::new();
    for (lower, lower_path) in paths.iter().enumerate().skip(1) {
        for (higher, higher_path) in paths.iter().enumerate().take(lower) {
            rules.push(forbidden(
                entry,
                &format!("{}-to-{}", lower + 1, higher + 1),
                json!({ "path": lower_path }),
                json!({ "path": higher_path }),
                false,
                entry.graph.as_ref(),
            ));
        }
    }
    rules
}

/// The `graph` of every expanded rule: the one written, with what `considering` and
/// `ignoreDependency` take out.
fn narrowed(entry: &LayersShorthand, by_path: bool) -> Option<GraphFilter> {
    let mut graph = entry.graph.clone().unwrap_or_default();
    if let Some(Considering::Packages(packages)) = &entry.considering {
        graph.packages = Some(packages.clone());
    }
    let ignored = entry.ignore_dependency.iter().cloned();
    if by_path {
        graph.ignore.extend(ignored);
    } else {
        graph.ignore_types.extend(ignored);
    }
    (!graph.is_empty()).then_some(graph)
}

/// Named layers, checked: each name once, and every name a constraint uses defined.
fn checked<'a>(
    entry: &LayersShorthand,
    named: &[&'a NamedLayer],
) -> Result<Vec<Layer<'a>>, ConfigError> {
    let mut known = BTreeSet::new();
    for layer in named {
        if layer.name.is_empty() || layer.name == OTHERS {
            return Err(invalid(
                entry,
                format!(
                    "`{}` cannot name a layer; `{OTHERS}` is the code in no layer",
                    layer.name
                ),
            ));
        }
        if !known.insert(layer.name.as_str()) {
            return Err(invalid(entry, format!("two layers named `{}`", layer.name)));
        }
    }
    let layers: Vec<Layer<'a>> = named
        .iter()
        .map(|l| Layer::new(entry, l))
        .collect::<Result<_, _>>()?;
    for layer in &layers {
        for (key, used) in [
            ("mayOnlyBeAccessedByLayers", layer.accessed_by()),
            ("mayOnlyAccessLayers", layer.accesses()),
        ] {
            for name in used.unwrap_or_default() {
                if !known.contains(name.as_str()) {
                    return Err(invalid(
                        entry,
                        format!(
                            "layer `{}`: `{key}` names `{name}`, which is no layer; use {}",
                            layer.name(),
                            known.iter().copied().collect::<Vec<_>>().join(", ")
                        ),
                    ));
                }
            }
        }
    }
    Ok(layers)
}

/// The element rule `suffix`.
fn element(
    entry: &LayersShorthand,
    suffix: &str,
    mut select: Value,
    should: Value,
    allow_empty: bool,
) -> Value {
    let mut rule = rule(entry, suffix);
    if let Some(language) = &entry.language {
        select["language"] = json!(language);
    }
    rule.insert("select".into(), select);
    rule.insert("should".into(), should);
    super::lifecycle(
        &mut rule,
        entry.priority,
        [&entry.since, &entry.deprecated, &entry.replaced_by],
    );
    if entry.allow_empty || allow_empty {
        rule.insert("allowEmpty".into(), json!(true));
    }
    Value::Object(rule)
}

/// The key a selector tells a layer by.
fn selector_key(by: By) -> &'static str {
    match by {
        By::Namespace => "resideInNamespaceMatching",
        By::Path => "haveFullNameMatching",
    }
}

/// The kind of object a layer holds.
fn selected_kind(by: By) -> &'static str {
    match by {
        By::Namespace => "type",
        By::Path => "module",
    }
}

/// `complete`: everything is in a layer.
fn complete(entry: &LayersShorthand, layers: &[Layer<'_>]) -> Result<Value, ConfigError> {
    let by = layers.first().map_or(By::Namespace, |l| l.by);
    if layers.iter().any(|l| l.by != by) {
        return Err(invalid(
            entry,
            "`complete` needs layers of one sort: every one by package, or every one by `path`",
        ));
    }
    let mut select = json!({ "kind": selected_kind(by) });
    if let Some(ignoring) = &entry.complete_ignoring {
        let patterns = match by {
            By::Namespace => packages(entry, ignoring)?,
            By::Path => ignoring.as_slice().to_vec(),
        };
        let key = selector_key(by);
        select["where"] = json!({ "not": { key: patterns.join("|") } });
    }
    let every: Vec<String> = layers.iter().flat_map(|l| l.patterns.clone()).collect();
    let key = selector_key(by);
    Ok(element(
        entry,
        &format!("every-{}-is-in-a-layer", selected_kind(by)),
        select,
        json!({ key: every.join("|") }),
        false,
    ))
}

/// The dependency rules of one constraint of `layer`: one per layer it is not open to, and one
/// for code in no layer when `with_others`. `incoming` says whether `layer` is the target.
fn constraint(
    entry: &LayersShorthand,
    layers: &[Layer<'_>],
    layer: &Layer<'_>,
    open_to: &[String],
    incoming: bool,
    graph: Option<&GraphFilter>,
) -> Vec<Value> {
    let is_open = |l: &Layer<'_>| l.name() == layer.name() || open_to.iter().any(|o| o == l.name());
    let word = if incoming { "accessed-by" } else { "accesses" };
    let build = |other: Value, name: &str, allow_empty: bool| {
        let own = side(Some(layer), &[]);
        let (from, to) = if incoming { (other, own) } else { (own, other) };
        let suffix = format!("{}-{word}-{name}", layer.name());
        forbidden(entry, &suffix, from, to, allow_empty, graph)
    };
    let mut rules: Vec<Value> = layers
        .iter()
        .filter(|l| !is_open(l))
        .map(|other| {
            let but: Vec<&Layer<'_>> = layers
                .iter()
                .filter(|l| is_open(l) && l.may_overlap(other))
                .collect();
            let selected = if incoming { other } else { layer };
            build(
                side(Some(other), &but),
                other.name(),
                selected.written.optional,
            )
        })
        .collect();
    if !matches!(entry.considering, None | Some(Considering::Layers)) {
        let every: Vec<&Layer<'_>> = layers.iter().collect();
        // There need not be code outside the layers; the layer itself is asked for elsewhere.
        rules.push(build(
            side(None, &every),
            OTHERS,
            incoming || layer.written.optional,
        ));
    }
    rules
}

fn named_layers(entry: &LayersShorthand, named: &[&NamedLayer]) -> Result<Rules, ConfigError> {
    let layers = checked(entry, named)?;
    let by_path = layers.iter().all(|l| l.by == By::Path);
    let graph = narrowed(entry, by_path);
    let mut out = Rules::default();
    // The layers some rule selects, whose emptiness that rule reports.
    let mut selected: BTreeSet<&str> = BTreeSet::new();
    for layer in &layers {
        if let Some(open_to) = layer.accessed_by() {
            let rules = constraint(entry, &layers, layer, open_to, true, graph.as_ref());
            selected.extend(
                layers
                    .iter()
                    .map(Layer::name)
                    .filter(|n| *n != layer.name() && !open_to.iter().any(|o| o == n)),
            );
            out.forbidden.extend(rules);
        }
        if let Some(open_to) = layer.accesses() {
            let rules = constraint(entry, &layers, layer, open_to, false, graph.as_ref());
            if !rules.is_empty() {
                selected.insert(layer.name());
            }
            out.forbidden.extend(rules);
        }
    }
    for layer in &layers {
        if !layer.written.optional && !entry.allow_empty && !selected.contains(layer.name()) {
            // What is selected is in the layer; selecting nothing is what makes the rule vacuous,
            // as an empty layer makes the dependency rules that select it.
            let inside = json!({ selector_key(layer.by): layer.patterns.join("|") });
            out.elements.push(element(
                entry,
                &format!("{}-is-not-empty", layer.name()),
                json!({ "kind": selected_kind(layer.by), "where": inside }),
                inside,
                false,
            ));
        }
    }
    if entry.complete {
        out.elements.push(complete(entry, &layers)?);
    }
    Ok(out)
}

/// Expands one `layers` entry.
///
/// # Errors
/// [`ConfigError::Invalid`] for a list of both forms, a key the form does not have, a layer
/// without exactly one kind of pattern, or a name no layer has.
pub fn expand(entry: &LayersShorthand) -> Result<Rules, ConfigError> {
    let mut paths = Vec::new();
    let mut named: Vec<&NamedLayer> = Vec::new();
    for layer in &entry.layers {
        match layer {
            LayerEntry::Path(path) => paths.push(path),
            LayerEntry::Named(layer) => named.push(layer),
        }
    }
    if entry.complete_ignoring.is_some() && !entry.complete {
        return Err(invalid(
            entry,
            "`completeIgnoring` is an exception to `complete: true`, which is not written",
        ));
    }
    if named.is_empty() {
        let key = if entry.considering.is_some() {
            Some("considering")
        } else if !entry.ignore_dependency.is_empty() {
            Some("ignoreDependency")
        } else {
            entry.complete.then_some("complete")
        };
        return match key {
            Some(key) => Err(invalid(
                entry,
                format!("`{key}` is for named layers, and these are a list of paths"),
            )),
            None => Ok(Rules {
                forbidden: ranked(entry, &paths),
                elements: Vec::new(),
            }),
        };
    }
    if !paths.is_empty() {
        return Err(invalid(
            entry,
            "`layers` mixes paths and named layers; write all of one form",
        ));
    }
    named_layers(entry, &named)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(value: Value) -> Result<LayersShorthand, serde_json::Error> {
        serde_json::from_value(value)
    }

    fn names(rules: &[Value]) -> Vec<&str> {
        rules.iter().filter_map(|r| r["name"].as_str()).collect()
    }

    #[test]
    fn the_language_is_said_by_every_expanded_rule() -> Result<(), Box<dyn std::error::Error>> {
        let rules = expand(&entry(json!({
            "name": "clean", "language": "java", "considering": "all", "complete": true,
            "layers": [
                { "name": "web", "package": "com.web.." },
                { "name": "app", "package": "com.app..", "mayOnlyBeAccessedByLayers": ["web"],
                  "mayNotAccessAnyLayer": true }
            ]
        }))?)?;
        assert_eq!(rules.forbidden.len(), 3);
        assert!(
            rules
                .forbidden
                .iter()
                .all(|r| r["from"]["language"] == "java")
        );
        // What a layer depends on is not narrowed: a library's package is in no language.
        assert!(
            rules
                .forbidden
                .iter()
                .all(|r| r["to"].get("language").is_none())
        );
        assert_eq!(
            names(&rules.elements),
            ["clean:web-is-not-empty", "clean:every-type-is-in-a-layer"]
        );
        assert!(
            rules
                .elements
                .iter()
                .all(|r| r["select"]["language"] == "java")
        );
        let ranked = expand(&entry(json!({
            "name": "ranked", "language": ["java", "dotnet"], "layers": ["^a/", "^b/"]
        }))?)?;
        assert_eq!(
            ranked.forbidden[0]["from"],
            json!({ "path": "^b/", "language": ["java", "dotnet"] })
        );
        Ok(())
    }

    #[test]
    fn each_constraint_is_one_rule_per_closed_layer() -> Result<(), Box<dyn std::error::Error>> {
        let written = |considering: Value| {
            entry(json!({
                "name": "clean", "comment": "adr:0001", "fix": "move it", "severity": "warn",
                "since": "1.0.0", "considering": considering,
                "layers": [
                    { "name": "web", "packages": "^com\\.web\\." },
                    { "name": "app", "packages": "^com\\.app\\.", "mayOnlyBeAccessedByLayers": ["web"] },
                    { "name": "domain", "packages": ["^com\\.domain\\.", "^com\\.model\\."],
                      "mayNotAccessAnyLayer": true, "optional": true }
                ]
            }))
        };
        let rules = expand(&written(json!("layers"))?)?;
        assert_eq!(
            names(&rules.forbidden),
            [
                "clean:app-accessed-by-domain",
                "clean:domain-accesses-web",
                "clean:domain-accesses-app"
            ]
        );
        assert_eq!(
            rules.forbidden[0],
            json!({
                "name": "clean:app-accessed-by-domain", "comment": "adr:0001", "fix": "move it",
                "severity": "warn", "since": "1.0.0", "allowEmpty": true,
                "from": { "namespace": ["^com\\.domain\\.", "^com\\.model\\."] },
                "to": { "namespace": "^com\\.app\\." }
            })
        );
        // `web` and `app` are selected by no rule that reports them empty; `domain` may be.
        assert_eq!(
            names(&rules.elements),
            ["clean:web-is-not-empty", "clean:app-is-not-empty"]
        );
        let all = expand(&written(json!("all"))?)?;
        assert_eq!(
            names(&all.forbidden),
            [
                "clean:app-accessed-by-domain",
                "clean:app-accessed-by-others",
                "clean:domain-accesses-web",
                "clean:domain-accesses-app",
                "clean:domain-accesses-others"
            ]
        );
        let others = &all.forbidden[1];
        assert_eq!(others["allowEmpty"], true);
        assert_eq!(
            others["from"],
            json!({ "namespaceNot": ["^com\\.web\\.", "^com\\.app\\.", "^com\\.domain\\.", "^com\\.model\\."] })
        );
        let some = expand(&written(json!({ "packages": ["com.."] }))?)?;
        assert!(
            some.forbidden
                .iter()
                .all(|r| r["graph"] == json!({ "packages": ["com.."] }))
        );
        Ok(())
    }

    #[test]
    fn what_is_also_in_an_open_layer_is_left_out() -> Result<(), Box<dyn std::error::Error>> {
        let rules = expand(&entry(json!({ "name": "l", "layers": [
            { "name": "api", "package": "..api.." },
            { "name": "core", "path": "^core/", "mayOnlyBeAccessedByLayers": ["api"] },
            { "name": "web", "packages": "^com\\.web\\." }
        ] }))?)?;
        let from = &rules.forbidden[0]["from"];
        assert_eq!(from["namespace"], "^com\\.web\\.");
        assert_eq!(from["pathNot"], "^core/");
        assert_eq!(
            from["namespaceNot"],
            package_identifier::to_regex("..api..")?
        );
        Ok(())
    }

    #[test]
    fn a_prefix_is_what_every_match_starts_with() {
        for (pattern, want) in [
            ("^com\\.shop\\.web(\\.|$)", "com.shop.web"),
            ("^src/web/", "src/web/"),
            ("^src/web?", "src/we"),
            ("^ab*", "a"),
            ("^ab{0,1}", "a"),
            ("^ab+", "ab"),
            ("^a|b", ""),
            ("^a(b|c)", "a"),
            ("^a\\|b", "a|b"),
            ("^\\w", ""),
            ("web", ""),
            ("^a[|]", "a"),
        ] {
            assert_eq!(literal_prefix(pattern), want, "{pattern}");
        }
    }

    #[test]
    fn malformed_layers_are_refused() -> Result<(), Box<dyn std::error::Error>> {
        let named = |layers: Value| json!({ "name": "l", "layers": layers });
        let one = json!({ "name": "a", "path": "^a/" });
        for (value, message) in [
            (named(json!(["^a/", one])), "mixes paths and named layers"),
            (
                json!({ "name": "l", "layers": ["^a/"], "considering": "all" }),
                "`considering` is for named layers",
            ),
            (
                json!({ "name": "l", "layers": ["^a/"], "ignoreDependency": [{ "to": "x" }] }),
                "`ignoreDependency` is for named layers",
            ),
            (
                json!({ "name": "l", "layers": ["^a/"], "complete": true }),
                "`complete` is for named layers",
            ),
            (
                json!({ "name": "l", "layers": [one], "completeIgnoring": "x" }),
                "exception to `complete: true`",
            ),
            (named(json!([{ "name": "a" }])), "needs exactly one of"),
            (
                named(json!([{ "name": "a", "path": "a", "packages": "b" }])),
                "needs exactly one of",
            ),
            (
                named(json!([{ "name": "a", "path": [] }])),
                "lists no pattern",
            ),
            (named(json!([{ "name": "a", "package": "a...b" }])), "a...b"),
            (
                named(json!([{ "name": "a", "packages": ["^a\\.", "com.a.."] }])),
                "write `package: com.a..`",
            ),
            (named(json!([one, one])), "two layers named `a`"),
            (
                named(json!([{ "name": "others", "path": "a" }])),
                "cannot name a layer",
            ),
            (
                named(json!([{ "name": "", "path": "a" }])),
                "cannot name a layer",
            ),
            (
                named(json!([{ "name": "a", "path": "a", "mayOnlyAccessLayers": ["b"] }])),
                "names `b`, which is no layer; use a",
            ),
            (
                named(
                    json!([{ "name": "a", "path": "a", "mayOnlyAccessLayers": [], "mayNotAccessAnyLayer": true }]),
                ),
                "has both `mayOnlyAccessLayers` and `mayNotAccessAnyLayer`",
            ),
            (
                named(
                    json!([{ "name": "a", "path": "a", "mayOnlyBeAccessedByLayers": [], "mayNotBeAccessedByAnyLayer": true }]),
                ),
                "has both `mayOnlyBeAccessedByLayers`",
            ),
            (
                json!({ "name": "l", "complete": true, "layers": [one, { "name": "b", "package": "b.." }] }),
                "layers of one sort",
            ),
        ] {
            let error = expand(&entry(value.clone())?)
                .err()
                .map(|e| e.to_string())
                .unwrap_or_default();
            assert!(error.contains(message), "{value}: {error}");
        }
        Ok(())
    }

    #[test]
    fn ignored_dependencies_go_to_the_graph_of_their_kind() -> Result<(), Box<dyn std::error::Error>>
    {
        let written = |key: &str, pattern: &str| {
            entry(
                json!({ "name": "l", "allowEmpty": true, "graph": { "ignore": [{ "to": "^gen/" }] },
                "ignoreDependency": [{ "from": "^a" }],
                "layers": [{ "name": "a", key: pattern, "mayNotBeAccessedByAnyLayer": true },
                           { "name": "b", "path": "^b/" }] }),
            )
        };
        let by_path = expand(&written("path", "^a/")?)?;
        assert_eq!(
            by_path.forbidden[0]["graph"],
            json!({ "ignore": [{ "to": "^gen/" }, { "from": "^a" }] })
        );
        assert!(by_path.elements.is_empty(), "allowEmpty is for every layer");
        let by_type = expand(&written("package", "a..")?)?;
        assert_eq!(
            by_type.forbidden[0]["graph"],
            json!({ "ignore": [{ "to": "^gen/" }], "ignoreTypes": [{ "from": "^a" }] })
        );
        Ok(())
    }
}
