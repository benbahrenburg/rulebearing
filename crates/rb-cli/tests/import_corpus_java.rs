//! `import archunit` for Java against the gate 3 corpus: the Java that `ArchUnit`'s own tests
//! build a rule with imports to the rule gate 3 has for it, or is refused with a reason.
//!
//! - Plan: [0006, Step 8](../../../docs/plans/pending/0006-java-archunit.md#step-8-import-archunit-for-java-archunitproperties-the-freeze-store-6e)
//! - Decision: [ADR-0009](../../../docs/adr/0009-conformance-suites-as-specification.md) (the
//!   upstream suites are the specification)
//! - Requirement: [FR-CLI-04](../../../docs/prd.md#fr-cli-04)
//!
//! A case of `conformance/archunit/ported/` holds the description `ArchUnit` gives its rule, not
//! the Java. The Java is in the sources beside the fixtures: this reads every chain in them, a
//! test's parameters taken from its `@MethodSource`, and joins the two by the description the
//! importer works out for a chain, which is the one it finds a frozen rule in the store by. A
//! rule whose Java is not found that way is counted, not passed over in silence.
use std::collections::BTreeMap;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::rc::Rc;

mod element_form;

use element_form::{normal, normal_selector};
use rb_cli::cmd::import::java::eval::{Program, Scope, Val};
use rb_cli::cmd::import::java::source::{Expr, Method, SourceFile, Stmt, parse};
use rb_cli::cmd::import::java::{freeze, library, walk, words};
use rb_cli::cmd::import::yaml::Node;
use serde_json::{Value, json};

/// The rules read today (a ratchet).
const FLOOR: usize = 1063;

/// What the test's own condition is called when only what a rule selects is tested.
const STANDS_FOR_NOTHING: &[&str] = &["ignored", "conditiontext"];

/// What one description may say and the other leave out: `ArchUnit` words the same predicate in
/// more than one way, and calls some classes by their simple names.
const WORDING: &[&str] = &[
    "equivalent to ",
    "equal to ",
    "get name is ",
    "get raw type is ",
    "one parameter of type ",
];

/// A description without quotes, brackets, packages and [`WORDING`].
fn letters(text: &str) -> String {
    let mut words: Vec<&str> = Vec::new();
    let text = WORDING
        .iter()
        .fold(text.to_owned(), |text, w| text.replace(w, ""));
    for word in text.split([' ', '(', ')', '[', ']', '\'', ',']) {
        let package = word.starts_with("com.tngtech.") || word.starts_with("java.");
        let start = if package {
            word.find(|c: char| c.is_ascii_uppercase()).unwrap_or(0)
        } else {
            0
        };
        let named = &word[start..];
        words.push(named.rsplit_once('$').map_or(named, |(_, last)| last));
    }
    words
        .concat()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_lowercase()
}

/// Every chain of the sources, by the test class it is in.
struct Chains<'p> {
    program: &'p Program,
    found: BTreeMap<(String, String), Vec<Val>>,
    class: String,
}

impl Chains<'_> {
    fn keep(&mut self, value: Val) {
        let key = letters(&freeze::description(&value));
        self.found
            .entry((self.class.clone(), key))
            .or_default()
            .push(value);
    }

    fn body(&mut self, scope: &mut Scope, body: &[Stmt]) {
        for statement in body {
            match statement {
                Stmt::Set(name, value, _) => {
                    self.expression(scope, value);
                    scope.bind(name, self.program.eval(scope, value));
                }
                Stmt::Return(value, _) | Stmt::Run(value, _, _) => self.expression(scope, value),
                Stmt::Control => {}
            }
        }
    }

    fn expression(&mut self, scope: &Scope, value: &Expr) {
        match value {
            Expr::Call(on, _, arguments) => {
                let own = self.program.eval(scope, value);
                if own.links().len() > 1 {
                    self.keep(own);
                }
                for part in on.as_deref().into_iter().chain(arguments) {
                    self.expression(scope, part);
                }
            }
            Expr::Member(on, _) => self.expression(scope, on),
            Expr::New(_, parts) | Expr::List(parts) => {
                for part in parts {
                    self.expression(scope, part);
                }
            }
            Expr::Lambda(body, _) => self.body(&mut scope.clone(), body),
            _ => {}
        }
    }

    /// The arguments a test is run with, one list for each run.
    fn runs(&self, scope: &Scope, method: &Method) -> Vec<Vec<Val>> {
        let source = method.annotations.iter().find(|a| a.name == "MethodSource");
        let Some(source) = source else {
            return vec![Vec::new()];
        };
        let name = match source.argument("value") {
            Some(Expr::Str(name)) => name.as_str(),
            _ => &method.name,
        };
        let Some((owner, provider)) = self.program.method(scope, name, 0) else {
            return vec![Vec::new()];
        };
        let given = self.program.method_value(&owner, &provider);
        words::flat(&[given])
            .into_iter()
            .map(|run| match run {
                Val::Call(None, name, arguments) if name == "arguments" || name == "$" => arguments,
                one => vec![one],
            })
            .collect()
    }
}

