//! Maven: the reactor's modules, their folders, and the jars they depend on, read from `pom.xml`
//! files and the local repository. Maven is never run.
//!
//! - Plan: [0006, Step 1](../../../../docs/plans/pending/0006-java-archunit.md#step-1-java-discovery-and-the-loader-options-6b)
//! - Requirement: [FR-EXT-JV-01](../../../../docs/prd.md#fr-ext-jv-01)
//! - Decision: [ADR-0041](../../../../docs/adr/0041-java-is-the-fourth-language.md)
//!
//! A POM is read with its parents (by `relativePath`, else from the local repository), its
//! properties and its `dependencyManagement`, boms included. Every profile's `<modules>` are
//! read, because a module with no compiled classes is skipped anyway; of the rest of a profile,
//! only one marked `activeByDefault` counts.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Component, Path, PathBuf};

use rb_model::Warning;
use roxmltree::Node;

use super::gradle::Named;
use super::{BuildModule, ClassDir, JarRef, SourceRoot, generated_folders, read_text};

/// How many parents a POM may have, and how deep an expression may refer to another.
const MAX_CHAIN: usize = 32;

/// The scope and exclusions of one dependency.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Declared {
    group: String,
    artifact: String,
    version: Option<String>,
    scope: Option<String>,
    kind: Option<String>,
    classifier: Option<String>,
    optional: bool,
    exclusions: Vec<(String, String)>,
}

/// One `pom.xml`, as written.
#[derive(Debug, Clone, Default)]
struct Pom {
    path: PathBuf,
    group: Option<String>,
    artifact: String,
    version: Option<String>,
    parent: Option<Parent>,
    properties: BTreeMap<String, String>,
    modules: Vec<String>,
    dependencies: Vec<Declared>,
    managed: Vec<Declared>,
    /// `<build>`'s folders by element name.
    folders: BTreeMap<&'static str, String>,
    /// What `build-helper-maven-plugin` adds: the folder, and whether it holds tests.
    added_sources: Vec<(String, bool)>,
    /// The compiler plugin's `<release>`, else `<source>`.
    release: Option<String>,
    licenses: Vec<String>,
}

/// `<parent>`.
#[derive(Debug, Clone, Default)]
struct Parent {
    group: String,
    artifact: String,
    version: String,
    /// `<relativePath>`; empty means "look only in the repository".
    relative: Option<String>,
}

fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children()
        .find(|n| n.is_element() && n.tag_name().name() == name)
}

fn text(node: Node<'_, '_>, name: &str) -> Option<String> {
    child(node, name)
        .and_then(|n| n.text())
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
}

fn elements<'a, 'i>(
    node: Option<Node<'a, 'i>>,
    name: &'static str,
) -> impl Iterator<Item = Node<'a, 'i>> {
    node.into_iter()
        .flat_map(|n| n.children())
        .filter(move |n| n.is_element() && n.tag_name().name() == name)
}

fn dependencies(list: Option<Node<'_, '_>>) -> Vec<Declared> {
    elements(list, "dependency")
        .filter_map(|n| {
            Some(Declared {
                group: text(n, "groupId")?,
                artifact: text(n, "artifactId")?,
                version: text(n, "version"),
                scope: text(n, "scope"),
                kind: text(n, "type"),
                classifier: text(n, "classifier"),
                optional: text(n, "optional").as_deref() == Some("true"),
                exclusions: elements(child(n, "exclusions"), "exclusion")
                    .filter_map(|e| Some((text(e, "groupId")?, text(e, "artifactId")?)))
                    .collect(),
            })
        })
        .collect()
}

const FOLDERS: [&str; 5] = [
    "directory",
    "sourceDirectory",
    "testSourceDirectory",
    "outputDirectory",
    "testOutputDirectory",
];

