//! A rule of an architecture test as this repository's rule families: the fluent `classes()` and
//! its relatives, the layered and the onion architecture, slices, modules, `PlantUML` diagrams and
//! `ArchUnit`'s own coding, dependency and proxy rules.
//!
//! - Plan: [0006, Step 8](../../../../../../docs/plans/pending/0006-java-archunit.md#step-8-import-archunit-for-java-archunitproperties-the-freeze-store-6e)
//! - Decisions: [ADR-0043](../../../../../../docs/adr/0043-archunit-vocabulary-in-the-graph-and-the-rules.md),
//!   [ADR-0087](../../../../../../docs/adr/0087-layers-by-name-and-a-graph-narrowed-by-type.md)
//! - Requirement: [FR-CLI-04](../../../../../../docs/prd.md#fr-cli-04)
//!
//! | `ArchUnit` | Written as |
//! | --- | --- |
//! | `classes()`, `noMethods()`, `theClass(X)` … | `rules.elements` |
//! | `layeredArchitecture()` | `rules.layers`, by name |
//! | `onionArchitecture()` | `rules.onion` |
//! | `slices()`, `modules()` | `rules.slices` |
//! | `should(adhereToPlantUmlDiagram(…))` | `rules.diagrams` |
//! | `GeneralCodingRules`, `DependencyRules` | the rule of `rulebearing:java-coding-rules` that says the same |
//! | `CompositeArchRule` | one rule for each of its parts |

use std::path::Path;

use rb_config::extends::NATIVE_PRESETS;
use rb_config::js::Limits;
use rb_config::read::{Syntax, parse_text};
use rb_model::package_identifier;
use serde_json::Value;

use super::eval::Val;
use super::words::{
    About, Read, Reading, Refusal, Side, Subject, condition, deny, join, names, not, objects, one,
    packages, predicate, refused, relation, selector, strings, term, texts, unreadable, whole,
};
use crate::cmd::import::pattern::escape;
use crate::cmd::import::yaml::Node;

/// One link of a chain.
type Link<'v> = (&'v str, &'v [Val]);
/// The pairs of a mapping, in order.
type Pairs = Vec<(String, Node)>;

/// What a rule says besides what it checks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    /// `.as("…")`.
    pub name: Option<String>,
    /// `.because("…")`, each in the order it was given.
    pub because: Vec<String>,
    /// `.allowEmptyShould(…)`.
    pub allow_empty: Option<bool>,
    /// `priority(Priority.HIGH)`.
    pub priority: Option<String>,
    /// `freeze(rule)`.
    pub frozen: bool,
    /// Whether they are kept in a store of the project's own.
    pub own_store: bool,
}

/// What a rule became.
#[derive(Debug, Clone, PartialEq)]
pub struct Made {
    /// The key under `rules`.
    pub family: &'static str,
    /// Its keys, besides the name and the comment.
    pub body: Pairs,
}

/// One rule, and what it became or why nothing.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    /// What it says besides.
    pub settings: Settings,
    /// What it became.
    pub made: Read<Made>,
}

/// Where the file an expression names is, as the configuration names it.
pub type Locate<'a> = &'a dyn Fn(&Val) -> Read<String>;

/// The rules a value is: one, or those of a composite.
pub fn rules(value: &Val, locate: Locate<'_>) -> Vec<Rule> {
    let (settings, inner) = settings(value);
    let mut out = Vec::new();
    for part in parts(inner) {
        if std::ptr::eq(part, inner) {
            let mut settings = settings.clone();
            let made = made(inner, &mut settings, locate);
            out.push(Rule { settings, made });
            continue;
        }
        for mut rule in rules(part, locate) {
            rule.settings.frozen |= settings.frozen;
            rule.settings.own_store |= settings.own_store;
            rule.settings
                .because
                .extend(settings.because.iter().cloned());
            rule.settings.allow_empty = settings.allow_empty.or(rule.settings.allow_empty);
            out.push(rule);
        }
    }
    out
}

/// Whether a store of frozen violations is `ArchUnit`'s own, which writes text files.
fn text_files(store: &Val) -> bool {
    matches!(store, Val::Code(java) if java.contains("TextFileBasedViolationStore"))
}

/// The calls at the end of a rule that say what it is called and why, and what they are made on.
fn settings(value: &Val) -> (Settings, &Val) {
    let mut out = Settings::default();
    let mut at = value;
    loop {
        at = match at {
            Val::Call(None, name, arguments) if name == "freeze" && arguments.len() == 1 => {
                out.frozen = true;
                &arguments[0]
            }
            Val::Call(Some(on), name, arguments) => {
                match (name.as_str(), arguments.as_slice()) {
                    ("because", [Val::Str(why)]) => out.because.insert(0, why.clone()),
                    // A value put together when the test runs is in the chain above the rule.
                    ("because" | "as", _) if !matches!(arguments.first(), Some(Val::Str(_))) => {}
                    ("as", [Val::Str(name), ..]) => {
                        out.name.get_or_insert_with(|| name.clone());
                    }
                    ("allowEmptyShould", [Val::Bool(allow)]) => {
                        out.allow_empty.get_or_insert(*allow);
                    }
                    ("persistIn", [store]) => out.own_store |= !text_files(store),
                    // How a stored line is matched is no part of what the rule checks.
                    ("associateViolationLinesVia", [_]) => {}
                    _ => return (out, at),
                }
                on
            }
            _ => return (out, at),
        };
    }
}

/// The parts of a `CompositeArchRule` or of a list of rules, or the rule itself.
fn parts(value: &Val) -> Vec<&Val> {
    match value {
        Val::List(items) => items.iter().collect(),
        Val::Call(None, name, arguments) if name == "of" => match arguments.as_slice() {
            [Val::List(items)] => items.iter().collect(),
            [one] => vec![one],
            _ => vec![value],
        },
        Val::Call(Some(on), name, arguments)
            if name == "and"
                && matches!(value.links().first(), Some((root, _)) if *root == "of") =>
        {
            let mut all = parts(on);
            all.extend(arguments);
            all
        }
        _ => vec![value],
    }
}

/// The rules of `GeneralCodingRules` and `DependencyRules` by constant, and the condition each is
/// built of.
const SHIPPED: &[(&str, &str, &str)] = &[
    (
        "NO_CLASSES_SHOULD_ACCESS_STANDARD_STREAMS",
        "ACCESS_STANDARD_STREAMS",
        "no-standard-streams",
    ),
    (
        "NO_CLASSES_SHOULD_THROW_GENERIC_EXCEPTIONS",
        "THROW_GENERIC_EXCEPTIONS",
        "no-generic-exceptions",
    ),
    (
        "NO_CLASSES_SHOULD_USE_JAVA_UTIL_LOGGING",
        "USE_JAVA_UTIL_LOGGING",
        "no-java-util-logging",
    ),
    (
        "NO_CLASSES_SHOULD_USE_JODATIME",
        "USE_JODATIME",
        "no-jodatime",
    ),
    (
        "NO_CLASSES_SHOULD_USE_FIELD_INJECTION",
        "BE_ANNOTATED_WITH_AN_INJECTION_ANNOTATION",
        "no-field-injection",
    ),
    ("DEPRECATED_API_SHOULD_NOT_BE_USED", "", "no-deprecated-api"),
    (
        "OLD_DATE_AND_TIME_CLASSES_SHOULD_NOT_BE_USED",
        "",
        "old-date-and-time-classes-should-not-be-used",
    ),
    (
        "ASSERTIONS_SHOULD_HAVE_DETAIL_MESSAGE",
        "",
        "assertions-should-have-detail-message",
    ),
    (
        "NO_CLASSES_SHOULD_DEPEND_UPPER_PACKAGES",
        "dependOnUpperPackages",
        "no-classes-should-depend-upper-packages",
    ),
];

