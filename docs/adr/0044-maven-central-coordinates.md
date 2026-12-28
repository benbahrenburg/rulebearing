# ADR-0044: the Java packages are `io.github.benbahrenburg:rulebearing*` on Maven Central

- **Status:** Accepted
- **Date:** 2026-12-28
- **Derives from:** [ADR-0010](0010-crate-layout-and-extractor-boundary.md) rule 4; [ADR-0020](0020-single-name-across-registries.md); [ADR-0041](0041-java-is-the-fourth-language.md); [ADR-0085](0085-packages-before-ci-platform-integrations.md); [plan 0006, Step 10](../plans/pending/0006-java-archunit.md)
- **Constrains:** `wrappers/maven/`, `adapters/java/`, `.github/workflows/release.yml`, [docs/release.md](../release.md)
- **Requirements:** [FR-DIST-01](../prd.md#fr-dist-01), [FR-DIST-03](../prd.md#fr-dist-03), [FR-DIST-05](../prd.md#fr-dist-05)

## Context

[ADR-0020](0020-single-name-across-registries.md) wants one name on every registry and reserved it with a 0.0.1 placeholder on each. Maven Central differs from the other registries in two ways. A name is a group id and an artifact id, and only an account that has proven it owns the group id's namespace can publish under it. And a version, once published, can never be changed or removed.

## Decision

1. **The group id is `io.github.benbahrenburg`.** Central verifies it from the GitHub account that owns this repository. The project holds no domain to verify instead.
2. **The artifact ids carry the one name.**

   | Artifact | What it is |
   | --- | --- |
   | `rulebearing` | the launcher; with a classifier (`linux-x64`, `linux-x64-musl`, `linux-arm64`, `macos-arm64`, `macos-x64`, `windows-x64`), the binary for that platform |
   | `rulebearing-maven-plugin` | the goal `rulebearing:check` |
   | `rulebearing-junit5` | one test per rule in a JUnit run |

   All have the workspace version and are published from the same tag as the other registries.
3. **There is no 0.0.1 placeholder.** The verified namespace is the reservation: nobody else can publish `io.github.benbahrenburg:rulebearing`. A placeholder would protect nothing and could never be deleted. This replaces the reservation that plan 0006, Step 10 lists.
4. **The packages are published as one deployment.** `wrappers/maven/publish.sh` signs the files that the install checks used and uploads them together, so Central has all of a version or none of it.
5. **The packages run on Java 11 and later.** JDK 21 or later builds them, because Error Prone needs it.
6. **`rulebearing-junit5` reads the `junit` report, not the JSON.** The other adapters read the JSON and rebuild the reporter's message from it. The JDK has an XML parser and no JSON parser, so reading `--output-type junit` makes the messages the reporter's own and leaves the adapter with no dependency besides the launcher. The binary's exit codes 0, 2 and 3 mean the same for both output types.

## Consequences

- The owner registers the namespace, a Central user token and a signing key before the first release that publishes ([docs/release.md](../release.md#maven-central-from-plan-0006)). Until the secrets exist, a release builds and install-checks the Java packages, warns, and does not publish them.
- If the project gets its own domain or GitHub organisation, moving the group id is a new ADR and a relocation pom, because published versions stay where they are.
- `import` statements and the plugin's coordinates carry a personal account name.

## Alternatives considered

- **A `rulebearing` GitHub organisation and `io.github.rulebearing`.** It reads better, but the organisation does not exist and the repository would have to live in it.
- **One jar with all six binaries.** Every build would download about 100 MB to use a sixth of it.
- **Resolve the binary from the GitHub release at run time.** A build behind a repository mirror could not get it, and it would skip the checksums Maven already verifies.
- **JUnit 6 as the floor.** It needs Java 17. The JUnit API the adapter uses is the same in both.
