//! Gradle: the projects `settings.gradle(.kts)` includes and what `build.gradle(.kts)` says in
//! literal form. A Gradle build is a program, and it is never run: what is computed is found by
//! the layout scan or given in the configuration.
//!
//! - Plan: [0006 § 1.7](../../../../docs/plans/pending/0006-java-archunit.md#17-decisions-this-plan-must-make),
//!   "Discovery without running the build"
//! - Requirement: [FR-EXT-JV-01](../../../../docs/prd.md#fr-ext-jv-01)
//! - Decision: [ADR-0041](../../../../docs/adr/0041-java-is-the-fourth-language.md)
//!
//! | Read | From |
//! | --- | --- |
//! | projects | `include("a", "b:c")`, `include ':a'`, `project(":a").projectDir = file("x")` |
//! | jars | `implementation("g:a:v")` and its kin, `group: 'g', name: 'a', version: 'v'`, `platform("g:a:v")`, and `libs.x.y` through `gradle/libs.versions.toml` |
//! | modules it uses | `project(":a")`, `projects.a.b` |
//! | the Java version | `JavaLanguageVersion.of(17)`, `sourceCompatibility`, `options.release` |

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

use super::maven::{Located, Repository, is_segment};
use super::{normalise, read_text};

/// The settings files, in the order Gradle looks for them.
pub const SETTINGS: [&str; 2] = ["settings.gradle", "settings.gradle.kts"];
/// The build files.
pub const BUILDS: [&str; 2] = ["build.gradle", "build.gradle.kts"];

/// A pattern that is a constant of this file; the tests compile each one.
fn regex(pattern: &'static str) -> Option<Regex> {
    Regex::new(pattern).ok()
}

static INCLUDE: LazyLock<Option<Regex>> =
    LazyLock::new(|| regex(r#"(?m)^\s*include\b\s*\(?((?:\s*["'][^"'\n]*["']\s*,?)+)"#));
static QUOTED: LazyLock<Option<Regex>> = LazyLock::new(|| regex(r#"["']([^"'\n]*)["']"#));
static PROJECT_DIR: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r#"project\(\s*["']([^"']+)["']\s*\)\.projectDir\s*=\s*(?:new\s+File\(\s*(?:settingsDir|rootDir|rootProject\.projectDir)\s*,|file\()\s*["']([^"'$]+)["']"#,
    )
});
static NOTATION: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r#"(?m)^\s*(\w+)\s*\(?\s*(platform\s*\(|enforcedPlatform\s*\()?\s*["']([\w.\-]+):([\w.\-]+)(?::([^"'$:@]*))?(?::([\w.\-]+))?[^"'\n]*["']"#,
    )
});
static MAP_NOTATION: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r#"(?m)^\s*(\w+)\s*\(?\s*group\s*[:=]\s*["']([\w.\-]+)["']\s*,\s*name\s*[:=]\s*["']([\w.\-]+)["'](?:\s*,\s*version\s*[:=]\s*["']([^"'$]+)["'])?"#,
    )
});
static SPRING_BOOT: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r#"\bid\s*\(?\s*["']org\.springframework\.boot["']\s*\)?\s*version\s*\(?\s*["']([^"'$]+)["']"#,
    )
});
static CATALOG_USE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(r"(?m)^\s*(\w+)\s*\(?\s*(platform\s*\(|enforcedPlatform\s*\()?\s*libs\.([\w.]+)")
});
static PROJECT_USE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(r#"\bproject\(\s*(?:path\s*[:=]\s*)?["'](:[^"']+)["']|\(?\s*\bprojects\.([\w.]+)"#)
});
static RELEASE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    regex(
        r#"JavaLanguageVersion\.of\(\s*["']?(\d+)|(?:sourceCompatibility|options\.release)\s*(?:=|\.set\()?\s*(?:JavaVersion\.VERSION_)?["']?(\d+(?:[._]\d+)?)"#,
    )
});

