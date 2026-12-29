//! The whole extractor over a small Maven build, against a committed expectation, and what each
//! part of it stands for.
//!
//! - Plan: [0006, Step 3](../../../docs/plans/pending/0006-java-archunit.md#step-3-attribution-edge-projection-the-java-code-layer-defaults-and-the-receipt-6b)
//! - Requirements: [FR-EXT-JV-02](../../../docs/prd.md#fr-ext-jv-02), [FR-EXT-JV-03](../../../docs/prd.md#fr-ext-jv-03)
//! - Decision: [ADR-0043](../../../docs/adr/0043-archunit-vocabulary-in-the-graph-and-the-rules.md)
//! - Fixtures: `tools/build-fixtures.sh`; the expectation is written by
//!   `RB_UPDATE_SNAPSHOTS=1 cargo test -p rb-extract-java --test extract`

use std::path::{Path, PathBuf};

use rb_extract_java::{DEPENDENCY_KINDS, DEPENDENCY_TYPES, JavaExtractor, inputs};
use rb_model::{
    Attribution, CodeLayer, Dependency, DependencyType, Extraction, Extractor, JavaOptions,
    MemberElement, Module, TypeElement,
};

type Error = Box<dyn std::error::Error>;
type Test = Result<(), Error>;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn extract(folder: &str, options: &str) -> Result<Extraction, Error> {
    let mut options: JavaOptions = serde_json::from_str(options)?;
    options.maven_repository.get_or_insert("m2".to_owned());
    options.gradle_cache.get_or_insert("none".to_owned());
    Ok(JavaExtractor.extract(&[fixtures().join(folder)], &options)?)
}

fn module<'e>(extraction: &'e Extraction, source: &str) -> Result<&'e Module, Error> {
    extraction
        .modules
        .iter()
        .find(|m| m.source == source)
        .ok_or_else(|| format!("no module {source}").into())
}

fn edge<'m>(module: &'m Module, resolved: &str, kind: &str) -> Result<&'m Dependency, Error> {
    module
        .dependencies
        .iter()
        .find(|d| d.resolved == resolved && d.dependency_kind.is_some_and(|k| k.as_str() == kind))
        .ok_or_else(|| format!("no {kind} edge from {} to {resolved}", module.source).into())
}

fn code(extraction: &Extraction) -> Result<&CodeLayer, Error> {
    Ok(extraction.code.as_ref().ok_or("a code layer")?)
}

fn ty<'e>(extraction: &'e Extraction, name: &str) -> Result<&'e TypeElement, Error> {
    code(extraction)?
        .types
        .iter()
        .find(|t| t.full_name == name)
        .ok_or_else(|| format!("no type {name}").into())
}

fn member<'e>(extraction: &'e Extraction, name: &str) -> Result<&'e MemberElement, Error> {
    code(extraction)?
        .members
        .iter()
        .find(|m| m.full_name.as_deref() == Some(name))
        .ok_or_else(|| format!("no member {name}").into())
}

const SERVICE: &str = "web/src/main/java/com/shop/web/OrderService.java";
const RUN: &str = "com.shop.web.OrderService.run(java.lang.String, [I)";

#[test]
fn the_shop_extracts_as_expected_and_the_same_twice() -> Test {
    let mut first = extract("shop", "{}")?;
    let second = serde_json::to_string_pretty(&extract("shop", "{}")?)?;
    assert_eq!(serde_json::to_string_pretty(&first)?, second);
    // Warnings name absolute folders, as the platform writes them.
    for path in first.warnings.iter_mut().filter_map(|w| w.path.as_mut()) {
        let below = path.strip_prefix(fixtures())?.to_string_lossy();
        *path = format!("<fixtures>/{}", below.replace('\\', "/")).into();
    }
    let text = serde_json::to_string_pretty(&first)? + "\n";
    let path = fixtures().join("shop.expected.json");
    if std::env::var_os("RB_UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(&path, &text)?;
    }
    assert!(
        std::fs::read_to_string(&path)? == text,
        "shop.expected.json is stale; run RB_UPDATE_SNAPSHOTS=1 cargo test -p rb-extract-java --test extract and review the diff"
    );
    Ok(())
}