impl Pom {
    fn parse(path: &Path, content: &str) -> Result<Self, String> {
        let document = roxmltree::Document::parse(content).map_err(|e| e.to_string())?;
        let project = document.root_element();
        if project.tag_name().name() != "project" {
            return Err("the root element is not <project>".to_owned());
        }
        let mut pom = Self {
            path: path.to_path_buf(),
            group: text(project, "groupId"),
            artifact: text(project, "artifactId").unwrap_or_default(),
            version: text(project, "version"),
            parent: child(project, "parent").and_then(|p| {
                Some(Parent {
                    group: text(p, "groupId")?,
                    artifact: text(p, "artifactId")?,
                    version: text(p, "version").unwrap_or_default(),
                    relative: child(p, "relativePath")
                        .map(|r| r.text().unwrap_or_default().trim().to_owned()),
                })
            }),
            licenses: elements(child(project, "licenses"), "license")
                .filter_map(|l| text(l, "name").or_else(|| text(l, "url")))
                .collect(),
            ..Self::default()
        };
        pom.section(project);
        for profile in elements(child(project, "profiles"), "profile") {
            let active = child(profile, "activation")
                .and_then(|a| text(a, "activeByDefault"))
                .is_some_and(|t| t == "true");
            if active {
                pom.section(profile);
            } else {
                pom.modules(profile);
            }
        }
        Ok(pom)
    }

    fn modules(&mut self, section: Node<'_, '_>) {
        let named = elements(child(section, "modules"), "module")
            // Maven 4's name for the same list.
            .chain(elements(child(section, "subprojects"), "subproject"))
            .filter_map(|m| m.text())
            .map(|m| m.trim().to_owned());
        self.modules.extend(named);
    }

    /// Reads what `<project>` and `<profile>` have in common.
    fn section(&mut self, section: Node<'_, '_>) {
        self.modules(section);
        for property in child(section, "properties")
            .into_iter()
            .flat_map(|p| p.children())
            .filter(Node::is_element)
        {
            self.properties.insert(
                property.tag_name().name().to_owned(),
                property.text().unwrap_or_default().trim().to_owned(),
            );
        }
        self.dependencies
            .extend(dependencies(child(section, "dependencies")));
        self.managed.extend(dependencies(
            child(section, "dependencyManagement").and_then(|m| child(m, "dependencies")),
        ));
        let Some(build) = child(section, "build") else {
            return;
        };
        for name in FOLDERS {
            if let Some(folder) = text(build, name) {
                self.folders.insert(name, folder);
            }
        }
        let managed = child(build, "pluginManagement").and_then(|m| child(m, "plugins"));
        for plugin in elements(managed, "plugin").chain(elements(child(build, "plugins"), "plugin"))
        {
            self.plugin(plugin);
        }
    }

    fn plugin(&mut self, plugin: Node<'_, '_>) {
        match text(plugin, "artifactId").as_deref() {
            Some("maven-compiler-plugin") => {
                if let Some(configuration) = child(plugin, "configuration") {
                    let level = text(configuration, "release")
                        .or_else(|| text(configuration, "target"))
                        .or_else(|| text(configuration, "source"));
                    self.release = level.or(self.release.take());
                }
            }
            Some("build-helper-maven-plugin") => {
                for execution in elements(child(plugin, "executions"), "execution") {
                    let goals: Vec<&str> = elements(child(execution, "goals"), "goal")
                        .filter_map(|g| g.text())
                        .map(str::trim)
                        .collect();
                    let test = goals.contains(&"add-test-source");
                    if !test && !goals.contains(&"add-source") {
                        continue;
                    }
                    let sources =
                        child(execution, "configuration").and_then(|c| child(c, "sources"));
                    self.added_sources.extend(
                        sources
                            .into_iter()
                            .flat_map(|s| s.children())
                            .filter(Node::is_element)
                            .filter_map(|s| s.text())
                            .map(|s| (s.trim().to_owned(), test)),
                    );
                }
            }
            _ => {}
        }
    }
}

/// A POM merged with its parents: the nearest declaration wins.
#[derive(Debug, Clone, Default)]
struct Effective {
    pom: Pom,
    group: String,
    version: String,
    /// The folder of the POM that declared each folder does not matter: Maven resolves them
    /// against the module, so they are kept as text.
    properties: BTreeMap<String, String>,
    managed: BTreeMap<(String, String), Declared>,
}