/// The keys of a rule of `rulebearing:java-coding-rules`.
fn shipped(name: &str) -> Option<Value> {
    let (_, text) = NATIVE_PRESETS
        .iter()
        .find(|(n, _)| *n == "java-coding-rules")?;
    let preset = parse_text(
        text,
        Syntax::Yaml,
        Path::new("java-coding-rules.yaml"),
        Path::new("."),
        Limits::default(),
    )
    .ok()?;
    preset["rules"]["elements"]
        .as_array()?
        .iter()
        .find(|r| r["name"] == name)
        .cloned()
}

/// `ACCESS_STANDARD_STREAMS` and the other conditions `ArchUnit` ships, which its rules deny.
fn shipped_condition(value: &Val) -> Option<Node> {
    let (Val::Constant(name) | Val::Call(None, name, _)) = value else {
        return None;
    };
    let (_, _, rule) = SHIPPED.iter().find(|(_, c, _)| c == name)?;
    Some(deny(Node::from_json(&shipped(rule)?["should"])))
}

fn made(value: &Val, settings: &mut Settings, locate: Locate<'_>) -> Read<Made> {
    let links = value.links();
    let (mut rest, base) = (links.as_slice(), value.base());
    if !matches!(base, Val::Call(..) | Val::Constant(_)) {
        return Err(refused(base));
    }
    if let [("priority", [Val::Constant(priority)]), after @ ..] = rest {
        settings.priority = Some(priority.to_lowercase());
        rest = after;
    }
    let Some(((root, arguments), after)) = rest.split_first() else {
        return not("the chain does not begin with a rule");
    };
    match *root {
        "layeredArchitecture" => layered(after).map(|body| Made {
            family: "layers",
            body,
        }),
        "onionArchitecture" => onion(after).map(|body| Made {
            family: "onion",
            body,
        }),
        "slices" => slices(after).map(|body| Made {
            family: "slices",
            body,
        }),
        "modules" => modules(after).map(|body| Made {
            family: "slices",
            body,
        }),
        "all" | "no" if arguments.len() == 1 => Err(match refused(&arguments[0]) {
            custom @ Refusal::Custom(_) => custom,
            Refusal::Not(_) => Refusal::Custom("a transformer of its own".to_owned()),
        }),
        "no_classes_should_directly_call_other_methods_declared_in_the_same_class_that"
        | "no_classes_should_directly_call_other_methods_declared_in_the_same_class_that_are_annotated_with" =>
        {
            let name = root.trim_start_matches("no_classes_should_");
            let s = Subject {
                reading: Reading {
                    about: About::Classes,
                    side: Side::Should,
                },
                denied: true,
            };
            let should = deny(relation(s, name, arguments)?);
            Ok(element(selector("type", None), should))
        }
        constant if SHIPPED.iter().any(|(rule, _, _)| *rule == constant) => {
            coding(constant, settings)
        }
        _ => fluent(root, arguments, after, locate),
    }
}

/// A selector over Java alone, and what it should.
fn element(select: Node, should: Node) -> Made {
    Made {
        family: "elements",
        body: vec![
            ("select".to_owned(), java_only(select)),
            ("should".to_owned(), should),
        ],
    }
}

fn java_only(select: Node) -> Node {
    match select {
        Node::Map(mut pairs) => {
            pairs.insert(1, ("language".to_owned(), Node::str("java")));
            Node::Map(pairs)
        }
        other => other,
    }
}

/// A rule `ArchUnit` ships, as the preset states it.
fn coding(constant: &str, settings: &mut Settings) -> Read<Made> {
    let rule = SHIPPED.iter().find(|(r, _, _)| *r == constant);
    let Some(rule) = rule.and_then(|(_, _, name)| shipped(name)) else {
        return not(format!("no rule key says `{constant}`"));
    };
    if let Some(why) = rule["because"].as_str() {
        settings.because.insert(0, why.to_owned());
    }
    let mut body = Vec::new();
    for key in ["fix", "select", "should"] {
        if let Some(value) = rule.get(key) {
            body.push((key.to_owned(), Node::from_json(value)));
        }
    }
    Ok(Made {
        family: "elements",
        body,
    })
}

// -- the fluent interface -----------------------------------------------------------------------

/// `classes()` and its relatives: the kind they select, and which code units.
const SUBJECTS: &[(&str, &str, &str, Option<&str>)] = &[
    ("classes", "noClasses", "type", None),
    ("members", "noMembers", "member", None),
    ("fields", "noFields", "field", None),
    ("methods", "noMethods", "method", Some("areNoConstructors")),
    (
        "constructors",
        "noConstructors",
        "method",
        Some("areConstructors"),
    ),
    ("codeUnits", "noCodeUnits", "codeUnit", None),
];

/// What a chain has selected and required so far.
struct Fluent<'v> {
    where_: Option<Node>,
    should: Option<Node>,
    diagram: Option<&'v Val>,
    /// The word that joins the next predicate or condition.
    word: &'static str,
}

/// The names that take the predicate on the classes at the other end from the next link.
fn takes_next(name: &str, arguments: &[Val]) -> bool {
    arguments.is_empty() && (name.ends_with("ClassesThat") || name == "byClassesThat")
}

/// What the rule selects from, which of those, and whether it denies.
fn subject_of(root: &str, arguments: &[Val]) -> Read<(&'static str, Option<Node>, bool)> {
    if let ("theClass" | "noClass", [Val::Class(name) | Val::Str(name)]) = (root, arguments) {
        let own = one("are", Node::strs(std::slice::from_ref(name)));
        return Ok(("type", Some(own), root == "noClass"));
    }
    let subject = SUBJECTS
        .iter()
        .find(|(all, none, ..)| *all == root || *none == root);
    let Some((_, none, kind, own)) = subject else {
        return not(format!("`{root}` is no rule `ArchUnit` defines"));
    };
    Ok((kind, own.map(|o| one(o, Node::Bool(true))), *none == root))
}

