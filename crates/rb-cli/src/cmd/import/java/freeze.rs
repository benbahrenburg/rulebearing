//! `archunit.properties` and the store of frozen violations, as `allowEmpty` and
//! `knownViolations`.
//!
//! - Plan: [0006, Step 8](../../../../../../docs/plans/pending/0006-java-archunit.md#step-8-import-archunit-for-java-archunitproperties-the-freeze-store-6e)
//! - Decisions: [ADR-0015](../../../../../../docs/adr/0015-stable-violation-id.md),
//!   [ADR-0037](../../../../../../docs/adr/0037-baseline-modes.md)
//! - Requirement: [FR-RULE-09](../../../../../../docs/prd.md#fr-rule-09)
//!
//! `freeze(rule)` keeps the violations a rule had in a text file per rule, one line each, and a
//! file `stored.rules` says which rule, by its description, has which file. A line names what
//! broke the rule; here an exception names the class or the member, so several lines about one
//! class become one entry, and a further violation of a class that has one is not reported.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::eval::{Val, simple};
use super::library::Made;
use crate::cmd::import::yaml::{Item, Node};

/// The keys of `archunit.properties` the importer reads.
const READ: &[&str] = &["archRule.failOnEmptyShould", "freeze.store.default.path"];

/// `archunit.properties`, or what holds without one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Properties {
    entries: BTreeMap<String, String>,
}

impl Properties {
    /// Parses a properties file.
    pub fn parse(text: &str) -> Self {
        Self {
            entries: properties(text),
        }
    }

    /// Whether a rule that selects nothing fails.
    pub fn fails_on_empty(&self) -> bool {
        self.entries
            .get("archRule.failOnEmptyShould")
            .is_none_or(|v| v.trim() != "false")
    }

    /// The folder of the store, relative to the build module.
    pub fn store(&self) -> &str {
        self.entries
            .get("freeze.store.default.path")
            .map_or("archunit_store", |v| v.trim())
    }

    /// Whether the store is a class of the project's own.
    pub fn has_own_store(&self) -> bool {
        self.entries.contains_key("freeze.store")
    }

    /// The settings that mean nothing here, as written.
    pub fn without_equivalent(&self) -> Vec<String> {
        self.entries
            .iter()
            .filter(|(k, _)| !READ.contains(&k.as_str()))
            .map(|(k, v)| format!("{k}={v}"))
            .collect()
    }
}

/// A `java.util.Properties` file: `key=value`, `key: value`, escapes, comments and lines that go
/// on after a backslash.
fn properties(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut lines = text.lines();
    while let Some(first) = lines.next() {
        let first = first.trim_start();
        if first.is_empty() || first.starts_with(['#', '!']) {
            continue;
        }
        let mut whole = first.to_owned();
        while whole.chars().rev().take_while(|c| *c == '\\').count() % 2 == 1 {
            whole.pop();
            let Some(next) = lines.next() else { break };
            whole.push_str(next.trim_start());
        }
        let mut key = String::new();
        let mut chars = whole.chars().peekable();
        while let Some(c) = chars.next_if(|c| !matches!(c, '=' | ':' | ' ' | '\t')) {
            key.push(c);
            if c == '\\' {
                key.extend(chars.next());
            }
        }
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        if chars.next_if(|c| matches!(c, '=' | ':')).is_some() {
            while chars.next_if(|c| c.is_whitespace()).is_some() {}
        }
        let value: String = chars.collect();
        out.insert(
            super::source::unescape(&key),
            super::source::unescape(&value),
        );
    }
    out
}

/// The store: the violation lines of each rule, by the rule's description.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Store {
    rules: BTreeMap<String, Vec<String>>,
}

impl Store {
    /// Reads the store in a folder, or nothing when there is none.
    pub fn read(folder: &Path) -> Option<Self> {
        let index = std::fs::read_to_string(folder.join("stored.rules")).ok()?;
        let rules = properties(&index)
            .into_iter()
            .map(|(rule, file)| {
                // The names are the store's own; one that leads elsewhere is none of them.
                let own = !file.contains(['/', '\\']) && !file.starts_with('.');
                let text = own
                    .then(|| std::fs::read_to_string(folder.join(&file)).ok())
                    .flatten()
                    .unwrap_or_default();
                (rule, stored_lines(&text))
            })
            .collect();
        Some(Self { rules })
    }

    /// Takes out the lines of a rule.
    pub fn take(&mut self, description: &str) -> Option<Vec<String>> {
        let found = self
            .rules
            .keys()
            .find(|k| spoken(k) == spoken(description))
            .cloned()?;
        self.rules.remove(&found)
    }

    /// Takes out the only rule left, whose description is then the one nobody recognised.
    pub fn take_last(&mut self) -> Option<Vec<String>> {
        if self.rules.len() > 1 {
            return None;
        }
        self.rules.pop_first().map(|(_, lines)| lines)
    }

