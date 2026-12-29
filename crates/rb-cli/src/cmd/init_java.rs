//! `init` for Java: where the build is, and the layers or the onion its packages name.
//!
//! - Plan: [0006, Step 11](../../../../docs/plans/pending/0006-java-archunit.md#step-11-presets-init-place-the-cache-key-the-self-check-the-documentation-6g)
//!   ("`init` detects `pom.xml`, `build.gradle` and `build.gradle.kts`, selects `rulebearing:java`,
//!   and proposes layer rules from `domain`, `application`, `infrastructure`, `adapter` and `web`
//!   package segments, and an `onion` shorthand when the `JHipster` or buckpal package shape is
//!   present")
//! - Decisions: [ADR-0041](../../../../docs/adr/0041-java-is-the-fourth-language.md),
//!   [ADR-0087](../../../../docs/adr/0087-layers-by-name-and-a-graph-narrowed-by-type.md),
//!   [ADR-0014](../../../../docs/adr/0014-no-invented-cross-language-edges.md)
//! - Requirements: [FR-CLI-08](../../../../docs/prd.md#fr-cli-08),
//!   [FR-CLI-03](../../../../docs/prd.md#fr-cli-03)
//!
//! | Shape | Packages, under one prefix | Domain | Application | Adapters |
//! | --- | --- | --- | --- | --- |
//! | `JHipster` | `domain` and `infrastructure.primary` or `infrastructure.secondary` | `domain` | `application` | `primary`, `secondary` |
//! | buckpal | `application.port` and `adapter.in` or `adapter.out` | `application.domain.model`, else `domain` | `application.port`, `application.service`, `application.domain.service` | `in`, `out` |
//!
//! A repository of either shape often repeats it once per bounded context, so contexts share one
//! `onion` entry over their common prefix (`com.shop..domain..`) and are judged together. The
//! onion considers the edges between rings only: the class that wires an application together is
//! in none of them. Packages in neither shape get one `forbidden` rule per layer but the
//! outermost, as .NET namespaces do ([`crate::cmd::init_graph`]).
//!
//! A test is in the package of what it tests, so test source folders name no layer, the layer
//! rules leave them out by path, and the onion leaves the test classes out by name.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use rb_model::{Language, Module};

use crate::cmd::init::{Proposed, Section, quoted, regex_escape};
use crate::cmd::init_graph::slug;

/// Where the Java build is, and so what `languages.java` says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JavaSource {
    /// At the root, where the extractor finds it without being told.
    Root,
    /// In folders below it (`languages.java: {}`).
    Below,
}

/// The files that say a folder is a Maven or a Gradle build.
const MARKERS: &[&str] = &[
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "settings.gradle",
    "settings.gradle.kts",
];

fn is_build(dir: &Path) -> bool {
    MARKERS.iter().any(|m| dir.join(m).is_file())
}

/// Whether the build in `dir` has compiled classes.
#[cfg(feature = "extract-java")]
fn is_compiled(dir: &Path) -> bool {
    rb_extract_java::discover::discover(dir, &rb_model::JavaOptions::default())
        .is_ok_and(|build| build.modules.iter().any(|m| !m.class_dirs.is_empty()))
}

#[cfg(not(feature = "extract-java"))]
fn is_compiled(_: &Path) -> bool {
    false
}

/// The Java build at the root or in one of `folders`, the folders directly below it.
///
/// Naming a build below the root makes its classes a condition of every run, so when it is not
/// the `only` language found it counts once it is compiled. The Gradle script of a mobile
/// application's `android/` folder is no reason to ask a TypeScript repository for a Java build.
pub fn find(root: &Path, folders: &[String], only: bool) -> Option<JavaSource> {
    if is_build(root) {
        return Some(JavaSource::Root);
    }
    folders
        .iter()
        .map(|f| root.join(f))
        .any(|dir| is_build(&dir) && (only || is_compiled(&dir)))
        .then_some(JavaSource::Below)
}

/// The layers, innermost first.
pub const LAYERS: &[&str] = &["domain", "application", "infrastructure", "adapter", "web"];

/// The `pathNot` of every layer rule: a source folder of tests (`src/test/`,
/// `src/integrationTest/`).
pub const TEST_SOURCES: &str = "(^|/)src/[^/]*[tT]est[^/]*/";

/// The types an onion's `ignoreDependency` takes for tests, by the names Surefire and Failsafe
/// give them, a nested class with its outer one: rings are packages, so a path cannot say it.
pub const TEST_TYPES: &str = r"(Tests?|TestCase|[a-z0-9]IT)(\$.*)?$";

