//! Generic signatures (JVMS § 4.7.9.1): the `Signature` attribute of a class, field or method.
//!
//! - Plan: [0006, Step 2](../../../docs/plans/pending/0006-java-archunit.md#step-2-the-class-file-reader-the-jar-reader-and-the-jdk-snapshots-6b)
//! - Decision: [ADR-0042](../../../docs/adr/0042-the-java-class-file-reader-is-hand-written.md)
//!   (nesting has a fixed limit, because the grammar is recursive and the input is not trusted)
//! - Requirement: [FR-EXT-JV-03](../../../docs/prd.md#fr-ext-jv-03)

use std::fmt;

/// How deep types may nest in one another.
pub const MAX_DEPTH: usize = 64;

/// A type as a signature writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignatureType {
    /// A primitive or `void`, by its letter.
    Primitive(char),
    /// A type variable.
    Variable(String),
    /// An array of something.
    Array(Box<SignatureType>),
    /// A class with its type arguments.
    Class(ClassType),
}

/// A class type: `com/x/Outer<TT;>.Inner<Ljava/lang/String;>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassType {
    /// The outermost class, dotted, with its type arguments.
    pub outer: (String, Vec<Argument>),
    /// Each inner class's simple name, with its type arguments.
    pub inner: Vec<(String, Vec<Argument>)>,
}

/// A type argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Argument {
    /// `?`
    Any,
    /// A type.
    Exact(SignatureType),
    /// `? extends T`
    Extends(SignatureType),
    /// `? super T`
    Super(SignatureType),
}

/// A type parameter with its bounds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeParameter {
    /// Its name.
    pub name: String,
    /// Its class bound and interface bounds; the class bound is `None` when it is left out.
    pub class_bound: Option<SignatureType>,
    /// The interface bounds.
    pub interface_bounds: Vec<SignatureType>,
}

/// A class's signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassSignature {
    /// Its type parameters.
    pub parameters: Vec<TypeParameter>,
    /// The superclass.
    pub superclass: ClassType,
    /// The interfaces.
    pub interfaces: Vec<ClassType>,
}

/// A method's signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MethodSignature {
    /// Its type parameters.
    pub type_parameters: Vec<TypeParameter>,
    /// The parameter types.
    pub parameters: Vec<SignatureType>,
    /// The return type.
    pub returns: SignatureType,
    /// The thrown types.
    pub throws: Vec<SignatureType>,
}

impl ClassType {
    /// The binary name (`com.x.Outer$Inner`).
    pub fn name(&self) -> String {
        let mut name = self.outer.0.clone();
        for (inner, _) in &self.inner {
            name.push('$');
            name.push_str(inner);
        }
        name
    }

    /// Whether any part has type arguments.
    fn is_parameterised(&self) -> bool {
        !self.outer.1.is_empty() || self.inner.iter().any(|(_, a)| !a.is_empty())
    }

    /// Every class named in the type arguments, at any depth, in order.
    pub fn argument_classes(&self) -> Vec<String> {
        let mut found = Vec::new();
        self.collect_arguments(&mut found);
        found
    }

    fn collect_arguments(&self, found: &mut Vec<String>) {
        let parts = std::iter::once(&self.outer).chain(&self.inner);
        for argument in parts.flat_map(|(_, arguments)| arguments) {
            match argument {
                Argument::Any => {}
                Argument::Exact(ty) | Argument::Extends(ty) | Argument::Super(ty) => {
                    ty.collect(found);
                }
            }
        }
    }
}

impl SignatureType {
    fn collect(&self, found: &mut Vec<String>) {
        match self {
            Self::Primitive(_) | Self::Variable(_) => {}
            // `ArchUnit` sees through an array of a plain class and not through a generic one.
            Self::Array(element) => {
                let mut element = element.as_ref();
                while let Self::Array(next) = element {
                    element = next;
                }
                if let Self::Class(class) = element
                    && !class.is_parameterised()
                {
                    found.push(class.name());
                }
            }
            Self::Class(class) => {
                found.push(class.name());
                class.collect_arguments(found);
            }
        }
    }

    /// The classes a bound or an argument of this type refers to, the type itself included.
    pub fn classes(&self) -> Vec<String> {
        let mut found = Vec::new();
        self.collect(&mut found);
        found
    }

    /// The classes in the type arguments of a parameterised type; none for anything else.
    pub fn argument_classes(&self) -> Vec<String> {
        match self {
            Self::Class(class) => class.argument_classes(),
            _ => Vec::new(),
        }
    }
}

impl TypeParameter {
    /// The classes its bounds refer to.
    pub fn classes(&self) -> Vec<String> {
        self.class_bound
            .iter()
            .chain(&self.interface_bounds)
            .flat_map(SignatureType::classes)
            .collect()
    }
}

