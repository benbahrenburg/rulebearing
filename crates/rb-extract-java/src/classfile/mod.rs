//! The class-file reader (JVMS chapter 4): the structures `ArchUnit` reads, and no others.
//!
//! - Architecture: [Security posture](../../../../docs/architecture.md#security-posture)
//! - Decision: [ADR-0042](../../../../docs/adr/0042-the-java-class-file-reader-is-hand-written.md)
//! - Plan: [0006 § 1.4.1](../../../../docs/plans/pending/0006-java-archunit.md#141-what-the-reader-reads)
//! - Requirement: [FR-EXT-JV-02](../../../../docs/prd.md#fr-ext-jv-02)
//!
//! | Structure | Needed by |
//! | --- | --- |
//! | access flags, `this_class`, `super_class`, `interfaces`, fields, methods | every type and member, `inherits`, `implements`, `field`, `signature` |
//! | `SourceFile`, `LineNumberTable` | attribution and lines |
//! | `InnerClasses`, `EnclosingMethod` | `areNested`, `areMemberClasses`, `areLocalClasses`, `areAnonymousClasses`, a nested class's own modifiers and simple name |
//! | `Signature` | generic arguments and bounds |
//! | `RuntimeVisibleAnnotations`, `RuntimeInvisibleAnnotations`, their parameter twins, `AnnotationDefault` | `haveAnyAttributes`, `areMetaAnnotatedWith`, `attribute` edges |
//! | `Exceptions` | `declareThrows` |
//! | `Record`, `PermittedSubclasses` | `areRecord`, `areSealed` |
//! | `Code`, `BootstrapMethods` | [`code`]: calls, field accesses, method references, lambdas, `instanceof`, class literals, `catch` |
//!
//! Anything else is skipped by its length, so a class file with an attribute of a newer JDK
//! still parses.

pub mod code;
pub mod pool;

use crate::bytes::{Read, Reader};
use crate::descriptor::{self, JavaType, dotted};
use code::{Body, Reference};
use pool::{MemberRef, Pool};

/// Access flags (JVMS tables 4.1-B, 4.5-A, 4.6-A and 4.7.6-A).
pub mod flags {
    /// `public`
    pub const PUBLIC: u16 = 0x0001;
    /// `private`
    pub const PRIVATE: u16 = 0x0002;
    /// `protected`
    pub const PROTECTED: u16 = 0x0004;
    /// `static`
    pub const STATIC: u16 = 0x0008;
    /// `final`
    pub const FINAL: u16 = 0x0010;
    /// `synchronized`, on a method.
    pub const SYNCHRONIZED: u16 = 0x0020;
    /// `volatile`, on a field.
    pub const VOLATILE: u16 = 0x0040;
    /// A bridge method.
    pub const BRIDGE: u16 = 0x0040;
    /// `transient`, on a field.
    pub const TRANSIENT: u16 = 0x0080;
    /// `native`, on a method.
    pub const NATIVE: u16 = 0x0100;
    /// An interface.
    pub const INTERFACE: u16 = 0x0200;
    /// `abstract`
    pub const ABSTRACT: u16 = 0x0400;
    /// Made by the compiler.
    pub const SYNTHETIC: u16 = 0x1000;
    /// An annotation type.
    pub const ANNOTATION: u16 = 0x2000;
    /// An enum, or an enum constant.
    pub const ENUM: u16 = 0x4000;
    /// A module.
    pub const MODULE: u16 = 0x8000;
}

/// How deep annotation values may nest in one another.
pub const MAX_ANNOTATION_DEPTH: usize = 64;

/// A class file, as far as it is read. Class names are dotted binary names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClassFile {
    /// The class file format's major version: 52 for Java 8, 65 for 21, 69 for 25.
    pub major: u16,
    /// The class's name (`com.x.Outer$Inner`).
    pub name: String,
    /// Its access flags; for a member class, the ones it was declared with.
    pub access: u16,
    /// The superclass; `None` for an interface, as `Class.getSuperclass()` has it.
    pub super_class: Option<String>,
    /// The interfaces it names.
    pub interfaces: Vec<String>,
    /// The fields.
    pub fields: Vec<Field>,
    /// The methods, constructors and static initialiser.
    pub methods: Vec<Method>,
    /// `SourceFile`: a file name without a folder.
    pub source_file: Option<String>,
    /// How it is nested, when it is.
    pub nesting: Option<Nesting>,
    /// `Signature`.
    pub signature: Option<String>,
    /// Its annotations.
    pub annotations: Vec<Annotation>,
    /// The subclasses it permits.
    pub permitted: Vec<String>,
    /// A record.
    pub record: bool,
}

