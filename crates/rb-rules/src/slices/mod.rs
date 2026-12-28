//! Slice rules: types or modules grouped by a pattern, and the two conditions on the groups.
//!
//! - Source: [design § Slice rules](../../../../docs/artifacts/design.md#slice-rules)
//! - Coverage: [`ArchUnitNET` § Slices](../../../../docs/artifacts/archunitnet-0.13.4-coverage.md#slices-sliceruledefinition)
//! - Plan: [Wave 2, Step 6](../../../../docs/plans/implemented/0002-wave-2-dotnet-python-element-rules.md#26-step-6-slice-and-diagram-rules-2c)
//! - Decision: [ADR-0034](../../../../docs/adr/0034-slices-group-types-or-modules-and-segments.md)
//! - Requirement: [FR-RULE-04](../../../../docs/prd.md#fr-rule-04)
//! - Specification: `ArchUnitNET` 0.13.4 `Fluent/Slices/SliceRuleInitializer.cs` (`Matching`,
//!   `MatchingWithPackages`, `AssignFunc`), `SlicesShould.cs`, `Domain/SliceIdentifier.cs`
//!
//! `matching` takes `(*)` or one `(**)`, and either names a slice by everything between the
//! prefix and the postfix: `ArchUnitNET` 0.13.4 rewrites `Ns.(*)` to `Ns.(**).` and keeps the
//! count of `(*)` only for diagram generation, so its own `MatchingTest` finds seven slices for
//! both `TestAssembly.Slices.(*)` and `(**)`. To slice by the first segment only, end the pattern
//! with a separator after the asterisks (`Ns.(**)..`, three slices in the same test; in a path
//! pattern, `src/features/(**)//`). A prefix
//! starting with `.` is looked for anywhere in the namespace. A type whose namespace does not
//! match belongs to no slice; one that matches but cannot be cut is [`ElementError::Slice`]. The separator is `/` when the pattern has one (a TypeScript path),
//! `.` otherwise (a .NET namespace, a Python module).
//!
//! `segments: n` (a Rulebearing addition) keeps the first `n` segments of each name, so
//! `app.(*)` with `segments: 1` puts `app.sub` and `app.sub.deep` in one slice `sub`: the siblings
//! of import-linter's `acyclic_siblings`.
//!
//! A slice holds .NET types, joined by their dependencies as in `ArchUnitNET`, and TypeScript,
//! JavaScript and Python modules, joined by their imports (the capability table's slice unit):
//! a TypeScript module by its path, a Python module by its dotted name.
//!
//! A slice rule's `graph` ([ADR-0038](../../../../docs/adr/0038-a-rule-narrows-the-graph-it-sees.md))
//! takes module imports out before the slices are joined; an `ignore` entry that matches no
//! import is reported as the rule's vacuous side `graph.ignore[<n>]`, unless `allowEmpty`.
//!
//! Java types are sliced as `ArchUnit` slices them (the capability table's slice pattern):
//! `matching` is a package identifier, and the slice is every group it captures, joined by `:`.
//! `definedBy` (`roots`) makes a slice of the package of a type and those below it, and
//! `naming` names slices by what was captured.
//!
//! `respectAllowedDependencies` and `onlyDependThrough` (`checks`) are `ArchUnit`'s module
//! rules. `ignoreDependency` takes dependencies out before any condition sees them; an entry
//! that matches none is the vacuous side `ignoreDependency[<n>]`, and a name in
//! `respectAllowedDependencies` that is no slice `respectAllowedDependencies.<name>`.
//!
//! `notDependOnEachOther` fails each slice with a dependency on another, listing the edges;
//! `beFreeOfCycles` fails each cycle of the slice graph (Tarjan's strongly connected components of
//! more than one slice).

use std::collections::{BTreeMap, BTreeSet};

use rb_config::capability::{
    ModuleProperty, NamespacePattern, Recorded, SliceUnit, namespace_pattern, records, slice_unit,
};
use rb_config::elements::{SliceCondition, SliceRule};
use rb_config::slices::{AllowedSlices, ExposedTypes, SliceBy, SliceScope};
use rb_model::Language;

use crate::elements::{Architecture, ElementError, Evaluator};
use crate::graph::view::View;

mod checks;
mod roots;

use checks::SliceEdges;
use roots::{Root, refuse};

/// How a namespace is sliced.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Assignment {
    /// The pattern as `Parse` rewrites it: a single-asterisk pattern becomes `prefix(**).`.
    pattern: String,
    prefix: String,
    postfix: String,
    separator: char,
}

/// Parses `matching` as `SliceRuleInitializer.Parse` does.
///
/// # Errors
/// The message `ArchUnitNET` gives for a pattern without `(*)` or `(**)`, with both, or with
/// `(**)` twice.
fn parse(pattern: &str) -> Result<Assignment, String> {
    let single = pattern.contains("(*)");
    let double = pattern.contains("(**)");
    if !single && !double {
        return Err("Patterns for Slices have to contain (*) or (**).".into());
    }
    if single && double {
        return Err("Patterns for Slices can't contain both (*) and (**).".into());
    }
    if pattern.matches("(**").count() > 1 {
        return Err("Patterns for Slices can contain (**) only once.".into());
    }
    let separator = if pattern.contains('/') { '/' } else { '.' };
    let index = pattern.find("(*").unwrap_or(0);
    // `ArchUnitNET` keeps the number of `(*)` only for diagram generation: a single-asterisk
    // pattern names its slice by the whole remainder, exactly as `(**)` does.
    let effective = if double {
        pattern.to_owned()
    } else {
        format!("{}(**){separator}", &pattern[..index])
    };
    let prefix = effective[..index].to_owned();
    let postfix = effective
        .find("*)")
        .map(|i| effective[i + 2..].to_owned())
        .unwrap_or_default();
    Ok(Assignment {
        pattern: effective,
        prefix,
        postfix,
        separator,
    })
}