struct Parser<'a> {
    rest: &'a str,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<char> {
        self.rest.chars().next()
    }

    fn eat(&mut self, c: char) -> bool {
        match self.rest.strip_prefix(c) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn expect(&mut self, c: char) -> Option<()> {
        self.eat(c).then_some(())
    }

    fn identifier(&mut self) -> Option<&'a str> {
        let end = self
            .rest
            .find(['.', ';', '[', '<', '>', ':', '/'])
            .unwrap_or(self.rest.len());
        let (name, rest) = self.rest.split_at(end);
        self.rest = rest;
        (!name.is_empty()).then_some(name)
    }

    fn ty(&mut self, depth: usize) -> Option<SignatureType> {
        if depth > MAX_DEPTH {
            return None;
        }
        match self.peek()? {
            'L' => self.class(depth).map(SignatureType::Class),
            'T' => {
                self.expect('T')?;
                let name = self.identifier()?.to_owned();
                self.expect(';')?;
                Some(SignatureType::Variable(name))
            }
            '[' => {
                self.expect('[')?;
                Some(SignatureType::Array(Box::new(self.ty(depth + 1)?)))
            }
            letter @ ('B' | 'C' | 'D' | 'F' | 'I' | 'J' | 'S' | 'Z' | 'V') => {
                self.expect(letter)?;
                Some(SignatureType::Primitive(letter))
            }
            _ => None,
        }
    }

    fn arguments(&mut self, depth: usize) -> Option<Vec<Argument>> {
        let mut found = Vec::new();
        if !self.eat('<') {
            return Some(found);
        }
        while !self.eat('>') {
            found.push(if self.eat('*') {
                Argument::Any
            } else if self.eat('+') {
                Argument::Extends(self.ty(depth + 1)?)
            } else if self.eat('-') {
                Argument::Super(self.ty(depth + 1)?)
            } else {
                Argument::Exact(self.ty(depth + 1)?)
            });
        }
        (!found.is_empty()).then_some(found)
    }

    fn class(&mut self, depth: usize) -> Option<ClassType> {
        self.expect('L')?;
        let mut name = self.identifier()?.to_owned();
        while self.eat('/') {
            name.push('.');
            name.push_str(self.identifier()?);
        }
        let outer = (name, self.arguments(depth)?);
        let mut inner = Vec::new();
        while self.eat('.') {
            let name = self.identifier()?.to_owned();
            inner.push((name, self.arguments(depth)?));
        }
        self.expect(';')?;
        Some(ClassType { outer, inner })
    }

    fn parameters(&mut self) -> Option<Vec<TypeParameter>> {
        let mut found = Vec::new();
        if !self.eat('<') {
            return Some(found);
        }
        while !self.eat('>') {
            let name = self.identifier()?.to_owned();
            self.expect(':')?;
            let class_bound = match self.peek()? {
                'L' | 'T' | '[' => Some(self.ty(0)?),
                _ => None,
            };
            let mut interface_bounds = Vec::new();
            while self.eat(':') {
                interface_bounds.push(self.ty(0)?);
            }
            found.push(TypeParameter {
                name,
                class_bound,
                interface_bounds,
            });
        }
        (!found.is_empty()).then_some(found)
    }

    fn done<T>(&self, value: T) -> Option<T> {
        self.rest.is_empty().then_some(value)
    }
}

/// A class signature; `None` when it is not one.
pub fn class(text: &str) -> Option<ClassSignature> {
    let mut p = Parser { rest: text };
    let parameters = p.parameters()?;
    let superclass = p.class(0)?;
    let mut interfaces = Vec::new();
    while !p.rest.is_empty() {
        interfaces.push(p.class(0)?);
    }
    Some(ClassSignature {
        parameters,
        superclass,
        interfaces,
    })
}

/// A field signature; `None` when it is not one.
pub fn field(text: &str) -> Option<SignatureType> {
    let mut p = Parser { rest: text };
    let ty = p.ty(0)?;
    p.done(ty)
}

/// A method signature; `None` when it is not one.
pub fn method(text: &str) -> Option<MethodSignature> {
    let mut p = Parser { rest: text };
    let type_parameters = p.parameters()?;
    p.expect('(')?;
    let mut parameters = Vec::new();
    while !p.eat(')') {
        parameters.push(p.ty(0)?);
    }
    let returns = p.ty(0)?;
    let mut throws = Vec::new();
    while p.eat('^') {
        throws.push(p.ty(0)?);
    }
    p.done(MethodSignature {
        type_parameters,
        parameters,
        returns,
        throws,
    })
}

fn write_arguments(f: &mut fmt::Formatter<'_>, arguments: &[Argument]) -> fmt::Result {
    if arguments.is_empty() {
        return Ok(());
    }
    f.write_str("<")?;
    for argument in arguments {
        match argument {
            Argument::Any => f.write_str("*")?,
            Argument::Exact(ty) => write!(f, "{ty}")?,
            Argument::Extends(ty) => write!(f, "+{ty}")?,
            Argument::Super(ty) => write!(f, "-{ty}")?,
        }
    }
    f.write_str(">")
}

impl fmt::Display for ClassType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "L{}", self.outer.0.replace('.', "/"))?;
        write_arguments(f, &self.outer.1)?;
        for (name, arguments) in &self.inner {
            write!(f, ".{name}")?;
            write_arguments(f, arguments)?;
        }
        f.write_str(";")
    }
}

