//! `extends: rulebearing:quality` alone: each of its rules fires on the guard catalogue's graph for
//! that guard, none is vacuous there, and its examples and lint are clean.
//!
//! - Plan: [plan 0005, Step 7](../../../docs/plans/implemented/0005-guard-catalogue.md#step-7-the-preset-decision-and-if-taken-rulebearingquality-5c)
//! - Decisions: [ADR-0086](../../../docs/adr/0086-rulebearing-quality-is-an-opt-in-preset.md),
//!   [ADR-0007](../../../docs/adr/0007-vacuous-rules-fail-by-default.md)
//! - Requirements: [FR-CFG-06](../../../docs/prd.md#fr-cfg-06), [FR-REACH-04](../../../docs/prd.md#fr-reach-04)
//!
//! The same line runs over the three layer 5 oracles every night
//! (`conformance/dependency-cruiser/scripts/run-layer-5.sh`).

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

/// A folder of its own holding `rulebearing.yaml` with the one `extends` line.
fn scratch(name: &str) -> Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("rb-quality-preset-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("rulebearing.yaml"),
        "extends: rulebearing:quality\n",
    )?;
    Ok(dir)
}

fn run(dir: &Path, args: &[&str]) -> Result<Output> {
    Ok(Command::new(env!("CARGO_BIN_EXE_rulebearing"))
        .args(args)
        .current_dir(dir)
        .output()?)
}

/// The violations of `rule` over a graph, as `from -> to`.
fn found(dir: &Path, graph: &Path, rule: &str) -> Result<Vec<String>> {
    let graph = graph.to_string_lossy();
    let output = run(dir, &["cruise", "-T", "json", "--graph", &graph])?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    let result: Value =
        serde_json::from_slice(&output.stdout).map_err(|e| format!("{graph}: {e}: {stderr}"))?;
    assert_eq!(output.status.code(), Some(0), "{graph}: {stderr}");
    assert!(
        result.pointer("/summary/vacuousRules").is_none(),
        "{graph}: {}",
        result["summary"]["vacuousRules"]
    );
    Ok(result["summary"]["violations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| v["rule"]["name"] == rule)
        .map(|v| {
            format!(
                "{} -> {}",
                v["from"].as_str().unwrap_or_default(),
                v["to"].as_str().unwrap_or_default()
            )
        })
        .collect())
}

#[test]
fn each_rule_fires_on_its_recipe_s_graph() -> Result {
    let dir = scratch("fires")?;
    let guards = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../cookbook/guards");
    for (rule, recipe) in [
        ("no-folder-cycles", "no-folder-cycles"),
        ("no-hub-modules", "no-hub-modules"),
        ("no-copyleft-dependencies", "no-copyleft-in-product"),
    ] {
        let edges = found(&dir, &guards.join(recipe).join("graph.json"), rule)?;
        assert!(!edges.is_empty(), "{rule} finds nothing in {recipe}");
        assert!(
            edges.iter().all(|e| !e.starts_with("node_modules")),
            "{rule}: {edges:?}"
        );
    }
    std::fs::remove_dir_all(dir)?;
    Ok(())
}

/// The licence rule over one package under `licence`, imported as `kind`.
fn licensed(dir: &Path, licence: &str, kind: &str) -> Result<usize> {
    let module = |source: &str, dependencies: Value| serde_json::json!({ "source": source, "valid": true, "dependents": [], "dependencies": dependencies });
    let graph = serde_json::json!({
        "modules": [
            module("src/a.ts", serde_json::json!([{
                "module": "chart", "moduleSystem": "es6", "dynamic": false, "exoticallyRequired": false,
                "resolved": "node_modules/chart/index.js", "coreModule": false, "followable": false,
                "couldNotResolve": false, "circular": false, "valid": true, "dependencyTypes": [kind],
                "license": licence
            }])),
            module("node_modules/chart/index.js", serde_json::json!([])),
        ],
        "summary": { "violations": [], "error": 0, "warn": 0, "info": 0, "ignore": 0,
            "totalCruised": 2, "totalDependenciesCruised": 1, "optionsUsed": {} }
    });
    let path = dir.join("graph.json");
    std::fs::write(&path, graph.to_string())?;
    Ok(found(dir, &path, "no-copyleft-dependencies")?.len())
}

#[test]
fn the_licence_rule_spares_dual_licences_and_dev_dependencies() -> Result {
    let dir = scratch("licence")?;
    for (licence, kind, expected) in [
        ("GPL-3.0-or-later", "npm", 1),
        ("AGPL-3.0", "npm", 1),
        ("LGPL-2.1", "npm", 1),
        ("SSPL-1.0", "npm", 1),
        ("GPL-2.0 OR GPL-3.0", "npm", 1),
        ("MIT AND GPL-3.0", "npm", 1),
        ("(MIT OR GPL-3.0-or-later)", "npm", 0),
        ("GPL-2.0 OR Apache-2.0", "npm", 0),
        ("MIT", "npm", 0),
        ("GPL-3.0", "npm-dev", 0),
    ] {
        assert_eq!(licensed(&dir, licence, kind)?, expected, "{licence} {kind}");
    }
    std::fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn its_examples_and_its_lint_are_clean() -> Result {
    let dir = scratch("lint")?;
    let test = run(&dir, &["test"])?;
    let report = String::from_utf8_lossy(&test.stdout);
    assert_eq!(test.status.code(), Some(0), "{report}");
    assert!(
        report.ends_with("\n3 rule(s) with examples, 0 failing; 0 rule(s) without examples\n"),
        "{report}"
    );
    let lint = run(&dir, &["config", "lint", "--require-comment-token"])?;
    assert_eq!(
        lint.status.code(),
        Some(0),
        "{}{}",
        String::from_utf8_lossy(&lint.stdout),
        String::from_utf8_lossy(&lint.stderr)
    );
    std::fs::remove_dir_all(dir)?;
    Ok(())
}
