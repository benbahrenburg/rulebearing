//! `ArchUnit`'s predicates and conditions as element-rule expressions.
//!
//! - Plan: [0006, Step 8](../../../../../../docs/plans/pending/0006-java-archunit.md#step-8-import-archunit-for-java-archunitproperties-the-freeze-store-6e)
//! - Decision: [ADR-0043](../../../../../../docs/adr/0043-archunit-vocabulary-in-the-graph-and-the-rules.md)
//! - Requirement: [FR-CLI-04](../../../../../../docs/prd.md#fr-cli-04)
//!
//! Every method of the fluent interface has a twin among `ArchUnit`'s predefined predicates and
//! conditions, so both are read by name here: `areAnnotatedWith(X)`, `beAnnotatedWith(X)` and
//! `annotatedWith(X)` are one key, spelled for the side of the rule it stands on. The mapping is
//! the one gate 3 proves over `ArchUnit`'s own tests (`conformance/archunit/tools/vocabulary.py`).

use rb_model::package_identifier;
use regex::Regex;

use super::eval::Val;
use crate::cmd::import::pattern;
use crate::cmd::import::yaml::Node;

/// Why a rule is not imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The test's own Java decides, so the rule stays in `ArchUnit`: the code.
    Custom(String),
    /// Nothing here says the same, and what that is.
    Not(String),
}

/// Something read, or why not.
pub type Read<T> = Result<T, Refusal>;

/// A refusal with a reason.
///
/// # Errors
/// Always: the refusal.
pub fn not<T>(why: impl Into<String>) -> Read<T> {
    Err(Refusal::Not(why.into()))
}

/// The Java, or the value nobody knows, a value is made of.
pub fn unreadable(value: &Val) -> Option<Refusal> {
    match value {
        Val::Code(written) => Some(Refusal::Custom(written.clone())),
        Val::Unknown(why) => Some(Refusal::Not(why.clone())),
        Val::List(items) => items.iter().find_map(unreadable),
        Val::Call(on, _, arguments) => on
            .as_deref()
            .and_then(unreadable)
            .or_else(|| arguments.iter().find_map(unreadable)),
        _ => None,
    }
}

/// Why a value is no use where it stands.
pub fn refused(value: &Val) -> Refusal {
    match unreadable(value) {
        Some(why) => why,
        None => match value.links().last() {
            Some((name, _)) => Refusal::Not(format!("no rule key says `{name}`")),
            None => Refusal::Not("an argument is not of the kind the rule needs".to_owned()),
        },
    }
}

/// What a predicate is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum About {
    /// Classes, whose name is their full name.
    Classes,
    /// Members and the targets of accesses.
    Members,
}

/// Which side of a rule an expression stands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// In a selection: `areX`, `doNotHaveX`.
    Where,
    /// In a condition: `beX`, `notHaveX`.
    Should,
}

/// How the predicates of one expression are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    /// What they are about.
    pub about: About,
    /// Where they stand.
    pub side: Side,
}

impl Reading {
    /// A selection of classes or of members.
    pub fn select(about: About) -> Self {
        Self {
            about,
            side: Side::Where,
        }
    }

    /// `{haveX: value}` or its denial.
    fn key(self, stem: &str, denied: bool, value: Node) -> Node {
        let (first, rest) = stem.split_at(1);
        let low = first.to_lowercase();
        let key = match (denied, self.side) {
            (false, _) => format!("{low}{rest}"),
            (true, Side::Where) => format!("doNot{stem}"),
            (true, Side::Should) => format!("not{stem}"),
        };
        Node::Map(vec![(key, value)])
    }

    /// `{areX: value}` or `{beX: value}`, or its denial.
    fn being(self, stem: &str, denied: bool, value: Node) -> Node {
        let verb = match (denied, self.side) {
            (false, Side::Where) => "are",
            (true, Side::Where) => "areNot",
            (false, Side::Should) => "be",
            (true, Side::Should) => "notBe",
        };
        Node::Map(vec![(format!("{verb}{stem}"), value)])
    }
}

