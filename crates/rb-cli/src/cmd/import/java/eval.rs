//! What a Java expression in an architecture test stands for: constants, helper methods and class
//! names are resolved, and a call to `ArchUnit` is kept as a call.
//!
//! - Plan: [0006, Step 8](../../../../../../docs/plans/pending/0006-java-archunit.md#step-8-import-archunit-for-java-archunitproperties-the-freeze-store-6e)
//! - Decisions: [ADR-0041](../../../../../../docs/adr/0041-java-is-the-fourth-language.md),
//!   [ADR-0014](../../../../../../docs/adr/0014-no-invented-cross-language-edges.md) (nothing is guessed)
//! - Requirement: [FR-CLI-04](../../../../../../docs/prd.md#fr-cli-04)
//!
//! Nothing is run. A helper is followed when it only binds names and returns a value; anything
//! else is a [`Val::Unknown`] that says why, and a rule that needs one is refused with that reason.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::source::{self, Expr, Field, Method, SourceFile, Stmt, TypeDecl};
use super::{shown, walk};
use crate::cmd::import::ImportError;

/// How deep helpers may call each other, so one that calls itself ends.
const DEPTH: usize = 40;

/// The types of `java.lang` a test names without an import.
const JAVA_LANG: &[&str] = &[
    "Appendable",
    "AssertionError",
    "AutoCloseable",
    "Boolean",
    "Byte",
    "CharSequence",
    "Character",
    "Class",
    "ClassCastException",
    "ClassLoader",
    "ClassNotFoundException",
    "CloneNotSupportedException",
    "Cloneable",
    "Comparable",
    "Deprecated",
    "Double",
    "Enum",
    "Error",
    "Exception",
    "Float",
    "FunctionalInterface",
    "IllegalAccessException",
    "IllegalArgumentException",
    "IllegalStateException",
    "IndexOutOfBoundsException",
    "Integer",
    "InterruptedException",
    "Iterable",
    "Long",
    "Math",
    "Module",
    "NoSuchFieldException",
    "NoSuchMethodException",
    "NullPointerException",
    "Number",
    "NumberFormatException",
    "Object",
    "Override",
    "Package",
    "Process",
    "ProcessBuilder",
    "Record",
    "ReflectiveOperationException",
    "Runnable",
    "Runtime",
    "RuntimeException",
    "SafeVarargs",
    "SecurityException",
    "Short",
    "StackOverflowError",
    "StackTraceElement",
    "String",
    "StringBuffer",
    "StringBuilder",
    "SuppressWarnings",
    "System",
    "Thread",
    "ThreadLocal",
    "Throwable",
    "UnsupportedOperationException",
    "Void",
];

/// A primitive type and its letter in a class file's array names.
const PRIMITIVES: &[(&str, char)] = &[
    ("boolean", 'Z'),
    ("byte", 'B'),
    ("char", 'C'),
    ("double", 'D'),
    ("float", 'F'),
    ("int", 'I'),
    ("long", 'J'),
    ("short", 'S'),
    ("void", 'V'),
];

/// The value of an expression.
#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    /// A string.
    Str(String),
    /// An integer.
    Int(i64),
    /// A boolean.
    Bool(bool),
    /// A class, by its name in class files.
    Class(String),
    /// An array or a collection.
    List(Vec<Val>),
    /// A constant of a library: an enum's, or one of `ArchUnit`'s rules and predicates.
    Constant(String),
    /// A call to a library, on nothing or on a value.
    Call(Option<Box<Val>>, String, Vec<Val>),
    /// A file next to a class: the class and the path.
    Resource(String, String),
    /// The test's own Java, as written: a lambda, an anonymous class, an object it makes.
    Code(String),
    /// No value, and why.
    Unknown(String),
}

impl Val {
    /// The calls of a chain from its root: `(name, arguments)`.
    pub fn links(&self) -> Vec<(&str, &[Self])> {
        let mut out = Vec::new();
        let mut at = Some(self);
        while let Some(value) = at {
            at = None;
            match value {
                Self::Call(on, name, arguments) => {
                    out.push((name.as_str(), arguments.as_slice()));
                    at = on.as_deref();
                }
                Self::Constant(name) => out.push((name.as_str(), &[])),
                _ => {}
            }
        }
        out.reverse();
        out
    }

    /// What a chain stands on, when that is no call: the test's own object, or no value.
    pub fn base(&self) -> &Self {
        match self {
            Self::Call(Some(on), _, _) => on.base(),
            other => other,
        }
    }
}

/// Where a name is looked up: a type of a file, and the variables in force.
#[derive(Debug, Clone)]
pub struct Scope {
    file: Rc<SourceFile>,
    at: usize,
    names: BTreeMap<String, Val>,
    /// The variables' values as written.
    texts: BTreeMap<String, String>,
    depth: usize,
}

