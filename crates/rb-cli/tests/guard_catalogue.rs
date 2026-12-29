//! The guard catalogue's files against the schemas they claim to follow.
//!
//! - Plan: [plan 0005 § 1.3](../../../docs/plans/implemented/0005-guard-catalogue.md#13-requirements-traceability)
//!   (the skeleton validates against `schema/config-v1.json`; each converted file against
//!   dependency-cruiser's) and [§ 1.9](../../../docs/plans/implemented/0005-guard-catalogue.md#19-risks)
//!   (a graph that drifts from what an extractor writes)
//! - Decisions: [ADR-0004](../../../docs/adr/0004-graph-document-is-cruise-result-superset.md),
//!   [ADR-0005](../../../docs/adr/0005-native-config-superset-and-compat.md)
//! - Requirements: [FR-CFG-02](../../../docs/prd.md#fr-cfg-02), [FR-CFG-05](../../../docs/prd.md#fr-cfg-05)
//!
//! `cookbook/guards/run.sh` runs the recipes; this checks the shape of what it reads.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn json(path: &Path) -> Result<Value> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(serde_json::from_str(&text)?)
}

/// The first three schema errors for `value`, each with its JSON pointer.
fn errors(schema: &jsonschema::Validator, value: &Value) -> Vec<String> {
    schema
        .iter_errors(value)
        .take(3)
        .map(|e| format!("{}: {e}", e.instance_path()))
        .collect()
}

fn upstream(name: &str) -> Result<jsonschema::Validator> {
    let schemas = root().join("conformance/dependency-cruiser/fixtures/schemas");
    Ok(jsonschema::draft7::new(&json(&schemas.join(name))?)?)
}

fn native() -> Result<jsonschema::Validator> {
    Ok(jsonschema::validator_for(&json(
        &root().join("schema/config-v1.json"),
    )?)?)
}

/// Every recipe's folder, sorted.
fn fixtures() -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(root().join("cookbook/guards"))? {
        let path = entry?.path();
        if path.join("rulebearing.yaml").is_file() {
            found.push(path);
        }
    }
    found.sort();
    assert!(found.len() >= 30, "only {} recipes", found.len());
    Ok(found)
}

/// A scratch folder with the recipe's own dependency-cruiser file, when it extends one.
fn tempdir(fixture: &Path) -> Result<PathBuf> {
    let slug = fixture.file_name().unwrap_or_default().to_string_lossy();
    let dir =
        std::env::temp_dir().join(format!("rb-guard-catalogue-{slug}-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let extended = fixture.join(".dependency-cruiser.json");
    if extended.is_file() {
        std::fs::copy(extended, dir.join(".dependency-cruiser.json"))?;
    }
    Ok(dir)
}

#[test]
fn every_recipe_and_the_page_s_skeleton_are_native_configurations() -> Result {
    let schema = native()?;
    for dir in fixtures()? {
        let text = std::fs::read_to_string(dir.join("rulebearing.yaml"))?;
        let found = errors(&schema, &rb_config::yaml::from_str(&text)?);
        assert!(found.is_empty(), "{}: {found:?}", dir.display());
    }

    let page = std::fs::read_to_string(root().join("docs/guards.md"))?;
    let skeleton = page
        .split_once("```yaml skeleton\n")
        .and_then(|(_, rest)| rest.split_once("```\n"))
        .map(|(block, _)| block)
        .ok_or("docs/guards.md has no `yaml skeleton` block")?;
    let value: Value = rb_config::yaml::from_str(skeleton)?;
    let found = errors(&schema, &value);
    assert!(found.is_empty(), "the skeleton: {found:?}");
    // The skeleton names every rule family the schema has, so a new family cannot be left out.
    let families = value["rules"].as_object().ok_or("no rules")?;
    for family in [
        "dependencies",
        "layers",
        "independence",
        "ratchets",
        "elements",
        "slices",
        "diagrams",
    ] {
        assert!(families.contains_key(family), "no {family}");
    }
    Ok(())
}

#[test]
fn every_graph_is_a_cruise_result() -> Result {
    let ours = jsonschema::validator_for(&json(&root().join("schema/v1.json"))?)?;
    let schema = upstream("cruise-result.schema.json")?;
    let mut upstream_checked = 0;
    for dir in fixtures()? {
        let graph = json(&dir.join("graph.json"))?;
        let found = errors(&ours, &graph);
        assert!(found.is_empty(), "{}: {found:?}", dir.display());
        // Upstream has no .NET dependency type (`framework`) and no Python module system (`py`), so
        // only our schema can hold those graphs.
        let beyond_upstream = |m: &Value| m["language"] == "dotnet" || m["language"] == "python";
        if graph["modules"]
            .as_array()
            .is_some_and(|m| m.iter().any(beyond_upstream))
        {
            continue;
        }
        upstream_checked += 1;
        // --strict-schema strips Rulebearing's additions, which upstream's schema refuses.
        let output = Command::new(env!("CARGO_BIN_EXE_rulebearing"))
            .args(["fmt", "-T", "json", "--strict-schema", "graph.json"])
            .current_dir(&dir)
            .output()?;
        let value = serde_json::from_slice(&output.stdout).map_err(|e| {
            let stderr = String::from_utf8_lossy(&output.stderr);
            format!("{}: {e}: {stderr}", dir.display())
        })?;
        let found = errors(&schema, &value);
        assert!(found.is_empty(), "{}: {found:?}", dir.display());
    }
    assert!(upstream_checked >= 23, "only {upstream_checked} graphs");
    Ok(())
}

#[test]
fn every_converted_recipe_is_a_dependency_cruiser_configuration() -> Result {
    let schema = upstream("configuration.schema.json")?;
    let mut converted = 0;
    for dir in fixtures()? {
        let path = dir.join("converted/.dependency-cruiser.json");
        if !path.is_file() {
            continue;
        }
        converted += 1;
        // dependency-cruiser validates the file with its `extends` merged. A `converted/` file
        // extends what the recipe does, so it is merged from beside the recipe.
        let merged = {
            let scratch = tempdir(&dir)?;
            std::fs::copy(&path, scratch.join("converted.json"))?;
            let loaded = rb_config::load::merged(
                &scratch.join("converted.json"),
                &rb_config::load::LoadOptions::default(),
            );
            std::fs::remove_dir_all(&scratch)?;
            loaded.map_err(|e| format!("{}: {e}", path.display()))?
        };
        let found = errors(&schema, &Value::Object(merged));
        assert!(found.is_empty(), "{}: {found:?}", path.display());
    }
    // The sixteen dependency-layer recipes of the quality and convention families, at least.
    assert!(converted >= 16, "only {converted} converted recipes");
    Ok(())
}
