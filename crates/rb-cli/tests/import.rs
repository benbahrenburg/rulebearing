//! `rulebearing import archunit | import-linter | eslint` over the fixtures under
//! `tests/fixtures/import/`: each output byte-compared with its `expected.yaml`, repeated for
//! determinism, loaded by the configuration loader, and, for import-linter, run against the
//! fixture tree it came from.
//!
//! - Plan: [Wave 2, Step 11](../../../docs/plans/implemented/0002-wave-2-dotnet-python-element-rules.md#211-step-11-the-three-importers-and-oracle-agreement-2f)
//!   ("importer fixtures per contract kind and per fluent form ..., each with the expected YAML")
//! - Source: [design § import-linter contracts](../../../docs/artifacts/design.md#import-linter-contracts-for-the-python-teams-who-know-them)
//! - Decision: [ADR-0006](../../../docs/adr/0006-embedded-quickjs-config-evaluator.md) (the
//!   `ESLint` configuration stays in the sandbox)
//! - Requirement: [FR-CLI-04](../../../docs/prd.md#fr-cli-04)
//!
//! Regenerate the expected files deliberately with `RB_UPDATE_SNAPSHOTS=1 cargo test -p rb-cli
//! --test import`; the diff is the review. `tests/fixtures/import/README.md` says where each input
//! came from and under which licence.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

const BIN: &str = env!("CARGO_BIN_EXE_rulebearing");

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/import")
}

fn run(dir: &Path, args: &[&str]) -> Result<Output, Box<dyn Error>> {
    Ok(Command::new(BIN).args(args).current_dir(dir).output()?)
}