    /// The descriptions of the rules nobody took.
    pub fn left(&self) -> Vec<&str> {
        self.rules.keys().map(String::as_str).collect()
    }
}

/// A violation takes several lines when all but the last end in a backslash.
fn stored_lines(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut open = false;
    for line in text.lines() {
        let (said, goes_on) = line.strip_suffix('\\').map_or((line, false), |l| (l, true));
        match out.last_mut() {
            Some(last) if open => {
                last.push('\n');
                last.push_str(said);
            }
            _ if said.is_empty() => {}
            _ => out.push(said.to_owned()),
        }
        open = goes_on;
    }
    out
}

/// A description without what sets its texts apart, for comparing two.
fn spoken(description: &str) -> String {
    let plain: String = description
        .chars()
        .filter(|c| !matches!(c, '\'' | '[' | ']' | '@' | ','))
        .collect();
    plain
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// `resideInAPackage` as `ArchUnit` says it: `reside in a package`.
fn words(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_uppercase() {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// The description `ArchUnit` gives a rule, as near as its names say it.
pub fn description(value: &Val) -> String {
    let links = value.links();
    let mut out: Vec<String> = Vec::new();
    for (name, arguments) in links {
        match (name, arguments) {
            ("freeze", [rule]) => out = vec![description(rule)],
            ("as", [Val::Str(text), ..]) => out = vec![text.clone()],
            ("because", [Val::Str(text)]) => out.push(format!("because {text}")),
            ("allowEmptyShould" | "persistIn" | "associateViolationLinesVia", _) => {}
            _ => {
                out.push(words(name));
                out.extend(arguments.iter().map(|a| said(name, a)));
            }
        }
    }
    out.join(" ")
}

fn said(method: &str, argument: &Val) -> String {
    match argument {
        Val::Str(text) => text.clone(),
        Val::Int(n) => n.to_string(),
        Val::Bool(b) => b.to_string(),
        // An annotation is called by its simple name.
        Val::Class(c) if method.ends_with("nnotatedWith") => simple(c).to_owned(),
        Val::Class(c) | Val::Constant(c) => c.clone(),
        Val::List(items) => items
            .iter()
            .map(|i| said(method, i))
            .collect::<Vec<_>>()
            .join(" "),
        Val::Call(..) => description(argument),
        Val::Resource(..) | Val::Code(_) | Val::Unknown(_) => String::new(),
    }
}

/// The exceptions of a frozen rule, and the lines that name nothing an exception can.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frozen {
    /// `knownViolations` entries.
    pub entries: Vec<Item>,
    /// How many lines the entries stand for.
    pub lines: usize,
    /// The lines not read.
    pub unread: Vec<String>,
}

/// The names in `<…>`, brackets within one kept: `<com.shop.X.<init>()>`.
fn bracketed(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    for (at, c) in line.char_indices() {
        match c {
            '<' => {
                if depth == 0 {
                    start = at + 1;
                }
                depth += 1;
            }
            '>' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    out.push(&line[start..at]);
                }
            }
            _ => {}
        }
    }
    out
}

/// The class a member's full name is in, or the class itself.
fn class_of(name: &str, member: bool) -> &str {
    if !member {
        return name;
    }
    let before = name.split_once('(').map_or(name, |(b, _)| b);
    before.rsplit_once('.').map_or(before, |(class, _)| class)
}

/// The words an `ArchUnit` line begins with, and whether a member follows.
const BEGINNINGS: &[(&str, bool)] = &[
    ("Class <", false),
    ("Interface <", false),
    ("Enum <", false),
    ("Record <", false),
    ("Annotation <", false),
    ("Field <", true),
    ("Method <", true),
    ("Constructor <", true),
    ("Static Initializer <", true),
];

/// The conditions that judge a class by what uses it, so a line names it second.
const FROM_OUTSIDE: &[&str] = &["onlyBeAccessedBy", "onlyBeCalledBy", "onlyHaveDependents"];

fn holds_key(node: &Node, keys: &[&str]) -> bool {
    match node {
        Node::Map(pairs) => pairs
            .iter()
            .any(|(k, v)| keys.contains(&k.as_str()) || holds_key(v, keys)),
        Node::List(items) => items.iter().any(|i| holds_key(&i.node, keys)),
        Node::Str(_) | Node::Bool(_) | Node::Int(_) => false,
    }
}

