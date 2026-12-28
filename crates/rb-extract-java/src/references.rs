//! What a class depends on, as `ArchUnit` counts it: every reference with the member it is in,
//! its kind, its words and its line.
//!
//! - Plan: [0006 § 1.4.3](../../../docs/plans/pending/0006-java-archunit.md#143-the-java-edge-set-and-dependency-types)
//! - Requirement: [FR-EXT-JV-02](../../../docs/prd.md#fr-ext-jv-02)
//! - Decision: [ADR-0043](../../../docs/adr/0043-archunit-vocabulary-in-the-graph-and-the-rules.md)
//! - Specification: `ArchUnit` 1.5.1 `JavaClassDependencies` and `ClassFileProcessor`
//!
//! | Reference | `dependencyKind` | Words |
//! | --- | --- | --- |
//! | superclass, an interface's superinterfaces | `inherits` | |
//! | interfaces | `implements` | |
//! | type arguments, bounds of type parameters | `generic-argument` | `has type argument`, `has type parameter bound` |
//! | field type | `field` | `has type` |
//! | return and parameter types, `throws` | `signature` | `has return type`, `has parameter of type`, `throws` |
//! | annotations, and the types in their values | `attribute` | `is annotated with`, `has annotation member of type` |
//! | calls, method references | `body` | `calls method`, `calls constructor`, `references method`, `references constructor` |
//! | field accesses | `body` | `gets field`, `sets field` |
//! | `instanceof`, `catch` | `body` | `checks instanceof`, `catches` |
//! | class literals | `typeof` | `references class object` |
//!
//! A primitive is not a dependency, an array counts as its element type, and a class never
//! depends on itself. What happens in a lambda, or in a method the compiler made to reach a
//! private member, happens in the member that uses it.

use std::collections::{BTreeSet, HashMap};

use rb_model::DependencyKind;

use crate::classfile::code::{Located, Reference};
use crate::classfile::pool::MemberRef;
use crate::classfile::{
    Annotation, ClassFile, Field, Method, flags, is_access_method, is_lambda_method,
};
use crate::descriptor::{self, JavaType};
use crate::signature;

/// The member a reference is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Within {
    /// None: the class's own declaration.
    Class,
    /// A field, by index.
    Field(usize),
    /// A method, by index.
    Method(usize),
}

/// One dependency on a class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeUse {
    /// Where it is.
    pub within: Within,
    /// The class depended on.
    pub target: String,
    /// Its kind.
    pub kind: DependencyKind,
    /// How a body uses the class.
    pub form: Option<&'static str>,
    /// `ArchUnit`'s words for it, with what is referred to.
    pub words: Option<String>,
    /// Its line.
    pub line: Option<u32>,
}

/// A use of a member from a body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberUse {
    /// The method it is in, by index.
    pub method: usize,
    /// The member.
    pub target: MemberRef,
    /// The class or array it is used through.
    pub owner: JavaType,
    /// What is done with it.
    pub action: Action,
    /// Its line.
    pub line: Option<u32>,
}

/// What is done with a member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// A field is read.
    Get,
    /// A field is written.
    Set,
    /// A method or constructor is called.
    Call,
    /// A method or constructor is referred to.
    Refer,
}

/// What one class refers to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct References {
    /// The classes.
    pub types: Vec<TypeUse>,
    /// The members.
    pub members: Vec<MemberUse>,
}

/// The bodies of the methods and constructors the compiler made to reach private ones, by class,
/// name and descriptor.
pub type AccessMethods<'a> = HashMap<(&'a str, &'a str, &'a str), &'a Method>;

/// The access methods of every class.
pub fn access_methods<'a>(classes: impl Iterator<Item = &'a ClassFile>) -> AccessMethods<'a> {
    classes
        .flat_map(|c| c.methods.iter().map(move |m| (c, m)))
        .filter(|(_, m)| is_access_method(&m.name) || is_access_constructor(m))
        .map(|(c, m)| ((c.name.as_str(), m.name.as_str(), m.descriptor.as_str()), m))
        .collect()
}

/// Whether a constructor was made so a nested class can reach a private one: until Java 11,
/// `Foo(Foo$1)` for `private Foo()`.
fn is_access_constructor(method: &Method) -> bool {
    method.name == "<init>" && method.access & flags::SYNTHETIC != 0
}

/// A field's name as `ArchUnit` writes it.
pub fn field_name(owner: &str, name: &str) -> String {
    format!("{owner}.{name}")
}