impl Effective {
    /// Replaces `${...}`; an expression nothing defines is left as it is.
    fn interpolate(&self, value: &str) -> String {
        let mut value = value.to_owned();
        for _ in 0..MAX_CHAIN {
            let Some(start) = value.find("${") else {
                break;
            };
            let Some(length) = value[start..].find('}') else {
                break;
            };
            let name = &value[start + 2..start + length];
            let Some(found) = self.property(name) else {
                break;
            };
            value.replace_range(start..=start + length, &found);
            // Two properties naming each other would double the text at each step.
            if value.len() > 4096 {
                break;
            }
        }
        value
    }

    fn property(&self, name: &str) -> Option<String> {
        let own = name
            .strip_prefix("project.")
            .or_else(|| name.strip_prefix("pom."))
            .unwrap_or(name);
        let folder = self.pom.path.parent().unwrap_or(Path::new(""));
        match own {
            "groupId" => return Some(self.group.clone()),
            "artifactId" => return Some(self.pom.artifact.clone()),
            "version" => return Some(self.version.clone()),
            "basedir" => return Some(folder.to_string_lossy().into_owned()),
            "parent.version" => return self.pom.parent.as_ref().map(|p| p.version.clone()),
            "parent.groupId" => return self.pom.parent.as_ref().map(|p| p.group.clone()),
            "build.directory" => return Some(self.folder("directory", "target")),
            "build.sourceDirectory" => {
                return Some(self.folder("sourceDirectory", "src/main/java"));
            }
            _ => {}
        }
        self.properties.get(name).cloned()
    }

    fn folder(&self, name: &str, default: &str) -> String {
        self.pom
            .folders
            .get(name)
            .map_or_else(|| default.to_owned(), |f| self.interpolate(f))
    }

    /// A dependency with its version, scope and exclusions from `dependencyManagement`.
    fn resolve(&self, declared: &Declared) -> Declared {
        let mut found = Declared {
            group: self.interpolate(&declared.group),
            artifact: self.interpolate(&declared.artifact),
            version: declared.version.as_deref().map(|v| self.interpolate(v)),
            ..declared.clone()
        };
        let key = (found.group.clone(), found.artifact.clone());
        if let Some(managed) = self.managed.get(&key) {
            found.version = found.version.or_else(|| managed.version.clone());
            found.scope = found.scope.or_else(|| managed.scope.clone());
            found.exclusions.extend(managed.exclusions.iter().cloned());
        }
        found
    }
}

/// The files of one artifact version in a local repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Located {
    /// The version found.
    pub version: String,
    /// Its jar, when there is one.
    pub jar: Option<PathBuf>,
    /// Its POM, when there is one.
    pub pom: Option<PathBuf>,
}

/// Where artifacts are found: a Maven repository or Gradle's module cache.
pub trait Repository {
    /// The files of an artifact; `version` is `None` when the build does not say one.
    fn locate(
        &self,
        group: &str,
        artifact: &str,
        version: Option<&str>,
        classifier: Option<&str>,
    ) -> Option<Located>;
}

/// `~/.m2/repository`.
#[derive(Debug, Clone)]
pub struct LocalRepository(pub PathBuf);

/// Whether a name from a build file is one path segment, so that a version such as
/// `../../elsewhere` never leaves the repository.
pub fn is_segment(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    matches!(parts.next(), Some(Component::Normal(_))) && parts.next().is_none()
}

impl Repository for LocalRepository {
    fn locate(
        &self,
        group: &str,
        artifact: &str,
        version: Option<&str>,
        classifier: Option<&str>,
    ) -> Option<Located> {
        let version = version?;
        if !group.split('.').all(is_segment) || !is_segment(artifact) || !is_segment(version) {
            return None;
        }
        let folder = self
            .0
            .join(group.replace('.', "/"))
            .join(artifact)
            .join(version);
        let suffix = classifier.map(|c| format!("-{c}")).unwrap_or_default();
        let jar = folder.join(format!("{artifact}-{version}{suffix}.jar"));
        let pom = folder.join(format!("{artifact}-{version}.pom"));
        let located = Located {
            version: version.to_owned(),
            jar: jar.is_file().then_some(jar),
            pom: pom.is_file().then_some(pom),
        };
        (located.jar.is_some() || located.pom.is_some()).then_some(located)
    }
}

