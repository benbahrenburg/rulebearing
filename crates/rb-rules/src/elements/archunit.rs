//! What each predicate and condition means that `ArchUnit` 1.5.1 has and `ArchUnitNET` has not.
//!
//! - Plan: [0006, Step 5](../../../../docs/plans/pending/0006-java-archunit.md#step-5-archunits-additions-to-the-element-vocabulary-6c)
//! - Decision: [ADR-0043](../../../../docs/adr/0043-archunit-vocabulary-in-the-graph-and-the-rules.md)
//! - Requirement: [FR-RULE-11](../../../../docs/prd.md#fr-rule-11)
//! - Specification: `ArchUnit` 1.5.1 `ArchConditions`, `ArchPredicates`, `JavaClass.Predicates`,
//!   `TransitiveDependencyCondition`, `DependencyRules` and `ProxyRules`
//!
//! | Key | What is judged |
//! | --- | --- |
//! | `accessAny`, `onlyAccess` | calls, method references and field accesses; with `kind: field` the field accesses alone |
//! | `callAny`, `onlyCall`, `onlyBeCalledBy` | calls alone |
//! | `accessedBy`, `onlyBeAccessedBy` | accesses that reach a member the object declares or is |
//! | `onlyHaveDependents` | the types (or modules) whose dependencies name the object |
//! | `transitivelyDependOn` | paths that leave the rule's selection: what is selected is not a way there |
//!
//! `have only …` conditions hold for a type that has none.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use rb_config::capability::{PackageUnit, judges_outside_the_run, package_unit};
use rb_config::elements::{AccessMode, Concept, Kind, Objects, Operand, Test};
use rb_model::{MemberElement, TypeElement};

use super::uses::{How, Use, generic_definition};
use super::{ElementError, Evaluator, Keys, Object, operand_keys};

/// Whether a member is a static initialiser: Java's, or a .NET static constructor.
fn is_static_initializer(m: &MemberElement) -> bool {
    m.kind == "staticInitializer" || (m.kind == "constructor" && m.name.starts_with(".cctor"))
}

/// Whether a member is a constructor of instances.
fn is_constructor(m: &MemberElement) -> bool {
    m.kind == "constructor" && !is_static_initializer(m)
}

/// Whether a member is a method, a constructor or a static initialiser.
pub(super) fn is_code_unit(m: &MemberElement) -> bool {
    matches!(
        m.kind.as_str(),
        "method" | "constructor" | "staticInitializer"
    )
}

/// The members a type declares; none for any other object.
fn members_of<'r, 'a>(e: &Evaluator<'r, 'a>, object: &Object<'a>) -> &'r [&'a MemberElement] {
    match object {
        Object::Type(t) => e
            .architecture()
            .members_of
            .get(t.full_name.as_str())
            .map_or(&[], Vec::as_slice),
        _ => &[],
    }
}

/// The names the accesses of an object are listed under: its members' for a type, and its own.
fn access_keys<'a>(e: &Evaluator<'_, 'a>, object: &Object<'a>) -> Vec<&'a str> {
    members_of(e, object)
        .iter()
        .filter_map(|m| m.full_name.as_deref())
        .chain(std::iter::once(object.key()))
        .collect()
}

/// The declared methods of its own that `object` calls, constructors left out.
fn own_calls<'a>(e: &Evaluator<'_, 'a>, object: &Object<'a>) -> impl Iterator<Item = &'a str> {
    accesses_by(e, object)
        .filter(|one| {
            one.how == How::Call
                && one.owner == one.origin
                && !matches!(super::uses::simple_name(one.to), "<init>" | ".ctor")
        })
        .map(|one| one.declared)
}

/// The accesses an object contains.
pub(super) fn accesses_by<'r, 'a>(
    e: &Evaluator<'r, 'a>,
    object: &Object<'a>,
) -> impl Iterator<Item = &'r Use<'a>> {
    let uses = &e.architecture().uses;
    access_keys(e, object)
        .into_iter()
        .flat_map(move |key| uses.by(key))
}