/// `areX()` and the constant that says the same, with the key's stem.
const FLAGS: &[(&str, &str, &str)] = &[
    ("Public", "", "Public"),
    ("Protected", "", "Protected"),
    ("PackagePrivate", "", "PackagePrivate"),
    ("Private", "", "Private"),
    ("Static", "", "Static"),
    ("Interfaces", "INTERFACES", "Interfaces"),
    ("Enums", "ENUMS", "Enums"),
    ("Annotations", "ANNOTATIONS", "Annotations"),
    ("Records", "RECORDS", "Record"),
    ("TopLevelClasses", "TOP_LEVEL_CLASSES", "TopLevelClasses"),
    ("NestedClasses", "NESTED_CLASSES", "Nested"),
    ("MemberClasses", "MEMBER_CLASSES", "MemberClasses"),
    ("InnerClasses", "INNER_CLASSES", "InnerClasses"),
    ("LocalClasses", "LOCAL_CLASSES", "LocalClasses"),
    ("AnonymousClasses", "ANONYMOUS_CLASSES", "AnonymousClasses"),
];

/// `{key: value}`.
pub fn one(key: &str, value: Node) -> Node {
    Node::Map(vec![(key.to_owned(), value)])
}

/// `{all: [left, right]}` or `{any: …}`, a list the same word made taken further.
pub fn join(word: &str, left: Node, right: Node) -> Node {
    if let Node::Map(pairs) = &left
        && let [(key, Node::List(items))] = pairs.as_slice()
        && key == word
    {
        let mut items: Vec<Node> = items.iter().map(|i| i.node.clone()).collect();
        items.push(right);
        return one(word, Node::list(items));
    }
    one(word, Node::list(vec![left, right]))
}

/// `{not: expression}`, or what an expression already denied denies.
pub fn deny(expression: Node) -> Node {
    if let Node::Map(pairs) = &expression
        && let [(key, inner)] = pairs.as_slice()
        && key == "not"
    {
        return inner.clone();
    }
    one("not", expression)
}

/// One string as a scalar, several as a list.
pub fn texts(items: &[String]) -> Node {
    match items {
        [only] => Node::str(only),
        many => Node::strs(many),
    }
}

/// `{kind: K, where: W}`. The types that are of a selection of types are that selection.
pub fn selector(kind: &str, whose: Option<Node>) -> Node {
    if kind == "type"
        && let Some(Node::Map(pairs)) = &whose
        && let [(key, inner @ Node::Map(_))] = pairs.as_slice()
        && key == "are"
    {
        return inner.clone();
    }
    let mut pairs = vec![("kind", Node::str(kind))];
    pairs.extend(whose.map(|w| ("where", w)));
    Node::map(pairs)
}

/// The selector of the types with these full names.
pub fn types(names: &[String]) -> Node {
    selector("type", Some(one("haveFullName", texts(names))))
}

/// The arguments of a method that takes any number, an array among them opened.
pub fn flat(arguments: &[Val]) -> Vec<Val> {
    arguments
        .iter()
        .flat_map(|a| match a {
            Val::List(items) => items.clone(),
            other => vec![other.clone()],
        })
        .collect()
}

/// Strings.
///
/// # Errors
/// [`Refusal`] when one is none.
pub fn strings(arguments: &[Val]) -> Read<Vec<String>> {
    flat(arguments)
        .iter()
        .map(|a| match a {
            Val::Str(s) => Ok(s.clone()),
            other => Err(refused(other)),
        })
        .collect()
}

/// Class names, given as classes or as strings.
///
/// # Errors
/// [`Refusal`] when one is neither.
pub fn names(arguments: &[Val]) -> Read<Vec<String>> {
    flat(arguments)
        .iter()
        .map(|a| match a {
            Val::Str(s) | Val::Class(s) => Ok(s.clone()),
            other => Err(refused(other)),
        })
        .collect()
}

/// Package identifiers, each one `ArchUnit` would take.
///
/// # Errors
/// [`Refusal`] when one is not.
pub fn packages(arguments: &[Val]) -> Read<Vec<String>> {
    let found = strings(arguments)?;
    for identifier in &found {
        if let Err(e) = package_identifier::to_regex(identifier) {
            return not(e.to_string());
        }
    }
    Ok(found)
}

