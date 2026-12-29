//! What a test imports, which is what its rules are checked over.
//!
//! - Plan: [0006, Step 8](../../../../../../docs/plans/pending/0006-java-archunit.md#step-8-import-archunit-for-java-archunitproperties-the-freeze-store-6e)
//! - Decision: [ADR-0041](../../../../../../docs/adr/0041-java-is-the-fourth-language.md)
//! - Requirement: [FR-CLI-04](../../../../../../docs/prd.md#fr-cli-04)
//!
//! `ArchUnit` imports classes per test; one `rulebearing.yaml` reads the build once. So
//! `languages.java.packages` is what all the tests import together, and a rule whose test imports
//! less says so itself: it selects from its own packages, and where it judges who uses a class,
//! users outside those packages do not count, because its test never saw them.

use std::collections::BTreeSet;

use super::eval::{Program, Scope, Val, package};
use super::source::{Expr, Stmt};
use super::words::{flat, join, one, selector, texts, types};
use crate::cmd::import::yaml::Node;

/// Whether test classes are read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tests {
    /// `DO_NOT_INCLUDE_TESTS`.
    Without,
    /// No option about them.
    #[default]
    With,
    /// `ONLY_INCLUDE_TESTS`.
    Only,
}

/// The files of test classes: the source folders behind the output folders `ArchUnit`'s
/// `DoNotIncludeTests` leaves out, `target/test-classes` and `build/classes/*/test`.
const TESTS: &str = "(^|/)src/test/";
/// The predicate on the path of a type's file.
const AT: &str = "resideInPathMatching";
/// Its denial.
const NOT_AT: &str = "doNotResideInPathMatching";

/// What a test imports.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Extent {
    /// Everything the build has, whatever `packages` and `classes` say.
    pub everything: bool,
    /// Package identifiers.
    pub packages: BTreeSet<String>,
    /// Single classes.
    pub classes: BTreeSet<String>,
    /// Test classes; `None` before anything was read.
    pub tests: Option<Tests>,
    /// What the import says that nothing here does.
    pub notes: BTreeSet<String>,
}

impl Extent {
    /// Takes in what another imports.
    pub fn join(&mut self, other: &Self) {
        self.everything |= other.everything;
        for package in &other.packages {
            self.reads(package.clone());
        }
        self.classes.extend(other.classes.iter().cloned());
        self.notes.extend(other.notes.iter().cloned());
        self.tests = match (self.tests, other.tests) {
            (Some(a), Some(b)) if a != b => Some(Tests::With),
            (a, b) => a.or(b),
        };
    }

    fn whole() -> Self {
        Self {
            everything: true,
            tests: Some(Tests::With),
            ..Self::default()
        }
    }

    /// Whether nothing was said of what is imported.
    pub fn is_unknown(&self) -> bool {
        !self.everything && self.packages.is_empty() && self.classes.is_empty()
    }

    /// The predicate on the types imported, or nothing when that is every one.
    pub fn predicate(&self) -> Option<Node> {
        if self.everything || self.is_unknown() {
            return None;
        }
        let packages: Vec<String> = self.packages.iter().cloned().collect();
        let classes: Vec<String> = self.classes.iter().cloned().collect();
        let in_packages = (!packages.is_empty()).then(|| one("resideInPackage", texts(&packages)));
        let named = (!classes.is_empty()).then(|| one("belongToAnyOf", types(&classes)));
        match (in_packages, named) {
            (Some(p), Some(c)) => Some(join("any", p, c)),
            (p, c) => p.or(c),
        }
    }

    /// The predicate on the types imported that a run over `all` still has to ask, or nothing when
    /// the run reads what the test does.
    pub fn within(&self, all: &Self) -> Option<Node> {
        let types = self
            .predicate()
            .filter(|p| !all.classes.is_empty() || all.predicate().as_ref() != Some(p));
        // The run reads test classes when any test does.
        let tests = match self.tests {
            Some(Tests::Without) if all.tests != self.tests => Some(one(NOT_AT, Node::str(TESTS))),
            Some(Tests::Only) if all.tests != self.tests => Some(one(AT, Node::str(TESTS))),
            _ => None,
        };
        match (types, tests) {
            (Some(types), Some(tests)) => Some(join("all", types, tests)),
            (types, tests) => types.or(tests),
        }
    }

