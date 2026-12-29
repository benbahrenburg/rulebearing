//! The capability table: which language can answer each element predicate, and how.
//!
//! - Plan: [Wave 2, Step 5](../../../docs/plans/implemented/0002-wave-2-dotnet-python-element-rules.md#25-step-5-the-element-rule-engine-and-the-capability-table-2c)
//!   and § 1.4.3 ("cross-language behaviour comes from two data tables")
//! - Decisions: [ADR-0014](../../../docs/adr/0014-no-invented-cross-language-edges.md) (a key a
//!   language cannot answer is an error, never a silent false),
//!   [ADR-0010](../../../docs/adr/0010-crate-layout-and-extractor-boundary.md) rule 3 (the
//!   engine has no `match language`: this table is data the engine reads)
//! - Requirement: [FR-RULE-03](../../../docs/prd.md#fr-rule-03) ("capability table")
//!
//! Every concept has a row for every language: `Answerable`, `Mapped` with the text `docs` and
//! the schema descriptions print, or `Unanswerable` with the reason. It lives beside the
//! vocabulary it describes, so the configuration schema and the engine read the same rows;
//! `rb-rules` validates a rule against it.
//!
//! A second table, [`applicability`], says for every concept and every `select.kind` whether the
//! concept means anything for the objects of that kind: `beSealed` for a type, not for a method;
//! `beVirtual` for a method or property, not for a type or a field; `adhereToPlantUmlDiagram`
//! for types and functions, whose namespaces a diagram's components name. A test whose concept
//! does not apply to the kind it is applied to (the rule's `select.kind`, or a nested selector's
//! own kind) is exit 3 naming the rule, the key and the kind, never a fixed answer.
//!
//! `kind: module` selects the modules of the module layer. A module has a name (its file name),
//! a full name (its source), dependencies (its resolved imports; `onlyDependOn` judges the ones
//! on modules of the run that are neither core modules nor unresolved) and a namespace, as
//! [`module_namespace`] reads it per language, the mapping the capability table's
//! `resideInNamespace` rows state: a TypeScript or JavaScript module's path, a Python module's
//! dotted name, the namespaces a .NET file declares (any of them). It has no visibility,
//! attributes, assembly, calls or members of its own, so every other concept does not apply.
//!
//! A third table, [`records`], serves the cross-language keys of dependency rules
//! ([design § Dependency rules](../../../docs/artifacts/design.md#dependency-rules-the-whole-of-dependency-cruiser-1820),
//! [Wave 2, Step 8](../../../docs/plans/implemented/0002-wave-2-dotnet-python-element-rules.md#28-step-8-cross-language-rule-additions-per-language-dependencytypes-license-moreunstable-2d)):
//! which module and edge properties each language's extractor writes. `namespace(Not)` reads a
//! module's `namespaces[]`, `project(Not)` its `project`, `assembly(Not)` the assembly of the
//! code-layer types in its file, `dependencyKind(Not)` the edge's `dependencyKind`.
//!
//! | Property | .NET | TypeScript, JavaScript | Python | Java |
//! | --- | --- | --- | --- | --- |
//! | `namespaces` | the namespaces the file declares | not recorded | the dotted module name | the package |
//! | `project` | the `.csproj` (or loaded assembly) path | not recorded | the top-level package | the build module's folder |
//! | assembly | the assembly of the file's types | not recorded | not recorded (no assemblies) | not recorded (no assemblies) |
//! | `dependencyKind` | `inherits`, `implements`, `attribute`, ... | `import` | `import` | as .NET |
//!
//! A rule whose `from` or `to` narrows by a property that a language it can select does not
//! record is exit 3 naming the rule, the side, the key and the language, unless that side's
//! `language` key leaves the language out: the key would otherwise be false for every module of
//! that language, a silent answer ADR-0014 forbids. A module of a recording language that lacks
//! the property (a core or external module, which no extractor analysed) matches neither the key
//! nor its `Not` form.

use rb_model::Language;

use crate::elements::{Concept, Kind};