impl Assignment {
    /// The slice a namespace belongs to, as `AssignFunc` decides: `Ok(None)` when it is ignored.
    ///
    /// # Errors
    /// The namespace passes the prefix and postfix tests but the postfix does not occur in what
    /// follows the prefix (`ArchUnitNET`'s "is not clearly assignable" `ArgumentException`).
    fn slice(&self, namespace: &str) -> Result<Option<String>, ()> {
        let sep = self.separator;
        let mut prefix = self.prefix.as_str();
        if let Some(rest) = prefix.strip_prefix(sep) {
            prefix = rest;
            if !namespace.contains(prefix) {
                return Ok(None);
            }
        } else if !namespace.starts_with(prefix) {
            return Ok(None);
        }
        let after = &namespace[namespace.find(prefix).unwrap_or(0) + prefix.len()..];
        let mut postfix = self.postfix.as_str();
        if let Some(rest) = postfix.strip_suffix(sep) {
            postfix = rest;
            if !after.contains(postfix) {
                return Ok(None);
            }
        } else if !namespace.ends_with(postfix) {
            return Ok(None);
        }
        let mut slice = if prefix.is_empty() {
            namespace
        } else {
            after.trim_start_matches(sep)
        };
        if !slice.contains(postfix) {
            return Err(());
        }
        if let Some(end) = slice.find(postfix).filter(|_| !postfix.is_empty()) {
            slice = &slice[..end];
        }
        Ok(Some(slice.to_owned()))
    }
}

/// One failing slice or cycle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SliceFailure {
    /// The key of the condition that failed.
    pub condition: &'static str,
    /// The slice; every slice of the cycle, sorted; or, for `respectAllowedDependencies` and
    /// `onlyDependThrough`, the slice that depends and the one (or the type in none) it depends
    /// on.
    pub slices: Vec<String>,
    /// The type edges that make it fail, `(from type, to type)`, sorted.
    pub edges: Vec<(String, String)>,
}

/// What a slice rule found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SliceOutcome {
    /// The rule.
    pub rule: String,
    /// Every slice, with its types, sorted.
    pub slices: BTreeMap<String, BTreeSet<String>>,
    /// The failures.
    pub failures: Vec<SliceFailure>,
    /// No type fell in any slice and the rule does not allow it.
    pub vacuous: bool,
    /// The `graph.ignore` entries, by index, that match no module import, when the rule does
    /// not allow it.
    pub unmatched_ignores: Vec<usize>,
    /// The other parts of the rule that match nothing, by their place in it
    /// (`ignoreDependency[0]`, `respectAllowedDependencies.orders`), when it does not allow it.
    pub unmatched: Vec<String>,
}

/// Tarjan's strongly connected components over slice indexes, iterative: each frame of the
/// work stack holds its own edge iterator, as `IndexedGraph::components` does, so a cycle through
/// every module of a large repository cannot exhaust the call stack. Components come out in the
/// order the recursive algorithm completes them, each sorted.
fn components(graph: &BTreeMap<usize, BTreeSet<usize>>, count: usize) -> Vec<Vec<usize>> {
    static NONE: BTreeSet<usize> = BTreeSet::new();
    let edges_of = |v: usize| graph.get(&v).unwrap_or(&NONE).iter();
    let mut index: Vec<Option<usize>> = vec![None; count];
    let mut low = vec![0; count];
    let mut on_stack = vec![false; count];
    let mut stack = Vec::new();
    let mut found = Vec::new();
    let mut next = 0;
    for root in 0..count {
        if index[root].is_some() {
            continue;
        }
        index[root] = Some(next);
        low[root] = next;
        next += 1;
        stack.push(root);
        on_stack[root] = true;
        let mut work = vec![(root, edges_of(root))];
        while let Some((v, edges)) = work.last_mut() {
            let v = *v;
            if let Some(&w) = edges.next() {
                // An edge to an index outside the slices is no edge.
                match index.get(w).copied() {
                    Some(None) => {
                        index[w] = Some(next);
                        low[w] = next;
                        next += 1;
                        stack.push(w);
                        on_stack[w] = true;
                        work.push((w, edges_of(w)));
                    }
                    Some(Some(at)) if on_stack[w] => low[v] = low[v].min(at),
                    _ => {}
                }
                continue;
            }
            work.pop();
            if let Some(&(parent, _)) = work.last() {
                low[parent] = low[parent].min(low[v]);
            }
            if Some(low[v]) == index[v] {
                let mut component = Vec::new();
                while let Some(w) = stack.pop() {
                    on_stack[w] = false;
                    component.push(w);
                    if w == v {
                        break;
                    }
                }
                component.sort_unstable();
                found.push(component);
            }
        }
    }
    found
}

/// One thing a slice can hold: its identity, the text the pattern is matched against, the
/// identities it depends on, and whether it is a .NET type.
struct Member<'a> {
    key: &'a str,
    text: &'a str,
    targets: Vec<&'a str>,
    is_type: bool,
    language: Language,
}

/// What slices group, per language ([`slice_unit`]): the analysed types by namespace with their
/// dependencies, or the analysed modules with their imports, by path when the pattern's separator
/// is `/` and by dotted name otherwise.
fn members<'a>(
    architecture: &Architecture<'a>,
    separator: char,
    view: Option<&'a View>,
) -> Vec<Member<'a>> {
    let mut members: Vec<Member<'a>> = architecture
        .types
        .values()
        .filter(|t| {
            t.referenced != Some(true) && slice_unit(t.location.language) == SliceUnit::Types
        })
        .map(|t| Member {
            key: t.full_name.as_str(),
            text: t.namespace.as_deref().unwrap_or_default(),
            targets: t.dependencies.iter().map(|d| d.target.as_str()).collect(),
            is_type: true,
            language: t.location.language,
        })
        .collect();
    for module in architecture.modules {
        let local = module.core_module != Some(true)
            && module.could_not_resolve != Some(true)
            && module.followable != Some(false);
        let Some(language) = module
            .language
            .filter(|l| local && slice_unit(*l) != SliceUnit::Types)
        else {
            continue;
        };
        let text = if separator == '/' {
            Some(module.source.as_str())
        } else {
            module
                .namespaces
                .as_ref()
                .and_then(|n| n.first())
                .map(String::as_str)
        };
        if let Some(text) = text {
            members.push(Member {
                key: module.source.as_str(),
                text,
                targets: module
                    .dependencies
                    .iter()
                    .filter(|d| {
                        view.is_none_or(|v| {
                            !v.removes(
                                &module.source,
                                &d.resolved,
                                d.dependency_types.iter().map(|t| t.as_str()),
                            )
                        })
                    })
                    // Where `graph.redirect` leads the import (ADR-0051).
                    .map(|d| view.map_or(d.resolved.as_str(), |v| v.target(&d.resolved)))
                    .collect(),
                is_type: false,
                language,
            });
        }
    }
    members
}