    fn package(&mut self, written: &str) {
        let name = written.trim_end_matches('.');
        if name.is_empty() {
            self.everything = true;
        } else {
            self.reads(format!("{name}.."));
        }
    }

    /// Adds a package identifier that ends in `..`, unless one there has it, and in place of those
    /// it has.
    fn reads(&mut self, identifier: String) {
        let has = |outer: &str, inner: &str| {
            let plain = !outer.contains(['*', '[', '(']) && !outer.starts_with("..");
            let folder = outer.trim_end_matches('.');
            plain
                && inner
                    .strip_prefix(folder)
                    .is_some_and(|rest| rest.starts_with('.'))
        };
        if !self.packages.iter().any(|outer| has(outer, &identifier)) {
            self.packages.retain(|inner| !has(&identifier, inner));
            self.packages.insert(identifier);
        }
    }

    /// Reads an `ImportOption`.
    fn option(&mut self, option: &Val) {
        let name = match option {
            Val::Class(name) => super::eval::simple(name),
            Val::Constant(name) => name,
            // `new ImportOption.DoNotIncludeTests()`.
            Val::Code(text) => text
                .strip_prefix("new ")
                .and_then(|t| t.split('(').next())
                .map_or(text.as_str(), |t| t.rsplit('.').next().unwrap_or(t)),
            _ => "an option the test computes",
        };
        match name {
            "DoNotIncludeTests" | "DO_NOT_INCLUDE_TESTS" => self.tests = Some(Tests::Without),
            "OnlyIncludeTests" | "ONLY_INCLUDE_TESTS" => self.tests = Some(Tests::Only),
            // Neither is read unless `languages.java` asks for it.
            "DoNotIncludeJars"
            | "DO_NOT_INCLUDE_JARS"
            | "DoNotIncludeArchives"
            | "DO_NOT_INCLUDE_ARCHIVES" => {}
            other => {
                self.notes
                    .insert(format!("import option {other} has no equivalent"));
            }
        }
    }
}

/// `@AnalyzeClasses` of a class, on itself or on an annotation of its own.
pub fn analyzed(program: &Program, scope: &Scope) -> Option<Extent> {
    let direct = |s: &Scope| {
        s.decl()
            .annotations
            .iter()
            .find(|a| a.name == "AnalyzeClasses")
            .cloned()
    };
    let (at, annotation) = match direct(scope) {
        Some(found) => (scope.clone(), found),
        None => scope.decl().annotations.iter().find_map(|a| {
            let own = program.scope_of(&program.class(scope, &a.name).ok()?)?;
            let found = direct(&own)?;
            Some((own, found))
        })?,
    };
    let given = |key: &str| {
        let value = annotation.argument(key).map(|e| program.eval(&at, e));
        flat(&value.into_iter().collect::<Vec<_>>())
    };
    let mut out = Extent {
        tests: Some(Tests::With),
        ..Extent::default()
    };
    for name in given("packages") {
        match name {
            Val::Str(name) => out.package(&name),
            _ => out.everything = true,
        }
    }
    for class in given("packagesOf") {
        match class {
            Val::Class(class) => out.package(package(&class)),
            _ => out.everything = true,
        }
    }
    if !given("locations").is_empty() {
        out.everything = true;
        out.notes.insert(
            "`locations` names a class of its own; every class the build has is read".to_owned(),
        );
    }
    if given("wholeClasspath") == [Val::Bool(true)] {
        out.everything = true;
    }
    for option in given("importOptions") {
        out.option(&option);
    }
    if out.is_unknown() {
        // Without a word on what to import, the runner imports the test's own package.
        out.package(package(&scope.decl().name));
    }
    Some(out)
}

