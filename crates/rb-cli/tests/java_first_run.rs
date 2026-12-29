//! The first ten minutes on a Java repository: `init` finds the build and proposes the layers its
//! packages name, `place` says which package takes a new class, and `--affected` follows a
//! changed file to what uses it.
//!
//! - Plan: [0006, Step 11](../../../docs/plans/pending/0006-java-archunit.md#step-11-presets-init-place-the-cache-key-the-self-check-the-documentation-6g)
//! - Requirements: [FR-CLI-08](../../../docs/prd.md#fr-cli-08),
//!   [FR-CLI-02](../../../docs/prd.md#fr-cli-02), [FR-CLI-05](../../../docs/prd.md#fr-cli-05)
//! - Decisions: [ADR-0041](../../../docs/adr/0041-java-is-the-fourth-language.md),
//!   [ADR-0087](../../../docs/adr/0087-layers-by-name-and-a-graph-narrowed-by-type.md)
//! - Fixture: `crates/rb-extract-java/tests/fixtures/layers`, built by that crate's
//!   `tools/build-fixtures.sh`
#![cfg(feature = "extract-java")]

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const DOMAIN: &str = "core/src/main/java/com/shop/domain";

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

/// A scratch folder with the layered build under `under`.
fn repository(tag: &str, under: &str) -> Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("rb-cli-java-first-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copy(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../rb-extract-java/tests/fixtures/layers"),
        &dir.join(under),
    )?;
    Ok(dir)
}

/// `program` in `dir`, without the variables git sets for a hook.
fn isolated(program: &str, dir: &Path) -> Command {
    let mut command = Command::new(program);
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    command.current_dir(dir);
    command
}

fn run(dir: &Path, args: &[&str]) -> Result<Output> {
    Ok(isolated(env!("CARGO_BIN_EXE_rulebearing"), dir)
        .args(args)
        .env("SOURCE_DATE_EPOCH", "1790000000")
        .output()?)
}

