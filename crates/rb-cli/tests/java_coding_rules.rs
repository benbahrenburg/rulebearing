//! `extends: rulebearing:java-coding-rules` alone, over compiled classes: each of its rules finds
//! the classes that break it, whichever part of the rule they break, and none that does not.
//!
//! - Plan: [0006, Step 6](../../../docs/plans/pending/0006-java-archunit.md#step-6-layered-onion-modules-plantuml-considering-the-coding-rules-preset-6c)
//! - Decisions: [ADR-0041](../../../docs/adr/0041-java-is-the-fourth-language.md),
//!   [ADR-0043](../../../docs/adr/0043-archunit-vocabulary-in-the-graph-and-the-rules.md)
//! - Requirements: [FR-CFG-06](../../../docs/prd.md#fr-cfg-06),
//!   [FR-RULE-11](../../../docs/prd.md#fr-rule-11)
#![cfg(feature = "extract-java")]

use std::collections::BTreeMap;
use std::error::Error;
use std::path::Path;
use std::process::Command;

use serde_json::Value;

/// What each rule finds in `fixtures/java-coding-rules`, without `com.shop.`. A class of the
/// fixture that is not here breaks nothing.
const FOUND: &[(&str, &[&str])] = &[
    (
        "assertions-should-have-detail-message",
        &["assertions.AssertsBare"],
    ),
    (
        "no-classes-should-depend-upper-packages",
        &["upper.lower.UsesUpper"],
    ),
    (
        "no-deprecated-api",
        &[
            "deprecated.UsesDeprecated$Class",
            "deprecated.UsesDeprecated$Constructor",
            "deprecated.UsesDeprecated$Field",
            "deprecated.UsesDeprecated$Method",
        ],
    ),
    (
        "no-direct-calls-to-own-transactional-methods",
        &[
            "proxy.CallsJakarta",
            "proxy.CallsJavax",
            "proxy.CallsSpring",
        ],
    ),
    (
        "no-field-injection",
        &[
            "injection.Injected.autowired",
            "injection.Injected.guice",
            "injection.Injected.jakarta",
            "injection.Injected.jakartaResource",
            "injection.Injected.javax",
            "injection.Injected.javaxResource",
            "injection.Injected.value",
        ],
    ),
    (
        "no-generic-exceptions",
        &[
            "exceptions.Throws",
            "exceptions.Throws$ThrowsRuntime",
            "exceptions.Throws$ThrowsThrowable",
        ],
    ),
    ("no-java-util-logging", &["logging.LogsWithJul"]),
    ("no-jodatime", &["joda.UsesJoda"]),
    (
        "no-standard-streams",
        &[
            "streams.Prints",
            "streams.Prints$OwnTrace",
            "streams.Prints$ToErr",
            "streams.Prints$Trace",
            "streams.PrintsWithIo",
        ],
    ),
    (
        "old-date-and-time-classes-should-not-be-used",
        &[
            "dates.OldDates$SqlDate",
            "dates.OldDates$SqlTime",
            "dates.OldDates$SqlTimestamp",
            "dates.OldDates$UtilCalendar",
            "dates.OldDates$UtilDate",
        ],
    ),
];

#[test]
fn each_rule_finds_what_breaks_it_and_nothing_else() -> Result<(), Box<dyn Error>> {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/java-coding-rules");
    let output = Command::new(env!("CARGO_BIN_EXE_rulebearing"))
        .args(["cruise", "--no-progress", "--no-cache", "-T", "json", "."])
        .current_dir(fixture)
        .output()?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    let result: Value =
        serde_json::from_slice(&output.stdout).map_err(|e| format!("{e}: {stderr}"))?;
    assert!(
        result.pointer("/summary/vacuousRules").is_none(),
        "{result}"
    );
    let mut found: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for violation in result["summary"]["violations"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let object = violation["to"].as_str().unwrap_or_default();
        found
            .entry(violation["rule"]["name"].as_str().unwrap_or_default())
            .or_default()
            .push(object.trim_start_matches("com.shop."));
    }
    for objects in found.values_mut() {
        objects.sort_unstable();
    }
    let want: BTreeMap<&str, Vec<&str>> = FOUND.iter().map(|(r, o)| (*r, o.to_vec())).collect();
    assert_eq!(found, want);
    Ok(())
}