/// The slices a pattern makes, for drawing them (the `plantuml` reporter,
/// [Wave 3, Step 9](../../../../docs/plans/implemented/0003-wave-3-operations-surface-inner-loop.md#22-steps-for-sub-wave-3b-the-remaining-reporters-and-the-sidecar)):
/// what `ArchUnitNET`'s `Matching` or `MatchingWithPackages` gives `PlantUmlFileBuilder`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Slicing {
    /// `CountOfAsteriskInPattern`: the number of `(*)`, none for a `(**)` pattern.
    pub asterisks: Option<usize>,
    /// `NameSpace`: with packages, the prefix each slice's name starts with.
    pub namespace: Option<String>,
    /// Each slice, by name, with the keys of its members (type full names, module sources).
    pub slices: BTreeMap<String, BTreeSet<String>>,
    /// Each member's key with the text the pattern was matched against: a type's namespace, a
    /// module's path or dotted name.
    pub texts: BTreeMap<String, String>,
    /// Each member's key with its dependency targets, in document order.
    pub dependencies: BTreeMap<String, Vec<String>>,
    /// The separator of the pattern's segments: `/` for a path pattern, `.` otherwise.
    pub separator: char,
}

/// Slices the architecture's members by `pattern` as [`evaluate`] does, naming each slice as
/// `MatchingWithPackages` does (the prefix kept before the name) when `with_packages`.
///
/// # Errors
/// [`ElementError::Pattern`] for a pattern `ArchUnitNET` refuses, [`ElementError::Slice`] for a
/// member that matches but cannot be cut; both name `rule`.
pub fn slicing(
    architecture: &Architecture<'_>,
    pattern: &str,
    with_packages: bool,
    rule: &str,
) -> Result<Slicing, ElementError> {
    let reading = Reading::new(pattern, rule)?;
    let asterisks = (!pattern.contains("(**)")).then(|| pattern.matches("(*)").count());
    let written = reading
        .rewritten
        .as_ref()
        .map(|a| a.prefix.as_str())
        .unwrap_or_default();
    let prefix = written.strip_prefix(reading.separator).unwrap_or(written);
    let mut found = Slicing {
        asterisks,
        namespace: with_packages.then(|| prefix.to_owned()),
        separator: reading.separator,
        ..Slicing::default()
    };
    for member in members(architecture, reading.separator, None) {
        let Some(parts) = reading.parts(member.language, member.text, member.key, rule)? else {
            continue;
        };
        let slice = parts.join(":");
        let name = if with_packages {
            format!("{prefix}{slice}")
        } else {
            slice
        };
        found
            .slices
            .entry(name)
            .or_default()
            .insert(member.key.to_owned());
        found
            .texts
            .insert(member.key.to_owned(), member.text.to_owned());
        found.dependencies.insert(
            member.key.to_owned(),
            member.targets.iter().map(|t| (*t).to_owned()).collect(),
        );
    }
    Ok(found)
}

/// A `matching` pattern as each language reads it ([`namespace_pattern`]).
struct Reading {
    pattern: String,
    /// As `ArchUnitNET` rewrites it, when it accepts it.
    rewritten: Option<Assignment>,
    /// The regular expression of it as a package identifier, when it is one that captures.
    identifier: Option<String>,
    separator: char,
}

impl Reading {
    /// Reads `pattern`.
    ///
    /// # Errors
    /// [`ElementError::Pattern`] when no language could read it.
    fn new(pattern: &str, rule: &str) -> Result<Self, ElementError> {
        let rewritten = parse(pattern).ok();
        let identifier = rb_model::package_identifier::to_regex(pattern)
            .ok()
            .filter(|_| pattern.contains('('));
        if rewritten.is_none() && identifier.is_none() {
            return Err(ElementError::Pattern {
                rule: rule.to_owned(),
                pattern: pattern.to_owned(),
            });
        }
        Ok(Self {
            separator: rewritten.as_ref().map_or('.', |a| a.separator),
            pattern: pattern.to_owned(),
            rewritten,
            identifier,
        })
    }

    /// What the pattern captures of `text`, which is the namespace, dotted name or path of `key`;
    /// `Ok(None)` when it does not match.
    fn parts(
        &self,
        language: Language,
        text: &str,
        key: &str,
        rule: &str,
    ) -> Result<Option<Vec<String>>, ElementError> {
        let unreadable = || ElementError::Pattern {
            rule: rule.to_owned(),
            pattern: self.pattern.clone(),
        };
        match namespace_pattern(language) {
            NamespacePattern::Rewritten => {
                let assignment = self.rewritten.as_ref().ok_or_else(unreadable)?;
                let slice = assignment.slice(text).map_err(|()| ElementError::Slice {
                    rule: rule.to_owned(),
                    object: key.to_owned(),
                    pattern: assignment.pattern.clone(),
                })?;
                Ok(slice.map(|s| vec![s]))
            }
            // A pattern over paths is about another language's modules.
            NamespacePattern::PackageIdentifier if self.separator == '/' => Ok(None),
            NamespacePattern::PackageIdentifier => {
                let regex = self.identifier.as_ref().ok_or_else(unreadable)?;
                // The whole match comes first.
                let mut groups = crate::patterns::groups(regex, text).into_iter();
                Ok(groups.next().map(|_| groups.collect()))
            }
        }
    }
}

/// The name of the slice of `parts`: `naming` with each `$n` and `$@` replaced, or the parts
/// joined by `:`.
fn named(naming: Option<&str>, parts: &[String], rule: &str) -> Result<String, ElementError> {
    let Some(naming) = naming else {
        return Ok(parts.join(":"));
    };
    let mut out = String::new();
    let mut rest = naming;
    while let Some((before, after)) = rest.split_once('$') {
        out.push_str(before);
        if let Some(after) = after.strip_prefix('@') {
            out.push_str(&parts.join(":"));
            rest = after;
            continue;
        }
        let digits = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let (number, after) = after.split_at(digits);
        let part = number
            .parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .and_then(|n| parts.get(n));
        let Some(part) = part else {
            return Err(refuse(
                rule,
                format!(
                    "`naming` has `${number}`, but the slice has {} part(s): write `$1` to `${}`, or `$@` for all of them",
                    parts.len(),
                    parts.len()
                ),
            ));
        };
        out.push_str(part);
        rest = after;
    }
    out.push_str(rest);
    Ok(out)
}