/// A pattern `ArchUnit` matches against a whole text, as an expression of the linear-time engine
/// ([ADR-0016](../../../../../../docs/adr/0016-linear-time-regex-and-strict-compat.md)).
///
/// # Errors
/// [`Refusal`] when that engine does not run it.
pub fn whole(java: &str) -> Read<String> {
    let mut out = String::from("^(?:");
    let mut rest = java;
    while let Some((before, quoted)) = rest.split_once("\\Q") {
        out.push_str(before);
        let (literal, after) = quoted.split_once("\\E").unwrap_or((quoted, ""));
        out.push_str(&pattern::escape(literal));
        rest = after;
    }
    out.push_str(rest);
    out.push_str(")$");
    match Regex::new(&out) {
        Ok(_) => Ok(out),
        Err(_) => not(format!(
            "`{java}` is a pattern the linear-time engine does not run"
        )),
    }
}

/// The affirmative name a method's name denies, or the name itself: `areNotPublic` is `bePublic`
/// denied, `annotatedWith` is `beAnnotatedWith`.
fn affirm(name: &str) -> (String, bool) {
    let lower = |rest: &str| {
        let (first, tail) = rest.split_at(1);
        format!("{}{tail}", first.to_lowercase())
    };
    for (denial, verb) in [("areNot", "be"), ("notBe", "be")] {
        if let Some(rest) = name.strip_prefix(denial) {
            return (format!("{verb}{rest}"), true);
        }
    }
    for denial in ["doNot", "not"] {
        if let Some(rest) = name.strip_prefix(denial)
            && !rest.is_empty()
        {
            return (lower(rest), true);
        }
    }
    let (name, denied) = ["Matching", "StartingWith", "EndingWith", "Containing"]
        .iter()
        .find_map(|how| {
            Some((
                format!("{}{how}", name.strip_suffix(&format!("Not{how}"))?),
                true,
            ))
        })
        .unwrap_or_else(|| (name.to_owned(), false));
    let upper = |verb: &str| {
        let (first, tail) = name.split_at(1);
        format!("{verb}{}{tail}", first.to_uppercase())
    };
    let said = if let Some(rest) = name.strip_prefix("are") {
        format!("be{rest}")
    } else if [
        "annotatedWith",
        "metaAnnotatedWith",
        "assignableTo",
        "assignableFrom",
        "declaredIn",
    ]
    .contains(&name.as_str())
    {
        upper("be")
    } else if [
        "name",
        "simpleName",
        "fullName",
        "fullyQualifiedName",
        "raw",
        "modifier",
    ]
    .iter()
    .any(|noun| name.starts_with(noun))
    {
        upper("have")
    } else {
        name.clone()
    };
    (said, denied)
}

/// A predicate, on the side of the rule `r` says.
///
/// # Errors
/// [`Refusal`] when no key says it.
pub fn predicate(r: Reading, denied: bool, value: &Val) -> Read<Node> {
    let (on, name, arguments) = match value {
        Val::Call(on, name, arguments) => (on.as_deref(), name.as_str(), arguments.as_slice()),
        Val::Constant(name) => {
            return match FLAGS.iter().find(|(_, c, _)| c == name) {
                Some((_, _, stem)) => Ok(r.being(stem, denied, Node::Bool(true))),
                None => Err(refused(value)),
            };
        }
        other => return Err(refused(other)),
    };
    let Some(on) = on else {
        return called(r, denied, name, arguments);
    };
    match (name, arguments) {
        ("as" | "forSubtype" | "forSubType", _) => predicate(r, denied, on),
        ("negate", []) => predicate(r, !denied, on),
        ("and" | "or", [other]) if denied => predicate(
            r,
            false,
            &Val::Call(
                Some(Box::new(on.clone())),
                name.to_owned(),
                vec![other.clone()],
            ),
        )
        .map(deny),
        ("and" | "or", [other]) => Ok(join(
            if name == "and" { "all" } else { "any" },
            predicate(r, false, on)?,
            predicate(r, false, other)?,
        )),
        ("is", [Val::Call(None, of, identifiers)])
            if of == "of" && *on == Val::Constant("GET_PACKAGE_NAME".to_owned()) =>
        {
            term(r, denied, "resideInAnyPackage", identifiers)
        }
        _ => Err(refused(value)),
    }
}