/// A script without its comments; a `//` inside quotes, as in a URL, is kept.
fn without_comments(script: &str) -> String {
    let mut out = String::with_capacity(script.len());
    let mut quote: Option<char> = None;
    let mut chars = script.chars().peekable();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(_), '\\') => {
                out.push(c);
                out.extend(chars.next());
                continue;
            }
            (Some(q), _) if c == q || c == '\n' => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '/') if chars.peek() == Some(&'/') => {
                while chars.next_if(|n| *n != '\n').is_some() {}
                continue;
            }
            (None, '/') if chars.peek() == Some(&'*') => {
                let mut last = ' ';
                for n in chars.by_ref().skip(1) {
                    if last == '*' && n == '/' {
                        break;
                    }
                    if n == '\n' {
                        out.push('\n');
                    }
                    last = n;
                }
                continue;
            }
            _ => {}
        }
        out.push(c);
    }
    out
}

/// The path of a Gradle project (`:a:b`) under the root.
fn project_folder(path: &str) -> PathBuf {
    path.split(':').filter(|s| !s.is_empty()).collect()
}

/// The folders of the projects a settings script includes, by project path, the parents of a
/// nested one included.
pub fn included(script: &str) -> BTreeMap<String, PathBuf> {
    let script = without_comments(script);
    let mut found = BTreeMap::new();
    let (Some(include), Some(quoted), Some(project_dir)) = (&*INCLUDE, &*QUOTED, &*PROJECT_DIR)
    else {
        return found;
    };
    for list in include.captures_iter(&script) {
        for name in quoted.captures_iter(&list[1]) {
            let mut path = String::new();
            for segment in name[1].split(':').filter(|s| !s.is_empty()) {
                path.push(':');
                path.push_str(segment);
                found.insert(path.clone(), project_folder(&path));
            }
        }
    }
    for moved in project_dir.captures_iter(&script) {
        let path = format!(":{}", moved[1].trim_start_matches(':'));
        found.insert(path, PathBuf::from(&moved[2]));
    }
    found
}

/// A dependency a build script names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Named {
    /// `groupId`.
    pub group: String,
    /// `artifactId`.
    pub artifact: String,
    /// The version, when written.
    pub version: Option<String>,
    /// The classifier, when written.
    pub classifier: Option<String>,
    /// Whether only tests use it.
    pub test: bool,
}

/// What a build script says in literal form.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Script {
    /// Jars.
    pub dependencies: Vec<Named>,
    /// Boms: the ones named, and the one the Spring Boot plugin brings.
    pub platforms: Vec<(String, String, String)>,
    /// Paths of the projects it uses.
    pub projects: BTreeSet<String>,
    /// The Java version.
    pub release: Option<String>,
}

/// Whether a configuration (`testImplementation`) is a test one, or `None` when the word is not a
/// dependency configuration at all.
fn configuration(word: &str) -> Option<bool> {
    let lower = word.to_ascii_lowercase();
    [
        "implementation",
        "api",
        "compile",
        "compileonly",
        "compileonlyapi",
        "runtime",
        "runtimeonly",
        "annotationprocessor",
        "developmentonly",
        "providedcompile",
        "providedruntime",
    ]
    .iter()
    .any(|c| lower.ends_with(c))
    .then(|| lower.contains("test"))
}