/// The accesses that reach an object.
fn accesses_of<'r, 'a>(
    e: &Evaluator<'r, 'a>,
    object: &Object<'a>,
) -> impl Iterator<Item = &'r Use<'a>> {
    let uses = &e.architecture().uses;
    access_keys(e, object)
        .into_iter()
        .flat_map(move |key| uses.of(key))
}

/// Whether an access goes where an operand says: to a type it names, to a member it names, or,
/// for a member a selector chose, to that member through a subtype.
pub(super) fn goes_to(one: &Use<'_>, wanted: &Keys, operand: &Operand) -> bool {
    let selected = matches!(operand, Operand::Objects(Objects::Selector(_)));
    wanted.contains(one.owner)
        || wanted.contains(one.to)
        || (selected && wanted.contains(one.declared))
}

/// Whether an access comes from a type or a member an operand names.
fn comes_from(one: &Use<'_>, wanted: &Keys) -> bool {
    wanted.contains(one.origin) || wanted.contains(one.from)
}

/// The kind of object an operand selects, when it is a selector.
fn selected_kind(operand: &Operand) -> Option<Kind> {
    match operand {
        Operand::Objects(Objects::Selector(s)) => Some(s.kind),
        _ => None,
    }
}

/// Whether an `only…` condition judges an access: every one for a language that reads its
/// libraries as `ArchUnit` does, else those on what the run defines.
fn is_judged(e: &Evaluator<'_, '_>, one: &Use<'_>, kind: Option<Kind>) -> bool {
    if judges_outside_the_run(Some(one.language)) {
        return true;
    }
    if kind.is_some_and(Kind::is_member) {
        return one.known;
    }
    e.architecture()
        .types
        .get(one.owner)
        .is_some_and(|t| t.referenced != Some(true))
}

/// Whether an access is of the sort an operand's kind speaks of: `kind: field` of field accesses,
/// `kind: method` and `codeUnit` of calls and references.
fn is_about(one: &Use<'_>, kind: Option<Kind>) -> bool {
    match kind {
        Some(Kind::Field) => one.how.is_field(),
        Some(Kind::Method | Kind::CodeUnit) => !one.how.is_field(),
        _ => true,
    }
}

/// `metaAnnotatedWith`: the annotations on the object, and the annotations on those.
fn meta_annotated(e: &Evaluator<'_, '_>, object: &Object<'_>, wanted: &Keys) -> bool {
    let attributes = &e.architecture().attributes_of;
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut queue = vec![object.key()];
    while let Some(target) = queue.pop() {
        for attribute in attributes.get(target).into_iter().flatten() {
            let name = attribute.attribute_type.as_str();
            if wanted.contains(name) {
                return true;
            }
            if seen.insert(name) {
                queue.push(name);
            }
        }
    }
    false
}

/// `belongToAnyOf`, and what `nestedIn` walks: the types around a type, nearest first.
pub(super) fn enclosing<'a>(e: &Evaluator<'_, 'a>, ty: &'a TypeElement) -> Vec<&'a str> {
    let mut found: Vec<&'a str> = Vec::new();
    let mut at = ty;
    while let Some(outer) = at.nested_in.as_deref() {
        if found.contains(&outer) {
            break;
        }
        found.push(outer);
        match e.architecture().types.get(outer) {
            Some(next) => at = next,
            None => break,
        }
    }
    found
}

/// `haveModifier`: what the extractor recorded, else the flag that says the same.
fn has_modifier(object: &Object<'_>, name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let name = name.as_str();
    let (recorded, visibility, is_static, is_abstract, is_final) = match object {
        Object::Type(t) => (
            &t.modifiers,
            t.visibility.as_deref(),
            t.r#static,
            t.r#abstract,
            t.sealed,
        ),
        Object::Member(m) => (
            &m.modifiers,
            m.visibility.as_deref(),
            m.r#static,
            m.r#abstract,
            m.readonly,
        ),
        Object::Module(_) | Object::Outside(_) => return false,
    };
    if !recorded.is_empty() {
        return recorded.iter().any(|m| m == name);
    }
    let flag = match name {
        "static" => is_static,
        "abstract" => is_abstract,
        "final" | "sealed" | "readonly" => is_final,
        other => return visibility == Some(other),
    };
    flag == Some(true)
}