/// A predicate a static method makes.
fn called(r: Reading, denied: bool, name: &str, arguments: &[Val]) -> Read<Node> {
    match (name, arguments) {
        (
            "is" | "are" | "be" | "has" | "have",
            [p @ (Val::Call(..) | Val::Constant(_) | Val::Code(_))],
        ) => predicate(r, denied, p),
        ("not" | "doNot" | "doesNot", [p]) => predicate(r, !denied, p),
        ("and" | "or", all) => {
            let word = if name == "and" { "all" } else { "any" };
            let read: Read<Vec<Node>> = flat(all).iter().map(|p| predicate(r, false, p)).collect();
            let joined = one(word, Node::list(read?));
            Ok(if denied { deny(joined) } else { joined })
        }
        ("describe", [_, p]) => Err(refused(p)),
        ("alwaysTrue" | "alwaysFalse", []) => {
            let pattern = if (name == "alwaysTrue") == denied {
                "^$"
            } else {
                ""
            };
            Ok(one("haveNameMatching", Node::str(pattern)))
        }
        _ => term(r, denied, name, arguments),
    }
}

/// The types an argument names: classes, or those a predicate holds for.
///
/// # Errors
/// [`Refusal`] when it names none.
pub fn objects(arguments: &[Val]) -> Read<Node> {
    match arguments {
        [p @ (Val::Call(..) | Val::Constant(_) | Val::Code(_) | Val::Unknown(_))] => Ok(selector(
            "type",
            Some(predicate(Reading::select(About::Classes), false, p)?),
        )),
        named => Ok(types(&names(named)?)),
    }
}

/// The name a selector of types gives when that is all it says.
fn named_alone(found: &Node) -> Option<&str> {
    let Node::Map(pairs) = found else {
        return None;
    };
    let [_, (_, Node::Map(whose))] = pairs.as_slice() else {
        return None;
    };
    match whose.as_slice() {
        [(key, Node::Str(name))] if key == "haveFullName" => Some(name),
        _ => None,
    }
}

/// The names of raw types, or the selector of those a predicate holds for.
fn raw(arguments: &[Val]) -> Read<Node> {
    match arguments {
        [Val::Call(..) | Val::Constant(_) | Val::Code(_) | Val::Unknown(_)] => {
            let found = objects(arguments)?;
            // `void` and `int` are the names of types, and nothing a selector finds.
            Ok(match named_alone(&found) {
                Some(name) => Node::strs(&[name]),
                None => found,
            })
        }
        named => Ok(Node::strs(&names(named)?)),
    }
}

/// `{have, haveSimple, haveFull}Name…`: the key and how the text is compared.
fn naming(r: Reading, denied: bool, said: &str, arguments: &[Val]) -> Option<Read<Node>> {
    let rest = said.strip_prefix("have")?;
    let (full, how) = if let Some(how) = rest.strip_prefix("SimpleName") {
        (false, how)
    } else if let Some(how) = rest
        .strip_prefix("FullyQualifiedName")
        .or(rest.strip_prefix("FullName"))
    {
        (true, how)
    } else {
        (r.about == About::Classes, rest.strip_prefix("Name")?)
    };
    if !["", "Matching", "StartingWith", "EndingWith", "Containing"].contains(&how) {
        return None;
    }
    let stem = format!("{}{how}", if full { "HaveFullName" } else { "HaveName" });
    let text = match arguments {
        // A class's name may be given as the class.
        [Val::Str(s) | Val::Class(s)] => Ok(s.clone()),
        [other] => Err(refused(other)),
        _ => return None,
    };
    Some(text.and_then(|t| {
        let t = if how == "Matching" { whole(&t)? } else { t };
        Ok(r.key(&stem, denied, Node::str(t)))
    }))
}

