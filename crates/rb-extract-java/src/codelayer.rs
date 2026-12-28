//! The Java code layer: types, members, annotations, calls and field accesses, with everything
//! `ArchUnit`'s predicates read.
//!
//! - Plan: [0006, Step 3](../../../docs/plans/pending/0006-java-archunit.md#step-3-attribution-edge-projection-the-java-code-layer-defaults-and-the-receipt-6b)
//! - Requirement: [FR-EXT-JV-03](../../../docs/prd.md#fr-ext-jv-03)
//! - Decisions: [ADR-0043](../../../docs/adr/0043-archunit-vocabulary-in-the-graph-and-the-rules.md),
//!   [ADR-0035](../../../docs/adr/0035-referenced-types-in-the-code-layer.md)
//!
//! A class, field or method the compiler made (`Synthetic`, bridges) has no row, as on .NET;
//! what its declaration refers to still counts for the class, as in `ArchUnit`.

use std::collections::{BTreeMap, BTreeSet};

use rb_model::{
    AccessElement, AttributeElement, CallElement, CodeLayer, ElementDependency, Language, Location,
    MemberElement, NamedArgument, TypeElement,
};

use crate::classfile::{Annotation, ClassFile, Field, Method, flags};
use crate::descriptor::JavaType;
use crate::jdk::package_of;
use crate::references::{
    Action, References, TypeUse, Within, field_name, member_name, method_name,
};
use crate::world::{Loaded, Owner, Place, World};

/// Whether a class has a row: not one the compiler made. `package-info` is marked as one and is
/// a file somebody wrote.
pub fn has_row(class: &ClassFile) -> bool {
    class.access & flags::MODULE == 0
        && (class.access & flags::SYNTHETIC == 0 || simple_name(class) == "package-info")
}

fn is_made(access: u16) -> bool {
    access & flags::SYNTHETIC != 0
}

fn simple_name(class: &ClassFile) -> &str {
    match &class.nesting {
        Some(nesting) => nesting.simple_name.as_deref().unwrap_or_default(),
        None => &class.name[class.name.rfind('.').map_or(0, |i| i + 1)..],
    }
}

fn visibility(access: u16) -> &'static str {
    if access & flags::PUBLIC != 0 {
        "public"
    } else if access & flags::PROTECTED != 0 {
        "protected"
    } else if access & flags::PRIVATE != 0 {
        "private"
    } else {
        "packagePrivate"
    }
}

/// What the modifiers belong to; one bit means different things on each.
#[derive(Clone, Copy, PartialEq, Eq)]
enum On {
    Class,
    Field,
    Method,
}

/// Every modifier `ArchUnit`'s `JavaModifier` has, as the language spells it, sorted.
fn modifiers(access: u16, on: On) -> Vec<String> {
    let mut found: Vec<&str> = [
        (flags::PUBLIC, "public"),
        (flags::PROTECTED, "protected"),
        (flags::PRIVATE, "private"),
        (flags::STATIC, "static"),
        (flags::FINAL, "final"),
        (flags::ABSTRACT, "abstract"),
        (flags::SYNTHETIC, "synthetic"),
    ]
    .iter()
    .chain(match on {
        On::Class => [].iter(),
        On::Field => [
            (flags::VOLATILE, "volatile"),
            (flags::TRANSIENT, "transient"),
        ]
        .iter(),
        On::Method => [
            (flags::SYNCHRONIZED, "synchronized"),
            (flags::NATIVE, "native"),
        ]
        .iter(),
    })
    .filter(|(bit, _)| access & bit != 0)
    .map(|(_, word)| *word)
    .collect();
    found.sort_unstable();
    found.into_iter().map(str::to_owned).collect()
}

/// A record's or a class's access flags; a nested record is static and final whatever the class
/// file says.
fn type_access(class: &ClassFile) -> u16 {
    if class.record && class.nesting.is_some() {
        class.access | flags::STATIC | flags::FINAL
    } else {
        class.access
    }
}

fn kind(class: &ClassFile) -> &'static str {
    if class.access & flags::ANNOTATION != 0 {
        "annotation"
    } else if class.access & flags::INTERFACE != 0 {
        "interface"
    } else if class.access & flags::ENUM != 0 {
        "enum"
    } else {
        "class"
    }
}

/// The lowest line of any body.
fn class_line(class: &ClassFile) -> Option<u32> {
    class
        .methods
        .iter()
        .filter_map(|m| m.body.as_ref()?.first_line)
        .min()
}

fn dependencies<'r>(uses: impl Iterator<Item = &'r TypeUse>) -> Vec<ElementDependency> {
    uses.map(|u| ElementDependency {
        target: u.target.clone(),
        kind: u.kind.as_str().to_owned(),
        member: u.words.clone(),
        line: u.line,
        form: u.form.map(str::to_owned),
    })
    .collect()
}