/// A method's, constructor's or static initialiser's name as `ArchUnit` writes it:
/// `com.x.Foo.bar(int, java.lang.String)`.
pub fn method_name(owner: &str, name: &str, parameters: &[JavaType]) -> String {
    let parameters: Vec<String> = parameters.iter().map(JavaType::name).collect();
    format!("{owner}.{name}({})", parameters.join(", "))
}

/// The name of a member that is referred to, through `owner`.
pub fn member_name(owner: &str, member: &MemberRef) -> String {
    match descriptor::method(&member.descriptor) {
        Some(ty) => method_name(owner, &member.name, &ty.parameters),
        None => field_name(owner, &member.name),
    }
}

struct Collector<'a> {
    class: &'a ClassFile,
    access: &'a AccessMethods<'a>,
    found: References,
}

impl<'a> Collector<'a> {
    fn add(
        &mut self,
        within: Within,
        target: &str,
        kind: DependencyKind,
        form: Option<&'static str>,
        words: Option<String>,
        line: Option<u32>,
    ) {
        if target != self.class.name {
            self.found.types.push(TypeUse {
                within,
                target: target.to_owned(),
                kind,
                form,
                words,
                line,
            });
        }
    }

    /// A declared use, `words` being followed by the class's name.
    fn declared(
        &mut self,
        within: Within,
        target: &str,
        kind: DependencyKind,
        words: &str,
        line: Option<u32>,
    ) {
        let words = (!words.is_empty()).then(|| format!("{words} {target}"));
        self.add(within, target, kind, None, words, line);
    }

    fn ty(
        &mut self,
        within: Within,
        ty: &JavaType,
        kind: DependencyKind,
        words: &str,
        line: Option<u32>,
    ) {
        if let Some(class) = ty.class() {
            self.declared(within, class, kind, words, line);
        }
    }

    fn arguments(&mut self, within: Within, classes: Vec<String>, words: &str, line: Option<u32>) {
        for class in classes {
            self.declared(within, &class, DependencyKind::GenericArgument, words, line);
        }
    }

    fn annotations(&mut self, within: Within, annotations: &[Annotation], line: Option<u32>) {
        for annotation in annotations {
            let kind = DependencyKind::Attribute;
            self.declared(within, &annotation.ty, kind, "is annotated with", line);
            for class in annotation.elements.iter().flat_map(|(_, v)| v.classes()) {
                self.declared(within, &class, kind, "has annotation member of type", line);
            }
        }
    }

    fn declaration(&mut self) {
        let class = self.class;
        let at = Within::Class;
        if let Some(parent) = &class.super_class {
            self.declared(at, parent, DependencyKind::Inherits, "", None);
        }
        let kind = if class.access & crate::classfile::flags::INTERFACE == 0 {
            DependencyKind::Implements
        } else {
            DependencyKind::Inherits
        };
        for interface in &class.interfaces {
            self.declared(at, interface, kind, "", None);
        }
        if let Some(signature) = class.signature.as_deref().and_then(signature::class) {
            for parameter in &signature.parameters {
                self.arguments(at, parameter.classes(), BOUND, None);
            }
            for parent in std::iter::once(&signature.superclass).chain(&signature.interfaces) {
                self.arguments(at, parent.argument_classes(), ARGUMENT, None);
            }
        }
        self.annotations(at, &class.annotations, None);
    }

    fn field(&mut self, index: usize, field: &Field) {
        let at = Within::Field(index);
        self.ty(at, &field.ty, DependencyKind::Field, "has type", None);
        if let Some(ty) = field.signature.as_deref().and_then(signature::field) {
            self.arguments(at, ty.argument_classes(), ARGUMENT, None);
        }
        self.annotations(at, &field.annotations, None);
    }

    fn method(&mut self, index: usize, method: &'a Method) {
        let at = Within::Method(index);
        let line = method.body.as_ref().and_then(|b| b.first_line);
        let kind = DependencyKind::Signature;
        self.ty(at, &method.ty.returns, kind, "has return type", line);
        for parameter in &method.ty.parameters {
            self.ty(at, parameter, kind, "has parameter of type", line);
        }
        for thrown in &method.throws {
            self.declared(at, thrown, kind, "throws", line);
        }
        if let Some(signature) = method.signature.as_deref().and_then(signature::method) {
            for parameter in &signature.type_parameters {
                self.arguments(at, parameter.classes(), BOUND, line);
            }
            for ty in std::iter::once(&signature.returns).chain(&signature.parameters) {
                self.arguments(at, ty.argument_classes(), ARGUMENT, line);
            }
        }
        self.annotations(at, &method.annotations, line);
        self.annotations(at, &method.parameter_annotations, line);
        let mut seen = BTreeSet::new();
        self.body(index, method, None, &mut seen);
    }