/// One method of `that()`, or the predicate or condition of the same meaning.
///
/// # Errors
/// [`Refusal`] when no key says it.
pub fn term(r: Reading, denied: bool, name: &str, arguments: &[Val]) -> Read<Node> {
    let (said, flipped) = affirm(name);
    let denied = denied != flipped;
    if let Some(flag) = said.strip_prefix("be")
        && arguments.is_empty()
        && let Some((_, _, stem)) = FLAGS.iter().find(|(m, _, _)| *m == flag)
    {
        return Ok(r.being(stem, denied, Node::Bool(true)));
    }
    if let Some(read) = naming(r, denied, &said, arguments) {
        return read;
    }
    if let Some(what) = said
        .strip_prefix("containAny")
        .and_then(|w| w.strip_suffix("That"))
    {
        return contained(r, denied, what, arguments);
    }
    match (said.as_str(), arguments) {
        ("beFinal", []) => Ok(r.key("HaveModifier", denied, Node::strs(&["final"]))),
        ("haveModifier", [Val::Constant(modifier)]) => Ok(r.key(
            "HaveModifier",
            denied,
            Node::strs(&[modifier.to_lowercase()]),
        )),
        ("haveOnlyFinalFields" | "haveOnlyPrivateConstructors", []) => {
            Ok(r.key(&said.replacen('h', "H", 1), denied, Node::Bool(true)))
        }
        ("beAnnotatedWith", [Val::Class(_) | Val::Str(_)]) => {
            Ok(r.key("HaveAnyAttributes", denied, types(&names(arguments)?)))
        }
        ("beMetaAnnotatedWith", [Val::Class(_) | Val::Str(_)]) => {
            Ok(r.being("MetaAnnotatedWith", denied, types(&names(arguments)?)))
        }
        ("beAnnotatedWith" | "beMetaAnnotatedWith", [Val::Call(..)]) => {
            not("no rule key reads what an annotation is besides its type")
        }
        ("beAssignableTo", [_]) => Ok(r.being("AssignableTo", denied, objects(arguments)?)),
        ("beAssignableFrom", [_]) => Ok(r.being("AssignableFrom", denied, objects(arguments)?)),
        ("implement", [_]) => {
            // An interface extends another; `ArchUnit` does not say it implements it.
            let one = r.key("ImplementInterface", denied, objects(arguments)?);
            let plain = r.being("Interfaces", !denied, Node::Bool(true));
            Ok(join(if denied { "any" } else { "all" }, one, plain))
        }
        ("resideInAPackage" | "resideInAnyPackage", [_, ..]) => {
            Ok(r.key("ResideInPackage", denied, texts(&packages(arguments)?)))
        }
        ("resideOutsideOfPackage" | "resideOutsideOfPackages", [_, ..]) => {
            Ok(r.key("ResideInPackage", !denied, texts(&packages(arguments)?)))
        }
        ("belongToAnyOf" | "belongTo", [_, ..]) => {
            Ok(r.key("BelongToAnyOf", denied, objects(arguments)?))
        }
        ("beDeclaredIn" | "beDeclaredInClassesThat" | "owner", [_]) => {
            Ok(r.being("DeclaredIn", denied, objects(arguments)?))
        }
        ("constructor", []) => Ok(sort(true, denied, r)),
        ("method", []) => Ok(sort(false, denied, r)),
        ("haveRawType", [_]) => Ok(r.key("HaveType", denied, raw(arguments)?)),
        ("haveRawReturnType", [_]) => Ok(r.key("HaveReturnType", denied, raw(arguments)?)),
        ("haveRawParameterTypes", _) => {
            Ok(r.key("HaveParameterTypes", denied, Node::strs(&names(arguments)?)))
        }
        ("declareThrowableOfType" | "throwsClauseContainingType", [_]) => {
            Ok(r.key("DeclareThrows", denied, objects(arguments)?))
        }
        ("be" | "type" | "equivalentTo" | "equalTo", [Val::Class(_) | Val::Str(_)]) => {
            Ok(r.being("", denied, types(&names(arguments)?)))
        }
        ("containNumberOfElements", [Val::Call(None, how, limit)]) if !denied => count(how, limit),
        _ => Err(arguments
            .iter()
            .find_map(unreadable)
            .unwrap_or_else(|| Refusal::Not(format!("no rule key says `{name}`")))),
    }
}

/// `areConstructors` or `areNoConstructors`.
fn sort(constructors: bool, denied: bool, r: Reading) -> Node {
    let stem = if constructors == denied {
        "NoConstructors"
    } else {
        "Constructors"
    };
    r.being(stem, false, Node::Bool(true))
}

/// `containAnyMethodsThat(…)`.
fn contained(r: Reading, denied: bool, what: &str, arguments: &[Val]) -> Read<Node> {
    let kind = match what {
        "Members" => "member",
        "Fields" => "field",
        "Methods" | "Constructors" => "method",
        "CodeUnits" | "StaticInitializers" => "codeUnit",
        _ => return not(format!("no rule key says `containAny{what}That`")),
    };
    let [p] = arguments else {
        return not("`containAny…That` takes one predicate");
    };
    let whose = predicate(Reading::select(About::Members), false, p)?;
    Ok(r.key(
        &format!("ContainAny{what}That"),
        denied,
        selector(kind, Some(whose)),
    ))
}