fn fluent<'v>(
    root: &str,
    arguments: &'v [Val],
    links: &[Link<'v>],
    locate: Locate<'_>,
) -> Read<Made> {
    let (kind, own, denied) = subject_of(root, arguments)?;
    let about = if kind == "type" {
        About::Classes
    } else {
        About::Members
    };
    let mut chain = Fluent {
        where_: None,
        should: None,
        diagram: None,
        word: "all",
    };
    let subject = Subject {
        reading: Reading {
            about,
            side: Side::Should,
        },
        denied,
    };
    let mut links = links.iter();
    let mut asked = false;
    while let Some(&(name, arguments)) = links.next() {
        let next =
            if takes_next(name, arguments) || matches!(name, "onlyBeAccessed" | "onlyBeCalled") {
                links.next()
            } else {
                None
            };
        match (name, arguments) {
            ("that" | "and" | "or", _) if !asked => {
                chain.word = if name == "or" { "any" } else { "all" };
                if let [p] = arguments {
                    let read = predicate(Reading::select(about), false, p)?;
                    chain.where_ = Some(with(chain.word, chain.where_.take(), read));
                }
            }
            // The description of what is selected.
            ("as", _) if !asked => {}
            ("should" | "andShould" | "orShould", _) => {
                asked = true;
                chain.word = if name == "orShould" { "any" } else { "all" };
                match arguments {
                    [] => {}
                    [c] if diagram_of(c).is_some() => {
                        if chain.should.is_some() || denied {
                            return not("a diagram is the only condition of its rule here");
                        }
                        chain.diagram = Some(c);
                    }
                    [c] => {
                        let read = match shipped_condition(c) {
                            Some(shipped) => shipped,
                            None => condition(subject, c)?,
                        };
                        chain.should = Some(with(chain.word, chain.should.take(), read));
                    }
                    _ => return not(format!("`{name}` is read with one condition")),
                }
            }
            _ if asked => {
                let read = required(subject, name, arguments, next, &mut links)?;
                chain.should = Some(with(chain.word, chain.should.take(), read));
            }
            _ => {
                let read = match next {
                    Some((inner, given)) => {
                        let classes = Reading::select(About::Classes);
                        let whose = term(classes, false, inner, given)?;
                        one("areDeclaredIn", selector("type", Some(whose)))
                    }
                    None => term(Reading::select(about), false, name, arguments)?,
                };
                chain.where_ = Some(with(chain.word, chain.where_.take(), read));
            }
        }
    }
    let whose = match (own, chain.where_) {
        (Some(own), Some(read)) => Some(join("all", own, read)),
        (own, read) => own.or(read),
    };
    if whose.as_ref().is_some_and(selects_the_jdk) {
        return not("it judges the JDK's own classes, which no build here holds");
    }
    let select = selector(kind, whose);
    match (chain.diagram, chain.should) {
        (Some(c), None) => diagram(select, c, locate),
        (None, Some(should)) => Ok(element(select, if denied { deny(should) } else { should })),
        (Some(_), Some(_)) => not("a diagram is the only condition of its rule here"),
        (None, None) => not("the chain requires nothing"),
    }
}

/// Whether only classes in `java..` can satisfy the predicate. `rulebearing` reads what the build
/// compiled, so a rule about those selects nothing.
fn selects_the_jdk(whose: &Node) -> bool {
    let Node::Map(pairs) = whose else {
        return false;
    };
    let jdk = |package: &str| package == "java" || package.starts_with("java.");
    pairs
        .iter()
        .any(|(key, value)| match (key.as_str(), value) {
            ("resideInPackage", Node::Str(package)) => jdk(package),
            ("resideInPackage", Node::List(packages)) => packages
                .iter()
                .all(|p| matches!(&p.node, Node::Str(package) if jdk(package))),
            ("all", Node::List(parts)) => parts.iter().any(|p| selects_the_jdk(&p.node)),
            ("any", Node::List(parts)) => parts.iter().all(|p| selects_the_jdk(&p.node)),
            ("areDeclaredIn", Node::Map(types)) => types
                .iter()
                .any(|(key, value)| key == "where" && selects_the_jdk(value)),
            _ => false,
        })
}

fn with(word: &str, so_far: Option<Node>, read: Node) -> Node {
    match so_far {
        Some(so_far) => join(word, so_far, read),
        None => read,
    }
}

/// One condition of the fluent interface, `next` being the link that completes it.
fn required<'l, 'v: 'l>(
    subject: Subject,
    name: &str,
    arguments: &[Val],
    next: Option<&Link<'v>>,
    links: &mut impl Iterator<Item = &'l Link<'v>>,
) -> Read<Node> {
    let Some(&(inner, given)) = next else {
        return relation(subject, name, arguments);
    };
    if matches!(name, "onlyBeAccessed" | "onlyBeCalled") {
        let by = format!("{name}{}", inner.replacen('b', "B", 1));
        return if takes_next(inner, given) {
            match links.next() {
                Some((last, given)) => over(subject, &by, last, given),
                None => not(format!("`{name}` is not finished")),
            }
        } else {
            relation(subject, &by, given)
        };
    }
    over(subject, name, inner, given)
}

/// A condition over the classes a predicate of the fluent interface selects: the same as the
/// condition given that predicate.
fn over(subject: Subject, name: &str, inner: &str, given: &[Val]) -> Read<Node> {
    let whose = Val::Call(None, inner.to_owned(), given.to_vec());
    if name == "beDeclaredInClassesThat" {
        return Ok(one("beDeclaredIn", objects(&[whose])?));
    }
    relation(subject, name, &[whose])
}

// -- diagrams -----------------------------------------------------------------------------------

/// The `adhereToPlantUmlDiagram(file, configuration)` at the root of a condition.
fn diagram_of(value: &Val) -> Option<&[Val]> {
    match value.links().first() {
        Some(("adhereToPlantUmlDiagram", arguments)) => Some(arguments),
        _ => None,
    }
}

fn diagram(select: Node, value: &Val, locate: Locate<'_>) -> Read<Made> {
    let Some([file, Val::Call(None, considering, given)]) = diagram_of(value) else {
        return not("which dependencies the diagram judges is known only when the test runs");
    };
    let considering = match considering.as_str() {
        "consideringAllDependencies" => Node::str("all"),
        "consideringOnlyDependenciesInDiagram" => Node::str("diagram"),
        "consideringOnlyDependenciesInAnyPackage" => one("packages", Node::strs(&packages(given)?)),
        other => return not(format!("no rule key says `{other}`")),
    };
    let mut body = vec![
        ("select".to_owned(), java_only(select)),
        ("adhereTo".to_owned(), Node::str(locate(file)?)),
        ("considering".to_owned(), considering),
    ];
    let mut left_out = Vec::new();
    for (name, arguments) in value.links().iter().skip(1) {
        match (*name, *arguments) {
            ("ignoreDependencies", arguments) => left_out.push(ignored(arguments)?),
            ("ignoreDependenciesWithOrigin", [p]) => left_out.push(edge(Some(p), None)?),
            ("ignoreDependenciesWithTarget", [p]) => left_out.push(edge(None, Some(p))?),
            ("as", _) => {}
            (other, _) => return not(format!("no rule key says `{other}`")),
        }
    }
    if !left_out.is_empty() {
        body.push(("ignoreDependencies".to_owned(), Node::list(left_out)));
    }
    Ok(Made {
        family: "diagrams",
        body,
    })
}

// -- what a rule ignores ------------------------------------------------------------------------

