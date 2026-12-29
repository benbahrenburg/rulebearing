//! Slices of `definedBy`: a root type puts its package, and every package below it, in a slice.
//!
//! - Decision: [ADR-0087](../../../../docs/adr/0087-layers-by-name-and-a-graph-narrowed-by-type.md)
//! - Plan: [0006, Step 6](../../../../docs/plans/pending/0006-java-archunit.md#step-6-layered-onion-modules-plantuml-considering-the-coding-rules-preset-6c)
//! - Coverage: [`ArchUnit` 1.5.1 coverage tab](../../../../docs/artifacts/archunit-1.5.1-coverage.md)
//! - Requirement: [FR-RULE-12](../../../../docs/prd.md#fr-rule-12)
//! - Specification: `ArchModules.defineByRootClasses` and `defineByAnnotation` in `ArchUnit` 1.5.1
//!
//! An element of the annotation is read as it is written on the root type. One that is left at
//! its default is not in a class file's annotation, so a list reads as empty and a missing name
//! is an error.

use std::collections::BTreeMap;

use rb_config::capability::{SliceUnit, slice_unit};
use rb_config::elements::{Objects, Selector};
use rb_model::{Language, TypeElement};

use crate::elements::{Architecture, ElementError, Evaluator, Object};

/// The root of one slice.
#[derive(Debug, Clone)]
pub(super) struct Root<'a> {
    pub ty: &'a TypeElement,
    pub package: &'a str,
}

impl Root<'_> {
    /// Whether `package`, of `language`, is the root's or below it.
    pub(super) fn holds(&self, package: &str, language: Language) -> bool {
        language == self.ty.location.language
            && package.strip_prefix(self.package).is_some_and(|rest| {
                rest.is_empty() || (rest.starts_with('.') && !self.package.is_empty())
            })
    }
}

pub(super) fn refuse(rule: &str, message: String) -> ElementError {
    ElementError::SliceDefinition {
        rule: rule.to_owned(),
        message,
    }
}

/// The roots among `types`, each with its package; two that would share a package are refused.
fn roots<'a>(rule: &str, types: Vec<&'a TypeElement>) -> Result<Vec<Root<'a>>, ElementError> {
    let mut roots: Vec<Root<'a>> = Vec::with_capacity(types.len());
    for ty in types {
        let language = ty.location.language;
        if slice_unit(language) != SliceUnit::Types {
            return Err(ElementError::Unanswerable {
                rule: rule.to_owned(),
                key: "definedBy".into(),
                language: language.as_str().to_owned(),
                why: format!(
                    "`{}` is in no package that could hold the types of a slice",
                    ty.full_name
                ),
            });
        }
        let root = Root {
            ty,
            package: ty.namespace.as_deref().unwrap_or_default(),
        };
        if let Some(other) = roots.iter().find(|r| {
            r.holds(root.package, language) || root.holds(r.package, r.ty.location.language)
        }) {
            return Err(refuse(
                rule,
                format!(
                    "`{}` and `{}` both define a slice, which would overlap in `{}` and `{}`; keep one root for a package and those below it",
                    other.ty.full_name, ty.full_name, other.package, root.package
                ),
            ));
        }
        roots.push(root);
    }
    Ok(roots)
}

/// The types `selector` selects as roots.
pub(super) fn selected<'a>(
    evaluator: &Evaluator<'_, 'a>,
    selector: &Selector,
) -> Result<Vec<Root<'a>>, ElementError> {
    let rule = evaluator.rule();
    let types = evaluator
        .select(selector)?
        .into_iter()
        .map(|object| match object {
            Object::Type(ty) => Ok(ty),
            other => Err(refuse(
                rule,
                format!(
                    "`definedBy.rootClasses` selects `{}`, which is no type; select a kind of type",
                    other.key()
                ),
            )),
        })
        .collect::<Result<Vec<_>, _>>()?;
    roots(rule, types)
}

/// The analysed types with the annotation `name`, as roots.
pub(super) fn annotated<'a>(
    evaluator: &Evaluator<'_, 'a>,
    annotation: &str,
) -> Result<Vec<Root<'a>>, ElementError> {
    // The annotation must exist, or a misspelled one would define no slice at all.
    evaluator.resolve(&Objects::Names(vec![annotation.to_owned()]))?;
    let architecture = evaluator.architecture();
    let types = architecture
        .types
        .values()
        .filter(|t| t.referenced != Some(true))
        .filter(|t| {
            architecture
                .attributes_of
                .get(t.full_name.as_str())
                .is_some_and(|all| all.iter().any(|a| a.attribute_type == annotation))
        })
        .copied()
        .collect();
    roots(evaluator.rule(), types)
}

/// The values of the element `element` of `annotation` on `ty`, as written there.
///
/// # Errors
/// When the annotation's own code is analysed and declares no such element, or its values could
/// not be decoded.
pub(super) fn element<'a>(
    architecture: &Architecture<'a>,
    rule: &str,
    ty: &TypeElement,
    annotation: &str,
    element: &str,
) -> Result<Vec<&'a str>, ElementError> {
    if architecture
        .types
        .get(annotation)
        .is_some_and(|t| t.referenced != Some(true))
        && !architecture
            .members_of
            .get(annotation)
            .is_some_and(|members| members.iter().any(|m| m.name == element))
    {
        return Err(refuse(
            rule,
            format!("`{annotation}` declares no element `{element}`"),
        ));
    }
    let mut values = Vec::new();
    for attribute in architecture
        .attributes_of
        .get(ty.full_name.as_str())
        .into_iter()
        .flatten()
        .filter(|a| a.attribute_type == annotation)
    {
        if attribute.arguments_unknown {
            return Err(ElementError::UndecodableArguments {
                rule: rule.to_owned(),
                key: format!("definedBy.annotation.{element}"),
                attribute: annotation.to_owned(),
                target: ty.full_name.clone(),
            });
        }
        values.extend(
            attribute
                .named_arguments
                .iter()
                .filter(|a| a.name == element)
                .map(|a| a.value.as_str()),
        );
    }
    Ok(values)
}

/// The name of each root's slice, from the element `name` of `annotation`.
pub(super) fn names(
    architecture: &Architecture<'_>,
    rule: &str,
    roots: &[Root<'_>],
    annotation: &str,
    name: &str,
) -> Result<BTreeMap<String, String>, ElementError> {
    roots
        .iter()
        .map(|root| {
            match element(architecture, rule, root.ty, annotation, name)?[..] {
                [one] if !one.is_empty() => Ok((root.ty.full_name.clone(), one.to_owned())),
                ref other => Err(refuse(
                    rule,
                    format!(
                        "`{annotation}` on `{}` gives {} for `{name}`, which names the slice; write one text there, or name another element in `definedBy.name`",
                        root.ty.full_name,
                        if other.is_empty() { "nothing".to_owned() } else { format!("{other:?}") }
                    ),
                )),
            }
        })
        .collect()
}
