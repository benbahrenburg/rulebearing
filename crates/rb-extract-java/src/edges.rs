//! The module layer: each dependency of a class projected to its source file, with Java's
//! `dependencyTypes`.
//!
//! - Plan: [0006 § 1.4.3](../../../docs/plans/pending/0006-java-archunit.md#143-the-java-edge-set-and-dependency-types)
//! - Requirement: [FR-EXT-JV-02](../../../docs/prd.md#fr-ext-jv-02)
//! - Decisions: [ADR-0043](../../../docs/adr/0043-archunit-vocabulary-in-the-graph-and-the-rules.md)
//!   (what an external module is called), [ADR-0014](../../../docs/adr/0014-no-invented-cross-language-edges.md)
//!   (a target outside the build is a named module, never a guessed file)
//!
//! One edge per source file, target and `dependencyKind`, with the line and words of the first
//! reference.
//!
//! | `dependencyTypes` | When |
//! | --- | --- |
//! | `local` | the target is in the same build module |
//! | `project` | in another module of the build |
//! | `package` | in a jar; the module is named by its `group:artifact` |
//! | `jdk` | in a package of the JDK; the module is named by the package |
//! | `unresolved` | nowhere; the module is named by the package |
//! | `test-only` | added when the reference is in a test source set |
//! | `signature-only` | added when the pair has only `signature` edges |

use std::collections::{BTreeMap, BTreeSet};

use rb_model::{Dependency, DependencyKind, DependencyType, Language, Module, ModuleSystem};

use crate::discover::JarRef;
use crate::jdk::package_of;
use crate::references::References;
use crate::world::{Owner, Place, World};

/// Where a dependency lands: a file and whether it is in the same module, or an external module.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Landing {
    File(String, bool),
    External(String, DependencyType, Option<String>),
}

/// The references that make one edge.
#[derive(Default)]
struct Edge {
    /// The line and words of the first, a reference without a line coming last.
    first: Option<(u32, Option<String>)>,
    targets: BTreeSet<String>,
}

/// What an external module is known by.
#[derive(Default)]
struct External {
    types: BTreeSet<DependencyType>,
    packages: BTreeSet<String>,
    license: Option<String>,
}

impl External {
    fn module(self, name: String) -> Module {
        let has = |ty: DependencyType| self.types.contains(&ty);
        let packages = self.packages.iter().filter(|p| !p.is_empty()).cloned();
        Module {
            language: Some(Language::Java),
            followable: Some(false),
            core_module: Some(has(DependencyType::Jdk)),
            could_not_resolve: Some(has(DependencyType::Unresolved)),
            namespaces: Some(packages.collect()),
            license: self.license,
            dependency_types: Some(self.types.into_iter().collect()),
            ..Module::new(name)
        }
    }
}

fn landing(
    world: &World<'_>,
    from: Owner,
    target: &str,
    license: &mut dyn FnMut(&JarRef) -> Option<String>,
) -> Option<Landing> {
    let package = package_of(target);
    // The default package has no name to call a module by.
    let named = if package.is_empty() { target } else { package }.to_owned();
    let mut jar =
        |jar: &JarRef| Landing::External(jar.name(), DependencyType::Package, license(jar));
    Some(match world.place(from, target) {
        Place::Analysed(index) => {
            let loaded = &world.loaded[index];
            match (loaded.owner, from) {
                (Owner::Jar(index), _) => jar(world.analysed_jars.get(index)?),
                (Owner::Module(module, _), Owner::Module(own, _)) => {
                    Landing::File(loaded.file.clone()?, module == own)
                }
                (Owner::Module(..), Owner::Jar(_)) => return None,
            }
        }
        Place::Jar(found) => jar(found),
        Place::Jdk => Landing::External(named, DependencyType::Jdk, None),
        Place::Nowhere => Landing::External(named, DependencyType::Unresolved, None),
    })
}