/// Reads a build script; `catalog` is `gradle/libs.versions.toml`'s libraries by accessor.
pub fn script(
    script: &str,
    catalog: &BTreeMap<String, (String, String, Option<String>)>,
) -> Script {
    let text = without_comments(script);
    let mut found = Script::default();
    let mut add = |word: &str,
                   platform: bool,
                   (group, artifact, version): (String, String, Option<String>),
                   classifier: Option<String>| {
        let Some(for_tests) = configuration(word) else {
            return;
        };
        if platform {
            if let Some(version) = version {
                found.platforms.push((group, artifact, version));
            }
        } else {
            found.dependencies.push(Named {
                group,
                artifact,
                version,
                classifier,
                test: for_tests,
            });
        }
    };
    let owned = |m: Option<regex::Match<'_>>| m.map(|m| m.as_str().to_owned());
    for c in NOTATION.iter().flat_map(|r| r.captures_iter(&text)) {
        let coordinates = (
            c[3].to_owned(),
            c[4].to_owned(),
            owned(c.get(5)).filter(|v| !v.is_empty()),
        );
        add(&c[1], c.get(2).is_some(), coordinates, owned(c.get(6)));
    }
    for c in MAP_NOTATION.iter().flat_map(|r| r.captures_iter(&text)) {
        add(
            &c[1],
            false,
            (c[2].to_owned(), c[3].to_owned(), owned(c.get(4))),
            None,
        );
    }
    for c in CATALOG_USE.iter().flat_map(|r| r.captures_iter(&text)) {
        if let Some(library) = catalog.get(&c[3]) {
            add(&c[1], c.get(2).is_some(), library.clone(), None);
        }
    }
    // With `io.spring.dependency-management`, or `SpringBootPlugin.BOM_COORDINATES`, the plugin's
    // version is the one its bom gives every dependency written without one.
    for c in SPRING_BOOT.iter().flat_map(|r| r.captures_iter(&text)) {
        found.platforms.push((
            "org.springframework.boot".to_owned(),
            "spring-boot-dependencies".to_owned(),
            c[1].to_owned(),
        ));
    }
    for c in PROJECT_USE.iter().flat_map(|r| r.captures_iter(&text)) {
        if let Some(path) = c.get(1) {
            found.projects.insert(path.as_str().to_owned());
        } else if let Some(accessor) = c.get(2) {
            // `projects.fooBar.baz` is `:foo-bar:baz`; both spellings are kept.
            let path = format!(":{}", accessor.as_str().replace('.', ":"));
            found.projects.insert(kebab(&path));
            found.projects.insert(path);
        }
    }
    found.release = RELEASE
        .iter()
        .flat_map(|r| r.captures_iter(&text))
        .find_map(|c| owned(c.get(1).or_else(|| c.get(2))))
        .map(|v| v.replace('_', "."));
    found
}

fn kebab(name: &str) -> String {
    name.chars()
        .flat_map(|c| {
            c.is_ascii_uppercase()
                .then_some('-')
                .into_iter()
                .chain(std::iter::once(c.to_ascii_lowercase()))
        })
        .collect()
}

/// The libraries of a version catalogue, by the accessor a script writes after `libs.`.
pub fn catalog(text: &str) -> BTreeMap<String, (String, String, Option<String>)> {
    let Ok(table) = text.parse::<toml::Table>() else {
        return BTreeMap::new();
    };
    let versions = table.get("versions").and_then(toml::Value::as_table);
    let version = |value: &toml::Value| -> Option<String> {
        match value {
            toml::Value::String(text) => Some(text.clone()),
            toml::Value::Table(rich) => {
                let named = rich.get("ref").and_then(toml::Value::as_str);
                match named {
                    Some(name) => versions?.get(name)?.as_str().map(str::to_owned),
                    None => ["strictly", "require", "prefer"]
                        .iter()
                        .find_map(|k| rich.get(*k)?.as_str().map(str::to_owned)),
                }
            }
            _ => None,
        }
    };
    let libraries = table.get("libraries").and_then(toml::Value::as_table);
    libraries
        .into_iter()
        .flatten()
        .filter_map(|(alias, value)| {
            let library = match value {
                toml::Value::String(text) => {
                    let mut parts = text.split(':');
                    (
                        parts.next()?.to_owned(),
                        parts.next()?.to_owned(),
                        parts.next().map(str::to_owned),
                    )
                }
                toml::Value::Table(entry) => {
                    let (group, name) = match entry.get("module").and_then(toml::Value::as_str) {
                        Some(module) => module.split_once(':')?,
                        None => (entry.get("group")?.as_str()?, entry.get("name")?.as_str()?),
                    };
                    (
                        group.to_owned(),
                        name.to_owned(),
                        entry.get("version").and_then(version),
                    )
                }
                _ => return None,
            };
            Some((alias.replace(['-', '_'], "."), library))
        })
        .collect()
}

