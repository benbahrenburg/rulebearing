//! `rb-extract-java`: the Java extractor over compiled class files and jars.
//!
//! - Architecture: [`docs/architecture.md#extractors`](../../../docs/architecture.md#extractors)
//! - Decisions: [ADR-0041](../../../docs/adr/0041-java-is-the-fourth-language.md),
//!   [ADR-0042](../../../docs/adr/0042-the-java-class-file-reader-is-hand-written.md),
//!   [ADR-0043](../../../docs/adr/0043-archunit-vocabulary-in-the-graph-and-the-rules.md),
//!   [ADR-0011](../../../docs/adr/0011-read-dotnet-assemblies-not-source.md) (compiled output, not source)
//! - Plan: [0006, sub-wave 6B](../../../docs/plans/pending/0006-java-archunit.md#wave-6b-rb-extract-java)
//! - Requirements: [FR-EXT-JV-01](../../../docs/prd.md#fr-ext-jv-01) to [FR-EXT-JV-03](../../../docs/prd.md#fr-ext-jv-03)
//! - Specification: chapter 4 of the Java Virtual Machine Specification; `ArchUnit` 1.5.1's
//!   importer ([ADR-0009](../../../docs/adr/0009-conformance-suites-as-specification.md))
//!
//! Rule of the boundary: this crate reads build files, class files and jars, and writes
//! `rb_model` types only. It never starts a JVM, Maven or Gradle.
//!
//! | Module | Does |
//! | --- | --- |
//! | [`bytes`] | bounds-checked big-endian reads |
//! | [`classfile`] | the class file; its module doc lists what is read and why |
//! | [`descriptor`], [`signature`] | the descriptor and generic signature grammars |
//! | [`jar`] | classes in a jar, with size limits |
//! | [`jdk`] | the packages and public types of the JDK |
//! | [`mod@discover`] | Maven, Gradle, the layout scan and the loader options |
//! | [`attribute`] | one class to one file: `sourcefile`, `inferred`, `none` |
//! | [`world`] | what a class name means where it is used |
//! | [`references`] | what a class depends on, as `ArchUnit` counts it |
//! | [`codelayer`] | types, members, annotations, calls and accesses |
//! | [`edges`] | the module layer |
//! | [`moduleinfo`] | `module-info.class`: which build module requires which |
//!
//! A malformed class file or jar is an error that names the file; the fuzz targets
//! `fuzz/fuzz_targets/classfile.rs` and `jar.rs` hold the readers to that.

pub mod attribute;
pub mod bytes;
pub mod classfile;
pub mod codelayer;
pub mod descriptor;
pub mod discover;
pub mod edges;
pub mod jar;
pub mod jdk;
pub mod moduleinfo;
pub mod references;
pub mod signature;
pub mod world;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use rayon::prelude::*;
use rb_model::{
    Attribution, AttributionCounts, ExtractError, Extraction, Extractor, JavaOptions, Language,
    Module, Receipt, Warning,
};

use attribute::{Origin, Sources};
use classfile::{ClassFile, read_class};
use discover::{Build, discover, display};
use jdk::{Jdk, package_of};
use references::References;
use world::{Loaded, Owner, World};

/// The edge kinds this extractor records
/// ([ADR-0043](../../../docs/adr/0043-archunit-vocabulary-in-the-graph-and-the-rules.md)).
pub const DEPENDENCY_KINDS: &[&str] = &[
    "inherits",
    "implements",
    "field",
    "signature",
    "body",
    "attribute",
    "generic-argument",
    "typeof",
];

/// The `dependencyTypes` of Java.
pub const DEPENDENCY_TYPES: &[&str] = &[
    "local",
    "project",
    "package",
    "jdk",
    "test-only",
    "signature-only",
    "unresolved",
];

/// The Java extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct JavaExtractor;

fn unreadable(path: &Path, reason: impl std::fmt::Display) -> ExtractError {
    ExtractError::UnsupportedFile {
        path: path.to_path_buf(),
        reason: reason.to_string(),
    }
}

