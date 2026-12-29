//! One rule per predicate and condition `ArchUnit` adds to the vocabulary, over the graphs the
//! Java and .NET extractors write.
//!
//! - Plan: [0006, Step 5](../../../docs/plans/pending/0006-java-archunit.md#step-5-archunits-additions-to-the-element-vocabulary-6c)
//! - Decision: [ADR-0043](../../../docs/adr/0043-archunit-vocabulary-in-the-graph-and-the-rules.md)
//! - Requirement: [FR-RULE-11](../../../docs/prd.md#fr-rule-11)
//!
//! `crates/rb-extract-java/tests/fixtures/shop.expected.json` is what `rb-extract-java` writes
//! for the sources in `shop/` beside it; `conformance/archunitnet/graphs/TestAssembly.json` is
//! `rb-extract-dotnet`'s for `ArchUnitNET`'s `TestAssembly`.

use std::collections::BTreeSet;
use std::path::Path;

use rb_config::elements::parse_elements;
use rb_model::GraphDocument;
use rb_rules::elements::{Architecture, Outcome, evaluate};
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const SHOP: &str = "crates/rb-extract-java/tests/fixtures/shop.expected.json";
const TEST_ASSEMBLY: &str = "conformance/archunitnet/graphs/TestAssembly.json";

fn graph(relative: &str) -> Result<GraphDocument> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative);
    let value: Value = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    Ok(GraphDocument {
        modules: serde_json::from_value(value["modules"].clone())?,
        code: serde_json::from_value(value["code"].clone())?,
        ..GraphDocument::default()
    })
}

fn outcome(document: &GraphDocument, select: &Value, should: &Value) -> Result<Outcome> {
    let architecture = Architecture::new(document);
    let rules = parse_elements(&json!([{ "name": "r", "select": select, "should": should }]))?;
    let rule = rules.first().ok_or("no rule")?;
    Ok(evaluate(&architecture, rule)?)
}

/// The objects of `select` that satisfy `should`, without the packages the fixtures share. The
/// negation must hold for exactly the others.
fn satisfying(document: &GraphDocument, select: &Value, should: &Value) -> Result<Vec<String>> {
    let split = |outcome: &Outcome, passed: bool| -> BTreeSet<String> {
        outcome
            .results
            .iter()
            .filter(|r| r.passed == passed)
            .map(|r| r.object.clone())
            .collect()
    };
    let plain = outcome(document, select, should)?;
    let negated = outcome(document, select, &json!({ "not": should }))?;
    assert_eq!(split(&plain, true), split(&negated, false), "{should}");
    assert_eq!(split(&plain, false), split(&negated, true), "{should}");
    let mut found: Vec<String> = split(&plain, true)
        .into_iter()
        .map(|name| {
            name.replace("com.shop.core.", "")
                .replace("com.shop.web.", "")
                .replace("com.shop.plain.", "")
        })
        .collect();
    found.sort();
    Ok(found)
}

/// The selector of a kind, and of `enum`, which is a type that is one.
fn select(kind: &str) -> Value {
    match kind {
        "enum" => json!({ "kind": "type", "where": { "areEnums": true } }),
        kind => json!({ "kind": kind }),
    }
}