/// `~/.gradle/caches/modules-2/files-2.1`: `group/artifact/version/<sha1>/<file>`.
#[derive(Debug, Clone)]
pub struct ModuleCache(pub PathBuf);

/// A version as numbers and words, so that `1.10` is after `1.9`.
fn version_key(version: &str) -> Vec<(u8, u64, String)> {
    version
        .split(['.', '-', '_', '+'])
        .map(|part| match part.parse::<u64>() {
            Ok(number) => (1, number, String::new()),
            Err(_) => (0, 0, part.to_ascii_lowercase()),
        })
        .collect()
}

impl Repository for ModuleCache {
    /// The version asked for, else the newest in the cache: Gradle upgrades a version when
    /// another dependency asks for a newer one, and a version a plugin sets is not in the
    /// script. The artifact is the same either way.
    fn locate(
        &self,
        group: &str,
        artifact: &str,
        version: Option<&str>,
        classifier: Option<&str>,
    ) -> Option<Located> {
        if !is_segment(group) || !is_segment(artifact) {
            return None;
        }
        let folder = self.0.join(group).join(artifact);
        let mut versions: Vec<String> = std::fs::read_dir(&folder)
            .ok()?
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        versions.sort_by_key(|v| version_key(v));
        let version = version
            .and_then(|v| versions.iter().find(|have| *have == v))
            .or(versions.last())?
            .clone();
        let suffix = classifier.map(|c| format!("-{c}")).unwrap_or_default();
        let find = |name: String| {
            let mut hashes: Vec<PathBuf> = std::fs::read_dir(folder.join(&version))
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path().join(&name))
                .filter(|p| p.is_file())
                .collect();
            hashes.sort();
            hashes.into_iter().next()
        };
        Some(Located {
            jar: find(format!("{artifact}-{version}{suffix}.jar")),
            pom: find(format!("{artifact}-{version}.pom")),
            version,
        })
    }
}