    /// The uses in a body and in the compiler's methods it goes through. `line` replaces the
    /// lines of an access method, which has the class's.
    fn body(
        &mut self,
        index: usize,
        method: &'a Method,
        line: Option<u32>,
        seen: &mut BTreeSet<(&'a str, &'a str, Option<u32>)>,
    ) {
        let mut queue = vec![(method, line)];
        while let Some((method, line)) = queue.pop() {
            let references = method.body.iter().flat_map(|b| &b.references);
            for Located {
                line: own,
                reference,
            } in references
            {
                let line = line.or(*own);
                let next = match reference {
                    Reference::Lambda(member) => self
                        .class
                        .methods
                        .iter()
                        .find(|m| m.name == member.name && m.descriptor == member.descriptor)
                        .map(|m| (m, None)),
                    Reference::Call(member)
                        if is_access_method(&member.name) || member.name == "<init>" =>
                    {
                        let owner = descriptor::dotted(&member.owner);
                        let key = (
                            owner.as_str(),
                            member.name.as_str(),
                            member.descriptor.as_str(),
                        );
                        let made = self.access.get(&key).map(|m| (*m, line));
                        if made.is_none() && member.name == "<init>" {
                            self.reference(index, reference, line);
                        }
                        made
                    }
                    _ => {
                        self.reference(index, reference, line);
                        continue;
                    }
                };
                if let Some((next, line)) = next
                    && seen.insert((&next.name, &next.descriptor, line))
                {
                    queue.push((next, line));
                }
            }
        }
    }

    fn reference(&mut self, index: usize, reference: &Reference, line: Option<u32>) {
        let at = Within::Method(index);
        let class_of = |entry: &str| {
            JavaType::of_class_entry(entry).and_then(|t| t.class().map(str::to_owned))
        };
        let (member, action) = match reference {
            Reference::InstanceOf(entry) | Reference::Catch(entry) => {
                if let Some(class) = class_of(entry) {
                    let (words, form) = match reference {
                        Reference::Catch(_) => ("catches", "body-type"),
                        _ => ("checks instanceof", "type-check"),
                    };
                    let words = Some(format!("{words} {class}"));
                    self.add(at, &class, DependencyKind::Body, Some(form), words, line);
                }
                return;
            }
            Reference::ClassLiteral(entry) => {
                if let Some(class) = class_of(entry) {
                    let words = "references class object";
                    self.declared(at, &class, DependencyKind::Typeof, words, line);
                }
                return;
            }
            // Both are followed by the caller; a bootstrap that is neither is dropped earlier.
            Reference::Lambda(_) | Reference::Dynamic(_) => return,
            Reference::Get(member) => (member, Action::Get),
            Reference::Set(member) => (member, Action::Set),
            Reference::Call(member) => (member, Action::Call),
            Reference::MethodReference(member) => (member, Action::Refer),
        };
        // The table a switch over an enum goes through.
        if member.name.starts_with("$SwitchMap$") {
            return;
        }
        let Some(owner) = JavaType::of_class_entry(&member.owner) else {
            return;
        };
        let Some(class) = owner.class().map(str::to_owned) else {
            return;
        };
        let what = if member.name == "<init>" {
            "constructor"
        } else {
            "method"
        };
        let (words, form) = match action {
            Action::Get => ("gets field".to_owned(), "access"),
            Action::Set => ("sets field".to_owned(), "access"),
            Action::Call => (format!("calls {what}"), "call"),
            Action::Refer => (format!("references {what}"), "call"),
        };
        let words = Some(format!("{words} {}", member_name(&owner.name(), member)));
        self.add(at, &class, DependencyKind::Body, Some(form), words, line);
        self.found.members.push(MemberUse {
            method: index,
            target: member.clone(),
            owner,
            action,
            line,
        });
    }
}

const ARGUMENT: &str = "has type argument";
const BOUND: &str = "has type parameter bound";

/// What `class` refers to.
pub fn collect(class: &ClassFile, access: &AccessMethods<'_>) -> References {
    let mut collector = Collector {
        class,
        access,
        found: References::default(),
    };
    collector.declaration();
    for (index, field) in class.fields.iter().enumerate() {
        collector.field(index, field);
    }
    for (index, method) in class.methods.iter().enumerate() {
        // Their bodies are read where they are used.
        if !is_lambda_method(&method.name) && !is_access_method(&method.name) {
            collector.method(index, method);
        }
    }
    collector.found
}