/// `(kind, should, what satisfies it)`.
type Row = (&'static str, Value, &'static [&'static str]);

fn check(document: &GraphDocument, rows: &[Row]) -> Result<()> {
    for (kind, should, want) in rows {
        let found = satisfying(document, &select(kind), should)?;
        assert_eq!(found, *want, "kind: {kind}, {should}");
    }
    Ok(())
}

#[test]
fn what_a_java_type_is() -> Result<()> {
    check(
        &graph(SHOP)?,
        &[
            (
                "type",
                json!({ "bePackagePrivate": true }),
                &[
                    "OrderService$1",
                    "OrderService$1Local",
                    "OrderService$Inner",
                    "OrderService$Inner$Deep",
                    "OrderServiceTest",
                    "Plain",
                    "Plain$1",
                    "Signatures",
                    "Status$1",
                    "package-info",
                ],
            ),
            (
                "type",
                json!({ "beMemberClasses": true }),
                &[
                    "Order$Line",
                    "OrderService$Inner",
                    "OrderService$Inner$Deep",
                    "OrderService$Nested",
                    "Payment$Card",
                    "Payment$Cash",
                ],
            ),
            (
                "type",
                json!({ "beInnerClasses": true }),
                &[
                    "OrderService$1",
                    "OrderService$1Local",
                    "OrderService$Inner",
                    "OrderService$Inner$Deep",
                    "Plain$1",
                    "Status$1",
                ],
            ),
            (
                "type",
                json!({ "beAnonymousClasses": true }),
                &["OrderService$1", "Plain$1", "Status$1"],
            ),
            (
                "type",
                json!({ "beLocalClasses": true }),
                &["OrderService$1Local"],
            ),
            (
                "type",
                json!({ "beTopLevelClasses": true }),
                &[
                    "Audited",
                    "Entity",
                    "Money",
                    "Order",
                    "OrderService",
                    "OrderServiceTest",
                    "Payment",
                    "Plain",
                    "Repository",
                    "Signatures",
                    "Status",
                    "package-info",
                ],
            ),
            (
                "type",
                json!({ "beInterfaces": true }),
                &[
                    "Audited",
                    "Payment",
                    "Repository",
                    "Signatures",
                    "package-info",
                ],
            ),
        ],
    )
}

#[test]
fn where_a_java_type_belongs() -> Result<()> {
    check(
        &graph(SHOP)?,
        &[
            ("type", json!({ "beAnnotations": true }), &["Audited"]),
            (
                "type",
                json!({ "resideInPackage": ["..plain", "com.*.nothing"] }),
                &["Plain", "Plain$1"],
            ),
            (
                "type",
                json!({ "metaAnnotatedWith": ["com.vendor.Component"] }),
                &["Audited", "Order", "OrderService", "package-info"],
            ),
            (
                "type",
                json!({ "metaAnnotatedWith": ["com.vendor.Indexed"] }),
                &["Audited", "Order", "OrderService", "package-info"],
            ),
            (
                "type",
                json!({ "beAssignableFrom": ["com.shop.core.Order"] }),
                &["Entity", "Order"],
            ),
            (
                "type",
                json!({ "belongToAnyOf": ["com.shop.web.OrderService$Inner", "com.shop.plain.Plain"] }),
                &[
                    "OrderService$Inner",
                    "OrderService$Inner$Deep",
                    "Plain",
                    "Plain$1",
                ],
            ),
            (
                "type",
                json!({ "haveModifier": ["protected"] }),
                &["OrderService$Nested"],
            ),
        ],
    )
}

#[test]
fn what_a_java_member_is() -> Result<()> {
    check(
        &graph(SHOP)?,
        &[
            (
                "field",
                json!({ "haveModifier": ["VOLATILE", "transient"] }),
                &["Entity.created", "Order.status"],
            ),
            (
                "field",
                json!({ "beReadOnly": true }),
                &[
                    "Money.ZERO",
                    "Money.cents",
                    "Order$Line.price",
                    "Order$Line.sku",
                    "Order.lines",
                    "Payment$Card.amount",
                    "Status.OPEN",
                    "Status.PAID",
                ],
            ),
            (
                "method",
                json!({ "haveModifier": ["synchronized"] }),
                &["Entity.lock()"],
            ),
            (
                "field",
                json!({ "haveType": ["java.util.List", "org.absent.Gone"] }),
                &[
                    "Order.lines",
                    "OrderService$Nested.inners",
                    "OrderService.gone",
                ],
            ),
            (
                "field",
                json!({ "haveTypeThat": { "kind": "type", "where": { "areEnums": true } } }),
                &["Order.status", "Status.OPEN", "Status.PAID"],
            ),
            (
                "codeUnit",
                json!({ "haveParameterTypes": ["long", "java.util.List"] }),
                &["Order.<init>(long, java.util.List)"],
            ),
            (
                "codeUnit",
                json!({ "declareThrows": ["java.io.IOException"] }),
                &["Entity.touch()", "OrderService.run(java.lang.String, [I)"],
            ),
            (
                "codeUnit",
                json!({ "declareThrowsThat": { "kind": "type", "includeReferenced": true, "where": { "haveName": "Exception" } } }),
                &["OrderService.run(java.lang.String, [I)"],
            ),
            (
                "codeUnit",
                json!({ "bePackagePrivate": true, "haveParameterTypes": ["com.shop.core.Status"] }),
                &["OrderService.choose(Status)"],
            ),
        ],
    )?;
    let document = graph(SHOP)?;
    let all = |kind: &str| -> Result<BTreeSet<String>> {
        Ok(satisfying(
            &document,
            &json!({ "kind": kind }),
            &json!({ "exist": true }),
        )?
        .into_iter()
        .collect())
    };
    let (members, units, fields) = (all("member")?, all("codeUnit")?, all("field")?);
    // `members()` has no static initialiser, `codeUnits()` has.
    assert!(!members.iter().any(|m| m.contains("<clinit>")));
    assert_eq!(units.iter().filter(|m| m.contains("<clinit>")).count(), 3);
    assert!(units.is_disjoint(&fields));
    assert_eq!(
        members
            .union(&units)
            .filter(|m| !m.contains("<clinit>"))
            .count(),
        members.len()
    );
    let as_units = satisfying(
        &document,
        &json!({ "kind": "member" }),
        &json!({ "beCodeUnits": true }),
    )?;
    assert_eq!(as_units.len(), members.len() - fields.len());
    Ok(())
}

#[test]
fn what_a_java_type_holds() -> Result<()> {
    check(
        &graph(SHOP)?,
        &[
            (
                "class",
                json!({ "not": { "haveOnlyFinalFields": true } }),
                &[
                    "Entity",
                    "Order",
                    "OrderService",
                    "OrderService$1Local",
                    "OrderService$Nested",
                    "Plain",
                ],
            ),
            (
                "enum",
                json!({ "haveOnlyPrivateConstructors": true }),
                &["Status", "Status$1"],
            ),
            ("class", json!({ "haveOnlyPrivateConstructors": true }), &[]),
            (
                "type",
                json!({ "containAnyMembersThat": { "where": { "haveName": "amount" } } }),
                &["Payment", "Payment$Card", "Payment$Cash"],
            ),
            (
                "type",
                json!({ "containAnyFieldsThat": { "where": { "areStatic": true } } }),
                &["Entity", "Money", "OrderService", "Status"],
            ),
            (
                "type",
                json!({ "containAnyMethodsThat": { "where": { "areStatic": true } } }),
                &["Status"],
            ),
            (
                "type",
                json!({ "containAnyConstructorsThat": { "where": { "areProtected": true } } }),
                &["Entity", "OrderService$Nested"],
            ),
            (
                "type",
                json!({ "containAnyCodeUnitsThat": { "where": { "haveParameterTypes": ["long"] } } }),
                &["Entity", "Money", "Repository"],
            ),
            (
                "type",
                json!({ "containAnyStaticInitializersThat": { "where": { "areStatic": true } } }),
                &["Entity", "Money", "Status"],
            ),
        ],
    )
}

#[test]
fn what_java_code_uses() -> Result<()> {
    check(
        &graph(SHOP)?,
        &[
            (
                "type",
                json!({ "accessField": { "type": "com.shop.core.Order", "name": "status", "mode": "set" } }),
                &["Order", "OrderService"],
            ),
            (
                "codeUnit",
                json!({ "accessField": { "type": "com.shop.core.Order", "name": "status", "mode": "get" } }),
                &["OrderService.run(java.lang.String, [I)"],
            ),
            (
                "codeUnit",
                json!({ "accessField": { "field": { "kind": "field", "where": { "haveTypeThat": { "kind": "type", "where": { "areEnums": true } } } }, "mode": "get" } }),
                &[
                    "Order.<init>(long, java.util.List)",
                    "OrderService.checks(java.lang.Object)",
                    "OrderService.run(java.lang.String, [I)",
                ],
            ),
            // An inherited method reached through a subtype, by the type the code names.
            (
                "type",
                json!({ "accessAny": ["com.shop.core.Order.id()"] }),
                &["OrderService"],
            ),
            // By the member itself.
            (
                "type",
                json!({ "accessAnyThat": { "kind": "method", "where": { "haveFullName": "com.shop.core.Entity.id()" } } }),
                &["OrderService"],
            ),
            // A method reference is an access and no call.
            (
                "codeUnit",
                json!({ "accessAny": ["com.shop.core.Order.total()"] }),
                &["OrderService.run(java.lang.String, [I)"],
            ),
            (
                "codeUnit",
                json!({ "callAny": ["com.shop.core.Order.total()"] }),
                &[],
            ),
            // A method of a library, of which only the name is known.
            (
                "type",
                json!({ "callAnyThat": { "kind": "method", "where": { "haveFullName": "java.lang.Class.forName(java.lang.String)" } } }),
                &["OrderService"],
            ),
            (
                "type",
                json!({ "accessAnyThat": { "kind": "method", "where": { "haveName": "clone" } } }),
                &["OrderService", "Status"],
            ),
            (
                "enum",
                json!({ "onlyAccess": ["com.shop.core.Status", "com.shop.core.Status$1"] }),
                &["Status$1"],
            ),
            (
                "enum",
                json!({ "onlyCall": { "kind": "method", "where": { "any": [
                    { "resideInNamespace": "com.shop.core" }, { "haveNameStartingWith": "<init>" }, { "haveName": "valueOf" }, { "haveName": "clone" }] } } }),
                &["Status", "Status$1"],
            ),
        ],
    )
}

#[test]
fn who_uses_java_code() -> Result<()> {
    check(
        &graph(SHOP)?,
        &[
            (
                "field",
                json!({ "beAccessedBy": ["com.shop.web.OrderService"] }),
                &["Order.status", "OrderService.orders", "Status.PAID"],
            ),
            (
                "type",
                json!({ "beAccessedByThat": { "kind": "type", "where": { "resideInPackage": "..web.." } } }),
                &[
                    "Entity",
                    "Money",
                    "Order",
                    "OrderService",
                    "OrderService$1",
                    "OrderService$1Local",
                    "OrderService$Inner",
                    "OrderService$Inner$Deep",
                    "Repository",
                    "Status",
                ],
            ),
            (
                "field",
                json!({ "not": { "onlyBeAccessedBy": { "kind": "type", "where": { "resideInPackage": "..core.." } } } }),
                &[
                    "Money.ZERO",
                    "Order.status",
                    "OrderService$1Local.service",
                    "OrderService.orders",
                    "Plain.secret",
                    "Status.PAID",
                ],
            ),
            (
                "method",
                json!({ "not": { "onlyBeCalledBy": { "kind": "type", "where": { "resideInPackage": "..core.." } } } }),
                &[
                    "Entity.id()",
                    "OrderService$1.<init>(OrderService)",
                    "OrderService$1.zero()",
                    "OrderService$1Local.<init>(OrderService)",
                    "OrderService$Inner$Deep.<init>(OrderService$Inner)",
                    "OrderService$Inner.<init>(OrderService)",
                    "OrderService.<init>()",
                    "OrderService.get()",
                    "Plain$1.<init>(Plain)",
                    "Repository.find(long)",
                    "Repository.first()",
                ],
            ),
            (
                "class",
                json!({ "not": { "onlyHaveDependents": { "kind": "type", "where": { "resideInPackage": "com.shop.core" } } } }),
                &[
                    "Entity",
                    "Money",
                    "Order",
                    "OrderService",
                    "OrderService$1",
                    "OrderService$1Local",
                    "OrderService$Inner",
                    "OrderService$Inner$Deep",
                    "Plain",
                    "Plain$1",
                ],
            ),
        ],
    )
}

#[test]
fn an_own_annotated_method_called_directly_is_found() -> Result<()> {
    // `Audited` marks no method in the fixture, so mark the one `Repository.first` calls.
    let mut document = graph(SHOP)?;
    let rows = |document: &GraphDocument| {
        satisfying(
            document,
            &json!({ "kind": "type" }),
            &json!({ "callOwnMethodsAnnotatedWith": ["com.shop.core.Audited"] }),
        )
    };
    assert!(rows(&document)?.is_empty());
    let code = document.code.as_mut().ok_or("no code layer")?;
    let mut mark = code
        .attributes
        .iter()
        .find(|a| a.target == "com.shop.core.Order")
        .ok_or("no annotation")?
        .clone();
    mark.target = "com.shop.core.Repository.find(long)".to_owned();
    code.attributes.push(mark);
    // `OrderService` calls it too, but it is not its own.
    assert_eq!(rows(&document)?, ["Repository"]);
    let by_name = |name: &str| {
        satisfying(
            &document,
            &json!({ "kind": "type" }),
            &json!({ "callOwnMethods": { "kind": "method", "where": { "haveName": name } } }),
        )
    };
    assert_eq!(by_name("find")?, ["Repository"]);
    assert!(by_name("first")?.is_empty(), "nothing calls it");
    Ok(())
}

#[test]
fn a_transitive_dependency_leaves_the_selection_and_shows_its_way() -> Result<()> {
    let document = graph(SHOP)?;
    let should = json!({ "transitivelyDependOn": ["com.vendor.Component"] });
    let tests = json!({ "kind": "class", "where": { "are": ["com.shop.web.OrderServiceTest"] } });
    let found = outcome(&document, &tests, &json!({ "not": should }))?;
    let failure = found.failures().next().ok_or("no violation")?;
    assert_eq!(
        failure.way,
        [
            "com.shop.web.OrderServiceTest",
            "com.shop.web.OrderService",
            "com.vendor.Component"
        ]
    );
    // The violation carries the way, and one of any other condition carries none.
    let mut map = serde_json::Map::new();
    map.insert(
        "elements".into(),
        json!([
            { "name": "far", "select": tests, "should": { "not": should } },
            { "name": "near", "select": tests, "should": { "bePublic": true } },
        ]),
    );
    let config = rb_config::load::from_canonical(map, rb_config::CompatMode::Native)?;
    let evaluation = rb_rules::evaluate::evaluate(
        graph(SHOP)?,
        &config,
        &rb_rules::evaluate::EvalOptions::default(),
    )?;
    let ways: Vec<(String, Option<usize>)> = evaluation
        .violations()
        .iter()
        .map(|v| (v.rule.name.clone(), v.via.as_ref().map(Vec::len)))
        .collect();
    assert_eq!(ways, [("far".into(), Some(3)), ("near".into(), None)]);
    // Selecting the type in between hides the way through it.
    let both = json!({ "kind": "class", "where": { "are": ["com.shop.web.OrderServiceTest", "com.shop.web.OrderService"] } });
    assert_eq!(satisfying(&document, &both, &should)?, ["OrderService"]);
    Ok(())
}

#[test]
fn the_number_of_selected_elements_is_counted_with_both_ends_in() -> Result<()> {
    let document = graph(SHOP)?;
    let enums = select("enum");
    for (value, holds) in [
        (json!({ "min": 2 }), true),
        (json!({ "min": 3 }), false),
        (json!({ "max": 2 }), true),
        (json!({ "max": 1 }), false),
        (json!({ "min": 2, "max": 2 }), true),
        (json!({ "min": 0, "max": 1 }), false),
    ] {
        let found = outcome(
            &document,
            &enums,
            &json!({ "containNumberOfElements": value }),
        )?;
        assert_eq!(found.holds(), holds, "{value}");
    }
    Ok(())
}

#[test]
fn a_dependency_on_a_package_above_is_found() -> Result<()> {
    let mut document = graph(SHOP)?;
    let select = json!({ "kind": "type" });
    let should = json!({ "dependOnUpperPackages": true });
    assert!(satisfying(&document, &select, &should)?.is_empty());
    // Move what the web package depends on to the package above it.
    let code = document.code.as_mut().ok_or("no code layer")?;
    for ty in &mut code.types {
        if ty.full_name == "com.shop.core.Repository" {
            ty.namespace = Some("com.shop".to_owned());
        }
        if ty.full_name == "com.shop.core.Entity" {
            ty.namespace = Some("com.sho".to_owned());
        }
    }
    assert_eq!(satisfying(&document, &select, &should)?, ["OrderService"]);
    Ok(())
}

#[test]
fn the_same_keys_read_a_dotnet_graph() -> Result<()> {
    let document = graph(TEST_ASSEMBLY)?;
    let found = |kind: &str, should: Value| -> Result<Vec<String>> {
        satisfying(&document, &json!({ "kind": kind }), &should)
    };
    assert_eq!(
        found(
            "type",
            json!({ "accessField": { "name": "_products", "mode": "get" } })
        )?,
        ["TestAssembly.PlantUml.Orders.Order"]
    );
    assert_eq!(
        found(
            "field",
            json!({ "beAccessedBy": ["TestAssembly.PlantUml.Catalog.ProductCatalog"] })
        )?
        .len(),
        1
    );
    let modified = found("class", json!({ "haveModifier": ["sealed"] }))?;
    let sealed = found("class", json!({ "beSealed": true }))?;
    assert!(!sealed.is_empty());
    assert_eq!(modified, sealed);
    Ok(())
}

/// A member the code layer does not list is where the type it is called on is, and one of the JDK
/// is in no file.
#[test]
fn a_member_outside_the_run_is_in_the_file_of_its_owner() -> Result<()> {
    let mut document = graph(SHOP)?;
    let code = document.code.as_mut().ok_or("no code layer")?;
    let mut access = code.accesses.first().ok_or("no access")?.clone();
    access.from = "com.shop.plain.Plain.<init>()".into();
    access.to = "com.shop.core.Order.unlisted".into();
    code.accesses.push(access.clone());
    access.to = "java.lang.System.out".into();
    code.accesses.push(access);
    let accessing = |name: &str, path: &str| -> Result<Vec<String>> {
        let one = json!({ "all": [{ "haveFullName": name }, { "resideInPathMatching": path }] });
        satisfying(
            &document,
            &json!({ "kind": "type" }),
            &json!({ "accessAny": { "kind": "field", "where": one } }),
        )
    };
    let unlisted = "com.shop.core.Order.unlisted";
    assert_eq!(accessing(unlisted, "core/Order[.]java$")?, ["Plain"]);
    assert_eq!(accessing(unlisted, "plain/")?, [""; 0]);
    assert_eq!(accessing("java.lang.System.out", "")?, [""; 0]);
    Ok(())
}

/// A member of the JDK or a library is known by its name, its owner, its parameters and what it
/// is; a test on anything else holds for none, and neither does its negation.
#[test]
fn a_member_outside_the_run_is_chosen_by_what_its_name_says() -> Result<()> {
    let mut document = graph(SHOP)?;
    let code = document.code.as_mut().ok_or("no code layer")?;
    let mut access = code.accesses.first().ok_or("no access")?.clone();
    access.from = "com.shop.plain.Plain.<init>()".into();
    access.to = "java.lang.System.out".into();
    code.accesses.push(access);
    let accessing = |kind: &str, tests: Value| -> Result<Vec<String>> {
        satisfying(
            &document,
            &json!({ "kind": "type" }),
            &json!({ "accessAny": { "kind": kind, "where": tests } }),
        )
    };
    let out = json!({ "haveFullName": "java.lang.System.out" });
    assert_eq!(accessing("field", out.clone())?, ["Plain"]);
    assert_eq!(accessing("member", out.clone())?, ["Plain"]);
    assert_eq!(accessing("method", out.clone())?, [""; 0]);
    let a_code_unit = json!({ "all": [out, { "areCodeUnits": true }] });
    assert_eq!(accessing("member", a_code_unit)?, [""; 0]);
    let made = json!({ "haveFullName": "java.lang.Object.<init>()", "areConstructors": true });
    assert!(accessing("codeUnit", made)?.contains(&"Plain".to_owned()));
    let sorts = json!({ "haveFullNameStartingWith": "java.util.List." });
    assert_eq!(accessing("codeUnit", sorts.clone())?, ["Order"]);
    assert_eq!(accessing("field", sorts)?, [""; 0]);
    let compare = json!({ "haveName": "compare", "haveParameterTypes": ["long", "long"] });
    assert_eq!(accessing("method", compare)?, ["Entity"]);
    let compare = json!({ "haveName": "compare", "haveParameterTypes": ["long"] });
    assert_eq!(accessing("method", compare)?, [""; 0]);
    // `not`, `all` and `any` over what is known.
    let of_list =
        |also: Value| json!({ "all": [{ "haveFullNameStartingWith": "java.util.List." }, also] });
    let iterator = json!({ "haveName": "iterator" });
    let gone = json!({ "haveName": "gone" });
    for (also, holds) in [
        (json!({ "haveParameterTypes": [] }), true),
        (json!({ "haveParameterTypes": ["int"] }), false),
        (json!({ "haveParameterTypes": [""] }), false),
        (json!({ "areCodeUnits": true }), true),
        (json!({ "areConstructors": true }), false),
        (json!({ "areDeclaredIn": ["java.util.List"] }), true),
        (json!({ "areDeclaredIn": ["com.shop.core.Order"] }), false),
        (json!({ "not": gone.clone() }), true),
        (json!({ "not": iterator.clone() }), false),
        (json!({ "any": [gone.clone(), iterator.clone()] }), true),
        (json!({ "any": [gone.clone(), gone.clone()] }), false),
        (
            json!({ "not": { "any": [gone.clone(), gone.clone()] } }),
            true,
        ),
        (
            json!({ "not": { "any": [gone.clone(), iterator.clone()] } }),
            false,
        ),
        (
            json!({ "not": { "all": [gone.clone(), iterator.clone()] } }),
            true,
        ),
        (
            json!({ "not": { "all": [iterator.clone(), iterator.clone()] } }),
            false,
        ),
        // Nothing says whether it is public.
        (json!({ "arePublic": true }), false),
        (json!({ "not": { "arePublic": true } }), false),
        (json!({ "areNotPublic": true }), false),
    ] {
        let found = accessing("method", of_list(also.clone()))?;
        assert_eq!(found.is_empty(), !holds, "{also}: {found:?}");
    }
    Ok(())
}

/// The selector inside an operand is checked like the rule's own.
#[test]
fn a_key_that_means_nothing_inside_a_field_or_an_attribute_is_refused() -> Result<()> {
    let document = graph(SHOP)?;
    let types = json!({ "kind": "type", "where": { "haveParameterTypes": ["int"] } });
    let fields = json!({ "kind": "field", "where": { "areInterfaces": true } });
    for should in [
        json!({ "accessField": { "type": types.clone() } }),
        json!({ "accessField": { "field": fields } }),
        json!({ "haveAttributeWithArguments": { "attribute": types, "arguments": [1] } }),
    ] {
        let refused = outcome(&document, &json!({ "kind": "type" }), &should);
        assert!(
            refused.is_err_and(|e| e.to_string().contains("haveParameterTypes")
                || e.to_string().contains("areInterfaces")),
            "{should}"
        );
    }
    Ok(())
}

/// `(kind, should, how many satisfy it, one that does)`.
type Counted = (&'static str, Value, usize, &'static str);

/// Each row is a rule that finds the others, or finds them negated.
fn count(document: &GraphDocument, rows: Vec<Counted>) -> Result<()> {
    for (kind, should, count, one) in rows {
        let found = satisfying(document, &select(kind), &should)?;
        assert_eq!(found.len(), count, "{should}: {found:?}");
        let one = if kind == "type" {
            format!("TestAssembly.{one}")
        } else {
            one.to_owned()
        };
        assert!(count == 0 || found.contains(&one), "{should}: {found:?}");
    }
    Ok(())
}

/// The keys about types and members the table says .NET answers, over a .NET graph.
#[test]
fn what_a_dotnet_type_is_and_holds() -> Result<()> {
    count(
        &graph(TEST_ASSEMBLY)?,
        vec![
            ("type", json!({ "beTopLevelClasses": true }), 45, "Class1"),
            ("type", json!({ "beMemberClasses": true }), 0, ""),
            (
                "type",
                json!({ "beInterfaces": true }),
                4,
                "Domain.Marker.IEntity",
            ),
            (
                "type",
                json!({ "beAnnotations": true }),
                2,
                "AssemblyTestAttribute",
            ),
            (
                "member",
                json!({ "beCodeUnits": true }),
                93,
                "System.Boolean TestAssembly.Record1::Equals(System.Object)",
            ),
            (
                "type",
                json!({ "resideInPackage": "..Domain.." }),
                10,
                "Domain.Marker.IEntity",
            ),
            (
                "type",
                json!({ "beAssignableFrom": ["TestAssembly.Record1"] }),
                2,
                "AbstractRecord",
            ),
            (
                "type",
                json!({ "belongToAnyOf": ["TestAssembly.Record1"] }),
                1,
                "Record1",
            ),
            (
                "field",
                json!({ "haveType": ["System.String"] }),
                1,
                "System.String TestAssembly.AssemblyTestAttribute::_testValue",
            ),
            (
                "method",
                json!({ "haveParameterTypes": ["System.Object"] }),
                2,
                "System.Boolean TestAssembly.Record1::Equals(System.Object)",
            ),
            ("type", json!({ "haveOnlyFinalFields": true }), 32, "Class1"),
            (
                "type",
                json!({ "haveOnlyPrivateConstructors": true }),
                4,
                "Domain.Marker.IEntity",
            ),
            (
                "type",
                json!({ "containAnyMembersThat": { "kind": "member", "where": { "haveNameStartingWith": "set_" } } }),
                5,
                "PlantUml.Customers.Customer",
            ),
            (
                "type",
                json!({ "containAnyFieldsThat": { "kind": "field", "where": { "arePrivate": true } } }),
                6,
                "PlantUml.Orders.Order",
            ),
            (
                "type",
                json!({ "containAnyMethodsThat": { "kind": "method", "where": { "haveName": "ToString()" } } }),
                2,
                "Record1",
            ),
            (
                "type",
                json!({ "containAnyConstructorsThat": { "kind": "method", "where": { "areProtected": true } } }),
                2,
                "Record1",
            ),
            (
                "type",
                json!({ "containAnyCodeUnitsThat": { "kind": "codeUnit", "where": { "areStatic": true } } }),
                3,
                "Class3",
            ),
            (
                "type",
                json!({ "containAnyStaticInitializersThat": { "kind": "codeUnit" } }),
                0,
                "",
            ),
        ],
    )
}

/// `containAny…That` speaks of its own sort of member, whatever kind its selector names.
#[test]
fn a_type_contains_only_the_sort_of_member_the_key_names() -> Result<()> {
    let types = select("type");
    let document = graph(SHOP)?;
    for (key, kind) in [
        ("containAnyFieldsThat", "codeUnit"),
        ("containAnyMethodsThat", "field"),
        ("containAnyConstructorsThat", "field"),
        ("containAnyCodeUnitsThat", "field"),
        ("containAnyStaticInitializersThat", "field"),
    ] {
        let found = satisfying(&document, &types, &json!({ key: { "kind": kind } }))?;
        assert!(found.is_empty(), "{key}: {found:?}");
    }
    let constructors = json!({ "containAnyMethodsThat": { "kind": "method", "where": { "areConstructors": true } } });
    assert!(satisfying(&document, &types, &constructors)?.is_empty());
    Ok(())
}

/// A field and a method an `only…` condition does not speak of are not judged by it.
#[test]
fn only_conditions_judge_the_sort_of_access_their_selector_names() -> Result<()> {
    let document = graph(SHOP)?;
    let shop = |kind: &str| json!({ "onlyAccess": { "kind": kind, "where": { "resideInNamespace": "com.shop.core" } } });
    // `Status` calls `clone()` and `Enum.valueOf`, which are not of the shop.
    assert_eq!(
        satisfying(&document, &select("enum"), &shop("field"))?,
        ["Status", "Status$1"]
    );
    assert!(!satisfying(&document, &select("enum"), &shop("method"))?.contains(&"Status".into()));
    let nothing =
        json!({ "onlyAccess": { "kind": "method", "where": { "haveNameMatching": "^$" } } });
    let fields =
        json!({ "onlyAccess": { "kind": "field", "where": { "haveNameMatching": "^$" } } });
    let record =
        json!({ "kind": "codeUnit", "where": { "haveFullName": "com.shop.core.Money.cents()" } });
    assert_eq!(satisfying(&document, &record, &nothing)?, ["Money.cents()"]);
    assert!(satisfying(&document, &record, &fields)?.is_empty());
    Ok(())
}

/// A field reached through a subtype is the field its declaring type has.
#[test]
fn an_inherited_field_is_found_by_the_field_itself() -> Result<()> {
    let mut document = graph(SHOP)?;
    let code = document.code.as_mut().ok_or("no code layer")?;
    for access in &mut code.accesses {
        if access.to == "com.shop.core.Order.status" {
            access.declared = Some(std::mem::replace(
                &mut access.to,
                "com.shop.core.Late.status".to_owned(),
            ));
        }
    }
    let should = |name: &str| json!({ "accessField": { "field": { "kind": "field", "where": { "haveFullName": name } } } });
    let types = select("type");
    assert_eq!(
        satisfying(&document, &types, &should("com.shop.core.Order.status"))?,
        ["Order", "OrderService"]
    );
    Ok(())
}

/// A type argument is compared when the rule writes one, and ignored when it does not.
#[test]
fn a_parameter_type_is_named_with_and_without_its_arguments() -> Result<()> {
    let document = graph(TEST_ASSEMBLY)?;
    let list = "System.Collections.Generic.IList`1";
    let product = format!("{list}<TestAssembly.PlantUml.Products.Product>");
    for (written, found) in [(list, 1), (product.as_str(), 1), ("System.Int64", 0)] {
        let should = json!({ "haveParameterTypes": [written] });
        let methods = satisfying(&document, &select("method"), &should)?;
        assert_eq!(methods.len(), found, "{written}: {methods:?}");
    }
    let list = "System.Collections.Generic.List`1";
    let product = format!("{list}<TestAssembly.PlantUml.Products.Product>");
    for (written, found) in [(list, 3), (product.as_str(), 2), ("System.Int64", 0)] {
        let should = json!({ "haveType": [written] });
        let fields = satisfying(&document, &select("field"), &should)?;
        assert_eq!(fields.len(), found, "{written}: {fields:?}");
    }
    Ok(())
}

/// Where files are the packages, the root folder is above every folder and no folder is above
/// itself; where namespaces are, the unnamed one is above none.
#[test]
fn a_package_above_is_a_folder_or_a_namespace() -> Result<()> {
    let upward = |language: &str, rows: [(&str, &str, &str); 4]| -> Result<Vec<String>> {
        let types: Vec<Value> = rows
            .iter()
            .map(|(name, file, target)| {
                json!({
                    "fullName": name, "name": name, "kind": "class", "language": language, "file": file,
                    "namespace": file.rsplit_once('/').map_or("", |(folder, _)| folder),
                    "dependencies": [{ "target": target, "kind": "body" }],
                })
            })
            .collect();
        let document = GraphDocument {
            code: Some(serde_json::from_value(json!({ "types": types }))?),
            ..GraphDocument::default()
        };
        let should = json!({ "dependOnUpperPackages": true });
        satisfying(&document, &select("type"), &should)
    };
    let rows = [
        ("Root", "root.ts", "Beside"),
        ("Beside", "beside.ts", "Root"),
        ("Deep", "a/b/deep.ts", "Middle"),
        ("Middle", "a/middle.ts", "Root"),
    ];
    assert_eq!(upward("typescript", rows)?, ["Deep", "Middle"]);
    // `a/b` is not a package under `a` here: a namespace is separated by dots.
    assert!(upward("java", rows)?.is_empty());
    Ok(())
}

/// A .NET static constructor is a static initialiser and not a constructor.
#[test]
fn a_static_constructor_is_a_static_initialiser() -> Result<()> {
    let document = graph("conformance/archunitnet/graphs/TypeAssembly.json")?;
    let one = "TypeNamespace.ClassWithStaticProperty";
    let holds = |key: &str| -> Result<bool> {
        let should = json!({ key: { "kind": "codeUnit", "where": { "areStatic": true } } });
        let found = satisfying(&document, &select("type"), &should)?;
        Ok(found.iter().any(|name| name == one))
    };
    assert!(holds("containAnyStaticInitializersThat")?);
    assert!(!holds("containAnyConstructorsThat")?);
    Ok(())
}

/// The keys about uses, over the same graph.
#[test]
fn what_dotnet_code_uses_and_who_uses_it() -> Result<()> {
    let document = graph(TEST_ASSEMBLY)?;
    let types = |package: &str| json!({ "kind": "type", "where": { "resideInPackage": package } });
    count(
        &document,
        vec![
            (
                "type",
                json!({ "accessAny": types("..PlantUml.Catalog") }),
                2,
                "PlantUml.Importer.ProductImport",
            ),
            (
                "type",
                json!({ "onlyAccess": types("..PlantUml..") }),
                39,
                "Class3",
            ),
            (
                "type",
                json!({ "onlyCall": types("..PlantUml..") }),
                40,
                "Class3",
            ),
            (
                "type",
                json!({ "callOwnMethodsAnnotatedWith": { "kind": "type", "where": { "haveName": "CompilerGeneratedAttribute" } } }),
                2,
                "Record1",
            ),
            (
                "type",
                json!({ "callOwnMethods": { "kind": "method", "where": { "haveNameStartingWith": "PrintMembers" } } }),
                1,
                "AbstractRecord",
            ),
            (
                "type",
                json!({ "onlyBeAccessedBy": types("..PlantUml..") }),
                39,
                "Class3",
            ),
            (
                "method",
                json!({ "onlyBeCalledBy": types("..PlantUml..") }),
                78,
                "System.Boolean TestAssembly.Record1::Equals(System.Object)",
            ),
            (
                "type",
                json!({ "onlyHaveDependents": types("..PlantUml..") }),
                31,
                "Class3",
            ),
            (
                "type",
                json!({ "dependOnUpperPackages": true }),
                1,
                "Slices.Slice3.Group1.Group1Class",
            ),
            (
                "type",
                json!({ "containNumberOfElements": { "max": 1 } }),
                0,
                "",
            ),
        ],
    )?;
    let catalog = types("..PlantUml.Importer");
    let should = json!({ "transitivelyDependOn": ["TestAssembly.PlantUml.Products.Product"] });
    assert_eq!(
        satisfying(&document, &catalog, &should)?,
        ["TestAssembly.PlantUml.Importer.ProductImport"]
    );
    Ok(())
}

#[test]
fn an_annotation_on_an_annotation_is_found_from_the_type_that_has_it() -> Result<()> {
    let by = |name: &str| json!({ "beMetaAnnotatedWith": { "kind": "type", "where": { "haveFullName": name } } });
    let every = json!({ "kind": "type" });
    assert_eq!(
        satisfying(&graph(SHOP)?, &every, &by("com.vendor.Component"))?,
        ["Audited", "Order", "OrderService", "package-info"]
    );
    let mut document = graph(TEST_ASSEMBLY)?;
    let usage = by("System.AttributeUsageAttribute");
    let had = satisfying(&document, &every, &usage)?;
    let code = document.code.as_mut().ok_or("no code layer")?;
    let mut row = code.attributes.first().ok_or("no attribute")?.clone();
    row.target = "TestAssembly.Class1".into();
    row.attribute_type = "TestAssembly.AssemblyTestAttribute".into();
    code.attributes.push(row);
    let mut want = had;
    want.push("TestAssembly.Class1".into());
    want.sort();
    assert_eq!(satisfying(&document, &every, &usage)?, want);
    Ok(())
}