/// The folder a file is in; the root is the empty text.
fn folder(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// The packages an object is in: one, or the namespaces a module declares.
fn packages<'a>(e: &Evaluator<'_, 'a>, object: &Object<'a>) -> Vec<&'a str> {
    match package_unit(object.language()) {
        PackageUnit::Folder => object.file().map(folder).into_iter().collect(),
        PackageUnit::Namespace => super::concepts::namespaces(e, object),
    }
}

/// Whether `upper` holds `package` and is not it. The root folder is above every folder; the
/// unnamed package of a language with namespaces is above none.
fn is_above(upper: &str, package: &str, unit: PackageUnit) -> bool {
    let separator = match unit {
        PackageUnit::Folder => '/',
        PackageUnit::Namespace => '.',
    };
    if upper.is_empty() {
        return unit == PackageUnit::Folder && !package.is_empty();
    }
    package
        .strip_prefix(upper)
        .is_some_and(|rest| rest.starts_with(separator))
}

/// `dependOnUpperPackages`: a dependency on something in a package above the object's own.
fn depends_on_upper(e: &Evaluator<'_, '_>, object: &Object<'_>) -> bool {
    let unit = package_unit(object.language());
    let own = packages(e, object);
    super::concepts::dependencies(object).iter().any(|target| {
        e.architecture().find(target).is_some_and(|target| {
            packages(e, &target)
                .iter()
                .any(|upper| own.iter().any(|package| is_above(upper, package, unit)))
        })
    })
}

/// `transitivelyDependOn`: the shortest way from the object to something wanted that passes
/// through nothing the rule selected.
fn way_to<'a>(e: &Evaluator<'_, 'a>, object: &Object<'a>, wanted: &Keys) -> Option<Vec<&'a str>> {
    let selected = e.selected();
    let start = object.key();
    let mut reached_from: BTreeMap<&'a str, &'a str> = BTreeMap::new();
    let mut queue: VecDeque<(&'a str, Vec<&'a str>)> =
        VecDeque::from([(start, super::concepts::dependencies(object))]);
    while let Some((at, targets)) = queue.pop_front() {
        for target in targets {
            if target == start || selected.contains(target) {
                continue;
            }
            let Entry::Vacant(first) = reached_from.entry(target) else {
                continue;
            };
            first.insert(at);
            if wanted.contains(target) {
                let mut way = vec![target];
                while let Some(previous) = way
                    .last()
                    .filter(|last| **last != start)
                    .and_then(|last| reached_from.get(last))
                {
                    way.push(previous);
                }
                way.reverse();
                return Some(way);
            }
            if let Some(next) = e.architecture().find(target) {
                queue.push_back((target, super::concepts::dependencies(&next)));
            }
        }
    }
    None
}

/// The objects an operand names, without asking that a name exists: a type a field or a `throws`
/// clause names may be one nothing else mentions.
fn loose(e: &Evaluator<'_, '_>, operand: &Operand) -> Result<Keys, ElementError> {
    match operand {
        Operand::Objects(Objects::Names(names)) => {
            Ok(std::rc::Rc::new(names.iter().cloned().collect()))
        }
        other => operand_keys(e, other),
    }
}

/// `accessField`.
fn accesses_field(
    e: &Evaluator<'_, '_>,
    object: &Object<'_>,
    operand: &Operand,
) -> Result<bool, ElementError> {
    let Operand::Field {
        owner,
        name,
        field,
        mode,
    } = operand
    else {
        return Ok(false);
    };
    let owner = owner.as_ref().map(|o| e.resolve(o)).transpose()?;
    let chosen = field.as_ref().map(|f| e.resolve(f)).transpose()?;
    let mode_is = |how: How| match mode {
        AccessMode::Any => how.is_field(),
        AccessMode::Get => how == How::Get,
        AccessMode::Set => how == How::Set,
    };
    let found = accesses_by(e, object).any(|one| {
        mode_is(one.how)
            && owner.as_ref().is_none_or(|o| o.contains(one.owner))
            && chosen
                .as_ref()
                .is_none_or(|f| f.contains(one.to) || f.contains(one.declared))
            && name
                .as_ref()
                .is_none_or(|n| super::uses::simple_name(one.to) == n)
    });
    Ok(found)
}

