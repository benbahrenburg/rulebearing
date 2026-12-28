//! Conformance gate 3: every ported `ArchUnit` 1.5.1 test case, evaluated by the element engine
//! over the graph of the classes the case imports, must reproduce the verdict `ArchUnit` gives.
//!
//! - Source: [design § Conformance gate 2](../../../docs/artifacts/design.md#conformance-gate-2-archunitnets-test-assemblies-validate-the-element-rules)
//!   (the same method, over `ArchUnit`'s own tests)
//! - Decision: [ADR-0009](../../../docs/adr/0009-conformance-suites-as-specification.md) (the
//!   upstream suite is the specification; the unported count only falls)
//! - Plan: [plan 0006, Step 7](../../../docs/plans/pending/0006-java-archunit.md#step-7-gate-3-harness-and-porting-to-completion-6d)
//! - Requirements: [NFR-CONF-04](../../../docs/prd.md#nfr-conf-04), [FR-RULE-11](../../../docs/prd.md#fr-rule-11)
//!
//! Cases live in `conformance/archunit/ported/<TestClass>.yaml`, written by
//! `conformance/archunit/tools/port_archunit.py` from what `ArchUnit`'s own test suite evaluates
//! (`conformance/archunit/tools/recorder`): each `ArchRule` as `ArchUnit` describes it, the classes
//! it was checked against, and the objects that satisfied and violated it. A case expects those two
//! sets (`pass`, `fail`), or only the objects a predicate chose (`selected`) when the upstream test
//! gives the rule a condition of its own that says nothing.
//!
//! The tests of `ArchUnit`'s library name their rule family (`layers`, `onion`, `slices`,
//! `diagrams`) and expect what that family finds: the dependencies between classes, the classes in
//! no layer and the layers that are empty; the pairs of slices, the knots of slices in a cycle or
//! the slices themselves. A layer rule judges files, so a pair of classes is read as the pair of
//! their files. A rule given as `{ preset: <name> }` is the one of that name in
//! `rulebearing:java-coding-rules`.
//!
//! `ArchUnit` imports the few classes a test names and resolves the others from the class path: it
//! knows what they are and not what they use. A case's graph is the same: the rows of every type,
//! and the uses of the case's `architecture` only. The graphs are `conformance/archunit/graphs/`:
//! `archunit.json` over the fixture classes, `jdk.json` over the JDK types the tests name.
//! `RB_GATE2_REPORT=1` writes the differing cases to `<temp>/rb-gate3-failures.txt`.

mod gate2_common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use gate2_common::strings;
use rb_config::CompatMode;
use rb_config::load::from_canonical;
use rb_model::GraphDocument;
use rb_rules::elements::{Architecture, evaluate};
use rb_rules::evaluate::EvalOptions;
use serde_json::{Value, json};

/// Every type and member of the fixture graphs, and which type each member belongs to.
struct Fixtures {
    document: GraphDocument,
    /// The graph without the JDK's own, which a layer rule sees as it sees any library: a module
    /// for each package.
    classes: GraphDocument,
    owner: BTreeMap<String, String>,
    /// The rules of `rulebearing:java-coding-rules`, by name.
    preset: BTreeMap<String, Value>,
}

/// The layer an expanded rule found empty, from the rule's name and the side that matched nothing.
fn empty_layer(rule: &str, side: &str) -> String {
    let rule = rule.split_once(':').map_or(rule, |(_, rest)| rest);
    let (from, to) = if let Some((to, from)) = rule.split_once("-accessed-by-") {
        (from, to)
    } else if let Some(ends) = rule.split_once("-accesses-") {
        ends
    } else {
        let layer = rule.strip_suffix("-is-not-empty").unwrap_or(rule);
        (layer, layer)
    };
    if side == "to" { to } else { from }.to_owned()
}

/// `want` and `got` when they differ.
fn differs<T: std::fmt::Debug + Ord>(
    what: &str,
    want: &BTreeSet<T>,
    got: &BTreeSet<T>,
) -> Option<String> {
    (want != got).then(|| {
        format!(
            "{what} missing {:?} extra {:?}",
            want.difference(got).collect::<Vec<_>>(),
            got.difference(want).collect::<Vec<_>>()
        )
    })
}

/// A list of lists of strings.
fn lists(value: Option<&Value>) -> BTreeSet<Vec<String>> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| serde_json::from_value(v.clone()).ok())
        .collect()
}