/// The projects of the build at `root`: the folder of each by its path (`:` for the root), and
/// the scripts read.
pub fn projects(root: &Path) -> (BTreeMap<String, PathBuf>, Vec<PathBuf>) {
    let mut found = BTreeMap::from([(":".to_owned(), root.to_path_buf())]);
    let mut read = Vec::new();
    for name in SETTINGS {
        let path = root.join(name);
        if let Ok(text) = read_text(&path) {
            for (project, folder) in included(&text) {
                found.insert(project, normalise(&root.join(folder)));
            }
            read.push(path);
            break;
        }
    }
    (found, read)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pattern_compiles() {
        for pattern in [
            &INCLUDE,
            &QUOTED,
            &PROJECT_DIR,
            &NOTATION,
            &MAP_NOTATION,
            &SPRING_BOOT,
            &CATALOG_USE,
            &PROJECT_USE,
            &RELEASE,
        ] {
            assert!(pattern.is_some());
        }
    }

    #[test]
    fn settings_include_projects_in_both_languages() {
        let groovy = "
            // include 'commented'
            include ':core', ':web:api'
            include 'tools'
            /* include 'also-commented' */
            project(':tools').projectDir = new File(settingsDir, '../shared/tools')
            includeBuild 'build-logic'
        ";
        let found = included(groovy);
        // Paths, not text: Windows writes `web\api`.
        let names: Vec<(&str, &Path)> = found
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_path()))
            .collect();
        assert_eq!(
            names,
            [
                (":core", "core"),
                (":tools", "../shared/tools"),
                (":web", "web"),
                (":web:api", "web/api")
            ]
            .map(|(name, path)| (name, Path::new(path)))
        );
        let kotlin = "include(\n  \"core\",\n  \"web\",\n)\nproject(\":web\").projectDir = file(\"apps/web\")";
        let found = included(kotlin);
        assert_eq!(found.get(":web"), Some(&PathBuf::from("apps/web")));
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn a_script_gives_its_literal_dependencies() {
        let catalog = catalog(
            r#"
            [versions]
            jackson = "2.17.0"
            rich = { strictly = "3.0" }
            [libraries]
            jackson-databind = { module = "com.fasterxml.jackson.core:jackson-databind", version.ref = "jackson" }
            plain = "g:plain:1.0"
            split_name = { group = "g", name = "split", version = { prefer = "2" } }
            bare = { module = "g:bare" }
            "#,
        );
        assert_eq!(catalog.len(), 4);
        let found = script(
            r#"
            plugins {
                id("java") version "1.0"
                id 'org.springframework.boot' version '3.1.0'
            }
            repositories { maven { url = "https://example.org/a:b" } }
            java { toolchain { languageVersion = JavaLanguageVersion.of(17) } }
            dependencies {
                implementation("com.google.guava:guava:33.0-jre")
                implementation(platform("org.springframework.boot:spring-boot-dependencies:3.2.0"))
                implementation "org.springframework:spring-core"
                implementation "org.ehcache:ehcache::jakarta"
                implementation "io.netty:netty:4.1:linux@jar"
                testImplementation group: 'junit', name: 'junit', version: '4.13'
                api(libs.jackson.databind) // a comment
                testImplementation(libs.split.name)
                implementation(project(":core"))
                implementation(projects.sharedModel.api)
                // implementation("x:commented:1")
            }
            "#,
            &catalog,
        );
        let dependencies: Vec<String> = found
            .dependencies
            .iter()
            .map(|d| {
                format!(
                    "{}:{}:{}:{}{}",
                    d.group,
                    d.artifact,
                    d.version.as_deref().unwrap_or("-"),
                    d.test,
                    d.classifier
                        .iter()
                        .fold(String::new(), |_, c| format!(":{c}"))
                )
            })
            .collect();
        assert_eq!(
            dependencies,
            [
                "com.google.guava:guava:33.0-jre:false",
                "org.springframework:spring-core:-:false",
                "org.ehcache:ehcache:-:false:jakarta",
                "io.netty:netty:4.1:false:linux",
                "junit:junit:4.13:true",
                "com.fasterxml.jackson.core:jackson-databind:2.17.0:false",
                "g:split:2:true",
            ]
        );
        let versions: Vec<&str> = found.platforms.iter().map(|(_, _, v)| v.as_str()).collect();
        assert_eq!(
            versions,
            ["3.2.0", "3.1.0"],
            "a bom named, then the plugin's"
        );
        assert_eq!(
            found
                .projects
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            [":core", ":shared-model:api", ":sharedModel:api"]
        );
        assert_eq!(found.release.as_deref(), Some("17"));
    }

    #[test]
    fn the_java_version_is_read_from_any_literal_form() {
        for (text, release) in [
            ("sourceCompatibility = JavaVersion.VERSION_1_8", Some("1.8")),
            ("sourceCompatibility = '11'", Some("11")),
            ("options.release = 21", Some("21")),
            ("options.release.set(25)", Some("25")),
            ("sourceCompatibility = javaVersion", None),
        ] {
            assert_eq!(
                script(text, &BTreeMap::new()).release.as_deref(),
                release,
                "{text}"
            );
        }
    }

    #[test]
    fn versions_order_by_number_and_a_release_is_after_its_candidate() {
        let mut versions = ["1.10", "1.9", "1.10-rc1", "1.2.3"];
        versions.sort_by_key(|v| version_key(v));
        assert_eq!(versions, ["1.2.3", "1.9", "1.10", "1.10-rc1"]);
    }
}