#[test]
fn every_dependency_type_is_used_and_none_other() -> Test {
    let shop = extract("shop", "{}")?;
    let edges = || shop.modules.iter().flat_map(|m| &m.dependencies);
    for name in DEPENDENCY_TYPES {
        assert!(
            edges().any(|d| d.dependency_types.iter().any(|t| t.as_str() == *name)),
            "{name}"
        );
    }
    for name in DEPENDENCY_KINDS {
        assert!(
            edges().any(|d| d.dependency_kind.is_some_and(|k| k.as_str() == *name)),
            "{name}"
        );
    }
    for edge in edges() {
        assert!(
            edge.dependency_types
                .iter()
                .all(|t| DEPENDENCY_TYPES.contains(&t.as_str()))
        );
        assert_eq!(edge.module_system.as_str(), "jvm");
    }
    Ok(())
}

#[test]
fn an_edge_lands_on_a_file_a_jar_a_jdk_package_or_nowhere() -> Test {
    let shop = extract("shop", "{}")?;
    let service = module(&shop, SERVICE)?;
    assert_eq!(service.project.as_deref(), Some("web"));
    assert_eq!(service.namespaces, Some(vec!["com.shop.web".to_owned()]));
    let types =
        |d: &Dependency| -> Vec<&str> { d.dependency_types.iter().map(|t| t.as_str()).collect() };
    let core = "core/src/main/java/com/shop/core/";
    let call = edge(service, &format!("{core}Repository.java"), "body")?;
    assert_eq!(types(call), ["project"]);
    assert_eq!(
        call.member.as_deref(),
        Some("calls method com.shop.core.Repository.first()")
    );
    assert_eq!(call.line, Some(25), "the lambda's line, not the member's");
    let kit = edge(service, "com.vendor:kit", "inherits")?;
    assert_eq!(types(kit), ["package"]);
    assert_eq!(kit.license.as_deref(), Some("Apache-2.0"));
    assert!(!kit.followable && !kit.core_module);
    let util = edge(service, "java.util.function", "implements")?;
    assert_eq!(types(util), ["jdk"]);
    assert!(util.core_module);
    let gone = edge(service, "org.absent", "field")?;
    assert_eq!(types(gone), ["unresolved"]);
    assert!(gone.could_not_resolve);
    let test = module(
        &shop,
        "web/src/test/java/com/shop/web/OrderServiceTest.java",
    )?;
    assert_eq!(types(edge(test, SERVICE, "body")?), ["local", "test-only"]);
    let signatures = module(&shop, "web/src/test/java/com/shop/web/Signatures.java")?;
    assert_eq!(
        types(edge(signatures, SERVICE, "signature")?),
        ["local", "test-only", "signature-only"]
    );
    let kit = module(&shop, "com.vendor:kit")?;
    assert_eq!(kit.namespaces, Some(vec!["com.vendor".to_owned()]));
    assert_eq!(kit.license.as_deref(), Some("Apache-2.0"));
    assert_eq!(module(&shop, "org.absent")?.could_not_resolve, Some(true));
    assert_eq!(module(&shop, "java.util")?.core_module, Some(true));
    Ok(())
}

