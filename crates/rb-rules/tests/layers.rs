//! Named layers and onions over the Java fixture: what each constraint, `considering`,
//! `ignoreDependency`, `complete` and an empty layer report.
//!
//! - Plan: [0006, Step 6](../../../docs/plans/pending/0006-java-archunit.md#step-6-layered-onion-modules-plantuml-considering-the-coding-rules-preset-6c)
//! - Decision: [ADR-0087](../../../docs/adr/0087-layers-by-name-and-a-graph-narrowed-by-type.md)
//! - Requirement: [FR-RULE-12](../../../docs/prd.md#fr-rule-12)
//!
//! `crates/rb-extract-java/tests/fixtures/shop.expected.json` has the packages `com.shop.core`,
//! `com.shop.web` (which uses `core` and the jar `com.vendor:kit`) and `com.shop.plain`, which
//! nothing uses.

use std::path::Path;

use rb_config::CompatMode;
use rb_config::load::from_canonical;
use rb_model::GraphDocument;
use rb_rules::evaluate::{EvalOptions, Evaluation, evaluate};
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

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

fn run(family: &str, entry: &Value) -> Result<Evaluation> {
    let mut map = serde_json::Map::new();
    map.insert(family.into(), json!([entry]));
    let config = from_canonical(map, CompatMode::Native)?;
    Ok(evaluate(shop()?, &config, &EvalOptions::default())?)
}

/// `(rule, file name of from, to)` of every violation, once each.
fn found(evaluation: &Evaluation) -> Vec<(String, String, String)> {
    let short = |s: &str| s.rsplit('/').next().unwrap_or(s).to_owned();
    let mut all: Vec<_> = evaluation
        .violations()
        .iter()
        .map(|v| (v.rule.name.clone(), short(&v.from), short(&v.to)))
        .collect();
    all.sort();
    all.dedup();
    all
}

fn vacuous(evaluation: &Evaluation) -> Vec<(String, String)> {
    evaluation
        .vacuous
        .iter()
        .map(|v| (v.name.clone(), v.side.clone()))
        .collect()
}

fn triple(rule: &str, from: &str, to: &str) -> (String, String, String) {
    (rule.to_owned(), from.to_owned(), to.to_owned())
}

/// `web` and `core`, with `constraint` on one of them.
fn layers(on: &str, constraint: &(&str, Value), extra: &Value) -> Value {
    let layer = |name: &str| {
        let mut layer = json!({ "name": name, "package": format!("com.shop.{name}..") });
        if name == on {
            layer[constraint.0] = constraint.1.clone();
        }
        layer
    };
    let mut entry = json!({ "name": "shop", "layers": [layer("web"), layer("core")] });
    for (key, value) in extra.as_object().into_iter().flatten() {
        entry[key] = value.clone();
    }
    entry
}

#[test]
fn a_layer_may_be_accessed_only_by_those_it_names() -> Result<()> {
    let open = run(
        "layers",
        &layers(
            "core",
            &("mayOnlyBeAccessedByLayers", json!(["web"])),
            &json!({}),
        ),
    )?;
    assert_eq!(found(&open), []);
    assert_eq!(vacuous(&open), []);
    let closed = run(
        "layers",
        &layers(
            "core",
            &("mayNotBeAccessedByAnyLayer", json!(true)),
            &json!({}),
        ),
    )?;
    let rule = "shop:core-accessed-by-web";
    assert_eq!(
        found(&closed),
        [
            "Audited",
            "Entity",
            "Money",
            "Order",
            "Repository",
            "Status"
        ]
        .map(|to| triple(rule, "OrderService.java", &format!("{to}.java")))
    );
    Ok(())
}

