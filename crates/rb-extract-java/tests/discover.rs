//! Discovery over small builds written to a temporary folder: every row of `ArchUnit`'s
//! `ClassFileImporter` and `ImportOption` that says what is read.
//!
//! - Plan: [0006, Step 1](../../../docs/plans/pending/0006-java-archunit.md#step-1-java-discovery-and-the-loader-options-6b)
//! - Requirement: [FR-EXT-JV-01](../../../docs/prd.md#fr-ext-jv-01)

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use rb_extract_java::discover::{Build, BuildModule, Discovery, discover, display};
use rb_model::{ExtractError, JavaOptions};

type Test = Result<(), Box<dyn std::error::Error>>;

/// A folder removed when the test ends.
struct Folder(PathBuf);

impl Folder {
    /// Writes each file; a path ending in `/` is a folder.
    fn new(files: &[(&str, &str)]) -> std::io::Result<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let root = std::env::temp_dir().join(format!(
            "rb-java-discover-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let folder = Self(root);
        for (path, content) in files {
            let path = folder.0.join(path);
            if path.to_string_lossy().ends_with('/') {
                std::fs::create_dir_all(&path)?;
                continue;
            }
            std::fs::create_dir_all(path.parent().unwrap_or(&folder.0))?;
            std::fs::write(path, content)?;
        }
        Ok(folder)
    }

    fn read(&self, options: &str) -> Result<Build, Box<dyn std::error::Error>> {
        // Never the machine's own repositories.
        let mut options: JavaOptions = serde_json::from_str(options)?;
        options.maven_repository.get_or_insert("m2".to_owned());
        options.gradle_cache.get_or_insert("cache".to_owned());
        Ok(discover(&self.0, &options)?)
    }

    fn error(&self, options: &str) -> Result<ExtractError, Box<dyn std::error::Error>> {
        match discover(&self.0, &serde_json::from_str(options)?) {
            Ok(build) => Err(format!("found {build:?}").into()),
            Err(error) => Ok(error),
        }
    }

    fn show(&self, path: &Path) -> String {
        display(path, &self.0)
    }

    /// `dir: class directories | source roots`, a `*` after what is for tests.
    fn summary(&self, build: &Build) -> Vec<String> {
        let mark =
            |path: &Path, test: bool| format!("{}{}", self.show(path), if test { "*" } else { "" });
        let line = |m: &BuildModule| {
            let classes: Vec<String> = m.class_dirs.iter().map(|c| mark(&c.path, c.test)).collect();
            let roots: Vec<String> = m
                .source_roots
                .iter()
                .filter(|r| r.path.is_dir())
                .map(|r| mark(&r.path, r.test))
                .collect();
            format!(
                "{}: {} | {}",
                self.show(&m.dir),
                classes.join(" "),
                roots.join(" ")
            )
        };
        build.modules.iter().map(line).collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn jars(module: &BuildModule) -> Vec<String> {
    module
        .jars
        .iter()
        .map(|j| {
            format!(
                "{}:{}{}",
                j.name(),
                j.version,
                if j.test { "*" } else { "" }
            )
        })
        .collect()
}

fn pom(id: &str, rest: &str) -> String {
    format!(
        "<project><groupId>com.shop</groupId><artifactId>{id}</artifactId><version>1</version>{rest}</project>"
    )
}

fn child(id: &str, rest: &str) -> String {
    format!(
        "<project><parent><groupId>com.shop</groupId><artifactId>shop</artifactId><version>1</version></parent><artifactId>{id}</artifactId>{rest}</project>"
    )
}

fn needs(coordinates: &str, rest: &str) -> String {
    let mut parts = coordinates.split(':');
    let mut next = || parts.next().unwrap_or_default();
    let (group, artifact, version) = (next(), next(), next());
    let version = if version.is_empty() {
        String::new()
    } else {
        format!("<version>{version}</version>")
    };
    format!(
        "<dependency><groupId>{group}</groupId><artifactId>{artifact}</artifactId>{version}{rest}</dependency>"
    )
}

#[test]
fn a_single_maven_module() -> Test {
    let pom = pom(
        "one",
        "<properties><maven.compiler.release>17</maven.compiler.release></properties>",
    );
    let folder = Folder::new(&[
        ("pom.xml", &pom),
        ("src/main/java/", ""),
        ("src/test/java/", ""),
        ("target/classes/", ""),
        ("target/test-classes/", ""),
        ("target/generated-sources/annotations/", ""),
    ])?;
    let build = folder.read("{}")?;
    assert_eq!(build.discovery, Discovery::Maven);
    assert_eq!(
        folder.summary(&build),
        [".: target/classes target/test-classes* | src/main/java src/test/java*"]
    );
    let module = &build.modules[0];
    assert_eq!(module.release.as_deref(), Some("17"));
    assert_eq!(
        module.generated,
        [folder.0.join("target/generated-sources")]
    );
    assert_eq!(build.files, [folder.0.join("pom.xml")]);
    assert!(build.warnings.is_empty(), "{:?}", build.warnings);
    for (options, classes) in [
        (r#"{"includeTests": false}"#, "target/classes"),
        (r#"{"includeTests": "only"}"#, "target/test-classes*"),
    ] {
        let build = folder.read(options)?;
        assert_eq!(
            folder.summary(&build),
            [format!(".: {classes} | src/main/java src/test/java*")]
        );
    }
    Ok(())
}

/// A reactor with a parent's properties and folders, a module in a profile, one in a renamed
/// folder, one that is not compiled and one that is not there.
fn reactor() -> std::io::Result<Folder> {
    let parent = pom(
        "shop",
        "<modules><module>core</module><module>apps/web</module><module>gone</module><module>docs</module></modules>
         <properties><java.version>21</java.version><guava>33</guava><src>java</src></properties>
         <build><sourceDirectory>src/${src}</sourceDirectory><directory>out</directory></build>
         <dependencyManagement><dependencies>
           <dependency><groupId>com.google.guava</groupId><artifactId>guava</artifactId><version>${guava}</version></dependency>
           <dependency><groupId>org.bom</groupId><artifactId>bom</artifactId><version>1</version><type>pom</type><scope>import</scope></dependency>
         </dependencies></dependencyManagement>
         <profiles>
           <profile><id>it</id><modules><module>it</module></modules></profile>
           <profile><activation><activeByDefault>true</activeByDefault></activation><properties><guava>34</guava></properties></profile>
         </profiles>",
    );
    let core = child(
        "core",
        &format!(
            "<dependencies>{}{}{}</dependencies>",
            needs("com.google.guava:guava", ""),
            needs("org.junit:junit:5", "<scope>test</scope>"),
            needs("org.absent:absent:1", ""),
        ),
    );
    let web = child(
        "web",
        &format!(
            "<dependencies>{}{}</dependencies>
             <build><plugins><plugin><artifactId>build-helper-maven-plugin</artifactId><executions><execution>
               <goals><goal>add-source</goal></goals><configuration><sources><source>${{basedir}}/extra</source></sources></configuration>
             </execution></executions></plugin></plugins></build>",
            needs("com.shop:core:1", ""),
            needs(
                "org.managed:lib",
                "<exclusions><exclusion><groupId>org.deep</groupId><artifactId>*</artifactId></exclusion></exclusions>"
            ),
        ),
    )
    .replace("<parent>", "<parent><relativePath>../../pom.xml</relativePath>");
    let it = child("it", "");
    let docs = child("docs", "");
    let guava = pom(
        "guava",
        &format!(
            "<dependencies>{}{}{}</dependencies>",
            needs("com.google.guava:failureaccess:1", ""),
            needs("org.x:optional:1", "<optional>true</optional>"),
            needs("org.x:tested:1", "<scope>test</scope>"),
        ),
    );
    let bom = pom(
        "bom",
        &format!(
            "<dependencyManagement><dependencies>{}</dependencies></dependencyManagement>",
            needs("org.managed:lib:7", "")
        ),
    );
    let lib = pom(
        "lib",
        &format!(
            "<dependencies>{}</dependencies>",
            needs("org.deep:deep:1", "")
        ),
    );
    Folder::new(&[
        ("pom.xml", &parent),
        ("core/pom.xml", &core),
        ("core/src/java/", ""),
        ("core/out/classes/", ""),
        ("apps/web/pom.xml", &web),
        ("apps/web/out/classes/", ""),
        ("apps/web/extra/", ""),
        ("it/pom.xml", &it),
        ("it/out/test-classes/", ""),
        ("docs/pom.xml", &docs),
        ("docs/src/java/", ""),
        ("m2/com/google/guava/guava/34/guava-34.jar", ""),
        ("m2/com/google/guava/guava/34/guava-34.pom", &guava),
        (
            "m2/com/google/guava/failureaccess/1/failureaccess-1.jar",
            "",
        ),
        ("m2/org/x/optional/1/optional-1.jar", ""),
        ("m2/org/x/tested/1/tested-1.jar", ""),
        ("m2/org/junit/junit/5/junit-5.jar", ""),
        ("m2/org/bom/bom/1/bom-1.pom", &bom),
        ("m2/org/managed/lib/7/lib-7.jar", ""),
        ("m2/org/managed/lib/7/lib-7.pom", &lib),
        ("m2/org/deep/deep/1/deep-1.jar", ""),
    ])
}

#[test]
fn a_reactor_with_a_parent_properties_and_a_profile() -> Test {
    let folder = reactor()?;
    let build = folder.read("{}")?;
    assert_eq!(
        folder.summary(&build),
        [
            "apps/web: apps/web/out/classes | apps/web/extra",
            "core: core/out/classes | core/src/java",
            "it: it/out/test-classes* | ",
        ]
    );
    let [web, core, it] = &build.modules[..] else {
        return Err("three modules".into());
    };
    assert_eq!(
        jars(core),
        [
            "com.google.guava:guava:34",
            "org.junit:junit:5*",
            "com.google.guava:failureaccess:1"
        ]
    );
    // Core's compile dependencies are on web's class path; its test ones are not.
    assert_eq!(
        jars(web),
        [
            "org.managed:lib:7",
            "com.google.guava:guava:34",
            "com.google.guava:failureaccess:1"
        ]
    );
    assert_eq!(web.module_refs, [folder.0.join("core")]);
    assert!(jars(it).is_empty() && it.module_refs.is_empty());
    assert_eq!(core.release.as_deref(), Some("21"));
    let warnings: Vec<&str> = build.warnings.iter().map(|w| w.message.as_str()).collect();
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert_eq!(warnings[0], "module `gone` has no pom.xml");
    assert!(warnings[1].starts_with("no compiled classes"));
    // Repository POMs are not the build's own files.
    assert_eq!(
        build
            .files
            .iter()
            .filter(|f| !f.starts_with(folder.0.join("m2")))
            .count(),
        5
    );
    Ok(())
}

#[test]
fn what_a_module_manages_is_settled_for_its_dependencies_too() -> Test {
    // Maven fetched `api:2`, because the module's own management names it; `starter` was built
    // with `api:1`, which is not in the repository.
    let root = pom(
        "app",
        &format!(
            "<dependencyManagement><dependencies>{}{}{}</dependencies></dependencyManagement><dependencies>{}</dependencies>",
            needs("org.x:api:2", ""),
            needs("org.x:only-tests:1", "<scope>test</scope>"),
            needs(
                "org.x:plain:1",
                "<exclusions><exclusion><groupId>org.x</groupId><artifactId>dropped</artifactId></exclusion></exclusions>"
            ),
            needs("org.x:starter:1", ""),
        ),
    );
    let starter = pom(
        "starter",
        &format!(
            "<dependencies>{}{}{}</dependencies>",
            needs("org.x:api:1", ""),
            needs("org.x:only-tests:1", ""),
            needs("org.x:plain:1", ""),
        ),
    );
    let plain = pom(
        "plain",
        &format!(
            "<dependencies>{}</dependencies>",
            needs("org.x:dropped:1", "")
        ),
    );
    let folder = Folder::new(&[
        ("pom.xml", &root),
        ("target/classes/", ""),
        ("m2/org/x/starter/1/starter-1.jar", ""),
        ("m2/org/x/starter/1/starter-1.pom", &starter),
        ("m2/org/x/api/2/api-2.jar", ""),
        ("m2/org/x/only-tests/1/only-tests-1.jar", ""),
        ("m2/org/x/plain/1/plain-1.jar", ""),
        ("m2/org/x/plain/1/plain-1.pom", &plain),
        ("m2/org/x/dropped/1/dropped-1.jar", ""),
    ])?;
    let build = folder.read("{}")?;
    assert_eq!(
        jars(&build.modules[0]),
        ["org.x:starter:1", "org.x:api:2", "org.x:plain:1"]
    );
    Ok(())
}

#[test]
fn builds_below_the_root_are_read_as_builds() -> Test {
    let backend = pom(
        "backend",
        &format!(
            "<build><directory>out</directory></build><dependencies>{}</dependencies>",
            needs("org.x:api:2", "")
        ),
    );
    let folder = Folder::new(&[
        ("backend/pom.xml", &backend),
        ("backend/out/classes/", ""),
        ("web/package.json", "{}"),
        ("m2/org/x/api/2/api-2.jar", ""),
    ])?;
    let build = folder.read("{}")?;
    assert_eq!(build.discovery, Discovery::Maven);
    assert_eq!(folder.summary(&build), ["backend: backend/out/classes | "]);
    assert_eq!(jars(&build.modules[0]), ["org.x:api:2"]);
    let files: Vec<String> = build.files.iter().map(|f| folder.show(f)).collect();
    assert_eq!(files, ["backend/pom.xml"]);
    // Builds of two kinds, and compiled output no build file is beside.
    let folder = Folder::new(&[
        ("backend/pom.xml", &backend),
        ("backend/out/classes/", ""),
        ("jobs/build.gradle", ""),
        ("jobs/build/classes/java/main/", ""),
        ("tools/deep/target/classes/", ""),
    ])?;
    let build = folder.read("{}")?;
    assert_eq!(build.discovery, Discovery::Layout);
    assert_eq!(
        folder.summary(&build),
        [
            "backend: backend/out/classes | ",
            "jobs: jobs/build/classes/java/main | ",
            "tools/deep: tools/deep/target/classes | "
        ]
    );
    // One that is not compiled says how to compile it.
    let folder = Folder::new(&[("backend/pom.xml", &backend)])?;
    assert!(matches!(
        folder.error("{}")?,
        ExtractError::NoClassOutput { .. }
    ));
    Ok(())
}

#[test]
fn modules_are_left_out_by_their_folder() -> Test {
    let folder = reactor()?;
    let build = folder.read(r#"{"excludeModules": ["^apps/", "^it$"]}"#)?;
    assert_eq!(
        folder.summary(&build),
        ["core: core/out/classes | core/src/java"]
    );
    let error = folder.error(r#"{"excludeModules": "("}"#)?.to_string();
    assert!(error.contains("languages.java.excludeModules"), "{error}");
    Ok(())
}

#[test]
fn the_jars_of_a_build_are_analysed_when_asked() -> Test {
    let folder = reactor()?;
    let names = |build: &Build| -> Vec<String> {
        build
            .jars
            .iter()
            .map(rb_extract_java::discover::JarRef::name)
            .collect()
    };
    assert!(names(&folder.read("{}")?).is_empty());
    assert_eq!(
        names(&folder.read(r#"{"includeJars": true}"#)?),
        [
            "com.google.guava:failureaccess",
            "com.google.guava:guava",
            "org.junit:junit",
            "org.managed:lib"
        ]
    );
    assert_eq!(
        names(&folder.read(r#"{"includeJars": true, "includeTests": false}"#)?).len(),
        3
    );
    Ok(())
}

#[test]
fn a_gradle_build_with_kotlin_scripts() -> Test {
    let folder = Folder::new(&[
        (
            "settings.gradle.kts",
            "rootProject.name = \"shop\"\ninclude(\"core\", \"web\")\nlistOf(\"extra\").forEach { include(it) }\n",
        ),
        (
            "build.gradle.kts",
            "subprojects { java { toolchain { languageVersion = JavaLanguageVersion.of(21) } } }",
        ),
        (
            "gradle/libs.versions.toml",
            "[libraries]\nguava = \"com.google.guava:guava:33\"\n",
        ),
        (
            "core/build.gradle.kts",
            "dependencies {\n  api(libs.guava)\n}\n",
        ),
        (
            "web/web.gradle.kts",
            "dependencies {\n  implementation(project(\":core\"))\n  testImplementation(\"org.junit:junit:5\")\n}\n",
        ),
        ("core/build/classes/java/main/", ""),
        ("core/src/main/java/", ""),
        ("web/build/classes/java/main/", ""),
        ("web/build/classes/kotlin/main/", ""),
        ("web/build/classes/java/integrationTest/", ""),
        ("web/build/classes/other/main/", ""),
        ("web/src/main/java/", ""),
        ("web/src/main/kotlin/", ""),
        ("web/src/integrationTest/java/", ""),
        ("web/build/generated/", ""),
        ("extra/build/classes/java/main/", ""),
        // The build asks for 33 and another dependency raised it.
        ("cache/com.google.guava/guava/34/ab12/guava-34.jar", ""),
        ("cache/com.google.guava/guava/9/ab12/guava-9.jar", ""),
        ("cache/org.junit/junit/5/cd34/junit-5.jar", ""),
    ])?;
    let build = folder.read("{}")?;
    assert_eq!(build.discovery, Discovery::Gradle);
    assert_eq!(
        folder.summary(&build),
        [
            "core: core/build/classes/java/main | core/src/main/java",
            "extra: extra/build/classes/java/main | ",
            "web: web/build/classes/java/integrationTest* web/build/classes/java/main web/build/classes/kotlin/main | web/src/integrationTest/java* web/src/main/java web/src/main/kotlin",
        ]
    );
    let web = &build.modules[2];
    assert_eq!(
        jars(web),
        ["org.junit:junit:5*", "com.google.guava:guava:34"]
    );
    assert_eq!(web.module_refs, [folder.0.join("core")]);
    assert_eq!(web.release.as_deref(), Some("21"));
    assert_eq!(web.generated.len(), 1);
    let files: Vec<String> = build.files.iter().map(|f| folder.show(f)).collect();
    assert_eq!(
        files,
        [
            "build.gradle.kts",
            "core/build.gradle.kts",
            "gradle/libs.versions.toml",
            "settings.gradle.kts",
            "web/web.gradle.kts"
        ]
    );
    Ok(())
}

#[test]
fn compiled_output_alone_is_found_by_its_place() -> Test {
    let folder = Folder::new(&[
        ("services/a/target/classes/", ""),
        ("services/a/src/main/java/", ""),
        ("services/b/build/classes/java/main/", ""),
        ("node_modules/x/target/classes/", ""),
        (".hidden/target/classes/", ""),
    ])?;
    let build = folder.read("{}")?;
    assert_eq!(build.discovery, Discovery::Layout);
    assert_eq!(
        folder.summary(&build),
        [
            "services/a: services/a/target/classes | services/a/src/main/java",
            "services/b: services/b/build/classes/java/main | ",
        ]
    );
    Ok(())
}

#[test]
fn classes_jars_and_source_roots_given_in_the_configuration() -> Test {
    let folder = Folder::new(&[
        ("pom.xml", "<project/>"),
        ("bin/", ""),
        ("a/target/classes/", ""),
        ("b/target/test-classes/", ""),
        ("java/", ""),
        ("a/code/", ""),
        ("lib/one.jar", ""),
        ("lib/two.jar", ""),
        ("lib/readme.txt", ""),
    ])?;
    let build = folder.read(
        r#"{"classes": ["bin", "*/target/*classes"], "sourceRoots": ["java", "a/code"], "jars": ["lib/*.jar"]}"#,
    )?;
    assert_eq!(build.discovery, Discovery::Explicit);
    assert_eq!(
        folder.summary(&build),
        [
            "a: a/target/classes | java a/code",
            "b: b/target/test-classes* | java",
            "bin: bin | java",
        ]
    );
    let jars: Vec<String> = build
        .jars
        .iter()
        .map(rb_extract_java::discover::JarRef::name)
        .collect();
    assert_eq!(jars, ["one", "two"]);
    for (options, reason) in [
        (r#"{"classes": ["nowhere/**"]}"#, "languages.java.classes"),
        (r#"{"jars": ["lib/*.zip"]}"#, "languages.java.jars"),
        (
            r#"{"classes": ["bin"], "sourceRoots": ["gone"]}"#,
            "languages.java.sourceRoots",
        ),
        (r#"{"classes": ["a["]}"#, "languages.java.classes"),
    ] {
        let error = folder.error(options)?.to_string();
        assert!(error.contains(reason), "{error}");
    }
    Ok(())
}

#[test]
fn nothing_java_and_nothing_compiled_are_told_apart() -> Test {
    let nothing = Folder::new(&[("readme.md", "")])?;
    assert!(matches!(nothing.error("{}")?, ExtractError::NoModulesFound));
    for files in [
        vec![("pom.xml", "<project><artifactId>a</artifactId></project>")],
        vec![("build.gradle", "")],
        // Only main classes, and only tests asked for.
        vec![("pom.xml", "<project/>"), ("target/classes/", "")],
    ] {
        let folder = Folder::new(&files)?;
        let error = folder.error(r#"{"includeTests": "only"}"#)?;
        assert!(
            matches!(error, ExtractError::NoClassOutput { .. }),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn of_two_builds_at_the_root_the_compiled_one_is_read() -> Test {
    let pom = pom("both", "");
    let found = |classes: &[&str]| -> Result<Discovery, Box<dyn std::error::Error>> {
        let mut files = vec![
            ("pom.xml", pom.as_str()),
            ("settings.gradle", ""),
            ("build.gradle", ""),
            ("src/main/java/", ""),
        ];
        files.extend(classes.iter().map(|c| (*c, "")));
        Ok(Folder::new(&files)?.read("{}")?.discovery)
    };
    assert_eq!(found(&["target/classes/"])?, Discovery::Maven);
    assert_eq!(found(&["build/classes/java/main/"])?, Discovery::Gradle);
    assert_eq!(
        found(&["target/classes/", "build/classes/java/main/"])?,
        Discovery::Maven
    );
    assert!(
        found(&[]).is_err_and(|e| e.to_string().contains("no compiled classes")),
        "an unbuilt repository is still an error"
    );
    Ok(())
}
