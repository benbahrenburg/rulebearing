//! The rules of an architecture test: what `ArchUnit`'s runner would check, and what a plain test
//! checks itself.
//!
//! - Plan: [0006, Step 8](../../../../../../docs/plans/pending/0006-java-archunit.md#step-8-import-archunit-for-java-archunitproperties-the-freeze-store-6e)
//! - Decision: [ADR-0041](../../../../../../docs/adr/0041-java-is-the-fourth-language.md)
//! - Requirement: [FR-CLI-04](../../../../../../docs/prd.md#fr-cli-04)
//!
//! | In the source | Read as |
//! | --- | --- |
//! | an `@ArchTest` field, or `rule.check(classes)` in an `@ArchTest` method | a rule over what `@AnalyzeClasses` imports |
//! | `ArchTests.in(Rules.class)`, a superclass | the rules of that class, over what the class that names it imports |
//! | `rule.check(classes)` in a `@Test` method, or in a helper it calls | a rule over what the importer in the test imports |
//! | a class of rules without a test | each rule nothing else is built of |
//! | a test that checks no rule | an entry that stays in `ArchUnit` |

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use super::eval::{Program, Scope, Val};
use super::extent::{self, Extent};
use super::source::{Annotation, Expr, Method, SourceFile, Stmt};

/// How deep a test's helpers are followed.
const DEPTH: usize = 8;

/// Annotations of a method `JUnit` or `TestNG` runs.
const TESTS: &[&str] = &[
    "Test",
    "ParameterizedTest",
    "RepeatedTest",
    "TestFactory",
    "TestTemplate",
];

/// Annotations that switch a test off.
const IGNORED: &[&str] = &["ArchIgnore", "Ignore", "Disabled"];

/// Assertions that what they are given fails.
const FAILS: &[&str] = &[
    "assertThatThrownBy",
    "assertThrows",
    "assertThrowsExactly",
    "isThrownBy",
    "thrownBy",
    "catchThrowable",
    "catchThrowableOfType",
];

/// A rule found.
#[derive(Debug, Clone)]
pub struct Found {
    /// The file, as shown.
    pub file: String,
    /// The 1-based line.
    pub line: usize,
    /// The class it is in.
    pub class: String,
    /// The field or method.
    pub member: String,
    /// The rule as written.
    pub text: String,
    /// What runs it: `@ArchTest`, `check(classes)`.
    pub run: String,
    /// What the rule is.
    pub value: Val,
    /// `@ArchIgnore` and its relatives.
    pub ignored: bool,
    /// Why it is no rule to enforce, though it reads as one.
    pub refused: Option<&'static str>,
    /// What the test imports, for one that does so itself.
    pub extent: Option<Extent>,
}

/// A test that checks no rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    /// The file, as shown.
    pub file: String,
    /// The 1-based line of the method.
    pub line: usize,
    /// The method.
    pub member: String,
}

/// Everything found in the tests.
#[derive(Default)]
pub struct Findings {
    /// The rules, in the order of the files and their lines.
    pub rules: Vec<Found>,
    /// The tests that check none.
    pub queries: Vec<Query>,
    /// What each class's rules are checked over.
    pub extents: BTreeMap<String, Extent>,
    /// The classes that take a class's rules in: `RulesTest.CODING`.
    pub included_by: BTreeMap<String, BTreeSet<String>>,
}

fn has(annotations: &[Annotation], names: &[&str]) -> bool {
    annotations.iter().any(|a| names.contains(&a.name.as_str()))
}

fn imports_archunit(file: &SourceFile) -> bool {
    file.imports
        .iter()
        .any(|i| i.name.starts_with("com.tngtech.archunit"))
}

/// The class of `ArchTests.in(X.class)`.
fn taken_in(value: &Val) -> Option<String> {
    match value {
        Val::Call(None, name, arguments) if name == "in" => match arguments.first() {
            Some(Val::Class(other)) => Some(other.clone()),
            _ => None,
        },
        _ => None,
    }
}

/// Whether a method returns a list of rules that all have a name of their own: each is read by it.
fn only_names(method: &Method) -> bool {
    let Some(Stmt::Return(Expr::Call(Some(_), of, rules), _)) = method.body.last() else {
        return false;
    };
    of == "of"
        && rules
            .iter()
            .all(|r| matches!(r, Expr::Name(_) | Expr::Call(None, _, _)))
}

