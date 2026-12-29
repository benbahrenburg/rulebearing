//! The `onion` shorthand, which is named layers with the constraints of an onion architecture.
//!
//! - Plan: [0006, Step 6](../../../../docs/plans/pending/0006-java-archunit.md#step-6-layered-onion-modules-plantuml-considering-the-coding-rules-preset-6c)
//! - Decision: [ADR-0087](../../../../docs/adr/0087-layers-by-name-and-a-graph-narrowed-by-type.md)
//! - Requirement: [FR-RULE-12](../../../../docs/prd.md#fr-rule-12)
//! - Specification: `ArchUnit` 1.5.1 `library/Architectures.java` (`OnionArchitecture`)
//!
//! | Ring | May be accessed by |
//! | --- | --- |
//! | `domainModels` | every other ring |
//! | `domainServices` | the application services and the adapters |
//! | `applicationServices` | the adapters |
//! | `adapter-<name>` | nothing |
//!
//! A ring that is not written takes no part. `ArchUnit` fails such an onion for the empty ring
//! unless `withOptionalLayers(true)`, which says no more than leaving the key out does.

use crate::ConfigError;
use crate::model::{Considering, LayerEntry, LayersShorthand, NamedLayer, OnionShorthand, Ring};

/// The named layers an `onion` entry stands for.
///
/// # Errors
/// [`ConfigError::Invalid`] when no ring is written.
pub fn layers(entry: &OnionShorthand) -> Result<LayersShorthand, ConfigError> {
    let rings = [
        ("domainModels", &entry.domain_models),
        ("domainServices", &entry.domain_services),
        ("applicationServices", &entry.application_services),
    ];
    let mut written: Vec<(String, &Ring)> = rings
        .into_iter()
        .filter_map(|(name, ring)| ring.as_ref().map(|r| (name.to_owned(), r)))
        .collect();
    let first_adapter = written.len();
    written.extend(
        entry
            .adapters
            .iter()
            .map(|(name, ring)| (format!("adapter-{name}"), ring)),
    );
    if written.is_empty() {
        return Err(ConfigError::Invalid(format!(
            "rules.onion[{}]: name at least one of domainModels, domainServices, applicationServices and adapters",
            entry.name
        )));
    }
    let names: Vec<String> = written.iter().map(|(name, _)| name.clone()).collect();
    let layers = written
        .iter()
        .enumerate()
        .map(|(at, (name, ring))| {
            // The rings further out; an adapter is open to none.
            let outer = names.get(at + 1..).unwrap_or_default();
            let open_to = if at < first_adapter { outer } else { &[] };
            let (package, packages) = match ring {
                Ring::Package(by) => (Some(by.package.clone()), None),
                Ring::Packages(patterns) => (None, Some(patterns.clone())),
            };
            LayerEntry::Named(Box::new(NamedLayer {
                name: name.clone(),
                package,
                packages,
                optional: entry.optional,
                may_only_be_accessed_by_layers: Some(open_to.to_vec()),
                ..NamedLayer::default()
            }))
        })
        .collect();
    Ok(LayersShorthand {
        name: entry.name.clone(),
        comment: entry.comment.clone(),
        fix: entry.fix.clone(),
        severity: entry.severity,
        layers,
        language: entry.language.clone(),
        considering: Some(entry.considering.clone().unwrap_or(Considering::All)),
        ignore_dependency: entry.ignore_dependency.clone(),
        complete: entry.complete,
        complete_ignoring: entry.complete_ignoring.clone(),
        priority: entry.priority,
        since: entry.since.clone(),
        deprecated: entry.deprecated.clone(),
        replaced_by: entry.replaced_by.clone(),
        ..LayersShorthand::default()
    })
}