fn ok(output: &Output) -> Result<String> {
    if output.status.code() == Some(0) {
        Ok(String::from_utf8(output.stdout.clone())?)
    } else {
        Err(format!(
            "exit {:?}: {}{}",
            output.status.code(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
        .into())
    }
}

fn git(dir: &Path, args: &[&str]) -> Result {
    let output = isolated("git", dir)
        .args([
            "-c",
            "user.name=rulebearing",
            "-c",
            "user.email=rulebearing@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .output()?;
    ok(&output).map(|_| ())
}

#[test]
fn a_maven_build_proposes_the_layers_its_packages_name() -> Result {
    let dir = repository("root", "")?;
    let proposal = ok(&run(&dir, &["init", "--dry-run", "--owner", "@me"])?)?;
    for expected in [
        "# Found: Java.\n",
        "extends: [rulebearing:java, rulebearing:recommended]\nrules:\n",
        "- name: domain-not-to-outer-layers\n",
        "- name: application-not-to-outer-layers\n",
        "- name: infrastructure-not-to-outer-layers\n",
        r#"to: { namespace: "^com\\.shop\\.(application|infrastructure|web)(\\.|$)" }"#,
    ] {
        assert!(proposal.contains(expected), "{expected}: {proposal}");
    }
    ok(&run(&dir, &["init", "--owner", "@me"])?)?;
    ok(&run(&dir, &["cruise", "--no-progress", "."])?)?;
    // The rules hold: a class of the domain that is said to use the web layer is refused.
    let refused = run(
        &dir,
        &[
            "can-import",
            &format!("{DOMAIN}/Order.java"),
            "web/src/main/java/com/shop/web/OrderPage.java",
        ],
    )?;
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    // The language can be named instead of found.
    let named = ok(&run(
        &dir,
        &["init", "--dry-run", "--preset", "java", "--owner", "@me"],
    )?)?;
    assert_eq!(named, proposal);
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn a_build_below_the_root_is_named_beside_another_language() -> Result {
    let dir = repository("below", "backend")?;
    std::fs::write(dir.join("package.json"), "{ \"name\": \"web\" }\n")?;
    std::fs::write(dir.join("a.js"), "import \"./b.js\";\n")?;
    std::fs::write(dir.join("b.js"), "console.log(1);\n")?;
    let proposal = ok(&run(&dir, &["init", "--dry-run", "--owner", "@me"])?)?;
    assert!(
        proposal.contains("# Found: JavaScript, Java.\n")
            && proposal.contains("extends: rulebearing:recommended\nlanguages:\n  java: {}\n")
            && proposal.contains("- name: domain-not-to-outer-layers\n"),
        "{proposal}"
    );
    ok(&run(&dir, &["init", "--owner", "@me"])?)?;
    ok(&run(&dir, &["cruise", "--no-progress", "."])?)?;
    // Without its classes, it is no condition of the front end's run.
    for module in ["core", "web"] {
        std::fs::remove_dir_all(dir.join("backend").join(module).join("out"))?;
    }
    let unbuilt = ok(&run(&dir, &["init", "--dry-run", "--owner", "@me"])?)?;
    assert!(unbuilt.contains("# Found: JavaScript.\n"), "{unbuilt}");
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn an_unbuilt_build_names_the_command() -> Result {
    let dir = repository("unbuilt", "")?;
    for module in ["core", "web"] {
        std::fs::remove_dir_all(dir.join(module).join("out"))?;
    }
    let output = run(&dir, &["init", "--dry-run"])?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("`mvn compile`"), "{stderr}");
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn place_offers_the_packages_a_new_class_may_be_in() -> Result {
    let dir = repository("place", "")?;
    ok(&run(&dir, &["init", "--owner", "@me"])?)?;
    let show = "core/src/main/java/com/shop/application/ShowOrder.java";
    let answer = ok(&run(
        &dir,
        &["place", "--language", "java", "--imports", show, "--json"],
    )?)?;
    let answer: Value = serde_json::from_str(&answer)?;
    assert_eq!(answer["module"], "NewModule.java");
    assert_eq!(
        answer["legal"],
        serde_json::json!([
            "core/src/main/java/com/",
            "core/src/main/java/com/shop/",
            "core/src/main/java/com/shop/application/",
            "core/src/main/java/com/shop/infrastructure/",
            "web/src/main/java/com/",
            "web/src/main/java/com/shop/",
            "web/src/main/java/com/shop/web/",
        ]),
        "{answer}"
    );
    assert_eq!(
        answer["illegal"],
        serde_json::json!([{
            "folder": format!("{DOMAIN}/"),
            "rules": ["domain-not-to-outer-layers"],
        }]),
        "{answer}"
    );
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn affected_follows_a_changed_file_to_what_uses_it() -> Result {
    let dir = repository("affected", "")?;
    ok(&run(&dir, &["init", "--owner", "@me"])?)?;
    git(&dir, &["init", "--quiet"])?;
    git(&dir, &["add", "--all"])?;
    git(&dir, &["commit", "--quiet", "--message", "one"])?;
    let changed = dir.join(format!("{DOMAIN}/Orders.java"));
    let text = std::fs::read_to_string(&changed)?;
    std::fs::write(&changed, format!("// Changed.\n{text}"))?;
    let output = ok(&run(
        &dir,
        &[
            "cruise",
            "--no-progress",
            "-T",
            "json",
            "--affected",
            "HEAD",
            ".",
        ],
    )?)?;
    let result: Value = serde_json::from_str(&output)?;
    let sources: Vec<&str> = result["modules"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["language"] == "java" && m["followable"] != false)
        .filter_map(|m| m["source"].as_str())
        .collect();
    assert_eq!(
        sources,
        [
            "core/src/main/java/com/shop/application/ShowOrder.java",
            "core/src/main/java/com/shop/domain/Orders.java",
            "core/src/main/java/com/shop/infrastructure/FixedOrders.java",
            "web/src/main/java/com/shop/web/OrderPage.java",
        ],
        "not Order.java, which Orders.java uses"
    );
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}
