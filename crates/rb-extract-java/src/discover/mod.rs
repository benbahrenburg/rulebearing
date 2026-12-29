//! Finding a Java build: its modules, where each keeps sources and compiled classes, and the
//! jars it depends on. No build tool is run.
//!
//! - Plan: [0006, Step 1](../../../../docs/plans/pending/0006-java-archunit.md#step-1-java-discovery-and-the-loader-options-6b)
//! - Requirement: [FR-EXT-JV-01](../../../../docs/prd.md#fr-ext-jv-01)
//! - Decision: [ADR-0041](../../../../docs/adr/0041-java-is-the-fourth-language.md)
//!
//! | [`Discovery`] | When |
//! | --- | --- |
//! | `explicit` | `languages.java.classes` or `jars` is set |
//! | `maven` | `pom.xml` at the root, unless there is a Gradle build beside it and only that one is compiled |
//! | `gradle` | a settings or build script at the root; projects the settings compute are added by the layout scan |
//! | `maven`, `gradle` | no build file at the root, and the builds in the folders directly below it are all of that kind |
//! | `layout` | none of these: every folder under the root with compiled output in Maven's or Gradle's place |

pub mod gradle;
pub mod maven;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use globset::{GlobBuilder, GlobSetBuilder};
use rb_model::{ExtractError, JavaOptions, Warning};

use gradle::ModuleCache;
use maven::{LocalRepository, Poms, Repository};

/// The languages whose classes Gradle keeps apart under `build/classes`.
const GRADLE_LANGUAGES: [&str; 4] = ["java", "groovy", "kotlin", "scala"];

/// Folders the layout scan does not enter.
const SKIPPED: [&str; 6] = ["node_modules", "target", "build", "src", "bin", "out"];

/// How a build was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Discovery {
    /// The reactor of `pom.xml`.
    Maven,
    /// The projects of a Gradle build.
    Gradle,
    /// The folders that hold compiled output.
    Layout,
    /// The configuration.
    Explicit,
}

impl Discovery {
    /// The word the receipt uses.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Maven => "maven",
            Self::Gradle => "gradle",
            Self::Layout => "layout",
            Self::Explicit => "explicit",
        }
    }
}

/// A folder of sources.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SourceRoot {
    /// The folder.
    pub path: PathBuf,
    /// Whether it holds tests.
    pub test: bool,
}

/// A folder of compiled classes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ClassDir {
    /// The folder.
    pub path: PathBuf,
    /// Whether it holds test classes.
    pub test: bool,
}

/// A jar and what it is called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JarRef {
    /// The file.
    pub path: PathBuf,
    /// Its group.
    pub group: String,
    /// Its artifact.
    pub artifact: String,
    /// Its version.
    pub version: String,
    /// Its POM.
    pub pom: Option<PathBuf>,
    /// Whether only tests use it.
    pub test: bool,
}

impl JarRef {
    /// A jar given by path, named by its file.
    pub fn loose(path: PathBuf) -> Self {
        let artifact = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        Self {
            path,
            group: String::new(),
            artifact,
            version: String::new(),
            pom: None,
            test: false,
        }
    }

    /// `group:artifact`, or the file's name for a jar given by path.
    pub fn name(&self) -> String {
        if self.group.is_empty() {
            self.artifact.clone()
        } else {
            format!("{}:{}", self.group, self.artifact)
        }
    }
}

/// One module of the build.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildModule {
    /// Its folder.
    pub dir: PathBuf,
    /// Where its sources are.
    pub source_roots: Vec<SourceRoot>,
    /// Folders that hold generated sources in trees of the generator's own shape.
    pub generated: Vec<PathBuf>,
    /// Where its classes are.
    pub class_dirs: Vec<ClassDir>,
    /// The folders of the modules it depends on.
    pub module_refs: Vec<PathBuf>,
    /// The jars it depends on, those of its dependencies included.
    pub jars: Vec<JarRef>,
    /// The Java version it is compiled for, as written.
    pub release: Option<String>,
}

/// A build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Build {
    /// Its modules, by folder.
    pub modules: Vec<BuildModule>,
    /// The jars to analyse beside them.
    pub jars: Vec<JarRef>,
    /// How it was found.
    pub discovery: Discovery,
    /// The build files read under the root, sorted.
    pub files: Vec<PathBuf>,
    /// What could not be read.
    pub warnings: Vec<Warning>,
}