/// How a language answers a concept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    /// As `ArchUnitNET` defines it.
    Answerable,
    /// Through the stated mapping.
    Mapped(&'static str),
    /// Not at all, for the stated reason.
    Unanswerable(&'static str),
}

use Capability::{Answerable, Mapped, Unanswerable};

const NO_ASSEMBLIES: Capability = Unanswerable("the language has no assemblies");
const NO_VALUE_TYPES: Capability = Unanswerable("the language has no value types");
const NO_SEALED: Capability = Unanswerable("the language cannot forbid subclassing");
const NO_SUCH_ACCESS: Capability = Unanswerable("the language has no such access level");
const NO_NESTING_KIND: Capability = Unanswerable("how a nested type is declared is not recorded");
const NO_THROWS: Capability = Unanswerable("the language has no checked exceptions");
/// Every extractor records the file a declaration is in.
const SOURCE_PATH: Capability = Mapped("the path of the source file it is declared in");

/// How a TypeScript or JavaScript module answers a concept.
fn typescript(concept: Concept) -> Capability {
    match concept {
        Concept::Public | Concept::Internal => Mapped(
            "reads `export`: an exported declaration is public, any other internal to its module",
        ),
        Concept::Private | Concept::Protected => Mapped(
            "reads the `private` and `protected` modifiers and `#private` names on class members",
        ),
        Concept::ProtectedInternal
        | Concept::PrivateProtected
        | Concept::HaveInternalGetter
        | Concept::HaveProtectedInternalGetter
        | Concept::HavePrivateProtectedGetter
        | Concept::HaveInternalSetter
        | Concept::HaveProtectedInternalSetter
        | Concept::HavePrivateProtectedSetter
        | Concept::PackagePrivate => NO_SUCH_ACCESS,
        Concept::HaveAssemblyQualifiedName
        | Concept::HaveAssemblyQualifiedNameMatching
        | Concept::HaveAssemblyQualifiedNameStartingWith
        | Concept::HaveAssemblyQualifiedNameEndingWith
        | Concept::HaveAssemblyQualifiedNameContaining
        | Concept::ResideInAssembly
        | Concept::ResideInAssemblyMatching => NO_ASSEMBLIES,
        Concept::ResideInPathMatching => SOURCE_PATH,
        Concept::ResideInNamespace | Concept::ResideInNamespaceMatching => {
            Mapped("the namespace is the module's path")
        }
        Concept::HaveAnyAttributes | Concept::OnlyHaveAttributes => Mapped("reads decorators"),
        Concept::HaveAttributeWithArguments
        | Concept::HaveAttributeWithNamedArguments
        | Concept::HaveAnyAttributesWithArguments
        | Concept::HaveAnyAttributesWithNamedArguments => Mapped("reads decorator arguments"),
        Concept::AssignableTo | Concept::ImplementInterface | Concept::ImplementAnyInterfaces => {
            Mapped("reads `extends` and `implements`")
        }
        Concept::Structs | Concept::ValueTypes => NO_VALUE_TYPES,
        Concept::Sealed => NO_SEALED,
        Concept::Record => Unanswerable("the language has no record types"),
        Concept::Immutable | Concept::ReadOnly => {
            Mapped("reads `readonly` fields and get-only accessors")
        }
        Concept::Virtual => Unanswerable("every method can be overridden"),
        Concept::HaveReturnType => Mapped("reads the return type annotation"),
        Concept::HaveDependencyInMethodBodyTo => Mapped("reads `new` expressions in method bodies"),
        Concept::HaveInitOnlySetter => Unanswerable("the language has no init-only setters"),
        Concept::HavePublicGetter
        | Concept::HaveProtectedGetter
        | Concept::HavePrivateGetter
        | Concept::HavePublicSetter
        | Concept::HaveProtectedSetter
        | Concept::HavePrivateSetter
        | Concept::HaveGetter
        | Concept::HaveSetter => Mapped("reads `get` and `set` accessors"),
        Concept::TopLevelClasses => Mapped("a type that is not nested"),
        Concept::MemberClasses
        | Concept::InnerClasses
        | Concept::AnonymousClasses
        | Concept::LocalClasses => NO_NESTING_KIND,
        Concept::Annotations | Concept::MetaAnnotatedWith => {
            Unanswerable("a decorator is a function, not a type")
        }
        Concept::ResideInPackage => Unanswerable(
            "the namespace is a path, which has no packages; use `resideInNamespaceMatching`",
        ),
        Concept::HaveModifier => Mapped(
            "`static`, `abstract`, `readonly` and the access modifiers; any other name is refused",
        ),
        Concept::HaveType | Concept::HaveParameterTypes => Mapped("reads the type annotations"),
        Concept::DeclareThrows => NO_THROWS,
        Concept::HaveOnlyFinalFields => Mapped("every field is `readonly`"),
        Concept::ContainAnyStaticInitializers => {
            Unanswerable("static initialisation blocks are not recorded")
        }
        Concept::AccessField => Unanswerable("reads and writes of properties are not recorded"),
        Concept::AccessAny
        | Concept::OnlyAccess
        | Concept::OnlyCall
        | Concept::CallOwnMethodsAnnotatedWith
        | Concept::CallOwnMethods
        | Concept::AccessedBy
        | Concept::OnlyBeAccessedBy
        | Concept::OnlyBeCalledBy => Mapped("reads the calls whose target is resolved"),
        Concept::DependOnUpperPackages => Mapped("a package is a folder"),
        _ => Answerable,
    }
}

/// How a Python module answers a concept.
fn python(concept: Concept) -> Capability {
    match concept {
        Concept::Public | Concept::Private => {
            Mapped("reads the leading underscore: `_name` is private, any other name public")
        }
        Concept::Protected
        | Concept::Internal
        | Concept::ProtectedInternal
        | Concept::PrivateProtected
        | Concept::PackagePrivate => {
            Unanswerable("the language has only the leading-underscore convention")
        }
        Concept::HaveAssemblyQualifiedName
        | Concept::HaveAssemblyQualifiedNameMatching
        | Concept::HaveAssemblyQualifiedNameStartingWith
        | Concept::HaveAssemblyQualifiedNameEndingWith
        | Concept::HaveAssemblyQualifiedNameContaining
        | Concept::ResideInAssembly
        | Concept::ResideInAssemblyMatching => NO_ASSEMBLIES,
        Concept::ResideInPathMatching => SOURCE_PATH,
        Concept::ResideInNamespace | Concept::ResideInNamespaceMatching => {
            Mapped("the namespace is the dotted module path")
        }
        Concept::HaveAnyAttributes | Concept::OnlyHaveAttributes => Mapped("reads decorators"),
        Concept::HaveAttributeWithArguments
        | Concept::HaveAttributeWithNamedArguments
        | Concept::HaveAnyAttributesWithArguments
        | Concept::HaveAnyAttributesWithNamedArguments => Mapped("reads decorator arguments"),
        Concept::AssignableTo | Concept::ImplementInterface | Concept::ImplementAnyInterfaces => {
            Mapped("reads base classes")
        }
        Concept::Enums => Unanswerable("enumerations are ordinary classes"),
        Concept::Structs | Concept::ValueTypes => NO_VALUE_TYPES,
        Concept::Sealed => NO_SEALED,
        Concept::Record => Unanswerable("the language has no record types"),
        Concept::Abstract => Mapped("an `ABC` base or an `@abstractmethod`"),
        Concept::Immutable => Mapped("`@dataclass(frozen=True)`"),
        Concept::Generic => Unanswerable("generic parameters are not recorded"),
        Concept::Static => Mapped("`@staticmethod` and `@classmethod`"),
        Concept::ReadOnly => Mapped("a `@property` without a setter"),
        Concept::Constructor | Concept::ContainAnyConstructors => Mapped("`__init__`"),
        Concept::Virtual => Unanswerable("every method can be overridden"),
        Concept::HaveReturnType => Unanswerable("return annotations are not recorded"),
        Concept::HaveDependencyInMethodBodyTo | Concept::CallAny | Concept::CalledBy => {
            Unanswerable("method bodies are not analysed")
        }
        Concept::HaveGetter | Concept::HaveSetter => Mapped("`@property` and `@name.setter`"),
        Concept::HaveInitOnlySetter
        | Concept::HavePublicGetter
        | Concept::HaveProtectedGetter
        | Concept::HaveInternalGetter
        | Concept::HaveProtectedInternalGetter
        | Concept::HavePrivateGetter
        | Concept::HavePrivateProtectedGetter
        | Concept::HavePublicSetter
        | Concept::HaveProtectedSetter
        | Concept::HaveInternalSetter
        | Concept::HaveProtectedInternalSetter
        | Concept::HavePrivateSetter
        | Concept::HavePrivateProtectedSetter => {
            Unanswerable("accessors have no access level of their own")
        }
        Concept::TopLevelClasses => Mapped("a class that is not nested"),
        Concept::MemberClasses => Mapped("a class defined in a class body"),
        Concept::InnerClasses | Concept::AnonymousClasses | Concept::LocalClasses => {
            NO_NESTING_KIND
        }
        Concept::Interfaces => {
            Unanswerable("the language has no interfaces; a protocol is a class")
        }
        Concept::Annotations | Concept::MetaAnnotatedWith => {
            Unanswerable("a decorator is a function, not a type")
        }
        Concept::ResideInPackage => Mapped("the package is the dotted module path"),
        Concept::HaveModifier => Mapped("`static` and `abstract`; any other name is refused"),
        Concept::HaveType | Concept::HaveParameterTypes => {
            Unanswerable("type annotations are not recorded")
        }
        Concept::DeclareThrows => NO_THROWS,
        Concept::HaveOnlyFinalFields | Concept::ContainAnyFields => {
            Unanswerable("class attributes are not recorded")
        }
        Concept::HaveOnlyPrivateConstructors => Unanswerable("`__init__` is never private"),
        Concept::ContainAnyStaticInitializers => {
            Unanswerable("the language has no static initialisers")
        }
        Concept::AccessField
        | Concept::AccessAny
        | Concept::OnlyAccess
        | Concept::OnlyCall
        | Concept::CallOwnMethodsAnnotatedWith
        | Concept::CallOwnMethods
        | Concept::AccessedBy
        | Concept::OnlyBeAccessedBy
        | Concept::OnlyBeCalledBy => Unanswerable("method bodies are not analysed"),
        Concept::DependOnUpperPackages => Mapped("a package is a folder"),
        _ => Answerable,
    }
}

/// How a .NET type or member answers a concept: `ArchUnitNET`'s own as it defines them,
/// `ArchUnit`'s additions as far as the language has the thing.
fn dotnet(concept: Concept) -> Capability {
    match concept {
        Concept::PackagePrivate => {
            Unanswerable("`internal` is visible in the assembly, not in the namespace")
        }
        Concept::MemberClasses => Mapped("a nested type"),
        Concept::ResideInPathMatching => SOURCE_PATH,
        Concept::InnerClasses | Concept::AnonymousClasses | Concept::LocalClasses => {
            Unanswerable("a nested type is always a static member of its outer type")
        }
        Concept::Annotations => Mapped("attribute types"),
        Concept::MetaAnnotatedWith => Mapped("reads the attributes on attribute types"),
        Concept::ResideInPackage => Mapped("the package is the namespace"),
        Concept::HaveModifier => Mapped(
            "`static`, `abstract`, the access modifiers, and `final` as `sealed` on a type and `readonly` on a field; any other name is refused",
        ),
        Concept::HaveOnlyFinalFields => Mapped("every field is `readonly`"),
        Concept::DeclareThrows => NO_THROWS,
        Concept::ContainAnyStaticInitializers => Mapped("static constructors"),
        Concept::DependOnUpperPackages => Mapped("a package is a namespace"),
        _ => Answerable,
    }
}

/// How a language answers `haveModifier: name` for objects of `kind`: the row of the table
/// [`Concept::HaveModifier`] is split by the name, since a language records some modifiers and
/// not others. `name` is compared without case.
pub fn modifier(language: Language, kind: Kind, name: &str) -> Capability {
    const ACCESS: [&str; 3] = ["public", "protected", "private"];
    const JAVA: [&str; 11] = [
        "abstract",
        "final",
        "native",
        "private",
        "protected",
        "public",
        "static",
        "synchronized",
        "synthetic",
        "transient",
        "volatile",
    ];
    let name = name.to_ascii_lowercase();
    let name = name.as_str();
    let shared = matches!(name, "static" | "abstract");
    let known = match language {
        Language::Java => JAVA.contains(&name),
        Language::Dotnet => {
            shared
                || ACCESS.contains(&name)
                || name == "internal"
                || (matches!(name, "final" | "sealed") && is_type_kind(kind))
                || (matches!(name, "final" | "readonly") && matches!(kind, Kind::Field))
        }
        Language::Typescript | Language::Javascript => {
            shared || ACCESS.contains(&name) || (name == "readonly" && kind.is_member())
        }
        Language::Python => shared,
    };
    if known {
        Answerable
    } else {
        Unanswerable("the language has no such modifier here, or its extractor does not record it")
    }
}

/// Whether two names are compared with their case (`ArchUnit`) or without (`ArchUnitNET`,
/// `NamingExtensions`); [ADR-0043](../../../docs/adr/0043-archunit-vocabulary-in-the-graph-and-the-rules.md) item 8.
pub const fn names_have_case(language: Option<Language>) -> bool {
    matches!(language, Some(Language::Java))
}

/// Whether an `only…` condition judges a target the run does not define, and whether a nested
/// selector can choose a member of one
/// ([ADR-0043](../../../docs/adr/0043-archunit-vocabulary-in-the-graph-and-the-rules.md) items 10 and 11).
pub const fn judges_outside_the_run(language: Option<Language>) -> bool {
    matches!(language, Some(Language::Java))
}

/// What `dependOnUpperPackages` calls a package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageUnit {
    /// The namespace, whose segments are joined by dots.
    Namespace,
    /// The folder of the file.
    Folder,
}