/// Reads POMs with their parents, each file once.
pub struct Poms<'a> {
    repository: &'a dyn Repository,
    parsed: BTreeMap<PathBuf, Option<Pom>>,
    /// Files that could not be read as a POM.
    pub warnings: Vec<Warning>,
}

impl<'a> Poms<'a> {
    /// A reader that finds parents, boms and dependencies in `repository`.
    pub fn new(repository: &'a dyn Repository) -> Self {
        Self {
            repository,
            parsed: BTreeMap::new(),
            warnings: Vec::new(),
        }
    }

    fn pom(&mut self, path: &Path) -> Option<Pom> {
        if let Some(found) = self.parsed.get(path) {
            return found.clone();
        }
        let read = read_text(path).and_then(|t| Pom::parse(path, &t));
        let pom = match read {
            Ok(pom) => Some(pom),
            Err(reason) => {
                self.warnings
                    .push(Warning::about(path, format!("not read: {reason}")));
                None
            }
        };
        self.parsed.insert(path.to_path_buf(), pom.clone());
        pom
    }

    /// The POM of a parent: at `relativePath` when that is the artifact named, else in the
    /// repository.
    fn parent(&mut self, pom: &Pom, parent: &Parent) -> Option<Pom> {
        let folder = pom.path.parent()?;
        let relative = parent.relative.as_deref().unwrap_or("../pom.xml");
        if !relative.is_empty() {
            let mut path = super::normalise(&folder.join(relative));
            if path.is_dir() {
                path.push("pom.xml");
            }
            if path.is_file()
                && let Some(found) = self.pom(&path)
                && found.artifact == parent.artifact
            {
                return Some(found);
            }
        }
        let located =
            self.repository
                .locate(&parent.group, &parent.artifact, Some(&parent.version), None)?;
        self.pom(&located.pom?)
    }

    fn effective(&mut self, path: &Path, depth: usize) -> Option<Effective> {
        let own = self.pom(path)?;
        let mut chain = vec![own];
        while chain.len() < MAX_CHAIN {
            let Some(last) = chain.last() else { break };
            let Some(parent) = last.parent.clone() else {
                break;
            };
            let last = last.clone();
            match self.parent(&last, &parent) {
                Some(found) if chain.iter().all(|p| p.path != found.path) => chain.push(found),
                _ => break,
            }
        }
        let parent = chain[0].parent.clone();
        let inherited = |pick: fn(&Pom) -> Option<String>, of_parent: Option<String>| {
            chain
                .iter()
                .find_map(pick)
                .or(of_parent)
                .unwrap_or_default()
        };
        let mut merged = Effective {
            group: chain[0]
                .group
                .clone()
                .or_else(|| parent.as_ref().map(|p| p.group.clone()))
                .unwrap_or_default(),
            version: chain[0]
                .version
                .clone()
                .or_else(|| parent.as_ref().map(|p| p.version.clone()))
                .unwrap_or_else(|| inherited(|p| p.version.clone(), None)),
            pom: chain[0].clone(),
            ..Effective::default()
        };
        // The furthest parent first, so that a nearer one overwrites it.
        merged.pom.folders.clear();
        merged.pom.dependencies.clear();
        for pom in chain.iter().rev() {
            merged.properties.extend(pom.properties.clone());
            merged.pom.folders.extend(pom.folders.clone());
            merged.pom.dependencies.extend(pom.dependencies.clone());
        }
        merged.pom.release = chain.iter().find_map(|p| p.release.clone());
        merged.pom.licenses = chain
            .iter()
            .map(|p| &p.licenses)
            .find(|l| !l.is_empty())
            .cloned()
            .unwrap_or_default();
        merged.version = merged.interpolate(&merged.version.clone());
        merged.group = merged.interpolate(&merged.group.clone());
        let mut boms = Vec::new();
        for managed in chain.iter().flat_map(|p| &p.managed) {
            let found = Declared {
                group: merged.interpolate(&managed.group),
                artifact: merged.interpolate(&managed.artifact),
                version: managed.version.as_deref().map(|v| merged.interpolate(v)),
                ..managed.clone()
            };
            if found.scope.as_deref() == Some("import") {
                boms.push(found);
            } else if found.classifier.is_none() {
                merged
                    .managed
                    .entry((found.group.clone(), found.artifact.clone()))
                    .or_insert(found);
            }
        }
        for bom in boms.iter().filter(|_| depth < MAX_CHAIN) {
            let located =
                self.repository
                    .locate(&bom.group, &bom.artifact, bom.version.as_deref(), None);
            if let Some(path) = located.and_then(|l| l.pom)
                && let Some(bom) = self.effective(&path, depth + 1)
            {
                for (key, managed) in bom.managed {
                    merged.managed.entry(key).or_insert(managed);
                }
            }
        }
        Some(merged)
    }