/// A path with `.` and `..` worked out as text.
pub fn normalise(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                } else {
                    out.push("..");
                }
            }
            other => out.push(other),
        }
    }
    if out.as_os_str().is_empty() {
        out.push(".");
    }
    out
}

/// A path relative to the root, with `/`; `.` for the root itself. A path outside the root
/// starts with `..`.
pub fn display(path: &Path, root: &Path) -> String {
    let (path, root) = (normalise(path), normalise(root));
    let relative = if path.is_absolute() == root.is_absolute() && root != Path::new(".") {
        let shared = path
            .components()
            .zip(root.components())
            .take_while(|(a, b)| a == b)
            .count();
        let up = root.components().skip(shared).map(|_| Component::ParentDir);
        up.chain(path.components().skip(shared)).collect()
    } else {
        path
    };
    let text = relative.to_string_lossy().replace('\\', "/");
    if text.is_empty() {
        ".".to_owned()
    } else {
        text
    }
}

/// A build file's text; the reason as text when it cannot be read.
fn read_text(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Ok(text.trim_start_matches('\u{FEFF}').to_owned())
}

/// The folders in `path`, sorted.
fn folders(path: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    found.sort();
    found
}

/// Where the generators of a build whose output folder is `output` write sources.
fn generated_folders(output: &Path) -> Vec<PathBuf> {
    ["generated-sources", "generated-test-sources", "generated"]
        .iter()
        .map(|name| output.join(name))
        .filter(|p| p.is_dir())
        .collect()
}

/// Whether a source set's name says it holds tests: `test`, `integrationTest`, `testFixtures`.
fn is_test_set(name: &str) -> bool {
    name.to_ascii_lowercase().contains("test")
}

/// A folder's class directories in Gradle's place, `build/classes/<language>/<set>`, with the
/// source folders that match them.
fn gradle_folders(dir: &Path) -> BuildModule {
    let build = dir.join("build");
    let mut module = BuildModule {
        dir: dir.to_path_buf(),
        generated: generated_folders(&build),
        ..BuildModule::default()
    };
    let mut sets = BTreeSet::new();
    for language in folders(&build.join("classes")) {
        let name = language.file_name().unwrap_or_default().to_string_lossy();
        if !GRADLE_LANGUAGES.contains(&name.as_ref()) {
            continue;
        }
        for set in folders(&language) {
            let name = set.file_name().unwrap_or_default().to_string_lossy();
            let test = is_test_set(&name);
            sets.insert((name.into_owned(), test));
            module.class_dirs.push(ClassDir { path: set, test });
        }
    }
    for (set, test) in sets {
        // Java files may also sit beside Groovy, Kotlin or Scala ones.
        for language in GRADLE_LANGUAGES {
            let path = dir.join("src").join(&set).join(language);
            if path.is_dir() {
                module.source_roots.push(SourceRoot { path, test });
            }
        }
    }
    module
}

/// A folder's class directories in Maven's place.
fn maven_folders(dir: &Path) -> BuildModule {
    let mut module = BuildModule {
        dir: dir.to_path_buf(),
        generated: generated_folders(&dir.join("target")),
        ..BuildModule::default()
    };
    for (set, classes, test) in [("main", "classes", false), ("test", "test-classes", true)] {
        let path = dir.join("target").join(classes);
        if path.is_dir() {
            module.class_dirs.push(ClassDir { path, test });
        }
        let path = dir.join("src").join(set).join("java");
        if path.is_dir() {
            module.source_roots.push(SourceRoot { path, test });
        }
    }
    module
}

/// Every folder under `root` that holds compiled output in Maven's or Gradle's place.
fn scan(root: &Path) -> Vec<BuildModule> {
    let mut found = Vec::new();
    let mut queue = vec![root.to_path_buf()];
    while let Some(dir) = queue.pop() {
        for module in [maven_folders(&dir), gradle_folders(&dir)] {
            if !module.class_dirs.is_empty() {
                found.push(module);
            }
        }
        queue.extend(folders(&dir).into_iter().filter(|f| {
            let name = f.file_name().unwrap_or_default().to_string_lossy();
            !name.starts_with('.') && !SKIPPED.contains(&name.as_ref())
        }));
    }
    found.sort_by(|a, b| a.dir.cmp(&b.dir));
    found
}