/// `ignoreDependency(…)`: two classes, two predicates, or one on the dependency.
fn ignored(arguments: &[Val]) -> Read<Node> {
    match arguments {
        [from, to] => edge(Some(from), Some(to)),
        [Val::Call(Some(on), name, _)] if name == "as" => ignored(std::slice::from_ref(on)),
        [Val::Call(None, name, given)] => match (name.as_str(), given.as_slice()) {
            ("dependency", [from, to]) => edge(Some(from), Some(to)),
            ("dependencyOrigin", [from]) => edge(Some(from), None),
            ("dependencyTarget", [to]) => edge(None, Some(to)),
            _ => not(format!("no rule key ignores a dependency by `{name}`")),
        },
        [other] => Err(refused(other)),
        _ => not("an ignored dependency has two ends"),
    }
}

fn edge(from: Option<&Val>, to: Option<&Val>) -> Read<Node> {
    let mut pairs = Vec::new();
    for (key, end) in [("from", from), ("to", to)] {
        let read = end.map(any_of).transpose()?.flatten();
        pairs.extend(read.map(|patterns| (key, texts(&patterns))));
    }
    if pairs.is_empty() {
        return not("it ignores every dependency");
    }
    Ok(Node::map(pairs))
}

/// The patterns over full names one of which an end matches, or nothing for any class.
fn any_of(end: &Val) -> Read<Option<Vec<String>>> {
    let exactly = |name: &String| Ok(Some(vec![format!("^{}$", escape(name))]));
    // What follows the last dot or dollar of a full name.
    let simple = |before: &str, text: &str, after: &str| {
        Ok(Some(vec![format!(
            "(?:^|[.$]){before}{}{after}$",
            escape(text)
        )]))
    };
    let (on, name, arguments) = match end {
        Val::Class(name) | Val::Str(name) => return exactly(name),
        Val::Call(on, name, arguments) => (on.as_deref(), name.as_str(), arguments.as_slice()),
        other => return Err(refused(other)),
    };
    match (on, name, arguments) {
        (Some(on), "as" | "forSubtype" | "forSubType", _) => any_of(on),
        (Some(on), "or", [other]) => {
            // One side that holds for every class makes the whole hold for it.
            Ok(match (any_of(on)?, any_of(other)?) {
                (Some(mut all), Some(more)) => {
                    all.extend(more);
                    Some(all)
                }
                _ => None,
            })
        }
        (Some(Val::Constant(what)), "is", [Val::Call(None, of, given)])
            if what == "GET_PACKAGE_NAME" && of == "of" =>
        {
            in_packages(given)
        }
        (None, "is" | "are" | "has" | "have", [p]) => any_of(p),
        (None, "alwaysTrue", []) => Ok(None),
        (
            None,
            "equivalentTo" | "type" | "name" | "fullyQualifiedName" | "haveFullyQualifiedName",
            [Val::Class(name) | Val::Str(name)],
        ) => exactly(name),
        (None, "belongToAnyOf", given) => {
            let all: Vec<String> = names(given)?.iter().map(|n| escape(n)).collect();
            Ok(Some(vec![format!("^(?:{})(?:\\$.*)?$", all.join("|"))]))
        }
        (None, "simpleName", [Val::Str(text)]) => simple("", text, ""),
        (None, "simpleNameStartingWith", [Val::Str(text)]) => simple("", text, "[^.$]*"),
        (None, "simpleNameEndingWith", [Val::Str(text)]) => simple("[^.$]*", text, ""),
        (None, "simpleNameContaining", [Val::Str(text)]) => simple("[^.$]*", text, "[^.$]*"),
        (None, "resideInAPackage" | "resideInAnyPackage", given) => in_packages(given),
        (None, "nameMatching" | "haveNameMatching" | "fullNameMatching", [Val::Str(java)]) => {
            Ok(Some(vec![whole(java)?]))
        }
        _ => Err(unreadable(end).unwrap_or_else(|| {
            Refusal::Not(format!(
                "an ignored dependency is given by names here, not by `{name}`"
            ))
        })),
    }
}

fn in_packages(given: &[Val]) -> Read<Option<Vec<String>>> {
    packages(given)?
        .iter()
        .map(|p| types_in(p))
        .collect::<Read<Vec<_>>>()
        .map(Some)
}

/// The pattern over full names of the types in the packages an identifier matches, those
/// `ArchUnit` matches with it: to it `a..b` is also the package `ab`.
fn types_in(identifier: &str) -> Read<String> {
    if identifier.contains('(') {
        return not(format!("`{identifier}` captures, which means nothing here"));
    }
    match identifier {
        "" => return Ok("^[^.]+$".to_owned()),
        // Every package but those of one part, which have no dot.
        ".." => return Ok("^(?:(?:[^.]+\\.){2,})?[^.]+$".to_owned()),
        _ => {}
    }
    let (body, below) = match identifier.strip_suffix("..") {
        Some(body) => (body, true),
        None => (identifier, false),
    };
    let (body, mut out) = match body.strip_prefix("..") {
        Some(body) => (body, "(?:^|\\.)".to_owned()),
        None => (body, "^".to_owned()),
    };
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '.' if chars.next_if_eq(&'.').is_some() => {
                out.push_str("(?:\\.(?:[^.]+\\.)*)?");
            }
            '.' => out.push_str("\\."),
            '*' => out.push_str("[^.]+"),
            '[' => out.push_str("(?:"),
            ']' => out.push(')'),
            '$' => out.push_str("\\$"),
            other => out.push(other),
        }
    }
    out.push_str(if below { "\\." } else { "\\.[^.]+$" });
    Ok(out)
}

// -- architectures ------------------------------------------------------------------------------

/// The package identifiers of a layer: given as such, or by a predicate that gives them.
fn layer(arguments: &[Val]) -> Read<Node> {
    if let [p @ (Val::Call(..) | Val::Constant(_) | Val::Code(_))] = arguments {
        return match p {
            Val::Call(None, name, given)
                if matches!(name.as_str(), "resideInAPackage" | "resideInAnyPackage") =>
            {
                Ok(texts(&packages(given)?))
            }
            Val::Call(Some(on), name, _) if name == "as" => layer(std::slice::from_ref(on)),
            other => Err(match refused(other) {
                custom @ Refusal::Custom(_) => custom,
                Refusal::Not(_) => {
                    Refusal::Not("a layer is given by packages here, not by a predicate".to_owned())
                }
            }),
        };
    }
    match packages(arguments)? {
        none if none.is_empty() => not("a layer without a package"),
        some => Ok(texts(&some)),
    }
}

/// What the layered and the onion architecture say alike.
#[derive(Default)]
struct Architecture {
    optional: Option<bool>,
    ignored: Vec<Node>,
    complete: bool,
    ignoring: Option<Node>,
}