/// `containNumberOfElements(lessThan(3))`.
fn count(how: &str, limit: &[Val]) -> Read<Node> {
    let [Val::Int(n)] = limit else {
        return not("the number of elements is known only when the test runs");
    };
    let bounds = match how {
        "equalTo" => vec![("min", *n), ("max", *n)],
        "lessThan" => vec![("max", n - 1)],
        "lessThanOrEqualTo" => vec![("max", *n)],
        "greaterThan" => vec![("min", n + 1)],
        "greaterThanOrEqualTo" => vec![("min", *n)],
        _ => return not(format!("no rule key says `{how}`")),
    };
    let bounds = bounds.into_iter().map(|(k, v)| (k, Node::Int(v))).collect();
    Ok(one("containNumberOfElements", Node::map(bounds)))
}

/// What a rule's condition is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Subject {
    /// What the predicates on the subject read.
    pub reading: Reading,
    /// The rule is `noClasses()` and its relatives, or the condition stands under a `not`.
    pub denied: bool,
}

/// The conditions over the classes, members or code units at the other end, by the key.
const RELATIONS: &[(&str, &str, &str)] = &[
    ("dependOnClassesThat", "dependOnAny", "type"),
    ("onlyDependOnClassesThat", "onlyDependOn", "type"),
    (
        "transitivelyDependOnClassesThat",
        "transitivelyDependOn",
        "type",
    ),
    ("accessClassesThat", "accessAny", "type"),
    ("onlyAccessClassesThat", "onlyAccess", "type"),
    ("onlyHaveDependentClassesThat", "onlyHaveDependents", "type"),
    ("onlyBeAccessedByClassesThat", "onlyBeAccessedBy", "type"),
    ("onlyAccessFieldsThat", "onlyAccess", "field"),
    ("onlyAccessMembersThat", "onlyAccess", "member"),
    ("onlyCallCodeUnitsThat", "onlyCall", "codeUnit"),
    ("onlyBeCalledByClassesThat", "onlyBeCalledBy", "type"),
    ("onlyBeCalledByCodeUnitsThat", "onlyBeCalledBy", "codeUnit"),
];

/// Those over package identifiers.
const IN_PACKAGES: &[(&str, &str)] = &[
    ("onlyBeAccessedByAnyPackage", "onlyBeAccessedBy"),
    ("accessClassesThatResideIn", "accessAny"),
    ("accessClassesThatResideInAnyPackage", "accessAny"),
    ("onlyHaveDependentsInAnyPackage", "onlyHaveDependents"),
    ("onlyHaveDependenciesInAnyPackage", "onlyDependOn"),
];

fn flag(key: &str) -> Node {
    one(key, Node::Bool(true))
}

/// A condition a static method of `ArchConditions` or of the test makes.
///
/// # Errors
/// [`Refusal`] when no key says it.
pub fn condition(s: Subject, value: &Val) -> Read<Node> {
    let Val::Call(on, name, arguments) = value else {
        return Err(refused(value));
    };
    let Some(on) = on else {
        let inner = Subject {
            denied: !s.denied,
            ..s
        };
        return match (name.as_str(), arguments.as_slice()) {
            ("not" | "never", [c]) => Ok(deny(condition(inner, c)?)),
            ("and" | "or", [left, right]) => Ok(join(
                if name == "and" { "all" } else { "any" },
                condition(s, left)?,
                condition(s, right)?,
            )),
            ("be" | "have", [p @ (Val::Call(..) | Val::Constant(_) | Val::Code(_))]) => {
                predicate(s.reading, false, p)
            }
            (name, arguments) => relation(s, name, arguments),
        };
    };
    match (name.as_str(), arguments.as_slice()) {
        ("as" | "forSubtype" | "forSubType", _) => condition(s, on),
        ("and" | "or", [other]) => Ok(join(
            if name == "and" { "all" } else { "any" },
            condition(s, on)?,
            condition(s, other)?,
        )),
        _ => Err(refused(value)),
    }
}