/// Reads every chain of the fixtures' sources.
fn chains(program: &Program, sources: &[Rc<SourceFile>]) -> BTreeMap<(String, String), Vec<Val>> {
    let mut chains = Chains {
        program,
        found: BTreeMap::new(),
        class: String::new(),
    };
    for file in sources {
        for at in 0..file.types.len() {
            let scope = Scope::new(Rc::clone(file), at);
            let decl = scope.decl().clone();
            let outer = decl.name.split('$').next().unwrap_or_default();
            outer
                .rsplit('.')
                .next()
                .unwrap_or_default()
                .clone_into(&mut chains.class);
            for field in &decl.fields {
                chains.expression(&scope, &field.value);
            }
            for method in &decl.methods {
                for arguments in chains.runs(&scope, method) {
                    let mut inner = Program::bound(&scope, method, arguments);
                    chains.body(&mut inner, &method.body);
                }
            }
        }
    }
    chains.found
}

/// A family's rules of a chain, each `(family, body)`, or the first refusal.
fn imported(chain: &Val) -> words::Read<Vec<library::Made>> {
    let locate = |_: &Val| words::not("the diagram is written when the test runs");
    library::rules(chain, &locate)
        .into_iter()
        .map(|r| r.made)
        .collect()
}

fn element(rule: &Value) -> Result<rb_config::elements::ElementRule, Box<dyn Error>> {
    let mut rule = rule.clone();
    rule["name"] = json!("case");
    let mut parsed = rb_config::elements::parse_elements(&json!([rule]))?;
    Ok(parsed.remove(0))
}

/// Whether an imported element rule is the ported one; of a rule that only selects, whether it
/// selects the same.
fn same(ported: &Value, made: &library::Made, selects: bool) -> Result<bool, Box<dyn Error>> {
    let mine = element(&Node::Map(made.body.clone()).to_json())?;
    let theirs = element(ported)?;
    if mine.select.languages != [rb_model::Language::Java] {
        return Ok(false);
    }
    // The ported cases run over a graph of Java alone.
    let mut select = mine.select.clone();
    select.languages.clone_from(&theirs.select.languages);
    Ok(normal_selector(&select) == normal_selector(&theirs.select)
        && (selects || normal(&mine.should) == normal(&theirs.should)))
}

#[test]
fn every_archunit_chain_the_importer_reads_is_its_ported_rule() -> Result<(), Box<dyn Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/archunit");
    let mut sources = Vec::new();
    for path in walk(&root.join("fixtures/src")) {
        let text = std::fs::read_to_string(&path)?;
        sources.push(Rc::new(parse(&text, &path.to_string_lossy())?));
    }
    let program = Program::from_files(sources.clone());
    let found = chains(&program, &sources);
    let mut suites: Vec<PathBuf> = std::fs::read_dir(root.join("ported"))?
        .flatten()
        .map(|e| e.path())
        .collect();
    suites.sort();
    let (mut cases, mut read, mut absent) = (0, 0, 0);
    let mut wrong = Vec::new();
    for file in suites {
        let suite: Value = rb_config::yaml::from_str(&std::fs::read_to_string(&file)?)?;
        let class = file.file_stem().unwrap_or_default().to_string_lossy();
        for case in suite["cases"].as_array().into_iter().flatten() {
            if case["family"].is_string() || case["rule"]["preset"].is_string() {
                continue;
            }
            cases += 1;
            let said = case["archunit"].as_str().unwrap_or_default();
            let bare = letters(said);
            let selects = STANDS_FOR_NOTHING
                .iter()
                .find_map(|stub| bare.strip_suffix(&format!("should{stub}")));
            let key = (class.to_string(), selects.unwrap_or(&bare).to_owned());
            let Some(chain) = found.get(&key).and_then(|c| c.first()) else {
                absent += 1;
                continue;
            };
            let chain = match selects {
                Some(_) => ["should", "bePublic"]
                    .iter()
                    .fold(chain.clone(), |on, name| {
                        Val::Call(Some(Box::new(on)), (*name).to_owned(), Vec::new())
                    }),
                None => chain.clone(),
            };
            match imported(&chain) {
                Ok(made) => match made.as_slice() {
                    [one] if same(&case["rule"], one, selects.is_some())? => read += 1,
                    other => wrong.push(format!(
                        "{class}: {said}\n  imported {other:?}\n  ported   {}",
                        case["rule"]
                    )),
                },
                Err(why) => wrong.push(format!("{class}: {said}\n  refused: {why:?}")),
            }
        }
    }
    println!(
        "ArchUnit corpus: {cases} element rules, {read} imported to their ported rule, {absent} whose Java is not found by its description"
    );
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // What is read today; it may only rise.
    assert!(read >= FLOOR, "{read} imported, below the floor {FLOOR}");
    Ok(())
}