fn gradle_modules(
    root: &Path,
    cache: &dyn Repository,
    warnings: &mut Vec<Warning>,
) -> (Vec<BuildModule>, Vec<PathBuf>) {
    let (projects, mut files) = gradle::projects(root);
    let catalog_path = root.join("gradle/libs.versions.toml");
    let catalog = read_text(&catalog_path)
        .map(|t| gradle::catalog(&t))
        .unwrap_or_default();
    if catalog_path.is_file() {
        files.push(catalog_path);
    }
    let mut dirs: BTreeSet<PathBuf> = projects.values().cloned().collect();
    // What the settings compute.
    dirs.extend(scan(root).into_iter().map(|m| m.dir));
    let mut scripts: BTreeMap<PathBuf, gradle::Script> = BTreeMap::new();
    for dir in &dirs {
        // A build may name a project's script after the project.
        let named = dir.file_name().map(|n| {
            let name = n.to_string_lossy().into_owned();
            [format!("{name}.gradle"), format!("{name}.gradle.kts")]
        });
        let candidates = gradle::BUILDS
            .iter()
            .map(|b| (*b).to_owned())
            .chain(named.into_iter().flatten());
        for name in candidates {
            let path = dir.join(name);
            if let Ok(text) = read_text(&path) {
                scripts.insert(dir.clone(), gradle::script(&text, &catalog));
                files.push(path);
                break;
            }
        }
    }
    // The root script configures every project through `allprojects` and `subprojects`.
    let shared = scripts.get(root).cloned().unwrap_or_default();
    let mut poms = Poms::new(cache);
    let modules = dirs
        .iter()
        .map(|dir| {
            let own = scripts.get(dir).cloned().unwrap_or_default();
            let mut dependencies = Vec::new();
            let mut platforms = shared.platforms.clone();
            let mut refs = Vec::new();
            // The projects it uses bring their own jars.
            let mut seen = BTreeSet::from([dir.clone()]);
            let mut queue = vec![own.clone()];
            while let Some(script) = queue.pop() {
                dependencies.extend(script.dependencies.clone());
                platforms.extend(script.platforms.clone());
                for used in script.projects.iter().filter_map(|p| projects.get(p)) {
                    if seen.insert(used.clone()) {
                        refs.push(used.clone());
                        queue.extend(scripts.get(used).cloned());
                    }
                }
            }
            dependencies.extend(shared.dependencies.clone());
            BuildModule {
                module_refs: refs,
                jars: poms.jars_of(&dependencies, &platforms),
                release: own.release.or_else(|| shared.release.clone()),
                ..gradle_folders(dir)
            }
        })
        .collect();
    warnings.append(&mut poms.warnings);
    files.sort();
    (modules, files)
}

/// The files or folders under `root` that `globs` match, sorted; a glob that matches nothing is
/// an error that names its key.
fn matching(
    root: &Path,
    globs: &[String],
    key: &str,
    wanted: impl Fn(&Path) -> bool,
) -> Result<Vec<PathBuf>, ExtractError> {
    let error = |glob: &str, reason: String| ExtractError::UnsupportedFile {
        path: root.to_path_buf(),
        reason: format!("languages.java.{key}: `{glob}` {reason}"),
    };
    let mut found = BTreeSet::new();
    for glob in globs {
        let written = Path::new(glob);
        // A plain path, absolute ones included.
        let plain = normalise(&root.join(written));
        if wanted(&plain) {
            found.insert(plain);
            continue;
        }
        let text = glob.trim_start_matches("./").trim_end_matches('/');
        let compiled = GlobBuilder::new(text)
            .literal_separator(true)
            .build()
            .map_err(|e| error(glob, e.to_string()))?;
        let set = GlobSetBuilder::new()
            .add(compiled)
            .build()
            .map_err(|e| error(glob, e.to_string()))?;
        // Start where the pattern starts to vary.
        let fixed: PathBuf = Path::new(text)
            .components()
            .take_while(|c| {
                !c.as_os_str()
                    .to_string_lossy()
                    .contains(['*', '?', '[', '{'])
            })
            .collect();
        let before = found.len();
        let mut queue = vec![root.join(&fixed)];
        while let Some(folder) = queue.pop() {
            for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                let path = entry.path();
                if wanted(&path) && set.is_match(path.strip_prefix(root).unwrap_or(&path)) {
                    found.insert(path);
                } else if entry.file_type().is_ok_and(|t| t.is_dir()) {
                    queue.push(path);
                }
            }
        }
        if found.len() == before {
            return Err(error(glob, "matches nothing".to_owned()));
        }
    }
    Ok(found.into_iter().collect())
}