/// Whether a module is in a source folder of tests, which is what [`TEST_SOURCES`] matches.
pub fn is_test_source(source: &str) -> bool {
    let folders: Vec<&str> = source.split('/').collect();
    folders
        .windows(3)
        .any(|three| three[0] == "src" && (three[1].contains("test") || three[1].contains("Test")))
}

/// The packages of the Java modules outside the tests.
fn packages(modules: &[Module]) -> BTreeSet<&str> {
    modules
        .iter()
        .filter(|m| m.language == Some(Language::Java) && !is_test_source(&m.source))
        .flat_map(|m| m.namespaces.iter().flatten())
        .map(String::as_str)
        .collect()
}

/// `package` under `prefix`; `prefix` may be empty.
fn joined(prefix: &str, package: &str) -> String {
    if prefix.is_empty() {
        package.to_owned()
    } else {
        format!("{prefix}.{package}")
    }
}

/// Whether `package` is `parent` or a package below it.
fn is_within(package: &str, parent: &str) -> bool {
    parent.is_empty()
        || package
            .strip_prefix(parent)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// The prefixes under which `first` is followed by one of `second`.
fn prefixes(packages: &BTreeSet<&str>, first: &str, second: [&str; 2]) -> BTreeSet<String> {
    packages
        .iter()
        .filter_map(|package| {
            let parts: Vec<&str> = package.split('.').collect();
            let at = parts
                .windows(2)
                .position(|two| two[0] == first && second.contains(&two[1]))?;
            Some(parts[..at].join("."))
        })
        .collect()
}

/// An onion architecture read from the packages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Onion {
    /// The package that holds every context, empty when they share none.
    pub common: String,
    /// The packages the shape was found under, one per bounded context.
    pub contexts: BTreeSet<String>,
    /// Each ring's packages below a context, by its key: `domainModels`, `applicationServices`
    /// or an adapter's name.
    pub rings: BTreeMap<&'static str, Vec<&'static str>>,
}

impl Onion {
    fn new(contexts: BTreeSet<String>) -> Self {
        let mut shared: Option<Vec<&str>> = None;
        for context in &contexts {
            let parts: Vec<&str> = context.split('.').collect();
            shared = Some(match shared {
                None => parts,
                Some(so_far) => so_far
                    .into_iter()
                    .zip(parts)
                    .take_while(|(a, b)| a == b)
                    .map(|(a, _)| a)
                    .collect(),
            });
        }
        Self {
            common: shared.unwrap_or_default().join("."),
            contexts,
            rings: BTreeMap::new(),
        }
    }

    /// Puts in `ring` those of `candidates` that hold code in some context.
    fn ring(&mut self, packages: &BTreeSet<&str>, ring: &'static str, candidates: &[&'static str]) {
        let held: Vec<&str> = candidates
            .iter()
            .copied()
            .filter(|candidate| {
                self.contexts.iter().any(|context| {
                    let whole = joined(context, candidate);
                    packages.iter().any(|p| is_within(p, &whole))
                })
            })
            .collect();
        if !held.is_empty() {
            self.rings.insert(ring, held);
        }
    }

    /// The package identifier of `package` in every context.
    fn identifier(&self, package: &str) -> String {
        if self.contexts.len() == 1 {
            format!("{}..", joined(&self.common, package))
        } else {
            format!("{}..{package}..", self.common)
        }
    }

    /// Whether the onion judges the layers under `prefix`.
    fn covers(&self, prefix: &str) -> bool {
        if self.contexts.len() == 1 {
            is_within(prefix, &self.common)
        } else {
            self.common.is_empty() || is_within(prefix, &self.common)
        }
    }
}

const DOMAIN: &str = "domainModels";
const APPLICATION: &str = "applicationServices";

/// The onion the packages have the shape of: `JHipster`'s, else buckpal's.
pub fn onion(packages: &BTreeSet<&str>) -> Option<Onion> {
    let holds = |prefix: &str, package: &str| {
        let whole = joined(prefix, package);
        packages.iter().any(|p| is_within(p, &whole))
    };
    let mut jhipster = prefixes(packages, "infrastructure", ["primary", "secondary"]);
    jhipster.retain(|prefix| holds(prefix, "domain"));
    if !jhipster.is_empty() {
        let mut onion = Onion::new(jhipster);
        onion.ring(packages, DOMAIN, &["domain"]);
        onion.ring(packages, APPLICATION, &["application"]);
        onion.ring(packages, "primary", &["infrastructure.primary"]);
        onion.ring(packages, "secondary", &["infrastructure.secondary"]);
        return Some(onion);
    }
    let mut buckpal = prefixes(packages, "adapter", ["in", "out"]);
    buckpal.retain(|prefix| holds(prefix, "application.port"));
    if buckpal.is_empty() {
        return None;
    }
    let mut onion = Onion::new(buckpal);
    onion.ring(packages, DOMAIN, &["application.domain.model", "domain"]);
    onion.ring(
        packages,
        APPLICATION,
        &[
            "application.port",
            "application.service",
            "application.domain.service",
        ],
    );
    onion.ring(packages, "in", &["adapter.in"]);
    onion.ring(packages, "out", &["adapter.out"]);
    Some(onion)
}

