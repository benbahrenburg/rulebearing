//! `module-info.class`: the Java module a build module declares and the ones it requires.
//!
//! - Plan: [0006, Step 11](../../../docs/plans/pending/0006-java-archunit.md#step-11-presets-init-place-the-cache-key-the-self-check-the-documentation-6g)
//!   ("`module-info.class` `requires` edges under `project`")
//! - Requirement: [FR-EXT-JV-02](../../../docs/prd.md#fr-ext-jv-02)
//! - Decisions: [ADR-0042](../../../docs/adr/0042-the-java-class-file-reader-is-hand-written.md),
//!   [ADR-0014](../../../docs/adr/0014-no-invented-cross-language-edges.md)
//! - Specification: Java Virtual Machine Specification § 4.7.25 (the `Module` attribute)
//!
//! The declaration is a module of the graph, `module-info.java`, and each `requires` of a Java
//! module that another module of the build declares is an edge to that declaration, with
//! `dependencyTypes: [project]` and no `dependencyKind`, because no code refers to anything. A
//! module outside the build (`java.sql`, an automatic module's name) makes no edge: what is used
//! of it is an edge of the class that uses it. `ArchUnit` reads no `module-info`, so the code
//! layer has none of this.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use rb_model::{Dependency, DependencyType, ExtractError, Language, Module, ModuleSystem};

use crate::attribute::{Origin, Sources};
use crate::bytes::{Read, Reader};
use crate::classfile::pool::Pool;
use crate::classfile::{ClassFile, attributes};
use crate::discover::{Build, display};
use crate::unreadable;

/// The file a Java module is compiled to.
pub const FILE: &str = "module-info.class";

/// A Java module's declaration.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Declaration {
    /// The module's name.
    pub name: String,
    /// The modules it requires, as written.
    pub requires: Vec<String>,
}

/// Reads a `module-info.class`; `None` when it has no `Module` attribute.
///
/// # Errors
/// When it is truncated or malformed.
pub fn read(bytes: &[u8]) -> Read<Option<Declaration>> {
    let mut r = Reader::new(bytes, "module-info header");
    if r.u32()? != 0xCAFE_BABE {
        return Err(Reader::new(bytes, "class file magic").error());
    }
    r.u32()?;
    let pool = Pool::read(&mut r)?;
    r.reading("module-info");
    // Access flags, this class, its superclass, and no interfaces, fields or methods.
    for _ in 0..6 {
        r.u16()?;
    }
    let mut found = None;
    attributes(&mut r, &pool, |attribute, r| {
        if attribute == b"Module" {
            let mut declaration = Declaration {
                name: pool.module(r.u16()?)?,
                ..Declaration::default()
            };
            r.u32()?;
            for _ in 0..r.u16()? {
                declaration.requires.push(pool.module(r.u16()?)?);
                r.u32()?;
            }
            found = Some(declaration);
        }
        Ok(())
    })?;
    Ok(found)
}

/// The `module-info.class` files of `build`: each one's build module, whether it is a test's, and
/// its path.
pub fn files(build: &Build) -> Vec<(usize, bool, PathBuf)> {
    build
        .modules
        .iter()
        .enumerate()
        .flat_map(|(at, module)| module.class_dirs.iter().map(move |c| (at, c)))
        .map(|(at, classes)| (at, classes.test, classes.path.join(FILE)))
        .filter(|(_, _, path)| path.is_file())
        .collect()
}

/// The declarations of `build` as modules of the graph, with their edges. One whose source file
/// is not there is left out.
///
/// # Errors
/// [`ExtractError`] naming a `module-info.class` that cannot be read.
pub fn modules(root: &Path, build: &Build) -> Result<Vec<Module>, ExtractError> {
    let mut found: Vec<(Module, Declaration, bool)> = Vec::new();
    for (at, test, path) in files(build) {
        let bytes = std::fs::read(&path).map_err(|e| unreadable(&path, e))?;
        let Some(declaration) = read(&bytes).map_err(|e| unreadable(&path, e))? else {
            continue;
        };
        let class = ClassFile {
            name: "module-info".to_owned(),
            source_file: Some("module-info.java".to_owned()),
            ..ClassFile::default()
        };
        let Origin::File(file, attribution) = Sources::new(&build.modules[at]).origin(&class, test)
        else {
            continue;
        };
        let module = Module {
            language: Some(Language::Java),
            project: Some(display(&build.modules[at].dir, root)),
            namespaces: Some(Vec::new()),
            attribution: Some(attribution),
            followable: Some(true),
            ..Module::new(display(&file, root))
        };
        found.push((module, declaration, test));
    }
    // A name two build modules declare says nothing about which of them is meant.
    let mut declared: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (module, declaration, _) in &found {
        declared
            .entry(&declaration.name)
            .or_default()
            .insert(&module.source);
    }
    let edges: Vec<Vec<Dependency>> = found
        .iter()
        .map(|(module, declaration, test)| {
            let mut edges: Vec<Dependency> = declaration
                .requires
                .iter()
                .filter_map(|name| {
                    let files = declared.get(name.as_str())?;
                    let file = files.first().filter(|_| files.len() == 1)?;
                    (**file != module.source).then(|| {
                        let mut edge = Dependency::new(name.as_str(), *file, ModuleSystem::Jvm);
                        edge.dependency_types = vec![DependencyType::Project];
                        if *test {
                            edge.dependency_types.push(DependencyType::TestOnly);
                        }
                        edge.followable = true;
                        edge
                    })
                })
                .collect();
            edges.sort_by(|a, b| a.resolved.cmp(&b.resolved));
            edges
        })
        .collect();
    let mut modules: Vec<Module> = found
        .into_iter()
        .zip(edges)
        .map(|((module, _, _), dependencies)| Module {
            dependencies,
            ..module
        })
        .collect();
    modules.sort_by(|a, b| a.source.cmp(&b.source));
    modules.dedup_by(|a, b| a.source == b.source);
    Ok(modules)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const WEB: &[u8] = include_bytes!("../tests/fixtures/layers/web/out/classes/module-info.class");

    #[test]
    fn a_declaration_is_read() -> Result<(), Box<dyn std::error::Error>> {
        let declaration = read(WEB)?.ok_or("a declaration")?;
        assert_eq!(declaration.name, "com.shop.web");
        assert_eq!(
            declaration.requires,
            ["java.base", "com.shop.core", "java.logging"]
        );
        Ok(())
    }

    #[test]
    fn a_class_file_that_is_none_says_so() {
        assert!(read(b"nothing at all").is_err());
        assert!(read(&WEB[..WEB.len() - 1]).is_err(), "truncated");
        let class: &[u8] = include_bytes!("../tests/fixtures/forms/17/Forms$Reader.class");
        assert!(!matches!(read(class), Ok(Some(_))));
    }

    proptest! {
        #[test]
        fn a_changed_byte_never_panics(at in 0usize..WEB.len(), byte in any::<u8>()) {
            let mut bytes = WEB.to_vec();
            bytes[at] = byte;
            let _ = read(&bytes);
        }
    }
}