/// What a slice rule found against the case.
fn check_slices(architecture: &Architecture<'_>, rule: &Value, expect: &Value) -> Option<String> {
    let rules = match rb_config::elements::parse_slices(&json!([rule])) {
        Ok(rules) => rules,
        Err(e) => return Some(format!("the rule does not parse: {e}")),
    };
    let outcome = match rb_rules::slices::evaluate(architecture, &rules[0]) {
        Ok(outcome) => outcome,
        Err(e) => return Some(e.to_string()),
    };
    if expect.get("vacuous").is_some() {
        return (!outcome.vacuous).then(|| format!("not vacuous: {:?}", outcome.slices.keys()));
    }
    if !outcome.unmatched.is_empty() || outcome.vacuous {
        return Some(format!("matches nothing: {:?}", outcome.unmatched));
    }
    let slice_of: BTreeMap<&str, &str> = outcome
        .slices
        .iter()
        .flat_map(|(slice, types)| types.iter().map(move |t| (t.as_str(), slice.as_str())))
        .collect();
    let edges = || outcome.failures.iter().flat_map(|f| &f.edges);
    let (key, got): (&str, BTreeSet<Vec<String>>) = if expect.get("slices").is_some() {
        let got: BTreeSet<String> = outcome.slices.keys().cloned().collect();
        return differs("slices", &strings(expect.get("slices")), &got);
    } else if expect.get("cyclic").is_some() {
        let knots = outcome.failures.iter().map(|f| f.slices.clone());
        ("cyclic", knots.collect())
    } else if expect.get("pairs").is_some() {
        let name = |t: &str| slice_of.get(t).copied().unwrap_or(t).to_owned();
        let pairs = edges().map(|(a, b)| vec![name(a), name(b)]);
        ("pairs", pairs.collect())
    } else {
        let pairs = edges().map(|(a, b)| vec![a.clone(), b.clone()]);
        ("dependencies", pairs.collect())
    };
    differs(key, &lists(expect.get(key)), &got)
}

impl Fixtures {
    fn load() -> Result<Self, Box<dyn std::error::Error>> {
        let document = gate2_common::architecture_document(
            &gate2_common::suite_root("archunit"),
            &["archunit".to_owned(), "jdk".to_owned()],
        )?;
        let classes = gate2_common::architecture_document(
            &gate2_common::suite_root("archunit"),
            &["archunit".to_owned()],
        )?;
        let owner = document
            .code
            .iter()
            .flat_map(|code| &code.members)
            .filter_map(|m| Some((m.full_name.clone()?, m.declaring_type.clone())))
            .collect();
        let preset = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../presets/rulebearing/java-coding-rules.yaml");
        let preset: Value = rb_config::yaml::from_str(&std::fs::read_to_string(preset)?)?;
        let preset = preset["rules"]["elements"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|rule| Some((rule["name"].as_str()?.to_owned(), rule.clone())))
            .collect();
        Ok(Self {
            document,
            classes,
            owner,
            preset,
        })
    }

    /// The type an object is or belongs to.
    fn owner<'s>(&'s self, object: &'s str) -> &'s str {
        self.owner.get(object).map_or(object, String::as_str)
    }

    /// `document` as `ArchUnit` sees it after importing `classes`.
    fn importing(&self, document: &GraphDocument, classes: &[String]) -> GraphDocument {
        let imported: BTreeSet<&str> = classes.iter().map(String::as_str).collect();
        let mut document = document.clone();
        let files: BTreeSet<String> = document
            .code
            .iter()
            .flat_map(|code| &code.types)
            .filter(|t| imported.contains(t.full_name.as_str()))
            .filter_map(|t| t.location.file.clone())
            .collect();
        for module in &mut document.modules {
            if !files.contains(&module.source) {
                module.dependencies.clear();
            }
        }
        if let Some(code) = &mut document.code {
            for t in &mut code.types {
                if !imported.contains(t.full_name.as_str()) {
                    t.dependencies.clear();
                    t.referenced = Some(true);
                }
            }
            for m in &mut code.members {
                if !imported.contains(m.declaring_type.as_str()) {
                    m.dependencies.clear();
                }
            }
            code.calls
                .retain(|c| imported.contains(self.owner(&c.from)));
            code.accesses
                .retain(|a| imported.contains(self.owner(&a.from)));
        }
        document
    }