/// How a class is nested.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Nesting {
    /// The enclosing class.
    pub outer: String,
    /// The simple name; `None` for an anonymous class.
    pub simple_name: Option<String>,
    /// Declared directly in a class's body.
    pub member: bool,
}

/// A field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    /// Access flags.
    pub access: u16,
    /// Its name.
    pub name: String,
    /// Its type.
    pub ty: JavaType,
    /// `Signature`.
    pub signature: Option<String>,
    /// Its annotations.
    pub annotations: Vec<Annotation>,
}

/// A method, constructor (`<init>`) or static initialiser (`<clinit>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Method {
    /// Access flags.
    pub access: u16,
    /// Its name.
    pub name: String,
    /// Its descriptor, which with its name identifies it.
    pub descriptor: String,
    /// Its types.
    pub ty: descriptor::MethodType,
    /// `Signature`.
    pub signature: Option<String>,
    /// The exceptions it declares.
    pub throws: Vec<String>,
    /// Its annotations.
    pub annotations: Vec<Annotation>,
    /// The annotations of its parameters.
    pub parameter_annotations: Vec<Annotation>,
    /// The body; `None` for an abstract or native method.
    pub body: Option<Body>,
}

/// An annotation with its element values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Annotation {
    /// The annotation type.
    pub ty: String,
    /// Each element given, in order.
    pub elements: Vec<(String, Value)>,
}

/// An annotation element's value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// A primitive or a string, as text.
    Constant(String),
    /// An enum constant: its type and name.
    Enum(String, String),
    /// A class literal.
    Class(JavaType),
    /// A nested annotation.
    Annotation(Annotation),
    /// An array.
    Array(Vec<Value>),
}

impl Value {
    /// The value as text, an array as one text per element.
    pub fn texts(&self) -> Vec<String> {
        match self {
            Self::Constant(text) => vec![text.clone()],
            Self::Enum(ty, name) => vec![format!("{ty}.{name}")],
            Self::Class(ty) => vec![ty.name()],
            Self::Annotation(annotation) => vec![annotation.to_string()],
            Self::Array(values) => values.iter().flat_map(Self::texts).collect(),
        }
    }

    /// Every class the value refers to: a class literal's, an enum constant's, a nested
    /// annotation's own and what is inside it.
    pub fn classes(&self) -> Vec<String> {
        match self {
            Self::Constant(_) => Vec::new(),
            Self::Enum(ty, _) => vec![ty.clone()],
            Self::Class(ty) => ty.class().map(str::to_owned).into_iter().collect(),
            Self::Annotation(annotation) => std::iter::once(annotation.ty.clone())
                .chain(annotation.elements.iter().flat_map(|(_, v)| v.classes()))
                .collect(),
            Self::Array(values) => values.iter().flat_map(Self::classes).collect(),
        }
    }
}

impl std::fmt::Display for Annotation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let elements: Vec<String> = self
            .elements
            .iter()
            .map(|(name, value)| match value {
                Value::Array(_) => format!("{name}={{{}}}", value.texts().join(", ")),
                _ => format!("{name}={}", value.texts().concat()),
            })
            .collect();
        write!(f, "@{}({})", self.ty, elements.join(", "))
    }
}

fn annotation(r: &mut Reader<'_>, pool: &Pool<'_>, depth: usize) -> Read<Annotation> {
    let ty = pool.utf8(r.u16()?)?;
    let ty = descriptor::field(&ty)
        .and_then(|t| t.class().map(str::to_owned))
        .ok_or_else(|| r.error())?;
    let mut elements = Vec::new();
    for _ in 0..r.u16()? {
        let name = pool.utf8(r.u16()?)?;
        elements.push((name, value(r, pool, depth)?));
    }
    Ok(Annotation { ty, elements })
}