/// Every class file under `folder`, sorted. `META-INF` holds other versions' copies.
fn class_files(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut queue = vec![folder.to_path_buf()];
    while let Some(folder) = queue.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                if entry.file_name() != "META-INF" {
                    queue.push(path);
                }
            } else if path.extension().is_some_and(|e| e == "class")
                && entry.file_name() != moduleinfo::FILE
            {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// Reads every class of the build, in the order of its modules and names. A class two
/// directories of one module and source set hold (Gradle keeps one per language) is read once.
fn load(build: &Build) -> Result<Vec<(Owner, ClassFile)>, ExtractError> {
    let mut found = Vec::new();
    for (index, module) in build.modules.iter().enumerate() {
        for classes in &module.class_dirs {
            let read: Vec<ClassFile> = class_files(&classes.path)
                .par_iter()
                .map(|path| {
                    let bytes = std::fs::read(path).map_err(|e| unreadable(path, e))?;
                    read_class(&bytes).map_err(|e| unreadable(path, e))
                })
                .collect::<Result<_, _>>()?;
            let owner = Owner::Module(index, classes.test);
            found.extend(read.into_iter().map(|c| (owner, c)));
        }
    }
    for (index, jar) in build.jars.iter().enumerate() {
        let file = std::fs::File::open(&jar.path).map_err(|e| unreadable(&jar.path, e))?;
        let mut open =
            jar::Jar::open(std::io::BufReader::new(file)).map_err(|e| unreadable(&jar.path, e))?;
        for name in open.classes() {
            let bytes = open.class(&name).map_err(|e| unreadable(&jar.path, e))?;
            let class = read_class(&bytes.unwrap_or_default())
                .map_err(|e| unreadable(&jar.path, format!("{name}: {e}")))?;
            found.push((Owner::Jar(index), class));
        }
    }
    Ok(found)
}

/// The packages `languages.java.packages` keeps; everything when it is not set.
struct Kept(Option<Vec<regex::Regex>>);

impl Kept {
    fn new(root: &Path, options: &JavaOptions) -> Result<Self, ExtractError> {
        let error = |identifier: &str, reason: String| {
            unreadable(
                root,
                format!("languages.java.packages: `{identifier}`: {reason}"),
            )
        };
        let compile = |identifier: &String| {
            let pattern = rb_model::package_identifier::to_regex(identifier)
                .map_err(|e| error(identifier, e.to_string()))?;
            regex::Regex::new(&pattern).map_err(|e| error(identifier, e.to_string()))
        };
        Ok(Self(
            options
                .packages
                .as_ref()
                .map(|p| p.iter().map(compile).collect::<Result<_, _>>())
                .transpose()?,
        ))
    }

    fn has(&self, package: &str) -> bool {
        self.0
            .as_ref()
            .is_none_or(|patterns| patterns.iter().any(|p| p.is_match(package)))
    }
}

/// What attribution found.
#[derive(Default)]
struct Attributed {
    counts: AttributionCounts,
    skipped: BTreeMap<String, u64>,
    warnings: Vec<Warning>,
}

/// Finds each class's file.
fn attribute_all(
    root: &Path,
    build: &Build,
    classes: Vec<(Owner, ClassFile)>,
    kept: &Kept,
) -> (Vec<Loaded>, Attributed) {
    let sources: Vec<Sources<'_>> = build.modules.iter().map(Sources::new).collect();
    let mut found = Attributed::default();
    // Per module and extension, how many classes of another language.
    let mut others: BTreeMap<(usize, String), u64> = BTreeMap::new();
    let mut missing: BTreeSet<(usize, String)> = BTreeSet::new();
    let mut sourcefile = 0;
    let loaded = classes
        .into_iter()
        .map(|(owner, class)| {
            let mut loaded = Loaded {
                left_out: !kept.has(package_of(&class.name)),
                class,
                owner,
                file: None,
                attribution: None,
            };
            let Owner::Module(module, test) = owner else {
                return loaded;
            };
            if loaded.left_out {
                return loaded;
            }
            let has_row = codelayer::has_row(&loaded.class);
            match sources[module].origin(&loaded.class, test) {
                Origin::File(path, attribution) => {
                    loaded.file = Some(display(&path, root));
                    loaded.attribution = Some(attribution);
                    match attribution {
                        _ if !has_row => {}
                        Attribution::SourceFile => sourcefile += 1,
                        _ => found.counts.inferred += 1,
                    }
                }
                Origin::OtherLanguage(extension) => {
                    loaded.left_out = true;
                    *found.skipped.entry(extension.clone()).or_default() += 1;
                    *others.entry((module, extension)).or_default() += 1;
                }
                Origin::None(candidates) => {
                    loaded.attribution = Some(Attribution::None);
                    found.counts.none += u64::from(has_row);
                    let source = loaded.class.source_file.clone().unwrap_or_default();
                    let package = package_of(&loaded.class.name);
                    let key = format!("{package}/{source}");
                    if has_row && missing.insert((module, key)) {
                        let looked: Vec<String> =
                            candidates.iter().map(|c| display(c, root)).collect();
                        let there = candidates.iter().any(|c| c.is_file());
                        found.warnings.push(Warning::about(
                            &build.modules[module].dir,
                            format!(
                                "{}{}: {}; path-based rules skip it{}",
                                if package.is_empty() {
                                    String::new()
                                } else {
                                    format!("{package}.")
                                },
                                attribute::outermost(&loaded.class.name),
                                if there {
                                    "more than one source file"
                                } else {
                                    "no source file"
                                },
                                if looked.is_empty() {
                                    String::new()
                                } else {
                                    format!(" ({})", looked.join(", "))
                                },
                            ),
                        ));
                    }
                }
            }
            loaded
        })
        .collect();
    found.counts.sourcefile = Some(sourcefile);
    for ((module, extension), count) in others {
        found.warnings.push(Warning::about(
            &build.modules[module].dir,
            format!(
                "{count} {} compiled from .{extension} files {} left out, and so are references to them: only Java is read",
                if count == 1 { "class" } else { "classes" },
                if count == 1 { "is" } else { "are" },
            ),
        ));
    }
    (loaded, found)
}

/// The files that hold a class, as modules without edges.
fn modules(root: &Path, build: &Build, world: &World<'_>) -> Vec<Module> {
    let mut files: BTreeMap<&str, (BTreeSet<&str>, Attribution, usize)> = BTreeMap::new();
    for loaded in &world.loaded {
        let (Some(file), Some(attribution), Owner::Module(module, _)) =
            (&loaded.file, loaded.attribution, loaded.owner)
        else {
            continue;
        };
        let entry = files
            .entry(file)
            .or_insert_with(|| (BTreeSet::new(), attribution, module));
        let package = package_of(&loaded.class.name);
        if !package.is_empty() {
            entry.0.insert(package);
        }
        if attribution == Attribution::SourceFile {
            entry.1 = attribution;
        }
    }
    files
        .into_iter()
        .map(|(file, (packages, attribution, module))| Module {
            language: Some(Language::Java),
            project: Some(display(&build.modules[module].dir, root)),
            namespaces: Some(packages.into_iter().map(str::to_owned).collect()),
            attribution: Some(attribution),
            followable: Some(true),
            ..Module::new(file)
        })
        .collect()
}

impl Extractor for JavaExtractor {
    type Options = JavaOptions;

    fn extract(
        &self,
        roots: &[PathBuf],
        options: &JavaOptions,
    ) -> Result<Extraction, ExtractError> {
        let Some(root) = roots.first() else {
            return Err(ExtractError::NoModulesFound);
        };
        let mut build = discover(root, options)?;
        let mut warnings = std::mem::take(&mut build.warnings);
        let releases = build.modules.iter().filter_map(|m| m.release.as_deref());
        let (jdk, newer) = Jdk::choose(options.version.as_deref(), releases)
            .map_err(|reason| unreadable(root, reason))?;
        warnings.extend(newer.map(|message| Warning::about(root, message)));
        let jdk_version = jdk.version.to_string();
        let classes = load(&build)?;
        let class_count = classes.len() as u64;
        let kept = Kept::new(root, options)?;
        let (loaded, attributed) = attribute_all(root, &build, classes, &kept);
        warnings.extend(attributed.warnings);

        let folders: BTreeMap<&Path, usize> = build
            .modules
            .iter()
            .enumerate()
            .map(|(i, m)| (m.dir.as_path(), i))
            .collect();
        let refs = build
            .modules
            .iter()
            .map(|m| {
                m.module_refs
                    .iter()
                    .filter_map(|r| folders.get(r.as_path()).copied())
                    .collect()
            })
            .collect();
        let jars = build.modules.iter().flat_map(|m| &m.jars);
        let mut world = World::new(loaded, refs, &build.jars, jars, jdk, &mut warnings);
        let access = references::access_methods(world.loaded.iter().map(|l| &l.class));
        let references: Vec<References> = world
            .loaded
            .par_iter()
            .map(|l| {
                if l.left_out {
                    References::default()
                } else {
                    references::collect(&l.class, &access)
                }
            })
            .collect();
        drop(access);
        let targets = references
            .iter()
            .flat_map(|r| &r.types)
            .map(|t| t.target.clone())
            .collect();
        world.describe(targets, &mut warnings);

        let mut layer = codelayer::Builder::new(&world);
        for (loaded, references) in world.loaded.iter().zip(&references) {
            layer.add(loaded, references);
        }
        let code = layer.finish();
        let mut modules = modules(root, &build, &world);
        // A declaration is in no package, so a run narrowed to packages leaves it out.
        if kept.has("") {
            modules.extend(moduleinfo::modules(root, &build)?);
        }
        let files = modules.len() as u64;
        let mut licenses = discover::Licenses::new(root, options, &build);
        edges::project(&world, &references, &mut modules, &mut |jar| {
            licenses.of(jar)
        });
        let source_roots: BTreeSet<String> = build
            .modules
            .iter()
            .flat_map(|m| &m.source_roots)
            .filter(|r| r.path.is_dir())
            .map(|r| display(&r.path, root))
            .collect();
        let count = modules.len() as u64;
        Ok(Extraction {
            code: Some(code),
            inspected: Receipt {
                projects: Some(build.modules.len() as u64),
                attribution: Some(attributed.counts),
                class_files: Some(class_count),
                jars: Some((world.jar_count() + build.jars.len()) as u64),
                source_roots: Some(source_roots.into_iter().collect()),
                discovery: Some(build.discovery.as_str().to_owned()),
                jdk_version: Some(jdk_version),
                skipped: attributed.skipped,
                ..Receipt::counts(files, 0, count)
            },
            modules,
            warnings,
            ..Extraction::default()
        })
    }
}

/// The files an extraction reads, for a cache or a watcher.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Inputs {
    /// The class files, sorted.
    pub classes: Vec<PathBuf>,
    /// The jars that are analysed or describe what the code refers to, sorted.
    pub jars: Vec<PathBuf>,
    /// The build files under the root, sorted: a change to one can move a module or rename a
    /// jar.
    pub build_files: Vec<PathBuf>,
}

/// The files an extraction under `root` with `options` reads.
///
/// # Errors
/// As [`discover::discover`].
pub fn inputs(root: &Path, options: &JavaOptions) -> Result<Inputs, ExtractError> {
    let build = discover(root, options)?;
    let classes: BTreeSet<PathBuf> = build
        .modules
        .iter()
        .flat_map(|m| &m.class_dirs)
        .flat_map(|c| class_files(&c.path))
        .chain(
            moduleinfo::files(&build)
                .into_iter()
                .map(|(_, _, path)| path),
        )
        .collect();
    let jars: BTreeSet<PathBuf> = build
        .modules
        .iter()
        .flat_map(|m| &m.jars)
        .chain(&build.jars)
        .map(|j| j.path.clone())
        .collect();
    Ok(Inputs {
        classes: classes.into_iter().collect(),
        jars: jars.into_iter().collect(),
        build_files: build.files,
    })
}