#[test]
fn a_layer_may_access_only_those_it_names() -> Result<()> {
    let into_layers = |extra: Value| {
        run(
            "layers",
            &layers("web", &("mayOnlyAccessLayers", json!(["core"])), &extra),
        )
    };
    assert_eq!(found(&into_layers(json!({}))?), []);
    // With every dependency judged, the JDK and the jars are no layer it may use.
    let all = found(&into_layers(json!({ "considering": "all" }))?);
    let targets: Vec<&str> = all
        .iter()
        .filter(|(rule, from, _)| rule == "shop:web-accesses-others" && from == "OrderService.java")
        .map(|(_, _, to)| to.as_str())
        .collect();
    assert_eq!(
        targets,
        [
            "com.vendor:kit",
            "java.io",
            "java.lang",
            "java.util",
            "java.util.function",
            "org.absent"
        ]
    );
    // With two packages considered, only what is in one of them is.
    let some =
        into_layers(json!({ "considering": { "packages": ["com.shop..", "com.vendor.."] } }))?;
    assert_eq!(
        found(&some),
        [triple(
            "shop:web-accesses-others",
            "OrderService.java",
            "com.vendor:kit"
        )]
    );
    Ok(())
}

#[test]
fn code_in_no_layer_counts_only_when_considered() -> Result<()> {
    let entry = |considering: Value| {
        json!({ "name": "shop", "considering": considering, "layers": [
            { "name": "core", "packages": "^com\\.shop\\.core$", "mayNotBeAccessedByAnyLayer": true }
        ] })
    };
    // `web` is in no layer here.
    assert_eq!(found(&run("layers", &entry(json!("layers")))?), []);
    let all = found(&run("layers", &entry(json!("all")))?);
    assert_eq!(all.len(), 6);
    assert!(
        all.iter()
            .all(|(rule, _, _)| rule == "shop:core-accessed-by-others")
    );
    Ok(())
}

#[test]
fn ignored_dependencies_between_types_take_their_edges_with_them() -> Result<()> {
    let ignoring = |entries: Value| {
        run(
            "layers",
            &layers(
                "core",
                &("mayNotBeAccessedByAnyLayer", json!(true)),
                &json!({ "ignoreDependency": entries }),
            ),
        )
    };
    let targets = |evaluation: &Evaluation| -> Vec<String> {
        found(evaluation).into_iter().map(|(_, _, to)| to).collect()
    };
    let service = "^com\\.shop\\.web\\.OrderService$";
    // Nothing else in the file uses `Repository`.
    let one = ignoring(json!([{ "from": service, "to": "\\.Repository$" }]))?;
    assert_eq!(
        targets(&one),
        [
            "Audited.java",
            "Entity.java",
            "Money.java",
            "Order.java",
            "Status.java"
        ]
    );
    // An anonymous class in the same file uses `Money` too, so the edge stays.
    let half = ignoring(json!([{ "from": service, "to": "\\.Money$" }]))?;
    assert!(targets(&half).contains(&"Money.java".to_owned()));
    let both = ignoring(
        json!([{ "from": "^com\\.shop\\.web\\.OrderService(\\$|$)", "to": "\\.Money$" }]),
    )?;
    assert!(!targets(&both).contains(&"Money.java".to_owned()));
    // An exception that matches nothing is reported.
    let stale = ignoring(json!([{ "to": "\\.Money$" }, { "to": "\\.Gone2$" }]))?;
    assert_eq!(
        vacuous(&stale),
        [(
            "shop:core-accessed-by-web".to_owned(),
            "graph.ignoreTypes[1]".to_owned()
        )]
    );
    Ok(())
}

#[test]
fn an_empty_layer_is_vacuous_unless_it_is_optional() -> Result<()> {
    let entry = |optional: bool, closed: bool| {
        json!({ "name": "shop", "layers": [
            { "name": "core", "package": "com.shop.core..", "mayNotBeAccessedByAnyLayer": closed },
            { "name": "jobs", "package": "com.shop.jobs..", "optional": optional }
        ] })
    };
    let side = |rule: &str, side: &str| (rule.to_owned(), side.to_owned());
    assert_eq!(
        vacuous(&run("layers", &entry(false, true))?),
        [side("shop:core-accessed-by-jobs", "from")]
    );
    // No constraint selects either layer, so a rule of its own asks for each.
    assert_eq!(
        vacuous(&run("layers", &entry(false, false))?),
        [side("shop:jobs-is-not-empty", "select")]
    );
    for closed in [true, false] {
        assert_eq!(vacuous(&run("layers", &entry(true, closed))?), []);
    }
    Ok(())
}