fn value(r: &mut Reader<'_>, pool: &Pool<'_>, depth: usize) -> Read<Value> {
    if depth > MAX_ANNOTATION_DEPTH {
        return Err(r.error());
    }
    let tag = r.u8()?;
    Ok(match tag {
        b'e' => {
            let ty = pool.utf8(r.u16()?)?;
            let name = pool.utf8(r.u16()?)?;
            let ty = descriptor::field(&ty).ok_or_else(|| r.error())?.name();
            Value::Enum(ty, name)
        }
        b'c' => {
            let text = pool.utf8(r.u16()?)?;
            let ty = descriptor::method(&format!("(){text}")).ok_or_else(|| r.error())?;
            Value::Class(ty.returns)
        }
        b'@' => Value::Annotation(annotation(r, pool, depth + 1)?),
        b'[' => {
            let mut values = Vec::new();
            for _ in 0..r.u16()? {
                values.push(value(r, pool, depth + 1)?);
            }
            Value::Array(values)
        }
        _ => Value::Constant(pool.constant(tag, r.u16()?)?),
    })
}

fn annotations(r: &mut Reader<'_>, pool: &Pool<'_>, found: &mut Vec<Annotation>) -> Read<()> {
    for _ in 0..r.u16()? {
        found.push(annotation(r, pool, 0)?);
    }
    Ok(())
}

/// Calls `each` with every attribute's name and content.
pub(crate) fn attributes<'a>(
    r: &mut Reader<'a>,
    pool: &Pool<'a>,
    mut each: impl FnMut(&[u8], &mut Reader<'a>) -> Read<()>,
) -> Read<()> {
    r.reading("attributes");
    for _ in 0..r.u16()? {
        let name = pool.raw(r.u16()?)?;
        let length = r.length()?;
        each(name, &mut r.part(length, "attribute")?)?;
    }
    Ok(())
}

fn field<'a>(r: &mut Reader<'a>, pool: &Pool<'a>) -> Read<Field> {
    r.reading("field");
    let access = r.u16()?;
    let name = pool.utf8(r.u16()?)?;
    let ty = descriptor::field(&pool.utf8(r.u16()?)?).ok_or_else(|| r.error())?;
    let mut signature = None;
    let mut found = Vec::new();
    attributes(r, pool, |attribute, r| {
        match attribute {
            b"Signature" => signature = Some(pool.utf8(r.u16()?)?),
            b"RuntimeVisibleAnnotations" | b"RuntimeInvisibleAnnotations" => {
                annotations(r, pool, &mut found)?;
            }
            _ => {}
        }
        Ok(())
    })?;
    Ok(Field {
        access,
        name,
        ty,
        signature,
        annotations: found,
    })
}

