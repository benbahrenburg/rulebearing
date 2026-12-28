//! The graph conformance gate 3 evaluates: the classes of `ArchUnit`'s own tests extracted and
//! stored as JSON, so `rb-rules` reads it without depending on an extractor.
//!
//! - Plan: [plan 0006, Step 7](../../../docs/plans/pending/0006-java-archunit.md#step-7-gate-3-harness-and-porting-to-completion-6d)
//! - Decisions: [ADR-0009](../../../docs/adr/0009-conformance-suites-as-specification.md),
//!   [ADR-0010](../../../docs/adr/0010-crate-layout-and-extractor-boundary.md) (the engine
//!   depends on the document, never on an extractor)
//! - Requirement: [NFR-CONF-04](../../../docs/prd.md#nfr-conf-04)
//!
//! `RB_UPDATE_SNAPSHOTS=1 cargo test -p rb-extract-java --test gate3_graphs` rewrites
//! `conformance/archunit/graphs/archunit.json`; the test fails when the committed graph differs
//! from what the extractor now produces. `graphs/jdk.json`, the types of the JDK the tests name,
//! is written by `conformance/archunit/scripts/port.sh`, because the JDK's class files are
//! not ours to commit.

use std::path::Path;

use rb_extract_java::JavaExtractor;
use rb_model::{Extractor, GraphDocument, JavaOptions};
use serde_json::{Value, json};

#[test]
fn the_fixture_graph_is_current() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/archunit");
    let options: JavaOptions = serde_json::from_value(json!({
        "classes": ["classes"],
        "sourceRoots": ["src"],
        "mavenRepository": "none",
        "gradleCache": "none",
    }))?;
    let extraction = JavaExtractor.extract(&[root.join("fixtures")], &options)?;
    let document = GraphDocument {
        modules: extraction.modules,
        code: extraction.code,
        ..GraphDocument::default()
    };
    let text = format!("{}\n", serde_json::to_string(&document)?);
    let path = root.join("graphs/archunit.json");
    if std::env::var_os("RB_UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(&path, &text)?;
    }
    // Compared as JSON: a workspace build turns on serde_json's `preserve_order`, which changes
    // key order but not content.
    let committed: Value = serde_json::from_str(&std::fs::read_to_string(&path)?)?;
    let current: Value = serde_json::from_str(&text)?;
    assert!(
        committed == current,
        "conformance/archunit/graphs/archunit.json is stale; rerun with RB_UPDATE_SNAPSHOTS=1"
    );
    Ok(())
}
