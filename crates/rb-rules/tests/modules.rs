//! Slices as `ArchUnit` makes and judges them: package identifiers, `definedBy`, `naming`,
//! allowed dependencies and exposed types, over the Java fixture.
//!
//! - Plan: [0006, Step 6](../../../docs/plans/pending/0006-java-archunit.md#step-6-layered-onion-modules-plantuml-considering-the-coding-rules-preset-6c)
//! - Decision: [ADR-0087](../../../docs/adr/0087-layers-by-name-and-a-graph-narrowed-by-type.md)
//! - Requirement: [FR-RULE-12](../../../docs/prd.md#fr-rule-12)
//!
//! In `crates/rb-extract-java/tests/fixtures/shop.expected.json`, `com.shop.web` uses
//! `com.shop.core` and the jar's `com.vendor`; `com.shop.plain` uses neither. `Audited` (in
//! `core`) and `OrderService` (in `web`) carry `com.vendor.Component`.

use std::path::Path;

use rb_config::CompatMode;
use rb_config::load::from_canonical;
use rb_model::{GraphDocument, NamedArgument};
use rb_rules::evaluate::{EvalOptions, Evaluation, evaluate};
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const COMPONENT: &str = "com.vendor.Component";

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

/// The fixture with `values` for the element `name` of `Component` on `target`.
fn annotate(document: &mut GraphDocument, target: &str, name: &str, values: &[&str]) {
    let Some(code) = document.code.as_mut() else {
        return;
    };
    for attribute in &mut code.attributes {
        if attribute.target == target && attribute.attribute_type == COMPONENT {
            attribute.named_arguments.retain(|a| a.name != name);
            attribute
                .named_arguments
                .extend(values.iter().map(|value| NamedArgument {
                    name: name.to_owned(),
                    value: (*value).to_owned(),
                }));
        }
    }
}

fn run_on(document: GraphDocument, rule: &Value) -> Result<Evaluation> {
    let mut rule = rule.clone();
    rule["name"] = json!("m");
    let mut map = serde_json::Map::new();
    map.insert("slices".into(), json!([rule]));
    let config = from_canonical(map, CompatMode::Native)?;
    Ok(evaluate(document, &config, &EvalOptions::default())?)
}

fn run(rule: &Value) -> Result<Evaluation> {
    run_on(shop()?, rule)
}

/// Why the rule could not be evaluated, or parsed.
fn refused(document: GraphDocument, rule: &Value) -> String {
    run_on(document, rule)
        .err()
        .map_or_else(String::new, |e| e.to_string())
}

/// `(from, to, how many dependencies)` of every violation.
fn found(evaluation: &Evaluation) -> Vec<(String, String, usize)> {
    evaluation
        .violations()
        .iter()
        .map(|v| {
            (
                v.from.clone(),
                v.to.clone(),
                v.via.as_ref().map_or(0, Vec::len),
            )
        })
        .collect()
}

fn pairs(evaluation: &Evaluation) -> Vec<(String, String)> {
    found(evaluation)
        .into_iter()
        .map(|(a, b, _)| (a, b))
        .collect()
}

fn pair(from: &str, to: &str) -> (String, String) {
    (from.to_owned(), to.to_owned())
}

fn vacuous(evaluation: &Evaluation) -> Vec<String> {
    evaluation.vacuous.iter().map(|v| v.side.clone()).collect()
}

#[test]
fn a_java_pattern_is_a_package_identifier() -> Result<()> {
    let apart = |matching: &str, naming: Option<&str>| {
        let mut rule = json!({ "matching": matching, "should": "notDependOnEachOther" });
        if let Some(naming) = naming {
            rule["naming"] = json!(naming);
        }
        run(&rule).map(|e| pairs(&e))
    };
    assert_eq!(apart("com.shop.(*)", None)?, [pair("web", "core")]);
    assert_eq!(apart("..shop.(*)..", None)?, [pair("web", "core")]);
    assert_eq!(
        apart("com.(*).(*)", None)?,
        [pair("shop:web", "shop:core")],
        "every group is part of the slice"
    );
    assert_eq!(
        apart("com.(*).(*)", Some("$2 of $1 [$@]"))?,
        [pair("web of shop [shop:web]", "core of shop [shop:core]")]
    );
    // One group that captures the same for every package is one slice.
    assert_eq!(apart("com.(*)..", None)?, []);
    Ok(())
}

