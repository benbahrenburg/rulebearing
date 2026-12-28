//! `extends: rulebearing:recommended`: its `no-circular` keeps the promise of its `fix` text, that
//! a cycle closed only through a type-only import does not count.
//!
//! - Plan: [Wave 1, Step 3](../../../docs/plans/implemented/0001-wave-1-typescript-parity.md),
//!   [plan 0005, Step 1](../../../docs/plans/implemented/0005-guard-catalogue.md#step-1-fixture-layout-the-runner-and-the-first-recipe-5a)
//!   (the recipe whose graph this reads)
//! - Requirements: [FR-CFG-06](../../../docs/prd.md#fr-cfg-06), [FR-RULE-01](../../../docs/prd.md#fr-rule-01)

use std::error::Error;
use std::path::Path;
use std::process::Command;

use serde_json::Value;

/// The recipe's graph holds a cycle of ordinary imports under `src/order/` and one under
/// `src/user/` that closes through `import type`.
#[test]
fn no_circular_reports_the_ordinary_cycle_and_not_the_type_only_one() -> Result<(), Box<dyn Error>>
{
    let dir = std::env::temp_dir().join(format!("rb-recommended-preset-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("rulebearing.yaml"),
        "extends: rulebearing:recommended\n",
    )?;
    let graph =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../cookbook/guards/no-circular/graph.json");
    let output = Command::new(env!("CARGO_BIN_EXE_rulebearing"))
        .args(["cruise", "-T", "json", "--graph"])
        .arg(&graph)
        .current_dir(&dir)
        .output()?;
    std::fs::remove_dir_all(&dir)?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    let result: Value =
        serde_json::from_slice(&output.stdout).map_err(|e| format!("{e}: {stderr}"))?;
    let from: Vec<&str> = result["summary"]["violations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| v["rule"]["name"] == "no-circular")
        .filter_map(|v| v["from"].as_str())
        .collect();
    assert_eq!(from.len(), 1, "{from:?}: {stderr}");
    assert!(from[0].starts_with("src/order/"), "{from:?}");
    Ok(())
}
