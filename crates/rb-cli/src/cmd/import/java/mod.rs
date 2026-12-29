//! `rulebearing import archunit` for Java: a build's `ArchUnit` tests as `rulebearing.yaml`.
//!
//! - Source: [design § Java adapter and frontend](../../../../../../docs/artifacts/design.md)
//! - Plan: [0006, Step 8](../../../../../../docs/plans/pending/0006-java-archunit.md#step-8-import-archunit-for-java-archunitproperties-the-freeze-store-6e)
//! - Decisions: [ADR-0041](../../../../../../docs/adr/0041-java-is-the-fourth-language.md),
//!   [ADR-0043](../../../../../../docs/adr/0043-archunit-vocabulary-in-the-graph-and-the-rules.md),
//!   [ADR-0087](../../../../../../docs/adr/0087-layers-by-name-and-a-graph-narrowed-by-type.md)
//! - Requirements: [FR-CLI-04](../../../../../../docs/prd.md#fr-cli-04),
//!   [FR-RULE-09](../../../../../../docs/prd.md#fr-rule-09)
//!
//! Java is parsed, never compiled or run.
//!
//! | Module | Does |
//! | --- | --- |
//! | [`source`] | parses a file and keeps what matters here |
//! | [`eval`] | resolves names, constants and helper methods |
//! | [`find`] | finds the rules and how each is run |
//! | [`extent`] | reads what a test imports |
//! | [`library`], [`words`] | say a rule in this repository's rule families and keys |
//! | [`freeze`] | reads `archunit.properties` and the store of frozen violations |

pub mod eval;
pub mod extent;
pub mod find;
pub mod freeze;
pub mod library;
pub mod source;
pub mod words;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use self::eval::{Program, Val};
use self::extent::{Extent, Tests, narrow};
use self::find::{Findings, Found, Query};
use self::freeze::{Properties, Store};
use self::library::{Made, Rule, Settings, rules};
use self::words::{Read, Refusal, not};
use super::ImportError;
use super::archunit::{kebab, unique_name};
use super::yaml::{Document, Item, Node};

/// What to import.
#[derive(Debug, Clone)]
pub struct Request {
    /// The directory of tests.
    pub dir: PathBuf,
    /// The directory as shown in comments.
    pub shown: String,
    /// More directories whose declarations resolve names.
    pub sources: Vec<PathBuf>,
    /// A saved cruise result whose types resolve names.
    pub graph: Option<PathBuf>,
    /// `archunit.properties`, instead of the one among the tests' resources.
    pub properties: Option<PathBuf>,
    /// The folder the configuration is written to: the paths in it are relative to that.
    pub written: PathBuf,
    /// The working directory.
    pub cwd: PathBuf,
}

/// The files that say a folder is a build or a module of one.
const BUILD_FILES: &[&str] = &[
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "settings.gradle",
    "settings.gradle.kts",
];

fn is_build(dir: &Path) -> bool {
    BUILD_FILES.iter().any(|f| dir.join(f).is_file())
}