/// Finds the rules of the program's tests.
pub fn find(program: &Program) -> Findings {
    let mut finder = Finder {
        program,
        out: Findings::default(),
        done: BTreeSet::new(),
        waiting: Vec::new(),
        order: BTreeMap::new(),
    };
    let mut libraries = Vec::new();
    for file in &program.tests {
        for at in 0..file.types.len() {
            let scope = Scope::new(Rc::clone(file), at);
            if finder.is_test(&scope) {
                finder.class(&scope);
            } else if imports_archunit(file) {
                libraries.push(scope);
            }
        }
    }
    finder.included();
    // What the tests did not take in and no rule is built of is a rule of a library.
    for scope in &libraries {
        finder.library(scope);
    }
    let mut out = finder.out;
    let order = finder.order;
    let at = |file: &str| order.get(file).copied().unwrap_or(usize::MAX);
    out.rules
        .sort_by(|a, b| (at(&a.file), &a.file, a.line).cmp(&(at(&b.file), &b.file, b.line)));
    out
}

struct Finder<'p> {
    program: &'p Program,
    out: Findings,
    /// The classes whose members were read.
    done: BTreeSet<String>,
    /// Classes another takes in: the class, who names it, over what.
    waiting: Vec<(String, String, Extent)>,
    order: BTreeMap<String, usize>,
}

/// Where a check stands while its test is followed.
#[derive(Clone)]
struct Site<'s> {
    file: &'s str,
    class: &'s str,
    method: &'s Method,
    ignored: bool,
    /// The test is an `@ArchTest` one, checked over what its class imports.
    runner: bool,
    /// Under an assertion that it fails.
    fails: bool,
    depth: usize,
}