    /// What the rules a `layers` or `onion` entry stands for found against the case.
    fn check_layers(&self, family: &str, case: &Value) -> Result<Option<String>, String> {
        let mut entry = case["rule"].clone();
        entry["name"] = json!("architecture");
        let mut map = serde_json::Map::new();
        map.insert(family.into(), json!([entry]));
        let config = from_canonical(map, CompatMode::Native).map_err(|e| e.to_string())?;
        let imported: Vec<String> = strings(case.get("architecture")).into_iter().collect();
        let document = self.importing(&self.classes, &imported);
        let evaluation = rb_rules::evaluate::evaluate(document, &config, &EvalOptions::default())
            .map_err(|e| e.to_string())?;
        let modules: BTreeMap<&str, &str> = self
            .classes
            .code
            .iter()
            .flat_map(|code| &code.types)
            .filter_map(|t| Some((t.full_name.as_str(), t.location.file.as_deref()?)))
            .collect();
        let module_of = |t: &String| {
            let package = t
                .rsplit_once('.')
                .map_or(t.as_str(), |(package, _)| package);
            modules
                .get(t.as_str())
                .copied()
                .unwrap_or(package)
                .to_owned()
        };
        let expect = &case["expect"];
        let want = lists(expect.get("dependencies"))
            .into_iter()
            .map(|pair| pair.iter().map(module_of).collect())
            .collect();
        let (outside, between): (Vec<_>, Vec<_>) = evaluation
            .violations()
            .iter()
            .partition(|v| v.rule.name.ends_with(":every-type-is-in-a-layer"));
        let got = between
            .iter()
            .map(|v| vec![v.from.clone(), v.to.clone()])
            .collect();
        let outside = outside.iter().map(|v| v.to.clone()).collect();
        let empty = evaluation
            .vacuous
            .iter()
            .map(|v| empty_layer(&v.name, &v.side))
            .collect();
        let found: Vec<String> = [
            differs("dependencies", &want, &got),
            differs("outside", &strings(expect.get("outside")), &outside),
            differs("empty", &strings(expect.get("empty")), &empty),
        ]
        .into_iter()
        .flatten()
        .collect();
        Ok((!found.is_empty()).then(|| found.join("; ")))
    }

    /// One case's verdict against its expectation: `None` when they agree.
    fn check(&self, architecture: &Architecture<'_>, id: &str, case: &Value) -> Option<String> {
        let mut rule = case.get("rule").cloned().unwrap_or(Value::Null);
        if let Some(named) = rule.get("preset").and_then(Value::as_str) {
            rule = self.preset.get(named).cloned().unwrap_or(Value::Null);
        }
        if let Value::Object(map) = &mut rule {
            map.insert("name".into(), json!(id));
        }
        let family = case.get("family").and_then(Value::as_str);
        let rules = match family {
            Some(family @ ("layers" | "onion")) => {
                let found = self.check_layers(family, case).unwrap_or_else(Some);
                return found.map(|found| format!("{id}: {found}"));
            }
            Some("slices") => {
                let found = check_slices(architecture, &rule, &case["expect"]);
                return found.map(|found| format!("{id}: {found}"));
            }
            Some("diagrams") => rb_config::elements::parse_diagrams(&json!([rule])).map(|rules| {
                rules
                    .iter()
                    .map(rb_config::elements::DiagramRule::as_element_rule)
                    .collect()
            }),
            _ => rb_config::elements::parse_elements(&json!([rule])),
        };
        let rules: Vec<_> = match rules {
            Ok(rules) => rules,
            Err(e) => return Some(format!("{id}: the rule does not parse: {e}")),
        };
        let mut outcome = evaluate(architecture, &rules[0]);
        let mut expect = case.get("expect").cloned().unwrap_or(Value::Null);
        let selected = expect.get("selected").cloned();
        if let Ok(outcome) = &mut outcome {
            let imported = strings(case.get("architecture"));
            outcome
                .results
                .retain(|r| imported.contains(self.owner(&r.object)));
            if selected.is_some() {
                outcome.results.iter_mut().for_each(|r| r.passed = true);
            }
        }
        if let Some(selected) = selected {
            expect = json!({ "pass": selected, "fail": [] });
        }
        gate2_common::check_element(id, outcome, &expect)
    }
}

#[test]
fn every_ported_archunit_case_reproduces_upstream() -> Result<(), Box<dyn std::error::Error>> {
    let fixtures = Fixtures::load()?;
    let run = gate2_common::run_suite(
        &gate2_common::suite_root("archunit"),
        |classes| Ok(fixtures.importing(&fixtures.document, classes)),
        |architecture, id, case| fixtures.check(architecture, id, case),
    )?;
    gate2_common::report("gate3", "gate3-archunit", "rb-gate3-failures.txt", &run)
}