#[test]
fn a_name_that_cannot_be_given_is_refused() -> Result<()> {
    let naming = |naming: &str| {
        shop().map(|d| {
            refused(
                d,
                &json!({ "matching": "com.shop.(*)", "naming": naming, "should": "beFreeOfCycles" }),
            )
        })
    };
    assert!(
        naming("$2")?.contains("the slice has 1 part"),
        "{}",
        naming("$2")?
    );
    assert!(naming("$0")?.contains("`$0`"));
    assert!(naming("$")?.contains("`naming` has `$`"));
    assert!(naming("shop")?.contains("one name, `shop`"));
    let unreadable = json!({ "matching": "com.shop", "should": "beFreeOfCycles" });
    assert!(refused(shop()?, &unreadable).contains("not a valid pattern"));
    // Two groups are ArchUnit's reading only.
    let paths = json!({ "matching": "src/(**)//", "should": "beFreeOfCycles", "allowEmpty": true });
    assert_eq!(
        found(&run(&paths)?),
        [],
        "a path pattern is about other languages"
    );
    Ok(())
}

#[test]
fn a_slice_depends_only_on_those_it_is_allowed_to() -> Result<()> {
    let rule = |allowed: &Value, considering: &Value| {
        run(&json!({
            "matching": "com.shop.(*)", "considering": considering,
            "should": { "respectAllowedDependencies": allowed },
        }))
    };
    let all = json!({ "web": ["core"], "core": [], "plain": [] });
    assert_eq!(found(&rule(&all, &json!("slices"))?), []);
    let none = rule(&json!({ "plain": "core" }), &json!("slices"))?;
    assert_eq!(pairs(&none), [pair("web", "core")]);
    assert!(found(&none)[0].2 > 1, "every dependency behind it");
    assert_eq!(vacuous(&none), Vec::<String>::new());

    let outside = rule(&all, &json!({ "packages": ["com.vendor.."] }))?;
    assert_eq!(
        found(&outside),
        [
            ("core".to_owned(), COMPONENT.to_owned(), 1),
            ("web".to_owned(), COMPONENT.to_owned(), 1),
            ("web".to_owned(), "com.vendor.Kit".to_owned(), 1),
        ]
    );
    let everything = pairs(&rule(&all, &json!("all"))?);
    assert!(everything.contains(&pair("core", "java.lang.Object")));
    assert!(everything.contains(&pair("web", "com.vendor.Kit")));

    let misspelled = rule(
        &json!({ "web": ["core", "cart"], "wbe": [] }),
        &json!("slices"),
    )?;
    assert_eq!(
        vacuous(&misspelled),
        [
            "respectAllowedDependencies.cart",
            "respectAllowedDependencies.wbe"
        ]
    );
    Ok(())
}

#[test]
fn a_dependency_goes_through_what_the_other_slice_exposes() -> Result<()> {
    let through = |exposed: &Value| {
        run(&json!({ "matching": "com.shop.(*)", "should": { "onlyDependThrough": exposed } }))
    };
    assert_eq!(found(&through(&json!({ "packages": "..core" }))?), []);
    let hidden = through(&json!({ "packages": ["..api.."] }))?;
    assert_eq!(pairs(&hidden), [pair("web", "core")]);
    let interfaces = through(&json!({ "kind": "interface" }))?;
    let all = found(&hidden)[0].2;
    let some = found(&interfaces)[0].2;
    assert_eq!(some, all - 1, "`Repository` is the interface web uses");
    Ok(())
}

#[test]
fn dependencies_are_taken_out_before_any_condition() -> Result<()> {
    let rule = |to: &str| {
        run(&json!({
            "matching": "com.shop.(*)", "should": "notDependOnEachOther",
            "ignoreDependency": [{ "to": to }],
        }))
    };
    assert_eq!(found(&rule("^com\\.shop\\.core\\.")?), []);
    let one = rule("Money$")?;
    assert_eq!(pairs(&one), [pair("web", "core")]);
    assert_eq!(vacuous(&one), Vec::<String>::new());
    assert_eq!(vacuous(&rule("^nothing$")?), ["ignoreDependency[0]"]);
    let allowed = run(&json!({
        "matching": "com.shop.(*)", "should": "beFreeOfCycles", "allowEmpty": true,
        "ignoreDependency": [{ "to": "^nothing$" }],
    }))?;
    assert_eq!(vacuous(&allowed), Vec::<String>::new());
    Ok(())
}