#[test]
fn nested_classes_share_their_file_and_say_how_they_are_nested() -> Test {
    let shop = extract("shop", "{}")?;
    for (name, simple, nesting, is_static) in [
        ("com.shop.web.OrderService$1", "", Some("anonymous"), false),
        (
            "com.shop.web.OrderService$1Local",
            "Local",
            Some("local"),
            false,
        ),
        (
            "com.shop.web.OrderService$Inner$Deep",
            "Deep",
            Some("member"),
            false,
        ),
        (
            "com.shop.web.OrderService$Nested",
            "Nested",
            Some("member"),
            true,
        ),
        ("com.shop.web.OrderService", "OrderService", None, false),
    ] {
        let ty = ty(&shop, name)?;
        assert_eq!(ty.location.file.as_deref(), Some(SERVICE), "{name}");
        assert_eq!(ty.name, simple, "{name}");
        assert_eq!(ty.nesting_kind.as_deref(), nesting, "{name}");
        assert_eq!(ty.r#static, Some(is_static), "{name}");
    }
    // The table a switch goes through is the compiler's.
    assert!(ty(&shop, "com.shop.web.OrderService$2").is_err());
    assert_eq!(
        ty(&shop, "com.shop.web.OrderService$Nested")?
            .visibility
            .as_deref(),
        Some("protected")
    );
    Ok(())
}

#[test]
fn a_class_is_attributed_by_its_source_file_else_by_its_name() -> Test {
    let shop = extract("shop", "{}")?;
    let plain = "plain/src/main/java/com/shop/plain/Plain.java";
    for (name, file, how) in [
        ("com.shop.web.OrderService", Some(SERVICE), "sourcefile"),
        ("com.shop.plain.Plain$1", Some(plain), "inferred"),
    ] {
        let ty = ty(&shop, name)?;
        assert_eq!(ty.location.file.as_deref(), file);
        assert_eq!(ty.attribution.map(Attribution::as_str), Some(how));
    }
    // Greeter's class file says Kotlin.
    assert!(ty(&shop, "com.shop.plain.Greeter").is_err());
    assert_eq!(shop.inspected.skipped.get("kt"), Some(&1));
    let messages: Vec<&str> = shop.warnings.iter().map(|w| w.message.as_str()).collect();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].starts_with("1 class compiled from .kt files is left out"));
    let counts = shop.inspected.attribution.unwrap_or_default();
    assert_eq!((counts.inferred, counts.none), (2, 0));
    let none = extract(
        "shop",
        r#"{"classes": ["web/out/classes"], "sourceRoots": ["core/src/main/java"]}"#,
    )?;
    let service = ty(&none, "com.shop.web.OrderService")?;
    assert_eq!(service.attribution.map(Attribution::as_str), Some("none"));
    assert_eq!(service.location.file, None);
    assert_eq!(none.modules.len(), 0);
    assert!(
        none.warnings.iter().any(|w| w.message.starts_with(
            "com.shop.web.OrderService: no source file; path-based rules skip it (core/src/main/java/com/shop/web/OrderService.java"
        )),
        "{:?}",
        none.warnings
    );
    Ok(())
}

#[test]
fn types_carry_what_archunit_reads() -> Test {
    let shop = extract("shop", "{}")?;
    let order = ty(&shop, "com.shop.core.Order")?;
    assert_eq!(
        order.base_types,
        ["com.shop.core.Entity", "java.lang.Object"]
    );
    assert_eq!(
        order.interfaces,
        ["java.io.Serializable", "java.lang.Comparable"]
    );
    assert_eq!(order.immutable, Some(false));
    let money = ty(&shop, "com.shop.core.Money")?;
    assert_eq!((money.record, money.immutable), (Some(true), Some(true)));
    let line = ty(&shop, "com.shop.core.Order$Line")?;
    assert_eq!(line.modifiers, ["final", "public", "static"]);
    let payment = ty(&shop, "com.shop.core.Payment")?;
    assert_eq!(payment.kind, "interface");
    assert_eq!(payment.sealed, Some(true));
    assert_eq!(
        payment.permitted_subclasses,
        ["com.shop.core.Payment$Card", "com.shop.core.Payment$Cash"]
    );
    assert_eq!(ty(&shop, "com.shop.core.Audited")?.kind, "annotation");
    assert_eq!(ty(&shop, "com.shop.core.Status")?.kind, "enum");
    assert_eq!(ty(&shop, "com.shop.core.package-info")?.kind, "interface");
    let repository = ty(&shop, "com.shop.core.Repository")?;
    assert_eq!(
        (repository.generic, repository.base_type.as_deref()),
        (Some(true), None)
    );
    assert_eq!(
        ty(&shop, "com.shop.web.OrderServiceTest")?
            .visibility
            .as_deref(),
        Some("packagePrivate")
    );
    // Known only through a jar and the JDK.
    let kit = ty(&shop, "com.vendor.Kit")?;
    assert_eq!((kit.referenced, kit.kind.as_str()), (Some(true), "class"));
    assert_eq!(kit.interfaces, ["java.lang.AutoCloseable"]);
    assert_eq!(ty(&shop, "org.absent.Gone")?.kind, "unavailable");
    assert_eq!(ty(&shop, "java.util.List")?.kind, "interface");
    Ok(())
}