/// What a package is in `language`; an object without one is known by its file.
pub const fn package_unit(language: Option<Language>) -> PackageUnit {
    match language {
        Some(Language::Java | Language::Dotnet) => PackageUnit::Namespace,
        Some(Language::Typescript | Language::Javascript | Language::Python) | None => {
            PackageUnit::Folder
        }
    }
}

const NO_PROPERTIES: Capability =
    Unanswerable("the language has no properties; a getter is a method, `select.kind: method`");

/// How a Java class answers a concept.
fn java(concept: Concept) -> Capability {
    match concept {
        Concept::Internal | Concept::ProtectedInternal | Concept::PrivateProtected => {
            NO_SUCH_ACCESS
        }
        Concept::HaveAssemblyQualifiedName
        | Concept::HaveAssemblyQualifiedNameMatching
        | Concept::HaveAssemblyQualifiedNameStartingWith
        | Concept::HaveAssemblyQualifiedNameEndingWith
        | Concept::HaveAssemblyQualifiedNameContaining
        | Concept::ResideInAssembly
        | Concept::ResideInAssemblyMatching => NO_ASSEMBLIES,
        Concept::ResideInPathMatching => SOURCE_PATH,
        Concept::ResideInNamespace | Concept::ResideInNamespaceMatching => {
            Mapped("the namespace is the package")
        }
        Concept::HaveAnyAttributes | Concept::OnlyHaveAttributes => Mapped("reads annotations"),
        Concept::HaveAttributeWithArguments | Concept::HaveAnyAttributesWithArguments => {
            Mapped("the argument is the annotation's `value` element")
        }
        Concept::HaveAttributeWithNamedArguments | Concept::HaveAnyAttributesWithNamedArguments => {
            Mapped("the named arguments are the annotation's elements")
        }
        Concept::Structs | Concept::ValueTypes => NO_VALUE_TYPES,
        Concept::Sealed => Mapped("a `final` class, or one with a `permits` clause"),
        Concept::Immutable => Mapped("every field is `final`"),
        Concept::ReadOnly => Mapped("a `final` field"),
        Concept::Virtual => Mapped("a method that is not `final`, `static` or `private`"),
        Concept::ResideInPackage => Mapped("`ArchUnit`'s package identifiers"),
        Concept::HavePropertyMemberWithName
        | Concept::HaveGetter
        | Concept::HaveSetter
        | Concept::HaveInitOnlySetter
        | Concept::HavePublicGetter
        | Concept::HaveProtectedGetter
        | Concept::HaveInternalGetter
        | Concept::HaveProtectedInternalGetter
        | Concept::HavePrivateGetter
        | Concept::HavePrivateProtectedGetter
        | Concept::HavePublicSetter
        | Concept::HaveProtectedSetter
        | Concept::HaveInternalSetter
        | Concept::HaveProtectedInternalSetter
        | Concept::HavePrivateSetter
        | Concept::HavePrivateProtectedSetter => NO_PROPERTIES,
        _ => Answerable,
    }
}

