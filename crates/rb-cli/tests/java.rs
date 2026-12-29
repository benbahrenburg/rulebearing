//! `cruise` over compiled Java: the classes beside other languages in one graph, one rule pass
//! over them, and what a build that is not compiled answers.
//!
//! - Plan: [0006, Step 3](../../../docs/plans/pending/0006-java-archunit.md#step-3-attribution-edge-projection-the-java-code-layer-defaults-and-the-receipt-6b)
//! - Requirements: [FR-EXT-JV-01](../../../docs/prd.md#fr-ext-jv-01),
//!   [FR-CORE-01](../../../docs/prd.md#fr-core-01)
//! - Decisions: [ADR-0042](../../../docs/adr/0042-the-java-class-file-reader-is-hand-written.md),
//!   [ADR-0014](../../../docs/adr/0014-no-invented-cross-language-edges.md)
#![cfg(feature = "extract-java")]

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const JAVA: &str = "languages:
  java:
    mavenRepository: m2
    gradleCache: none
";

const RULES: &str = "rules:
  dependencies:
    forbidden:
      - name: web-not-to-money
        severity: error
        comment: \"adr:0042\"
        from: { path: \"^web/src/main/\" }
        to: { path: \"^core/src/main/java/com/shop/core/\" }
      - name: app-not-to-lib
        severity: error
        comment: \"adr:0042\"
        from: { path: \"^ui/app\" }
        to: { path: \"^ui/lib\" }
";

fn copy(from: &Path, to: &Path) -> Result {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// The shop fixture with two TypeScript files beside it, under `config`.
fn repository(tag: &str, config: &str) -> Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("rb-cli-java-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copy(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../rb-extract-java/tests/fixtures/shop"),
        &dir,
    )?;
    std::fs::create_dir_all(dir.join("ui"))?;
    std::fs::write(
        dir.join("ui/app.ts"),
        "import { x } from \"./lib\";\nconsole.log(x);\n",
    )?;
    std::fs::write(dir.join("ui/lib.ts"), "export const x = 1;\n")?;
    std::fs::write(dir.join("rulebearing.yaml"), config)?;
    Ok(dir)
}

fn cruise(dir: &Path, args: &[&str]) -> Result<Output> {
    Ok(Command::new(env!("CARGO_BIN_EXE_rulebearing"))
        .args(["cruise", "--no-progress"])
        .args(args)
        .current_dir(dir)
        .output()?)
}

fn violations(result: &Value) -> Vec<&str> {
    result["summary"]["violations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v["rule"]["name"].as_str())
        .collect()
}

#[test]
fn java_and_typescript_are_one_graph_under_one_rule_pass() -> Result {
    let dir = repository("one", &format!("{JAVA}{RULES}"))?;
    let output = cruise(&dir, &["-T", "json", "ui"])?;
    let again = cruise(&dir, &["-T", "json", "ui"])?;
    let _ = std::fs::remove_dir_all(&dir);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert_eq!(output.stdout, again.stdout, "two runs, one document");
    let result: Value = serde_json::from_slice(&output.stdout)?;
    let fired = violations(&result);
    assert!(fired.contains(&"web-not-to-money"), "{fired:?}");
    assert!(fired.contains(&"app-not-to-lib"), "{fired:?}");
    let receipt = &result["summary"]["inspected"]["java"];
    assert!(receipt["files"].as_u64() > Some(0), "{receipt}");
    let modules = result["modules"].as_array().ok_or("modules")?;
    let order = modules
        .iter()
        .find(|m| m["source"] == "core/src/main/java/com/shop/core/Order.java")
        .ok_or("the module of a compiled class is its source file")?;
    assert_eq!(order["language"], "java");
    // ADR-0014: every edge stays inside its language.
    for module in modules {
        for edge in module["dependencies"].as_array().into_iter().flatten() {
            if let Some(to) = modules.iter().find(|m| m["source"] == edge["resolved"]) {
                assert_eq!(module["language"], to["language"], "{module}");
            }
        }
    }
    Ok(())
}

/// Removes the compiled classes, as a fresh clone has none.
fn uncompile(dir: &Path) -> Result {
    for module in ["core", "web", "plain"] {
        std::fs::remove_dir_all(dir.join(module).join("out"))?;
    }
    Ok(())
}

#[test]
fn an_uncompiled_build_is_an_error_when_java_is_asked_for() -> Result {
    let dir = repository("asked", &format!("{JAVA}{RULES}"))?;
    uncompile(&dir)?;
    let output = cruise(&dir, &["ui"])?;
    let _ = std::fs::remove_dir_all(&dir);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(
        stderr.contains("`mvn compile`"),
        "the fix is named: {stderr}"
    );
    Ok(())
}

#[test]
fn an_uncompiled_build_that_is_only_found_is_a_warning_beside_another_language() -> Result {
    let dir = repository("found", RULES)?;
    uncompile(&dir)?;
    // The rule over the Java half now matches nothing, which is never a pass (ADR-0007).
    let vacuous = cruise(&dir, &["ui"])?;
    std::fs::write(
        dir.join("rulebearing.yaml"),
        format!("{RULES}allowEmpty: [web-not-to-money]\n"),
    )?;
    let output = cruise(&dir, &["-T", "json", "ui"])?;
    // Nothing else was read, so there is nothing to answer with.
    std::fs::remove_dir_all(dir.join("ui"))?;
    let alone = cruise(&dir, &["."])?;
    let _ = std::fs::remove_dir_all(&dir);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(stderr.contains("Java is not in the graph"), "{stderr}");
    assert_eq!(vacuous.status.code(), Some(2));
    let result: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(violations(&result), ["app-not-to-lib"]);
    assert_eq!(alone.status.code(), Some(2));
    Ok(())
}

/// `ArchUnit`'s `DoNotIncludePackageInfos`, and any other file left out: no rule judges what it
/// declares, what its code uses does not count, and it is still known as another type's target.
#[test]
fn an_excluded_file_is_judged_by_no_rule() -> Result {
    const ELEMENTS: &str = "rules:
  elements:
    - name: every-type
      severity: error
      comment: \"adr:0042\"
      select: { kind: type }
      should: { haveName: Nothing }
    - name: every-member
      severity: error
      comment: \"adr:0042\"
      select: { kind: member }
      should: { haveName: nothing }
    - name: no-orders
      severity: error
      comment: \"adr:0042\"
      select: { kind: type }
      should: { not: { dependOnAny: { kind: type, where: { haveName: Order } } } }
";
    let exclude =
        |pattern: &str| format!("{JAVA}options: {{ exclude: \"{pattern}\" }}\n{ELEMENTS}");
    let dir = repository("exclude", &format!("{JAVA}{ELEMENTS}"))?;
    let judged = |rule: &str| -> Result<Vec<String>> {
        let output = cruise(&dir, &["-T", "json", "ui"])?;
        let result: Value = serde_json::from_slice(&output.stdout)?;
        Ok(result["summary"]["violations"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| v["rule"]["name"] == rule)
            .filter_map(|v| v["to"].as_str().map(str::to_owned))
            .collect())
    };
    let info = "com.shop.core.package-info".to_owned();
    let order = |all: &[String]| all.iter().any(|n| n.starts_with("com.shop.core.Order"));
    let depends = judged("no-orders")?;
    assert!(judged("every-type")?.contains(&info));
    assert!(order(&judged("every-member")?));

    std::fs::write(
        dir.join("rulebearing.yaml"),
        exclude("package-info|/Order[.]java"),
    )?;
    let types = judged("every-type")?;
    assert!(!types.contains(&info) && !order(&types), "{types:?}");
    assert!(
        types.contains(&"com.shop.core.Money".to_owned()),
        "{types:?}"
    );
    let members = judged("every-member")?;
    assert!(!order(&members), "{members:?}");
    let others: Vec<String> = depends
        .iter()
        .filter(|n| !order(&[(*n).clone()]))
        .cloned()
        .collect();
    assert!(!others.is_empty(), "{depends:?}");
    assert_eq!(judged("no-orders")?, others, "still another type's target");
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}