/// The class or member that broke an element rule, as the line names it.
fn object(line: &str, made: &Made) -> Option<String> {
    let find = |key: &str| made.body.iter().find_map(|(k, v)| (k == key).then_some(v));
    let (_, member) = BEGINNINGS.iter().find(|(b, _)| line.starts_with(b))?;
    let names = bracketed(line);
    let from_outside = find("should").is_some_and(|s| holds_key(s, FROM_OUTSIDE));
    let (name, member) = if from_outside {
        let second = *names.get(1)?;
        // A field has no brackets, and a verb before it that a class never has.
        (second, second.contains('(') || line.contains(" field <"))
    } else {
        (*names.first()?, *member)
    };
    let of_types = match find("select")? {
        Node::Map(pairs) => pairs
            .iter()
            .any(|(k, v)| k == "kind" && *v == Node::str("type")),
        _ => false,
    };
    (of_types || member).then(|| {
        if of_types {
            class_of(name, member)
        } else {
            name
        }
        .to_owned()
    })
}

/// `Slice a depends on Slice b:` and what follows it.
fn pair(line: &str) -> Option<(String, String)> {
    let (pair, _) = line.strip_prefix("Slice ")?.split_once(":\n")?;
    let (from, to) = pair.split_once(" depends on Slice ")?;
    Some((from.to_owned(), to.to_owned()))
}