/// Whether the slice `name` takes part: `ignore` leaves it out, `where` must match it.
fn takes_part(rule: &SliceRule, name: &str) -> Result<bool, ElementError> {
    if rule.ignore.iter().any(|i| i == name) {
        return Ok(false);
    }
    let Some(where_) = &rule.where_ else {
        return Ok(true);
    };
    if crate::patterns::get(where_).is_none() {
        return Err(ElementError::Pattern {
            rule: rule.name.clone(),
            pattern: where_.clone(),
        });
    }
    Ok(crate::patterns::test(where_, name))
}

/// The first `segments` segments of each part.
fn cut(rule: &SliceRule, parts: Vec<String>, separator: char) -> Vec<String> {
    let Some(n) = rule.segments else {
        return parts;
    };
    parts
        .into_iter()
        .map(|part| {
            part.split(separator)
                .take(n)
                .collect::<Vec<_>>()
                .join(&separator.to_string())
        })
        .collect()
}

/// Whether `rule` slices by path (its `matching` has a `/`), so a module's path is what it
/// cuts; otherwise it cuts namespaces and dotted module names.
pub fn by_path(rule: &SliceRule) -> bool {
    rule.matching()
        .is_some_and(|pattern| parse(pattern).is_ok_and(|a| a.separator == '/'))
}

/// The slice `name` (a module path, a .NET namespace or a dotted module name) falls in under
/// `rule`, exactly as [`evaluate`] assigns a member: `Ok(None)` when it falls in none, or when
/// types define the slices. `changelog` uses it to tell an edge between two slices
/// ([Wave 3, Step 13](../../../../docs/plans/implemented/0003-wave-3-operations-surface-inner-loop.md#23-steps-for-sub-wave-3c-presets-lifecycle-fields-snapshot-and-changelog)).
///
/// # Errors
/// [`ElementError::Pattern`] for a pattern `ArchUnitNET` would refuse, [`ElementError::Slice`]
/// for a name the pattern cannot cut.
pub fn slice_name(rule: &SliceRule, name: &str) -> Result<Option<String>, ElementError> {
    let Some(pattern) = rule.matching() else {
        return Ok(None);
    };
    let reading = Reading::new(pattern, &rule.name)?;
    let Some(parts) = reading.parts(Language::Typescript, name, name, &rule.name)? else {
        return Ok(None);
    };
    let parts = cut(rule, parts, reading.separator);
    let slice = named(rule.naming.as_deref(), &parts, &rule.name)?;
    Ok(takes_part(rule, &slice)?.then_some(slice))
}

/// The packages of what a dependency points at: a type's namespace, a module's namespaces.
fn is_in_packages(architecture: &Architecture<'_>, target: &str, patterns: &[String]) -> bool {
    let matches = |package: &str| patterns.iter().any(|p| crate::patterns::test(p, package));
    match architecture.module_rows.get(target) {
        Some(module) => module.namespaces.iter().flatten().any(|n| matches(n)),
        None => matches(&crate::plantuml::namespace_of(architecture, target)),
    }
}

/// The slice of each member, and the root that defines each slice.
struct Placed<'a> {
    slice_of: BTreeMap<&'a str, String>,
    roots: BTreeMap<String, Root<'a>>,
}

/// Slices by `matching`.
fn by_pattern<'a>(
    rule: &SliceRule,
    reading: &Reading,
    members: &[Member<'a>],
) -> Result<Placed<'a>, ElementError> {
    let mut slice_of = BTreeMap::new();
    let mut identities: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for member in members {
        let Some(parts) = reading.parts(member.language, member.text, member.key, &rule.name)?
        else {
            continue;
        };
        let parts = cut(rule, parts, reading.separator);
        let name = named(rule.naming.as_deref(), &parts, &rule.name)?;
        if !takes_part(rule, &name)? {
            continue;
        }
        if member.is_type && rule.graph.is_some() {
            return Err(ElementError::SliceGraph {
                rule: rule.name.clone(),
                object: member.key.to_owned(),
            });
        }
        let identity = identities
            .entry(name.clone())
            .or_insert_with(|| parts.clone());
        if *identity != parts {
            return Err(refuse(
                &rule.name,
                format!(
                    "`naming` gives the slices {identity:?} and {parts:?} one name, `{name}`; name every part that tells them apart"
                ),
            ));
        }
        slice_of.insert(member.key, name);
    }
    Ok(Placed {
        slice_of,
        roots: BTreeMap::new(),
    })
}

/// Slices by `definedBy`.
fn by_roots<'a>(
    evaluator: &Evaluator<'_, 'a>,
    rule: &SliceRule,
    members: &[Member<'a>],
) -> Result<Placed<'a>, ElementError> {
    let (found, names) = match &rule.by {
        SliceBy::Matching(_) => (Vec::new(), BTreeMap::new()),
        SliceBy::Annotation { annotation, name } => {
            let found = roots::annotated(evaluator, annotation)?;
            let architecture = evaluator.architecture();
            let names = roots::names(architecture, &rule.name, &found, annotation, name)?;
            (found, names)
        }
        SliceBy::RootClasses(selector) => {
            let found = roots::selected(evaluator, selector)?;
            let names = found
                .iter()
                .map(|root| {
                    let parts = [root.package.to_owned()];
                    named(rule.naming.as_deref(), &parts, &rule.name)
                        .map(|name| (root.ty.full_name.clone(), name))
                })
                .collect::<Result<_, _>>()?;
            (found, names)
        }
    };
    let mut by_name: BTreeMap<String, Root<'a>> = BTreeMap::new();
    for root in found {
        let Some(name) = names.get(&root.ty.full_name) else {
            continue;
        };
        if let Some(other) = by_name.get(name) {
            return Err(refuse(
                &rule.name,
                format!(
                    "`{}` and `{}` both define a slice named `{name}`; give each its own name",
                    other.ty.full_name, root.ty.full_name
                ),
            ));
        }
        by_name.insert(name.clone(), root);
    }
    let mut roots = BTreeMap::new();
    for (name, root) in by_name {
        if takes_part(rule, &name)? {
            roots.insert(name, root);
        }
    }
    let slice_of = members
        .iter()
        .filter(|m| m.is_type)
        .filter_map(|m| {
            roots
                .iter()
                .find(|(_, root)| root.holds(m.text, m.language))
                .map(|(name, _)| (m.key, name.clone()))
        })
        .collect();
    Ok(Placed { slice_of, roots })
}