/// The module a class directory given in the configuration belongs to: the folder above
/// `target` or `build` when it is in one's place, else the directory itself.
fn module_of(classes: &Path) -> (PathBuf, bool) {
    let name = |p: Option<&Path>| {
        p.and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let last = name(Some(classes));
    let up = |n: usize| classes.ancestors().nth(n);
    if name(up(1)) == "target" {
        return (
            up(2).unwrap_or(classes).to_path_buf(),
            last == "test-classes",
        );
    }
    if name(up(3)) == "build" && name(up(2)) == "classes" {
        return (up(4).unwrap_or(classes).to_path_buf(), is_test_set(&last));
    }
    (classes.to_path_buf(), false)
}

fn explicit(root: &Path, options: &JavaOptions) -> Result<Vec<BuildModule>, ExtractError> {
    let globs = options.classes.as_deref().unwrap_or_default();
    let mut modules: BTreeMap<PathBuf, BuildModule> = BTreeMap::new();
    for path in matching(root, globs, "classes", Path::is_dir)? {
        let (dir, test) = module_of(&path);
        modules
            .entry(dir.clone())
            .or_insert_with(|| {
                let (maven, gradle) = (maven_folders(&dir), gradle_folders(&dir));
                BuildModule {
                    source_roots: [maven.source_roots, gradle.source_roots].concat(),
                    generated: [maven.generated, gradle.generated].concat(),
                    dir,
                    ..BuildModule::default()
                }
            })
            .class_dirs
            .push(ClassDir { path, test });
    }
    Ok(modules.into_values().collect())
}

fn home(rest: &str) -> PathBuf {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    PathBuf::from(home.unwrap_or_default()).join(rest)
}

/// The local Maven repository: the option, else `~/.m2/repository`.
fn maven_repository(root: &Path, options: &JavaOptions) -> LocalRepository {
    LocalRepository(match &options.maven_repository {
        Some(path) => root.join(path),
        None => home(".m2/repository"),
    })
}

/// Gradle's module cache: the option, else `$GRADLE_USER_HOME`'s or `~/.gradle`'s.
fn gradle_cache(root: &Path, options: &JavaOptions) -> ModuleCache {
    const FILES: &str = "caches/modules-2/files-2.1";
    ModuleCache(match &options.gradle_cache {
        Some(path) => root.join(path),
        None => std::env::var_os("GRADLE_USER_HOME")
            .map_or_else(|| home(".gradle"), PathBuf::from)
            .join(FILES),
    })
}

/// The licence each jar's POM declares, looked up as it is asked for; its parents' POMs are found
/// where the jar was.
pub struct Licenses {
    repository: Box<dyn Repository>,
    known: BTreeMap<PathBuf, Option<String>>,
}

impl Licenses {
    /// The licences of the jars of `build`.
    pub fn new(root: &Path, options: &JavaOptions, build: &Build) -> Self {
        Self {
            repository: if build.discovery == Discovery::Gradle {
                Box::new(gradle_cache(root, options))
            } else {
                Box::new(maven_repository(root, options))
            },
            known: BTreeMap::new(),
        }
    }

    /// The licence of a jar; `None` when it has no POM or the POM names none.
    pub fn of(&mut self, jar: &JarRef) -> Option<String> {
        let pom = jar.pom.as_ref()?;
        if let Some(known) = self.known.get(pom) {
            return known.clone();
        }
        let license = Poms::new(self.repository.as_ref()).license(pom);
        self.known.insert(pom.clone(), license.clone());
        license
    }
}

/// Whether a build file at `root` says there is a Java build.
pub fn has_build_file(root: &Path) -> bool {
    std::iter::once("pom.xml")
        .chain(gradle::SETTINGS)
        .chain(gradle::BUILDS)
        .any(|name| root.join(name).is_file())
}

/// Replaces every module's source roots with the configured ones.
fn use_roots(
    root: &Path,
    roots: &[String],
    modules: &mut [BuildModule],
) -> Result<(), ExtractError> {
    let roots: Vec<PathBuf> = roots.iter().map(|r| normalise(&root.join(r))).collect();
    if let Some(missing) = roots.iter().find(|r| !r.is_dir()) {
        return Err(ExtractError::UnsupportedFile {
            path: missing.clone(),
            reason: "languages.java.sourceRoots: no such folder".to_owned(),
        });
    }
    // A root inside one module is that module's; one outside them all is everyone's.
    let owner = |r: &Path| {
        modules
            .iter()
            .filter(|m| r.starts_with(&m.dir))
            .map(|m| m.dir.clone())
            .max_by_key(|d| d.components().count())
    };
    let placed: Vec<(PathBuf, Option<PathBuf>)> =
        roots.into_iter().map(|r| (r.clone(), owner(&r))).collect();
    for module in modules.iter_mut() {
        module.generated.clear();
        module.source_roots = placed
            .iter()
            .filter(|(_, owner)| owner.as_ref().is_none_or(|o| *o == module.dir))
            .map(|(path, _)| SourceRoot {
                test: path
                    .strip_prefix(&module.dir)
                    .unwrap_or(path)
                    .components()
                    .any(|c| is_test_set(&c.as_os_str().to_string_lossy())),
                path: path.clone(),
            })
            .collect();
    }
    Ok(())
}

/// Modules, the build files read, and how they were found.
type Described = (Vec<BuildModule>, Vec<PathBuf>, Discovery);

/// The modules the build files in `folder` describe; `None` when it has none.
///
/// A repository may carry a Maven and a Gradle build of the same sources. The one that was run is
/// the one with classes; Maven's is taken when both were, or neither.
fn described(
    folder: &Path,
    root: &Path,
    options: &JavaOptions,
    warnings: &mut Vec<Warning>,
) -> Option<Described> {
    let has = |names: &[&str]| names.iter().any(|n| folder.join(n).is_file());
    let compiled = |modules: &[BuildModule]| {
        modules
            .iter()
            .flat_map(|m| &m.class_dirs)
            .any(|c| c.path.is_dir())
    };
    let gradle = |warnings: &mut Vec<Warning>| {
        let cache = gradle_cache(root, options);
        let (modules, files) = gradle_modules(folder, &cache, warnings);
        (modules, files, Discovery::Gradle)
    };
    let has_gradle = has(&gradle::SETTINGS) || has(&gradle::BUILDS);
    if has(&["pom.xml"]) {
        let mut own = Vec::new();
        let (modules, files) = maven::modules(folder, &maven_repository(root, options), &mut own);
        if has_gradle && !compiled(&modules) {
            let mut others = Vec::new();
            let found = gradle(&mut others);
            if compiled(&found.0) {
                warnings.append(&mut others);
                return Some(found);
            }
        }
        warnings.append(&mut own);
        Some((modules, files, Discovery::Maven))
    } else {
        has_gradle.then(|| gradle(warnings))
    }
}

/// The modules of the build at `root`, else of the builds in the folders directly below it, with
/// every other folder that holds compiled output.
fn built(root: &Path, options: &JavaOptions, warnings: &mut Vec<Warning>) -> Described {
    if let Some(found) = described(root, root, options, warnings) {
        return found;
    }
    let mut modules: Vec<BuildModule> = Vec::new();
    let mut files = Vec::new();
    let mut kinds = Vec::new();
    for folder in folders(root) {
        if let Some((found, read, kind)) = described(&folder, root, options, warnings) {
            modules.extend(found);
            files.extend(read);
            kinds.push(kind);
        }
    }
    let known: BTreeSet<PathBuf> = modules.iter().map(|m| m.dir.clone()).collect();
    let others: Vec<BuildModule> = scan(root)
        .into_iter()
        .filter(|m| !known.contains(&m.dir))
        .collect();
    let discovery = match kinds.as_slice() {
        [first, rest @ ..] if others.is_empty() && rest.iter().all(|k| k == first) => *first,
        _ => Discovery::Layout,
    };
    modules.extend(others);
    modules.sort_by(|a, b| a.dir.cmp(&b.dir));
    files.sort();
    (modules, files, discovery)
}

/// Finds the build under `root`.
///
/// # Errors
/// [`ExtractError::NoModulesFound`] when nothing under `root` is a Java build,
/// [`ExtractError::NoClassOutput`] when one is and nothing in it is compiled, and
/// [`ExtractError::UnsupportedFile`] when an option matches nothing or is not a pattern.
pub fn discover(root: &Path, options: &JavaOptions) -> Result<Build, ExtractError> {
    let mut warnings = Vec::new();
    let given = options.jars.as_deref().unwrap_or_default();
    let is_jar = |p: &Path| p.is_file() && p.extension().is_some_and(|e| e == "jar");
    let mut jars: Vec<JarRef> = matching(root, given, "jars", is_jar)?
        .into_iter()
        .map(JarRef::loose)
        .collect();
    let (mut modules, files, discovery) = if options.classes.is_some() || !jars.is_empty() {
        (explicit(root, options)?, Vec::new(), Discovery::Explicit)
    } else {
        built(root, options, &mut warnings)
    };
    if let Some(excluded) = &options.exclude_modules {
        let pattern =
            regex::Regex::new(&excluded.joined()).map_err(|e| ExtractError::UnsupportedFile {
                path: root.to_path_buf(),
                reason: format!("languages.java.excludeModules: {e}"),
            })?;
        modules.retain(|m| !pattern.is_match(&display(&m.dir, root)));
    }
    if let Some(roots) = &options.source_roots {
        use_roots(root, roots, &mut modules)?;
    }
    let found_nothing = modules.is_empty() && jars.is_empty();
    for module in &mut modules {
        module
            .class_dirs
            .retain(|c| c.path.is_dir() && options.reads(c.test));
    }
    if found_nothing && discovery == Discovery::Layout {
        return Err(ExtractError::NoModulesFound);
    }
    if jars.is_empty() && modules.iter().all(|m| m.class_dirs.is_empty()) {
        return Err(ExtractError::NoClassOutput {
            path: root.to_path_buf(),
        });
    }
    for module in &modules {
        let has_sources = module.source_roots.iter().any(|r| r.path.is_dir());
        if module.class_dirs.is_empty() && has_sources && options.include_tests.is_none() {
            warnings.push(Warning::about(
                &module.dir,
                "no compiled classes, so this module is not in the graph; run `mvn compile` or `gradle classes`",
            ));
        }
    }
    modules.retain(|m| !m.class_dirs.is_empty());
    if options.include_jars == Some(true) {
        let mut seen: BTreeSet<PathBuf> = jars.iter().map(|j| j.path.clone()).collect();
        for jar in modules.iter().flat_map(|m| &m.jars) {
            if options.reads(jar.test) && seen.insert(jar.path.clone()) {
                jars.push(jar.clone());
            }
        }
        jars.sort_by(|a, b| a.path.cmp(&b.path));
    }
    Ok(Build {
        modules,
        jars,
        discovery,
        files,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_worked_out_as_text() {
        for (path, expected) in [
            ("a/./b/../c", "a/c"),
            ("a/..", "."),
            ("../a", "../a"),
            ("../../a/b", "../../a/b"),
            ("/a/../b", "/b"),
        ] {
            assert_eq!(normalise(Path::new(path)), Path::new(expected), "{path}");
        }
        assert_eq!(display(Path::new("./a/b"), Path::new(".")), "a/b");
        assert_eq!(display(Path::new("r"), Path::new("r")), ".");
        assert_eq!(display(Path::new("r/x/../y"), Path::new("./r")), "y");
        assert_eq!(display(Path::new("/r/a"), Path::new("/r/b/c")), "../../a");
        assert_eq!(display(Path::new("../a"), Path::new(".")), "../a");
        assert_eq!(display(Path::new("/a"), Path::new("r")), "/a");
    }

    #[test]
    fn a_class_directory_says_which_module_it_is_in() {
        for (path, dir, test) in [
            ("a/target/classes", "a", false),
            ("a/target/test-classes", "a", true),
            ("a/build/classes/java/main", "a", false),
            ("a/build/classes/java/integrationTest", "a", true),
            ("lib/classes", "lib/classes", false),
        ] {
            assert_eq!(
                module_of(Path::new(path)),
                (PathBuf::from(dir), test),
                "{path}"
            );
        }
    }

    #[test]
    fn a_jar_is_named_by_its_coordinates_or_its_file() {
        let mut jar = JarRef::loose(PathBuf::from("lib/tools-1.0.jar"));
        assert_eq!(jar.name(), "tools-1.0");
        jar.group = "g".to_owned();
        jar.artifact = "a".to_owned();
        assert_eq!(jar.name(), "g:a");
    }
}