impl fmt::Display for SignatureType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Primitive(letter) => write!(f, "{letter}"),
            Self::Variable(name) => write!(f, "T{name};"),
            Self::Array(element) => write!(f, "[{element}"),
            Self::Class(class) => write!(f, "{class}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_class_signature_gives_its_bounds_and_arguments() {
        let s = class(
            "<T:Ljava/lang/Object;C::Ljava/util/Collection<-TT;>;:Lx/I;>Lx/Base<Lx/A;[Lx/B;>;Lx/Outer<Lx/C;>.Inner<+Lx/D;>;",
        );
        assert!(s.is_some());
        let Some(s) = s else { return };
        assert_eq!(s.parameters.len(), 2);
        assert_eq!(s.parameters[0].classes(), ["java.lang.Object"]);
        assert_eq!(s.parameters[1].class_bound, None);
        assert_eq!(s.parameters[1].classes(), ["java.util.Collection", "x.I"]);
        assert_eq!(s.superclass.name(), "x.Base");
        assert_eq!(s.superclass.argument_classes(), ["x.A", "x.B"]);
        assert_eq!(s.interfaces[0].name(), "x.Outer$Inner");
        assert_eq!(s.interfaces[0].argument_classes(), ["x.C", "x.D"]);
    }

    #[test]
    fn a_method_signature_gives_each_part() {
        let s = method(
            "<E:Ljava/lang/Exception;>(Ljava/util/Map<Lx/K;Ljava/util/List<Lx/V;>;>;ITE;)[TE;^TE;^Lx/X;",
        );
        assert!(s.is_some());
        let Some(s) = s else { return };
        assert_eq!(s.type_parameters[0].name, "E");
        assert_eq!(s.parameters.len(), 3);
        assert_eq!(
            s.parameters[0].argument_classes(),
            ["x.K", "java.util.List", "x.V"]
        );
        assert!(s.parameters[2].argument_classes().is_empty());
        assert!(s.returns.classes().is_empty());
        assert_eq!(s.throws.len(), 2);
    }

    #[test]
    fn an_array_of_a_generic_type_hides_its_arguments_as_in_archunit() {
        let ty = field("Lx/A<[[Lx/B<Lx/C;>;[[Lx/D;>;");
        assert_eq!(
            ty.map(|t| t.argument_classes()),
            Some(vec!["x.D".to_owned()])
        );
        assert_eq!(field("I").map(|t| t.argument_classes()), Some(vec![]));
    }

    #[test]
    fn what_is_not_a_signature_is_refused() {
        for text in ["", "L", "Lx", "L;", "Lx<>;", "T;", "Lx;;", "Lx/;", "Q", "["] {
            assert_eq!(field(text), None, "{text}");
        }
        for text in ["", "()", "(", "()V^", "<>()V", "<T>()V", "()VI"] {
            assert_eq!(method(text), None, "{text}");
        }
        for text in ["", "I", "<T:>I", "Lx;I"] {
            assert_eq!(class(text), None, "{text}");
        }
    }

    #[test]
    fn nesting_is_limited_instead_of_overflowing_the_stack() {
        let arrays = |n: usize| format!("{}I", "[".repeat(n));
        assert!(field(&arrays(MAX_DEPTH)).is_some());
        assert!(field(&arrays(MAX_DEPTH + 1)).is_none());
        let nested = format!("{}Lx;{}", "Lx<".repeat(200_000), ">;".repeat(200_000));
        assert!(field(&nested).is_none());
    }

    fn any_type() -> impl Strategy<Value = SignatureType> {
        let leaf = prop_oneof![
            proptest::sample::select(vec!['B', 'I', 'Z']).prop_map(SignatureType::Primitive),
            "[A-Z]{1,2}".prop_map(SignatureType::Variable),
        ];
        leaf.prop_recursive(4, 24, 3, |inner| {
            let argument = prop_oneof![
                Just(Argument::Any),
                inner.clone().prop_map(Argument::Exact),
                inner.clone().prop_map(Argument::Extends),
                inner.clone().prop_map(Argument::Super),
            ];
            let arguments = proptest::collection::vec(argument, 0..3);
            let part = ("[a-z]{1,3}(\\.[A-Za-z]{1,3}){0,2}", arguments.clone());
            let nested = proptest::collection::vec(("[A-Z][a-z]{0,3}", arguments), 0..2);
            prop_oneof![
                inner.prop_map(|t| SignatureType::Array(Box::new(t))),
                (part, nested)
                    .prop_map(|(outer, inner)| SignatureType::Class(ClassType { outer, inner })),
            ]
        })
    }

    proptest! {
        #[test]
        fn a_printed_signature_parses_back(ty in any_type(), other in any_type()) {
            prop_assert_eq!(field(&ty.to_string()), Some(ty.clone()));
            let parsed = method(&format!("({ty}){other}"));
            prop_assert_eq!(parsed.map(|m| (m.parameters, m.returns)), Some((vec![ty], other)));
        }

        #[test]
        fn any_text_is_read_without_a_panic(text in "[LTI\\[<>*+\\-:;./a-c^()]{0,30}") {
            let _ = (class(&text), field(&text), method(&text));
        }
    }
}