impl Architecture {
    /// Reads a link both architectures have.
    fn takes(&mut self, name: &str, arguments: &[Val]) -> Read<bool> {
        match (name, arguments) {
            ("withOptionalLayers", [Val::Bool(optional)]) => self.optional = Some(*optional),
            ("ignoreDependency", arguments) => self.ignored.push(ignored(arguments)?),
            ("ensureAllClassesAreContainedInArchitecture", []) => self.complete = true,
            ("ensureAllClassesAreContainedInArchitectureIgnoring", arguments) => {
                self.complete = true;
                self.ignoring = Some(layer(arguments)?);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn finish(self, body: &mut Pairs) {
        if !self.ignored.is_empty() {
            body.push(("ignoreDependency".to_owned(), Node::list(self.ignored)));
        }
        if self.complete {
            body.push(("complete".to_owned(), Node::Bool(true)));
        }
        body.extend(self.ignoring.map(|i| ("completeIgnoring".to_owned(), i)));
    }
}

fn layered(links: &[Link<'_>]) -> Read<Pairs> {
    let mut considering = Node::str("all");
    let mut shared = Architecture::default();
    let mut layers: Vec<(String, Pairs)> = Vec::new();
    // The layer the next link says something of, and whether that is what it may access.
    let mut at: Option<(String, bool)> = None;
    for (name, arguments) in links {
        if shared.takes(name, arguments)? {
            continue;
        }
        match (*name, *arguments) {
            ("consideringAllDependencies", []) => considering = Node::str("all"),
            ("consideringOnlyDependenciesInLayers", []) => considering = Node::str("layers"),
            ("consideringOnlyDependenciesInAnyPackage", given) => {
                considering = one("packages", Node::strs(&packages(given)?));
            }
            ("layer" | "optionalLayer", [Val::Str(layer)]) => {
                at = Some((layer.clone(), *name == "optionalLayer"));
            }
            ("definedBy", given) => {
                let Some((name, optional)) = at.take() else {
                    return not("a definition without a layer");
                };
                let mut pairs = vec![
                    ("name".to_owned(), Node::str(&name)),
                    ("package".to_owned(), layer(given)?),
                ];
                if optional {
                    pairs.push(("optional".to_owned(), Node::Bool(true)));
                }
                layers.push((name, pairs));
            }
            ("whereLayer", [Val::Str(layer)]) => at = Some((layer.clone(), false)),
            (limit, given) => {
                let say = match limit {
                    "mayNotBeAccessedByAnyLayer" | "mayNotAccessAnyLayer" => Node::Bool(true),
                    "mayOnlyBeAccessedByLayers" | "mayOnlyAccessLayers" => {
                        Node::strs(&strings(given)?)
                    }
                    _ => return not(format!("no rule key says `{limit}`")),
                };
                let limited = at
                    .take()
                    .and_then(|(n, _)| layers.iter_mut().find(|(l, _)| *l == n));
                let Some((_, pairs)) = limited else {
                    return not(format!("`{limit}` is said of a layer that is not defined"));
                };
                pairs.retain(|(k, _)| k != limit);
                pairs.push((limit.to_owned(), say));
            }
        }
    }
    if shared.optional == Some(true) {
        for (_, pairs) in &mut layers {
            if !pairs.iter().any(|(k, _)| k == "optional") {
                pairs.insert(2, ("optional".to_owned(), Node::Bool(true)));
            }
        }
    }
    let layers = layers
        .into_iter()
        .map(|(_, pairs)| Node::Map(pairs))
        .collect();
    let mut body = vec![
        ("layers".to_owned(), Node::list(layers)),
        ("considering".to_owned(), considering),
    ];
    shared.finish(&mut body);
    Ok(body)
}

fn onion(links: &[Link<'_>]) -> Read<Pairs> {
    let mut shared = Architecture::default();
    let mut body: Pairs = Vec::new();
    let mut adapters: Pairs = Vec::new();
    for (name, arguments) in links {
        if shared.takes(name, arguments)? {
            continue;
        }
        match (*name, *arguments) {
            (ring @ ("domainModels" | "domainServices" | "applicationServices"), given) => {
                body.retain(|(k, _)| k != ring);
                body.push((ring.to_owned(), one("package", layer(given)?)));
            }
            ("adapter", [Val::Str(adapter), given @ ..]) => {
                adapters.retain(|(k, _)| k != adapter);
                adapters.push((adapter.clone(), one("package", layer(given)?)));
            }
            (other, _) => return not(format!("no rule key says `{other}`")),
        }
    }
    if !adapters.is_empty() {
        body.push(("adapters".to_owned(), Node::Map(adapters)));
    }
    if shared.optional == Some(true) {
        body.push(("optional".to_owned(), Node::Bool(true)));
    }
    shared.finish(&mut body);
    Ok(body)
}

// -- slices and modules -------------------------------------------------------------------------

/// A pattern that makes slices, which is a package identifier that captures.
fn capturing(given: &[Val]) -> Read<Node> {
    let [identifier] = strings(given)?
        .try_into()
        .map_err(|_| Refusal::Not("slices are made by one pattern".to_owned()))?;
    if let Err(e) = package_identifier::to_regex(&identifier) {
        return not(e.to_string());
    }
    if !identifier.contains('(') {
        return not(format!(
            "`{identifier}` captures nothing, so it makes no slice"
        ));
    }
    Ok(Node::str(identifier))
}

/// The conditions, one as itself and several as a list.
fn all_of(mut should: Vec<Node>) -> Read<(String, Node)> {
    let value = match should.len() {
        0 => return not("the chain requires nothing"),
        1 => should.remove(0),
        _ => Node::list(should),
    };
    Ok(("should".to_owned(), value))
}

fn slices(links: &[Link<'_>]) -> Read<Pairs> {
    let mut body: Pairs = Vec::new();
    let mut should = Vec::new();
    let mut left_out = Vec::new();
    for (name, arguments) in links {
        match (*name, *arguments) {
            ("matching", given) => body.push(("matching".to_owned(), capturing(given)?)),
            ("namingSlices", [Val::Str(naming)]) => {
                body.push(("naming".to_owned(), Node::str(naming)));
            }
            ("should" | "as", _) => {}
            (known @ ("beFreeOfCycles" | "notDependOnEachOther"), []) => {
                should.push(Node::str(known));
            }
            ("ignoreDependency", given) => left_out.push(ignored(given)?),
            ("assignedFrom", [assignment]) => {
                return Err(match refused(assignment) {
                    custom @ Refusal::Custom(_) => custom,
                    Refusal::Not(_) => Refusal::Custom("a slice assignment of its own".to_owned()),
                });
            }
            ("that" | "and" | "or", _) => {
                return not(
                    "which slices take part is said by `where` over their names, not by a predicate",
                );
            }
            (other, _) => return not(format!("no rule key says `{other}`")),
        }
    }
    body.push(all_of(should)?);
    if !left_out.is_empty() {
        body.push(("ignoreDependency".to_owned(), Node::list(left_out)));
    }
    Ok(body)
}

/// `consideringOnlyDependenciesBetweenModules()` and its relatives.
fn module_scope(scope: &Val) -> Read<Option<Node>> {
    let Val::Call(None, name, given) = scope else {
        return Err(refused(scope));
    };
    match name.as_str() {
        "consideringAllDependencies" => Ok(Some(Node::str("all"))),
        "consideringOnlyDependenciesBetweenModules" => Ok(None),
        "consideringOnlyDependenciesInAnyPackage" => {
            Ok(Some(one("packages", Node::strs(&packages(given)?))))
        }
        other => not(format!("no rule key says `{other}`")),
    }
}

/// `allow().fromModule("a").toModules("b", "c")`.
fn allowed(value: &Val) -> Read<Node> {
    let links = value.links();
    let Some((("allow", []), rest)) = links.split_first() else {
        return Err(refused(value));
    };
    let mut out: Pairs = Vec::new();
    for pair in rest.chunks(2) {
        let [("fromModule", [Val::Str(from)]), ("toModules", to)] = pair else {
            return not("the allowed dependencies are not all written out");
        };
        let more = strings(to)?;
        match out.iter_mut().find(|(k, _)| k == from) {
            Some((_, Node::List(items))) => {
                items.extend(
                    more.iter()
                        .map(|m| crate::cmd::import::yaml::Item::plain(Node::str(m))),
                );
            }
            _ => out.push((from.clone(), Node::strs(&more))),
        }
    }
    Ok(Node::Map(out))
}

fn modules(links: &[Link<'_>]) -> Read<Pairs> {
    let mut body: Pairs = Vec::new();
    let mut annotation: Option<String> = None;
    let mut should = Vec::new();
    let mut left_out = Vec::new();
    let mut considering: Option<Node> = None;
    let mut links = links.iter();
    while let Some((name, arguments)) = links.next() {
        match (*name, *arguments) {
            ("definedByPackages", given) => body.push(("matching".to_owned(), capturing(given)?)),
            ("derivingNameFromPattern", [Val::Str(naming)]) => {
                body.push(("naming".to_owned(), Node::str(naming)));
            }
            ("definedByAnnotation", [Val::Class(by)]) => {
                annotation = Some(by.clone());
                body.push(("definedBy".to_owned(), one("annotation", Node::str(by))));
            }
            ("definedByRootClasses", [p]) => {
                let roots = selector(
                    "type",
                    Some(predicate(Reading::select(About::Classes), false, p)?),
                );
                body.push(("definedBy".to_owned(), one("rootClasses", roots)));
            }
            ("should" | "andShould", []) | ("as", _) => {}
            ("beFreeOfCycles", []) => should.push(Node::str("beFreeOfCycles")),
            ("respectTheirAllowedDependencies", [by, scope]) => {
                should.push(one("respectAllowedDependencies", allowed(by)?));
                considering = module_scope(scope)?;
            }
            ("respectTheirAllowedDependenciesDeclaredIn", [Val::Str(element), scope]) => {
                let from = one("fromAnnotation", Node::str(element));
                should.push(one("respectAllowedDependencies", from));
                considering = module_scope(scope)?;
            }
            ("onlyDependOnEachOtherThroughPackagesDeclaredIn", [Val::Str(element)]) => {
                let Some(by) = &annotation else {
                    return not(
                        "the packages are declared in an annotation the modules are not defined by",
                    );
                };
                let through = vec![
                    ("annotation", Node::str(by)),
                    ("packages", Node::str(element)),
                ];
                should.push(one("onlyDependThrough", Node::map(through)));
            }
            ("onlyDependOnEachOtherThroughClassesThat", given) => {
                let whose = match (given, given.is_empty().then(|| links.next()).flatten()) {
                    ([p], _) => objects(std::slice::from_ref(p))?,
                    ([], Some((inner, given))) => {
                        objects(&[Val::Call(None, (*inner).to_owned(), given.to_vec())])?
                    }
                    _ => return not("the classes the modules may use are not said"),
                };
                should.push(one("onlyDependThrough", whose));
            }
            ("ignoreDependency", given) => left_out.push(ignored(given)?),
            (other, given) => {
                return Err(given
                    .iter()
                    .find_map(unreadable)
                    .unwrap_or_else(|| Refusal::Not(format!("no rule key says `{other}`"))));
            }
        }
    }
    body.push(all_of(should)?);
    body.extend(considering.map(|c| ("considering".to_owned(), c)));
    if !left_out.is_empty() {
        body.push(("ignoreDependency".to_owned(), Node::list(left_out)));
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use proptest::prelude::*;
    use serde_json::json;

    use super::*;
    use crate::cmd::import::java::eval::{Program, Scope};
    use crate::cmd::import::java::source::parse;
    use crate::cmd::import::java::words::not as refuse;

    /// The rules of one Java expression: each its family and body, or why it is refused.
    fn read(java: &str) -> Vec<Result<(String, Value), String>> {
        let source = format!(
            "package com.shop;\nimport static com.tngtech.archunit.lang.syntax.ArchRuleDefinition.*;\nimport static com.tngtech.archunit.base.DescribedPredicate.*;\nclass Order {{}}\nclass Invoice {{}}\n@interface Module {{}}\nclass Rules {{ Object rule = {java}; }}"
        );
        let file = match parse(&source, "Rules.java") {
            Ok(file) => Rc::new(file),
            Err(e) => return vec![Err(e.to_string())],
        };
        let at = file.types.len() - 1;
        let program = Program::from_files(vec![Rc::clone(&file)]);
        let scope = Scope::new(file, at);
        let value = program.field_value(&scope, &scope.decl().fields[0]);
        let locate = |v: &Val| match v {
            Val::Str(name) => Ok(format!("diagrams/{name}")),
            _ => refuse("no diagram"),
        };
        rules(&value, &locate)
            .into_iter()
            .map(|rule| match rule.made {
                Ok(made) => Ok((made.family.to_owned(), Node::Map(made.body).to_json())),
                Err(Refusal::Custom(java)) => Err(format!("custom: {java}")),
                Err(Refusal::Not(why)) => Err(why),
            })
            .collect()
    }

    fn one_of(java: &str) -> Result<(String, Value), String> {
        let mut read = read(java);
        assert_eq!(read.len(), 1, "{java}: {read:?}");
        read.remove(0)
    }

    fn is(java: &str, family: &str, body: &Value) {
        assert_eq!(
            one_of(java),
            Ok((family.to_owned(), body.clone())),
            "{java}"
        );
    }

    fn is_refused(java: &str, why: &str) {
        let said = one_of(java).err().unwrap_or_default();
        assert!(said.contains(why), "{java}: {said:?} is not about {why:?}");
    }

    #[test]
    fn a_layered_architecture_keeps_every_limit() {
        is(
            r#"layeredArchitecture().consideringOnlyDependenciesInAnyPackage("com.shop..")
                .layer("Web").definedBy("..web..")
                .optionalLayer("Jobs").definedBy(resideInAPackage("..jobs..").as("jobs"))
                .layer("Data").definedBy("..data..", "..sql..")
                .whereLayer("Web").mayNotBeAccessedByAnyLayer()
                .whereLayer("Data").mayOnlyBeAccessedByLayers("Web", "Jobs")
                .whereLayer("Data").mayNotAccessAnyLayer()
                .ignoreDependency(Order.class, Invoice.class)
                .ensureAllClassesAreContainedInArchitectureIgnoring("..util..")"#,
            "layers",
            &json!({
                "layers": [
                    {"name": "Web", "package": "..web..", "mayNotBeAccessedByAnyLayer": true},
                    {"name": "Jobs", "package": "..jobs..", "optional": true},
                    {"name": "Data", "package": ["..data..", "..sql.."],
                     "mayOnlyBeAccessedByLayers": ["Web", "Jobs"], "mayNotAccessAnyLayer": true},
                ],
                "considering": {"packages": ["com.shop.."]},
                "ignoreDependency": [{"from": "^com\\.shop\\.Order$", "to": "^com\\.shop\\.Invoice$"}],
                "complete": true,
                "completeIgnoring": "..util..",
            }),
        );
        is(
            r#"layeredArchitecture().consideringOnlyDependenciesInLayers().withOptionalLayers(true)
                .layer("A").definedBy("..a..").ensureAllClassesAreContainedInArchitecture()"#,
            "layers",
            &json!({
                "layers": [{"name": "A", "package": "..a..", "optional": true}],
                "considering": "layers",
                "complete": true,
            }),
        );
        for (java, why) in [
            (
                r#"layeredArchitecture().consideringAllDependencies().definedBy("..a..")"#,
                "without a layer",
            ),
            (
                r#"layeredArchitecture().consideringAllDependencies().whereLayer("A").mayNotAccessAnyLayer()"#,
                "not defined",
            ),
            (
                r#"layeredArchitecture().consideringAllDependencies().layer("A").definedBy()"#,
                "without a package",
            ),
            (
                r#"layeredArchitecture().consideringAllDependencies().layer("A").definedBy(annotatedWith(Module.class))"#,
                "not by a predicate",
            ),
            (
                r#"layeredArchitecture().consideringAllDependencies().layer("A").definedBy(c -> true)"#,
                "custom",
            ),
            (
                r#"layeredArchitecture().consideringAllDependencies().layer("A").definedBy("..a..").whereLayer("A").mayRest()"#,
                "mayRest",
            ),
        ] {
            is_refused(java, why);
        }
    }

    #[test]
    fn an_onion_has_rings_and_adapters() {
        is(
            r#"onionArchitecture().domainModels("..model..").domainServices("..service..")
                .applicationServices("..app..").adapter("web", "..web..").adapter("cli", "..cli..")
                .withOptionalLayers(true)
                .ignoreDependency(alwaysTrue(), simpleNameEndingWith("Config"))"#,
            "onion",
            &json!({
                "domainModels": {"package": "..model.."},
                "domainServices": {"package": "..service.."},
                "applicationServices": {"package": "..app.."},
                "adapters": {"web": {"package": "..web.."}, "cli": {"package": "..cli.."}},
                "optional": true,
                "ignoreDependency": [{"to": "(?:^|[.$])[^.$]*Config$"}],
            }),
        );
        is_refused(r#"onionArchitecture().core("..a..")"#, "`core`");
        is_refused(
            "onionArchitecture().domainModels(\"..a..\").ignoreDependency(alwaysTrue(), alwaysTrue())",
            "every dependency",
        );
    }

    #[test]
    fn slices_are_made_by_a_pattern() {
        is(
            r#"slices().matching("com.shop.(*)..").namingSlices("$1").should().beFreeOfCycles()
                .ignoreDependency(resideInAPackage("..a.."), nameMatching(".*Test"))"#,
            "slices",
            &json!({
                "matching": "com.shop.(*)..",
                "naming": "$1",
                "should": "beFreeOfCycles",
                "ignoreDependency": [{"from": "(?:^|\\.)a\\.", "to": "^(?:.*Test)$"}],
            }),
        );
        for (java, why) in [
            (
                r#"slices().matching("com.shop..").should().beFreeOfCycles()"#,
                "captures nothing",
            ),
            (
                r#"slices().matching("(*)..").that(p).should().beFreeOfCycles()"#,
                "`where`",
            ),
            (
                "slices().assignedFrom(new Mine()).should().beFreeOfCycles()",
                "custom",
            ),
            (r#"slices().matching("(*)..").should().beTidy()"#, "beTidy"),
            (r#"slices().matching("(*)..")"#, "requires nothing"),
            (
                r#"slices().matching("(*)..", "(*)").should().beFreeOfCycles()"#,
                "one pattern",
            ),
            (
                r#"slices().matching("..(*).*..*...").should().beFreeOfCycles()"#,
                "more than two",
            ),
        ] {
            is_refused(java, why);
        }
    }

    #[test]
    fn modules_say_what_they_may_use() {
        is(
            r#"modules().definedByPackages("com.shop.(*)..").derivingNameFromPattern("$1")
                .should().respectTheirAllowedDependencies(
                    allow().fromModule("a").toModules("b").fromModule("a").toModules("c"),
                    consideringOnlyDependenciesInAnyPackage("com.shop.."))"#,
            "slices",
            &json!({
                "matching": "com.shop.(*)..",
                "naming": "$1",
                "should": {"respectAllowedDependencies": {"a": ["b", "c"]}},
                "considering": {"packages": ["com.shop.."]},
            }),
        );
        is(
            r#"modules().definedByAnnotation(Module.class)
                .should().respectTheirAllowedDependenciesDeclaredIn("allowed", consideringOnlyDependenciesBetweenModules())
                .andShould().onlyDependOnEachOtherThroughPackagesDeclaredIn("exposed")
                .andShould().beFreeOfCycles()"#,
            "slices",
            &json!({
                "definedBy": {"annotation": "com.shop.Module"},
                "should": [
                    {"respectAllowedDependencies": {"fromAnnotation": "allowed"}},
                    {"onlyDependThrough": {"annotation": "com.shop.Module", "packages": "exposed"}},
                    "beFreeOfCycles",
                ],
            }),
        );
        for (java, why) in [
            (
                r#"modules().definedByPackages("(*)..").should().onlyDependOnEachOtherThroughPackagesDeclaredIn("x")"#,
                "an annotation the modules are not defined by",
            ),
            (
                r#"modules().definedByPackages("(*)..").should().respectTheirAllowedDependencies(allow().fromModule("a"), consideringAllDependencies())"#,
                "not all written out",
            ),
            (
                r#"modules().definedByPackages("(*)..").should().respectTheirAllowedDependencies(allow(), somehow())"#,
                "`somehow`",
            ),
            (
                "modules().definedBy(c -> null).should().beFreeOfCycles()",
                "custom",
            ),
        ] {
            is_refused(java, why);
        }
    }

    #[test]
    fn a_diagram_says_what_it_leaves_out() {
        is(
            r#"classes().should(adhereToPlantUmlDiagram("shop.puml", consideringOnlyDependenciesInAnyPackage("..a.."))
                .ignoreDependencies(Order.class, Invoice.class)
                .ignoreDependenciesWithOrigin(belongToAnyOf(Order.class, Invoice.class))
                .ignoreDependenciesWithTarget(simpleName("Log").or(simpleNameContaining("X"))).as("fits"))"#,
            "diagrams",
            &json!({
                "select": {"kind": "type", "language": "java"},
                "adhereTo": "diagrams/shop.puml",
                "considering": {"packages": ["..a.."]},
                "ignoreDependencies": [
                    {"from": "^com\\.shop\\.Order$", "to": "^com\\.shop\\.Invoice$"},
                    {"from": "^(?:com\\.shop\\.Order|com\\.shop\\.Invoice)(?:\\$.*)?$"},
                    {"to": ["(?:^|[.$])Log$", "(?:^|[.$])[^.$]*X[^.$]*$"]},
                ],
            }),
        );
        for (java, why) in [
            (
                r#"classes().should(adhereToPlantUmlDiagram("a.puml"))"#,
                "only when the test runs",
            ),
            (
                r#"noClasses().should(adhereToPlantUmlDiagram("a.puml", consideringAllDependencies()))"#,
                "the only condition",
            ),
            (
                r#"classes().should(adhereToPlantUmlDiagram("a.puml", consideringAllDependencies()).ignoreDependenciesWithOrigin(annotatedWith(Module.class)))"#,
                "`annotatedWith`",
            ),
            (
                "classes().should(adhereToPlantUmlDiagram(Order.class, consideringAllDependencies()))",
                "no diagram",
            ),
        ] {
            is_refused(java, why);
        }
    }

    #[test]
    fn the_settings_around_a_rule_are_its_own() {
        let java = r#"priority(Priority.LOW).classes().should().bePublic().because("one").because("two").allowEmptyShould(true).as("Public classes")"#;
        assert!(one_of(java).is_ok(), "{:?}", one_of(java));
        is_refused("somethingElse().should().bePublic()", "`somethingElse`");
        is_refused("classes()", "requires nothing");
        is_refused(
            r#"classes().that().resideInAnyPackage("java.util", "java.io..").should().bePublic()"#,
            "the JDK's own classes",
        );
        is_refused(
            r#"methods().that().areDeclaredInClassesThat().resideInAPackage("java..").should().bePublic()"#,
            "the JDK's own classes",
        );
        assert!(
            one_of(r#"classes().that().resideInAnyPackage("java..", "com..").should().bePublic()"#)
                .is_ok()
        );
    }

    /// What a rule over all classes, members or fields requires.
    fn should(java: &str) -> Value {
        one_of(java).map_or_else(
            |why| json!({ "refused": why }),
            |(_, b)| b["should"].clone(),
        )
    }

    #[test]
    fn a_no_breaks_on_one_access_from_a_method_as_described() {
        let run = json!({"kind": "method", "where": {"all": [
            {"areNoConstructors": true}, {"haveName": "run"}]}});
        assert_eq!(
            should(r#"noFields().should().beAccessedByMethodsThat(have(name("run")))"#),
            json!({"not": {"beAccessedBy": run}})
        );
        assert_eq!(
            should(r#"fields().should().notBeAccessedByMethodsThat(have(name("run")))"#),
            json!({"notBeAccessedBy": run})
        );
        assert_eq!(
            should(r#"fields().should().beAccessedByMethodsThat(have(name("run")))"#),
            json!({"onlyBeAccessedBy": {"kind": "codeUnit", "where": {"any": [
                {"areConstructors": true}, {"haveName": "<clinit>"}, {"haveName": "run"}]}}})
        );
        assert_eq!(
            should(r#"noFields().should().notBeAccessedByMethodsThat(have(name("run")))"#),
            json!({"not": {"beAccessedBy": {"kind": "method", "where": {"all": [
                {"areNoConstructors": true}, {"doNotHaveName": "run"}]}}}})
        );
    }

    #[test]
    fn conditions_are_written_in_the_rules_keys() {
        for (java, wanted) in [
            (
                "classes().should().containNumberOfElements(lessThan(3))",
                json!({"containNumberOfElements": {"max": 2}}),
            ),
            (
                "classes().should().containNumberOfElements(greaterThan(3))",
                json!({"containNumberOfElements": {"min": 4}}),
            ),
            (
                "classes().should().containNumberOfElements(equalTo(3))",
                json!({"containNumberOfElements": {"min": 3, "max": 3}}),
            ),
            (
                "noClasses().should().getFieldWhere(target(owner(type(Order.class))))",
                json!({"not": {"accessField": {"mode": "get", "type":
                    {"kind": "type", "where": {"haveFullName": "com.shop.Order"}}}}}),
            ),
            (
                "methods().should().haveRawReturnType(equivalentTo(void.class))",
                json!({"haveReturnType": ["void"]}),
            ),
            (
                "classes().should(not(bePublic()).and(beFinal()))",
                json!({"all": [{"not": {"bePublic": true}}, {"haveModifier": ["final"]}]}),
            ),
        ] {
            assert_eq!(should(java), wanted, "{java}");
        }
        for (java, why) in [
            ("classes().should().beLovely()", "`beLovely`"),
            (
                "classes().should().containNumberOfElements(limit())",
                "only when the test runs",
            ),
            (
                "classes().should().containNumberOfElements(about(3))",
                "`about`",
            ),
            (
                "classes().should().beAnnotatedWith(describe(\"x\", a -> true))",
                "besides its type",
            ),
            (
                "classes().should().accessTargetWhere(originOwner(type(Order.class)))",
                "`originOwner`",
            ),
            ("classes().should(c -> true)", "custom"),
            (
                "classes().that().resideInAPackage(\"a...b\").should().bePublic()",
                "more than two",
            ),
            (
                "classes().should().haveNameMatching(\"(a)\\\\1\")",
                "linear-time",
            ),
        ] {
            is_refused(java, why);
        }
    }

    #[test]
    fn a_rule_archunit_ships_is_the_presets() {
        for (constant, _, _) in SHIPPED {
            let read = read(constant);
            assert!(read.iter().all(Result::is_ok), "{constant}: {read:?}");
        }
        is_refused(
            "testClassesShouldResideInTheSamePackageAsImplementation()",
            "testClassesShouldResideInTheSamePackageAsImplementation",
        );
    }

    proptest! {
        /// A type's full name matches where its package matches the identifier.
        #[test]
        fn types_in_packages_are_the_packages_types(
            before in prop_oneof![Just(""), Just("..")],
            parts in proptest::collection::vec("a|b|\\*|\\[a\\|b\\]|b\\*", 0..4),
            wide in proptest::collection::vec(any::<bool>(), 4),
            after in prop_oneof![Just(""), Just("..")],
            package in proptest::collection::vec("a|b|bb|c", 0..6),
        ) {
            let mut identifier = before.to_owned();
            for (at, part) in parts.iter().enumerate() {
                if at > 0 {
                    identifier.push_str(if wide[at] { ".." } else { "." });
                }
                identifier.push_str(part);
            }
            if !parts.is_empty() || before.is_empty() {
                identifier.push_str(after);
            }
            let Ok(whole) = package_identifier::to_regex(&identifier) else {
                return Ok(());
            };
            let package = package.join(".");
            let name = if package.is_empty() { "T".to_owned() } else { format!("{package}.T") };
            let ours = types_in(&identifier).map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
            let matches = |pattern: &str, text: &str| {
                regex::Regex::new(pattern).is_ok_and(|r| r.is_match(text))
            };
            prop_assert_eq!(
                matches(&ours, &name),
                matches(&whole, &package),
                "{} as {} on {}", identifier, ours, name
            );
        }
    }
}