/// What a slice groups in a language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliceUnit {
    /// Its types by namespace, joined by their dependencies, as `ArchUnitNET`'s slices are.
    Types,
    /// Its modules, by path or dotted name, joined by their imports: the design's path pattern
    /// for TypeScript and dotted module pattern for Python, where an import is the dependency.
    Modules,
}

/// What a slice groups in `language`.
pub fn slice_unit(language: Language) -> SliceUnit {
    match language {
        Language::Dotnet | Language::Java => SliceUnit::Types,
        Language::Typescript | Language::Javascript | Language::Python => SliceUnit::Modules,
    }
}

/// How a pattern over namespaces, a slice rule's `matching` or a diagram's stereotype, is read in
/// a language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NamespacePattern {
    /// As `ArchUnitNET` reads it: a slice is all of the text between what stands before the
    /// asterisks and what stands after them, and a stereotype is a regular expression.
    Rewritten,
    /// As `ArchUnit` reads it: a package identifier, whose captured groups are the slice.
    PackageIdentifier,
}

/// How a pattern over namespaces is read in `language`
/// ([ADR-0043](../../../docs/adr/0043-archunit-vocabulary-in-the-graph-and-the-rules.md) item 8).
pub fn namespace_pattern(language: Language) -> NamespacePattern {
    match language {
        Language::Java => NamespacePattern::PackageIdentifier,
        Language::Dotnet | Language::Typescript | Language::Javascript | Language::Python => {
            NamespacePattern::Rewritten
        }
    }
}

/// How `language` answers `concept`.
pub fn capability(concept: Concept, language: Language) -> Capability {
    match language {
        Language::Dotnet => dotnet(concept),
        Language::Typescript | Language::Javascript => typescript(concept),
        Language::Python => python(concept),
        Language::Java => java(concept),
    }
}

/// Whether a concept means anything for the objects a `select.kind` selects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applicability {
    /// It does.
    Applies,
    /// It does not, for the stated reason.
    DoesNotApply(&'static str),
}

use Applicability::{Applies, DoesNotApply};

/// The kinds that select types: `ArchUnitNET`'s `Types()`, `Classes()`, `Interfaces()`,
/// `Attributes()`.
const fn is_type_kind(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Type | Kind::Class | Kind::Interface | Kind::Attribute
    )
}

/// The reason a concept of a type's shape does not apply to `kind`.
const fn not_a_type(kind: Kind) -> Applicability {
    match kind {
        Kind::Module => DoesNotApply("a module is not a type"),
        Kind::Function => DoesNotApply("a function is not a type"),
        _ => DoesNotApply("a member is not a type"),
    }
}