fn annotation_element(
    target: &str,
    annotation: &Annotation,
    meta: bool,
    arguments_unknown: bool,
    location: &Location,
) -> AttributeElement {
    let positional = annotation.elements.iter().find(|(name, _)| name == "value");
    AttributeElement {
        meta,
        target: target.to_owned(),
        attribute_type: annotation.ty.clone(),
        arguments: positional.map(|(_, v)| v.texts()).unwrap_or_default(),
        named_arguments: annotation
            .elements
            .iter()
            .flat_map(|(name, value)| {
                value.texts().into_iter().map(|value| NamedArgument {
                    name: name.clone(),
                    value,
                })
            })
            .collect(),
        arguments_unknown,
        location: location.clone(),
    }
}

/// Builds the code layer of a world.
pub struct Builder<'w, 'a> {
    world: &'w World<'a>,
    layer: CodeLayer,
}

impl<'w, 'a> Builder<'w, 'a> {
    /// A builder over `world`.
    pub fn new(world: &'w World<'a>) -> Self {
        Self {
            world,
            layer: CodeLayer::default(),
        }
    }

    fn type_element(&self, from: Owner, class: &ClassFile, location: Location) -> TypeElement {
        let access = type_access(class);
        let mut element = TypeElement::new(
            class.name.clone(),
            simple_name(class),
            kind(class),
            location,
        );
        let package = package_of(&class.name);
        element.namespace = (!package.is_empty()).then(|| package.to_owned());
        element.visibility = Some(visibility(access).to_owned());
        element.sealed = Some(access & flags::FINAL != 0 || !class.permitted.is_empty());
        element.r#abstract = Some(access & flags::ABSTRACT != 0);
        element.r#static = Some(access & flags::STATIC != 0);
        element.record = Some(class.record);
        element.modifiers = modifiers(access, On::Class);
        element.permitted_subclasses.clone_from(&class.permitted);
        element.nested = Some(class.nesting.is_some());
        if let Some(nesting) = &class.nesting {
            element.nested_in = Some(nesting.outer.clone());
            let how = match (nesting.member, &nesting.simple_name) {
                (true, _) => "member",
                (false, Some(_)) => "local",
                (false, None) => "anonymous",
            };
            element.nesting_kind = Some(how.to_owned());
        }
        element.base_type.clone_from(&class.super_class);
        (element.base_types, element.interfaces) = self.world.supertypes(from, class);
        element
    }

    fn annotate(
        &mut self,
        target: &str,
        annotations: &[Annotation],
        meta: bool,
        unknown: bool,
        location: &Location,
    ) {
        for annotation in annotations {
            self.layer.attributes.push(annotation_element(
                target, annotation, meta, unknown, location,
            ));
        }
    }

    fn location(loaded: &Loaded, line: Option<u32>) -> Location {
        Location {
            line,
            ..Location::in_file(Language::Java, loaded.file.clone())
        }
    }

    /// Adds an analysed class.
    pub fn add(&mut self, loaded: &Loaded, references: &References) {
        let class = &loaded.class;
        if loaded.left_out || !has_row(class) {
            return;
        }
        let location = Self::location(loaded, class_line(class));
        let mut element = self.type_element(loaded.owner, class, location.clone());
        element.attribution = loaded.attribution;
        element.generic = Some(
            class
                .signature
                .as_deref()
                .is_some_and(|s| s.starts_with('<')),
        );
        element.immutable = Some(
            class
                .fields
                .iter()
                .all(|f| f.access & (flags::FINAL | flags::STATIC) != 0),
        );
        element.dependencies = dependencies(references.types.iter());
        self.layer.types.push(element);
        let meta = class.access & flags::ANNOTATION != 0;
        self.annotate(&class.name, &class.annotations, meta, false, &location);
        let mut within: BTreeMap<Within, Vec<&TypeUse>> = BTreeMap::new();
        for used in &references.types {
            within.entry(used.within).or_default().push(used);
        }
        let mut of = |at: Within| dependencies(within.remove(&at).unwrap_or_default().into_iter());
        for (index, field) in class.fields.iter().enumerate() {
            if !is_made(field.access) {
                let uses = of(Within::Field(index));
                self.field(loaded, field, uses);
            }
        }
        for (index, method) in class.methods.iter().enumerate() {
            if !is_made(method.access) {
                let uses = of(Within::Method(index));
                self.method(loaded, method, uses);
            }
        }
        self.member_uses(loaded, references);
    }

    fn field(&mut self, loaded: &Loaded, field: &Field, uses: Vec<ElementDependency>) {
        let owner = &loaded.class.name;
        let full_name = field_name(owner, &field.name);
        let location = Self::location(loaded, None);
        let mut element = MemberElement::new(owner, &field.name, "field", location.clone());
        element.visibility = Some(visibility(field.access).to_owned());
        element.r#static = Some(field.access & flags::STATIC != 0);
        element.readonly = Some(field.access & flags::FINAL != 0);
        element.modifiers = modifiers(field.access, On::Field);
        element.return_type = Some(field.ty.name());
        element.full_name = Some(full_name.clone());
        element.dependencies = uses;
        self.layer.members.push(element);
        self.annotate(&full_name, &field.annotations, false, false, &location);
    }