impl Finder<'_> {
    fn is_test(&self, scope: &Scope) -> bool {
        let decl = scope.decl();
        extent::analyzed(self.program, scope).is_some()
            || decl
                .fields
                .iter()
                .any(|f| has(&f.annotations, &["ArchTest"]))
            || decl.methods.iter().any(|m| {
                has(&m.annotations, &["ArchTest"])
                    || (has(&m.annotations, TESTS) && imports_archunit(scope.file()))
            })
    }

    /// Reads the members of a test class.
    fn class(&mut self, scope: &Scope) {
        let decl = scope.decl().clone();
        if !self.done.insert(decl.name.clone()) {
            return;
        }
        let shown = scope.file().shown.clone();
        let next = self.order.len();
        self.order.entry(shown.clone()).or_insert(next);
        let own = extent::analyzed(self.program, scope);
        if let Some(own) = &own {
            self.out
                .extents
                .entry(decl.name.clone())
                .or_default()
                .join(own);
        }
        let off = has(&decl.annotations, IGNORED);
        for field in decl
            .fields
            .iter()
            .filter(|f| has(&f.annotations, &["ArchTest"]))
        {
            let value = self.program.field_value(scope, field);
            if taken_in(&value).is_some() {
                continue;
            }
            self.out.rules.push(Found {
                file: shown.clone(),
                line: field.line,
                class: decl.name.clone(),
                member: field.name.clone(),
                text: field.text.clone(),
                run: "@ArchTest".to_owned(),
                value,
                ignored: off || has(&field.annotations, IGNORED),
                refused: None,
                extent: None,
            });
        }
        for method in &decl.methods {
            let runner = has(&method.annotations, &["ArchTest"]);
            if !runner && !has(&method.annotations, TESTS) {
                continue;
            }
            let site = Site {
                file: &shown,
                class: &decl.name,
                method,
                ignored: off || has(&method.annotations, IGNORED),
                runner,
                fails: false,
                depth: 0,
            };
            let before = self.out.rules.len();
            let mut inner = Program::bound(scope, method, Vec::new());
            self.statements(&mut inner, &method.body, &site);
            if self.out.rules.len() == before {
                self.out.queries.push(Query {
                    file: shown.clone(),
                    line: method.line,
                    member: method.name.clone(),
                });
            }
        }
        if let Some(own) = own {
            self.takes_in(scope, &own);
        }
    }

    /// Notes the classes whose rules a class takes in: those `ArchTests.in` names, and its
    /// superclass, whose members the runner takes as the class's own.
    fn takes_in(&mut self, scope: &Scope, over: &Extent) {
        let decl = scope.decl();
        for field in decl
            .fields
            .iter()
            .filter(|f| has(&f.annotations, &["ArchTest"]))
        {
            if let Some(other) = taken_in(&self.program.field_value(scope, field)) {
                let by = format!("{}.{}", super::eval::simple(&decl.name), field.name);
                self.waiting.push((other, by, over.clone()));
            }
        }
        if let Some(parent) = self.program.parent(scope) {
            self.waiting
                .push((parent.decl().name.clone(), decl.name.clone(), over.clone()));
        }
    }

    /// Reads the classes others take in, and those they take in themselves.
    fn included(&mut self) {
        let mut seen = BTreeSet::new();
        while let Some((class, by, over)) = self.waiting.pop() {
            if !seen.insert((class.clone(), by.clone(), over.clone())) {
                continue;
            }
            let Some(scope) = self.program.scope_of(&class) else {
                self.missing(&class, &by);
                continue;
            };
            self.out
                .included_by
                .entry(class.clone())
                .or_default()
                .insert(by);
            self.out.extents.entry(class).or_default().join(&over);
            self.class(&scope);
            self.takes_in(&scope, &over);
        }
    }

    /// `ArchTests.in(X.class)` of a class whose source is not here.
    fn missing(&mut self, class: &str, by: &str) {
        let including = by.rsplit_once('.');
        let found = self.program.tests.iter().find_map(|file| {
            let (simple, member) = including?;
            let decl = file
                .types
                .iter()
                .find(|t| super::eval::simple(&t.name) == simple)?;
            let field = decl.fields.iter().find(|f| f.name == member)?;
            Some((file.shown.clone(), decl.name.clone(), field.clone()))
        });
        // A superclass nobody has the source of adds nothing that can be shown.
        let Some((file, owner, field)) = found else {
            return;
        };
        self.out.rules.push(Found {
            file,
            line: field.line,
            class: owner,
            member: field.name,
            text: field.text,
            run: "@ArchTest".to_owned(),
            value: Val::Unknown(format!(
                "the source of `{class}` is not here; name its folder with --sources"
            )),
            ignored: has(&field.annotations, IGNORED),
            refused: None,
            extent: None,
        });
    }

    /// The rules of a class without a test that nothing used.
    fn library(&mut self, scope: &Scope) {
        let decl = scope.decl().clone();
        if self.done.contains(&decl.name) {
            return;
        }
        let shown = scope.file().shown.clone();
        let next = self.order.len();
        self.order.entry(shown.clone()).or_insert(next);
        let found = |line: usize, member: &str, text: String, value: Val| Found {
            file: shown.clone(),
            line,
            class: decl.name.clone(),
            member: member.to_owned(),
            text,
            run: "no test here runs it".to_owned(),
            value,
            ignored: false,
            refused: None,
            extent: None,
        };
        let is_rule = |ty: &str| ty.ends_with("ArchRule") || ty.ends_with("ArchRule>");
        let mut rules = Vec::new();
        for field in decl.fields.iter().filter(|f| is_rule(&f.ty)) {
            if !self.program.was_used(&decl.name, &field.name) {
                let value = self.program.field_value(scope, field);
                rules.push((
                    field.name.clone(),
                    found(field.line, &field.name, field.text.clone(), value),
                ));
            }
        }
        for method in decl.methods.iter().filter(|m| is_rule(&m.ty)) {
            if only_names(method) {
                continue;
            }
            if !self.program.was_used(&decl.name, &method.name) {
                let value = if method.parameters.is_empty() {
                    self.program.method_value(scope, method)
                } else {
                    Val::Unknown("the tests that call it give it its values".to_owned())
                };
                let text = method
                    .body
                    .iter()
                    .rev()
                    .find_map(|s| match s {
                        Stmt::Return(_, text) => Some(text.clone()),
                        _ => None,
                    })
                    .unwrap_or_else(|| format!("{}()", method.name));
                rules.push((
                    method.name.clone(),
                    found(method.line, &method.name, text, value),
                ));
            }
        }
        // One of these may be built of another, which reading it has shown by now: a value is
        // read once for itself, so a second reading is another's.
        let used = |name: &str| self.program.times_used(&decl.name, name) > 1;
        let kept: Vec<Found> = rules
            .into_iter()
            .filter(|(name, _)| !used(name))
            .map(|(_, f)| f)
            .collect();
        self.out.rules.extend(kept);
    }

    // -- the body of a test ---------------------------------------------------------------------

    fn statements(&mut self, scope: &mut Scope, body: &[Stmt], site: &Site<'_>) {
        for statement in body {
            match statement {
                Stmt::Set(name, value, text) => {
                    self.expression(scope, value, site.method.line, text, site);
                    let value = self.program.eval(scope, value);
                    scope.bind(name, value);
                    scope.note(name, text);
                }
                Stmt::Run(value, line, text) => self.expression(scope, value, *line, text, site),
                Stmt::Return(value, text) => {
                    self.expression(scope, value, site.method.line, text, site);
                }
                Stmt::Control => {}
            }
        }
    }

    /// The checks an expression makes, in the helpers it calls too.
    fn expression(
        &mut self,
        scope: &Scope,
        value: &Expr,
        line: usize,
        text: &str,
        site: &Site<'_>,
    ) {
        match value {
            Expr::Lambda(body, _) => self.statements(&mut scope.clone(), body, site),
            Expr::Call(on, name, arguments) => {
                if let (Some(rule), "check" | "evaluate", [classes]) =
                    (on.as_deref(), name.as_str(), arguments.as_slice())
                {
                    self.checked(scope, rule, (name, classes), line, text, site);
                    return;
                }
                let fails = site.fails || FAILS.contains(&name.as_str());
                let inner = Site {
                    fails,
                    ..site.clone()
                };
                for part in on.as_deref().into_iter().chain(arguments) {
                    self.expression(scope, part, line, text, &inner);
                }
                let own = match on.as_deref() {
                    None => true,
                    Some(Expr::Name(this)) => this == "this",
                    Some(_) => false,
                };
                if own
                    && site.depth < DEPTH
                    && let Some((found, method)) = self.program.method(scope, name, arguments.len())
                {
                    let values = arguments
                        .iter()
                        .map(|a| self.program.eval(scope, a))
                        .collect();
                    let mut bound = Program::bound(&found, &method, values);
                    for (parameter, argument) in method.parameters.iter().zip(arguments) {
                        if let Expr::Name(written) = argument {
                            bound.note(parameter, &self.text_of(scope, written));
                        }
                    }
                    let inner = Site {
                        depth: site.depth + 1,
                        ..inner
                    };
                    self.statements(&mut bound, &method.body, &inner);
                }
            }
            Expr::Member(on, _) => self.expression(scope, on, line, text, site),
            Expr::New(_, parts) | Expr::List(parts) => {
                for part in parts {
                    self.expression(scope, part, line, text, site);
                }
            }
            _ => {}
        }
    }

    /// What a variable or a field was set to, as written.
    fn text_of(&self, scope: &Scope, name: &str) -> String {
        scope
            .noted(name)
            .map(str::to_owned)
            .or_else(|| self.program.field(scope, name).map(|(_, f)| f.text))
            .unwrap_or_else(|| name.to_owned())
    }

    fn checked(
        &mut self,
        scope: &Scope,
        rule: &Expr,
        (how, classes): (&str, &Expr),
        line: usize,
        text: &str,
        site: &Site<'_>,
    ) {
        let call = text.rfind(&format!(".{how}(")).unwrap_or(text.len());
        let (before, run) = text.split_at(call);
        let written = match rule {
            Expr::Name(name) => self.text_of(scope, name),
            _ => before.to_owned(),
        };
        let run = run.trim_start_matches('.');
        self.out.rules.push(Found {
            file: site.file.to_owned(),
            line,
            class: site.class.to_owned(),
            member: site.method.name.clone(),
            text: written,
            run: if run.is_empty() {
                format!("{how}(…)")
            } else {
                run.to_owned()
            },
            value: self.program.eval(scope, rule),
            ignored: site.ignored,
            refused: if site.fails {
                Some("the test expects this rule to be broken, so it is not a rule to enforce")
            } else if how == "evaluate" {
                Some("the test decides in Java what the result should be")
            } else {
                None
            },
            extent: (!site.runner).then(|| extent::imported(self.program, scope, classes)),
        });
    }
}