impl Scope {
    /// The scope of the type at index `at` of a file.
    pub fn new(file: Rc<SourceFile>, at: usize) -> Self {
        Self {
            file,
            at,
            names: BTreeMap::new(),
            texts: BTreeMap::new(),
            depth: 0,
        }
    }

    /// The type.
    pub fn decl(&self) -> &TypeDecl {
        &self.file.types[self.at]
    }

    /// The file the type is in.
    pub fn file(&self) -> &Rc<SourceFile> {
        &self.file
    }

    /// Binds a variable.
    pub fn bind(&mut self, name: &str, value: Val) {
        self.names.insert(name.to_owned(), value);
    }

    /// Notes a variable's value as written.
    pub fn note(&mut self, name: &str, text: &str) {
        self.texts.insert(name.to_owned(), text.to_owned());
    }

    /// A variable's value as written.
    pub fn noted(&self, name: &str) -> Option<&str> {
        self.texts.get(name).map(String::as_str)
    }
}

/// The sources: the tests, and the rest of the build, read when a test names something in it.
pub struct Program {
    /// The files to import, in order.
    pub tests: Vec<Rc<SourceFile>>,
    /// Where each top-level type of the build is declared.
    paths: BTreeMap<String, PathBuf>,
    /// Types named by a saved graph.
    known: BTreeSet<String>,
    /// What the shown path of a file read later is relative to.
    cwd: PathBuf,
    parsed: RefCell<BTreeMap<String, Option<Rc<SourceFile>>>>,
    /// The members a value was read from: `Type.member`.
    used: RefCell<BTreeMap<String, usize>>,
}

/// The package a Java source declares, read without parsing the file.
fn package_of(source: &str) -> String {
    source
        .lines()
        .map(str::trim)
        .find_map(|l| l.strip_prefix("package ")?.split(';').next().map(str::trim))
        .unwrap_or_default()
        .to_owned()
}

/// The class a file in a source folder of the usual shape (`src/main/java/com/shop/Order.java`) is
/// named after. A large build has tens of thousands of files, of which a test names a few, so they
/// are told by where they are and only the others are opened.
fn placed(path: &Path) -> Option<String> {
    let parts: Vec<&str> = path.iter().filter_map(|p| p.to_str()).collect();
    let folder = parts
        .windows(3)
        .position(|w| w[0] == "src" && w[2] == "java")?;
    let name = parts.get(folder + 3..)?.join(".");
    Some(name.strip_suffix(".java")?.to_owned())
}

/// `ArchUnit`'s own classes: a call to one is what is translated, so in its own repository their
/// source is as little read as anywhere else.
fn of_archunit(class: &str) -> bool {
    class
        .strip_prefix("com.tngtech.archunit.")
        .is_some_and(|rest| {
            ["base.", "core.", "junit.", "lang.", "library."]
                .iter()
                .any(|p| rest.starts_with(p))
        })
}

/// `package.name`, or the name alone in the default package.
fn within(package: &str, name: &str) -> String {
    if package.is_empty() {
        name.to_owned()
    } else {
        format!("{package}.{name}")
    }
}

/// A dotted name as class files write it: what follows the first capitalised part is nested.
fn binary(dotted: &str) -> String {
    let mut out = String::new();
    let mut nested = false;
    for part in dotted.split('.') {
        if !out.is_empty() {
            out.push(if nested { '$' } else { '.' });
        }
        nested = nested || part.starts_with(|c: char| c.is_uppercase());
        out.push_str(part);
    }
    out
}

/// The name of a class without its package and the classes around it.
pub fn simple(class: &str) -> &str {
    class.rsplit(['.', '$']).next().unwrap_or(class)
}

/// The package of a class.
pub fn package(class: &str) -> &str {
    class.rsplit_once('.').map_or("", |(p, _)| p)
}

/// `String.format`, for the conversions a description uses.
fn format(pattern: &str, arguments: &[Val]) -> Option<String> {
    let mut out = String::new();
    let mut rest = arguments.iter();
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next()? {
            '%' => out.push('%'),
            'n' => out.push('\n'),
            's' | 'd' => out.push_str(&text(rest.next()?)?),
            _ => return None,
        }
    }
    Some(out)
}

