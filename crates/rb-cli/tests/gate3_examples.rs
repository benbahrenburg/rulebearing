//! Conformance gate 3, end to end: `ArchUnit`'s example rules, written as rules of this
//! repository in `conformance/archunit/examples/*.yaml` and run by the binary over the example
//! classes, find what `ArchUnit` finds.
//!
//! - Plan: [0006, Step 7](../../../docs/plans/pending/0006-java-archunit.md#step-7-gate-3-harness-and-porting-to-completion-6d)
//! - Decision: [ADR-0009](../../../docs/adr/0009-conformance-suites-as-specification.md)
//! - Requirement: [NFR-CONF-04](../../../docs/prd.md#nfr-conf-04)
//!
//! `examples/expected.json` is what `ArchUnit` 1.5.1 found while its own integration test, which
//! fails on any violation it does not expect, passed (`conformance/archunit/tools/examples.py`).
//! The same is asked of the rules `import archunit` makes of those tests as `ArchUnit` ships them,
//! in `examples/tests/`: every one is imported and finds the same, or is refused with its reason
//! ([Step 8](../../../docs/plans/pending/0006-java-archunit.md#step-8-import-archunit-for-java-archunitproperties-the-freeze-store-6e)).
//!
//! An element or diagram rule is compared by the objects that violate it; a layer, onion or slice
//! rule by the dependencies, from class to class.
#![cfg(feature = "extract-java")]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Pair = (String, String);

const CONFIGURATIONS: [&str; 5] = ["cycles", "layers", "modules", "onion", "shopping"];

/// The tests whose rules `rulebearing:java-coding-rules` has under other names.
const IN_THE_PRESET: &[(&str, &[&str])] = &[
    (
        "CodingRulesTest.classes_should_not_access_standard_streams_defined_by_hand",
        &["no-standard-streams"],
    ),
    (
        "CodingRulesTest.classes_should_not_access_standard_streams_from_library",
        &["no-standard-streams"],
    ),
    (
        "CodingRulesTest.classes_should_not_throw_generic_exceptions",
        &["no-generic-exceptions"],
    ),
    (
        "CodingRulesTest.classes_should_not_use_field_injection",
        &["no-field-injection"],
    ),
    (
        "CodingRulesTest.classes_should_not_use_java_util_logging",
        &["no-java-util-logging"],
    ),
    (
        "CodingRulesTest.classes_should_not_use_jodatime",
        &["no-jodatime"],
    ),
    (
        "CodingRulesTest.no_classes_should_access_standard_streams_or_throw_generic_exceptions",
        &["no-standard-streams", "no-generic-exceptions"],
    ),
    (
        "DependencyRulesTest.no_accesses_to_upper_package",
        &["no-classes-should-depend-upper-packages"],
    ),
];

/// The tests with no rule here, and why.
const WITHOUT_A_RULE: &[(&str, &str)] = &[
    (
        "SecurityTest.only_security_infrastructure_should_use_java_security_on_whole_classpath",
        "it checks the JDK's own 11,000 classes; the test beside it asks the same of the example",
    ),
    (
        "SessionBeanRulesTest.business_interface_implementations_should_be_unique",
        "custom-predicate: which interface a bean's annotation value names is compared in Java",
    ),
    (
        "SessionBeanRulesTest.stateless_session_beans_should_not_have_state",
        "custom-predicate: whether the class that writes a field is the one that has it",
    ),
];

/// What `ArchUnit` finds and no rule here does, and why.
const NOT_FOUND: &[(&str, &str, &str)] = &[
    (
        "FrozenRulesTest.no_classes_should_depend_on_service",
        "com.tngtech.archunit.example.layers.service.ServiceType",
        "an enum does not depend on itself for having an array of its own constants",
    ),
    (
        "NamingConventionTest.controllers_should_be_suffixed",
        "com.tngtech.archunit.example.layers.controller.one.UseCaseOneThreeController$1",
        "the lookup table javac makes for a switch over an enum is no class (ADR-0043, item 6)",
    ),
];