/// Whether `concept` means anything for the objects `kind` selects. Total: every concept has a
/// cell for every kind.
#[expect(
    clippy::too_many_lines,
    reason = "one arm per group of concepts, kept in one table as the capability table is"
)]
pub const fn applicability(concept: Concept, kind: Kind) -> Applicability {
    let types = is_type_kind(kind);
    let member = kind.is_member();
    match concept {
        // Every object has an identity, a name, a full name, a namespace, a file and dependencies.
        Concept::Identity
        | Concept::Exist
        | Concept::HaveName
        | Concept::HaveNameMatching
        | Concept::HaveNameStartingWith
        | Concept::HaveNameEndingWith
        | Concept::HaveNameContaining
        | Concept::HaveFullName
        | Concept::HaveFullNameMatching
        | Concept::HaveFullNameStartingWith
        | Concept::HaveFullNameEndingWith
        | Concept::HaveFullNameContaining
        | Concept::ResideInNamespace
        | Concept::ResideInNamespaceMatching
        | Concept::ResideInPathMatching
        | Concept::DependOnAny
        | Concept::OnlyDependOn
        | Concept::ResideInPackage
        | Concept::TransitivelyDependOn
        | Concept::DependOnUpperPackages
        | Concept::ContainNumberOfElements => Applies,
        // Every declaration has these; a module is a file, not a declaration.
        Concept::Public
        | Concept::Private
        | Concept::Protected
        | Concept::Internal
        | Concept::ProtectedInternal
        | Concept::PrivateProtected
        | Concept::PackagePrivate => match kind {
            Kind::Module => DoesNotApply("a module has no visibility of its own"),
            _ => Applies,
        },
        Concept::HaveAssemblyQualifiedName
        | Concept::HaveAssemblyQualifiedNameMatching
        | Concept::HaveAssemblyQualifiedNameStartingWith
        | Concept::HaveAssemblyQualifiedNameEndingWith
        | Concept::HaveAssemblyQualifiedNameContaining
        | Concept::ResideInAssembly
        | Concept::ResideInAssemblyMatching => match kind {
            Kind::Module => DoesNotApply("a module is not in an assembly; its types are"),
            _ => Applies,
        },
        Concept::HaveAnyAttributes
        | Concept::OnlyHaveAttributes
        | Concept::HaveAttributeWithArguments
        | Concept::HaveAttributeWithNamedArguments
        | Concept::HaveAnyAttributesWithArguments
        | Concept::HaveAnyAttributesWithNamedArguments
        | Concept::MetaAnnotatedWith => match kind {
            Kind::Module => DoesNotApply("a module carries no attributes; its declarations do"),
            _ => Applies,
        },
        Concept::CallAny
        | Concept::AccessAny
        | Concept::AccessField
        | Concept::OnlyAccess
        | Concept::OnlyCall
        | Concept::CallOwnMethodsAnnotatedWith
        | Concept::CallOwnMethods => match kind {
            Kind::Module => DoesNotApply("a module makes no calls; its members do"),
            _ => Applies,
        },
        // The shape of a type.
        Concept::AssignableTo
        | Concept::ImplementInterface
        | Concept::ImplementAnyInterfaces
        | Concept::Enums
        | Concept::Structs
        | Concept::ValueTypes
        | Concept::Nested
        | Concept::NestedIn
        | Concept::HaveMemberWithName
        | Concept::HaveFieldMemberWithName
        | Concept::HaveMethodMemberWithName
        | Concept::HavePropertyMemberWithName
        | Concept::Generic
        | Concept::TopLevelClasses
        | Concept::MemberClasses
        | Concept::InnerClasses
        | Concept::AnonymousClasses
        | Concept::LocalClasses
        | Concept::Interfaces
        | Concept::Annotations
        | Concept::AssignableFrom
        | Concept::BelongToAnyOf
        | Concept::HaveOnlyFinalFields
        | Concept::HaveOnlyPrivateConstructors
        | Concept::ContainAnyMembers
        | Concept::ContainAnyFields
        | Concept::ContainAnyMethods
        | Concept::ContainAnyConstructors
        | Concept::ContainAnyCodeUnits
        | Concept::ContainAnyStaticInitializers => {
            if types {
                Applies
            } else {
                not_a_type(kind)
            }
        }
        // Classes only: an interface is never sealed and never a record.
        Concept::Sealed | Concept::Record => match kind {
            Kind::Interface => DoesNotApply("an interface is neither sealed nor a record"),
            _ if types => Applies,
            _ => not_a_type(kind),
        },
        // Types and the members that can be abstract.
        Concept::Abstract => match kind {
            Kind::Field => DoesNotApply("a field cannot be abstract"),
            _ if types || member => Applies,
            _ => not_a_type(kind),
        },
        Concept::Static | Concept::Immutable | Concept::HaveModifier => {
            if types || member {
                Applies
            } else {
                not_a_type(kind)
            }
        }
        // What uses an object: a dependency names a type or a module, an access a member too.
        Concept::OnlyHaveDependents => {
            if member {
                DoesNotApply("a dependency names a type; use `onlyBeAccessedBy` for a member")
            } else {
                Applies
            }
        }
        Concept::AccessedBy | Concept::OnlyBeAccessedBy => match kind {
            Kind::Module => DoesNotApply("a module is imported; its members are accessed"),
            _ => Applies,
        },
        // Members.
        Concept::HaveType => match kind {
            Kind::Member | Kind::Field | Kind::Property => Applies,
            Kind::Method | Kind::CodeUnit => {
                DoesNotApply("a method has a return type; use `haveReturnType`")
            }
            _ => DoesNotApply("only a field or property has a type"),
        },
        Concept::CodeUnits | Concept::DeclaredIn => {
            if member {
                Applies
            } else {
                DoesNotApply("only a member is declared in a type")
            }
        }
        Concept::ReadOnly => match kind {
            Kind::Member | Kind::Field | Kind::Property => Applies,
            Kind::Method | Kind::CodeUnit => {
                DoesNotApply("a method is never read-only; a field or property is")
            }
            _ => DoesNotApply("only a field or property is read-only"),
        },
        Concept::Virtual => match kind {
            Kind::Member | Kind::Method | Kind::CodeUnit | Kind::Property => Applies,
            Kind::Field => DoesNotApply("a field cannot be virtual"),
            _ => DoesNotApply("only a method or property is virtual"),
        },
        Concept::Constructor
        | Concept::HaveReturnType
        | Concept::HaveDependencyInMethodBodyTo
        | Concept::CalledBy
        | Concept::OnlyBeCalledBy
        | Concept::HaveParameterTypes
        | Concept::DeclareThrows => match kind {
            Kind::Member | Kind::Method | Kind::CodeUnit => Applies,
            _ => DoesNotApply("only a method has this"),
        },
        Concept::HaveGetter
        | Concept::HaveSetter
        | Concept::HaveInitOnlySetter
        | Concept::HavePublicGetter
        | Concept::HaveProtectedGetter
        | Concept::HaveInternalGetter
        | Concept::HaveProtectedInternalGetter
        | Concept::HavePrivateGetter
        | Concept::HavePrivateProtectedGetter
        | Concept::HavePublicSetter
        | Concept::HaveProtectedSetter
        | Concept::HaveInternalSetter
        | Concept::HaveProtectedInternalSetter
        | Concept::HavePrivateSetter
        | Concept::HavePrivateProtectedSetter => match kind {
            Kind::Member | Kind::Property => Applies,
            _ => DoesNotApply("only a property has accessors"),
        },
        // A diagram's components name the namespaces of types and functions.
        Concept::AdhereToPlantUmlDiagram => match kind {
            Kind::Function => Applies,
            _ if types => Applies,
            _ => DoesNotApply(
                "a diagram's components hold types; select `type`, `class`, `interface`, `attribute` or `function`",
            ),
        },
    }
}