    /// The licences a POM or its parents declare, joined with ` OR ` as Maven means them.
    pub fn license(&mut self, pom: &Path) -> Option<String> {
        let licenses = self.effective(pom, MAX_CHAIN)?.pom.licenses;
        (!licenses.is_empty()).then(|| licenses.join(" OR "))
    }

    /// The jars `roots` lead to, through the POMs in the repository: breadth first, the nearest
    /// version of an artifact winning, as Maven resolves them. `managed` is the building
    /// module's `dependencyManagement`, which has the last word on what its dependencies bring.
    fn jars(
        &mut self,
        roots: Vec<Declared>,
        own: &BTreeSet<(String, String)>,
        managed: &BTreeMap<(String, String), Declared>,
    ) -> Vec<JarRef> {
        let mut seen: BTreeSet<(String, String, Option<String>)> = BTreeSet::new();
        let mut found = Vec::new();
        let mut queue: VecDeque<(Declared, bool, usize)> = roots
            .into_iter()
            .map(|d| {
                let test = d.scope.as_deref() == Some("test");
                (d, test, 0)
            })
            .collect();
        while let Some((dependency, test, depth)) = queue.pop_front() {
            let key = (dependency.group.clone(), dependency.artifact.clone());
            if own.contains(&key) || !seen.insert((key.0, key.1, dependency.classifier.clone())) {
                continue;
            }
            let Some(located) = self.repository.locate(
                &dependency.group,
                &dependency.artifact,
                dependency.version.as_deref(),
                dependency.classifier.as_deref(),
            ) else {
                continue;
            };
            if let Some(path) = located.jar {
                found.push(JarRef {
                    path,
                    group: dependency.group.clone(),
                    artifact: dependency.artifact.clone(),
                    version: located.version,
                    pom: located.pom.clone(),
                    test,
                });
            }
            let Some(pom) = located.pom.filter(|_| depth < MAX_CHAIN) else {
                continue;
            };
            let Some(effective) = self.effective(&pom, 0) else {
                continue;
            };
            for next in &effective.pom.dependencies {
                let mut next = effective.resolve(next);
                if let Some(ours) = managed.get(&(next.group.clone(), next.artifact.clone())) {
                    next.version = ours.version.clone().or(next.version);
                    next.scope = ours.scope.clone().or(next.scope);
                    next.exclusions.extend(ours.exclusions.iter().cloned());
                }
                let reaches = !next.optional
                    && matches!(next.scope.as_deref(), None | Some("compile" | "runtime"));
                let excluded = dependency.exclusions.iter().any(|(group, artifact)| {
                    (group == "*" || *group == next.group)
                        && (artifact == "*" || *artifact == next.artifact)
                });
                if reaches && !excluded {
                    next.exclusions
                        .extend(dependency.exclusions.iter().cloned());
                    queue.push_back((next, test, depth + 1));
                }
            }
        }
        found
    }