/// The members a `containAny…` concept speaks of.
fn is_contained(concept: Concept, m: &MemberElement) -> bool {
    match concept {
        Concept::ContainAnyFields => m.kind == "field",
        Concept::ContainAnyMethods => m.kind == "method",
        Concept::ContainAnyConstructors => is_constructor(m),
        Concept::ContainAnyCodeUnits => is_code_unit(m),
        Concept::ContainAnyStaticInitializers => is_static_initializer(m),
        _ => m.kind != "staticInitializer",
    }
}

/// The types an object's `haveType`, `haveParameterTypes` or `declareThrows` reads, compared with
/// and without type arguments.
fn is_type(written: &str, wanted: &str) -> bool {
    written == wanted || generic_definition(written) == wanted
}

fn parameters_are(object: &Object<'_>, wanted: &[String]) -> bool {
    let written: Vec<&str> = match object {
        Object::Member(m) => m.parameter_types.iter().map(String::as_str).collect(),
        Object::Outside(o) if !o.parameters.is_empty() => o.parameters.split(", ").collect(),
        _ => Vec::new(),
    };
    written.len() == wanted.len() && written.iter().zip(wanted).all(|(a, b)| is_type(a, b))
}

/// How a nested type is declared.
fn nesting(t: &TypeElement) -> Option<&str> {
    t.nesting_kind
        .as_deref()
        .or((t.nested == Some(true)).then_some("member"))
}