/// What a module object's namespace is, per language: the mapping the capability table's
/// `resideInNamespace` rows state, applied to `kind: module`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModuleNamespace {
    /// The module's path (`source`), as a TypeScript type's namespace is its file.
    Path,
    /// The module's `namespaces[]`: a Python module's dotted name, the namespaces a .NET file
    /// declares; a test holds when any of them does.
    Namespaces,
}

/// What the namespace of a module in `language` is; a module without a language (a core or
/// external module) is known by its path.
pub const fn module_namespace(language: Option<Language>) -> ModuleNamespace {
    match language {
        Some(Language::Python | Language::Dotnet | Language::Java) => ModuleNamespace::Namespaces,
        Some(Language::Typescript | Language::Javascript) | None => ModuleNamespace::Path,
    }
}

/// A module or edge property a cross-language dependency key reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ModuleProperty {
    /// `namespaces[]`, read by `namespace` and `namespaceNot`.
    Namespaces,
    /// `project`, read by `project` and `projectNot`.
    Project,
    /// The assembly of the code-layer types in the module's file, read by `assembly` and
    /// `assemblyNot`.
    Assembly,
    /// The edge's `dependencyKind`, read by `dependencyKind` and `dependencyKindNot`.
    DependencyKind,
}

impl ModuleProperty {
    /// The property a cross-language key reads, by the key's configuration spelling; `None`
    /// for `language`, which every extractor records, and for any other key.
    pub fn of_key(key: &str) -> Option<Self> {
        match key {
            "namespace" | "namespaceNot" => Some(Self::Namespaces),
            "project" | "projectNot" => Some(Self::Project),
            "assembly" | "assemblyNot" => Some(Self::Assembly),
            "dependencyKind" | "dependencyKindNot" => Some(Self::DependencyKind),
            _ => None,
        }
    }
}

