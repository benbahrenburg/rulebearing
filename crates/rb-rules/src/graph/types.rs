//! The dependencies between types behind each edge between modules, for `graph.ignoreTypes`.
//!
//! - Decision: [ADR-0087](../../../../docs/adr/0087-layers-by-name-and-a-graph-narrowed-by-type.md)
//! - Plan: [0006, Step 6](../../../../docs/plans/pending/0006-java-archunit.md#step-6-layered-onion-modules-plantuml-considering-the-coding-rules-preset-6c)
//! - Requirement: [FR-RULE-12](../../../../docs/prd.md#fr-rule-12)
//!
//! An edge between modules exists because types in one use types in the other. The code layer
//! says which, so an exception about two types can be applied to the edge: it is gone when every
//! dependency behind it is excepted, and stays while one is not. A target the run does not
//! define is behind the edge to the module that stands for it, which its namespace or its
//! assembly names.

use std::collections::{BTreeMap, BTreeSet};

use rb_config::model::IgnoredEdges;
use rb_model::options::Patterns;
use rb_model::{CodeLayer, Module, TypeElement};

use crate::patterns;

/// The `(origin, target)` full names behind each `(source, resolved)` edge.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TypeEdges {
    behind: BTreeMap<String, BTreeMap<String, Vec<(String, String)>>>,
}

/// Whether a text matches; a side that is not written matches everything.
fn matches(patterns: Option<&Patterns>, text: &str) -> bool {
    patterns.is_none_or(|p| patterns::test(&p.joined(), text))
}

/// Whether `entry` excepts the dependency of `from` on `to`.
pub(crate) fn excepts(entry: &IgnoredEdges, from: &str, to: &str) -> bool {
    matches(entry.from.as_ref(), from) && matches(entry.to.as_ref(), to)
}

/// The files that declare a type.
fn files(ty: &TypeElement) -> impl Iterator<Item = &str> {
    ty.location.file.iter().chain(&ty.files).map(String::as_str)
}

/// Whether `target`, whose row is `row`, is part of the module `to`.
fn is_in(target: &str, row: Option<&TypeElement>, to: &str, namespaces: &[String]) -> bool {
    if let Some(row) = row {
        if files(row).next().is_some() {
            return files(row).any(|f| f == to);
        }
        if row.assembly.as_deref() == Some(to) {
            return true;
        }
        if let Some(namespace) = &row.namespace {
            return namespaces.contains(namespace);
        }
    }
    let namespace = target.rsplit_once('.').map_or("", |(ns, _)| ns);
    namespaces.iter().any(|n| n == namespace)
}

impl TypeEdges {
    /// Joins the types' dependencies to the modules' edges.
    pub fn new(modules: &[Module], code: &CodeLayer) -> Self {
        let rows: BTreeMap<&str, &TypeElement> = code
            .types
            .iter()
            .map(|t| (t.full_name.as_str(), t))
            .collect();
        let mut declared: BTreeMap<&str, Vec<&TypeElement>> = BTreeMap::new();
        for ty in code.types.iter().filter(|t| t.referenced != Some(true)) {
            for file in files(ty).collect::<BTreeSet<_>>() {
                declared.entry(file).or_default().push(ty);
            }
        }
        let namespaces: BTreeMap<&str, &[String]> = modules
            .iter()
            .map(|m| {
                (
                    m.source.as_str(),
                    m.namespaces.as_deref().unwrap_or_default(),
                )
            })
            .collect();
        let mut behind: BTreeMap<String, BTreeMap<String, Vec<(String, String)>>> = BTreeMap::new();
        for module in modules {
            let Some(types) = declared.get(module.source.as_str()) else {
                continue;
            };
            let pairs: BTreeSet<(&str, &str)> = types
                .iter()
                .flat_map(|t| {
                    t.dependencies
                        .iter()
                        .map(|d| (t.full_name.as_str(), d.target.as_str()))
                })
                .collect();
            let targets: BTreeSet<&str> = module
                .dependencies
                .iter()
                .map(|d| d.resolved.as_str())
                .collect();
            for to in targets {
                let own = namespaces.get(to).copied().unwrap_or_default();
                let found: Vec<(String, String)> = pairs
                    .iter()
                    .filter(|(_, target)| is_in(target, rows.get(target).copied(), to, own))
                    .map(|(from, target)| ((*from).to_owned(), (*target).to_owned()))
                    .collect();
                if !found.is_empty() {
                    behind
                        .entry(module.source.clone())
                        .or_default()
                        .insert(to.to_owned(), found);
                }
            }
        }
        Self { behind }
    }