#[test]
fn a_complete_architecture_holds_every_type() -> Result<()> {
    let entry = |ignoring: Option<Value>| {
        let mut entry = layers(
            "core",
            &("mayOnlyBeAccessedByLayers", json!(["web"])),
            &json!({ "complete": true }),
        );
        if let Some(ignoring) = ignoring {
            entry["completeIgnoring"] = ignoring;
        }
        entry
    };
    let outside = found(&run("layers", &entry(None))?);
    let rule = "shop:every-type-is-in-a-layer";
    assert_eq!(
        outside,
        [
            triple(rule, "Plain.java", "com.shop.plain.Plain"),
            triple(rule, "Plain.java", "com.shop.plain.Plain$1")
        ]
    );
    assert_eq!(found(&run("layers", &entry(Some(json!("..plain.."))))?), []);
    Ok(())
}

#[test]
fn layers_by_path_need_no_code_layer() -> Result<()> {
    let evaluation = run(
        "layers",
        &json!({ "name": "shop", "complete": true, "completeIgnoring": ["^plain/", "^[^/]+$"],
            "ignoreDependency": [{ "to": "/Money\\.java$" }],
            "layers": [
                { "name": "web", "path": "^web/" },
                { "name": "core", "path": "^core/", "mayNotBeAccessedByAnyLayer": true }
        ] }),
    )?;
    assert_eq!(vacuous(&evaluation), []);
    assert_eq!(
        found(&evaluation),
        ["Audited", "Entity", "Order", "Repository", "Status"].map(|to| triple(
            "shop:core-accessed-by-web",
            "OrderService.java",
            &format!("{to}.java")
        ))
    );
    Ok(())
}

#[test]
fn an_onion_points_inwards() -> Result<()> {
    let entry = |models: &str, services: &str| json!({ "name": "shop", "considering": "layers", "domainModels": models, "applicationServices": services });
    let good = run("onion", &entry("^com\\.shop\\.core$", "^com\\.shop\\.web$"))?;
    assert_eq!((found(&good), vacuous(&good)), (vec![], vec![]));
    let bad = run("onion", &entry("^com\\.shop\\.web$", "^com\\.shop\\.core$"))?;
    let rules: Vec<String> = found(&bad).into_iter().map(|(rule, _, _)| rule).collect();
    assert_eq!(rules.len(), 6);
    assert!(
        rules
            .iter()
            .all(|r| r == "shop:applicationServices-accessed-by-domainModels")
    );
    // By package identifier, the same.
    let identified = json!({ "name": "shop", "considering": "layers", "domainModels": { "package": "com.shop.web.." }, "applicationServices": { "package": ["..core"] } });
    assert_eq!(found(&run("onion", &identified)?), found(&bad));
    // Two adapters may not use each other, and by default nor may code in no ring.
    let adapters = run(
        "onion",
        &json!({ "name": "shop", "adapters": { "rest": "^com\\.shop\\.web$", "store": "^com\\.shop\\.core$" } }),
    )?;
    assert!(
        found(&adapters)
            .iter()
            .all(|(rule, _, _)| rule == "shop:adapter-store-accessed-by-adapter-rest")
    );
    assert_eq!(found(&adapters).len(), 6);
    let lone = run(
        "onion",
        &json!({ "name": "shop", "domainModels": "^com\\.shop\\.core$", "adapters": { "store": "^com\\.shop\\.plain$" } }),
    )?;
    assert_eq!(found(&lone).len(), 6);
    assert!(
        found(&lone)
            .iter()
            .all(|(rule, _, _)| rule == "shop:domainModels-accessed-by-others")
    );
    Ok(())
}
