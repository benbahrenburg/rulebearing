//! Java source, parsed with `tree-sitter-java`, reduced to what `import archunit` reads: imports,
//! type declarations with their annotations, fields and methods, and expressions as a small tree.
//!
//! - Plan: [0006, Step 8](../../../../../../docs/plans/pending/0006-java-archunit.md#step-8-import-archunit-for-java-archunitproperties-the-freeze-store-6e)
//! - Source: [architecture § Technology choices](../../../../../../docs/architecture.md#technology-choices)
//! - Decision: [ADR-0041](../../../../../../docs/adr/0041-java-is-the-fourth-language.md)
//! - Requirement: [FR-CLI-04](../../../../../../docs/prd.md#fr-cli-04)
//!
//! The tree is parsed, never compiled or run. What the importer has no use for becomes
//! [`Expr::Code`] with its source text, so a rule that needs it is refused with that text and not
//! guessed at. A file with syntax errors is still read: tree-sitter recovers, and only what it
//! recognised is kept.

use tree_sitter::{Node, Parser};

use crate::cmd::import::ImportError;

/// An expression, reduced.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// A string literal, decoded.
    Str(String),
    /// An integer.
    Int(i64),
    /// `true` or `false`.
    Bool(bool),
    /// An identifier, `this` included.
    Name(String),
    /// `on.name`, a package-qualified name included.
    Member(Box<Expr>, String),
    /// `name(arguments)` or `on.name(arguments)`.
    Call(Option<Box<Expr>>, String, Vec<Expr>),
    /// `T.class`, the type as written without type arguments.
    Class(String),
    /// `new T(arguments)`, with no body.
    New(String, Vec<Expr>),
    /// `new T[] { … }` and `{ … }`.
    List(Vec<Expr>),
    /// `left + right`.
    Plus(Box<Expr>, Box<Expr>),
    /// `parameters -> body`: what it runs, for a search of the rules it checks, and its text.
    Lambda(Vec<Stmt>, String),
    /// Anything else, as written on one line.
    Code(String),
}

/// A statement, reduced; the statements of nested blocks follow in source order.
#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    /// `T name = value;` and `name = value;`, with the text of the value.
    Set(String, Expr, String),
    /// `return value;`, with its text.
    Return(Expr, String),
    /// Any other expression, with its line and its text.
    Run(Expr, usize, String),
    /// A statement whose effect is not read: a branch, a loop, a `throw`.
    Control,
}

/// `@Name(argument, key = argument)`.
#[derive(Debug, Clone, PartialEq)]
pub struct Annotation {
    /// The name as written, without what stands before the last dot.
    pub name: String,
    /// The elements; the one without a key is `value`.
    pub arguments: Vec<(String, Expr)>,
}

impl Annotation {
    /// The element `key`, as written.
    pub fn argument(&self, key: &str) -> Option<&Expr> {
        self.arguments
            .iter()
            .find_map(|(k, v)| (k == key).then_some(v))
    }
}

/// A field with a value.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    /// The name.
    pub name: String,
    /// The declared type, without type arguments.
    pub ty: String,
    /// The initializer.
    pub value: Expr,
    /// The initializer as written, one line.
    pub text: String,
    /// The 1-based line of the name.
    pub line: usize,
    /// Its annotations.
    pub annotations: Vec<Annotation>,
}

/// A method.
#[derive(Debug, Clone, PartialEq)]
pub struct Method {
    /// The name.
    pub name: String,
    /// The return type as written.
    pub ty: String,
    /// The parameter names, in order.
    pub parameters: Vec<String>,
    /// The last parameter takes any number of arguments.
    pub varargs: bool,
    /// The statements.
    pub body: Vec<Stmt>,
    /// The 1-based line of the name.
    pub line: usize,
    /// Its annotations.
    pub annotations: Vec<Annotation>,
}

/// A type declaration.
#[derive(Debug, Clone, PartialEq)]
pub struct TypeDecl {
    /// The name in class files: `com.shop.Outer$Inner`.
    pub name: String,
    /// The superclass as written.
    pub superclass: Option<String>,
    /// Fields that have a value, in order.
    pub fields: Vec<Field>,
    /// Methods with a body, in order.
    pub methods: Vec<Method>,
    /// Its annotations.
    pub annotations: Vec<Annotation>,
}