/// The `rules.onion` entry of an onion.
fn onion_rule(onion: &Onion) -> Proposed {
    let ring = |key: &str| -> Option<String> {
        let identifiers: Vec<String> = onion
            .rings
            .get(key)?
            .iter()
            .map(|p| onion.identifier(p))
            .collect();
        Some(match identifiers.as_slice() {
            [one] => format!("{{ package: {} }}", quoted(one)),
            several => format!(
                "{{ package: [{}] }}",
                several
                    .iter()
                    .map(|i| quoted(i))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        })
    };
    let mut yaml = String::new();
    let _ = writeln!(yaml, "    - name: onion");
    let _ = writeln!(
        yaml,
        "      comment: {}",
        quoted(
            "Dependencies point inwards: the domain knows neither the application services nor the adapters, and an adapter knows no other adapter."
        )
    );
    let _ = writeln!(
        yaml,
        "      fix: {}",
        quoted(
            "Declare what the inner ring needs as an interface there and implement it in the adapter; have two adapters meet through the application services."
        )
    );
    let _ = writeln!(yaml, "      severity: error");
    let _ = writeln!(yaml, "      language: java");
    let _ = writeln!(yaml, "      considering: layers");
    let _ = writeln!(
        yaml,
        "      ignoreDependency: [{{ from: {}, to: \".\" }}]",
        quoted(TEST_TYPES)
    );
    for key in [DOMAIN, APPLICATION] {
        if let Some(written) = ring(key) {
            let _ = writeln!(yaml, "      {key}: {written}");
        }
    }
    let _ = writeln!(yaml, "      adapters:");
    for key in onion
        .rings
        .keys()
        .filter(|key| ![DOMAIN, APPLICATION].contains(key))
    {
        if let Some(written) = ring(key) {
            let _ = writeln!(yaml, "        {key}: {written}");
        }
    }
    Proposed {
        name: "onion".to_owned(),
        yaml,
        section: Section::Onion,
    }
}

/// The layers of each application: by the package before the first segment that names a layer,
/// the layers it has, where there are two or more.
pub fn layerings(packages: &BTreeSet<&str>) -> BTreeMap<String, Vec<&'static str>> {
    let mut found: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    for package in packages {
        let parts: Vec<&str> = package.split('.').collect();
        let first = parts.iter().enumerate().find_map(|(at, part)| {
            let layer = LAYERS.iter().position(|l| l == part)?;
            Some((parts[..at].join("."), layer))
        });
        if let Some((prefix, layer)) = first {
            found.entry(prefix).or_default().insert(layer);
        }
    }
    found
        .into_iter()
        .filter(|(_, layers)| layers.len() >= 2)
        .map(|(prefix, layers)| (prefix, layers.into_iter().map(|i| LAYERS[i]).collect()))
        .collect()
}

/// The pattern over the package for `layers` under `prefix`.
fn layer_pattern(prefix: &str, layers: &[&str]) -> String {
    let alternation = match layers {
        [one] => (*one).to_owned(),
        several => format!("({})", several.join("|")),
    };
    format!("^{}(\\.|$)", regex_escape_prefix(prefix) + &alternation)
}

fn regex_escape_prefix(prefix: &str) -> String {
    if prefix.is_empty() {
        String::new()
    } else {
        format!("{}\\.", regex_escape(prefix))
    }
}