/// What a value is in a concatenation.
fn text(value: &Val) -> Option<String> {
    match value {
        Val::Str(s) => Some(s.clone()),
        Val::Int(n) => Some(n.to_string()),
        Val::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// The dotted path an expression is written as, if it is one.
fn path(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Name(name) => Some(name.clone()),
        Expr::Member(on, name) => Some(format!("{}.{name}", path(on)?)),
        _ => None,
    }
}

impl Program {
    /// Reads the tests, and notes where every type under `root` is declared.
    ///
    /// # Errors
    /// [`ImportError`] when a test cannot be read.
    pub fn read(
        tests: &[(PathBuf, String)],
        roots: &[PathBuf],
        known: BTreeSet<String>,
        cwd: &Path,
    ) -> Result<Self, ImportError> {
        let mut files = Vec::new();
        for (path, shown) in tests {
            let source = std::fs::read_to_string(path).map_err(|e| ImportError::Read {
                file: shown.clone(),
                reason: e.to_string(),
            })?;
            files.push(Rc::new(source::parse(&source, shown)?));
        }
        let mut program = Self::from_files(files);
        program.known = known;
        cwd.clone_into(&mut program.cwd);
        for (root, path) in roots
            .iter()
            .flat_map(|r| walk(r).into_iter().map(move |p| (r, p)))
        {
            let name = placed(path.strip_prefix(root).unwrap_or(&path)).or_else(|| {
                // A file that cannot be read declares nothing a test could name.
                let source = std::fs::read_to_string(&path).ok()?;
                let stem = path.file_stem()?.to_string_lossy();
                Some(within(&package_of(&source), &stem))
            });
            if let Some(name) = name.filter(|n| !of_archunit(n)) {
                program.paths.entry(name).or_insert(path);
            }
        }
        Ok(program)
    }

    /// A program of parsed files alone.
    pub fn from_files(files: Vec<Rc<SourceFile>>) -> Self {
        let mut parsed = BTreeMap::new();
        for file in &files {
            for decl in file.types.iter().filter(|t| !t.name.contains('$')) {
                parsed
                    .entry(decl.name.clone())
                    .or_insert_with(|| Some(Rc::clone(file)));
            }
        }
        Self {
            tests: files,
            paths: BTreeMap::new(),
            known: BTreeSet::new(),
            cwd: PathBuf::new(),
            parsed: RefCell::new(parsed),
            used: RefCell::new(BTreeMap::new()),
        }
    }

    /// Whether a member's value was read while another was evaluated.
    pub fn was_used(&self, class: &str, member: &str) -> bool {
        self.times_used(class, member) > 0
    }

    /// How often a member's value was read.
    pub fn times_used(&self, class: &str, member: &str) -> usize {
        self.used
            .borrow()
            .get(&format!("{class}.{member}"))
            .copied()
            .unwrap_or(0)
    }

    fn use_of(&self, class: &str, member: &str) {
        *self
            .used
            .borrow_mut()
            .entry(format!("{class}.{member}"))
            .or_insert(0) += 1;
    }

    /// The scope of a class's superclass, if the build has its source.
    pub fn parent(&self, scope: &Scope) -> Option<Scope> {
        let written = scope.decl().superclass.clone()?;
        self.scope_of(&self.inherited(scope, &written)?)
    }

    /// Where the source of a class is, if the build has it.
    pub fn path_of(&self, class: &str) -> Option<&Path> {
        self.paths
            .get(class.split('$').next()?)
            .map(PathBuf::as_path)
    }

    /// The scope of a class whose source the build has.
    pub fn scope_of(&self, class: &str) -> Option<Scope> {
        let top = class.split('$').next()?.to_owned();
        let found = self.parsed.borrow().get(&top).cloned();
        let file = if let Some(file) = found {
            file
        } else {
            let path = self.paths.get(&top)?;
            let file = std::fs::read_to_string(path)
                .ok()
                .and_then(|s| source::parse(&s, &shown(path, &self.cwd)).ok())
                .map(Rc::new);
            self.parsed.borrow_mut().insert(top, file.clone());
            file
        }?;
        let at = file.types.iter().position(|t| t.name == class)?;
        Some(Scope::new(file, at))
    }

    fn exists(&self, class: &str) -> bool {
        self.known.contains(class)
            || self.paths.contains_key(class)
            || self.scope_of(class).is_some()
    }

    /// The name in class files of a type as a scope's code writes it.
    ///
    /// # Errors
    /// Why no single type is meant.
    pub fn class(&self, scope: &Scope, written: &str) -> Result<String, String> {
        if let Some(element) = written.strip_suffix("[]") {
            let of = self.class(scope, element)?;
            let letter = PRIMITIVES.iter().find(|(n, _)| *n == of);
            return Ok(match letter {
                Some((_, letter)) => format!("[{letter}"),
                None if of.starts_with('[') => format!("[{of}"),
                None => format!("[L{of};"),
            });
        }
        if PRIMITIVES.iter().any(|(n, _)| *n == written) {
            return Ok(written.to_owned());
        }
        let (first, rest) = written.split_once('.').unwrap_or((written, ""));
        let nested = |outer: String| {
            if rest.is_empty() {
                outer
            } else {
                format!("{outer}${}", rest.replace('.', "$"))
            }
        };
        for outer in self.around(scope) {
            let inner = format!("{}${first}", outer.decl().name);
            if self.exists(&inner) {
                return Ok(nested(inner));
            }
        }
        let file = &scope.file;
        let last = |name: &str| name.rsplit('.').next().unwrap_or(name).to_owned();
        if let Some(import) = file
            .imports
            .iter()
            .find(|i| !i.all && last(&i.name) == first)
        {
            return Ok(nested(binary(&import.name)));
        }
        let beside = within(&file.package, first);
        if self.exists(&beside) {
            return Ok(nested(beside));
        }
        let wild: Vec<&source::Import> = file.imports.iter().filter(|i| i.all).collect();
        for import in &wild {
            let owner = binary(&import.name);
            let joint = if simple(&owner).starts_with(char::is_uppercase) {
                '$'
            } else {
                '.'
            };
            let there = format!("{owner}{joint}{first}");
            if self.exists(&there) {
                return Ok(nested(there));
            }
        }
        if JAVA_LANG.contains(&first) {
            return Ok(nested(format!("java.lang.{first}")));
        }
        if first.starts_with(|c: char| c.is_lowercase()) && !rest.is_empty() {
            return Ok(binary(written));
        }
        let packages: Vec<&&source::Import> = wild.iter().filter(|i| !i.is_static).collect();
        match packages.as_slice() {
            // It compiles, so what no source here declares is in the one package left.
            [only] => Ok(nested(within(&only.name, first))),
            [] => Err(format!("nothing says which package `{first}` is in")),
            _ => Err(format!(
                "`{first}` may be in any of the packages imported whole"
            )),
        }
    }

    /// The types whose members a scope's code names without a qualifier: the type, its
    /// superclasses, and the same for each type around it.
    fn around(&self, scope: &Scope) -> Vec<Scope> {
        let mut out: Vec<Scope> = Vec::new();
        let mut name = scope.decl().name.clone();
        loop {
            let mut class = Some(name.clone());
            while let Some(found) = class.take().and_then(|c| self.scope_of(&c)) {
                if out.iter().any(|s| s.decl().name == found.decl().name) {
                    break;
                }
                class = self.parent(&found).map(|p| p.decl().name.clone());
                out.push(found);
            }
            match name.rsplit_once('$') {
                Some((outer, _)) => name = outer.to_owned(),
                None => return out,
            }
        }
    }

    /// A superclass, by an import or beside the class: [`Self::class`] would ask for the
    /// superclasses again.
    fn inherited(&self, scope: &Scope, written: &str) -> Option<String> {
        let file = &scope.file;
        let imported = file
            .imports
            .iter()
            .find(|i| !i.all && i.name.rsplit('.').next() == Some(written))
            .map(|i| binary(&i.name));
        let outer = scope
            .decl()
            .name
            .rsplit_once('$')
            .map(|(o, _)| format!("{o}${written}"));
        imported
            .into_iter()
            .chain(outer)
            .chain([within(&file.package, &binary(written))])
            .find(|c| self.exists(c))
    }

    /// The field a name without a qualifier is, and the scope of its type.
    pub fn field(&self, scope: &Scope, name: &str) -> Option<(Scope, Field)> {
        self.around(scope).into_iter().find_map(|s| {
            let field = s.decl().fields.iter().find(|f| f.name == name)?.clone();
            Some((s, field))
        })
    }

    /// The method a call without a qualifier reaches, and the scope of its type.
    pub fn method(&self, scope: &Scope, name: &str, count: usize) -> Option<(Scope, Method)> {
        self.around(scope).into_iter().find_map(|s| {
            let fits = |m: &&Method| {
                m.name == name
                    && (m.parameters.len() == count
                        || (m.varargs && count + 1 >= m.parameters.len()))
            };
            let method = s.decl().methods.iter().find(fits)?.clone();
            Some((s, method))
        })
    }

    /// The type of the build a static import takes `name` from.
    fn statically(&self, scope: &Scope, name: &str) -> Vec<Scope> {
        scope
            .file
            .imports
            .iter()
            .filter(|i| i.is_static)
            .filter_map(|i| match i.name.rsplit_once('.') {
                _ if i.all => Some(i.name.as_str()),
                Some((owner, member)) if member == name => Some(owner),
                _ => None,
            })
            .filter_map(|owner| self.scope_of(&binary(owner)))
            .collect()
    }

    /// The value of a field, from its initializer.
    pub fn field_value(&self, scope: &Scope, field: &Field) -> Val {
        self.use_of(&scope.decl().name, &field.name);
        let mut inner = scope.clone();
        inner.names.clear();
        inner.texts.clear();
        self.eval(&inner, &field.value)
    }

    /// The scope inside a method called with these arguments; a parameter without one has a value
    /// only the test's run knows.
    pub fn bound(scope: &Scope, method: &Method, mut arguments: Vec<Val>) -> Scope {
        let mut inner = scope.clone();
        inner.names.clear();
        inner.texts.clear();
        let last = method.parameters.len().saturating_sub(1);
        if method.varargs && arguments.len() >= last {
            let whole = arguments.len() == last + 1 && matches!(arguments[last], Val::List(_));
            if !whole {
                let rest = arguments.split_off(last);
                arguments.push(Val::List(rest));
            }
        }
        let mut arguments = arguments.into_iter();
        for name in &method.parameters {
            let value = arguments.next().unwrap_or_else(|| {
                Val::Unknown(format!(
                    "the value of `{name}` is known only when the test runs"
                ))
            });
            inner.bind(name, value);
        }
        inner
    }

    /// The value a method without parameters returns.
    pub fn method_value(&self, scope: &Scope, method: &Method) -> Val {
        self.inline(scope, method, Vec::new(), scope.depth + 1)
    }

    /// The value a method returns for these arguments, if it only binds names and returns.
    fn inline(&self, scope: &Scope, method: &Method, arguments: Vec<Val>, depth: usize) -> Val {
        if depth > DEPTH {
            return Val::Unknown(format!("`{}` calls itself", method.name));
        }
        self.use_of(&scope.decl().name, &method.name);
        let mut inner = Self::bound(scope, method, arguments);
        inner.depth = depth;
        for statement in &method.body {
            match statement {
                Stmt::Set(name, value, _) => {
                    let value = self.eval(&inner, value);
                    inner.bind(name, value);
                }
                Stmt::Return(value, _) => return self.eval(&inner, value),
                Stmt::Run(..) | Stmt::Control => break,
            }
        }
        Val::Unknown(format!("`{}` computes its result in Java", method.name))
    }

    /// The value of an expression.
    pub fn eval(&self, scope: &Scope, expr: &Expr) -> Val {
        match expr {
            Expr::Str(s) => Val::Str(s.clone()),
            Expr::Int(n) => Val::Int(*n),
            Expr::Bool(b) => Val::Bool(*b),
            Expr::Class(written) => match self.class(scope, written) {
                Ok(name) => Val::Class(name),
                Err(why) => Val::Unknown(why),
            },
            Expr::List(items) => Val::List(items.iter().map(|i| self.eval(scope, i)).collect()),
            Expr::Plus(left, right) => {
                let (left, right) = (self.eval(scope, left), self.eval(scope, right));
                match (text(&left), text(&right), left, right) {
                    (_, _, unknown @ Val::Unknown(_), _) | (_, _, _, unknown @ Val::Unknown(_)) => {
                        unknown
                    }
                    (Some(l), Some(r), _, _) => Val::Str(l + &r),
                    _ => Val::Unknown("a text is put together in Java".to_owned()),
                }
            }
            Expr::Lambda(_, written) | Expr::Code(written) => Val::Code(written.clone()),
            Expr::New(class, arguments) => self.object(scope, class, arguments),
            Expr::Name(name) => self.name(scope, name),
            Expr::Member(on, name) => self.member(scope, on, name),
            Expr::Call(on, name, arguments) => {
                let arguments: Vec<Val> = arguments.iter().map(|a| self.eval(scope, a)).collect();
                match on {
                    None => self.called(scope, name, arguments),
                    Some(on) => self.called_on(scope, on, name, arguments),
                }
            }
        }
    }

    fn object(&self, scope: &Scope, class: &str, arguments: &[Expr]) -> Val {
        let values = || {
            arguments
                .iter()
                .map(|a| self.eval(scope, a))
                .collect::<Vec<_>>()
        };
        match class {
            "ClassFileImporter" => Val::Call(None, class.to_owned(), values()),
            "File" | "String" => match values().as_slice() {
                [one] => one.clone(),
                _ => Val::Code(format!("new {class}(…)")),
            },
            _ => Val::Code(format!("new {class}(…)")),
        }
    }

    fn name(&self, scope: &Scope, name: &str) -> Val {
        if let Some(value) = scope.names.get(name) {
            return value.clone();
        }
        let deeper = |mut found: Scope| {
            found.depth = scope.depth + 1;
            found
        };
        if scope.depth > DEPTH {
            return Val::Unknown(format!("`{name}` is defined by itself"));
        }
        if let Some((found, field)) = self.field(scope, name) {
            return self.field_value(&deeper(found), &field);
        }
        for owner in self.statically(scope, name) {
            if let Some((found, field)) = self.field(&owner, name) {
                return self.field_value(&deeper(found), &field);
            }
        }
        let imported = scope
            .file
            .imports
            .iter()
            .any(|i| i.is_static && (i.all || i.name.rsplit('.').next() == Some(name)));
        if imported {
            Val::Constant(name.to_owned())
        } else {
            Val::Unknown(format!("`{name}` has a value only when the test runs"))
        }
    }

    /// Whether an expression names a type and not a variable or a field.
    fn type_path(&self, scope: &Scope, expr: &Expr) -> Option<String> {
        let written = path(expr)?;
        let first = written.split('.').next()?;
        if first == "this" || scope.names.contains_key(first) || self.field(scope, first).is_some()
        {
            return None;
        }
        let last = simple(&written);
        // `GET_PACKAGE_NAME` and `INTERFACES` are constants, and no type is written so.
        let constant = last.len() > 1 && !last.contains(|c: char| c.is_lowercase());
        (last.starts_with(|c: char| c.is_uppercase()) && !constant).then_some(written)
    }

    fn member(&self, scope: &Scope, on: &Expr, name: &str) -> Val {
        if matches!(on, Expr::Name(this) if this == "this") {
            return self.name(scope, name);
        }
        if let Some(class) = self.type_path(scope, on) {
            let found = self
                .class(scope, &class)
                .ok()
                .and_then(|c| self.scope_of(&c))
                .and_then(|owner| self.field(&owner, name));
            return match found {
                Some((mut found, field)) if scope.depth <= DEPTH => {
                    found.depth = scope.depth + 1;
                    self.field_value(&found, &field)
                }
                _ => Val::Constant(name.to_owned()),
            };
        }
        match self.eval(scope, on) {
            unknown @ (Val::Unknown(_) | Val::Code(_)) => unknown,
            _ => Val::Unknown(format!("`.{name}` has a value only when the test runs")),
        }
    }

    fn called(&self, scope: &Scope, name: &str, arguments: Vec<Val>) -> Val {
        if let Some((found, method)) = self.method(scope, name, arguments.len()) {
            return self.inline(&found, &method, arguments, scope.depth + 1);
        }
        for owner in self.statically(scope, name) {
            if let Some((found, method)) = self.method(&owner, name, arguments.len()) {
                return self.inline(&found, &method, arguments, scope.depth + 1);
            }
        }
        collection(name, &arguments).unwrap_or_else(|| Val::Call(None, name.to_owned(), arguments))
    }

    fn called_on(&self, scope: &Scope, on: &Expr, name: &str, arguments: Vec<Val>) -> Val {
        if matches!(on, Expr::Name(this) if this == "this") {
            return self.called(scope, name, arguments);
        }
        if let Some(class) = self.type_path(scope, on) {
            let owner = self
                .class(scope, &class)
                .ok()
                .and_then(|c| self.scope_of(&c));
            if let Some(owner) = owner {
                return match self.method(&owner, name, arguments.len()) {
                    Some((found, method)) => {
                        self.inline(&found, &method, arguments, scope.depth + 1)
                    }
                    None => Val::Code(format!("{class}.{name}(…)")),
                };
            }
            return library_static(simple(&class), name, arguments);
        }
        on_value(self.eval(scope, on), name, arguments)
    }
}

/// `List.of(…)` and its relatives, by the method's name alone.
fn collection(name: &str, arguments: &[Val]) -> Option<Val> {
    matches!(
        name,
        "asList" | "singletonList" | "singleton" | "emptyList" | "emptySet"
    )
    .then(|| match arguments {
        [Val::List(items)] => Val::List(items.clone()),
        items => Val::List(items.to_vec()),
    })
}

/// A static method of the JDK whose result is known, or a call to a library.
fn library_static(class: &str, name: &str, arguments: Vec<Val>) -> Val {
    let known = match (class, name, arguments.as_slice()) {
        (
            "List" | "Set" | "Stream" | "ImmutableList" | "ImmutableSet",
            "of" | "copyOf",
            [Val::List(items)],
        ) => Some(Val::List(items.clone())),
        ("List" | "Set" | "Stream" | "ImmutableList" | "ImmutableSet", "of", items) => {
            Some(Val::List(items.to_vec()))
        }
        ("String", "format", [Val::Str(pattern), rest @ ..]) => {
            let rest = match rest {
                [Val::List(items)] => items,
                rest => rest,
            };
            Some(format(pattern, rest).map_or_else(
                || Val::Unknown("a text is put together in Java".to_owned()),
                Val::Str,
            ))
        }
        ("String", "valueOf", [one]) => text(one).map(Val::Str),
        ("Path" | "Paths", "of" | "get", parts) => parts
            .iter()
            .map(text)
            .collect::<Option<Vec<String>>>()
            .map(|p| Val::Str(p.join("/"))),
        _ => collection(name, &arguments),
    };
    known.unwrap_or_else(|| Val::Call(None, name.to_owned(), arguments))
}

/// A call on a value: what a string, a class or a list answers, and a call to a library else.
fn on_value(on: Val, name: &str, arguments: Vec<Val>) -> Val {
    let in_java = || Val::Unknown(format!("`.{name}(…)` has a value only when the test runs"));
    match (&on, name, arguments.as_slice()) {
        // What `getPackage()` gives is the package's name, whose `getName()` is itself.
        (Val::Unknown(_) | Val::Code(_), _, _)
        | (Val::Str(_), "toString" | "getName" | "toAbsolutePath" | "toFile" | "toPath", [])
        | (Val::List(_), "stream" | "toList" | "toArray" | "iterator", _) => on,
        (Val::Str(s), "concat", [Val::Str(more)]) => Val::Str(format!("{s}{more}")),
        (Val::Str(s), "formatted", rest) => format(s, rest).map_or_else(in_java, Val::Str),
        (Val::Str(s), "replace", [Val::Str(from), Val::Str(to)]) => Val::Str(s.replace(from, to)),
        (Val::Str(s), "toLowerCase", []) => Val::Str(s.to_lowercase()),
        (Val::Str(s), "toUpperCase", []) => Val::Str(s.to_uppercase()),
        (Val::Str(s), "trim" | "strip", []) => Val::Str(s.trim().to_owned()),
        (Val::Class(c), "getName" | "getTypeName", []) => Val::Str(c.clone()),
        (Val::Class(c), "getCanonicalName", []) => Val::Str(c.replace('$', ".")),
        (Val::Class(c), "getSimpleName", []) => Val::Str(simple(c).to_owned()),
        (Val::Class(c), "getPackage" | "getPackageName", []) => Val::Str(package(c).to_owned()),
        (Val::Class(c), "getResource", [Val::Str(p)]) => Val::Resource(c.clone(), p.clone()),
        (
            Val::Str(_)
            | Val::Int(_)
            | Val::Bool(_)
            | Val::Class(_)
            | Val::List(_)
            | Val::Resource(..),
            _,
            _,
        ) => in_java(),
        (Val::Constant(_) | Val::Call(..), _, _) => {
            Val::Call(Some(Box::new(on)), name.to_owned(), arguments)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Test = Result<(), Box<dyn std::error::Error>>;

    fn program(files: &[&str]) -> Result<Program, ImportError> {
        let parsed: Result<Vec<_>, _> = files
            .iter()
            .map(|f| source::parse(f, "T.java").map(Rc::new))
            .collect();
        Ok(Program::from_files(parsed?))
    }

    /// The values of the fields `a`, `b` … of the first type of the first file.
    fn values(files: &[&str]) -> Result<Vec<Val>, ImportError> {
        let program = program(files)?;
        let scope = Scope::new(Rc::clone(&program.tests[0]), 0);
        Ok(scope
            .decl()
            .fields
            .iter()
            .map(|f| program.field_value(&scope, f))
            .collect())
    }

    fn s(text: &str) -> Val {
        Val::Str(text.to_owned())
    }

    #[test]
    fn a_file_in_a_source_folder_is_named_by_its_path() {
        let name = |path: &str| placed(Path::new(path));
        assert_eq!(
            name("core/src/main/java/com/shop/Order.java").as_deref(),
            Some("com.shop.Order")
        );
        assert_eq!(name("src/it/java/Alone.java").as_deref(), Some("Alone"));
        assert_eq!(
            name("src/main/java/com/src/a/java/X.java").as_deref(),
            Some("com.src.a.java.X"),
            "the first is the source folder"
        );
        assert_eq!(name("java/com/shop/Order.java"), None);
        assert_eq!(name("src/com/shop/Order.java"), None);
    }

    #[test]
    fn texts_are_put_together() -> Test {
        let found = values(&[
            r#"package p; import java.util.*; import java.nio.file.Paths;
            class T {
              static final String A = "x" + 1 + true;
              String b = A.concat("..") + this.A;
              String c = String.format("%s-%d%%%n", "a", 2);
              String d = "%s!".formatted(T.class.getSimpleName());
              String e = T.class.getPackage().getName() + T.class.getName() + T.class.getPackageName();
              Object f = List.of("a", A);
              Object g = Arrays.asList(new String[]{"a"}).toArray(new String[0]);
              Object h = Paths.get("a", "b").toFile();
              Object i = String.format("%x", 1);
              Object j = " aB ".trim().toLowerCase().replace("a", "z") + "q".toUpperCase();
              Object k = Outer.In.class.getCanonicalName();
              Object l = T.class.getResource("d.puml");
              Object m = "a" + System.lineSeparator();
              Object n = "a".chars();
              Object o = String.valueOf(3);
            } class Outer { class In {} }"#,
        ])?;
        assert_eq!(
            found[..8],
            [
                s("x1true"),
                s("x1true..x1true"),
                s("a-2%\n"),
                s("T!"),
                s("pp.Tp"),
                Val::List(vec![s("a"), s("x1true")]),
                Val::List(vec![s("a")]),
                s("a/b"),
            ]
        );
        assert!(matches!(&found[8], Val::Unknown(why) if why.contains("in Java")));
        assert_eq!(found[9], s("zbQ"));
        assert_eq!(found[10], s("p.Outer.In"));
        assert_eq!(found[11], Val::Resource("p.T".into(), "d.puml".into()));
        assert!(matches!(&found[12], Val::Unknown(why) if why.contains("in Java")));
        assert!(matches!(&found[13], Val::Unknown(why) if why.contains("`.chars(…)`")));
        assert_eq!(found[14], s("3"));
        Ok(())
    }

    #[test]
    fn helpers_are_followed_and_libraries_are_not() -> Test {
        let found = values(&[
            r#"package p; import static q.Lib.*; import static org.x.Rules.classes; import q.Lib;
            class T extends Base {
              Object a = classes().that().live(twice("m"), all("x", "y"));
              Object b = shared("z");
              Object c = Lib.NAME;
              Object d = LIMIT;
              Object e = inherited();
              Object f = loop("x");
              Object g = busy();
              Object h = Lib.missing();
              Object i = new Lib("x").go();
              Object j = x -> x.ok();
              Object k = unknown;
              Object l = org.x.Kind.FINAL;
              Object m = self;
              Object self = m;
              Object n = all();
              Object o = all(new String[]{"w"});
              Object q = this.twice("n");
              static String twice(String s) { String t = s + s; return t; }
              static String[] all(String... s) { return s; }
              static String loop(String s) { return loop(s); }
              static String busy() { if (true) return "a"; return "b"; }
            }"#,
            r#"package q; public class Lib { public static final String NAME = "lib"; static int LIMIT = 3;
              public static String shared(String a) { return a + NAME; } }"#,
            r#"package p; class Base { String inherited() { return "base"; } }"#,
        ])?;
        assert_eq!(
            found[0].links(),
            [
                ("classes", &[][..]),
                ("that", &[][..]),
                ("live", &[s("mm"), Val::List(vec![s("x"), s("y")])][..]),
            ]
        );
        assert_eq!(found[1..5], [s("zlib"), s("lib"), Val::Int(3), s("base")]);
        assert_eq!(found[5], Val::Unknown("`loop` calls itself".into()));
        assert_eq!(
            found[6],
            Val::Unknown("`busy` computes its result in Java".into())
        );
        assert_eq!(found[7], Val::Code("Lib.missing(…)".into()));
        assert_eq!(found[8], Val::Code("new Lib(…)".into()));
        assert_eq!(found[9], Val::Code("x -> x.ok()".into()));
        assert!(matches!(&found[11], Val::Constant(c) if c == "FINAL"));
        assert!(matches!(&found[12], Val::Unknown(why) if why.contains("by itself")));
        assert_eq!(found[14], Val::List(vec![]));
        assert_eq!(found[15], Val::List(vec![s("w")]));
        assert_eq!(found[16], s("nn"));
        Ok(())
    }

    #[test]
    fn a_name_nothing_binds_has_no_value() -> Test {
        let found = values(&["class T { Object a = later; Object b = later.x; }"])?;
        for value in found {
            assert!(
                matches!(&value, Val::Unknown(why) if why.contains("`later`")),
                "{value:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn a_class_is_found_as_java_finds_it() -> Test {
        let mut program = program(&[
            "package p; import a.b.One; import a.b.Outer.Mid; import w.*; import static s.Holder.*;\
             class T extends Up { class Own {} class Deep { } } class Beside { static class In {} }",
            "package p; class Up { class FromUp {} }",
            "package s; class Holder { class Held {} }",
            "import x.*; import y.*; class U {}",
            "class V {}",
        ])?;
        program.known.insert("w.Known".to_owned());
        let scope = Scope::new(Rc::clone(&program.tests[0]), 0);
        for (written, meant) in [
            ("One", "a.b.One"),
            ("One.Two", "a.b.One$Two"),
            ("Mid", "a.b.Outer$Mid"),
            ("Own", "p.T$Own"),
            ("FromUp", "p.Up$FromUp"),
            ("Held", "s.Holder$Held"),
            ("Beside.In", "p.Beside$In"),
            ("Known", "w.Known"),
            ("String", "java.lang.String"),
            ("Thread.State", "java.lang.Thread$State"),
            ("Elsewhere", "w.Elsewhere"),
            ("c.d.E.F", "c.d.E$F"),
            ("int", "int"),
            ("int[]", "[I"),
            ("One[]", "[La.b.One;"),
            ("int[][]", "[[I"),
        ] {
            assert_eq!(
                program.class(&scope, written).as_deref(),
                Ok(meant),
                "{written}"
            );
        }
        let two = Scope::new(Rc::clone(&program.tests[3]), 0);
        assert!(
            program
                .class(&two, "Nope")
                .is_err_and(|e| e.contains("any of the packages"))
        );
        let none = Scope::new(Rc::clone(&program.tests[4]), 0);
        assert!(
            program
                .class(&none, "Nope")
                .is_err_and(|e| e.contains("nothing says"))
        );
        Ok(())
    }
}
