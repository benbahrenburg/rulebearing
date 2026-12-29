//! Diagram rules as `ArchUnit` judges them: stereotypes as package identifiers, `considering`
//! and `ignoreDependencies`, over the Java fixture and two .NET types.
//!
//! - Plan: [0006, Step 6](../../../docs/plans/pending/0006-java-archunit.md#step-6-layered-onion-modules-plantuml-considering-the-coding-rules-preset-6c)
//! - Decision: [ADR-0087](../../../docs/adr/0087-layers-by-name-and-a-graph-narrowed-by-type.md)
//! - Requirement: [FR-RULE-05](../../../docs/prd.md#fr-rule-05)
//!
//! In `crates/rb-extract-java/tests/fixtures/shop.expected.json`, `com.shop.web` uses
//! `com.shop.core`, and `com.shop.plain` uses itself and the JDK only.

use std::collections::BTreeSet;
use std::path::Path;

use rb_config::CompatMode;
use rb_config::load::from_canonical;
use rb_model::{CodeLayer, ElementDependency, GraphDocument, Language, Location, TypeElement};
use rb_rules::evaluate::{EvalOptions, Evaluation, evaluate};
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const DOWN: &str = "[Web] <<..web..>>\n[Core] <<..core..>>\n[Web] --> [Core]\n";
const UP: &str = "[Web] <<..web..>>\n[Core] <<..core..>>\n[Core] --> [Web]\n";

fn shop() -> Result<GraphDocument> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../rb-extract-java/tests/fixtures/shop.expected.json");
    let value: Value = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    Ok(GraphDocument {
        modules: serde_json::from_value(value["modules"].clone())?,
        code: serde_json::from_value(value["code"].clone())?,
        ..GraphDocument::default()
    })
}

/// `App.Web.Page` on `App.Core.Order` and `Lib.Tool`, in .NET.
fn dotnet() -> GraphDocument {
    let place = || Location::in_file(Language::Dotnet, Some("a.cs".to_owned()));
    let mut page = TypeElement::new("App.Web.Page", "Page", "class", place());
    page.namespace = Some("App.Web".into());
    page.dependencies = ["App.Core.Order", "Lib.Tool"]
        .map(|target| ElementDependency {
            target: target.into(),
            kind: "field".into(),
            member: None,
            line: None,
            form: None,
        })
        .to_vec();
    let mut order = TypeElement::new("App.Core.Order", "Order", "class", place());
    order.namespace = Some("App.Core".into());
    GraphDocument {
        code: Some(CodeLayer {
            types: vec![page, order],
            ..CodeLayer::default()
        }),
        ..GraphDocument::default()
    }
}