/// One import.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    /// The dotted name, without the `*`.
    pub name: String,
    /// `import static`.
    pub is_static: bool,
    /// `import a.b.*`.
    pub all: bool,
}

/// One parsed file.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceFile {
    /// The path as shown in comments: relative, with forward slashes.
    pub shown: String,
    /// The package, empty for the default one.
    pub package: String,
    /// The imports, in order.
    pub imports: Vec<Import>,
    /// Every type, a nested one after the one around it.
    pub types: Vec<TypeDecl>,
}

/// Text on one line: whitespace runs become one space, and none stays before a dot.
pub fn one_line(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").replace(" .", ".").replace("( ", "(")
}

/// A type as written, without its type arguments.
fn erased(text: &str) -> String {
    let mut depth = 0usize;
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '<' => depth += 1,
            '>' => depth = depth.saturating_sub(1),
            c if depth == 0 && !c.is_whitespace() => out.push(c),
            _ => {}
        }
    }
    out
}

/// Parses `source`, the file shown as `shown`.
///
/// # Errors
/// [`ImportError::Parse`] when tree-sitter gives no tree at all.
pub fn parse(source: &str, shown: &str) -> Result<SourceFile, ImportError> {
    let failed = |reason: String| ImportError::Parse {
        file: shown.to_owned(),
        reason,
    };
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_java::LANGUAGE.into())
        .map_err(|e| failed(e.to_string()))?;
    let tree = parser
        .parse(source, None)
        .ok_or_else(|| failed("no syntax tree".to_owned()))?;
    let reader = Reader { source };
    let mut file = SourceFile {
        shown: shown.to_owned(),
        package: String::new(),
        imports: Vec::new(),
        types: Vec::new(),
    };
    for node in named(tree.root_node()) {
        match node.kind() {
            "package_declaration" => {
                file.package = named(node)
                    .into_iter()
                    .find(|n| matches!(n.kind(), "scoped_identifier" | "identifier"))
                    .map(|n| erased(reader.text(n)))
                    .unwrap_or_default();
            }
            "import_declaration" => file.imports.extend(reader.import(node)),
            _ => {
                let prefix = if file.package.is_empty() {
                    String::new()
                } else {
                    format!("{}.", file.package)
                };
                reader.declaration(node, &prefix, &mut file.types);
            }
        }
    }
    Ok(file)
}

fn named(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .filter(|n| !matches!(n.kind(), "line_comment" | "block_comment"))
        .collect()
}

fn line(node: Node<'_>) -> usize {
    node.start_position().row + 1
}

struct Reader<'a> {
    source: &'a str,
}