/// What `new ClassFileImporter()…` imports, if the value is that.
fn importer(value: &Val) -> Option<Extent> {
    let links = value.links();
    let (("ClassFileImporter", options), rest) = links.split_first()? else {
        return None;
    };
    let mut out = Extent {
        tests: Some(Tests::With),
        ..Extent::default()
    };
    for option in flat(options) {
        out.option(&option);
    }
    let mut imports = false;
    for (name, arguments) in rest {
        let arguments = flat(arguments);
        match *name {
            "withImportOption" | "withImportOptions" => {
                for option in &arguments {
                    out.option(option);
                }
                continue;
            }
            "importPackages" => {
                for name in &arguments {
                    match name {
                        Val::Str(name) => out.package(name),
                        _ => out.everything = true,
                    }
                }
            }
            "importPackagesOf" => {
                for class in &arguments {
                    match class {
                        Val::Class(class) => out.package(package(class)),
                        _ => out.everything = true,
                    }
                }
            }
            "importClass" | "importClasses" => {
                for class in &arguments {
                    match class {
                        Val::Class(class) => {
                            out.classes.insert(class.clone());
                        }
                        _ => out.everything = true,
                    }
                }
            }
            // The build's output is what is read here in any case.
            _ => out.everything = true,
        }
        imports = true;
    }
    imports.then_some(out)
}

/// What a rule is checked over, given the argument of its `check`: the importer itself, or a
/// variable or field the test sets to one.
pub fn imported(program: &Program, scope: &Scope, classes: &Expr) -> Extent {
    if let Some(found) = importer(&program.eval(scope, classes)) {
        return found;
    }
    let name = match classes {
        Expr::Name(name) | Expr::Member(_, name) => Some(name.as_str()),
        _ => None,
    };
    // Set by a method that runs before the tests.
    let mut set = Vec::new();
    let mut at = Some(scope.clone());
    while let Some(found) = at {
        for method in &found.decl().methods {
            for statement in &method.body {
                if let Stmt::Set(target, value, _) = statement
                    && let Some(extent) = importer(&program.eval(&found, value))
                {
                    set.push((target.clone(), extent));
                }
            }
        }
        for field in &found.decl().fields {
            if let Some(extent) = importer(&program.field_value(&found, field)) {
                set.push((field.name.clone(), extent));
            }
        }
        at = program.parent(&found);
    }
    let named = set.iter().find(|(target, _)| Some(target.as_str()) == name);
    // The one import a test makes is what it means by any other name.
    let only = match set.as_slice() {
        [(_, only)] => Some(only.clone()),
        _ => None,
    };
    named.map(|(_, e)| e.clone()).or(only).unwrap_or_else(|| {
        let mut out = Extent::whole();
        out.notes.insert(
            "what a test imports is decided in Java; every class the build has is read".to_owned(),
        );
        out
    })
}

/// The conditions that judge by who uses a class or a member.
const USERS: &[&str] = &["onlyBeAccessedBy", "onlyBeCalledBy", "onlyHaveDependents"];

/// An element rule over what its test imports, when that is less than what is read.
pub fn narrow(body: Vec<(String, Node)>, imported: &Node) -> Vec<(String, Node)> {
    body.into_iter()
        .map(|(key, value)| match key.as_str() {
            "select" => (key, within(value, imported)),
            "should" => (key, unseen(value, imported)),
            _ => (key, value),
        })
        .collect()
}

fn is_types(pairs: &[(String, Node)]) -> bool {
    pairs
        .iter()
        .any(|(k, v)| k == "kind" && *v == Node::str("type"))
}

fn whose(pairs: &[(String, Node)], of_types: Node) -> Node {
    if is_types(pairs) {
        of_types
    } else {
        one("areDeclaredIn", selector("type", Some(of_types)))
    }
}

fn within(select: Node, imported: &Node) -> Node {
    let Node::Map(mut pairs) = select else {
        return select;
    };
    let own = whose(&pairs, imported.clone());
    match pairs.iter_mut().find(|(k, _)| k == "where") {
        Some((_, before)) => *before = join("all", own, before.clone()),
        None => pairs.push(("where".to_owned(), own)),
    }
    Node::Map(pairs)
}

/// What is true where `predicate` is not.
fn denied(predicate: &Node) -> Node {
    match predicate {
        Node::Map(pairs) if matches!(pairs.as_slice(), [(key, _)] if key == NOT_AT) => {
            Node::Map(vec![(AT.to_owned(), pairs[0].1.clone())])
        }
        _ => one("not", predicate.clone()),
    }
}