fn run(document: GraphDocument, name: &str, diagram: &str, extra: &Value) -> Result<Evaluation> {
    let folder = std::env::temp_dir().join(format!("rb-diagrams-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    std::fs::write(
        folder.join("d.puml"),
        format!("@startuml\n{diagram}@enduml\n"),
    )?;
    let mut rule = json!({ "name": "drawn", "select": { "kind": "type" }, "adhereTo": "d.puml" });
    for (key, value) in extra.as_object().into_iter().flatten() {
        rule[key] = value.clone();
    }
    let mut map = serde_json::Map::new();
    map.insert("diagrams".into(), json!([rule]));
    let mut config = from_canonical(map, CompatMode::Native)?;
    config.files = vec![folder.join("rulebearing.yaml")];
    let evaluation = evaluate(document, &config, &EvalOptions::default());
    std::fs::remove_dir_all(&folder)?;
    Ok(evaluation?)
}

fn error(document: GraphDocument, name: &str, diagram: &str, extra: &Value) -> String {
    run(document, name, diagram, extra)
        .err()
        .map_or_else(String::new, |e| e.to_string())
}

/// The packages of the types that do not adhere.
fn packages(evaluation: &Evaluation) -> BTreeSet<String> {
    failing(evaluation)
        .iter()
        .filter_map(|n| Some(n.rsplit_once('.')?.0.to_owned()))
        .collect()
}

fn failing(evaluation: &Evaluation) -> BTreeSet<String> {
    evaluation
        .violations()
        .iter()
        .map(|v| v.to.clone())
        .collect()
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

#[test]
fn a_java_stereotype_is_a_package_identifier() -> Result<()> {
    assert_eq!(packages(&run(shop()?, "down", DOWN, &json!({}))?), set(&[]));
    let up = run(shop()?, "up", UP, &json!({}))?;
    assert_eq!(packages(&up), set(&["com.shop.web"]));
    // `OrderServiceTest` uses `web` only.
    assert!(!failing(&up).contains("com.shop.web.OrderServiceTest"));
    let written = run(shop()?, "written", UP, &json!({ "considering": "diagram" }))?;
    assert_eq!(failing(&written), failing(&up), "what Java has without it");
    Ok(())
}

#[test]
fn considering_says_which_dependencies_need_a_component() -> Result<()> {
    let all = run(shop()?, "all", DOWN, &json!({ "considering": "all" }))?;
    assert_eq!(
        packages(&all),
        set(&["com.shop.core", "com.shop.plain", "com.shop.web"]),
        "`java.lang.Object` is in no component"
    );
    let own = run(
        shop()?,
        "own",
        DOWN,
        &json!({ "considering": { "packages": ["com.shop.."] } }),
    )?;
    assert_eq!(
        packages(&own),
        set(&["com.shop.plain"]),
        "it is in no component"
    );
    let excepted = run(
        shop()?,
        "excepted",
        DOWN,
        &json!({ "considering": "all", "ignoreDependencies": [
            { "to": ["^java\\.", "^com\\.vendor\\.", "^org\\.absent\\."] }, { "from": "^com\\.shop\\.plain\\." } ] }),
    )?;
    assert_eq!(failing(&excepted), set(&[]));
    assert!(excepted.vacuous.is_empty());
    Ok(())
}

#[test]
fn an_exception_that_excuses_nothing_is_vacuous() -> Result<()> {
    let extra = |allow: bool| json!({ "ignoreDependencies": [{ "to": "^java\\." }, { "to": "^gone$" }], "allowEmpty": allow });
    let sides =
        |e: &Evaluation| -> Vec<String> { e.vacuous.iter().map(|v| v.side.clone()).collect() };
    let stale = run(shop()?, "stale", DOWN, &extra(false))?;
    assert_eq!(sides(&stale), ["ignoreDependencies[1]"]);
    let allowed = run(shop()?, "allowed", DOWN, &extra(true))?;
    assert_eq!(sides(&allowed), Vec::<String>::new());
    Ok(())
}

#[test]
fn a_type_in_two_components_is_a_violation_as_in_archunit() -> Result<()> {
    let twice =
        "[Web] <<..web..>>\n[Core] <<..core..>>\n[Again] <<com.shop.core>>\n[Web] --> [Core]\n";
    let found = run(shop()?, "twice", twice, &json!({}))?;
    // `web` uses `core`, which its own component points to; `core` is ambiguous.
    assert_eq!(packages(&found), set(&["com.shop.core"]));

    let diagram =
        "[Web] <<App\\.Web>>\n[Pages] <<App\\.W.*>>\n[Core] <<App\\.Core>>\n[Web] --> [Core]\n";
    let thrown = error(dotnet(), "thrown", diagram, &json!({}));
    assert!(
        thrown.contains("ComponentIntersectionException"),
        "{thrown}"
    );
    let judged = run(
        dotnet(),
        "judged",
        diagram,
        &json!({ "considering": "diagram" }),
    )?;
    assert_eq!(failing(&judged), set(&["App.Web.Page"]));
    Ok(())
}

#[test]
fn a_dotnet_diagram_keeps_archunitnet_s_reading() -> Result<()> {
    let diagram = "[Web] <<App\\.Web>>\n[Core] <<App\\.Core>>\n[Web] --> [Core]\n";
    assert_eq!(
        failing(&run(dotnet(), "net", diagram, &json!({}))?),
        set(&[])
    );
    let all = run(
        dotnet(),
        "net-all",
        diagram,
        &json!({ "considering": "all" }),
    )?;
    assert_eq!(failing(&all), set(&["App.Web.Page"]), "`Lib.Tool`");
    let excused = json!({ "considering": "all", "ignoreDependencies": [{ "to": "^Lib\\." }] });
    assert_eq!(
        failing(&run(dotnet(), "net-but", diagram, &excused)?),
        set(&[])
    );
    let core_only = "[Core] <<App\\.Core>>\n";
    let thrown = error(dotnet(), "net-none", core_only, &json!({}));
    assert!(thrown.contains("InvalidOperationException"), "{thrown}");
    let judged = run(
        dotnet(),
        "net-out",
        core_only,
        &json!({ "considering": "diagram" }),
    )?;
    assert_eq!(failing(&judged), set(&["App.Web.Page"]));
    // The regular expressions of a .NET diagram are not read as package identifiers because
    // Java types are in the run too.
    let mut both = shop()?;
    if let (Some(code), Some(more)) = (both.code.as_mut(), dotnet().code) {
        code.types.extend(more.types);
    }
    let selected = json!({ "select": { "kind": "type", "language": "dotnet" } });
    assert_eq!(failing(&run(both, "both", diagram, &selected)?), set(&[]));
    Ok(())
}

#[test]
fn a_diagram_that_says_nothing_is_an_error() -> Result<()> {
    let bad = error(shop()?, "bad", "[A] <<a...b>>\n", &json!({}));
    assert!(
        bad.contains("IllegalDiagramException: Stereotype 'a...b'"),
        "{bad}"
    );
    // A rule that judges no type reads its diagram all the same.
    let unread = json!({ "select": { "kind": "type", "where": { "haveName": "Gone" } }, "allowEmpty": true });
    let bad = error(shop()?, "bad-unread", "[A] <<a...b>>\n", &unread);
    assert!(bad.contains("Stereotype 'a...b'"), "{bad}");
    let none = error(shop()?, "none", "", &json!({}));
    assert!(none.contains("No components defined"), "{none}");
    Ok(())
}