#[test]
fn an_annotation_defines_names_and_describes_the_slices() -> Result<()> {
    let mut document = shop()?;
    annotate(&mut document, "com.shop.core.Audited", "value", &["Core"]);
    annotate(
        &mut document,
        "com.shop.web.OrderService",
        "value",
        &["Web"],
    );
    annotate(
        &mut document,
        "com.shop.web.OrderService",
        "allowed",
        &["Core"],
    );
    annotate(
        &mut document,
        "com.shop.core.Audited",
        "exposed",
        &["com.shop.core"],
    );
    let rule = |should: &Value| json!({ "definedBy": { "annotation": COMPONENT, "name": "value" }, "should": should });
    let apart = run_on(document.clone(), &rule(&json!("notDependOnEachOther")))?;
    assert_eq!(pairs(&apart), [pair("Web", "Core")]);
    let declared = json!([
        { "respectAllowedDependencies": { "fromAnnotation": "allowed" } },
        { "onlyDependThrough": { "annotation": COMPONENT, "packages": "exposed" } },
        "beFreeOfCycles",
    ]);
    assert_eq!(found(&run_on(document.clone(), &rule(&declared))?), []);

    annotate(
        &mut document,
        "com.shop.web.OrderService",
        "allowed",
        &["Plain"],
    );
    annotate(
        &mut document,
        "com.shop.core.Audited",
        "exposed",
        &["..api.."],
    );
    let broken = run_on(document.clone(), &rule(&declared))?;
    let ids: Vec<&str> = broken
        .violations()
        .iter()
        .filter_map(|v| v.id.as_deref())
        .collect();
    assert_eq!(pairs(&broken), [pair("Web", "Core"), pair("Web", "Core")]);
    assert_ne!(ids[0], ids[1], "one id for each condition");

    annotate(
        &mut document,
        "com.shop.core.Audited",
        "exposed",
        &["a...b"],
    );
    assert!(refused(document.clone(), &rule(&declared)).contains("a...b"));
    // Only the slices that take part are roots.
    let mut one = rule(&json!("notDependOnEachOther"));
    one["ignore"] = json!("Core");
    assert_eq!(found(&run_on(document.clone(), &one)?), []);
    one["ignore"] = json!([]);
    one["where"] = json!("^Core$");
    assert_eq!(found(&run_on(document.clone(), &one)?), []);

    annotate(&mut document, "com.shop.core.Audited", "value", &["Web"]);
    let same = refused(document.clone(), &rule(&json!("beFreeOfCycles")));
    assert!(same.contains("both define a slice named `Web`"), "{same}");
    annotate(&mut document, "com.shop.core.Audited", "value", &[]);
    let unnamed = refused(document.clone(), &rule(&json!("beFreeOfCycles")));
    assert!(unnamed.contains("gives nothing for `value`"), "{unnamed}");
    annotate(&mut document, "com.shop.core.Audited", "value", &[""]);
    let blank = refused(document.clone(), &rule(&json!("beFreeOfCycles")));
    assert!(blank.contains("gives [\"\"]"), "{blank}");
    annotate(&mut document, "com.shop.core.Audited", "value", &["A", "B"]);
    let two = refused(document, &rule(&json!("beFreeOfCycles")));
    assert!(two.contains("gives [\"A\", \"B\"]"), "{two}");
    Ok(())
}

#[test]
fn a_root_in_a_package_below_another_overlaps_it() -> Result<()> {
    // The roots come in the order of their names, so each is once the one above.
    for (moved, package) in [
        ("com.shop.web.OrderService", "com.shop.core.web"),
        ("com.shop.core.Order", "com.shop.web.core"),
    ] {
        let mut document = shop()?;
        for ty in document.code.iter_mut().flat_map(|code| &mut code.types) {
            if ty.full_name == moved {
                ty.namespace = Some(package.to_owned());
            }
        }
        let roots = json!({ "haveFullName": ["com.shop.core.Order", "com.shop.web.OrderService"] });
        let why = refused(
            document,
            &json!({
                "definedBy": { "rootClasses": { "kind": "type", "where": roots } },
                "should": "beFreeOfCycles",
            }),
        );
        assert!(why.contains("would overlap"), "{package}: {why}");
    }
    Ok(())
}

#[test]
fn an_annotation_must_exist_and_have_the_element() -> Result<()> {
    let by = |annotation: &str, name: &str| json!({ "definedBy": { "annotation": annotation, "name": name }, "should": "beFreeOfCycles" });
    let unknown = refused(shop()?, &by("com.vendor.Unknown", "value"));
    assert!(unknown.contains("does not exist"), "{unknown}");
    // `Audited` is on `Order` and on the `package-info` of the same package.
    let twice = refused(shop()?, &by("com.shop.core.Audited", "by"));
    assert!(
        twice.contains("would overlap in `com.shop.core`"),
        "{twice}"
    );
    let mut document = shop()?;
    if let Some(code) = document.code.as_mut() {
        code.attributes
            .retain(|a| a.target != "com.shop.core.Order");
    }
    let absent = refused(document.clone(), &by("com.shop.core.Audited", "nme"));
    assert!(absent.contains("declares no element `nme`"), "{absent}");
    let named = run_on(document.clone(), &by("com.shop.core.Audited", "by"))?;
    assert_eq!(found(&named), []);
    if let Some(code) = document.code.as_mut() {
        for attribute in &mut code.attributes {
            attribute.arguments_unknown = true;
        }
    }
    let undecoded = refused(document, &by("com.shop.core.Audited", "by"));
    assert!(undecoded.contains("could not be decoded"), "{undecoded}");
    Ok(())
}