    /// Whether every dependency behind the edge is one of `ignored`. An edge nothing is known
    /// to be behind stays.
    pub fn all_ignored(&self, from: &str, to: &str, ignored: &[IgnoredEdges]) -> bool {
        self.behind
            .get(from)
            .and_then(|edges| edges.get(to))
            .is_some_and(|pairs| {
                pairs
                    .iter()
                    .all(|pair| ignored.iter().any(|entry| excepts(entry, &pair.0, &pair.1)))
            })
    }

    /// The entries, by index, that match no dependency: exceptions that excuse nothing any more.
    pub fn unmatched(&self, ignored: &[IgnoredEdges]) -> Vec<usize> {
        let mut pairs = self
            .behind
            .values()
            .flat_map(BTreeMap::values)
            .flatten()
            .collect::<Vec<_>>();
        pairs.dedup();
        ignored
            .iter()
            .enumerate()
            .filter(|(_, entry)| !pairs.iter().any(|pair| excepts(entry, &pair.0, &pair.1)))
            .map(|(at, _)| at)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

    fn edges() -> Result<TypeEdges> {
        let module = |source: &str, namespaces: &[&str], to: &[&str]| {
            let mut module = Module::new(source);
            module.namespaces = Some(namespaces.iter().map(|n| (*n).to_owned()).collect());
            module.dependencies = to
                .iter()
                .map(|to| rb_model::Dependency::new(*to, *to, rb_model::ModuleSystem::Es6))
                .collect();
            module
        };
        let modules = [
            module(
                "a.java",
                &["x"],
                &["b.java", "java.util", "Vendor", "org.kit", "lost"],
            ),
            module("b.java", &["x"], &[]),
            module("java.util", &["java.util"], &[]),
            module("Vendor", &[], &[]),
            module("org.kit", &["org.kit", "org.kit.inner"], &[]),
        ];
        let uses = |to: &str| json!({ "target": to, "kind": "signature" });
        let mut code: serde_json::Value = serde_json::to_value(CodeLayer::default())?;
        code["types"] = json!([
            { "fullName": "x.A", "name": "A", "kind": "class", "language": "java", "file": "a.java",
              "dependencies": [uses("x.B"), uses("x.B2"), uses("java.util.List"), uses("V.Row"), uses("org.kit.inner.Row"), uses("org.kit.Loose")] },
            { "fullName": "x.B", "name": "B", "kind": "class", "language": "java", "file": "b.java" },
            { "fullName": "x.B2", "name": "B2", "kind": "class", "language": "java", "files": ["b.java"] },
            { "fullName": "V.Row", "name": "Row", "kind": "class", "language": "java", "assembly": "Vendor", "referenced": true },
            { "fullName": "org.kit.inner.Row", "name": "Row", "kind": "class", "language": "java", "namespace": "org.kit.inner", "referenced": true },
        ]);
        Ok(TypeEdges::new(&modules, &serde_json::from_value(code)?))
    }

    fn ignore(entries: serde_json::Value) -> Result<Vec<IgnoredEdges>> {
        Ok(serde_json::from_value(entries)?)
    }

    #[test]
    fn an_edge_has_the_dependencies_between_types_behind_it() -> Result<()> {
        let edges = edges()?;
        let behind = |to: &str| -> Vec<&str> {
            edges
                .behind
                .get("a.java")
                .and_then(|e| e.get(to))
                .into_iter()
                .flatten()
                .map(|(_, target)| target.as_str())
                .collect()
        };
        assert_eq!(behind("b.java"), ["x.B", "x.B2"], "by its files");
        assert_eq!(behind("java.util"), ["java.util.List"], "by its name");
        assert_eq!(behind("Vendor"), ["V.Row"], "by its assembly");
        assert_eq!(behind("org.kit"), ["org.kit.Loose", "org.kit.inner.Row"]);
        assert_eq!(behind("lost"), [""; 0]);
        Ok(())
    }

    #[test]
    fn an_edge_goes_when_every_dependency_behind_it_is_excepted() -> Result<()> {
        let edges = edges()?;
        let gone = |to: &str, entries: serde_json::Value| -> Result<bool> {
            Ok(edges.all_ignored("a.java", to, &ignore(entries)?))
        };
        assert!(!gone("b.java", json!([{ "to": "^x\\.B$" }]))?);
        assert!(gone(
            "b.java",
            json!([{ "to": "^x\\.B$" }, { "from": "A$", "to": "B2$" }])
        )?);
        assert!(gone("b.java", json!([{ "from": "^x\\.A$" }]))?);
        assert!(!gone("b.java", json!([{ "from": "^y", "to": "B" }]))?);
        assert!(!gone("lost", json!([{ "from": "." }]))?, "nothing is known");
        Ok(())
    }

    #[test]
    fn an_exception_that_matches_nothing_is_named() -> Result<()> {
        let entries = ignore(json!([{ "to": "List$" }, { "to": "Map$" }, { "from": "B$" }]))?;
        assert_eq!(edges()?.unmatched(&entries), [1, 2]);
        Ok(())
    }
}
