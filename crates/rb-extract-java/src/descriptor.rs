//! Field and method descriptors (JVMS § 4.3) and the names `ArchUnit` gives types.
//!
//! - Plan: [0006, Step 2](../../../docs/plans/pending/0006-java-archunit.md#step-2-the-class-file-reader-the-jar-reader-and-the-jdk-snapshots-6b)
//! - Decision: [ADR-0042](../../../docs/adr/0042-the-java-class-file-reader-is-hand-written.md)
//! - Requirement: [FR-EXT-JV-02](../../../docs/prd.md#fr-ext-jv-02)
//!
//! A class is named as `Class.getName()` names it: `com.x.Outer$Inner`, `int`,
//! `[Ljava.lang.String;`. That is `ArchUnit`'s spelling and so the graph document's.

use std::fmt;

/// One type in a descriptor.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct JavaType {
    /// How many array dimensions it has.
    pub dimensions: usize,
    /// What it is an array of, or is.
    pub element: Element,
}

/// A type that is not an array.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Element {
    /// A primitive type or `void`, by its descriptor letter.
    Primitive(char),
    /// A class, by its dotted binary name.
    Class(String),
}

/// A primitive's keyword.
fn keyword(letter: char) -> Option<&'static str> {
    Some(match letter {
        'B' => "byte",
        'C' => "char",
        'D' => "double",
        'F' => "float",
        'I' => "int",
        'J' => "long",
        'S' => "short",
        'Z' => "boolean",
        'V' => "void",
        _ => return None,
    })
}

/// An internal name (`com/x/Foo`) as a dotted one.
pub fn dotted(internal: &str) -> String {
    internal.replace('/', ".")
}

impl JavaType {
    /// The name `Class.getName()` gives the type.
    pub fn name(&self) -> String {
        match (&self.element, self.dimensions) {
            (Element::Primitive(letter), 0) => keyword(*letter).unwrap_or_default().to_owned(),
            (Element::Class(name), 0) => name.clone(),
            (Element::Primitive(letter), n) => format!("{}{letter}", "[".repeat(n)),
            (Element::Class(name), n) => format!("{}L{name};", "[".repeat(n)),
        }
    }

    /// The class the type is or is an array of; `None` for a primitive.
    pub fn class(&self) -> Option<&str> {
        match &self.element {
            Element::Class(name) => Some(name),
            Element::Primitive(_) => None,
        }
    }

    /// The type a constant pool `Class` entry names: an internal name, or an array's descriptor.
    pub fn of_class_entry(internal: &str) -> Option<Self> {
        if internal.starts_with('[') {
            return field(internal);
        }
        (!internal.is_empty()).then(|| Self {
            dimensions: 0,
            element: Element::Class(dotted(internal)),
        })
    }
}

impl fmt::Display for JavaType {
    /// The descriptor.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&"[".repeat(self.dimensions))?;
        match &self.element {
            Element::Primitive(letter) => write!(f, "{letter}"),
            Element::Class(name) => write!(f, "L{};", name.replace('.', "/")),
        }
    }
}

/// A method's parameter and return types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MethodType {
    /// The parameters, in order.
    pub parameters: Vec<JavaType>,
    /// The return type; `void` for a constructor.
    pub returns: JavaType,
}

/// The first type of `text` and what follows it. `void` is accepted only when `void` is set.
fn one(text: &str, void: bool) -> Option<(JavaType, &str)> {
    let rest = text.trim_start_matches('[');
    let dimensions = text.len() - rest.len();
    // The JVM allows 255 dimensions.
    if dimensions > 255 {
        return None;
    }
    let letter = rest.chars().next()?;
    if letter == 'L' {
        let (name, rest) = rest[1..].split_once(';')?;
        if name.is_empty() || name.contains(['[', '.', '(', ')']) {
            return None;
        }
        return Some((
            JavaType {
                dimensions,
                element: Element::Class(dotted(name)),
            },
            rest,
        ));
    }
    keyword(letter)?;
    if letter == 'V' && (!void || dimensions > 0) {
        return None;
    }
    Some((
        JavaType {
            dimensions,
            element: Element::Primitive(letter),
        },
        &rest[1..],
    ))
}