#[test]
fn a_root_class_makes_a_slice_of_its_package_and_those_below() -> Result<()> {
    let rule = |names: &[&str], naming: Option<&str>| {
        let mut rule = json!({
            "definedBy": { "rootClasses": { "kind": "type", "where": { "haveFullName": names } } },
            "should": "notDependOnEachOther",
        });
        if let Some(naming) = naming {
            rule["naming"] = json!(naming);
        }
        rule
    };
    let both = ["com.shop.core.Money", "com.shop.web.OrderService"];
    assert_eq!(
        pairs(&run(&rule(&both, None))?),
        [pair("com.shop.web", "com.shop.core")]
    );
    assert_eq!(
        pairs(&run(&rule(&both, Some("<$1>")))?),
        [pair("<com.shop.web>", "<com.shop.core>")]
    );
    let nested = refused(
        shop()?,
        &rule(&["com.shop.core.Money", "com.shop.core.Order"], None),
    );
    assert!(nested.contains("both define a slice"), "{nested}");
    let members = json!({
        "definedBy": { "rootClasses": { "kind": "method" } }, "should": "beFreeOfCycles",
    });
    assert!(refused(shop()?, &members).contains("which is no type"));
    let nothing = json!({
        "definedBy": { "rootClasses": { "kind": "type", "where": { "haveName": "Nothing" } } },
        "should": "beFreeOfCycles",
    });
    assert_eq!(vacuous(&run(&nothing)?), ["select"]);
    Ok(())
}

/// A package below a root's is in its slice; one that only starts with the same letters is not.
#[test]
fn a_slice_holds_the_packages_below_its_root() -> Result<()> {
    let mut document = shop()?;
    if let Some(code) = document.code.as_mut() {
        for ty in &mut code.types {
            match ty.full_name.as_str() {
                "com.shop.core.Money" => ty.namespace = Some("com.shop.core.money".into()),
                "com.shop.core.Order" => ty.namespace = Some("com.shop.corex".into()),
                _ => {}
            }
        }
    }
    let rule = json!({
        "definedBy": { "rootClasses": { "kind": "type", "where": {
            "haveFullName": ["com.shop.core.Entity", "com.shop.web.OrderService"] } } },
        "should": "notDependOnEachOther",
    });
    let evaluation = run_on(document, &rule)?;
    let targets: Vec<String> = evaluation.violations()[0]
        .via
        .iter()
        .flatten()
        .filter_map(|step| Some(step.name.split_once(" -> ")?.1.to_owned()))
        .collect();
    assert!(
        targets.contains(&"com.shop.core.Money".to_owned()),
        "{targets:?}"
    );
    assert!(
        !targets.contains(&"com.shop.core.Order".to_owned()),
        "{targets:?}"
    );
    Ok(())
}

#[test]
fn modules_without_packages_are_not_judged_by_them() -> Result<()> {
    let mut a = rb_model::Module::new("src/a/x.ts");
    a.language = Some(rb_model::Language::Typescript);
    let mut b = rb_model::Module::new("src/b/y.ts");
    b.language = Some(rb_model::Language::Typescript);
    b.dependencies = vec![rb_model::Dependency::new(
        "../a/x",
        "src/a/x.ts",
        rb_model::ModuleSystem::Es6,
    )];
    let document = GraphDocument {
        modules: vec![a, b],
        ..GraphDocument::default()
    };
    let through = json!({ "matching": "src/(**)//", "should": { "onlyDependThrough": { "packages": "a.." } } });
    let message = refused(document.clone(), &through);
    assert!(
        message.contains("typescript") && message.contains("packages"),
        "{message}"
    );
    let allowed = |allowed: &Value| json!({ "matching": "src/(**)//", "should": { "respectAllowedDependencies": allowed } });
    assert_eq!(
        found(&run_on(document.clone(), &allowed(&json!({ "b": "a" })))?),
        []
    );
    assert_eq!(
        pairs(&run_on(document.clone(), &allowed(&json!({ "a": "b" })))?),
        [pair("b", "a")]
    );
    let ignored = json!({
        "matching": "src/(**)//", "should": "notDependOnEachOther",
        "ignoreDependency": [{ "from": "^src/b/", "to": "^src/a/" }],
    });
    assert_eq!(found(&run_on(document.clone(), &ignored)?), []);
    let roots = json!({
        "definedBy": { "rootClasses": { "kind": "module" } }, "should": "beFreeOfCycles",
    });
    assert!(refused(document, &roots).contains("which is no type"));
    Ok(())
}