/// One method of `should()`.
///
/// # Errors
/// [`Refusal`] when no key says it.
pub fn relation(s: Subject, name: &str, arguments: &[Val]) -> Read<Node> {
    let members = Reading::select(About::Members);
    if let Some((_, key, kind)) = RELATIONS.iter().find(|(m, _, _)| *m == name)
        && let [p] = arguments
    {
        let about = if *kind == "type" {
            About::Classes
        } else {
            About::Members
        };
        let whose = predicate(Reading::select(about), false, p)?;
        return Ok(one(key, selector(kind, Some(whose))));
    }
    if let Some((_, key)) = IN_PACKAGES.iter().find(|(m, _)| *m == name) {
        let whose = one("resideInPackage", texts(&packages(arguments)?));
        return Ok(one(key, selector("type", Some(whose))));
    }
    // A condition over calls of one sort says nothing of a call of the other.
    let either = |other: Vec<Node>, p: &Val| -> Read<Node> {
        let mut any = other;
        any.push(predicate(members, false, p)?);
        Ok(selector("method", Some(one("any", Node::list(any)))))
    };
    match (name, arguments) {
        ("onlyCallMethodsThat", [p]) => {
            Ok(one("onlyCall", either(vec![flag("areConstructors")], p)?))
        }
        ("onlyCallConstructorsThat", [p]) => {
            Ok(one("onlyCall", either(vec![flag("areNoConstructors")], p)?))
        }
        ("onlyBeCalledByMethodsThat" | "onlyBeCalledByConstructorsThat", [p]) => {
            let own = if name.contains("Methods") {
                "areNoConstructors"
            } else {
                "areConstructors"
            };
            let whose = join("all", flag(own), predicate(members, false, p)?);
            Ok(one("onlyBeCalledBy", selector("method", Some(whose))))
        }
        ("beAccessedByMethodsThat" | "notBeAccessedByMethodsThat", [p]) => {
            let whose = |p: &Val| -> Read<Node> {
                let own = flag("areNoConstructors");
                let whose = join("all", own, predicate(members, false, p)?);
                Ok(selector("method", Some(whose)))
            };
            let negated = Val::Call(Some(Box::new(p.clone())), "negate".to_owned(), Vec::new());
            // Every access from a method is judged, and no other: under a `no` a single one that
            // is as described breaks the rule.
            match (name.starts_with("not"), s.denied) {
                (true, false) => Ok(one("notBeAccessedBy", whose(p)?)),
                (true, true) => Ok(one("beAccessedBy", whose(&negated)?)),
                (false, true) => Ok(one("beAccessedBy", whose(p)?)),
                (false, false) => {
                    let others = vec![
                        flag("areConstructors"),
                        one("haveName", Node::str("<clinit>")),
                        predicate(members, false, p)?,
                    ];
                    let whose = one("any", Node::list(others));
                    Ok(one("onlyBeAccessedBy", selector("codeUnit", Some(whose))))
                }
            }
        }
        ("haveAnyDependenciesThat" | "onlyHaveDependenciesWhere", [p]) => {
            let key = if name.starts_with("only") {
                "onlyDependOn"
            } else {
                "dependOnAny"
            };
            Ok(one(key, end(p, "dependencyTarget")?))
        }
        ("onlyHaveDependentsWhere", [p]) => {
            Ok(one("onlyHaveDependents", end(p, "dependencyOrigin")?))
        }
        ("directly_call_other_methods_declared_in_the_same_class_that", [p]) => Ok(one(
            "callOwnMethods",
            selector("method", Some(predicate(members, false, p)?)),
        )),
        (
            "directly_call_other_methods_declared_in_the_same_class_that_are_annotated_with",
            [Val::Class(_)],
        ) => Ok(one(
            "callOwnMethodsAnnotatedWith",
            types(&names(arguments)?),
        )),
        _ => match access(name, arguments)? {
            Some(found) => Ok(allowing_none(s, name, found)),
            None => term(s.reading, false, name, arguments),
        },
    }
}

/// `dependencyTarget(…)` or `dependencyOrigin(…)`: the types at that end.
fn end(p: &Val, which: &str) -> Read<Node> {
    match p {
        Val::Call(None, name, arguments) if name == which => objects(arguments),
        Val::Call(..) => not(format!(
            "no rule key says more of a dependency than `{which}`"
        )),
        other => Err(refused(other)),
    }
}