/// The tests `import archunit` leaves in `ArchUnit`, and a part of the reason it writes.
const REFUSED: &[(&str, &str)] = &[
    (
        "CyclicDependencyRulesTest.no_cycles_in_freely_customized_slices",
        "no rule key says `assignedFrom`",
    ),
    (
        "ModulesTest.modules_should_respect_their_declared_dependencies__use_annotation_API",
        "the test's own Java",
    ),
    (
        "ModulesTest.modules_should_respect_their_declared_dependencies__use_generic_API",
        "the test's own Java",
    ),
    (
        "ModulesTest.modules_should_respect_their_declared_dependencies__use_root_class_API",
        "the test's own Java",
    ),
    (
        "OnionArchitectureTest.onion_architecture_defined_by_annotations",
        "a layer is given by packages here, not by a predicate",
    ),
    (
        "SecurityTest.only_security_infrastructure_should_use_java_security",
        "the JDK's own classes",
    ),
    (
        "SecurityTest.only_security_infrastructure_should_use_java_security_on_whole_classpath",
        "the JDK's own classes",
    ),
    (
        "SessionBeanRulesTest.business_interface_implementations_should_be_unique",
        "the test's own Java",
    ),
    (
        "SessionBeanRulesTest.stateless_session_beans_should_not_have_state",
        "no rule key says `is`",
    ),
    (
        "SlicesIsolationTest.specific_controllers_should_only_use_their_own_slice",
        "which slices take part is said by `where`",
    ),
    (
        "ThirdPartyRulesTest.third_party_class_should_only_be_instantiated_via_workaround",
        "no rule key says `originOwner`",
    ),
];

/// How the objects a rule finds are to be read against what `ArchUnit` reports.
enum Compared {
    /// The objects that violate the rule.
    Objects,
    /// The classes the reported dependencies start at.
    Origins,
    /// The classes the reported dependencies end at.
    Targets,
}

/// The rules that are about the other end of a dependency than upstream's, or about one end of it.
fn compared(test: &str) -> Compared {
    match test {
        // The JDK's class is selected upstream, the class that uses it here.
        "SecurityTest.only_security_infrastructure_should_use_java_security" => Compared::Origins,
        // An architecture upstream, whose violations are dependencies; a rule for each ring here.
        "OnionArchitectureTest.onion_architecture_defined_by_annotations" => Compared::Targets,
        _ => Compared::Objects,
    }
}

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/archunit/examples")
}