/// Refuses a rule that reads the packages of modules of a language that has none.
fn check_packages(
    rule: &SliceRule,
    members: &[Member<'_>],
    placed: &Placed<'_>,
) -> Result<(), ElementError> {
    let reads = matches!(rule.considering, SliceScope::Packages(_))
        || rule.should.iter().any(|c| {
            matches!(
                c,
                SliceCondition::OnlyDependThrough(ExposedTypes::Packages(_))
            )
        });
    if !reads {
        return Ok(());
    }
    for member in members
        .iter()
        .filter(|m| placed.slice_of.contains_key(m.key))
    {
        if let Recorded::No(why) = records(member.language, ModuleProperty::Namespaces) {
            return Err(ElementError::Unanswerable {
                rule: rule.name.clone(),
                key: "packages".into(),
                language: member.language.as_str().to_owned(),
                why: why.to_owned(),
            });
        }
    }
    Ok(())
}

/// The dependencies of the sliced members.
#[derive(Default)]
struct Joined {
    /// Between two slices.
    edges: SliceEdges,
    /// On what is in no slice, when the rule judges it: `(slice, origin, target)`.
    outside: BTreeSet<(String, String, String)>,
    /// The `ignoreDependency` entries, by index, that took one out.
    ignored: BTreeSet<usize>,
}

fn join(
    architecture: &Architecture<'_>,
    rule: &SliceRule,
    members: &[Member<'_>],
    slice_of: &BTreeMap<&str, String>,
    index: &BTreeMap<&str, usize>,
) -> Result<Joined, ElementError> {
    let packages = match &rule.considering {
        SliceScope::Packages(identifiers) => {
            let identifiers = identifiers.as_slice().iter().map(String::as_str);
            checks::patterns(&rule.name, identifiers)?
        }
        SliceScope::Slices | SliceScope::All => Vec::new(),
    };
    let mut joined = Joined::default();
    for member in members {
        let Some(from) = slice_of.get(member.key) else {
            continue;
        };
        for target in &member.targets {
            let excepted: Vec<usize> = rule
                .ignore_dependency
                .iter()
                .enumerate()
                .filter(|(_, entry)| crate::graph::types::excepts(entry, member.key, target))
                .map(|(at, _)| at)
                .collect();
            if !excepted.is_empty() {
                joined.ignored.extend(excepted);
                continue;
            }
            match slice_of.get(target) {
                Some(to) if to == from => {}
                Some(to) => {
                    joined
                        .edges
                        .entry((index[from.as_str()], index[to.as_str()]))
                        .or_default()
                        .insert((member.key.to_owned(), (*target).to_owned()));
                }
                None if match &rule.considering {
                    SliceScope::Slices => false,
                    SliceScope::All => true,
                    SliceScope::Packages(_) => is_in_packages(architecture, target, &packages),
                } =>
                {
                    joined.outside.insert((
                        from.clone(),
                        member.key.to_owned(),
                        (*target).to_owned(),
                    ));
                }
                None => {}
            }
        }
    }
    Ok(joined)
}

/// The parts of `rule` that match nothing, by their place in it.
fn unmatched(
    rule: &SliceRule,
    slices: &BTreeMap<String, BTreeSet<String>>,
    ignored: &BTreeSet<usize>,
) -> Vec<String> {
    let mut found: Vec<String> = (0..rule.ignore_dependency.len())
        .filter(|at| !ignored.contains(at))
        .map(|at| format!("ignoreDependency[{at}]"))
        .collect();
    let named: BTreeSet<&String> = rule
        .should
        .iter()
        .filter_map(|condition| match condition {
            SliceCondition::RespectAllowedDependencies(AllowedSlices::Listed(allowed)) => {
                Some(allowed)
            }
            _ => None,
        })
        .flat_map(|allowed| {
            allowed
                .iter()
                .flat_map(|(k, v)| std::iter::once(k).chain(v))
        })
        .collect();
    found.extend(
        named
            .into_iter()
            .filter(|name| !slices.contains_key(*name))
            .map(|name| format!("respectAllowedDependencies.{name}")),
    );
    found
}

/// Evaluates one slice rule.
///
/// # Errors
/// [`ElementError::Pattern`] for a `matching` or `where` pattern `ArchUnitNET` would refuse,
/// [`ElementError::SliceDefinition`] for slices that cannot be told apart or named.
pub fn evaluate(
    architecture: &Architecture<'_>,
    rule: &SliceRule,
) -> Result<SliceOutcome, ElementError> {
    let evaluator = Evaluator::new(architecture, &rule.name);
    let view = rule.graph.as_ref().map(View::new);
    let (members, placed) = if let Some(pattern) = rule.matching() {
        let reading = Reading::new(pattern, &rule.name)?;
        let members = members(architecture, reading.separator, view.as_ref());
        let placed = by_pattern(rule, &reading, &members)?;
        (members, placed)
    } else {
        let members = members(architecture, '.', None);
        let placed = by_roots(&evaluator, rule, &members)?;
        (members, placed)
    };
    check_packages(rule, &members, &placed)?;
    let mut slices: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (member, slice) in &placed.slice_of {
        slices
            .entry(slice.clone())
            .or_default()
            .insert((*member).to_owned());
    }
    let names: Vec<&String> = slices.keys().collect();
    let index: BTreeMap<&str, usize> = names
        .iter()
        .enumerate()
        .map(|(i, n)| (n.as_str(), i))
        .collect();
    let joined = join(architecture, rule, &members, &placed.slice_of, &index)?;
    let checks = checks::resolve(&evaluator, rule, &placed.roots)?;
    let failures = checks::failures(
        architecture,
        &names,
        &joined.edges,
        &joined.outside,
        &checks,
    );
    let unmatched_ignores = match &view {
        Some(view) if !rule.allow_empty => {
            view.unmatched(architecture.modules.iter().flat_map(|m| {
                m.dependencies
                    .iter()
                    .map(|d| (m.source.as_str(), d.resolved.as_str()))
            }))
        }
        _ => Vec::new(),
    };
    Ok(SliceOutcome {
        rule: rule.name.clone(),
        unmatched_ignores,
        unmatched: if rule.allow_empty {
            Vec::new()
        } else {
            unmatched(rule, &slices, &joined.ignored)
        },
        vacuous: slices.is_empty() && !rule.allow_empty,
        slices,
        failures,
    })
}

#[cfg(test)]
mod tests {
    use super::checks::{Check, failures};
    use super::*;

    /// A .NET type in `S.A` and one referenced in `S.B`, a TypeScript type (which slices by its
    /// module, never by itself), and modules under `src/`: two local TypeScript ones, and one
    /// each that is core, unresolvable, not followable, .NET, or of no language.
    fn slicing_document() -> rb_model::GraphDocument {
        use rb_model::{GraphDocument, Language, Location, Module, TypeElement};
        let dotnet = || Location::in_file(Language::Dotnet, Some("a.cs".to_owned()));
        let mut own = TypeElement::new("S.A.X", "X", "class", dotnet());
        own.namespace = Some("S.A".to_owned());
        let mut referenced = TypeElement::new("S.B.Y", "Y", "class", dotnet());
        referenced.namespace = Some("S.B".to_owned());
        referenced.referenced = Some(true);
        let mut script = TypeElement::new(
            "src/a/x.ts#W",
            "W",
            "class",
            Location::in_file(Language::Typescript, Some("src/a/x.ts".to_owned())),
        );
        script.namespace = Some("S.A".to_owned());
        let module = |source: &str, language: Option<Language>| Module {
            language,
            ..Module::new(source)
        };
        let ts = Some(Language::Typescript);
        GraphDocument {
            modules: vec![
                module("src/a/x.ts", ts),
                module("src/b/y.ts", ts),
                Module {
                    core_module: Some(true),
                    ..module("src/core/fs.ts", ts)
                },
                Module {
                    could_not_resolve: Some(true),
                    ..module("src/gone/z.ts", ts)
                },
                Module {
                    followable: Some(false),
                    ..module("src/stop/z.ts", ts)
                },
                module("src/net/z.cs", Some(Language::Dotnet)),
                module("src/none/z.txt", None),
            ],
            code: Some(rb_model::CodeLayer {
                types: vec![own, referenced, script],
                ..rb_model::CodeLayer::default()
            }),
            ..GraphDocument::default()
        }
    }

    #[test]
    fn slices_hold_analysed_types_and_local_modules_only() {
        let document = slicing_document();
        let architecture = Architecture::new(&document);
        let mut keys: Vec<&str> = members(&architecture, '/', None)
            .iter()
            .map(|m| m.key)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["S.A.X", "src/a/x.ts", "src/b/y.ts"]);
    }

    fn slice_outcome(rule: &serde_json::Value) -> Result<SliceOutcome, Box<dyn std::error::Error>> {
        let document = slicing_document();
        let architecture = Architecture::new(&document);
        let rules = rb_config::elements::parse_slices(&serde_json::json!([rule]))?;
        Ok(evaluate(&architecture, &rules[0])?)
    }

    #[test]
    fn slicing_names_slices_as_matching_and_matching_with_packages_do() -> Result<(), ElementError>
    {
        let mut document = slicing_document();
        if let Some(code) = document.code.as_mut() {
            code.types[0].dependencies = vec![rb_model::ElementDependency {
                target: "S.B.Y".into(),
                kind: "field".into(),
                member: None,
                line: None,
                form: None,
            }];
        }
        let architecture = Architecture::new(&document);
        let plain = slicing(&architecture, "S.(*)", false, "r")?;
        assert_eq!(plain.asterisks, Some(1));
        assert_eq!(plain.separator, '.');
        assert_eq!(plain.namespace, None);
        assert_eq!(
            plain.slices,
            BTreeMap::from([("A".to_owned(), BTreeSet::from(["S.A.X".to_owned()]))])
        );
        assert_eq!(
            plain.texts,
            BTreeMap::from([("S.A.X".into(), "S.A".into())])
        );
        assert_eq!(
            plain.dependencies,
            BTreeMap::from([("S.A.X".into(), vec!["S.B.Y".to_owned()])])
        );
        let packages = slicing(&architecture, ".S.(*).(*)", true, "r")?;
        assert_eq!(packages.asterisks, Some(2));
        assert_eq!(packages.namespace.as_deref(), Some("S."));
        assert_eq!(packages.slices.keys().collect::<Vec<_>>(), ["S.A"]);
        let double = slicing(&architecture, "S.(**)", false, "r")?;
        assert_eq!(double.asterisks, None);
        let paths = slicing(&architecture, "src/(*)/", false, "r")?;
        assert_eq!(paths.separator, '/');
        assert_eq!(
            paths.slices.keys().collect::<Vec<_>>(),
            ["a/x.ts", "b/y.ts"]
        );
        assert_eq!(
            paths.texts.get("src/a/x.ts").map(String::as_str),
            Some("src/a/x.ts")
        );
        assert!(matches!(
            slicing(&architecture, "S.A", false, "r"),
            Err(ElementError::Pattern { rule, .. }) if rule == "r"
        ));
        assert!(matches!(
            slicing(&architecture, "S(**).A", false, "r"),
            Err(ElementError::Slice { object, .. }) if object == "S.A.X"
        ));
        Ok(())
    }

    #[test]
    fn a_name_is_sliced_as_evaluate_slices_a_member() -> Result<(), Box<dyn std::error::Error>> {
        let rules = rb_config::elements::parse_slices(&serde_json::json!([
            { "name": "features", "matching": "src/features/(**)//", "should": "beFreeOfCycles",
              "ignore": ["shared"] },
            { "name": "namespaces", "matching": "App.(*)", "segments": 1, "should": "beFreeOfCycles",
              "where": "^Orders$" },
            { "name": "bad", "matching": "App.X", "should": "beFreeOfCycles" },
            { "name": "bad-where", "matching": "App.(*)", "where": "(", "should": "beFreeOfCycles" },
        ]))?;
        let [features, namespaces, bad, bad_where] = rules.as_slice() else {
            return Err("four rules".into());
        };
        assert!(by_path(features));
        assert!(!by_path(namespaces));
        assert!(!by_path(bad), "an invalid pattern slices nothing");
        assert_eq!(
            slice_name(features, "src/features/billing/api/x.ts")?.as_deref(),
            Some("billing")
        );
        assert_eq!(
            slice_name(features, "src/features/shared/x.ts")?,
            None,
            "ignored"
        );
        assert_eq!(
            slice_name(features, "src/other/x.ts")?,
            None,
            "outside the prefix"
        );
        assert_eq!(
            slice_name(namespaces, "App.Orders.Api")?.as_deref(),
            Some("Orders")
        );
        assert_eq!(slice_name(namespaces, "App.Billing.Api")?, None, "where");
        assert!(matches!(
            slice_name(bad, "App.X"),
            Err(ElementError::Pattern { .. })
        ));
        assert!(matches!(
            slice_name(bad_where, "App.Orders"),
            Err(ElementError::Pattern { .. })
        ));
        Ok(())
    }

    #[test]
    fn where_keeps_only_the_slices_it_matches() -> Result<(), Box<dyn std::error::Error>> {
        let outcome = slice_outcome(&serde_json::json!({ "name": "s", "matching": "src/(*)/",
            "where": "^a/", "should": "beFreeOfCycles" }))?;
        assert_eq!(outcome.slices.keys().collect::<Vec<_>>(), ["a/x.ts"]);
        Ok(())
    }

    #[test]
    fn an_empty_selection_is_vacuous_unless_allowed() -> Result<(), Box<dyn std::error::Error>> {
        let rule = |allow: bool| {
            serde_json::json!({ "name": "s", "matching": "lib/(*)/", "allowEmpty": allow,
                "should": "beFreeOfCycles" })
        };
        let empty = slice_outcome(&rule(false))?;
        assert!(empty.slices.is_empty() && empty.vacuous);
        let allowed = slice_outcome(&rule(true))?;
        assert!(allowed.slices.is_empty() && !allowed.vacuous);
        let filled = slice_outcome(&serde_json::json!({ "name": "s", "matching": "src/(*)/",
            "should": "beFreeOfCycles" }))?;
        assert!(!filled.slices.is_empty() && !filled.vacuous);
        Ok(())
    }

    #[test]
    fn single_and_double_asterisks_name_slices_as_archunitnet_does() -> Result<(), String> {
        let slice =
            |a: &Assignment, ns: &str| a.slice(ns).map_err(|()| format!("{ns}: unassignable"));
        let single = parse("TestAssembly.Slices.(*)")?;
        assert_eq!(single.pattern, "TestAssembly.Slices.(**).");
        assert_eq!(
            slice(&single, "TestAssembly.Slices.Slice1")?,
            Some("Slice1".into())
        );
        assert_eq!(
            slice(&single, "TestAssembly.Slices.Slice3.Group1")?,
            Some("Slice3.Group1".into()),
            "(*) keeps the whole remainder, as (**) does"
        );
        assert_eq!(slice(&single, "TestAssembly.Slices")?, None);
        assert_eq!(slice(&single, "Other.Slices.Slice1")?, None);
        let double = parse("TestAssembly.Slices.(**)")?;
        assert_eq!(
            slice(&double, "TestAssembly.Slices.Slice3.Group1")?,
            Some("Slice3.Group1".into())
        );
        let first = parse("TestAssembly.Slices.(**)..")?;
        assert_eq!(
            slice(&first, "TestAssembly.Slices.Slice3.Group1")?,
            Some("Slice3".into())
        );
        assert_eq!(
            slice(&first, "TestAssembly.Slices.Slice3")?,
            None,
            "no segment after"
        );
        let middle = parse("App.(**).Service")?;
        assert_eq!(slice(&middle, "App.Orders.Service")?, Some("Orders".into()));
        assert_eq!(slice(&middle, "App.Orders.Other")?, None);
        let anywhere = parse(".Slices.(**)")?;
        assert_eq!(slice(&anywhere, "Deep.Down.Slices.X")?, Some("X".into()));
        assert_eq!(slice(&anywhere, "Deep.Down.X")?, None);
        let paths = parse("src/features/(**)//")?;
        assert_eq!(paths.separator, '/');
        assert_eq!(
            slice(&paths, "src/features/cart/index.ts")?,
            Some("cart".into())
        );
        let everything = parse("(**)")?;
        assert_eq!(slice(&everything, "A.B")?, Some("A.B".into()));
        // `ABC` starts with `AB` and ends with `BC`, but `C`, what follows the prefix, holds no
        // `BC` to cut at.
        let unclear = parse("AB(**)BC")?;
        assert_eq!(unclear.slice("ABC"), Err(()));
        for bad in ["App.X", "App.(*).(**)", "A.(**).(**)"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        Ok(())
    }

    /// The recursive Tarjan the iterative one replaced: the oracle for its output order.
    fn components_recursive(
        graph: &BTreeMap<usize, BTreeSet<usize>>,
        count: usize,
    ) -> Vec<Vec<usize>> {
        struct State<'g> {
            graph: &'g BTreeMap<usize, BTreeSet<usize>>,
            index: usize,
            indexes: Vec<Option<usize>>,
            low: Vec<usize>,
            stack: Vec<usize>,
            on_stack: Vec<bool>,
            found: Vec<Vec<usize>>,
        }
        fn visit(s: &mut State<'_>, v: usize) {
            s.indexes[v] = Some(s.index);
            s.low[v] = s.index;
            s.index += 1;
            s.stack.push(v);
            s.on_stack[v] = true;
            let next: Vec<usize> = s.graph.get(&v).into_iter().flatten().copied().collect();
            for w in next {
                match s.indexes[w] {
                    None => {
                        visit(s, w);
                        s.low[v] = s.low[v].min(s.low[w]);
                    }
                    Some(i) if s.on_stack[w] => s.low[v] = s.low[v].min(i),
                    Some(_) => {}
                }
            }
            if Some(s.low[v]) == s.indexes[v] {
                let mut component = Vec::new();
                while let Some(w) = s.stack.pop() {
                    s.on_stack[w] = false;
                    component.push(w);
                    if w == v {
                        break;
                    }
                }
                component.sort_unstable();
                s.found.push(component);
            }
        }
        let mut state = State {
            graph,
            index: 0,
            indexes: vec![None; count],
            low: vec![0; count],
            stack: Vec::new(),
            on_stack: vec![false; count],
            found: Vec::new(),
        };
        for v in 0..count {
            if state.indexes[v].is_none() {
                visit(&mut state, v);
            }
        }
        state.found
    }

    /// The scans the grouped passes replaced: every edge per slice, every edge per cycle.
    fn failures_by_scan(
        names: &[&String],
        edges: &SliceEdges,
        checks: &[Check],
    ) -> Vec<SliceFailure> {
        let mut failures = Vec::new();
        for check in checks {
            match check {
                Check::NotDependOnEachOther => {
                    for (i, name) in names.iter().enumerate() {
                        let behind: BTreeSet<(String, String)> = edges
                            .iter()
                            .filter(|((from, _), _)| *from == i)
                            .flat_map(|(_, e)| e.iter().cloned())
                            .collect();
                        if !behind.is_empty() {
                            failures.push(SliceFailure {
                                condition: "notDependOnEachOther",
                                slices: vec![(*name).clone()],
                                edges: behind.into_iter().collect(),
                            });
                        }
                    }
                }
                Check::BeFreeOfCycles => {
                    let mut graph: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
                    for (from, to) in edges.keys() {
                        graph.entry(*from).or_default().insert(*to);
                    }
                    for component in components_recursive(&graph, names.len()) {
                        if component.len() < 2 {
                            continue;
                        }
                        let members: BTreeSet<usize> = component.iter().copied().collect();
                        let behind: BTreeSet<(String, String)> = edges
                            .iter()
                            .filter(|((from, to), _)| {
                                members.contains(from) && members.contains(to)
                            })
                            .flat_map(|(_, e)| e.iter().cloned())
                            .collect();
                        failures.push(SliceFailure {
                            condition: "beFreeOfCycles",
                            slices: component.iter().map(|i| names[*i].clone()).collect(),
                            edges: behind.into_iter().collect(),
                        });
                    }
                }
                Check::Allowed(_) | Check::Exposed(_) => {}
            }
        }
        failures.sort_by(|a, b| {
            (&a.slices, a.condition == "beFreeOfCycles")
                .cmp(&(&b.slices, b.condition == "beFreeOfCycles"))
        });
        failures
    }

    proptest::proptest! {
        #[test]
        fn iterative_tarjan_and_grouped_edges_agree_with_the_recursive_scans(
            count in 1usize..9,
            raw in proptest::collection::vec((0usize..9, 0usize..9, 0u8..3), 0..30),
        ) {
            let names: Vec<String> = (0..count).map(|i| format!("s{i}")).collect();
            let refs: Vec<&String> = names.iter().collect();
            let mut edges: SliceEdges = BTreeMap::new();
            let mut graph: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
            for (from, to, n) in raw {
                let (from, to) = (from % count, to % count);
                graph.entry(from).or_default().insert(to);
                if from != to {
                    edges
                        .entry((from, to))
                        .or_default()
                        .insert((format!("m{from}.{n}"), format!("m{to}.{n}")));
                }
            }
            proptest::prop_assert_eq!(components(&graph, count), components_recursive(&graph, count));
            let nothing = rb_model::GraphDocument::default();
            let both = [Check::NotDependOnEachOther, Check::BeFreeOfCycles];
            proptest::prop_assert_eq!(
                failures(&Architecture::new(&nothing), &refs, &edges, &BTreeSet::new(), &both),
                failures_by_scan(&refs, &edges, &both)
            );
        }
    }

    /// Failures of the same slices come in the vocabulary's order, however the rule lists them.
    #[test]
    fn the_conditions_of_the_same_slices_have_one_order() {
        let names = ["a".to_owned(), "b".to_owned()];
        let refs: Vec<&String> = names.iter().collect();
        let behind = |from: &str, to: &str| BTreeSet::from([(from.to_owned(), to.to_owned())]);
        let edges: SliceEdges =
            BTreeMap::from([((0, 1), behind("x", "y")), ((1, 0), behind("y", "x"))]);
        let nothing = rb_model::GraphDocument::default();
        let mut checks = vec![
            Check::Exposed(super::checks::Exposed::Packages(Vec::new())),
            Check::Allowed(BTreeMap::new()),
            Check::BeFreeOfCycles,
        ];
        for _ in 0..checks.len() {
            let found = failures(
                &Architecture::new(&nothing),
                &refs,
                &edges,
                &BTreeSet::new(),
                &checks,
            );
            let of_both: Vec<&str> = found
                .iter()
                .filter(|f| f.slices == names)
                .map(|f| f.condition)
                .collect();
            assert_eq!(
                of_both,
                [
                    "beFreeOfCycles",
                    "respectAllowedDependencies",
                    "onlyDependThrough"
                ]
            );
            checks.rotate_left(1);
        }
    }

    /// Runs `f` on a thread with a 2 MiB stack, the size a spawned thread gets by default.
    fn on_small_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        std::thread::Builder::new()
            .stack_size(2 * 1024 * 1024)
            .spawn(f)
            .ok()?
            .join()
            .ok()
    }

    #[test]
    fn a_cycle_through_a_hundred_thousand_slices_does_not_exhaust_the_stack() {
        const N: usize = 100_000;
        let found = on_small_stack(|| {
            let graph: BTreeMap<usize, BTreeSet<usize>> =
                (0..N).map(|i| (i, BTreeSet::from([(i + 1) % N]))).collect();
            components(&graph, N)
        });
        let found = found.unwrap_or_default();
        assert_eq!(found.len(), 1, "one component");
        assert_eq!(found[0].len(), N);
        assert_eq!(found[0].first(), Some(&0));
        assert_eq!(found[0].last(), Some(&(N - 1)));
    }

    #[test]
    fn a_hundred_thousand_module_import_cycle_is_one_failing_cycle() {
        const N: usize = 100_000;
        let outcome = on_small_stack(|| {
            let modules: Vec<rb_model::Module> = (0..N)
                .map(|i| {
                    let mut m = rb_model::Module::new(format!("src/m{i}.ts"));
                    m.language = Some(Language::Typescript);
                    m.dependencies = vec![rb_model::Dependency::new(
                        "x",
                        format!("src/m{}.ts", (i + 1) % N),
                        rb_model::ModuleSystem::Es6,
                    )];
                    m
                })
                .collect();
            let document = rb_model::GraphDocument {
                modules,
                ..rb_model::GraphDocument::default()
            };
            let architecture = Architecture::new(&document);
            let rule = rb_config::elements::parse_slices(&serde_json::json!([
                { "name": "s", "matching": "src/(**)", "should": "beFreeOfCycles" }
            ]))
            .ok()?
            .pop()?;
            evaluate(&architecture, &rule).ok().map(|o| {
                (
                    o.slices.len(),
                    o.failures.len(),
                    o.failures.first().map(|f| f.slices.len()),
                )
            })
        });
        assert_eq!(outcome.flatten(), Some((N, 1, Some(N))));
    }

    #[test]
    fn tarjan_finds_the_cycles() {
        let graph: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::from([
            (0, BTreeSet::from([1])),
            (1, BTreeSet::from([0, 2])),
            (2, BTreeSet::from([3])),
            (3, BTreeSet::from([2])),
        ]);
        let mut found: Vec<Vec<usize>> = components(&graph, 5)
            .into_iter()
            .filter(|c| c.len() > 1)
            .collect();
        found.sort();
        assert_eq!(found, [vec![0, 1], vec![2, 3]]);
    }
}
