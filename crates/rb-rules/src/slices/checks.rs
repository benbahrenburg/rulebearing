//! What is required of the slices: each condition's failures over the slice graph.
//!
//! - Decision: [ADR-0087](../../../../docs/adr/0087-layers-by-name-and-a-graph-narrowed-by-type.md)
//! - Plan: [0006, Step 6](../../../../docs/plans/pending/0006-java-archunit.md#step-6-layered-onion-modules-plantuml-considering-the-coding-rules-preset-6c)
//! - Coverage: [`ArchUnit` 1.5.1 coverage tab](../../../../docs/artifacts/archunit-1.5.1-coverage.md)
//! - Requirements: [FR-RULE-04](../../../../docs/prd.md#fr-rule-04), [FR-RULE-12](../../../../docs/prd.md#fr-rule-12)
//! - Specification: `SliceRule` and `ModulesShouldInternal` in `ArchUnit` 1.5.1

use std::collections::{BTreeMap, BTreeSet};

use rb_config::elements::{SliceCondition, SliceRule};
use rb_config::slices::{AllowedSlices, ExposedTypes, SliceBy};

use super::roots::{self, Root};
use super::{SliceFailure, components};
use crate::elements::{Architecture, ElementError, Evaluator, Keys};

/// The slice edges with the member edges behind them, by `(from slice, to slice)` index.
pub(super) type SliceEdges = BTreeMap<(usize, usize), BTreeSet<(String, String)>>;

/// What a slice lets the others use, resolved.
#[derive(Debug, Clone)]
pub(super) enum Exposed {
    /// These types.
    Types(Keys),
    /// The types in packages one of these patterns matches.
    Packages(Vec<String>),
    /// The same, by target slice.
    PackagesOf(BTreeMap<String, Vec<String>>),
}

/// One condition, resolved against the run.
#[derive(Debug, Clone)]
pub(super) enum Check {
    NotDependOnEachOther,
    BeFreeOfCycles,
    /// The slices each may depend on.
    Allowed(BTreeMap<String, BTreeSet<String>>),
    Exposed(Exposed),
}

/// The regular expressions of package identifiers.
pub(super) fn patterns<'i>(
    rule: &str,
    identifiers: impl IntoIterator<Item = &'i str>,
) -> Result<Vec<String>, ElementError> {
    identifiers
        .into_iter()
        .map(|identifier| {
            rb_model::package_identifier::to_regex(identifier)
                .map_err(|e| roots::refuse(rule, e.to_string()))
        })
        .collect()
}

/// Resolves the conditions of `rule`. `roots` are the slices of `definedBy`, by name.
pub(super) fn resolve(
    evaluator: &Evaluator<'_, '_>,
    rule: &SliceRule,
    roots: &BTreeMap<String, Root<'_>>,
) -> Result<Vec<Check>, ElementError> {
    let architecture = evaluator.architecture();
    // The configuration refuses a condition that reads an element without an annotation.
    let listed = |element: &str| -> Result<BTreeMap<String, Vec<&str>>, ElementError> {
        let SliceBy::Annotation { annotation, .. } = &rule.by else {
            return Ok(BTreeMap::new());
        };
        roots
            .iter()
            .map(|(name, root)| {
                roots::element(architecture, &rule.name, root.ty, annotation, element)
                    .map(|values| (name.clone(), values))
            })
            .collect()
    };
    let owned = |names: Vec<&str>| names.into_iter().map(str::to_owned).collect();
    rule.should
        .iter()
        .map(|condition| {
            Ok(match condition {
                SliceCondition::NotDependOnEachOther => Check::NotDependOnEachOther,
                SliceCondition::BeFreeOfCycles => Check::BeFreeOfCycles,
                SliceCondition::RespectAllowedDependencies(AllowedSlices::Listed(allowed)) => {
                    Check::Allowed(
                        allowed
                            .iter()
                            .map(|(slice, to)| (slice.clone(), to.iter().cloned().collect()))
                            .collect(),
                    )
                }
                SliceCondition::RespectAllowedDependencies(AllowedSlices::FromAnnotation(
                    element,
                )) => Check::Allowed(
                    listed(element)?
                        .into_iter()
                        .map(|(slice, to)| (slice, owned(to)))
                        .collect(),
                ),
                SliceCondition::OnlyDependThrough(ExposedTypes::Types(types)) => {
                    Check::Exposed(Exposed::Types(evaluator.resolve(types)?))
                }
                SliceCondition::OnlyDependThrough(ExposedTypes::Packages(identifiers)) => {
                    Check::Exposed(Exposed::Packages(patterns(
                        &rule.name,
                        identifiers.as_slice().iter().map(String::as_str),
                    )?))
                }
                SliceCondition::OnlyDependThrough(ExposedTypes::FromAnnotation(element)) => {
                    let by_slice = listed(element)?
                        .into_iter()
                        .map(|(slice, packages)| Ok((slice, patterns(&rule.name, packages)?)))
                        .collect::<Result<_, ElementError>>()?;
                    Check::Exposed(Exposed::PackagesOf(by_slice))
                }
            })
        })
        .collect()
}