/// A fresh temporary folder.
fn temp(tag: &str) -> Result<PathBuf, Box<dyn Error>> {
    let dir = std::env::temp_dir().join(format!("rb-cli-import-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Copies a fixture folder, dropping the `.fixture` suffix that keeps an input out of the
/// repository's own linters.
fn copy_tree(from: &Path, to: &Path) -> Result<(), Box<dyn Error>> {
    for entry in std::fs::read_dir(from)? {
        let path = entry?.path();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let target = to.join(name.strip_suffix(".fixture").unwrap_or(&name));
        if path.is_dir() {
            std::fs::create_dir_all(&target)?;
            copy_tree(&path, &target)?;
        } else if name != "expected.yaml" {
            std::fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

/// Runs an import twice in `dir`, checks the two outputs agree, and compares with (or, under
/// `RB_UPDATE_SNAPSHOTS`, writes) `expected`.
fn snapshot(dir: &Path, args: &[&str], expected: &Path) -> Result<String, Box<dyn Error>> {
    let first = run(dir, args)?;
    assert_eq!(
        first.status.code(),
        Some(0),
        "{args:?} in {}: {}",
        dir.display(),
        String::from_utf8_lossy(&first.stderr)
    );
    let second = run(dir, args)?;
    assert_eq!(first.stdout, second.stdout, "{args:?}: two runs differ");
    let text = String::from_utf8(first.stdout)?;
    if std::env::var_os("RB_UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(expected, &text)?;
        return Ok(text);
    }
    let want = std::fs::read_to_string(expected)?;
    assert_eq!(
        text,
        want,
        "{} changed; if that was intended, regenerate with RB_UPDATE_SNAPSHOTS=1",
        expected.display()
    );
    Ok(text)
}

#[test]
fn import_linter_fixtures_match_their_expected_yaml() -> Result<(), Box<dyn Error>> {
    for case in [
        "forbidden",
        "layers",
        "independence",
        "protected",
        "acyclic",
        "own",
        "narrowed",
    ] {
        let dir = fixtures().join("import-linter").join(case);
        let text = snapshot(
            &dir,
            &["import", "import-linter"],
            &dir.join("expected.yaml"),
        )?;
        assert!(
            text.starts_with("# Imported from "),
            "{case}: a header names the source"
        );
    }
    Ok(())
}

#[test]
fn import_linter_reproduces_the_hand_translation_of_its_own_contracts() -> Result<(), Box<dyn Error>>
{
    let dir = fixtures().join("import-linter/own");
    let output = run(
        &dir,
        &["import", "import-linter", "--from", ".importlinter"],
    )?;
    assert_eq!(output.status.code(), Some(0));
    let imported: Value = rb_config::yaml::from_slice(&output.stdout)?;
    let oracle: Value = rb_config::yaml::from_str(&std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../testbeds/oracles/configs/seddonym__import-linter.yaml"),
    )?)?;
    assert_eq!(imported["languages"], oracle["languages"]);
    assert_eq!(
        imported["rules"], oracle["rules"],
        "the import must reproduce testbeds/oracles/configs/seddonym__import-linter.yaml"
    );
    Ok(())
}

/// A violation as `(rule, from, to)`.
type Violation = (String, String, String);

/// Every error violation of a cruise.
fn errors(dir: &Path, paths: &[&str]) -> Result<Vec<Violation>, Box<dyn Error>> {
    let mut args = vec!["cruise", "-T", "json", "--no-progress"];
    args.extend_from_slice(paths);
    let output = run(dir, &args)?;
    let result: Value = serde_json::from_slice(&output.stdout).map_err(|e| {
        format!(
            "{e}: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })?;
    let mut found: Vec<Violation> = result["summary"]["violations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| v["rule"]["severity"] == "error")
        .map(|v| {
            (
                v["rule"]["name"].as_str().unwrap_or_default().to_owned(),
                v["from"].as_str().unwrap_or_default().to_owned(),
                v["to"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    found.sort();
    Ok(found)
}

/// Imports a fixture's contracts into a copy of its tree and cruises it.
fn gate(case: &str, paths: &[&str]) -> Result<Vec<Violation>, Box<dyn Error>> {
    let dir = temp(case)?;
    copy_tree(&fixtures().join("import-linter").join(case), &dir)?;
    let output = run(
        &dir,
        &["import", "import-linter", "--out", "rulebearing.yaml"],
    )?;
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let found = errors(&dir, paths)?;
    let _ = std::fs::remove_dir_all(&dir);
    Ok(found)
}

#[test]
fn imported_contracts_gate_the_tree_they_came_from() -> Result<(), Box<dyn Error>> {
    // `forbidden`: history.py reaches payments; checkout.py does too, but only through the import
    // ignore_imports removes from the rule's graph (ADR-0038).
    assert_eq!(
        gate("forbidden", &["src"])?,
        [(
            "no-payments".to_owned(),
            "src/shop/orders/history.py".to_owned(),
            "src/shop/payments/refunds.py".to_owned()
        )]
    );
    // `layers`: billing's domain imports its web layer.
    assert_eq!(
        gate("layers", &["app"])?,
        [(
            "layered:app.billing:domain-to-web".to_owned(),
            "app/billing/domain/__init__.py".to_owned(),
            "app/billing/web/__init__.py".to_owned()
        )]
    );
    // `protected`: the API may import the database; lib/web.py may not.
    let protected = gate("protected", &["lib"])?;
    assert_eq!(protected.len(), 1, "{protected:?}");
    assert_eq!(protected[0].1, "lib/web.py");
    assert_eq!(protected[0].2, "lib/db/__init__.py");
    // `independence`: the one import between features is removed from the graph of `features`,
    // whose ignore_imports names it, and breaks `features-direct`, which names no ignore.
    assert_eq!(
        gate("independence", &["pkg"])?,
        [(
            "features-direct".to_owned(),
            "pkg/features/cart/view.py".to_owned(),
            "pkg/features/search/__init__.py".to_owned()
        )]
    );
    // import-linter's filters (ADR-0038): of the five modules of app/low that reach app/high,
    // a.py goes through the ignored import, d.py only under TYPE_CHECKING, e.py through tools/
    // outside the root package, f.py through app/ns without __init__.py; h.py imports it
    // directly. The protected contract reports no import of app/high: each is by app/mid, ignored,
    // under TYPE_CHECKING, from outside the root package, or from app/ns.
    assert_eq!(
        gate("narrowed", &["app", "tools"])?,
        [(
            "layered:app.low-to-app.high".to_owned(),
            "app/low/h.py".to_owned(),
            "app/high/c.py".to_owned()
        )]
    );
    Ok(())
}

#[test]
fn archunit_fixtures_match_their_expected_yaml() -> Result<(), Box<dyn Error>> {
    for (case, tests) in [
        ("fluent", "tests/RiverBooks.ArchitectureTests"),
        ("netarchtest", "tests/Shop.ArchitectureTests"),
        ("helpers", "tests/Shop.ArchitectureTests"),
    ] {
        let dir = fixtures().join("archunit").join(case);
        snapshot(
            &dir,
            &["import", "archunit", tests],
            &dir.join("expected.yaml"),
        )?;
    }
    Ok(())
}

#[test]
fn java_fixtures_match_their_expected_yaml() -> Result<(), Box<dyn Error>> {
    for (case, tests) in [("shop", "src/test/java"), ("rules", "src/main/java")] {
        let dir = fixtures().join("archunit-java").join(case);
        snapshot(
            &dir,
            &["import", "archunit", tests],
            &dir.join("expected.yaml"),
        )?;
    }
    Ok(())
}

#[test]
fn a_java_rule_of_another_module_is_named_from_the_working_directory() -> Result<(), Box<dyn Error>>
{
    let dir = temp("archunit-modules")?;
    let write = |path: &str, text: &str| -> Result<(), Box<dyn Error>> {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().ok_or("no folder")?)?;
        Ok(std::fs::write(path, text)?)
    };
    write("settings.gradle", "include 'app', 'rules'\n")?;
    write("app/build.gradle", "")?;
    write("app/package.json", "{}")?;
    write("rules/build.gradle", "")?;
    write(
        "rules/src/main/java/com/shop/Rules.java",
        "package com.shop;\nimport com.tngtech.archunit.junit.ArchTest;\nclass Rules {\n  @ArchTest\n  static final Object named = classes().should().haveSimpleNameNotContaining(\"X\");\n}\n",
    )?;
    write(
        "app/src/test/java/com/shop/AppTest.java",
        "package com.shop;\nimport com.tngtech.archunit.junit.ArchTest;\n@AnalyzeClasses(packages = \"com.shop\")\nclass AppTest {\n  @ArchTest\n  static final Object all = ArchTests.in(Rules.class);\n}\n",
    )?;
    let app = dir.join("app");
    let out = run(&app, &["import", "archunit", "src/test/java"])?;
    let stdout = String::from_utf8(out.stdout)?;
    assert!(
        stdout.contains("imported from ../rules/src/main/java/com/shop/Rules.java:5"),
        "{stdout}"
    );
    // A run in a folder of Node packages does not read what npm installed.
    assert!(
        stdout.contains("  exclude:\n    path: \"(^|/)node_modules/\""),
        "{stdout}"
    );
    Ok(())
}

#[test]
fn the_language_of_architecture_tests_is_asked_for_when_a_folder_holds_two()
-> Result<(), Box<dyn Error>> {
    let dir = temp("archunit-two")?;
    std::fs::write(
        dir.join("RulesTest.java"),
        "import com.tngtech.archunit.junit.ArchTest;\nclass RulesTest {\n  @ArchTest\n  static final Object diagram = classes().should(adhereToPlantUmlDiagram(\"shop.puml\", consideringAllDependencies()));\n}\n",
    )?;
    std::fs::write(dir.join("Rules.cs"), "class Rules {}\n")?;
    std::fs::write(dir.join("shop.puml"), "@startuml\n[A] <<..a..>>\n@enduml\n")?;
    let both = run(&dir, &["import", "archunit", "."])?;
    assert_eq!(both.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&both.stderr).contains("--language java"));
    // A path in the configuration is relative to the file it is written to.
    let java = ["import", "archunit", ".", "--language", "java"];
    let stdout = String::from_utf8(run(&dir, &java)?.stdout)?;
    assert!(stdout.contains("adhereTo: shop.puml"), "{stdout}");
    std::fs::create_dir(dir.join("config"))?;
    let mut to_file = java.to_vec();
    to_file.extend(["--out", "config/rules.yaml"]);
    assert_eq!(run(&dir, &to_file)?.status.code(), Some(0));
    let written = std::fs::read_to_string(dir.join("config/rules.yaml"))?;
    assert!(written.contains("adhereTo: \"../shop.puml\""), "{written}");
    // What only Java tests have is refused for C#.
    let csharp = ["import", "archunit", ".", "--language", "csharp"];
    let mut with_properties = csharp.to_vec();
    with_properties.extend(["--properties", "archunit.properties"]);
    let refused = run(&dir, &with_properties)?;
    assert_eq!(refused.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("which C# tests do not have"));
    let mut absent = java.to_vec();
    absent.extend(["--properties", "archunit.properties"]);
    let refused = run(&dir, &absent)?;
    assert_eq!(refused.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("archunit.properties"));
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

/// Found by the .NET oracle harness on phongnguyend/Practical.CleanArchitecture, whose
/// repository also holds TypeScript: an imported `resideInAssembly` rule over every language made
/// the run exit 3. Each imported rule selects .NET objects only, as the test it came from does.
#[test]
fn imported_archunit_rules_select_dotnet_in_a_mixed_language_graph() -> Result<(), Box<dyn Error>> {
    let dir = fixtures().join("archunit/netarchtest");
    let output = run(
        &dir,
        &["import", "archunit", "tests/Shop.ArchitectureTests"],
    )?;
    assert_eq!(output.status.code(), Some(0));
    let imported: Value = rb_config::yaml::from_slice(&output.stdout)?;
    let rules = rb_config::elements::parse_elements(&imported["rules"]["elements"])?;
    assert!(!rules.is_empty());
    let mut document = serde_json::to_value(rb_model::GraphDocument::default())?;
    document["modules"] = serde_json::json!([{
        "source": "web/app.ts", "language": "typescript", "dependencies": [], "valid": true
    }]);
    document["code"] = serde_json::json!({ "types": [
            { "fullName": "Shop.Core.Domain.Order", "name": "Order", "namespace": "Shop.Core.Domain",
              "kind": "class", "language": "dotnet", "assembly": "Shop.Core" },
            { "fullName": "web/app.ts#App", "name": "App", "kind": "class", "language": "typescript",
              "file": "web/app.ts" }
    ] });
    let document: rb_model::GraphDocument = serde_json::from_value(document)?;
    let architecture = rb_rules::elements::Architecture::new(&document);
    let mut unscoped_refused = 0;
    for rule in &rules {
        assert_eq!(
            rule.select.languages,
            [rb_model::Language::Dotnet],
            "{}",
            rule.name
        );
        let verdict = rb_rules::elements::evaluate(&architecture, rule);
        assert!(
            !matches!(
                verdict,
                Err(rb_rules::elements::ElementError::Unanswerable { .. })
            ),
            "{}: {verdict:?}",
            rule.name
        );
        let mut unscoped = rule.clone();
        unscoped.select.languages.clear();
        if matches!(
            rb_rules::elements::evaluate(&architecture, &unscoped),
            Err(rb_rules::elements::ElementError::Unanswerable { .. })
        ) {
            unscoped_refused += 1;
        }
    }
    assert!(
        unscoped_refused > 0,
        "the fixture has a rule only .NET can answer"
    );
    Ok(())
}

#[test]
fn archunit_writes_to_a_file_and_refuses_a_folder_without_tests() -> Result<(), Box<dyn Error>> {
    let out = temp("archunit-out")?;
    let target = out.join("nested/rulebearing.yaml");
    let dir = fixtures().join("archunit/fluent");
    let output = run(
        &dir,
        &[
            "import",
            "archunit",
            "tests/RiverBooks.ArchitectureTests",
            "--out",
            target.to_string_lossy().as_ref(),
        ],
    )?;
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stdout.is_empty());
    let written = std::fs::read_to_string(&target)?;
    assert_eq!(written, std::fs::read_to_string(dir.join("expected.yaml"))?);
    let empty = run(&out, &["import", "archunit", "nested"])?;
    assert_eq!(empty.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&empty.stderr).contains("holds no .java or .cs file"));
    let missing = run(&out, &["import", "archunit", "no-such-folder"])?;
    assert_eq!(missing.status.code(), Some(3));
    let _ = std::fs::remove_dir_all(&out);
    Ok(())
}

#[test]
fn eslint_fixtures_match_their_expected_yaml() -> Result<(), Box<dyn Error>> {
    for case in ["flat", "legacy", "commonjs", "package", "default"] {
        let source = fixtures().join("eslint").join(case);
        let dir = temp(&format!("eslint-{case}"))?;
        copy_tree(&source, &dir)?;
        snapshot(&dir, &["import", "eslint"], &source.join("expected.yaml"))?;
        let _ = std::fs::remove_dir_all(&dir);
    }
    Ok(())
}

#[test]
fn the_eslint_sandbox_still_refuses_node_built_ins() -> Result<(), Box<dyn Error>> {
    let dir = temp("eslint-escape")?;
    for (file, text) in [
        (
            "eslint.config.mjs",
            "import fs from 'fs';\nexport default [{ rules: { x: fs.readFileSync('/etc/passwd', 'utf8') } }];\n",
        ),
        (
            "escape.cjs",
            "const { execSync } = require('child_process');\nmodule.exports = { rules: { x: execSync('id').toString() } };\n",
        ),
        (
            "process.mjs",
            "export default [{ rules: { x: typeof process === 'undefined' ? 'none' : process.env.HOME } }];\n",
        ),
        (
            "node.mjs",
            "import os from 'node:os';\nexport default [{ rules: { x: os.homedir() } }];\n",
        ),
    ] {
        std::fs::write(dir.join(file), text)?;
    }
    for file in ["eslint.config.mjs", "escape.cjs", "node.mjs"] {
        let output = run(&dir, &["import", "eslint", "--from", file])?;
        assert_eq!(output.status.code(), Some(3), "{file} must be refused");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("not available in the configuration sandbox"),
            "{file}: {stderr}"
        );
    }
    // `process` does not exist inside the sandbox, so nothing of the host leaks into the output.
    let output = run(&dir, &["import", "eslint", "--from", "process.mjs"])?;
    assert_eq!(output.status.code(), Some(0));
    // The user's home folder is `HOME` on POSIX and `USERPROFILE` on Windows.
    let stdout = String::from_utf8_lossy(&output.stdout);
    for home in ["HOME", "USERPROFILE"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
    {
        for spelling in [home.clone(), home.replace('\\', "/")] {
            assert!(!stdout.contains(&spelling), "{spelling} leaked: {stdout}");
        }
    }
    let missing = run(&dir, &["import", "eslint", "--from", "absent.js"])?;
    assert_eq!(missing.status.code(), Some(3));
    let none = temp("eslint-none")?;
    let nothing = run(&none, &["import", "eslint"])?;
    assert_eq!(nothing.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&nothing.stderr).contains("--from"));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&none);
    Ok(())
}

#[test]
fn an_eslint_configuration_that_loops_is_stopped() -> Result<(), Box<dyn Error>> {
    let dir = temp("eslint-loop")?;
    std::fs::write(
        dir.join("eslint.config.js"),
        "module.exports = (() => { for (;;) {} })();\n",
    )?;
    let output = run(&dir, &["import", "eslint"])?;
    assert_eq!(output.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&output.stderr).contains("limit"));
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn import_linter_needs_settings() -> Result<(), Box<dyn Error>> {
    let dir = temp("il-none")?;
    std::fs::write(dir.join("setup.cfg"), "[metadata]\nname = x\n")?;
    let output = run(&dir, &["import", "import-linter"])?;
    assert_eq!(output.status.code(), Some(3));
    let named = run(&dir, &["import", "import-linter", "--from", "setup.cfg"])?;
    assert_eq!(named.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&named.stderr).contains("no [importlinter]"));
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

/// A configuration in a subfolder, read with `--from`: its paths are relative to its folder, and
/// the rules written are relative to the working directory the gate runs in.
#[test]
fn an_eslint_configuration_in_a_subfolder_is_written_relative_to_the_working_directory()
-> Result<(), Box<dyn Error>> {
    let source = fixtures().join("eslint/subfolder");
    let dir = temp("eslint-subfolder")?;
    copy_tree(&source, &dir)?;
    let from = ["import", "eslint", "--from", "packages/app/.eslintrc.json"];
    snapshot(&dir, &from, &source.join("expected.yaml"))?;
    for (file, text) in [
        (
            "packages/app/src/server/api.ts",
            "import { b } from '../client/app';\nexport const a = b;\n",
        ),
        ("packages/app/src/client/app.ts", "export const b = 1;\n"),
        (
            "packages/app/features/cart/index.ts",
            "import { s } from '../search';\nexport const cart = s;\n",
        ),
        (
            "packages/app/features/search/index.ts",
            "export const s = 1;\n",
        ),
        (
            "packages/other/src/server/api.ts",
            "import { b } from '../client/app';\nexport const a = b;\n",
        ),
        ("packages/other/src/client/app.ts", "export const b = 1;\n"),
    ] {
        let path = dir.join(file);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, text)?;
    }
    let mut args = from.to_vec();
    args.extend(["--out", "rulebearing.yaml"]);
    let output = run(&dir, &args)?;
    assert_eq!(output.status.code(), Some(0));
    let found = errors(&dir, &["packages"])?;
    let inside = run(
        &dir.join("packages/other"),
        &["import", "eslint", "--from", "../app/.eslintrc.json"],
    )?;
    let _ = std::fs::remove_dir_all(&dir);
    let names: Vec<(&str, &str, &str)> = found
        .iter()
        .map(|(r, f, t)| (r.as_str(), f.as_str(), t.as_str()))
        .collect();
    assert_eq!(
        names,
        [
            (
                "boundaries:feature-to-feature",
                "packages/app/features/cart/index.ts",
                "packages/app/features/search/index.ts"
            ),
            (
                "no-restricted-paths:1",
                "packages/app/src/server/api.ts",
                "packages/app/src/client/app.ts"
            ),
        ]
    );
    assert_eq!(
        inside.status.code(),
        Some(3),
        "an import error, as every importer reports one"
    );
    let stderr = String::from_utf8_lossy(&inside.stderr);
    assert!(stderr.contains("outside the working directory"), "{stderr}");
    Ok(())
}

#[test]
fn imported_eslint_rules_gate_a_typescript_tree() -> Result<(), Box<dyn Error>> {
    let dir = temp("eslint-gate")?;
    copy_tree(&fixtures().join("eslint/flat"), &dir)?;
    for (file, text) in [
        (
            "src/client/app.ts",
            "import { b } from '../server/api';\nimport { c } from '../server/shared/types';\nexport const a = b + c;\n",
        ),
        ("src/server/api.ts", "export const b = 1;\n"),
        ("src/server/shared/types.ts", "export const c = 2;\n"),
        ("src/app/main/index.ts", "export const main = 3;\n"),
        (
            "src/features/cart/index.ts",
            "import { main } from '../../app/main';\nexport const cart = main;\n",
        ),
        (
            "src/features/search/index.ts",
            "import { cart } from '../cart';\nexport const search = cart;\n",
        ),
    ] {
        let path = dir.join(file);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, text)?;
    }
    let output = run(&dir, &["import", "eslint", "--out", "rulebearing.yaml"])?;
    assert_eq!(output.status.code(), Some(0));
    let found = errors(&dir, &["src"])?;
    let _ = std::fs::remove_dir_all(&dir);
    let names: Vec<(&str, &str, &str)> = found
        .iter()
        .map(|(r, f, t)| (r.as_str(), f.as_str(), t.as_str()))
        .collect();
    assert_eq!(
        names,
        [
            (
                "boundaries:feature",
                "src/features/cart/index.ts",
                "src/app/main/index.ts"
            ),
            (
                "boundaries:feature-to-feature",
                "src/features/search/index.ts",
                "src/features/cart/index.ts"
            ),
            (
                "no-restricted-paths:1",
                "src/client/app.ts",
                "src/server/api.ts"
            ),
            (
                "no-restricted-paths:2",
                "src/features/cart/index.ts",
                "src/app/main/index.ts"
            ),
        ]
    );
    Ok(())
}

#[test]
fn a_graph_names_the_types_no_source_declares() -> Result<(), Box<dyn Error>> {
    let out = temp("archunit-graph")?;
    let graph = out.join("cruise.json");
    let mut document = serde_json::to_value(rb_model::GraphDocument::default())?;
    document["code"] = serde_json::json!({
        "types": [{
            "fullName": "RiverBooks.Books.UnknownType",
            "name": "UnknownType",
            "namespace": "RiverBooks.Books",
            "kind": "unavailable",
            "language": "dotnet",
            "referenced": true
        }]
    });
    std::fs::write(&graph, serde_json::to_string(&document)?)?;
    let dir = fixtures().join("archunit/fluent");
    let with = run(
        &dir,
        &[
            "import",
            "archunit",
            "tests/RiverBooks.ArchitectureTests",
            "--graph",
            graph.to_string_lossy().as_ref(),
        ],
    )?;
    assert_eq!(
        with.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&with.stderr)
    );
    let text = String::from_utf8(with.stdout)?;
    assert!(
        text.contains("are: [RiverBooks.Books.UnknownType]"),
        "{text}"
    );
    assert!(text.contains("8 imported"), "{text}");
    std::fs::write(&graph, "not json")?;
    let broken = run(
        &dir,
        &[
            "import",
            "archunit",
            "tests/RiverBooks.ArchitectureTests",
            "--graph",
            graph.to_string_lossy().as_ref(),
        ],
    )?;
    assert_eq!(broken.status.code(), Some(3));
    let _ = std::fs::remove_dir_all(&out);
    Ok(())
}
