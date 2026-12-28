//! One class to one source file.
//!
//! - Plan: [0006 § 1.4.2](../../../docs/plans/pending/0006-java-archunit.md#142-attribution-a-class-is-not-a-file-again)
//! - Requirement: [FR-EXT-JV-02](../../../docs/prd.md#fr-ext-jv-02)
//! - Decisions: [ADR-0011](../../../docs/adr/0011-read-dotnet-assemblies-not-source.md),
//!   [ADR-0041](../../../docs/adr/0041-java-is-the-fourth-language.md) (Java only: a class of
//!   another JVM language is counted and left out)
//!
//! | Attribution | When |
//! | --- | --- |
//! | `sourcefile` | `SourceFile` and the package name one file under the module's source roots |
//! | `inferred` | there is no `SourceFile`, and the outermost class's name and package do |
//! | `none` | no file, or more than one, is there |

use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rb_model::Attribution;

use crate::classfile::ClassFile;
use crate::discover::BuildModule;
use crate::jdk::package_of;

/// Where a class was found to be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// In this file.
    File(PathBuf, Attribution),
    /// In a file of another language, by its extension.
    OtherLanguage(String),
    /// Nowhere, with the files looked for or found.
    None(Vec<PathBuf>),
}

/// The source files of one module.
pub struct Sources<'a> {
    module: &'a BuildModule,
    /// Generated files by name; the generators' folders do not say where a package starts.
    generated: OnceCell<BTreeMap<String, Vec<PathBuf>>>,
}

fn index(folder: &Path, found: &mut BTreeMap<String, Vec<PathBuf>>) {
    let mut queue = vec![folder.to_path_buf()];
    while let Some(folder) = queue.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                queue.push(path);
            } else if path.extension().is_some_and(|e| e == "java") {
                let name = entry.file_name().to_string_lossy().into_owned();
                found.entry(name).or_default().push(path);
            }
        }
    }
}

/// The outermost class's simple name, which is what a file is called when nothing else says.
pub fn outermost(name: &str) -> &str {
    let simple = &name[name.rfind('.').map_or(0, |i| i + 1)..];
    // A name may itself start with a dollar sign.
    match simple.char_indices().skip(1).find(|(_, c)| *c == '$') {
        Some((end, _)) => &simple[..end],
        None => simple,
    }
}

impl<'a> Sources<'a> {
    /// The files of `module`.
    pub fn new(module: &'a BuildModule) -> Self {
        Self {
            module,
            generated: OnceCell::new(),
        }
    }