/// One rule per layer but the outermost: it never depends on the layers outside it.
fn layer_rules(layerings: &BTreeMap<String, Vec<&'static str>>) -> Vec<Proposed> {
    let mut out = Vec::new();
    for (prefix, layers) in layerings {
        let suffix = if layerings.len() > 1 && !prefix.is_empty() {
            format!("-in-{}", slug(prefix))
        } else {
            String::new()
        };
        for (at, layer) in layers.iter().enumerate() {
            let outer = &layers[at + 1..];
            if outer.is_empty() {
                continue;
            }
            let name = format!("{layer}-not-to-outer-layers{suffix}");
            let listed = outer.join(", ");
            let mut yaml = String::new();
            let _ = writeln!(yaml, "      - name: {name}");
            let _ = writeln!(
                yaml,
                "        comment: {}",
                quoted(&format!(
                    "The {layer} package is an inner layer: {listed} may depend on it, never the other way round."
                ))
            );
            let _ = writeln!(
                yaml,
                "        fix: {}",
                quoted(&format!(
                    "Declare what {layer} needs as an interface in {layer} and implement it in the outer layer."
                ))
            );
            let _ = writeln!(yaml, "        severity: error");
            let _ = writeln!(
                yaml,
                "        from: {{ language: java, namespace: {}, pathNot: {} }}",
                quoted(&layer_pattern(prefix, &[layer])),
                quoted(TEST_SOURCES)
            );
            let _ = writeln!(
                yaml,
                "        to: {{ namespace: {} }}",
                quoted(&layer_pattern(prefix, outer))
            );
            out.push(Proposed::forbidden(name, yaml));
        }
    }
    out
}

