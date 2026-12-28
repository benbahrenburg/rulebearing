//! The class-file reader against `javap`, the JDK's own reader, over a class compiled by each
//! JDK that has a snapshot.
//!
//! - Plan: [0006, Step 2](../../../docs/plans/pending/0006-java-archunit.md#step-2-the-class-file-reader-the-jar-reader-and-the-jdk-snapshots-6b)
//! - Requirement: [FR-EXT-JV-02](../../../docs/prd.md#fr-ext-jv-02)
//! - Fixtures: `tools/build-fixtures.sh`

use std::path::{Path, PathBuf};

use rb_extract_java::classfile::code::Reference;
use rb_extract_java::classfile::{ClassFile, read_class};

type Test = Result<(), Box<dyn std::error::Error>>;

const VERSIONS: [(&str, u16); 5] = [("8", 52), ("11", 55), ("17", 61), ("21", 65), ("25", 69)];

fn folder(version: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/forms")
        .join(version)
}

/// A reference as `javap -c` prints it after `//`.
fn printed(class: &ClassFile, reference: &Reference) -> Option<String> {
    let member = |kind: &str, m: &rb_extract_java::classfile::pool::MemberRef| {
        let name = if m.name.starts_with('<') {
            format!("\"{}\"", m.name)
        } else {
            m.name.clone()
        };
        if m.owner.replace('/', ".") == class.name {
            format!("{kind} {name}:{}", m.descriptor)
        } else {
            format!("{kind} {}.{name}:{}", m.owner, m.descriptor)
        }
    };
    Some(match reference {
        Reference::Get(m) | Reference::Set(m) => member("Field", m),
        Reference::Call(m) => member("Method", m),
        Reference::InstanceOf(c) | Reference::ClassLiteral(c) => {
            if c.starts_with('[') {
                format!("class \"{c}\"")
            } else {
                format!("class {c}")
            }
        }
        _ => return None,
    })
}

/// Per method, its descriptor and the references `javap` lists, in order.
fn listed(text: &str) -> Vec<(String, Vec<String>)> {
    const READ: [&str; 10] = [
        "getfield",
        "putfield",
        "getstatic",
        "putstatic",
        "invokevirtual",
        "invokespecial",
        "invokestatic",
        "invokeinterface",
        "instanceof",
        "ldc",
    ];
    let mut found: Vec<(String, Vec<String>)> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(descriptor) = line.strip_prefix("descriptor: ") {
            found.push((descriptor.to_owned(), Vec::new()));
            continue;
        }
        let Some((instruction, comment)) = line.split_once("// ") else {
            continue;
        };
        let opcode = instruction.split_whitespace().nth(1).unwrap_or_default();
        let is_class = comment.starts_with("class ");
        let constant = matches!(opcode, "ldc" | "ldc_w") && !is_class;
        if (READ.contains(&opcode) || opcode == "ldc_w")
            && !constant
            && let Some((_, references)) = found.last_mut()
        {
            references.push(comment.replacen("InterfaceMethod ", "Method ", 1));
        }
    }
    found
}

#[test]
fn every_instruction_reads_as_javap_prints_it() -> Test {
    for (version, major) in VERSIONS {
        let folder = folder(version);
        let text = std::fs::read_to_string(folder.join("Forms.javap"))?;
        let mut read = Vec::new();
        for name in ["Forms.class", "Forms$Reader.class"] {
            let class = read_class(&std::fs::read(folder.join(name))?)?;
            assert_eq!(class.major, major);
            assert_eq!(class.source_file.as_deref(), Some("Forms.java"));
            for field in &class.fields {
                read.push((field.ty.to_string(), Vec::new()));
            }
            for method in &class.methods {
                let references = method
                    .body
                    .iter()
                    .flat_map(|b| &b.references)
                    .filter_map(|l| printed(&class, &l.reference))
                    .collect();
                read.push((method.descriptor.clone(), references));
            }
        }
        let listed = listed(&text);
        assert_eq!(read, listed, "Java {version}");
        let references: usize = listed.iter().map(|(_, r)| r.len()).sum();
        assert!(references > 30, "Java {version}: {references}");
    }
    Ok(())
}

#[test]
fn lambdas_method_references_and_catches_are_told_apart() -> Test {
    for (version, _) in VERSIONS {
        let class = read_class(&std::fs::read(folder(version).join("Forms.class"))?)?;
        let run = class
            .methods
            .iter()
            .find(|m| m.name == "run")
            .and_then(|m| m.body.as_ref())
            .ok_or("run has a body")?;
        let count = |wanted: fn(&Reference) -> bool| {
            run.references
                .iter()
                .filter(|l| wanted(&l.reference))
                .count()
        };
        assert_eq!(count(|r| matches!(r, Reference::Lambda(_))), 1, "{version}");
        assert_eq!(
            count(|r| matches!(r, Reference::MethodReference(m) if m.name == "run")),
            1,
            "{version}"
        );
        // String concatenation is an invokedynamic from Java 9.
        assert_eq!(
            count(|r| matches!(r, Reference::Dynamic(_))),
            0,
            "{version}"
        );
        let catches: Vec<&str> = run
            .references
            .iter()
            .filter_map(|l| match &l.reference {
                Reference::Catch(class) => Some(class.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            catches,
            [
                "java/lang/InterruptedException",
                "java/lang/IllegalStateException"
            ],
            "{version}"
        );
        assert_eq!(run.first_line, Some(11), "{version}");
    }
    Ok(())
}

#[test]
fn a_class_file_cut_anywhere_is_an_error() -> Test {
    let bytes = std::fs::read(folder("21").join("Forms.class"))?;
    for end in 0..bytes.len() {
        assert!(read_class(&bytes[..end]).is_err(), "cut at {end}");
    }
    Ok(())
}