/// Whether `target`, in `slice`, is exposed.
fn is_exposed(
    architecture: &Architecture<'_>,
    exposed: &Exposed,
    slice: &str,
    target: &str,
) -> bool {
    let patterns = match exposed {
        Exposed::Types(types) => return types.contains(target),
        Exposed::Packages(patterns) => patterns.as_slice(),
        Exposed::PackagesOf(by_slice) => by_slice.get(slice).map(Vec::as_slice).unwrap_or_default(),
    };
    super::is_in_packages(architecture, target, patterns)
}

/// One failure for each slice with an outgoing edge, its edges read with one range of the
/// ordered map.
fn apart(names: &[&String], edges: &SliceEdges, out: &mut Vec<SliceFailure>) {
    for (i, name) in names.iter().enumerate() {
        let behind: BTreeSet<(String, String)> = edges
            .range((i, 0)..=(i, usize::MAX))
            .flat_map(|(_, e)| e.iter().cloned())
            .collect();
        if !behind.is_empty() {
            out.push(SliceFailure {
                condition: SliceCondition::NotDependOnEachOther.key(),
                slices: vec![(*name).clone()],
                edges: behind.into_iter().collect(),
            });
        }
    }
}

/// One failure for each strongly connected component of two or more slices, the edges grouped
/// by component in one pass.
fn cycles(names: &[&String], edges: &SliceEdges, out: &mut Vec<SliceFailure>) {
    let mut graph: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for (from, to) in edges.keys() {
        graph.entry(*from).or_default().insert(*to);
    }
    let cycles: Vec<Vec<usize>> = components(&graph, names.len())
        .into_iter()
        .filter(|c| c.len() >= 2)
        .collect();
    let mut group = vec![None; names.len()];
    for (at, component) in cycles.iter().enumerate() {
        for &slice in component {
            group[slice] = Some(at);
        }
    }
    let mut behind: Vec<BTreeSet<(String, String)>> = vec![BTreeSet::new(); cycles.len()];
    for ((from, to), e) in edges {
        let (Some(Some(a)), Some(Some(b))) = (group.get(*from), group.get(*to)) else {
            continue;
        };
        if a == b {
            behind[*a].extend(e.iter().cloned());
        }
    }
    for (component, behind) in cycles.iter().zip(behind) {
        out.push(SliceFailure {
            condition: SliceCondition::BeFreeOfCycles.key(),
            slices: component.iter().map(|i| names[*i].clone()).collect(),
            edges: behind.into_iter().collect(),
        });
    }
}

/// Each condition's failures over the slice graph, sorted by slices, then condition. `outside`
/// is every judged dependency on what is in no slice, as `(slice, origin, target)`.
pub(super) fn failures(
    architecture: &Architecture<'_>,
    names: &[&String],
    edges: &SliceEdges,
    outside: &BTreeSet<(String, String, String)>,
    checks: &[Check],
) -> Vec<SliceFailure> {
    let mut failures = Vec::new();
    for check in checks {
        match check {
            Check::NotDependOnEachOther => apart(names, edges, &mut failures),
            Check::BeFreeOfCycles => cycles(names, edges, &mut failures),
            Check::Allowed(allowed) => {
                let mut fail = |from: &String, to: &String, edges: Vec<(String, String)>| {
                    failures.push(SliceFailure {
                        condition: "respectAllowedDependencies",
                        slices: vec![from.clone(), to.clone()],
                        edges,
                    });
                };
                for ((from, to), behind) in edges {
                    let (from, to) = (names[*from], names[*to]);
                    if !allowed.get(from).is_some_and(|a| a.contains(to)) {
                        fail(from, to, behind.iter().cloned().collect());
                    }
                }
                let mut by_target: BTreeMap<(&String, &String), Vec<(String, String)>> =
                    BTreeMap::new();
                for (slice, origin, target) in outside {
                    by_target
                        .entry((slice, target))
                        .or_default()
                        .push((origin.clone(), target.clone()));
                }
                for ((slice, target), behind) in by_target {
                    fail(slice, target, behind);
                }
            }
            Check::Exposed(exposed) => {
                for ((from, to), behind) in edges {
                    let (from, to) = (names[*from], names[*to]);
                    let hidden: Vec<(String, String)> = behind
                        .iter()
                        .filter(|(_, target)| !is_exposed(architecture, exposed, to, target))
                        .cloned()
                        .collect();
                    if !hidden.is_empty() {
                        failures.push(SliceFailure {
                            condition: "onlyDependThrough",
                            slices: vec![from.clone(), to.clone()],
                            edges: hidden,
                        });
                    }
                }
            }
        }
    }
    failures.sort_by(|a, b| (&a.slices, rank(a.condition)).cmp(&(&b.slices, rank(b.condition))));
    failures
}

/// The order of the conditions among failures of the same slices. `notDependOnEachOther` names one
/// slice where every other condition names two or more, so it is never among them.
fn rank(condition: &str) -> u8 {
    match condition {
        "beFreeOfCycles" => 0,
        "respectAllowedDependencies" => 1,
        _ => 2,
    }
}