/// The rules the Java packages call for: the onion when they have the shape of one, and layer
/// rules for the applications outside it.
pub fn package_rules(modules: &[Module]) -> Vec<Proposed> {
    let packages = packages(modules);
    let onion = onion(&packages);
    let mut layerings = layerings(&packages);
    if let Some(onion) = &onion {
        layerings.retain(|prefix, _| !onion.covers(prefix));
    }
    let mut out = layer_rules(&layerings);
    out.extend(onion.as_ref().map(onion_rule));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn java(source: &str, package: &str) -> Module {
        Module {
            language: Some(Language::Java),
            namespaces: Some(vec![package.to_owned()]),
            ..Module::new(source.to_owned())
        }
    }

    fn names(rules: &[Proposed]) -> Vec<&str> {
        rules.iter().map(|r| r.name.as_str()).collect()
    }

    fn main_modules(packages: &[&str]) -> Vec<Module> {
        packages
            .iter()
            .map(|p| java(&format!("src/main/java/{}/A.java", p.replace('.', "/")), p))
            .collect()
    }

    #[test]
    fn a_test_source_folder_is_what_the_pattern_matches() -> Result<(), regex::Error> {
        let pattern = regex::Regex::new(TEST_SOURCES)?;
        for (source, test) in [
            ("src/test/java/a/A.java", true),
            ("core/src/integrationTest/java/a/A.java", true),
            ("src/testFixtures/java/a/A.java", true),
            ("src/main/java/a/test/A.java", false),
            ("src/main/java/test/A.java", false),
            ("test/a/A.java", false),
            ("src/test", false),
        ] {
            assert_eq!(is_test_source(source), test, "{source}");
            assert_eq!(pattern.is_match(source), test, "{source}");
        }
        let types = regex::Regex::new(TEST_TYPES)?;
        for (name, test) in [
            ("a.OrderTest", true),
            ("a.OrderTests$Nested$1", true),
            ("a.OrderIT", true),
            ("a.OrderTestCase", true),
            ("a.Contest", false),
            ("a.TestOrders", false),
            ("a.GIT", false),
        ] {
            assert_eq!(types.is_match(name), test, "{name}");
        }
        Ok(())
    }

    #[test]
    fn package_segments_name_the_layers() {
        let mut modules = main_modules(&[
            "com.shop.domain.model",
            "com.shop.infrastructure",
            "com.shop.web",
            "com.shop.web.domain",
            "com.shop",
            "com.shop.webhooks",
        ]);
        modules.push(java(
            "src/test/java/com/shop/application/ATest.java",
            "com.shop.application",
        ));
        let rules = package_rules(&modules);
        assert_eq!(
            names(&rules),
            [
                "domain-not-to-outer-layers",
                "infrastructure-not-to-outer-layers"
            ],
            "a test names no layer"
        );
        assert_eq!(
            rules[0].yaml,
            concat!(
                "      - name: domain-not-to-outer-layers\n",
                "        comment: \"The domain package is an inner layer: infrastructure, web may depend on it, never the other way round.\"\n",
                "        fix: \"Declare what domain needs as an interface in domain and implement it in the outer layer.\"\n",
                "        severity: error\n",
                "        from: { language: java, namespace: \"^com\\\\.shop\\\\.domain(\\\\.|$)\", pathNot: \"(^|/)src/[^/]*[tT]est[^/]*/\" }\n",
                "        to: { namespace: \"^com\\\\.shop\\\\.(infrastructure|web)(\\\\.|$)\" }\n",
            )
        );
        // Two applications are told apart; one layer alone is no layering.
        let two = main_modules(&["a.domain", "a.web", "b.c.domain", "b.c.web", "d.web"]);
        assert_eq!(
            names(&package_rules(&two)),
            [
                "domain-not-to-outer-layers-in-a",
                "domain-not-to-outer-layers-in-b-c"
            ]
        );
        assert!(package_rules(&main_modules(&["d.web"])).is_empty());
        assert!(layer_pattern("", &["web"]).starts_with("^web("));
    }

    #[test]
    fn the_jhipster_shape_is_one_onion_over_its_contexts() {
        let modules = main_modules(&[
            "tech.app.orders.domain",
            "tech.app.orders.application",
            "tech.app.orders.infrastructure.primary",
            "tech.app.stock.domain",
            "tech.app.stock.infrastructure.secondary.jpa",
            "tech.app.plain.domain",
            "tech.app.plain.application",
            "other.domain",
            "other.web",
        ]);
        let rules = package_rules(&modules);
        assert_eq!(names(&rules), ["domain-not-to-outer-layers", "onion"]);
        assert!(
            rules[1].yaml.ends_with(concat!(
                "      language: java\n",
                "      considering: layers\n",
                "      ignoreDependency: [{ from: \"(Tests?|TestCase|[a-z0-9]IT)(\\\\$.*)?$\", to: \".\" }]\n",
                "      domainModels: { package: \"tech.app..domain..\" }\n",
                "      applicationServices: { package: \"tech.app..application..\" }\n",
                "      adapters:\n",
                "        primary: { package: \"tech.app..infrastructure.primary..\" }\n",
                "        secondary: { package: \"tech.app..infrastructure.secondary..\" }\n",
            )),
            "{}",
            rules[1].yaml
        );
        // Contexts with nothing in common are still one onion.
        let apart = main_modules(&[
            "a.domain",
            "a.infrastructure.primary",
            "b.domain",
            "b.infrastructure.primary",
        ]);
        let rules = package_rules(&apart);
        assert_eq!(names(&rules), ["onion"]);
        assert!(
            rules[0]
                .yaml
                .contains("domainModels: { package: \"..domain..\" }")
        );
        // Infrastructure without a domain is no onion.
        assert!(package_rules(&main_modules(&["a.infrastructure.primary"])).is_empty());
    }

    #[test]
    fn the_buckpal_shape_puts_the_services_with_the_ports() {
        let modules = main_modules(&[
            "io.buckpal",
            "io.buckpal.adapter.in.web",
            "io.buckpal.adapter.out.persistence",
            "io.buckpal.application.domain.model",
            "io.buckpal.application.domain.service",
            "io.buckpal.application.port.in",
        ]);
        let rules = package_rules(&modules);
        assert_eq!(names(&rules), ["onion"]);
        assert!(
            rules[0].yaml.ends_with(concat!(
                "      domainModels: { package: \"io.buckpal.application.domain.model..\" }\n",
                "      applicationServices: { package: [\"io.buckpal.application.port..\", \"io.buckpal.application.domain.service..\"] }\n",
                "      adapters:\n",
                "        in: { package: \"io.buckpal.adapter.in..\" }\n",
                "        out: { package: \"io.buckpal.adapter.out..\" }\n",
            )),
            "{}",
            rules[0].yaml
        );
        // Adapters without ports are layers.
        assert_eq!(
            names(&package_rules(&main_modules(&["a.adapter.in", "a.domain"]))),
            ["domain-not-to-outer-layers"]
        );
    }

    #[test]
    fn a_build_below_the_root_counts_alone_or_compiled() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("rb-init-java-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("android"))?;
        let folders = ["android".to_owned()];
        assert_eq!(find(&dir, &folders, true), None);
        std::fs::write(dir.join("android/build.gradle"), "")?;
        assert_eq!(find(&dir, &folders, true), Some(JavaSource::Below));
        assert_eq!(find(&dir, &folders, false), None);
        std::fs::create_dir_all(dir.join("android/build/classes/java/main"))?;
        assert_eq!(
            find(&dir, &folders, false),
            cfg!(feature = "extract-java").then_some(JavaSource::Below)
        );
        for marker in MARKERS {
            let root = dir.join(marker.replace('.', "-"));
            std::fs::create_dir_all(&root)?;
            std::fs::write(root.join(marker), "")?;
            assert_eq!(find(&root, &[], false), Some(JavaSource::Root), "{marker}");
        }
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