fn method<'a>(r: &mut Reader<'a>, pool: &Pool<'a>) -> Read<Method> {
    r.reading("method");
    let access = r.u16()?;
    let name = pool.utf8(r.u16()?)?;
    let descriptor = pool.utf8(r.u16()?)?;
    let ty = descriptor::method(&descriptor).ok_or_else(|| r.error())?;
    let mut read = Method {
        access,
        name,
        descriptor,
        ty,
        signature: None,
        throws: Vec::new(),
        annotations: Vec::new(),
        parameter_annotations: Vec::new(),
        body: None,
    };
    attributes(r, pool, |attribute, r| {
        match attribute {
            b"Code" => read.body = Some(code::read(r, pool)?),
            b"Signature" => read.signature = Some(pool.utf8(r.u16()?)?),
            b"Exceptions" => {
                for _ in 0..r.u16()? {
                    read.throws.push(dotted(&pool.class(r.u16()?)?));
                }
            }
            b"RuntimeVisibleAnnotations" | b"RuntimeInvisibleAnnotations" => {
                annotations(r, pool, &mut read.annotations)?;
            }
            b"RuntimeVisibleParameterAnnotations" | b"RuntimeInvisibleParameterAnnotations" => {
                for _ in 0..r.u8()? {
                    annotations(r, pool, &mut read.parameter_annotations)?;
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    Ok(read)
}

/// Whether a method holds the body of a lambda: `lambda$run$0`.
pub fn is_lambda_method(name: &str) -> bool {
    name.strip_prefix("lambda$")
        .and_then(|rest| rest.rsplit_once('$'))
        .is_some_and(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether a method was made so a nested class can reach a private member: `access$000`.
pub fn is_access_method(name: &str) -> bool {
    name.strip_prefix("access$")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// What an `invokedynamic` stands for: the implementation a lambda or method reference names,
/// when its bootstrap method is the lambda metafactory's; nothing for any other (string
/// concatenation, a record's `toString`, a pattern switch).
fn implementation(pool: &Pool<'_>, bootstrap: Option<&(u16, Vec<u16>)>) -> Option<Reference> {
    let (handle, arguments) = bootstrap?;
    if pool.handle(*handle)?.owner != "java/lang/invoke/LambdaMetafactory" {
        return None;
    }
    let member: MemberRef = pool.handle(*arguments.get(1)?)?;
    Some(if is_lambda_method(&member.name) {
        Reference::Lambda(member)
    } else {
        Reference::MethodReference(member)
    })
}

/// Reads one class file.
///
/// # Errors
/// When it is not a class file, is truncated, or holds an index, a descriptor or an instruction
/// that is not valid.
#[expect(
    clippy::too_many_lines,
    reason = "the class file's fixed layout, then its attributes, read top to bottom"
)]
pub fn read_class(bytes: &[u8]) -> Read<ClassFile> {
    let mut r = Reader::new(bytes, "class file header");
    if r.u32()? != 0xCAFE_BABE {
        return Err(Reader::new(bytes, "class file magic").error());
    }
    r.u16()?;
    let major = r.u16()?;
    let pool = Pool::read(&mut r)?;
    r.reading("class file");
    let access = r.u16()?;
    let internal = pool.class(r.u16()?)?;
    let name = dotted(&internal);
    let super_index = r.u16()?;
    // A class file says an interface extends `Object`; `Class.getSuperclass()` says it does not.
    let super_class = if super_index == 0 || access & flags::INTERFACE != 0 {
        None
    } else {
        Some(dotted(&pool.class(super_index)?))
    };
    let mut class = ClassFile {
        major,
        name,
        access,
        super_class,
        ..ClassFile::default()
    };
    for _ in 0..r.u16()? {
        class.interfaces.push(dotted(&pool.class(r.u16()?)?));
    }
    r.reading("fields");
    for _ in 0..r.u16()? {
        class.fields.push(field(&mut r, &pool)?);
    }
    r.reading("methods");
    for _ in 0..r.u16()? {
        class.methods.push(method(&mut r, &pool)?);
    }
    let mut bootstraps: Vec<(u16, Vec<u16>)> = Vec::new();
    let mut inner: Option<(Option<String>, Option<String>, u16)> = None;
    let mut enclosing: Option<String> = None;
    attributes(&mut r, &pool, |attribute, r| {
        match attribute {
            b"SourceFile" => class.source_file = Some(pool.utf8(r.u16()?)?),
            b"Signature" => class.signature = Some(pool.utf8(r.u16()?)?),
            b"Record" => class.record = true,
            b"PermittedSubclasses" => {
                for _ in 0..r.u16()? {
                    class.permitted.push(dotted(&pool.class(r.u16()?)?));
                }
            }
            b"RuntimeVisibleAnnotations" | b"RuntimeInvisibleAnnotations" => {
                annotations(r, &pool, &mut class.annotations)?;
            }
            b"EnclosingMethod" => enclosing = Some(dotted(&pool.class(r.u16()?)?)),
            b"InnerClasses" => {
                for _ in 0..r.u16()? {
                    let (this, outer, simple) = (r.u16()?, r.u16()?, r.u16()?);
                    let access = r.u16()?;
                    if pool.class(this)? != internal {
                        continue;
                    }
                    let outer = (outer != 0).then(|| pool.class(outer)).transpose()?;
                    let simple = (simple != 0).then(|| pool.utf8(simple)).transpose()?;
                    inner = Some((outer.map(|o| dotted(&o)), simple, access));
                }
            }
            b"BootstrapMethods" => {
                for _ in 0..r.u16()? {
                    let handle = r.u16()?;
                    let count = r.u16()?;
                    let arguments = (0..count).map(|_| r.u16()).collect::<Read<Vec<u16>>>()?;
                    bootstraps.push((handle, arguments));
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    if let Some((outer, simple_name, declared)) = inner {
        let member = outer.is_some();
        if member {
            class.access = declared | access & (flags::ANNOTATION | flags::ENUM);
        }
        // An `InnerClasses` entry with neither says nothing about where the class is.
        class.nesting = outer.or(enclosing).map(|outer| Nesting {
            outer,
            simple_name,
            member,
        });
    }
    for body in class.methods.iter_mut().filter_map(|m| m.body.as_mut()) {
        body.references.retain_mut(|located| {
            let Reference::Dynamic(bootstrap) = located.reference else {
                return true;
            };
            match implementation(&pool, bootstraps.get(usize::from(bootstrap))) {
                Some(reference) => {
                    located.reference = reference;
                    true
                }
                None => false,
            }
        });
    }
    Ok(class)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn compiler_made_methods_are_known_by_name() {
        for (name, lambda, access) in [
            ("lambda$run$0", true, false),
            ("lambda$static$12", true, false),
            ("lambda$new$", false, false),
            ("lambda$x", false, false),
            ("access$000", false, true),
            ("access$", false, false),
            ("access$a", false, false),
            ("run", false, false),
        ] {
            assert_eq!(
                (is_lambda_method(name), is_access_method(name)),
                (lambda, access),
                "{name}"
            );
        }
    }

    #[test]
    fn values_print_and_list_their_classes() {
        let value = Value::Array(vec![
            Value::Enum("x.Color".to_owned(), "RED".to_owned()),
            Value::Class(JavaType {
                dimensions: 0,
                element: descriptor::Element::Class("x.A".to_owned()),
            }),
            Value::Annotation(Annotation {
                ty: "x.Nested".to_owned(),
                elements: vec![
                    ("value".to_owned(), Value::Constant("1".to_owned())),
                    (
                        "of".to_owned(),
                        Value::Array(vec![Value::Enum("x.E".to_owned(), "A".to_owned())]),
                    ),
                ],
            }),
        ]);
        assert_eq!(
            value.texts(),
            ["x.Color.RED", "x.A", "@x.Nested(value=1, of={x.E.A})"]
        );
        assert_eq!(value.classes(), ["x.Color", "x.A", "x.Nested", "x.E"]);
    }

    /// The class file that aborted the crate ADR-0042 tested: one annotation whose value is an
    /// array nested `depth` deep.
    fn nested(depth: usize) -> Vec<u8> {
        let u2 = |o: &mut Vec<u8>, v: u16| o.extend(v.to_be_bytes());
        let utf = |o: &mut Vec<u8>, s: &str| {
            o.push(1);
            o.extend(u16::try_from(s.len()).unwrap_or(0).to_be_bytes());
            o.extend(s.bytes());
        };
        let mut o = vec![0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 61, 0, 7];
        utf(&mut o, "A");
        o.extend([7, 0, 1]);
        utf(&mut o, "java/lang/Object");
        o.extend([7, 0, 3]);
        utf(&mut o, "RuntimeVisibleAnnotations");
        utf(&mut o, "LA;");
        for v in [0x21, 2, 4, 0, 0, 0, 1, 5] {
            u2(&mut o, v);
        }
        let mut b = Vec::new();
        for v in [1, 6, 1, 1] {
            u2(&mut b, v);
        }
        for _ in 0..depth {
            b.extend([b'[', 0, 1]);
        }
        b.extend([b's', 0, 1]);
        o.extend(u32::try_from(b.len()).unwrap_or(0).to_be_bytes());
        o.extend(b);
        o
    }

    #[test]
    fn nested_annotation_values_are_limited_instead_of_overflowing_the_stack() {
        let class = read_class(&nested(MAX_ANNOTATION_DEPTH));
        assert_eq!(class.map(|c| c.annotations.len()), Ok(1));
        assert!(read_class(&nested(MAX_ANNOTATION_DEPTH + 1)).is_err());
        assert!(read_class(&nested(300_000)).is_err());
    }

    #[test]
    fn what_is_not_a_class_file_says_so() {
        assert_eq!(
            read_class(b"PK\x03\x04")
                .err()
                .map(|e| e.to_string())
                .as_deref(),
            Some("malformed class file magic at offset 0x0")
        );
        assert!(read_class(&[]).is_err());
        let whole = nested(2);
        for end in 0..whole.len() {
            assert!(read_class(&whole[..end]).is_err(), "cut at {end}");
        }
    }

    proptest! {
        #[test]
        fn a_changed_byte_never_panics(at in 0usize..150, byte in any::<u8>()) {
            let mut bytes = nested(3);
            if let Some(slot) = bytes.get_mut(at) {
                *slot = byte;
            }
            let _ = read_class(&bytes);
        }
    }
}