    /// The jars of dependencies named by coordinates, as Gradle names them.
    pub fn jars_of(&mut self, named: &[Named], boms: &[(String, String, String)]) -> Vec<JarRef> {
        let mut managed: BTreeMap<(String, String), Option<String>> = BTreeMap::new();
        for (group, artifact, version) in boms {
            let located = self.repository.locate(group, artifact, Some(version), None);
            if let Some(pom) = located.and_then(|l| l.pom)
                && let Some(bom) = self.effective(&pom, 0)
            {
                for (key, found) in bom.managed {
                    managed.entry(key).or_insert(found.version);
                }
            }
        }
        let roots = named
            .iter()
            .map(|d| Declared {
                group: d.group.clone(),
                artifact: d.artifact.clone(),
                version: d.version.clone().or_else(|| {
                    managed
                        .get(&(d.group.clone(), d.artifact.clone()))
                        .cloned()
                        .flatten()
                }),
                classifier: d.classifier.clone(),
                scope: d.test.then(|| "test".to_owned()),
                ..Declared::default()
            })
            .collect();
        self.jars(roots, &BTreeSet::new(), &BTreeMap::new())
    }
}

/// Every module of the reactor whose root is `root/pom.xml`, the root first, then by folder; and
/// the POM files read under `root`.
pub fn modules(
    root: &Path,
    repository: &dyn Repository,
    warnings: &mut Vec<Warning>,
) -> (Vec<BuildModule>, Vec<PathBuf>) {
    let mut poms = Poms::new(repository);
    let mut found: BTreeMap<PathBuf, Effective> = BTreeMap::new();
    let mut queue = vec![root.join("pom.xml")];
    while let Some(path) = queue.pop() {
        if found.contains_key(&path) {
            continue;
        }
        let Some(effective) = poms.effective(&path, 0) else {
            continue;
        };
        let folder = path.parent().unwrap_or(root).to_path_buf();
        for module in &effective.pom.modules {
            let mut next = super::normalise(&folder.join(effective.interpolate(module)));
            if next.extension().is_none_or(|e| e != "xml") {
                next.push("pom.xml");
            }
            if next.is_file() {
                queue.push(next);
            } else {
                poms.warnings.push(Warning::about(
                    &path,
                    format!("module `{module}` has no pom.xml"),
                ));
            }
        }
        found.insert(path, effective);
    }
    let folders: BTreeMap<(String, String), PathBuf> = found
        .iter()
        .map(|(path, e)| {
            (
                (e.group.clone(), e.pom.artifact.clone()),
                path.parent().unwrap_or(root).to_path_buf(),
            )
        })
        .collect();
    let own: BTreeSet<(String, String)> = folders.keys().cloned().collect();
    let mut modules = Vec::new();
    for (path, effective) in &found {
        let dependencies: Vec<Declared> = effective
            .pom
            .dependencies
            .iter()
            .map(|d| effective.resolve(d))
            .collect();
        let module_refs = dependencies
            .iter()
            .filter_map(|d| folders.get(&(d.group.clone(), d.artifact.clone())).cloned())
            .collect();
        // What a sibling brings is on this module's class path too.
        let reached = reach(&dependencies, &folders, &found);
        let mut module = folders_of(path, effective);
        module.module_refs = module_refs;
        module.jars = poms.jars(reached, &own, &effective.managed);
        modules.push(module);
    }
    warnings.append(&mut poms.warnings);
    let mut read: Vec<PathBuf> = poms
        .parsed
        .into_keys()
        .filter(|p| p.starts_with(root))
        .collect();
    read.sort();
    (modules, read)
}

/// A module's dependencies and, through the modules among them, theirs.
fn reach(
    own: &[Declared],
    folders: &BTreeMap<(String, String), PathBuf>,
    modules: &BTreeMap<PathBuf, Effective>,
) -> Vec<Declared> {
    let mut found: Vec<Declared> = Vec::new();
    let mut seen = BTreeSet::new();
    let mut queue: VecDeque<(Declared, bool)> = own
        .iter()
        .map(|d| (d.clone(), d.scope.as_deref() == Some("test")))
        .collect();
    while let Some((dependency, test)) = queue.pop_front() {
        let key = (dependency.group.clone(), dependency.artifact.clone());
        if let Some(folder) = folders.get(&key) {
            if !seen.insert(key) {
                continue;
            }
            if let Some(module) = modules.get(&folder.join("pom.xml")) {
                for next in &module.pom.dependencies {
                    let next = module.resolve(next);
                    if matches!(next.scope.as_deref(), None | Some("compile" | "runtime")) {
                        queue.push_back((next, test));
                    }
                }
            }
            continue;
        }
        let scope = if test {
            Some("test".to_owned())
        } else {
            dependency.scope.clone()
        };
        found.push(Declared {
            scope,
            ..dependency
        });
    }
    found
}