/// Whether `object` satisfies a concept `ArchUnit` adds, before any negation; `None` when the
/// concept is `ArchUnitNET`'s.
///
/// # Errors
/// [`ElementError`] for an unknown object name.
#[expect(
    clippy::too_many_lines,
    reason = "one arm per ArchUnit concept, kept in one table"
)]
pub(super) fn test<'a>(
    e: &Evaluator<'_, 'a>,
    object: &Object<'a>,
    test: &Test,
) -> Result<Option<bool>, ElementError> {
    let operand = &test.operand;
    let keys = || operand_keys(e, operand);
    let ty = match object {
        Object::Type(t) => Some(*t),
        _ => None,
    };
    let member = match object {
        Object::Member(m) => Some(*m),
        _ => None,
    };
    let nested_as = |kind: &str| ty.is_some_and(|t| nesting(t) == Some(kind));
    Ok(Some(match test.concept {
        Concept::PackagePrivate => super::concepts::visibility(object) == Some("packagePrivate"),
        Concept::TopLevelClasses => ty.is_some_and(|t| t.nested != Some(true)),
        Concept::MemberClasses => nested_as("member"),
        Concept::AnonymousClasses => nested_as("anonymous"),
        Concept::LocalClasses => nested_as("local"),
        Concept::InnerClasses => {
            ty.is_some_and(|t| t.nested == Some(true) && t.r#static != Some(true))
        }
        Concept::Interfaces => {
            ty.is_some_and(|t| matches!(t.kind.as_str(), "interface" | "annotation"))
        }
        Concept::Annotations => {
            ty.is_some_and(|t| matches!(t.kind.as_str(), "annotation" | "attribute"))
        }
        Concept::CodeUnits => match object {
            Object::Outside(o) => !o.field,
            _ => member.is_some_and(is_code_unit),
        },
        Concept::MetaAnnotatedWith => meta_annotated(e, object, &keys()?),
        Concept::AssignableFrom => {
            let types = &e.architecture().types;
            keys()?.iter().any(|sub| {
                types.get(sub.as_str()).is_some_and(|sub| {
                    super::concepts::assignable(&Object::Type(sub)).contains(object.key())
                })
            })
        }
        Concept::BelongToAnyOf => {
            let outer = keys()?;
            outer.contains(object.key())
                || ty.is_some_and(|t| enclosing(e, t).iter().any(|o| outer.contains(*o)))
        }
        Concept::HaveModifier => super::concepts::names_of(operand)
            .iter()
            .any(|name| has_modifier(object, name)),
        Concept::HaveType => {
            let wanted = loose(e, operand)?;
            member
                .filter(|m| !is_code_unit(m))
                .and_then(|m| m.return_type.as_deref())
                .is_some_and(|t| wanted.contains(t) || wanted.contains(generic_definition(t)))
        }
        Concept::HaveParameterTypes => {
            member.is_none_or(is_code_unit)
                && parameters_are(object, super::concepts::names_of(operand))
        }
        Concept::DeclareThrows => {
            let wanted = loose(e, operand)?;
            member.is_some_and(|m| m.throws.iter().any(|t| wanted.contains(t)))
        }
        Concept::HaveOnlyFinalFields => members_of(e, object)
            .iter()
            .filter(|m| m.kind == "field")
            .all(|m| m.readonly == Some(true)),
        Concept::HaveOnlyPrivateConstructors => members_of(e, object)
            .iter()
            .filter(|m| is_constructor(m))
            .all(|m| m.visibility.as_deref() == Some("private")),
        Concept::ContainAnyMembers
        | Concept::ContainAnyFields
        | Concept::ContainAnyMethods
        | Concept::ContainAnyConstructors
        | Concept::ContainAnyCodeUnits
        | Concept::ContainAnyStaticInitializers => {
            let wanted = keys()?;
            members_of(e, object)
                .iter()
                .any(|m| is_contained(test.concept, m) && wanted.contains(Object::Member(m).key()))
        }
        Concept::ContainNumberOfElements => {
            let Operand::Count { min, max } = operand else {
                return Ok(Some(false));
            };
            let found = u64::try_from(e.selected().len()).unwrap_or(u64::MAX);
            min.is_none_or(|min| found >= min) && max.is_none_or(|max| found <= max)
        }
        Concept::AccessField => accesses_field(e, object, operand)?,
        Concept::AccessAny => {
            let (wanted, kind) = (keys()?, selected_kind(operand));
            accesses_by(e, object).any(|one| is_about(one, kind) && goes_to(one, &wanted, operand))
        }
        Concept::OnlyAccess | Concept::OnlyCall => {
            let (allowed, kind) = (keys()?, selected_kind(operand));
            let calls_only = test.concept == Concept::OnlyCall;
            accesses_by(e, object)
                .filter(|one| !calls_only || one.how == How::Call)
                .filter(|one| is_about(one, kind) && is_judged(e, one, kind))
                .all(|one| goes_to(one, &allowed, operand))
        }
        Concept::CallOwnMethodsAnnotatedWith => {
            let annotations = keys()?;
            own_calls(e, object).any(|declared| {
                e.architecture()
                    .attributes_of
                    .get(declared)
                    .into_iter()
                    .flatten()
                    .any(|a| annotations.contains(&a.attribute_type))
            })
        }
        Concept::CallOwnMethods => {
            let wanted = keys()?;
            own_calls(e, object).any(|declared| wanted.contains(declared))
        }
        Concept::AccessedBy => {
            let users = keys()?;
            accesses_of(e, object).any(|one| comes_from(one, &users))
        }
        Concept::OnlyBeAccessedBy | Concept::OnlyBeCalledBy => {
            let allowed = keys()?;
            let calls_only = test.concept == Concept::OnlyBeCalledBy;
            accesses_of(e, object)
                .filter(|one| !calls_only || one.how == How::Call)
                .all(|one| comes_from(one, &allowed))
        }
        Concept::OnlyHaveDependents => {
            let allowed = keys()?;
            e.architecture()
                .uses
                .dependents(object.key())
                .all(|user| user == object.key() || allowed.contains(user))
        }
        Concept::TransitivelyDependOn => {
            let way = way_to(e, object, &keys()?);
            if let Some(way) = &way {
                e.note_way(object.key(), way);
            }
            way.is_some()
        }
        Concept::DependOnUpperPackages => depends_on_upper(e, object),
        _ => return Ok(None),
    }))
}