/// Attaches to `modules` the edges `references` (one per analysed class) make, and adds a module
/// for every external target. The modules come back sorted by source.
pub fn project(
    world: &World<'_>,
    references: &[References],
    modules: &mut Vec<Module>,
    license: &mut dyn FnMut(&JarRef) -> Option<String>,
) {
    let mut edges: BTreeMap<(String, Landing, DependencyKind), Edge> = BTreeMap::new();
    let mut from_test: BTreeSet<String> = BTreeSet::new();
    for (loaded, references) in world.loaded.iter().zip(references) {
        let Some(from) = loaded.file.as_ref().filter(|_| !loaded.left_out) else {
            continue;
        };
        if matches!(loaded.owner, Owner::Module(_, true)) {
            from_test.insert(from.clone());
        }
        // A class is referred to many times in one file.
        let mut landings: BTreeMap<&str, Option<Landing>> = BTreeMap::new();
        for used in &references.types {
            let landing = landings
                .entry(&used.target)
                .or_insert_with(|| landing(world, loaded.owner, &used.target, license));
            let Some(landing) = landing else { continue };
            if matches!(landing, Landing::File(file, _) if file == from) {
                continue;
            }
            let edge = edges
                .entry((from.clone(), landing.clone(), used.kind))
                .or_default();
            let line = used.line.unwrap_or(u32::MAX);
            let is_first = edge
                .first
                .as_ref()
                .is_none_or(|(at, words)| (line, used.words.as_ref()) < (*at, words.as_ref()));
            if is_first {
                edge.first = Some((line, used.words.clone()));
            }
            edge.targets.insert(used.target.clone());
        }
    }
    let mut kinds: BTreeMap<(&str, &Landing), BTreeSet<DependencyKind>> = BTreeMap::new();
    for (from, landing, kind) in edges.keys() {
        kinds.entry((from, landing)).or_default().insert(*kind);
    }
    let signature_only: BTreeSet<(String, Landing)> = kinds
        .into_iter()
        .filter(|(_, kinds)| kinds.iter().all(|k| *k == DependencyKind::Signature))
        .map(|((from, landing), _)| (from.to_owned(), landing.clone()))
        .collect();
    let mut externals: BTreeMap<String, External> = BTreeMap::new();
    let mut by_source: BTreeMap<String, Vec<Dependency>> = BTreeMap::new();
    for ((from, landing, kind), edge) in edges {
        let signature = signature_only.contains(&(from.clone(), landing.clone()));
        let followable = matches!(landing, Landing::File(..));
        let (resolved, ty, license) = match landing {
            Landing::File(file, true) => (file, DependencyType::Local, None),
            Landing::File(file, false) => (file, DependencyType::Project, None),
            Landing::External(name, ty, license) => {
                let external = externals.entry(name.clone()).or_default();
                external.types.insert(ty);
                external
                    .packages
                    .extend(edge.targets.iter().map(|t| package_of(t).to_owned()));
                external.license = external.license.take().or_else(|| license.clone());
                (name, ty, license)
            }
        };
        let target = edge.targets.into_iter().next().unwrap_or_default();
        let mut dependency = Dependency::new(target, resolved, ModuleSystem::Jvm);
        dependency.dependency_types = vec![ty];
        if from_test.contains(&from) {
            dependency.dependency_types.push(DependencyType::TestOnly);
        }
        if signature {
            dependency
                .dependency_types
                .push(DependencyType::SignatureOnly);
        }
        dependency.core_module = ty == DependencyType::Jdk;
        dependency.could_not_resolve = ty == DependencyType::Unresolved;
        dependency.followable = followable;
        dependency.license = license;
        let (line, words) = edge.first.unwrap_or((u32::MAX, None));
        dependency.line = (line != u32::MAX).then_some(line);
        dependency.dependency_kind = Some(kind);
        dependency.member = words;
        by_source.entry(from).or_default().push(dependency);
    }
    for module in modules.iter_mut() {
        if let Some(mut found) = by_source.remove(&module.source) {
            found.sort_by(|a, b| {
                (&a.resolved, a.dependency_kind, &a.module).cmp(&(
                    &b.resolved,
                    b.dependency_kind,
                    &b.module,
                ))
            });
            module.dependencies = found;
        }
    }
    modules.extend(externals.into_iter().map(|(name, e)| e.module(name)));
    modules.sort_by(|a, b| a.source.cmp(&b.source));
}