/// What the stored lines of a rule become.
pub fn frozen(rule: &str, made: &Made, lines: &[String]) -> Frozen {
    let mut out = Frozen::default();
    let mut seen: BTreeSet<(Option<String>, String)> = BTreeSet::new();
    let kind = match made.family {
        "elements" | "diagrams" => "element",
        _ => "slice",
    };
    for line in lines {
        let read = match made.family {
            "elements" | "diagrams" => object(line, made).map(|to| (None, to)),
            "slices" => pair(line).map(|(from, to)| (Some(from), to)),
            _ => None,
        };
        match read {
            Some(entry) => {
                out.lines += 1;
                seen.insert(entry);
            }
            None => out.unread.push(line.replace('\n', " ")),
        }
    }
    out.entries = seen
        .into_iter()
        .map(|(from, to)| {
            let mut pairs = vec![("type", Node::str(kind))];
            pairs.extend(from.map(|f| ("from", Node::str(f))));
            pairs.push(("to", Node::str(to)));
            pairs.push((
                "rule",
                Node::map(vec![
                    ("name", Node::str(rule)),
                    ("severity", Node::str("error")),
                ]),
            ));
            pairs.push(("reason", Node::str("frozen")));
            Item::plain(Node::map(pairs))
        })
        .collect();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_properties_file_is_read_as_java_reads_it() {
        let read = properties(
            "# c\n! d\n\na=b\n  key\\ with\\ spaces\\:x : v w\nlong=one \\\n   two\nbare\nu=\\u0041\\\\\nend=x\\",
        );
        let pairs: Vec<(&str, &str)> = read.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(
            pairs,
            [
                ("a", "b"),
                ("bare", ""),
                ("end", "x"),
                ("key with spaces:x", "v w"),
                ("long", "one two"),
                ("u", "A\\"),
            ]
        );
    }

    #[test]
    fn settings_have_the_defaults_of_archunit() {
        let none = Properties::default();
        assert!(none.fails_on_empty());
        assert_eq!(none.store(), "archunit_store");
        assert!(!none.has_own_store());
        let set = Properties::parse(
            "archRule.failOnEmptyShould = false\nfreeze.store.default.path=frozen \nfreeze.store=a.B\nfreeze.refreeze=true",
        );
        assert!(!set.fails_on_empty());
        assert_eq!(set.store(), "frozen");
        assert!(set.has_own_store());
        assert_eq!(
            set.without_equivalent(),
            ["freeze.refreeze=true", "freeze.store=a.B"]
        );
        assert!(Properties::parse("archRule.failOnEmptyShould=true").fails_on_empty());
    }

    #[test]
    fn a_violation_over_several_lines_is_one() {
        assert_eq!(stored_lines("a\\\nb\\\nc\n\nd\n"), ["a\nb\nc", "d"]);
        assert_eq!(stored_lines("a\\\n\\\nb"), ["a\n\nb"]);
    }

    #[test]
    fn what_a_description_says_is_compared_without_its_marks() {
        let class = |n: &str| Val::Class(n.to_owned());
        let call =
            |on: Option<Val>, n: &str, a: Vec<Val>| Val::Call(on.map(Box::new), n.to_owned(), a);
        let that = call(Some(call(None, "noClasses", vec![])), "that", vec![]);
        let annotated = call(Some(that), "areAnnotatedWith", vec![class("a.b.C$Mark")]);
        let should = call(Some(annotated), "should", vec![]);
        let rule = call(
            Some(should),
            "resideInAnyPackage",
            vec![Val::List(vec![
                Val::Str("..x..".into()),
                Val::Str("y".into()),
            ])],
        );
        let frozen = call(
            None,
            "freeze",
            vec![call(
                Some(rule.clone()),
                "because",
                vec![Val::Str("z".into())],
            )],
        );
        let mut store = Store::default();
        let stored = "no classes that are annotated with @Mark should reside in any package ['..x..', 'y'], because z";
        store.rules.insert(stored.to_owned(), vec!["l".to_owned()]);
        store.rules.insert("other".to_owned(), vec![]);
        assert_eq!(store.take_last(), None, "two are left");
        assert_eq!(store.take(&description(&rule)), None);
        assert_eq!(
            store.take(&description(&frozen)),
            Some(vec!["l".to_owned()])
        );
        assert_eq!(store.left(), ["other"]);
        assert_eq!(store.take_last(), Some(vec![]));
        assert_eq!(store.take_last(), None);
        assert_eq!(
            description(&call(Some(rule), "as", vec![Val::Str("n".into())])),
            "n"
        );
        let assignable = call(None, "areAssignableTo", vec![class("a.B")]);
        assert_eq!(description(&assignable), "are assignable to a.B");
    }

    fn made(family: &'static str, kind: &str, key: &str) -> Made {
        Made {
            family,
            body: vec![
                (
                    "select".to_owned(),
                    Node::map(vec![("kind", Node::str(kind))]),
                ),
                (
                    "should".to_owned(),
                    Node::map(vec![("not", Node::map(vec![(key, Node::Bool(true))]))]),
                ),
            ],
        }
    }

    #[test]
    fn a_line_names_the_object_the_rule_judges() {
        let calls = "Method <a.X$Y.m(int, b.Z)> calls constructor <b.Z.<init>()> in (X.java:3)";
        let gets = "Constructor <a.X.<init>()> gets field <b.Z.f> in (X.java:3)";
        let extends = "Class <a.X> extends class <b.Z> in (X.java:0)";
        for (kind, key, line, object_) in [
            ("type", "dependOnAny", calls, Some("a.X$Y")),
            ("type", "dependOnAny", gets, Some("a.X")),
            ("type", "dependOnAny", extends, Some("a.X")),
            ("method", "dependOnAny", calls, Some("a.X$Y.m(int, b.Z)")),
            ("type", "onlyBeAccessedBy", calls, Some("b.Z")),
            ("type", "onlyHaveDependents", extends, Some("b.Z")),
            ("type", "onlyBeAccessedBy", gets, Some("b.Z")),
            ("field", "onlyBeAccessedBy", gets, Some("b.Z.f")),
            ("codeUnit", "onlyBeCalledBy", calls, Some("b.Z.<init>()")),
            ("method", "bePublic", extends, None),
            ("type", "onlyBeAccessedBy", "Class <a.X> is odd", None),
            ("type", "bePublic", "something else <a.X>", None),
        ] {
            assert_eq!(
                object(line, &made("elements", kind, key)).as_deref(),
                object_,
                "{kind} {key} {line}"
            );
        }
    }

    #[test]
    fn lines_about_one_object_are_one_exception() {
        let lines = [
            "Field <a.X.f> has type <b.Z> in (X.java:0)",
            "Class <a.X> b",
            "odd\nline",
        ]
        .map(str::to_owned);
        let read = frozen("r", &made("elements", "type", "dependOnAny"), &lines);
        assert_eq!((read.entries.len(), read.lines), (1, 2));
        assert_eq!(read.unread, ["odd line"]);
        assert_eq!(
            read.entries[0].node.to_json(),
            serde_json::json!({
                "type": "element", "to": "a.X",
                "rule": { "name": "r", "severity": "error" }, "reason": "frozen"
            })
        );
        let pairs = [
            "Slice a depends on Slice b:\nx".to_owned(),
            "Cycle detected: a".to_owned(),
        ];
        let read = frozen("r", &made("slices", "type", "x"), &pairs);
        assert_eq!(read.entries[0].node.to_json()["from"], "a");
        assert_eq!(read.entries[0].node.to_json()["to"], "b");
        assert_eq!(read.entries[0].node.to_json()["type"], "slice");
        assert_eq!(read.unread, ["Cycle detected: a"]);
        assert!(
            frozen("r", &made("layers", "type", "x"), &pairs)
                .entries
                .is_empty()
        );
    }

    #[test]
    fn a_store_reads_only_its_own_files() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("rb-freeze-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        assert_eq!(Store::read(&dir), None);
        let store = dir.join("store");
        std::fs::create_dir(&store)?;
        std::fs::write(dir.join("secret"), "Class <a.S>\n")?;
        std::fs::write(store.join("one"), "Class <a.X>\n")?;
        std::fs::write(
            store.join("stored.rules"),
            "a\\ rule=one\nout=../secret\ngone=two\n",
        )?;
        let mut read = Store::read(&store).ok_or("no store")?;
        assert_eq!(read.take("a rule"), Some(vec!["Class <a.X>".to_owned()]));
        assert_eq!(read.take("out"), Some(vec![]));
        assert_eq!(read.take("gone"), Some(vec![]));
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }
}