/// A field descriptor; `None` when it is not one.
pub fn field(text: &str) -> Option<JavaType> {
    match one(text, false)? {
        (ty, "") => Some(ty),
        _ => None,
    }
}

/// A method descriptor; `None` when it is not one.
pub fn method(text: &str) -> Option<MethodType> {
    let (mut inner, returns) = text.strip_prefix('(')?.split_once(')')?;
    let mut parameters = Vec::new();
    while !inner.is_empty() {
        let (ty, rest) = one(inner, false)?;
        parameters.push(ty);
        inner = rest;
    }
    match one(returns, true)? {
        (returns, "") => Some(MethodType {
            parameters,
            returns,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn names_are_what_class_get_name_gives() {
        for (descriptor, name, class) in [
            ("I", "int", None),
            ("Z", "boolean", None),
            ("[[J", "[[J", None),
            (
                "Ljava/lang/String;",
                "java.lang.String",
                Some("java.lang.String"),
            ),
            ("[Lcom/x/A$B;", "[Lcom.x.A$B;", Some("com.x.A$B")),
        ] {
            let ty = field(descriptor);
            assert_eq!(ty.as_ref().map(JavaType::name).as_deref(), Some(name));
            assert_eq!(ty.as_ref().and_then(|t| t.class()), class);
        }
        assert_eq!(
            JavaType::of_class_entry("com/x/A")
                .map(|t| t.name())
                .as_deref(),
            Some("com.x.A")
        );
        assert_eq!(
            JavaType::of_class_entry("[I").map(|t| t.name()).as_deref(),
            Some("[I")
        );
        assert_eq!(JavaType::of_class_entry(""), None);
    }

    #[test]
    fn a_method_descriptor_gives_its_parameters_and_return_type() {
        let ty = method("(ILjava/util/List;[B)V");
        assert_eq!(
            ty.as_ref()
                .map(|m| m.parameters.iter().map(JavaType::name).collect::<Vec<_>>()),
            Some(vec![
                "int".to_owned(),
                "java.util.List".to_owned(),
                "[B".to_owned()
            ])
        );
        assert_eq!(ty.map(|m| m.returns.name()).as_deref(), Some("void"));
    }

    #[test]
    fn what_is_not_a_descriptor_is_refused() {
        for text in ["", "V", "Q", "L;", "Lx", "II", "[", "[V", "La.b;"] {
            assert_eq!(field(text), None, "{text}");
        }
        for text in ["", "()", "(V)V", "()VV", "(I", "I)V", "()[V"] {
            assert_eq!(method(text), None, "{text}");
        }
        assert!(field(&format!("{}I", "[".repeat(255))).is_some());
        assert!(field(&format!("{}I", "[".repeat(256))).is_none());
    }

    fn any_type() -> impl Strategy<Value = JavaType> {
        (
            0usize..4,
            prop_oneof![
                proptest::sample::select(vec!['B', 'C', 'D', 'F', 'I', 'J', 'S', 'Z'])
                    .prop_map(Element::Primitive),
                "[a-z]{1,4}(\\.[A-Za-z$_]{1,5}){0,3}".prop_map(Element::Class),
            ],
        )
            .prop_map(|(dimensions, element)| JavaType {
                dimensions,
                element,
            })
    }

    proptest! {
        #[test]
        fn a_printed_descriptor_parses_back(
            parameters in proptest::collection::vec(any_type(), 0..5),
            returns in any_type(),
        ) {
            prop_assert_eq!(field(&returns.to_string()), Some(returns.clone()));
            let text = format!(
                "({}){returns}",
                parameters.iter().map(ToString::to_string).collect::<String>()
            );
            prop_assert_eq!(method(&text), Some(MethodType { parameters, returns }));
        }

        #[test]
        fn any_text_is_read_without_a_panic(text in "\\PC{0,20}") {
            let _ = (field(&text), method(&text), JavaType::of_class_entry(&text));
        }
    }
}