impl<'a> Reader<'a> {
    fn text(&self, node: Node<'_>) -> &'a str {
        self.source.get(node.byte_range()).unwrap_or_default()
    }

    fn field(&self, node: Node<'_>, name: &str) -> &'a str {
        node.child_by_field_name(name).map_or("", |n| self.text(n))
    }

    fn import(&self, node: Node<'_>) -> Option<Import> {
        let mut cursor = node.walk();
        let is_static = node.children(&mut cursor).any(|n| n.kind() == "static");
        let parts = named(node);
        let name = parts
            .iter()
            .find(|n| matches!(n.kind(), "scoped_identifier" | "identifier"))?;
        Some(Import {
            name: erased(self.text(*name)),
            is_static,
            all: parts.iter().any(|n| n.kind() == "asterisk"),
        })
    }

    /// Reads a type declaration and those nested in it.
    fn declaration(&self, node: Node<'_>, prefix: &str, out: &mut Vec<TypeDecl>) {
        if !matches!(
            node.kind(),
            "class_declaration"
                | "interface_declaration"
                | "enum_declaration"
                | "record_declaration"
                | "annotation_type_declaration"
        ) {
            return;
        }
        let name = format!("{prefix}{}", self.field(node, "name"));
        let at = out.len();
        out.push(TypeDecl {
            name: name.clone(),
            superclass: node
                .child_by_field_name("superclass")
                .and_then(|n| named(n).into_iter().next())
                .map(|n| erased(self.text(n))),
            fields: Vec::new(),
            methods: Vec::new(),
            annotations: self.annotations(node),
        });
        let nested = format!("{name}$");
        let mut fields = Vec::new();
        let mut methods = Vec::new();
        let mut bodies: Vec<Node<'_>> = node.child_by_field_name("body").into_iter().collect();
        while let Some(body) = bodies.pop() {
            for member in named(body) {
                match member.kind() {
                    "enum_body_declarations" => bodies.push(member),
                    "field_declaration" | "constant_declaration" => {
                        self.fields(member, &mut fields);
                    }
                    "method_declaration" => methods.extend(self.method(member)),
                    _ => self.declaration(member, &nested, out),
                }
            }
        }
        if let Some(decl) = out.get_mut(at) {
            decl.fields = fields;
            decl.methods = methods;
        }
    }

    fn annotations(&self, node: Node<'_>) -> Vec<Annotation> {
        named(node)
            .into_iter()
            .filter(|n| n.kind() == "modifiers")
            .flat_map(named)
            .filter(|n| matches!(n.kind(), "annotation" | "marker_annotation"))
            .map(|n| {
                let name = self.field(n, "name");
                let arguments = n
                    .child_by_field_name("arguments")
                    .map(named)
                    .unwrap_or_default();
                Annotation {
                    name: name.rsplit('.').next().unwrap_or(name).to_owned(),
                    arguments: arguments.into_iter().map(|a| self.element(a)).collect(),
                }
            })
            .collect()
    }

    fn element(&self, node: Node<'_>) -> (String, Expr) {
        if node.kind() == "element_value_pair" {
            let value = node
                .child_by_field_name("value")
                .map_or(Expr::Code(String::new()), |v| self.expression(v));
            return (self.field(node, "key").to_owned(), value);
        }
        ("value".to_owned(), self.expression(node))
    }

    fn fields(&self, node: Node<'_>, out: &mut Vec<Field>) {
        let annotations = self.annotations(node);
        let mut cursor = node.walk();
        for declarator in node.children_by_field_name("declarator", &mut cursor) {
            let Some(value) = declarator.child_by_field_name("value") else {
                continue;
            };
            out.push(Field {
                name: self.field(declarator, "name").to_owned(),
                ty: erased(self.field(node, "type")),
                value: self.expression(value),
                text: one_line(self.text(value)),
                line: line(declarator),
                annotations: annotations.clone(),
            });
        }
    }

    fn method(&self, node: Node<'_>) -> Option<Method> {
        let mut body = Vec::new();
        self.statements(node.child_by_field_name("body")?, &mut body);
        let name = node.child_by_field_name("name")?;
        let mut parameters = Vec::new();
        let mut varargs = false;
        for parameter in node
            .child_by_field_name("parameters")
            .map(named)
            .unwrap_or_default()
        {
            match parameter.kind() {
                "formal_parameter" => {
                    parameters.push(self.field(parameter, "name").to_owned());
                }
                "spread_parameter" => {
                    varargs = true;
                    let declared = named(parameter)
                        .into_iter()
                        .find(|n| n.kind() == "variable_declarator");
                    parameters
                        .push(declared.map_or(String::new(), |n| self.field(n, "name").to_owned()));
                }
                _ => {}
            }
        }
        Some(Method {
            name: self.text(name).to_owned(),
            ty: self.field(node, "type").to_owned(),
            parameters,
            varargs,
            body,
            line: line(name),
            annotations: self.annotations(node),
        })
    }

    /// The statements of a block, those of the blocks in it after the statement they belong to.
    fn statements(&self, block: Node<'_>, out: &mut Vec<Stmt>) {
        for node in named(block) {
            match node.kind() {
                "local_variable_declaration" => {
                    let mut fields = Vec::new();
                    self.fields(node, &mut fields);
                    out.extend(
                        fields
                            .into_iter()
                            .map(|f| Stmt::Set(f.name, f.value, f.text)),
                    );
                }
                "expression_statement" => {
                    for expression in named(node) {
                        out.push(self.run(expression));
                    }
                }
                "return_statement" => out.extend(
                    named(node)
                        .first()
                        .map(|n| Stmt::Return(self.expression(*n), one_line(self.text(*n)))),
                ),
                "block" => self.statements(node, out),
                "class_declaration" | "record_declaration" | "interface_declaration" => {}
                _ => {
                    out.push(Stmt::Control);
                    self.inside(node, out);
                }
            }
        }
    }

    /// The statements anywhere under a branch, a loop or a `try`.
    fn inside(&self, node: Node<'_>, out: &mut Vec<Stmt>) {
        for child in named(node) {
            match child.kind() {
                "block" => self.statements(child, out),
                "expression_statement" => {
                    out.extend(named(child).into_iter().map(|e| self.run(e)));
                }
                _ => self.inside(child, out),
            }
        }
    }

    fn run(&self, node: Node<'_>) -> Stmt {
        if node.kind() == "assignment_expression"
            && let (Some(left), Some(right)) = (
                node.child_by_field_name("left"),
                node.child_by_field_name("right"),
            )
            && self.field(node, "operator") == "="
        {
            let target = self.text(left);
            let name = target.strip_prefix("this.").unwrap_or(target);
            return Stmt::Set(
                name.to_owned(),
                self.expression(right),
                one_line(self.text(right)),
            );
        }
        Stmt::Run(self.expression(node), line(node), one_line(self.text(node)))
    }

    fn arguments(&self, node: Node<'_>) -> Vec<Expr> {
        node.child_by_field_name("arguments")
            .map(named)
            .unwrap_or_default()
            .into_iter()
            .map(|n| self.expression(n))
            .collect()
    }

    fn expression(&self, node: Node<'_>) -> Expr {
        let code = || Expr::Code(one_line(self.text(node)));
        let child = |name: &str| node.child_by_field_name(name).map(|n| self.expression(n));
        match node.kind() {
            "string_literal" => Expr::Str(self.string(node)),
            "decimal_integer_literal" => self
                .text(node)
                .replace('_', "")
                .trim_end_matches(['l', 'L'])
                .parse()
                .map_or_else(|_| code(), Expr::Int),
            "true" => Expr::Bool(true),
            "false" => Expr::Bool(false),
            "identifier" | "this" => Expr::Name(self.text(node).to_owned()),
            "parenthesized_expression" => named(node)
                .first()
                .map_or_else(code, |n| self.expression(*n)),
            "cast_expression" | "array_creation_expression" => child("value").unwrap_or_else(code),
            "field_access" => match child("object") {
                Some(on) => Expr::Member(Box::new(on), self.field(node, "field").to_owned()),
                None => code(),
            },
            "scoped_identifier" => match child("scope") {
                Some(on) => Expr::Member(Box::new(on), self.field(node, "name").to_owned()),
                None => code(),
            },
            "method_invocation" => Expr::Call(
                child("object").map(Box::new),
                self.field(node, "name").to_owned(),
                self.arguments(node),
            ),
            "class_literal" => named(node)
                .first()
                .map_or_else(code, |n| Expr::Class(erased(self.text(*n)))),
            "object_creation_expression" => {
                if named(node).iter().any(|n| n.kind() == "class_body") {
                    code()
                } else {
                    Expr::New(erased(self.field(node, "type")), self.arguments(node))
                }
            }
            "array_initializer" | "element_value_array_initializer" => Expr::List(
                named(node)
                    .into_iter()
                    .map(|n| self.expression(n))
                    .collect(),
            ),
            "binary_expression" if self.field(node, "operator") == "+" => {
                match (child("left"), child("right")) {
                    (Some(left), Some(right)) => Expr::Plus(Box::new(left), Box::new(right)),
                    _ => code(),
                }
            }
            "lambda_expression" => {
                let mut body = Vec::new();
                if let Some(ran) = node.child_by_field_name("body") {
                    if ran.kind() == "block" {
                        self.statements(ran, &mut body);
                    } else {
                        body.push(self.run(ran));
                    }
                }
                Expr::Lambda(body, one_line(self.text(node)))
            }
            _ => code(),
        }
    }

    /// A string literal's text: escapes decoded, a text block without its indentation.
    fn string(&self, node: Node<'_>) -> String {
        let written = self.text(node);
        if let Some(block) = written
            .strip_prefix("\"\"\"")
            .and_then(|t| t.strip_suffix("\"\"\""))
        {
            return unescape(&unindent(block));
        }
        unescape(written.trim_matches('"'))
    }
}

/// A text block's lines without the indentation they share and the spaces at their ends.
fn unindent(block: &str) -> String {
    let lines: Vec<&str> = block.split('\n').skip(1).collect();
    let last = lines.len().saturating_sub(1);
    let shared = lines
        .iter()
        .enumerate()
        .filter(|(i, l)| *i == last || !l.trim().is_empty())
        .map(|(_, l)| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    let stripped: Vec<&str> = lines
        .iter()
        .map(|l| l.get(shared..).unwrap_or_default().trim_end())
        .collect();
    stripped.join("\n")
}

/// Java's escape sequences, decoded.
pub fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('b') => out.push('\u{8}'),
            Some('f') => out.push('\u{c}'),
            Some('s') => out.push(' '),
            Some('\n') | None => {}
            Some('u') => {
                while chars.next_if_eq(&'u').is_some() {}
                let hex: String = chars.by_ref().take(4).collect();
                let decoded = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32);
                out.push(decoded.unwrap_or(char::REPLACEMENT_CHARACTER));
            }
            Some(digit @ '0'..='7') => {
                let mut value = digit.to_digit(8).unwrap_or(0);
                while value < 32
                    && let Some(next) = chars.next_if(|c| ('0'..='7').contains(c))
                {
                    value = value * 8 + next.to_digit(8).unwrap_or(0);
                }
                out.push(char::from_u32(value).unwrap_or(char::REPLACEMENT_CHARACTER));
            }
            Some(other) => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    type Test = Result<(), Box<dyn std::error::Error>>;

    const WRITTEN: &str = r#"
            package com.shop;
            import java.util.List;
            import static com.tngtech.archunit.base.DescribedPredicate.*;
            @AnalyzeClasses(packages = {"com.shop", "com.web"}) @Tag("x")
            class Rules extends Base<String> {
                // a comment
                @ArchTest static final ArchRule one = classes().that( /* here */ )
                    .areAnnotatedWith(Entity.class), two = null;
                private int unset;
                enum E { A; static final String S = "s"; class Deep {} }
                @ArchTest void all(JavaClasses classes, String... more) {
                    var name = "a" + 1;
                    this.other = (String) (name);
                    if (true) { one.check(classes); } else two.check(classes);
                    for (String x : more) one.check(x);
                    more.forEach(m -> one.check(m));
                    more.forEach(m -> { one.check(m); });
                    return;
                }
                abstract void none();
            }
            "#;

    #[test]
    fn a_file_is_read_as_written() -> Test {
        let file = parse(WRITTEN, "Rules.java")?;
        assert_eq!(file.package, "com.shop");
        assert_eq!(
            file.imports,
            [
                Import {
                    name: "java.util.List".into(),
                    is_static: false,
                    all: false
                },
                Import {
                    name: "com.tngtech.archunit.base.DescribedPredicate".into(),
                    is_static: true,
                    all: true
                },
            ]
        );
        let names: Vec<&str> = file.types.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "com.shop.Rules",
                "com.shop.Rules$E",
                "com.shop.Rules$E$Deep"
            ]
        );
        let rules = &file.types[0];
        assert_eq!(rules.superclass.as_deref(), Some("Base"));
        assert_eq!(
            rules.annotations[0].argument("packages"),
            Some(&Expr::List(vec![
                Expr::Str("com.shop".into()),
                Expr::Str("com.web".into())
            ]))
        );
        assert_eq!(
            rules.annotations[1].argument("value"),
            Some(&Expr::Str("x".into()))
        );
        assert_eq!(rules.annotations[1].argument("packages"), None);
        let [one, two] = rules.fields.as_slice() else {
            return Err(format!("{:?}", rules.fields).into());
        };
        assert_eq!(
            (one.name.as_str(), one.ty.as_str(), one.line),
            ("one", "ArchRule", 8)
        );
        assert_eq!(
            one.value,
            Expr::Call(
                Some(Box::new(Expr::Call(
                    Some(Box::new(Expr::Call(None, "classes".into(), vec![]))),
                    "that".into(),
                    vec![]
                ))),
                "areAnnotatedWith".into(),
                vec![Expr::Class("Entity".into())]
            )
        );
        assert_eq!(one.annotations, two.annotations);
        assert_eq!(two.value, Expr::Code("null".into()));
        assert_eq!(file.types[1].fields[0].name, "S");
        Ok(())
    }

    #[test]
    fn a_body_is_read_statement_by_statement() -> Test {
        let file = parse(WRITTEN, "Rules.java")?;
        let rules = &file.types[0];
        let all = &rules.methods[0];
        assert_eq!(
            rules.methods.len(),
            1,
            "a method without a body has nothing to read"
        );
        assert_eq!((all.parameters.len(), all.varargs, all.line), (2, true, 12));
        let check = |argument: &str| {
            Expr::Call(
                Some(Box::new(Expr::Name("one".into()))),
                "check".into(),
                vec![Expr::Name(argument.into())],
            )
        };
        assert_eq!(
            all.body[0],
            Stmt::Set(
                "name".into(),
                Expr::Plus(Box::new(Expr::Str("a".into())), Box::new(Expr::Int(1))),
                "\"a\" + 1".into()
            )
        );
        assert_eq!(
            all.body[1],
            Stmt::Set(
                "other".into(),
                Expr::Name("name".into()),
                "(String) (name)".into()
            )
        );
        assert_eq!(all.body[2], Stmt::Control);
        assert_eq!(
            all.body[3],
            Stmt::Run(check("classes"), 15, "one.check(classes)".into())
        );
        assert!(
            matches!(&all.body[4], Stmt::Run(..)),
            "the branch without braces"
        );
        assert_eq!(all.body[5], Stmt::Control);
        assert_eq!(
            all.body[6],
            Stmt::Run(check("x"), 16, "one.check(x)".into())
        );
        for ran in &all.body[7..9] {
            let Stmt::Run(Expr::Call(_, _, arguments), _, _) = ran else {
                return Err(format!("{ran:?}").into());
            };
            let [Expr::Lambda(body, _)] = arguments.as_slice() else {
                return Err(format!("{arguments:?}").into());
            };
            assert!(matches!(&body[..], [Stmt::Run(e, _, _)] if *e == check("m")));
        }
        Ok(())
    }

    #[test]
    fn expressions_nobody_reads_keep_their_text() -> Test {
        let file = parse(
            "class A { Object o = new P<X>(\"p\") { boolean test() { return true; } };\
             Object n = new Q<X>(1_000L); Object t = a ? b : c; Object m = String::valueOf;\
             String[] s = new String[] {\"a\"}; String[] e = new String[3];\
             Object q = com.shop.Outer.X; Object k = int[].class; Object l = Map.Entry.class; }",
            "A.java",
        )?;
        let values: Vec<&Expr> = file.types[0].fields.iter().map(|f| &f.value).collect();
        assert!(matches!(values[0], Expr::Code(t) if t.starts_with("new P<X>(\"p\") {")));
        assert_eq!(values[1], &Expr::New("Q".into(), vec![Expr::Int(1000)]));
        assert_eq!(values[2], &Expr::Code("a ? b : c".into()));
        assert_eq!(values[3], &Expr::Code("String::valueOf".into()));
        assert_eq!(values[4], &Expr::List(vec![Expr::Str("a".into())]));
        assert_eq!(values[5], &Expr::Code("new String[3]".into()));
        assert!(
            matches!(values[6], Expr::Member(on, x) if x == "X" && matches!(&**on, Expr::Member(..)))
        );
        assert_eq!(values[7], &Expr::Class("int[]".into()));
        assert_eq!(values[8], &Expr::Class("Map.Entry".into()));
        Ok(())
    }

    #[test]
    fn strings_are_decoded() {
        for (written, meant) in [
            (r"a\tb\n\\", "a\tb\n\\"),
            (r"\u0041\uu0042", "AB"),
            (r"\101\0x\377", "A\0x\u{ff}"),
            (r"\s\'\r\b\f", " '\r\u{8}\u{c}"),
            (r"\uZZZZ", "\u{fffd}"),
        ] {
            assert_eq!(unescape(written), meant, "{written}");
        }
        assert_eq!(unindent("\n    a\n      b  \n\n    "), "a\n  b\n\n");
        assert_eq!(one_line("a( b\n   .c()\n  .d )"), "a(b.c().d )");
    }
}