/// `accessField`, `callMethod` and their relatives.
fn access(name: &str, arguments: &[Val]) -> Read<Option<Node>> {
    let field = |mode: &str, field: Node| {
        let mut pairs = Vec::new();
        if mode != "access" {
            pairs.push(("mode", Node::str(mode)));
        }
        // All a predicate on the owner says is the type.
        match &field {
            Node::Map(whose) if whose.len() == 1 && whose[0].0 == "areDeclaredIn" => {
                pairs.push(("type", whose[0].1.clone()));
            }
            _ => pairs.push(("field", selector("field", Some(field)))),
        }
        one("accessField", Node::map(pairs))
    };
    let whose = |own: Option<&str>, p: &Val| -> Read<Node> {
        let read = target(p)?;
        Ok(match own {
            Some(own) => join("all", flag(own), read),
            None => read,
        })
    };
    let member = |owner: &Val, name: &str, parameters: &[Val]| -> Read<Node> {
        let owner = names(std::slice::from_ref(owner))?.join("");
        let full = format!("{owner}.{name}({})", names(parameters)?.join(", "));
        Ok(one(
            "callAny",
            selector("method", Some(one("haveFullName", Node::str(full)))),
        ))
    };
    Ok(Some(match (name, arguments) {
        ("accessField" | "getField" | "setField", [owner, Val::Str(named)]) => {
            let mut pairs = vec![
                ("type", types(&names(std::slice::from_ref(owner))?)),
                ("name", Node::str(named)),
            ];
            let mode = &name[..name.len() - "Field".len()];
            if mode != "access" {
                pairs.push(("mode", Node::str(mode)));
            }
            one("accessField", Node::map(pairs))
        }
        ("accessFieldWhere" | "getFieldWhere" | "setFieldWhere", [p]) => {
            field(&name[..name.len() - "FieldWhere".len()], whose(None, p)?)
        }
        ("accessTargetWhere", [p]) => one("accessAny", selector("member", Some(whose(None, p)?))),
        ("callMethod", [owner, Val::Str(method), parameters @ ..]) => {
            member(owner, method, parameters)?
        }
        ("callConstructor", [owner, parameters @ ..]) => member(owner, "<init>", parameters)?,
        ("callMethodWhere", [p]) => one(
            "callAny",
            selector("method", Some(whose(Some("areNoConstructors"), p)?)),
        ),
        ("callConstructorWhere", [p]) => one(
            "callAny",
            selector("method", Some(whose(Some("areConstructors"), p)?)),
        ),
        ("callCodeUnitWhere", [p]) => one("callAny", selector("codeUnit", Some(whose(None, p)?))),
        _ => return Ok(None),
    }))
}

/// `ArchUnit`'s "some call is …" says nothing of a class without one, so where the condition must
/// hold of every class the rule allows for that.
fn allowing_none(s: Subject, name: &str, found: Node) -> Node {
    if s.denied || s.reading.about != About::Classes {
        return found;
    }
    let nothing = one("haveNameMatching", Node::str("^$"));
    let without = if name.contains("Field") {
        one("onlyAccess", selector("field", Some(nothing)))
    } else if name.starts_with("access") {
        one("onlyAccess", selector("member", Some(nothing)))
    } else {
        let others = match name {
            "callMethod" | "callMethodWhere" => flag("areConstructors"),
            "callConstructor" | "callConstructorWhere" => flag("areNoConstructors"),
            _ => nothing,
        };
        one("onlyCall", selector("method", Some(others)))
    };
    one("any", Node::list(vec![found, without]))
}

/// A predicate over an access, as one over the member accessed.
fn target(p: &Val) -> Read<Node> {
    let members = Reading::select(About::Members);
    match p {
        Val::Call(None, name, arguments) => match (name.as_str(), arguments.as_slice()) {
            ("target", [q]) => predicate(members, false, q),
            ("targetOwner", [q]) => Ok(one("areDeclaredIn", objects(std::slice::from_ref(q))?)),
            ("not" | "doNot" | "doesNot", [q]) => target(q).map(deny),
            ("is" | "are" | "has" | "have", [q]) => target(q),
            _ => not(format!("no rule key says `{name}` of an access")),
        },
        Val::Call(Some(on), name, arguments) => match (name.as_str(), arguments.as_slice()) {
            ("as" | "forSubtype" | "forSubType", _) => target(on),
            ("negate", []) => target(on).map(deny),
            ("and", [q]) => Ok(join("all", target(on)?, target(q)?)),
            ("or", [q]) => Ok(join("any", target(on)?, target(q)?)),
            _ => Err(refused(p)),
        },
        other => Err(refused(other)),
    }
}