    /// Where `class`, from a directory of test classes when `test` is set, was written.
    pub fn origin(&self, class: &ClassFile, test: bool) -> Origin {
        let (file, attribution) = match class.source_file.as_deref() {
            Some(name) => match name.rsplit_once('.') {
                Some((_, "java")) => (name.to_owned(), Attribution::SourceFile),
                Some((_, extension)) => return Origin::OtherLanguage(extension.to_owned()),
                // A shrinker writes a word here, which names no file.
                None => (
                    format!("{}.java", outermost(&class.name)),
                    Attribution::Inferred,
                ),
            },
            None => (
                format!("{}.java", outermost(&class.name)),
                Attribution::Inferred,
            ),
        };
        let relative: PathBuf = package_of(&class.name)
            .split('.')
            .chain(std::iter::once(file.as_str()))
            .filter(|s| !s.is_empty())
            .collect();
        // Main classes come from main sources; the other roots are looked at only when nothing
        // is there.
        let mut looked = Vec::new();
        for same_set in [true, false] {
            let candidates: Vec<PathBuf> = self
                .module
                .source_roots
                .iter()
                .filter(|r| (r.test == test) == same_set)
                .map(|r| r.path.join(&relative))
                .collect();
            let mut there: Vec<PathBuf> =
                candidates.iter().filter(|p| p.is_file()).cloned().collect();
            there.sort();
            there.dedup();
            match there.len() {
                0 => looked.extend(candidates),
                1 => return Origin::File(there.remove(0), attribution),
                _ => return Origin::None(there),
            }
        }
        let generated = self.generated.get_or_init(|| {
            let mut found = BTreeMap::new();
            for folder in &self.module.generated {
                index(folder, &mut found);
            }
            found
        });
        let mut there: Vec<PathBuf> = generated
            .get(&file)
            .into_iter()
            .flatten()
            .filter(|p| p.ends_with(&relative))
            .cloned()
            .collect();
        there.sort();
        match there.len() {
            0 => Origin::None(looked),
            1 => Origin::File(there.remove(0), attribution),
            _ => Origin::None(there),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discover::SourceRoot;

    fn class(name: &str, source: Option<&str>) -> ClassFile {
        ClassFile {
            name: name.to_owned(),
            source_file: source.map(str::to_owned),
            ..ClassFile::default()
        }
    }

    #[test]
    fn a_file_is_called_after_the_outermost_class() {
        for (name, expected) in [
            ("com.x.Foo", "Foo"),
            ("com.x.Foo$Bar$1", "Foo"),
            ("Foo", "Foo"),
            ("com.x.$Gen$Bar", "$Gen"),
        ] {
            assert_eq!(outermost(name), expected, "{name}");
        }
    }

    #[test]
    fn each_way_a_class_is_attributed() -> std::io::Result<()> {
        let root = std::env::temp_dir().join(format!("rb-java-origin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for file in [
            "main/com/x/Foo.java",
            "main/com/x/Both.java",
            "other/com/x/Both.java",
            "test/com/x/Foo.java",
            "test/com/x/OnlyTest.java",
            "main/Root.java",
            "gen/proto/java/com/x/Made.java",
            "gen/a/com/x/Twice.java",
            "gen/b/com/x/Twice.java",
        ] {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap_or(&root))?;
            std::fs::write(path, "")?;
        }
        let at = |path: &str, test: bool| SourceRoot {
            path: root.join(path),
            test,
        };
        let module = BuildModule {
            source_roots: vec![at("main", false), at("other", false), at("test", true)],
            generated: vec![root.join("gen")],
            ..BuildModule::default()
        };
        let sources = Sources::new(&module);
        let file = |path: &str, by: Attribution| Origin::File(root.join(path), by);
        let cases = [
            (
                class("com.x.Foo$1", Some("Foo.java")),
                false,
                file("main/com/x/Foo.java", Attribution::SourceFile),
            ),
            (
                class("com.x.Foo", Some("Foo.java")),
                true,
                file("test/com/x/Foo.java", Attribution::SourceFile),
            ),
            (
                class("com.x.Foo$1", None),
                false,
                file("main/com/x/Foo.java", Attribution::Inferred),
            ),
            (
                class("com.x.Foo", Some("SourceFile")),
                false,
                file("main/com/x/Foo.java", Attribution::Inferred),
            ),
            (
                class("com.x.OnlyTest", Some("OnlyTest.java")),
                false,
                file("test/com/x/OnlyTest.java", Attribution::SourceFile),
            ),
            (
                class("Root", Some("Root.java")),
                false,
                file("main/Root.java", Attribution::SourceFile),
            ),
            (
                class("com.x.Made", Some("Made.java")),
                false,
                file("gen/proto/java/com/x/Made.java", Attribution::SourceFile),
            ),
            (
                class("com.x.K", Some("K.kt")),
                false,
                Origin::OtherLanguage("kt".to_owned()),
            ),
        ];
        let found: Vec<Origin> = cases
            .iter()
            .map(|(c, test, _)| sources.origin(c, *test))
            .collect();
        let twice = sources.origin(&class("com.x.Twice", Some("Twice.java")), false);
        let both = sources.origin(&class("com.x.Both", Some("Both.java")), false);
        let gone = sources.origin(&class("com.x.Gone", Some("Gone.java")), false);
        let _ = std::fs::remove_dir_all(&root);
        for ((class, _, expected), found) in cases.iter().zip(found) {
            assert_eq!(found, *expected, "{}", class.name);
        }
        for (origin, paths) in [(twice, 2), (both, 2), (gone, 3)] {
            assert!(
                matches!(&origin, Origin::None(p) if p.len() == paths),
                "{origin:?}"
            );
        }
        Ok(())
    }
}