/// A module's folders and release.
fn folders_of(path: &Path, effective: &Effective) -> BuildModule {
    let dir = path.parent().unwrap_or(Path::new("")).to_path_buf();
    let at = |folder: &str| super::normalise(&dir.join(folder));
    let target = effective.folder("directory", "target");
    let mut source_roots = vec![
        SourceRoot {
            path: at(&effective.folder("sourceDirectory", "src/main/java")),
            test: false,
        },
        SourceRoot {
            path: at(&effective.folder("testSourceDirectory", "src/test/java")),
            test: true,
        },
    ];
    source_roots.extend(
        effective
            .pom
            .added_sources
            .iter()
            .map(|(folder, test)| SourceRoot {
                path: at(&effective.interpolate(folder)),
                test: *test,
            }),
    );
    let release = ["maven.compiler.release", "maven.compiler.target"]
        .iter()
        .find_map(|p| effective.properties.get(*p).cloned())
        .or_else(|| effective.pom.release.clone())
        .or_else(|| effective.properties.get("java.version").cloned())
        .map(|r| effective.interpolate(&r));
    BuildModule {
        class_dirs: vec![
            ClassDir {
                path: at(&effective.folder("outputDirectory", &format!("{target}/classes"))),
                test: false,
            },
            ClassDir {
                path: at(
                    &effective.folder("testOutputDirectory", &format!("{target}/test-classes"))
                ),
                test: true,
            },
        ],
        source_roots,
        generated: generated_folders(&at(&target)),
        release,
        dir,
        ..BuildModule::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Nowhere;
    impl Repository for Nowhere {
        fn locate(&self, _: &str, _: &str, _: Option<&str>, _: Option<&str>) -> Option<Located> {
            None
        }
    }

    fn effective(content: &str) -> Effective {
        let pom = Pom::parse(Path::new("m/pom.xml"), content).unwrap_or_default();
        Effective {
            properties: pom.properties.clone(),
            group: pom.group.clone().unwrap_or_default(),
            version: pom.version.clone().unwrap_or_default(),
            pom,
            ..Effective::default()
        }
    }

    #[test]
    fn expressions_are_replaced_and_a_loop_ends() {
        let pom = effective(
            "<project><groupId>g</groupId><artifactId>a</artifactId><version>1</version>
             <properties><out>${project.artifactId}-${v}</out><v>${project.version}</v>
             <x>${y}${y}</x><y>${x}${x}</y></properties></project>",
        );
        assert_eq!(pom.interpolate("t/${out}"), "t/a-1");
        assert_eq!(pom.interpolate("${pom.groupId}.${missing}"), "g.${missing}");
        assert_eq!(pom.interpolate("${project.build.directory}/x"), "target/x");
        assert_eq!(pom.interpolate("${project.basedir}/x"), "m/x");
        assert!(pom.interpolate("${x}").len() < 20_000);
        assert_eq!(pom.interpolate("${open"), "${open");
    }

    #[test]
    fn a_pom_that_is_not_one_says_why() {
        assert!(Pom::parse(Path::new("p"), "<html/>").is_err());
        assert!(Pom::parse(Path::new("p"), "<project>").is_err());
        let mut poms = Poms::new(&Nowhere);
        assert!(poms.license(Path::new("/nowhere/pom.xml")).is_none());
        assert_eq!(poms.warnings.len(), 1);
    }

    #[test]
    fn a_repository_path_never_leaves_the_repository() {
        for (name, ok) in [
            ("1.0", true),
            ("..", false),
            ("a/b", false),
            ("", false),
            ("/etc", false),
        ] {
            assert_eq!(is_segment(name), ok, "{name}");
        }
        let repository = LocalRepository(PathBuf::from("/"));
        assert_eq!(repository.locate("a..b", "x", Some("1"), None), None);
        assert_eq!(repository.locate("a", "x", None, None), None);
    }
}