    fn method(&mut self, loaded: &Loaded, method: &Method, uses: Vec<ElementDependency>) {
        let owner = &loaded.class.name;
        let full_name = method_name(owner, &method.name, &method.ty.parameters);
        let line = method.body.as_ref().and_then(|b| b.first_line);
        let location = Self::location(loaded, line);
        let kind = match method.name.as_str() {
            "<init>" => "constructor",
            "<clinit>" => "staticInitializer",
            _ => "method",
        };
        let has = |flag: u16| method.access & flag != 0;
        let mut element = MemberElement::new(owner, &method.name, kind, location.clone());
        element.visibility = Some(visibility(method.access).to_owned());
        element.r#static = Some(has(flags::STATIC));
        element.r#abstract = Some(has(flags::ABSTRACT));
        element.r#virtual =
            Some(kind == "method" && !has(flags::STATIC | flags::FINAL | flags::PRIVATE));
        element.modifiers = modifiers(method.access, On::Method);
        element.throws.clone_from(&method.throws);
        element.return_type = Some(method.ty.returns.name());
        element.parameter_types = method.ty.parameters.iter().map(JavaType::name).collect();
        element.full_name = Some(full_name.clone());
        element.dependencies = uses;
        self.layer.members.push(element);
        self.annotate(&full_name, &method.annotations, false, false, &location);
    }

    fn member_uses(&mut self, loaded: &Loaded, references: &References) {
        let class = &loaded.class;
        for used in &references.members {
            let method = &class.methods[used.method];
            if is_made(method.access) {
                continue;
            }
            let from = method_name(&class.name, &method.name, &method.ty.parameters);
            let to = member_name(&used.owner.name(), &used.target);
            let location = Self::location(loaded, used.line);
            let is_field = matches!(used.action, Action::Get | Action::Set);
            let declaring_type = if used.owner.dimensions > 0 {
                None
            } else if is_field {
                let owner = used.owner.name();
                self.world
                    .field_owner(loaded.owner, &owner, &used.target.name)
            } else {
                let (name, descriptor) = (&used.target.name, &used.target.descriptor);
                let owner = used.owner.name();
                self.world
                    .method_owner(loaded.owner, &owner, name, descriptor)
            };
            let declared = declaring_type
                .map(|d| member_name(&d, &used.target))
                .filter(|d| *d != to);
            if is_field {
                let mode = if used.action == Action::Set {
                    "set"
                } else {
                    "get"
                };
                self.layer.accesses.push(AccessElement {
                    from,
                    to,
                    mode: mode.to_owned(),
                    declared,
                    location,
                });
            } else {
                self.layer.calls.push(CallElement {
                    declared,
                    reference: used.action == Action::Refer,
                    ..CallElement::new(from, to, location)
                });
            }
        }
    }

    /// Adds a row for every class the analysed ones refer to and do not define, and for every
    /// annotation type those lead to, then sorts the layer.
    pub fn finish(mut self) -> CodeLayer {
        let defined: BTreeSet<String> = self
            .layer
            .types
            .iter()
            .map(|t| t.full_name.clone())
            .collect();
        // Each target with where it is referred from first, which decides what it means.
        let mut targets: BTreeMap<String, Owner> = BTreeMap::new();
        for loaded in &self.world.loaded {
            targets.insert(loaded.class.name.clone(), loaded.owner);
        }
        let owner_of = |name: &str| targets.get(name).copied().unwrap_or(Owner::Jar(usize::MAX));
        let mut queue: Vec<(String, Owner)> = self
            .layer
            .types
            .iter()
            .flat_map(|t| {
                let from = owner_of(&t.full_name);
                t.dependencies.iter().map(move |d| (d.target.clone(), from))
            })
            .collect();
        let mut seen = defined;
        while let Some((name, from)) = queue.pop() {
            if !seen.insert(name.clone()) {
                continue;
            }
            let location = Location::in_file(Language::Java, None);
            let Some(class) = self.world.class(from, &name) else {
                let simple = name[name.rfind(['.', '$']).map_or(0, |i| i + 1)..].to_owned();
                let package = package_of(&name).to_owned();
                let mut element = TypeElement::new(name, simple, "unavailable", location);
                element.namespace = (!package.is_empty()).then_some(package);
                element.referenced = Some(true);
                self.layer.types.push(element);
                continue;
            };
            let class = class.clone();
            let mut element = self.type_element(from, &class, location.clone());
            element.referenced = Some(true);
            self.layer.types.push(element);
            if class.access & flags::ANNOTATION != 0 {
                let unknown = self.world.place(from, &name) == Place::Jdk;
                self.annotate(&name, &class.annotations, true, unknown, &location);
                queue.extend(class.annotations.iter().map(|a| (a.ty.clone(), from)));
            }
        }
        self.layer.normalise();
        self.layer
    }
}