/// Whether a language's extractor records a property.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recorded {
    /// It does, with what it records.
    Yes(&'static str),
    /// It does not, for the stated reason.
    No(&'static str),
}

/// Whether the extractor of `language` records `property` on the modules (or, for
/// `dependencyKind`, the edges) it writes. Total: every language has a cell for every property.
pub const fn records(language: Language, property: ModuleProperty) -> Recorded {
    use ModuleProperty::{Assembly, DependencyKind, Namespaces, Project};
    use Recorded::{No, Yes};
    const NO_NAMESPACES: Recorded =
        No("a TypeScript or JavaScript module has no namespaces; narrow it by `path`");
    const NO_PROJECT: Recorded =
        No("a TypeScript or JavaScript module records no project; narrow it by `path`");
    match (language, property) {
        (Language::Dotnet, Namespaces) => Yes("the namespaces the file declares"),
        (Language::Dotnet, Project) => Yes("the `.csproj` (or loaded assembly) path"),
        (Language::Dotnet, Assembly) => Yes("the assembly of the file's types"),
        (Language::Dotnet, DependencyKind) => {
            Yes("`inherits`, `implements`, `attribute` and the other .NET kinds")
        }
        (Language::Java, Namespaces) => Yes("the package"),
        (Language::Java, Project) => Yes("the build module's folder"),
        (Language::Java, DependencyKind) => {
            Yes("`inherits`, `implements`, `attribute` and the other Java kinds")
        }
        (Language::Python, Namespaces) => Yes("the dotted module name"),
        (Language::Python, Project) => Yes("the top-level package"),
        (Language::Python | Language::Java, Assembly) => No("the language has no assemblies"),
        (Language::Typescript | Language::Javascript, Namespaces) => NO_NAMESPACES,
        (Language::Typescript | Language::Javascript, Project) => NO_PROJECT,
        (Language::Typescript | Language::Javascript, Assembly) => {
            No("the language has no assemblies")
        }
        (Language::Python | Language::Typescript | Language::Javascript, DependencyKind) => {
            Yes("`import`")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_concept_has_a_row_for_every_language() {
        for concept in Concept::all() {
            for language in [
                Language::Dotnet,
                Language::Typescript,
                Language::Javascript,
                Language::Python,
                Language::Java,
            ] {
                // The table is total by construction; this pins that a mapping or a reason is
                // never empty.
                match capability(concept, language) {
                    Answerable => {}
                    Mapped(text) | Unanswerable(text) => {
                        assert!(!text.is_empty(), "{concept:?} {language:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn dotnet_answers_everything_archunitnet_has() {
        let own = Concept::all()
            .take_while(|c| *c != Concept::PackagePrivate)
            .collect::<Vec<_>>();
        assert_eq!(own.len(), 77);
        for concept in own {
            assert_eq!(
                capability(concept, Language::Dotnet),
                Answerable,
                "{concept:?}"
            );
        }
    }

    #[test]
    fn archunits_additions_are_refused_where_a_language_has_no_such_thing() {
        let refused = |language: Language| -> Vec<Concept> {
            Concept::all()
                .skip_while(|c| *c != Concept::PackagePrivate)
                .filter(|c| matches!(capability(*c, language), Unanswerable(_)))
                .collect()
        };
        assert_eq!(refused(Language::Java), []);
        assert_eq!(
            refused(Language::Dotnet),
            [
                Concept::PackagePrivate,
                Concept::InnerClasses,
                Concept::AnonymousClasses,
                Concept::LocalClasses,
                Concept::DeclareThrows,
            ]
        );
        assert_eq!(
            refused(Language::Typescript),
            [
                Concept::PackagePrivate,
                Concept::MemberClasses,
                Concept::InnerClasses,
                Concept::AnonymousClasses,
                Concept::LocalClasses,
                Concept::Annotations,
                Concept::ResideInPackage,
                Concept::MetaAnnotatedWith,
                Concept::DeclareThrows,
                Concept::ContainAnyStaticInitializers,
                Concept::AccessField,
            ]
        );
        assert_eq!(
            refused(Language::Python),
            [
                Concept::PackagePrivate,
                Concept::InnerClasses,
                Concept::AnonymousClasses,
                Concept::LocalClasses,
                Concept::Interfaces,
                Concept::Annotations,
                Concept::MetaAnnotatedWith,
                Concept::HaveType,
                Concept::HaveParameterTypes,
                Concept::DeclareThrows,
                Concept::HaveOnlyFinalFields,
                Concept::HaveOnlyPrivateConstructors,
                Concept::ContainAnyFields,
                Concept::ContainAnyStaticInitializers,
                Concept::AccessField,
                Concept::AccessAny,
                Concept::OnlyAccess,
                Concept::OnlyCall,
                Concept::CallOwnMethodsAnnotatedWith,
                Concept::CallOwnMethods,
                Concept::AccessedBy,
                Concept::OnlyBeAccessedBy,
                Concept::OnlyBeCalledBy,
            ]
        );
    }

    #[test]
    fn a_modifier_is_answered_by_name_language_and_kind() {
        let known = |language: Language, kind: Kind, name: &str| {
            modifier(language, kind, name) == Answerable
        };
        for name in ["static", "abstract"] {
            for language in [
                Language::Java,
                Language::Dotnet,
                Language::Typescript,
                Language::Javascript,
                Language::Python,
            ] {
                assert!(known(language, Kind::Method, name), "{language:?} {name}");
            }
        }
        let table = [
            (Language::Java, Kind::Field, "TRANSIENT", true),
            (Language::Java, Kind::Method, "synchronized", true),
            (Language::Java, Kind::Method, "readonly", false),
            (Language::Dotnet, Kind::Class, "final", true),
            (Language::Dotnet, Kind::Class, "sealed", true),
            (Language::Dotnet, Kind::Class, "readonly", false),
            (Language::Dotnet, Kind::Field, "final", true),
            (Language::Dotnet, Kind::Field, "readonly", true),
            (Language::Dotnet, Kind::Field, "sealed", false),
            (Language::Dotnet, Kind::Method, "final", false),
            (Language::Dotnet, Kind::Method, "internal", true),
            (Language::Dotnet, Kind::Field, "volatile", false),
            (Language::Typescript, Kind::Field, "readonly", true),
            (Language::Typescript, Kind::Class, "readonly", false),
            (Language::Typescript, Kind::Method, "private", true),
            (Language::Typescript, Kind::Method, "final", false),
            (Language::Python, Kind::Method, "private", false),
        ];
        for (language, kind, name, want) in table {
            assert_eq!(
                known(language, kind, name),
                want,
                "{language:?} {kind:?} {name}"
            );
        }
    }

    #[test]
    fn java_alone_reads_names_and_targets_as_archunit_does() {
        for language in [
            Some(Language::Dotnet),
            Some(Language::Typescript),
            Some(Language::Javascript),
            Some(Language::Python),
            None,
        ] {
            assert!(!names_have_case(language), "{language:?}");
            assert!(!judges_outside_the_run(language), "{language:?}");
        }
        assert!(names_have_case(Some(Language::Java)));
        assert!(judges_outside_the_run(Some(Language::Java)));
        for (language, unit) in [
            (Some(Language::Java), PackageUnit::Namespace),
            (Some(Language::Dotnet), PackageUnit::Namespace),
            (Some(Language::Python), PackageUnit::Folder),
            (Some(Language::Typescript), PackageUnit::Folder),
            (Some(Language::Javascript), PackageUnit::Folder),
            (None, PackageUnit::Folder),
        ] {
            assert_eq!(package_unit(language), unit, "{language:?}");
        }
    }

    #[test]
    fn every_concept_has_a_cell_for_every_kind_and_the_kinds_are_right() {
        let applies = |concept: Concept| -> Vec<&'static str> {
            Kind::ALL
                .into_iter()
                .filter(|k| applicability(concept, *k) == Applies)
                .map(Kind::as_str)
                .collect()
        };
        for concept in Concept::all() {
            for kind in Kind::ALL {
                if let DoesNotApply(why) = applicability(concept, kind) {
                    assert!(!why.is_empty(), "{concept:?} {kind:?}");
                }
            }
        }
        let everything = Kind::ALL.map(Kind::as_str).to_vec();
        let code: Vec<&str> = everything
            .iter()
            .copied()
            .filter(|k| *k != "module")
            .collect();
        let types = ["type", "class", "interface", "attribute"];
        for concept in [
            Concept::Identity,
            Concept::Exist,
            Concept::HaveName,
            Concept::HaveFullNameMatching,
            Concept::ResideInNamespace,
            Concept::ResideInNamespaceMatching,
            Concept::ResideInPathMatching,
            Concept::DependOnAny,
            Concept::OnlyDependOn,
        ] {
            assert_eq!(applies(concept), everything, "{concept:?}");
        }
        for concept in [
            Concept::Public,
            Concept::PrivateProtected,
            Concept::HaveAssemblyQualifiedName,
            Concept::ResideInAssembly,
            Concept::HaveAnyAttributes,
            Concept::HaveAnyAttributesWithNamedArguments,
            Concept::CallAny,
        ] {
            assert_eq!(applies(concept), code, "{concept:?}");
        }
        for concept in [
            Concept::AssignableTo,
            Concept::Enums,
            Concept::Nested,
            Concept::HaveMemberWithName,
            Concept::Generic,
        ] {
            assert_eq!(applies(concept), types, "{concept:?}");
        }
        for concept in [Concept::Sealed, Concept::Record] {
            assert_eq!(
                applies(concept),
                ["type", "class", "attribute"],
                "{concept:?}"
            );
        }
    }

    fn kinds_of(concept: Concept) -> Vec<&'static str> {
        Kind::ALL
            .into_iter()
            .filter(|k| applicability(concept, *k) == Applies)
            .map(Kind::as_str)
            .collect()
    }

    #[test]
    fn member_concepts_apply_to_the_member_kinds_that_have_them() {
        let applies = kinds_of;
        assert_eq!(
            applies(Concept::Abstract),
            [
                "type",
                "class",
                "interface",
                "attribute",
                "member",
                "method",
                "property",
                "codeUnit"
            ]
        );
        for concept in [Concept::Static, Concept::Immutable] {
            assert_eq!(
                applies(concept),
                [
                    "type",
                    "class",
                    "interface",
                    "attribute",
                    "member",
                    "field",
                    "method",
                    "property",
                    "codeUnit"
                ],
                "{concept:?}"
            );
        }
        assert_eq!(
            applies(Concept::DeclaredIn),
            ["member", "field", "method", "property", "codeUnit"]
        );
        assert_eq!(applies(Concept::ReadOnly), ["member", "field", "property"]);
        assert_eq!(
            applies(Concept::Virtual),
            ["member", "method", "property", "codeUnit"]
        );
        for concept in [
            Concept::Constructor,
            Concept::HaveReturnType,
            Concept::HaveDependencyInMethodBodyTo,
            Concept::CalledBy,
        ] {
            assert_eq!(
                applies(concept),
                ["member", "method", "codeUnit"],
                "{concept:?}"
            );
        }
        for concept in [
            Concept::HaveGetter,
            Concept::HaveInitOnlySetter,
            Concept::HavePrivateProtectedSetter,
        ] {
            assert_eq!(applies(concept), ["member", "property"], "{concept:?}");
        }
        assert_eq!(
            applies(Concept::AdhereToPlantUmlDiagram),
            ["type", "class", "interface", "attribute", "function"]
        );
        assert!(matches!(
            applicability(Concept::Sealed, Kind::Method),
            DoesNotApply(why) if why.contains("member")
        ));
        assert!(matches!(
            applicability(Concept::Sealed, Kind::Module),
            DoesNotApply(why) if why.contains("module")
        ));
        assert!(matches!(
            applicability(Concept::Enums, Kind::Function),
            DoesNotApply(why) if why.contains("function")
        ));
        assert!(matches!(
            applicability(Concept::Public, Kind::Module),
            DoesNotApply(why) if why.contains("visibility")
        ));
    }

    #[test]
    fn archunits_concepts_apply_to_the_kinds_that_have_them() {
        let applies = kinds_of;
        for concept in [
            Concept::CodeUnits,
            Concept::OnlyBeAccessedBy,
            Concept::AccessAny,
            Concept::HaveModifier,
        ] {
            assert!(applies(concept).contains(&"codeUnit"), "{concept:?}");
            assert!(!applies(concept).contains(&"module"), "{concept:?}");
        }
        for concept in [Concept::DeclareThrows, Concept::HaveParameterTypes] {
            assert_eq!(applies(concept), ["member", "method", "codeUnit"]);
        }
        assert_eq!(applies(Concept::HaveType), ["member", "field", "property"]);
        assert_eq!(
            applies(Concept::OnlyHaveDependents),
            [
                "type",
                "class",
                "interface",
                "attribute",
                "function",
                "module"
            ]
        );
        assert_eq!(
            applies(Concept::ContainAnyMembers),
            ["type", "class", "interface", "attribute"]
        );
        assert_eq!(applies(Concept::TransitivelyDependOn).len(), 11);
    }

    #[test]
    fn a_module_namespace_is_its_path_or_its_namespaces() {
        assert_eq!(
            module_namespace(Some(Language::Typescript)),
            ModuleNamespace::Path
        );
        assert_eq!(
            module_namespace(Some(Language::Javascript)),
            ModuleNamespace::Path
        );
        assert_eq!(module_namespace(None), ModuleNamespace::Path);
        assert_eq!(
            module_namespace(Some(Language::Python)),
            ModuleNamespace::Namespaces
        );
        assert_eq!(
            module_namespace(Some(Language::Dotnet)),
            ModuleNamespace::Namespaces
        );
        assert_eq!(
            module_namespace(Some(Language::Java)),
            ModuleNamespace::Namespaces
        );
    }

    #[test]
    fn what_each_extractor_records() {
        use ModuleProperty::{Assembly, DependencyKind, Namespaces, Project};
        let recorded = |language: Language| -> Vec<ModuleProperty> {
            [Namespaces, Project, Assembly, DependencyKind]
                .into_iter()
                .filter(|p| matches!(records(language, *p), Recorded::Yes(_)))
                .collect()
        };
        assert_eq!(
            recorded(Language::Dotnet),
            [Namespaces, Project, Assembly, DependencyKind]
        );
        for language in [Language::Python, Language::Java] {
            assert_eq!(
                recorded(language),
                [Namespaces, Project, DependencyKind],
                "{language:?}"
            );
        }
        for language in [Language::Typescript, Language::Javascript] {
            assert_eq!(recorded(language), [DependencyKind], "{language:?}");
            assert!(matches!(
                records(language, Namespaces),
                Recorded::No(why) if why.contains("path")
            ));
        }
        for language in [
            Language::Dotnet,
            Language::Typescript,
            Language::Javascript,
            Language::Python,
            Language::Java,
        ] {
            for property in [Namespaces, Project, Assembly, DependencyKind] {
                let (Recorded::Yes(text) | Recorded::No(text)) = records(language, property);
                assert!(!text.is_empty(), "{language:?} {property:?}");
            }
        }
        let keys = [
            ("namespace", Some(Namespaces)),
            ("namespaceNot", Some(Namespaces)),
            ("project", Some(Project)),
            ("projectNot", Some(Project)),
            ("assembly", Some(Assembly)),
            ("assemblyNot", Some(Assembly)),
            ("dependencyKind", Some(DependencyKind)),
            ("dependencyKindNot", Some(DependencyKind)),
            ("language", None),
            ("path", None),
        ];
        for (key, property) in keys {
            assert_eq!(ModuleProperty::of_key(key), property, "{key}");
        }
    }

    #[test]
    fn slices_group_types_in_dotnet_and_modules_elsewhere() {
        assert_eq!(slice_unit(Language::Dotnet), SliceUnit::Types);
        assert_eq!(slice_unit(Language::Java), SliceUnit::Types);
        for language in [Language::Typescript, Language::Javascript, Language::Python] {
            assert_eq!(slice_unit(language), SliceUnit::Modules, "{language:?}");
            assert_eq!(namespace_pattern(language), NamespacePattern::Rewritten);
        }
        assert_eq!(
            namespace_pattern(Language::Dotnet),
            NamespacePattern::Rewritten
        );
        assert_eq!(
            namespace_pattern(Language::Java),
            NamespacePattern::PackageIdentifier
        );
    }

    #[test]
    fn the_design_mappings_hold() {
        assert!(
            matches!(capability(Concept::Public, Language::Typescript), Mapped(t) if t.contains("export"))
        );
        assert!(
            matches!(capability(Concept::Private, Language::Python), Mapped(t) if t.contains("underscore"))
        );
        assert!(
            matches!(capability(Concept::HaveAnyAttributes, Language::Python), Mapped(t) if t.contains("decorators"))
        );
        assert!(matches!(
            capability(Concept::Sealed, Language::Typescript),
            Unanswerable(_)
        ));
        assert!(matches!(
            capability(Concept::Sealed, Language::Python),
            Unanswerable(_)
        ));
        assert_eq!(
            capability(Concept::HaveName, Language::Javascript),
            Answerable
        );
    }
}