#[test]
fn members_carry_what_archunit_reads() -> Test {
    let shop = extract("shop", "{}")?;
    let entity = "com.shop.core.Entity";
    let created = member(&shop, &format!("{entity}.created"))?;
    assert_eq!(created.modifiers, ["static", "volatile"]);
    assert_eq!(created.return_type.as_deref(), Some("int"));
    assert_eq!(created.readonly, Some(false));
    let initialiser = member(&shop, &format!("{entity}.<clinit>()"))?;
    assert_eq!(initialiser.kind, "staticInitializer");
    let constructor = member(&shop, &format!("{entity}.<init>(long)"))?;
    assert_eq!(constructor.kind, "constructor");
    assert_eq!(constructor.r#virtual, Some(false));
    let touch = member(&shop, &format!("{entity}.touch()"))?;
    assert_eq!(touch.throws, ["java.io.IOException"]);
    assert_eq!(
        (touch.r#abstract, touch.r#virtual),
        (Some(true), Some(true))
    );
    assert_eq!(
        member(&shop, &format!("{entity}.lock()"))?.modifiers,
        ["synchronized"]
    );
    // The bridge for Comparable is the compiler's.
    assert!(member(&shop, &format!("{entity}.compareTo(java.lang.Object)")).is_err());
    let run = member(&shop, RUN)?;
    assert_eq!(run.parameter_types, ["java.lang.String", "[I"]);
    let words: Vec<&str> = run
        .dependencies
        .iter()
        .filter_map(|d| d.member.as_deref())
        .collect();
    for expected in [
        "throws java.io.IOException",
        "has type parameter bound java.lang.Exception",
        "is annotated with com.shop.core.Audited",
        "references method com.shop.core.Order.total()",
        "gets field com.shop.core.Order.status",
        "calls method java.util.function.Supplier.get()",
        "calls method [Lcom.shop.core.Order;.clone()",
    ] {
        assert!(words.contains(&expected), "{expected} in {words:#?}");
    }
    // Not dependencies: a cast, an array creation, a primitive array's method, a table of a
    // switch.
    assert!(
        !words
            .iter()
            .any(|w| w.contains("[I.") || w.contains("$SwitchMap$"))
    );
    let checks = member(&shop, "com.shop.web.OrderService.checks(java.lang.Object)")?;
    let words: Vec<&str> = checks
        .dependencies
        .iter()
        .filter_map(|d| d.member.as_deref())
        .collect();
    for expected in [
        "checks instanceof com.shop.core.Order",
        "sets field com.shop.core.Order.status",
        "references class object com.shop.core.Entity",
        "references class object com.shop.core.Order",
        "catches java.lang.ClassNotFoundException",
    ] {
        assert!(words.contains(&expected), "{expected} in {words:#?}");
    }
    Ok(())
}

#[test]
fn calls_and_accesses_name_the_member_that_is_declared() -> Test {
    let shop = extract("shop", "{}")?;
    let code = code(&shop)?;
    let call = |to: &str| {
        code.calls
            .iter()
            .find(|c| c.from == RUN && c.to == to)
            .ok_or_else(|| format!("no call to {to}"))
    };
    assert_eq!(
        call("com.shop.core.Order.id()")?.declared.as_deref(),
        Some("com.shop.core.Entity.id()")
    );
    assert_eq!(
        call("com.shop.web.OrderService.start(java.lang.String)")?
            .declared
            .as_deref(),
        Some("com.vendor.Base.start(java.lang.String)")
    );
    assert_eq!(call("com.shop.core.Repository.find(long)")?.declared, None);
    assert!(call("com.shop.core.Order.total()")?.reference);
    let status: Vec<(&str, &str)> = code
        .accesses
        .iter()
        .filter(|a| a.to == "com.shop.core.Order.status")
        .map(|a| (a.from.as_str(), a.mode.as_str()))
        .collect();
    assert_eq!(
        status,
        [
            ("com.shop.core.Order.<init>(long, java.util.List)", "set"),
            ("com.shop.web.OrderService.checks(java.lang.Object)", "set"),
            (RUN, "get"),
        ]
    );
    assert!(
        !code
            .calls
            .iter()
            .any(|c| c.from.contains("lambda$") || c.to.contains("lambda$"))
    );
    Ok(())
}

#[test]
fn annotations_carry_their_values_and_their_own_annotations() -> Test {
    let shop = extract("shop", "{}")?;
    let code = code(&shop)?;
    let on = |target: &str, ty: &str| {
        code.attributes
            .iter()
            .find(|a| a.target == target && a.attribute_type == ty)
            .ok_or_else(|| format!("no {ty} on {target}"))
    };
    let audited = on("com.shop.core.Order", "com.shop.core.Audited")?;
    assert_eq!(audited.arguments, ["a", "b"]);
    let named: Vec<(&str, &str)> = audited
        .named_arguments
        .iter()
        .map(|n| (n.name.as_str(), n.value.as_str()))
        .collect();
    assert_eq!(
        named,
        [
            ("value", "a"),
            ("value", "b"),
            ("status", "com.shop.core.Status.PAID"),
            ("type", "com.shop.core.Money"),
            ("level", "3"),
        ]
    );
    assert!(!audited.meta);
    assert_eq!(
        on("com.shop.core.package-info", "com.shop.core.Audited")?
            .named_arguments
            .len(),
        1
    );
    assert_eq!(
        on("com.shop.web.OrderService.orders", "com.shop.core.Audited")?
            .arguments
            .len(),
        0
    );
    // Audited -> Component -> Indexed, the last two in a jar.
    let meta = on("com.shop.core.Audited", "com.vendor.Component")?;
    assert!(meta.meta && !meta.arguments_unknown);
    assert!(on("com.vendor.Component", "com.vendor.Indexed")?.meta);
    let jdk = on(
        "java.lang.annotation.Retention",
        "java.lang.annotation.Target",
    )?;
    assert!(jdk.meta && jdk.arguments_unknown);
    Ok(())
}

#[test]
fn packages_and_jars_say_what_is_analysed() -> Test {
    let core = extract("shop", r#"{"packages": ["..core"]}"#)?;
    let analysed: Vec<&str> = code(&core)?
        .types
        .iter()
        .filter(|t| t.referenced.is_none())
        .filter_map(|t| t.namespace.as_deref())
        .collect();
    assert!(!analysed.is_empty() && analysed.iter().all(|n| *n == "com.shop.core"));
    let error = extract("shop", r#"{"packages": ["a...b"]}"#)
        .err()
        .map(|e| e.to_string());
    assert!(error.is_some_and(|e| e.contains("languages.java.packages")));
    let with_jars = extract("shop", r#"{"includeJars": true}"#)?;
    let base = ty(&with_jars, "com.vendor.Base")?;
    assert_eq!((base.referenced, base.attribution), (None, None));
    let service = module(&with_jars, SERVICE)?;
    assert_eq!(
        edge(service, "com.vendor:kit", "inherits")?
            .license
            .as_deref(),
        Some("Apache-2.0")
    );
    let error = extract("shop", r#"{"version": "9"}"#)
        .err()
        .map(|e| e.to_string());
    assert!(error.is_some_and(|e| e.contains("8, 11, 17, 21 and 25")));
    Ok(())
}

/// Until Java 11 a class reaches another's private constructor through one javac adds, with a
/// parameter of a type no source declares. The graph names the constructor somebody wrote.
#[test]
fn a_private_constructor_is_called_and_not_the_one_the_compiler_adds() -> Test {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/archunit/fixtures");
    let options: JavaOptions = serde_json::from_str(
        r#"{"classes": ["classes/com/tngtech/archunit/lang"], "sourceRoots": ["src"]}"#,
    )?;
    let extraction = JavaExtractor.extract(&[root], &options)?;
    let test = "com.tngtech.archunit.lang.EvaluationResultTest";
    let callers: Vec<&str> = code(&extraction)?
        .calls
        .iter()
        .filter(|c| c.to.starts_with(&format!("{test}$WrongSupertype.<init>")))
        .map(|c| {
            assert_eq!(c.to, format!("{test}$WrongSupertype.<init>()"));
            c.from.as_str()
        })
        .collect();
    assert!(
        callers.contains(&format!("{test}$CorrectType.<init>(java.lang.String)").as_str()),
        "{callers:?}"
    );
    Ok(())
}

/// Until Java 11 a nested class reaches its outer class's private field through a method that
/// javac adds, and since then directly; the graph says the same for both.
#[test]
fn the_compilers_access_methods_are_seen_through() -> Test {
    for version in ["8", "11", "17", "21", "25"] {
        let forms = extract(
            "forms",
            &format!(r#"{{"classes": ["{version}"], "sourceRoots": [".."]}}"#),
        )?;
        let code = code(&forms)?;
        let hidden: Vec<&str> = code
            .accesses
            .iter()
            .filter(|a| a.to == "Forms.hidden")
            .map(|a| a.from.as_str())
            .collect();
        assert_eq!(hidden, ["Forms$Reader.read()"], "Java {version}");
        assert!(
            !code.calls.iter().any(|c| c.to.contains("access$")),
            "Java {version}"
        );
        assert!(member(&forms, "Forms.access$000(Forms)").is_err());
        let forms = ty(&forms, "Forms")?;
        assert_eq!(forms.location.file.as_deref(), Some("../Forms.java"));
        assert_eq!(forms.namespace, None);
    }
    Ok(())
}

#[test]
fn the_receipt_and_the_cache_inputs_name_what_was_read() -> Test {
    let shop = extract("shop", "{}")?;
    let receipt = &shop.inspected;
    assert_eq!(receipt.projects, Some(3));
    assert_eq!(receipt.class_files, Some(24));
    assert_eq!(receipt.jars, Some(1));
    assert_eq!(receipt.discovery.as_deref(), Some("maven"));
    assert_eq!(receipt.jdk_version.as_deref(), Some("17"));
    assert_eq!(receipt.source_roots.as_ref().map(Vec::len), Some(4));
    let options = JavaOptions {
        maven_repository: Some("m2".to_owned()),
        ..JavaOptions::default()
    };
    let root = fixtures().join("shop");
    let read = inputs(&root, &options)?;
    assert_eq!((read.classes.len(), read.jars.len()), (24, 1));
    let files: Vec<PathBuf> = read
        .build_files
        .into_iter()
        .filter(|f| !f.starts_with(root.join("m2")))
        .collect();
    assert_eq!(
        files,
        ["core/pom.xml", "plain/pom.xml", "pom.xml", "web/pom.xml"].map(|f| root.join(f))
    );
    Ok(())
}

#[test]
fn a_required_module_of_the_build_is_an_edge_between_the_declarations() -> Test {
    let layers = extract("layers", "{}")?;
    let web = module(&layers, "web/src/main/java/module-info.java")?;
    let [edge] = web.dependencies.as_slice() else {
        return Err(format!("one edge, not {:?}", web.dependencies).into());
    };
    assert_eq!(edge.module, "com.shop.core");
    assert_eq!(edge.resolved, "core/src/main/java/module-info.java");
    assert_eq!(edge.dependency_types, [DependencyType::Project]);
    assert_eq!(edge.dependency_kind, None, "no code refers to it");
    assert_eq!(web.project.as_deref(), Some("web"));
    assert_eq!(web.namespaces, Some(Vec::new()));
    assert_eq!(web.attribution, Some(Attribution::SourceFile));
    let core = module(&layers, "core/src/main/java/module-info.java")?;
    assert!(core.dependencies.is_empty());
    // ArchUnit has no class for one, so the code layer has none either.
    let types = &code(&layers)?.types;
    assert!(types.iter().all(|t| !t.full_name.contains("module-info")));
    // A declaration is in no package.
    let narrowed = extract("layers", r#"{"packages": ["com.shop.web.."]}"#)?;
    assert!(module(&narrowed, "web/src/main/java/module-info.java").is_err());
    // The cache reads the graph again when one changes.
    let read = inputs(&fixtures().join("layers"), &JavaOptions::default())?;
    let declarations = read
        .classes
        .iter()
        .filter(|c| c.ends_with("module-info.class"));
    assert_eq!(declarations.count(), 2);
    Ok(())
}

#[test]
fn a_damaged_declaration_is_named() -> Test {
    let root = std::env::temp_dir().join(format!("rb-java-module-info-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("target/classes"))?;
    std::fs::write(root.join("pom.xml"), "<project/>")?;
    std::fs::write(
        root.join("target/classes/module-info.class"),
        b"\xCA\xFE\xBA\xBE",
    )?;
    let found = JavaExtractor.extract(std::slice::from_ref(&root), &JavaOptions::default());
    let _ = std::fs::remove_dir_all(&root);
    let message = found.err().ok_or("an error")?.to_string();
    assert!(message.contains("module-info.class"), "{message}");
    Ok(())
}