/// Every Java file under `dir`, sorted, without hidden folders and a build's output.
pub fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        let build = is_build(&current);
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            // A link may lead back up.
            let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
            if is_dir {
                let output = build && matches!(name.as_str(), "target" | "build" | "out");
                if !name.starts_with('.') && name != "node_modules" && !output {
                    stack.push(path);
                }
            } else if path.extension().is_some_and(|e| e == "java") {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// A path relative to the working directory, with forward slashes: what is written down is the same
/// on every machine.
pub fn shown(path: &Path, cwd: &Path) -> String {
    if path.is_absolute() == cwd.is_absolute() {
        crate::cmd::docs::relative(cwd, path)
    } else {
        path.to_string_lossy().replace('\\', "/")
    }
}

/// The outermost folder of the build a directory is in, not leaving the git repository; the
/// directory itself when it is in none.
fn build_root(dir: &Path) -> PathBuf {
    let mut found = dir.to_path_buf();
    for candidate in dir.ancestors() {
        if is_build(candidate) {
            candidate.clone_into(&mut found);
        }
        if candidate.join(".git").exists() {
            break;
        }
    }
    found
}

/// The build module a source file or folder is in, and the resources beside its Java:
/// `app/src/test/java/…` is in `app`, beside `app/src/test/resources`.
fn module_of(path: &Path) -> Option<(PathBuf, PathBuf)> {
    let mut at = path;
    loop {
        let parent = at.parent()?;
        if at.file_name().is_some_and(|n| n == "java")
            && let Some(sets) = parent.parent()
            && sets.file_name().is_some_and(|n| n == "src")
        {
            return Some((sets.parent()?.to_path_buf(), parent.join("resources")));
        }
        at = parent;
    }
}

/// Imports the tests under the request's directory.
///
/// # Errors
/// [`ImportError`] when a file cannot be read or no Java file is found.
pub fn import(request: &Request) -> Result<Document, ImportError> {
    let tests: Vec<(PathBuf, String)> = walk(&request.dir)
        .into_iter()
        .map(|path| {
            let within = shown(&path, &request.dir);
            let name = if request.shown.is_empty() || request.shown == "." {
                within
            } else {
                format!("{}/{within}", request.shown.trim_end_matches('/'))
            };
            (path, name)
        })
        .collect();
    if tests.is_empty() {
        return Err(ImportError::Invalid(format!(
            "{} holds no .java file",
            request.shown
        )));
    }
    let mut roots = vec![build_root(&request.dir)];
    roots.extend(request.sources.iter().cloned());
    let known = match &request.graph {
        Some(graph) => super::graph_document(graph)?
            .code
            .iter()
            .flat_map(|c| c.types.iter())
            .map(|t| t.full_name.clone())
            .collect(),
        None => BTreeSet::new(),
    };
    let program = Program::read(&tests, &roots, known, &request.cwd)?;
    let module = module_of(&request.dir);
    let properties = match (&request.properties, &module) {
        (Some(given), _) => Some(given.clone()),
        (None, Some((_, resources))) => {
            Some(resources.join("archunit.properties")).filter(|p| p.is_file())
        }
        (None, None) => None,
    };
    let base = module.map_or_else(|| request.cwd.clone(), |(module, _)| module);
    let settings = match &properties {
        Some(path) => {
            let text = std::fs::read_to_string(path).map_err(|e| ImportError::Read {
                file: shown(path, &request.cwd),
                reason: e.to_string(),
            })?;
            Properties::parse(&text)
        }
        None => Properties::default(),
    };
    let locate = |file: &Val| located(&program, file, &base, request);
    let store = base.join(settings.store());
    let context = Settled {
        store: if settings.has_own_store() {
            None
        } else {
            Store::read(&store)
        },
        store_at: shown(&store, &request.cwd),
        properties_at: properties.map(|p| shown(&p, &request.cwd)),
        properties: settings,
        node_packages: request.cwd.join("package.json").is_file(),
    };
    Ok(document(
        &request.shown,
        &find::find(&program),
        &locate,
        context,
    ))
}

/// Where a diagram is, as the configuration names it.
fn located(program: &Program, file: &Val, base: &Path, request: &Request) -> Read<String> {
    let (tried, name) = match file {
        Val::Resource(class, name) => {
            let resources = program.path_of(class).and_then(module_of).map(|(_, r)| r);
            let Some(resources) = resources else {
                return not(format!(
                    "where `{name}` is among the resources is not known"
                ));
            };
            let place = match name.strip_prefix('/') {
                Some(from_root) => resources.join(from_root),
                None => resources
                    .join(eval::package(class).replace('.', "/"))
                    .join(name),
            };
            (vec![place], name)
        }
        Val::Str(name) => (vec![base.join(name), request.cwd.join(name)], name),
        other => return Err(words::refused(other)),
    };
    match tried.iter().find(|p| p.is_file()) {
        Some(found) => Ok(crate::cmd::docs::relative(&request.written, found)),
        None => not(format!("the diagram `{name}` is not here")),
    }
}

/// `archunit.properties` and the store.
#[derive(Debug, Default)]
struct Settled {
    properties: Properties,
    properties_at: Option<String>,
    store: Option<Store>,
    store_at: String,
    /// The repository also has Node packages.
    node_packages: bool,
}

/// How much of a test's own Java a refusal shows; the file and the line are beside it.
const SHOWN: usize = 100;

/// The rule families in the order they are written.
const FAMILIES: &[&str] = &["elements", "slices", "layers", "onion", "diagrams"];

/// What is written, gathered rule by rule.
#[derive(Default)]
struct Writing {
    names: BTreeSet<String>,
    items: BTreeMap<&'static str, Vec<Item>>,
    read: usize,
    enabled: usize,
    ignored: usize,
    custom: usize,
    known: Vec<Item>,
    frozen_lines: usize,
    /// Rules whose test reads other test classes than the configuration does.
    other_tests: Vec<String>,
}

/// What is read for all rules together, and what each class's rules are checked over.
struct Scopes {
    all: Extent,
    by_class: BTreeMap<String, Extent>,
}

impl Scopes {
    fn new(findings: &Findings) -> Self {
        let mut all = Extent::default();
        for rule in &findings.rules {
            if let Some(extent) = rule.extent.as_ref().or(findings.extents.get(&rule.class)) {
                all.join(extent);
            }
        }
        Self {
            all,
            by_class: findings.extents.clone(),
        }
    }

    fn of<'s>(&'s self, rule: &'s Found) -> Option<&'s Extent> {
        rule.extent
            .as_ref()
            .or_else(|| self.by_class.get(&rule.class))
    }

    /// `languages.java`, with what it cannot say.
    fn block(&self) -> (Option<Node>, Vec<String>) {
        let mut java = Vec::new();
        if !self.all.everything && !self.all.packages.is_empty() && self.all.classes.is_empty() {
            let packages: Vec<String> = self.all.packages.iter().cloned().collect();
            java.push(("packages", Node::strs(&packages)));
        }
        match self.all.tests {
            Some(Tests::Without) => java.push(("includeTests", Node::Bool(false))),
            Some(Tests::Only) => java.push(("includeTests", Node::str("only"))),
            Some(Tests::With) | None => {}
        }
        let block = (!java.is_empty()).then(|| Node::map(vec![("java", Node::map(java))]));
        (block, self.all.notes.iter().cloned().collect())
    }
}

/// The rule as comment lines: the selection, the condition from `should()`, then what runs it with
/// the file and line.
fn chain(found: &Found, included_by: Option<&BTreeSet<String>>) -> Vec<String> {
    let mut lines = match found.text.find(".should(") {
        Some(at) => vec![
            found.text[..at].to_owned(),
            format!("  {}", &found.text[at..]),
        ],
        None => vec![found.text.clone()],
    };
    let file = found.file.rsplit('/').next().unwrap_or(&found.file);
    lines.push(format!("  {}   [{file}:{}]", found.run, found.line));
    lines.extend(included_by.map(|by| {
        let by: Vec<&str> = by.iter().map(String::as_str).collect();
        format!("  taken in by {}", by.join(", "))
    }));
    lines
}

/// The name of a rule: what `.as(…)` calls it, else the field or method.
fn name_of(settings: &Settings, member: &str) -> String {
    let words = settings.name.as_deref().unwrap_or(member);
    let mut out = String::new();
    for c in kebab(words).chars() {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_matches('-');
    if out.is_empty() {
        kebab(member)
    } else {
        out.to_owned()
    }
}

/// Gives every selector its language. One inside a rule selects from every language of the run
/// unless it says so itself, and a package has no answer in some of them.
fn in_java(node: &mut Node) {
    match node {
        Node::Map(pairs) => {
            let kind = pairs.iter().position(|(k, _)| k == "kind");
            if let (Some(at), false) = (kind, pairs.iter().any(|(k, _)| k == "language")) {
                pairs.insert(at + 1, ("language".to_owned(), Node::str("java")));
            }
            for (_, value) in pairs {
                in_java(value);
            }
        }
        Node::List(items) => items.iter_mut().for_each(|item| in_java(&mut item.node)),
        Node::Str(_) | Node::Bool(_) | Node::Int(_) => {}
    }
}

/// Writes one rule.
fn write(
    writing: &mut Writing,
    found: &Found,
    rule: &Rule,
    comments: &[String],
    scopes: &Scopes,
    settled: &mut Settled,
) {
    writing.read += 1;
    let name = unique_name(&name_of(&rule.settings, &found.member), &mut writing.names);
    let mut comments = comments.to_vec();
    let mut node = vec![
        ("name".to_owned(), Node::str(&name)),
        (
            "comment".to_owned(),
            Node::str(format!("imported from {}:{}", found.file, found.line)),
        ),
    ];
    let mut family = "elements";
    let mut disabled = true;
    match &rule.made {
        Err(Refusal::Custom(java)) => {
            writing.custom += 1;
            let mut shown: String = java.chars().take(SHOWN).collect();
            if shown.len() < java.len() {
                shown.push('…');
            }
            comments.push(format!("stays in ArchUnit: the test's own Java, `{shown}`"));
        }
        Err(Refusal::Not(why)) => comments.push(format!("not imported: {why}")),
        Ok(made) => {
            family = made.family;
            let extent = scopes.of(found);
            node.extend(besides(&rule.settings, made, &settled.properties));
            // These are written by package, which another language of the repository may not have.
            if matches!(family, "layers" | "onion") {
                node.push(("language".to_owned(), Node::str("java")));
            }
            node.extend(scoped(made, extent, scopes, &mut comments));
            for (_, value) in &mut node {
                in_java(value);
            }
            if let Some(why) = found.refused {
                comments.push(format!("not imported: {why}"));
            } else if found.ignored {
                writing.ignored += 1;
                comments.push("ignored upstream".to_owned());
            } else {
                disabled = false;
                writing.enabled += 1;
                if !narrows(family) && extent.and_then(|e| e.tests) != scopes.all.tests {
                    writing.other_tests.push(name.clone());
                }
            }
            if rule.settings.frozen {
                if rule.settings.own_store {
                    comments.push(OWN_STORE.to_owned());
                } else {
                    freeze(
                        writing,
                        &name,
                        made,
                        found,
                        settled,
                        (&mut comments, disabled),
                    );
                }
            }
        }
    }
    writing.items.entry(family).or_default().push(Item {
        comments,
        node: Node::Map(node),
        disabled,
    });
}

/// `because`, `priority` and `allowEmpty`, where the family has the key.
fn besides(settings: &Settings, made: &Made, properties: &Properties) -> Vec<(String, Node)> {
    let mut out = Vec::new();
    if made.family == "elements" && !settings.because.is_empty() {
        out.push((
            "because".to_owned(),
            Node::str(settings.because.join(", because ")),
        ));
    }
    if let Some(priority) = &settings.priority {
        out.push(("priority".to_owned(), Node::str(priority)));
    }
    if settings.allow_empty.unwrap_or(!properties.fails_on_empty()) {
        // An onion that may be empty is one whose rings may be.
        let key = if made.family == "onion" {
            "optional"
        } else {
            "allowEmpty"
        };
        if !made.body.iter().any(|(k, _)| k == key) {
            out.push((key.to_owned(), Node::Bool(true)));
        }
    }
    out
}

/// Whether a rule of the family can say itself which of the run's types it judges.
fn narrows(family: &str) -> bool {
    matches!(family, "elements" | "diagrams")
}

/// The keys of a rule, over what its test imports.
fn scoped(
    made: &Made,
    extent: Option<&Extent>,
    scopes: &Scopes,
    comments: &mut Vec<String>,
) -> Vec<(String, Node)> {
    let body = made.body.clone();
    let Some((extent, imported)) = extent.and_then(|e| Some((e, e.within(&scopes.all)?))) else {
        return body;
    };
    if narrows(made.family) {
        return narrow(body, &imported);
    }
    if !extent.packages.is_empty() && extent.packages != scopes.all.packages {
        let packages: Vec<&str> = extent.packages.iter().map(String::as_str).collect();
        comments.push(format!(
            "the test imports {} only; this rule reads every package the build has",
            packages.join(", ")
        ));
    }
    body
}

/// What is said of a rule whose frozen violations only the project's own Java can read.
const OWN_STORE: &str = "frozen in a store of the project's own, which is not read";

/// The violations a frozen rule keeps.
fn freeze(
    writing: &mut Writing,
    name: &str,
    made: &Made,
    found: &Found,
    settled: &mut Settled,
    (comments, disabled): (&mut Vec<String>, bool),
) {
    let lines = match &mut settled.store {
        None => {
            comments.push(if settled.properties.has_own_store() {
                OWN_STORE.to_owned()
            } else {
                format!("frozen, but {} holds no store", settled.store_at)
            });
            return;
        }
        Some(store) => {
            let Some(lines) = store.take(&freeze::description(&found.value)) else {
                comments.push("frozen, but the store has no rule of this description".to_owned());
                return;
            };
            lines
        }
    };
    let read = freeze::frozen(name, made, &lines);
    comments.push(format!(
        "frozen with {} violations: {} are {} entries of options.knownViolations",
        lines.len(),
        read.lines,
        read.entries.len()
    ));
    comments.extend(read.unread.iter().map(|l| format!("  not read: {l}")));
    writing.frozen_lines += lines.len();
    if !disabled {
        writing.known.extend(read.entries);
    }
}

/// A test that checks no rule, as an entry that stays in `ArchUnit`.
fn query(writing: &mut Writing, query: &Query) {
    let file = query.file.rsplit('/').next().unwrap_or(&query.file);
    let name = unique_name(&kebab(&query.member), &mut writing.names);
    writing.items.entry("elements").or_default().push(Item {
        comments: vec![
            format!("{}()   [{file}:{}]", query.member, query.line),
            "stays in ArchUnit: the test checks the architecture in Java, not with a rule".into(),
        ],
        node: Node::map(vec![
            ("name", Node::str(name)),
            (
                "comment",
                Node::str(format!("imported from {}:{}", query.file, query.line)),
            ),
        ]),
        disabled: true,
    });
}

/// Writes what was found.
fn document(
    dir: &str,
    findings: &Findings,
    locate: library::Locate<'_>,
    mut settled: Settled,
) -> Document {
    let scopes = Scopes::new(findings);
    let mut writing = Writing::default();
    let mut queries = findings.queries.iter().peekable();
    for found in &findings.rules {
        while let Some(before) = queries.next_if(|q| q.file == found.file && q.line < found.line) {
            query(&mut writing, before);
        }
        let comments = chain(found, findings.included_by.get(&found.class));
        for rule in rules(&found.value, locate) {
            write(&mut writing, found, &rule, &comments, &scopes, &mut settled);
        }
    }
    queries.for_each(|q| query(&mut writing, q));
    let (languages, notes) = scopes.block();
    let header = header(dir, &writing, findings.queries.len(), &notes, &settled);
    let mut body = vec![("$schema".to_owned(), Node::str(super::SCHEMA))];
    body.extend(languages.map(|l| ("languages".to_owned(), l)));
    let mut options = Vec::new();
    if settled.node_packages {
        // A run reads every language it finds; no architecture test is about what npm installs.
        options.push((
            "exclude",
            Node::map(vec![("path", Node::str("(^|/)node_modules/"))]),
        ));
    }
    if !writing.known.is_empty() {
        let known = std::mem::take(&mut writing.known);
        options.push(("knownViolations", Node::List(known)));
    }
    if !options.is_empty() {
        body.push(("options".to_owned(), Node::map(options)));
    }
    let families = FAMILIES
        .iter()
        .filter_map(|f| Some(((*f).to_owned(), Node::List(writing.items.remove(f)?))))
        .collect();
    body.push(("rules".to_owned(), Node::Map(families)));
    Document {
        header,
        body,
        key_comments: Vec::new(),
    }
}

fn header(
    dir: &str,
    writing: &Writing,
    queries: usize,
    notes: &[String],
    settled: &Settled,
) -> Vec<String> {
    let mut out = vec![
        format!("Imported from {dir} by `rulebearing import archunit`."),
        "Each rule is preceded by the Java it came from; a rule that cannot be translated is kept, commented out, with the reason.".to_owned(),
        format!(
            "{} rules read: {} imported, {} commented out ({} for the test's own Java, {} ignored upstream).",
            writing.read,
            writing.enabled,
            writing.read - writing.enabled,
            writing.custom,
            writing.ignored
        ),
    ];
    if queries > 0 {
        out.push(format!(
            "{queries} tests check no rule (they check the architecture in Java) and stay, commented out."
        ));
    }
    if writing.frozen_lines > 0 {
        out.push(format!(
            "{} frozen violations read from {}. An exception names a class or a member, so it covers every violation of the rule by it, where ArchUnit freezes each line.",
            writing.frozen_lines, settled.store_at
        ));
    }
    if let Some(store) = &settled.store {
        out.extend(
            store
                .left()
                .iter()
                .map(|d| format!("The store also has a rule not found here: {d}")),
        );
    }
    out.extend(notes.iter().cloned());
    if !writing.other_tests.is_empty() {
        out.push(format!(
            "Some tests leave test classes out and some do not; here all rules read the same classes, which is not what these rules' tests do: {}.",
            writing.other_tests.join(", ")
        ));
    }
    let unread = settled.properties.without_equivalent();
    if let (Some(at), false) = (&settled.properties_at, unread.is_empty()) {
        out.push(format!(
            "No equivalent for these settings of {at}: {}",
            unread.join(", ")
        ));
    }
    out
}