/// Every violation of one configuration, by the rule's name without the part a shorthand adds.
fn run(configuration: &Path) -> Result<BTreeMap<String, Vec<Value>>> {
    let output = Command::new(env!("CARGO_BIN_EXE_rulebearing"))
        .args(["cruise", "--no-cache", "--no-progress", "-T", "json"])
        .arg("--config")
        .arg(configuration)
        .arg(".")
        .current_dir(examples())
        .output()?;
    let said = String::from_utf8_lossy(&output.stderr);
    let shown = configuration.display();
    assert!(output.status.success(), "{shown}: {said}");
    assert_eq!(said, "", "{shown}: no warning");
    let document: Value = serde_json::from_slice(&output.stdout)?;
    let mut found: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for violation in list(&document["summary"]["violations"]) {
        let name = text(&violation["rule"]["name"]);
        let name = name.split(':').next().unwrap_or(name);
        found
            .entry(name.to_owned())
            .or_default()
            .push(violation.clone());
    }
    Ok(found)
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

/// A type of the example by its source file: `layers/src/com/x/Foo.java` holds `com.x.Foo`.
fn class_of(path: &str) -> String {
    let path = path.split_once("/src/").map_or(path, |(_, rest)| rest);
    path.trim_end_matches(".java").replace('/', ".")
}

/// The class a nested one is in, whose name the source file has.
fn outermost(class: &str) -> String {
    class.split('$').next().unwrap_or(class).to_owned()
}

/// What upstream found, for one test.
struct Expected {
    objects: BTreeSet<String>,
    dependencies: BTreeSet<Pair>,
}

fn expected() -> Result<BTreeMap<String, Expected>> {
    let document: Value =
        serde_json::from_str(&std::fs::read_to_string(examples().join("expected.json"))?)?;
    let tests = document["tests"].as_object().ok_or("no tests")?;
    Ok(tests
        .iter()
        .map(|(test, found)| {
            let objects = list(&found["objects"]).iter().map(|o| text(o).to_owned());
            let dependencies = list(&found["dependencies"])
                .iter()
                .map(|d| (text(&d[0]).to_owned(), text(&d[1]).to_owned()));
            let found = Expected {
                objects: objects.collect(),
                dependencies: dependencies.collect(),
            };
            (test.clone(), found)
        })
        .collect())
}

/// What differs between upstream's violations and the ones found here.
fn difference(test: &str, want: &Expected, found: &[Value]) -> Option<String> {
    let of = |sort: &'static str| found.iter().filter(move |v| v["type"] == sort);
    if of("element").count() == found.len() {
        let ours: BTreeSet<String> = found.iter().map(|v| text(&v["to"]).to_owned()).collect();
        let ends = |end: fn(&Pair) -> &String| want.dependencies.iter().map(end).cloned().collect();
        let mut theirs: BTreeSet<String> = match compared(test) {
            Compared::Objects => want.objects.clone(),
            Compared::Origins => ends(|pair| &pair.0),
            Compared::Targets => ends(|pair| &pair.1),
        };
        for (_, object, why) in NOT_FOUND.iter().filter(|n| n.0 == test) {
            assert!(theirs.remove(*object), "{test}: {object} is found: {why}");
        }
        return (ours != theirs).then(|| format!("{ours:#?}\nwhere ArchUnit finds {theirs:#?}"));
    }
    let slices: BTreeSet<Pair> = of("slice")
        .flat_map(|v| list(&v["via"]))
        .filter_map(|step| text(&step["name"]).split_once(" -> "))
        .map(|(from, to)| (from.to_owned(), to.to_owned()))
        .collect();
    let (ours, theirs) = if of("slice").count() == found.len() {
        (slices, want.dependencies.clone())
    } else {
        let files =
            of("dependency").map(|v| (class_of(text(&v["from"])), class_of(text(&v["to"]))));
        let theirs = want.dependencies.iter();
        (
            files.collect(),
            theirs.map(|(a, b)| (outermost(a), outermost(b))).collect(),
        )
    };
    (ours != theirs).then(|| format!("{ours:#?}\nwhere ArchUnit finds {theirs:#?}"))
}

#[test]
fn the_example_rules_find_what_archunit_finds() -> Result<()> {
    let mut found = BTreeMap::new();
    for configuration in CONFIGURATIONS {
        found.extend(run(Path::new(&format!("{configuration}.yaml")))?);
    }
    let mut differences = Vec::new();
    let mut judged = 0;
    for (test, want) in expected()? {
        if WITHOUT_A_RULE.iter().any(|(without, _)| *without == test) {
            continue;
        }
        judged += 1;
        let method = test.split_once('.').map_or(test.as_str(), |(_, m)| m);
        let preset = IN_THE_PRESET.iter().find(|(t, _)| *t == test);
        let names = preset.map_or_else(|| vec![method], |(_, rules)| rules.to_vec());
        let ours: Vec<Value> = names
            .iter()
            .filter_map(|name| found.get(*name))
            .flatten()
            .cloned()
            .collect();
        if method == "no_new_classes_should_implement_SomeBusinessInterface" {
            // Upstream reports the number; here each counted class is reported.
            assert_eq!(want.objects.len(), 0);
            assert_eq!(ours.len(), 2, "two classes where one is allowed");
            continue;
        }
        assert!(!ours.is_empty(), "{test} finds nothing");
        if let Some(difference) = difference(&test, &want, &ours) {
            differences.push(format!("{test} finds {difference}"));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n\n"));
    assert_eq!(judged, 72, "of 75 example tests");
    println!("gate3 examples: {judged} of 75 rules find what ArchUnit finds");
    Ok(())
}

/// A rule the importer wrote: its name, and why it is commented out if it is.
struct Imported {
    name: String,
    refused: Option<String>,
}

/// The method of an example test a line of its source is in.
fn method_at(file: &str, line: usize) -> Result<String> {
    let source = std::fs::read_to_string(examples().join(file))?;
    let before: Vec<&str> = source.lines().take(line).collect();
    let method = before
        .iter()
        .rev()
        .find_map(|l| l.trim().strip_prefix("public void ")?.split('(').next())
        .ok_or_else(|| format!("{file}:{line} is in no test method"))?;
    let class = Path::new(file).file_stem().ok_or("no file name")?;
    Ok(format!("{}.{method}", class.to_string_lossy()))
}

/// What the importer wrote, by the test method each rule says it came from.
fn imported(yaml: &str) -> Result<BTreeMap<String, Vec<Imported>>> {
    let mut out: BTreeMap<String, Vec<Imported>> = BTreeMap::new();
    let mut said = "";
    let mut lines = yaml.lines().peekable();
    while let Some(line) = lines.next() {
        let text = line.trim_start();
        let bare = text.trim_start_matches("# ");
        let Some(name) = bare.strip_prefix("- name: ") else {
            said = text;
            continue;
        };
        // A layer is named inside its rule.
        if !line.starts_with("    - ") && !line.starts_with("    # - ") {
            continue;
        }
        let from = lines.peek().and_then(|l| {
            let at = l.split_once("comment: \"imported from ")?.1;
            at.trim_end_matches('"').rsplit_once(':')
        });
        let (file, line) = from.ok_or_else(|| format!("{name} does not say where it is from"))?;
        out.entry(method_at(file, line.parse()?)?)
            .or_default()
            .push(Imported {
                name: name.to_owned(),
                refused: (bare != text).then(|| said.to_owned()),
            });
    }
    Ok(out)
}

/// Imports `ArchUnit`'s example tests into `folder`, and returns what was written.
fn import(folder: &Path) -> Result<String> {
    let written = folder.join("imported.yaml");
    let output = Command::new(env!("CARGO_BIN_EXE_rulebearing"))
        .args(["import", "archunit", "tests/src/test/java"])
        .args(["--sources", ".", "--out"])
        .arg(&written)
        .current_dir(examples())
        .output()?;
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    Ok(std::fs::read_to_string(written)?)
}

#[test]
fn the_imported_example_tests_find_what_archunit_finds() -> Result<()> {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("archunit-examples");
    std::fs::create_dir_all(&folder)?;
    let yaml = import(&folder)?;
    assert_eq!(import(&folder)?, yaml, "an import is the same twice");
    let configuration = folder.join("run.yaml");
    std::fs::write(
        &configuration,
        "extends: ./imported.yaml
languages:
  java:
    classes: [api/classes, layers/classes, cycles/classes, onion/classes, shopping/classes]
    sourceRoots: [api/src, layers/src, cycles/src, onion/src, shopping/src]
    mavenRepository: none
    gradleCache: none
",
    )?;
    let found = run(&configuration)?;
    let rules = imported(&yaml)?;
    let mut differences = Vec::new();
    let mut frozen: Vec<(String, Vec<String>)> = Vec::new();
    let mut judged = 0;
    for (test, want) in expected()? {
        let ours = rules.get(&test).ok_or_else(|| format!("{test} is lost"))?;
        if let Some((_, why)) = REFUSED.iter().find(|(refused, _)| *refused == test) {
            for rule in ours {
                let said = rule.refused.as_deref().unwrap_or("nothing");
                assert!(said.contains(why), "{test} is refused with: {said}");
            }
            continue;
        }
        judged += 1;
        for rule in ours {
            assert_eq!(rule.refused, None, "{test} is refused");
        }
        let violations: Vec<Value> = ours
            .iter()
            .filter_map(|rule| found.get(&rule.name))
            .flatten()
            .cloned()
            .collect();
        if test.starts_with("RestrictNumberOfClasses") {
            assert_eq!(violations.len(), 2, "two classes where one is allowed");
            continue;
        }
        assert!(!violations.is_empty(), "{test} finds nothing");
        if let Some(difference) = difference(&test, &want, &violations) {
            differences.push(format!("{test} finds {difference}"));
        }
        let (kept, new): (Vec<&Value>, Vec<&Value>) = violations
            .iter()
            .partition(|v| v["rule"]["severity"] == "ignore");
        if !kept.is_empty() {
            frozen.push((
                test,
                new.iter().map(|v| text(&v["to"]).to_owned()).collect(),
            ));
        }
    }
    // The store has no line of `OtherJpa` for this rule: it is new to `ArchUnit` as well.
    let new = "com.tngtech.archunit.example.layers.persistence.second.dao.jpa.OtherJpa";
    assert_eq!(
        frozen,
        [
            (
                "FrozenRulesTest.no_classes_should_depend_on_service".to_owned(),
                vec![new.to_owned()]
            ),
            (
                "FrozenRulesTest.no_classes_should_use_the_EntityManager".to_owned(),
                Vec::new()
            ),
        ]
    );
    assert!(differences.is_empty(), "{}", differences.join("\n\n"));
    assert_eq!(judged, 75 - REFUSED.len(), "of 75 example tests");
    println!("gate3 examples: {judged} of 75 imported tests find what ArchUnit finds");
    Ok(())
}