/// Lets every user outside the imported classes be.
fn unseen(expression: Node, imported: &Node) -> Node {
    match expression {
        Node::Map(pairs) => Node::Map(
            pairs
                .into_iter()
                .map(|(key, value)| {
                    let value = match value {
                        Node::Map(mut users) if USERS.contains(&key.as_str()) => {
                            let others = whose(&users, denied(imported));
                            if let Some((_, before)) = users.iter_mut().find(|(k, _)| k == "where")
                            {
                                *before = join("any", others, before.clone());
                            }
                            Node::Map(users)
                        }
                        other => unseen(other, imported),
                    };
                    (key, value)
                })
                .collect(),
        ),
        Node::List(mut items) => {
            for item in &mut items {
                item.node = unseen(item.node.clone(), imported);
            }
            Node::List(items)
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(identifiers: &[&str]) -> Vec<String> {
        let mut out = Extent::default();
        for identifier in identifiers {
            out.package(identifier);
        }
        out.packages.into_iter().collect()
    }

    #[test]
    fn a_package_within_another_is_not_named_twice() {
        assert_eq!(reading(&["com.shop", "com.shop.web"]), ["com.shop.."]);
        assert_eq!(reading(&["com.shop.web", "com.shop.."]), ["com.shop.."]);
        assert_eq!(
            reading(&["com.shop", "com.shopping"]),
            ["com.shop..", "com.shopping.."]
        );
        // What a wildcard matches is not worked out.
        assert_eq!(reading(&["com.*", "com.shop"]), ["com.*..", "com.shop.."]);
    }

    #[test]
    fn joined_imports_read_what_either_reads() {
        let one = |tests| Extent {
            tests: Some(tests),
            ..Extent::default()
        };
        let mut both = Extent::default();
        both.join(&one(Tests::Without));
        assert_eq!(both.tests, Some(Tests::Without));
        both.join(&one(Tests::Without));
        assert_eq!(both.tests, Some(Tests::Without));
        both.join(&one(Tests::Only));
        assert_eq!(both.tests, Some(Tests::With));
        assert!(both.is_unknown());
        assert_eq!(both.predicate(), None);
        both.join(&Extent::whole());
        assert!(!both.is_unknown());
        assert_eq!(both.predicate(), None, "everything needs no predicate");
    }

    #[test]
    fn a_test_says_which_test_classes_it_reads_only_when_the_run_reads_others() {
        let shop = |tests| {
            let mut out = Extent {
                tests: Some(tests),
                ..Extent::default()
            };
            out.package("com.shop");
            out
        };
        let mut all = shop(Tests::Without);
        assert_eq!(shop(Tests::Without).within(&all), None);
        all.join(&shop(Tests::Only));
        assert_eq!(shop(Tests::With).within(&all), None);
        assert_eq!(
            shop(Tests::Without).within(&all),
            Some(one("doNotResideInPathMatching", Node::str(TESTS)))
        );
        let only = one("resideInPathMatching", Node::str(TESTS));
        assert_eq!(shop(Tests::Only).within(&all), Some(only.clone()));
        // With another package in the run, the rule says its own as well.
        all.join(&{
            let mut other = shop(Tests::With);
            other.package("org.other");
            other
        });
        assert_eq!(
            shop(Tests::Only).within(&all),
            Some(join(
                "all",
                one("resideInPackage", Node::str("com.shop..")),
                only
            ))
        );
    }

    #[test]
    fn a_single_class_and_a_package_are_one_selection() {
        let mut out = Extent::default();
        out.package("com.shop");
        out.classes.insert("org.other.Job".to_owned());
        assert_eq!(
            out.predicate().map(|p| p.to_json()),
            Some(serde_json::json!({"any": [
                {"resideInPackage": "com.shop.."},
                {"belongToAnyOf": {"kind": "type", "where": {"haveFullName": "org.other.Job"}}},
            ]}))
        );
    }

    #[test]
    fn an_import_option_is_read_or_noted() {
        for (option, tests) in [
            (
                Val::Constant("DO_NOT_INCLUDE_TESTS".into()),
                Some(Tests::Without),
            ),
            (
                Val::Code("new ImportOption.OnlyIncludeTests()".into()),
                Some(Tests::Only),
            ),
            (Val::Class("x.ImportOption$DoNotIncludeJars".into()), None),
        ] {
            let mut out = Extent::default();
            out.option(&option);
            assert_eq!((out.tests, out.notes.len()), (tests, 0), "{option:?}");
        }
        let mut out = Extent::default();
        out.option(&Val::Code("location -> true".into()));
        assert_eq!(
            out.notes.into_iter().collect::<Vec<_>>(),
            ["import option location -> true has no equivalent"]
        );
    }
}
