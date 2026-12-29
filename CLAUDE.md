# CLAUDE.md

Working agreement for anyone, human or agent, changing this repository. Read this first, then the document the task points at. Nothing here restates what the code or the docs already say; it says where to look and what the bar is.

## What this project is

Rulebearing is one static binary and one rule language that does what dependency-cruiser does for TypeScript and JavaScript, what ArchUnitNET does for .NET, and what import-linter does for Python, over a single graph. The objective, the promise ("superset, precisely; nothing is dropped") and the reasoning are in the source design at [docs/artifacts/design.md](docs/artifacts/design.md). The requirements are in [docs/prd.md](docs/prd.md), the target architecture in [docs/architecture.md](docs/architecture.md), every decision in [docs/adr/](docs/adr/README.md), and the delivery plans in [docs/plans/](docs/plans/README.md).

The primary language is Rust (a Cargo workspace under `crates/`). TypeScript, C# and Python appear in the wrappers, adapters and front-ends under `wrappers/`, `adapters/` and `frontends/`, and as the languages the tool analyses.

## Where things are

| Path | Purpose | Governing document |
| --- | --- | --- |
| `crates/rb-model` | The graph document. Depends on nothing. | [ADR-0004](docs/adr/0004-graph-document-is-cruise-result-superset.md), [ADR-0010](docs/adr/0010-crate-layout-and-extractor-boundary.md) |
| `crates/rb-config`, `rb-rules`, `rb-report`, `rb-ingest`, `rb-cli`, `rb-node` | Config, engine, reporters, ingest, CLI, Node binding | [architecture § Crate layout](docs/architecture.md#crate-layout) |
| `crates/rb-extract-ts`, `rb-extract-dotnet`, `rb-extract-python`, `rb-extract-java` | The only crates that read files other than the config | [ADR-0010](docs/adr/0010-crate-layout-and-extractor-boundary.md), [ADR-0011](docs/adr/0011-read-dotnet-assemblies-not-source.md), [ADR-0012](docs/adr/0012-oxc-for-typescript.md), [ADR-0013](docs/adr/0013-ruff-parser-for-python.md) |
| `conformance/` | The three conformance gates; the upstream test suites are the specification. Gate 2 has an ArchUnitNET half (`archunitnet/`) and a NetArchTest half (`netarchtest/`), and gate 3 is ArchUnit's (`archunit/`), each with fixtures, committed graphs, `ported/` cases and `unported.json` | [ADR-0009](docs/adr/0009-conformance-suites-as-specification.md), [conformance/README.md](conformance/README.md) |
| `cookbook/` | The guard catalogue: one fixture per recipe under `guards/<slug>/`, run by `cookbook/guards/run.sh` in the `guards` job with the public commands only; and the docs site's question pages under `questions/<slug>/`, each a small repository the page's playground loads, held to the binary by `cookbook/questions/run.sh` in the same job and in `site/build.sh` | [plan 0005](docs/plans/implemented/0005-guard-catalogue.md), [ADR-0074](docs/adr/0074-the-cookbook-question-pages-are-fixtures-beside-the-guard-catalogue.md), [cookbook/README.md](cookbook/README.md) |
| `testbeds/` | Pinned open-source repositories for the nightly proof; `oracles/` compares each .NET and Python oracle's own tests with the imported rules, `results/` holds the agreement tables | [design § Test beds](docs/artifacts/design.md#test-beds-open-source-repositories-to-validate-against) |
| `docs/adr/` | Decisions, numbered. Rules cite them as `adr:NNNN`. | [ADR-0001](docs/adr/0001-record-architecture-decisions.md) |
| `docs/plans/pending/` and `implemented/` | One plan per wave; moved when its exit criteria are met | [docs/plans/README.md](docs/plans/README.md) |
| `docs/artifacts/` | The exported design and coverage tabs. Read-only. | [docs/artifacts/README.md](docs/artifacts/README.md) |
| `rulebearing.yaml` | This repository's own rules, enforced from wave 1 | [ADR-0010](docs/adr/0010-crate-layout-and-extractor-boundary.md) |
| `xtask/` | The documentation link check and the one lint entry point for every language | [ADR-0023](docs/adr/0023-documentation-link-and-lint-gates.md) |
| `.githooks/`, `.cargo/` | Opt-in git hooks; the cargo aliases and the mutation-testing scope | [ADR-0025](docs/adr/0025-ci-and-supply-chain-hardening.md), [ADR-0024](docs/adr/0024-test-quality-gates.md) |
| `fuzz/` | cargo-fuzz targets, a workspace of its own; run nightly | [fuzz/README.md](fuzz/README.md) |
| `wrappers/` | The npm, PyPI, NuGet and Maven wrappers (the binary for each platform, never a re-implemented subcommand), `rulebearing-wasm`, the npm package around `crates/rb-wasm` (`wasm/`, [ADR-0089](docs/adr/0089-the-wasm-module-is-published-as-rulebearing-wasm.md)), the rule library's three packages packed from `presets/` (`rules/`, [ADR-0071](docs/adr/0071-the-rule-library-ships-from-this-repository.md)), and the crates.io reservation | [docs/release.md](docs/release.md), [ADR-0020](docs/adr/0020-single-name-across-registries.md) |
| `adapters/` | Test adapters: `Rulebearing.TestAdapter` and its six framework packages (`dotnet/`), `pytest-rulebearing` (`python/`), `rulebearing/vitest` (`vitest/`), `rulebearing-junit5` (`java/`, built by `wrappers/maven`); each yields one test per rule with the `junit` message | [Wave 2 plan, Step 14](docs/plans/implemented/0002-wave-2-dotnet-python-element-rules.md#214-step-14-test-adapters-and-wrappers-2h) |
| `frontends/` | `eslint-plugin-rulebearing` and `Rulebearing.Analyzer`, which ask the binary and must agree with the gate; `github-pr-app` and `azure-devops-extension`, which post `rulebearing pr-comment` unchanged ([ADR-0084](docs/adr/0084-the-pull-request-comment-is-rendered-by-the-binary.md); the action's `dist/` is committed, so run `npm run build` there after an edit) | [Wave 2 plan, Step 13](docs/plans/implemented/0002-wave-2-dotnet-python-element-rules.md#213-step-13-worktree-aware-cache-and-the-eslint-plugin-2g) |
| `site/` | The docs site: a TypeScript generator that renders every tracked page under `docs/` and the root guides with the link check's anchors, the playground page script that loads `rb-wasm`, and the link check over the built site; `site/build.sh` builds it into `target/site` with the released schemas, and `docs.yml` deploys it to GitHub Pages from `main`. Plans and the exported design are never published | [ADR-0072](docs/adr/0072-the-docs-site-builds-from-docs-and-serves-the-released-schemas.md), [docs/release.md](docs/release.md#the-docs-site-and-the-schemas-on-pages-from-wave-4) |
| `eval/` | The `fix`-text eval harness: `run.py` gives an agent one finding from a case under `cases/` and scores whether it cleared it, `report.py` writes the table in `docs/eval.md`. A real run spends an agent budget, so it happens outside CI and only when the owner asks; CI runs its tests with test-double agents at the 70% floor | [ADR-0077](docs/adr/0077-fix-plan-candidates-are-verified-and-the-eval-harness-scores-fix-text.md), [docs/eval.md](docs/eval.md) |

## How work is organised

1. **Find the plan.** Every feature belongs to a sub-wave of one plan under `docs/plans/pending/`. Do not build something no plan names; if the design calls for it and no plan does, add it to the plan first in a separate change.
2. **Read the ADRs the plan applies.** An ADR is not edited after acceptance; a reversal is a new ADR that supersedes it. The wave 0 .NET decision ([ADR-0003](docs/adr/0003-dotnet-extractor-fallback.md)) is the model: a measured trigger, a decision rule fixed in advance, an outcome recorded as a new ADR.
3. **Link everything.** Every source file's module doc, every plan and every ADR carries links to the architecture section, the ADRs, the plan and the PRD requirement it serves. The check is not advisory: it runs inside every workspace-wide `cargo build`, `cargo test` and `cargo clippy` through `xtask/gate/build.rs`, in `cargo xtask lint`, and as its own CI job, and it verifies both the file and the `#anchor` ([ADR-0023](docs/adr/0023-documentation-link-and-lint-gates.md), [ADR-0058](docs/adr/0058-the-edit-compile-cycle-rebuilds-only-what-changed.md)). A command scoped to one package (`-p`) does not run it. A broken link fails the compile; `RB_SKIP_DOC_LINK_CHECK=1` bypasses it locally while you move a document. When you add a crate, copy the doc-comment header pattern from `crates/rb-model/src/lib.rs`.
4. **Update the ledger.** A coverage-tab row in `docs/artifacts/` is never edited. When the pinned upstream suite proves a row, the plan's status table records it with the CI run as evidence; the tab itself is regenerated from the design document, not hand-edited.
5. **Move the plan when it is done.** The checklist at the end of each plan's third section says what "done" means. The pull request that moves a plan to `implemented/` links the green checks for every exit criterion. A move is the only way a plan leaves `pending/`; nothing in either folder is ever deleted (see "Things not to do").

## Linting

One entry point runs every linter for every language, and the documentation link check runs with them: **`cargo xtask lint`** (`--fix` to apply what each linter can fix). CI runs `cargo xtask lint --strict`, where a linter that is not installed fails instead of being skipped. A language whose tree does not exist yet reports "not applicable"; the wave that lands its first file turns that into a pass ([ADR-0023](docs/adr/0023-documentation-link-and-lint-gates.md)).

| Language | Linters | Configuration |
| --- | --- | --- |
| Documentation | link and anchor check over every `.md` and every Rust doc comment; every YAML block of `docs/guards.md` is a byte copy of its fixture | `xtask/src/doclinks.rs`, `xtask/src/guards_doc.rs` |
| Rust | `rustfmt`, `clippy` (pedantic; `unwrap`, `expect`, `panic` denied), `cargo deny` | `rustfmt.toml`, `[workspace.lints]`, `deny.toml` |
| TypeScript, JavaScript | `eslint` with `typescript-eslint` strict and stylistic type-checked, `prettier` | `eslint.config.mjs`, `.prettierrc.json`, `tsconfig.base.json`, `package.json` |
| Python | `ruff check` (`select = ["ALL"]`), `ruff format`, `mypy --strict` | `pyproject.toml` |
| Java | `google-java-format` through Spotless; `javac -Xlint:all -Werror` with Error Prone | `wrappers/maven/pom.xml` |
| C# | .NET analyzers at `latest-recommended`, warnings as errors, `dotnet format` | `Directory.Build.props`, `.editorconfig` |

Do not add a per-package linter configuration that contradicts these; extend the root file instead, so one command still tells the truth about the whole repository.

## Testing and coverage

The floor is **70% line coverage per crate and per wrapper, adapter and front-end**, as a required check ([ADR-0018](docs/adr/0018-test-coverage-threshold.md)). It is a floor, not a target; the extractors and the engine sit far above it because the conformance fixtures drive them.

| Toolchain | Command | Where the threshold lives |
| --- | --- | --- |
| Rust | `cargo llvm-cov --workspace --all-features --fail-under-lines 70` then `scripts/coverage-per-crate.sh 70` | `.github/workflows/ci.yml` |
| TypeScript | `vitest run --coverage` | `vitest.config.ts` `coverage.thresholds.lines = 70` in each package |
| C# | `dotnet test /p:CollectCoverage=true /p:Threshold=70 /p:ThresholdType=line` | the test project |
| Python | `pytest --cov --cov-fail-under=70` | `pyproject.toml` |
| Java | `wrappers/maven/mvnw -f wrappers/maven/pom.xml verify` | `wrappers/maven/pom.xml` `coverage.floor = 0.70` |

Excluded from coverage by path: generated stdlib snapshots in `rb-extract-python`, the generated JDK snapshots in `rb-extract-java`, generated schema output under `schema/`, and vendored upstream fixtures under `conformance/`. Nothing else.

Coverage is a floor, not the measure of a good test. Three further gates say whether the tests assert anything ([ADR-0024](docs/adr/0024-test-quality-gates.md)):

| Gate | Command | Rule |
| --- | --- | --- |
| Mutation testing | `scripts/mutants-diff.sh <base>` for a change; `cargo mutants --package rb-model --package rb-rules --package xtask` for the whole scope | A surviving mutant fails CI. A pull request mutates the lines it changes, a push to `main` the whole scope ([ADR-0059](docs/adr/0059-gates-run-by-tier-and-mutants-by-diff.md)). It is a missing assertion, so the fix is a test, never a new exclusion. Exclusions live in `.cargo/mutants.toml` and each carries its reason |
| Property tests | `cargo test` | A pure function over an open input space (a hash, a slug, a path, a parser) carries `proptest` invariants beside its examples |
| Snapshots | `RB_UPDATE_SNAPSHOTS=1 cargo test -p rb-cli` | The command-line help is a committed snapshot, because flag parity is a promise. Regenerating one is a reviewable diff that must be explained |

Which gates run when ([ADR-0059](docs/adr/0059-gates-run-by-tier-and-mutants-by-diff.md)). CI runs every required check on every pull request regardless; the tiers say what to run locally before it gets there.

| Tier | When | Gates |
| --- | --- | --- |
| Inner loop | after each edit | `cargo check -p <crate>`, `cargo test -p <crate>`, `cargo clippy -p <crate> --all-targets -- -D warnings` |
| Step merge | once per step branch, after its review fixes, not after each finding | `cargo lint`, `cargo test --workspace --all-features`, `scripts/mutants-diff.sh <wave branch>`, gate 1 layers 1 to 4 and gate 2 when the step touches an extractor, a reporter or the engine |
| Sub-wave close | once, before the sub-wave is marked `Done` | the whole definition of done below: coverage per crate, both gates in full with the ratchets, layer 5, the oracles, the whole mutation scope, `cargo deny`, the plan's timings |

Never take a timing while a mutation run or the workspace suite is running on the same machine, and never start the two of those side by side.

What a change must ship with:

- **A unit test for every public function** and a property or table test where the input space is a vocabulary (severities, exit codes, dependency types, output types).
- **A fixture when behaviour is specified upstream.** An extractor change runs the relevant `test/extract` fixtures; a reporter change is byte-compared against `test/report`; an element predicate is proven by its ported ArchUnitNET case. The gates ratchet: `conformance/excluded.json` and the unported count may only shrink.
- **A fixed-vector test for anything that is a contract**: the violation-id hash, the exit-code table, the JSON field names. Changing one is a new ADR.
- **A sandbox-escape test** for any change to the QuickJS evaluator ([ADR-0006](docs/adr/0006-embedded-quickjs-config-evaluator.md)).
- **A timing** when a plan names a performance target; the nightly scale table is the record.
- **A determinism assertion** for anything that reaches output. Two runs on the same inputs serialise byte for byte, and a test proves it rather than assuming it.

## Rust conventions

The workspace lints in `Cargo.toml` are the rule; `cargo clippy --workspace --all-targets -- -D warnings` must be clean and `cargo fmt --all -- --check` must pass.

- **Edition 2024, `unsafe_code = "forbid"`.** No `unsafe` anywhere in the workspace; the metadata reader parses bytes with safe slicing and checked arithmetic. The one permitted exception is `rb-node`, whose napi-rs macros generate `unsafe`: that crate may lower the lint at crate level in wave 3, and only the macro-generated code may be unsafe ([Wave 3 plan](docs/plans/implemented/0003-wave-3-operations-surface-inner-loop.md)).
- **No `unwrap`, `expect` or `panic` outside tests.** Untrusted input (assemblies, PDBs, source files, configs, JSON) must produce exit 2 with a named reason, never a panic ([architecture § Security posture](docs/architecture.md#security-posture)). Library crates return `Result` with a `thiserror` enum; only `rb-cli` decides the exit code, through one function tested against the table in [ADR-0008](docs/adr/0008-exit-code-contract.md).
- **`missing_docs` is on.** Every public item has a doc comment. A crate's `lib.rs` opens with the linked header (architecture, decisions, plan, requirements, source).
- **The extractor boundary is absolute.** An extractor depends on `rb-model` only and writes graph-document types. `rb-rules` and `rb-report` contain no `match language`; they compare strings the document carries. If you need a language fact in the engine, put it in the document at extraction time ([ADR-0010](docs/adr/0010-crate-layout-and-extractor-boundary.md), [ADR-0014](docs/adr/0014-no-invented-cross-language-edges.md)).
- **Determinism.** Sort modules, dependencies and violations before output; never iterate a `HashMap` into output. Prefer `BTreeMap` where order reaches a reporter. Two runs on the same inputs serialise byte for byte.
- **Field names are a public contract.** The module layer is dependency-cruiser's `cruise-result` schema, camelCase, unchanged. Additions are additive and `skip_serializing_if` when absent. Renaming a field is a breaking change and needs an ADR ([ADR-0004](docs/adr/0004-graph-document-is-cruise-result-superset.md)).
- **Regex.** Only the `regex` crate. No `fancy-regex`. Captured groups are substituted escaped ([ADR-0016](docs/adr/0016-linear-time-regex-and-strict-compat.md)).
- **Dependencies** are declared once in `[workspace.dependencies]` and must pass `cargo deny` (MIT-compatible only; no GPL). Add a dependency in the plan that needs it, not in advance.
- **Features.** Each extractor is a feature of `rb-cli`; `cargo build -p rb-cli --no-default-features --features extract-python` must build. Do not add cross-feature `cfg` in the engine.
- **Build speed.** Dev and test builds carry line tables only; set `CARGO_PROFILE_DEV_DEBUG=full` for a build a debugger needs locals from. Set `RUSTC_WRAPPER=sccache` on your machine (not in the repository) so parallel worktrees share compiled dependencies ([ADR-0058](docs/adr/0058-the-edit-compile-cycle-rebuilds-only-what-changed.md)).
- **Performance.** Parallelise with `rayon` at the file level; never hold a whole repository's source text in memory at once; the cache is content-addressed under `.graph/`. Measure with the nightly table, not by feel.
- **Errors for agents.** Every error message names the file, the rule and the fix where one exists; `err-long`, `sarif`, `junit` and `agent` all print the rule's `fix` text.

## TypeScript conventions (wrappers, vitest reporter, ESLint plugin)

- `strict: true`, ESM, Node 22 LTS, `vitest` for tests, `eslint` with `typescript-eslint` strict-type-checked, `prettier` for formatting.
- The npm wrapper carries the platform binary and the `rb-node` addon under `optionalDependencies` and nothing else; it never re-implements a subcommand. Its main export is dependency-cruiser's programmatic API over the addon ([ADR-0062](docs/adr/0062-the-node-binding-reads-typescript-and-babel-configs-with-the-callers-packages.md)); the launcher is `rulebearing/launcher`.
- The ESLint rule `rulebearing/boundaries` asks the cached graph through `can-import` and must report the same finding the gate would, with the `fix` text as the message.
- Match dependency-cruiser's API signatures exactly where the coverage tab says Parity (`cruise()`, `format()`, the `extract*` functions): the API is typed by dependency-cruiser's own declarations, vendored in `wrappers/npm/types/dependency-cruiser/`.

## C# conventions (test adapter, Roslyn analyzer, fallback extractor if invoked)

- .NET 10 SDK, `<Nullable>enable</Nullable>`, `<TreatWarningsAsErrors>true</TreatWarningsAsErrors>`, `<EnforceCodeStyleInBuild>true</EnforceCodeStyleInBuild>`, analyzers on, `dotnet format` clean.
- xUnit for tests; coverlet for coverage with the 70% line threshold.
- `Rulebearing.TestAdapter` yields one test per rule from the JSON with the `fix` text in the failure message; it never evaluates rules itself.
- `Rulebearing.Analyzer` reports `RB0001`-style diagnostics whose message is the rule's `fix`; the analyzer reads `rulebearing.yaml` and must agree with the binary on every finding it reports.
- If the C# fallback extractor is invoked ([ADR-0003](docs/adr/0003-dotnet-extractor-fallback.md)), it uses `System.Reflection.Metadata` only and writes the graph document schema from `schema/`; it is MIT.

## Python conventions (pip wrapper, pytest plugin)

- Python 3.11 minimum, `pyproject.toml` with `hatchling`, `ruff` for lint and format (`select = ["ALL"]` with documented ignores), `mypy --strict`, `pytest` with `pytest-cov` at 70%.
- The wheel carries the platform binary and a console script; it never re-implements a subcommand.
- `pytest-rulebearing` yields one test per rule from the JSON with the `fix` text in the failure message.

## Java conventions (Maven wrapper and plugin, JUnit adapter)

- Built with JDK 21 or later, compiled for Java 11 (`maven.compiler.release`), one Maven build at `wrappers/maven/pom.xml` with the wrapper script `mvnw`. JUnit 5 for tests; JaCoCo holds each module at 70%.
- The launcher, the plugin and the adapter run the binary and never re-implement a subcommand or evaluate a rule. They have no run-time dependency besides each other.
- `rulebearing-junit5` yields one test per rule from the `junit` report ([ADR-0044](docs/adr/0044-maven-central-coordinates.md)).

## Documentation conventions

- **ADRs** use the template in [ADR-0001](docs/adr/0001-record-architecture-decisions.md): Status, Date, Derives from, Constrains, Context, Decision, Consequences, Alternatives considered. Add the row to `docs/adr/README.md`.
- **Plans** have exactly three sections in this order: architect (for the architectural review board), lead developer (step by step), wave-based delivery (each sub-wave with a status table, a t-shirt size and a level of effort). The template and the sizing scale are in [docs/plans/README.md](docs/plans/README.md).
- **Style:** plain engineering prose, no marketing, no em-dashes, tables for parallel facts, code fences for YAML, JSON, Rust and command lines, relative links everywhere. Every behavioural claim cites the design section, a coverage-tab row, or an ADR.
- **User-facing docs** are generated from the rules where the design says so (`docs --format agents-md | contributing | skill`); never hand-write a table that `rulebearing docs` can produce.

## Commands you will run

```sh
cargo lint                                              # every linter, every language, plus doc links
cargo lint-fix                                          # the same, applying what can be fixed
cargo check-links                                       # documentation links and anchors only
cargo xtask guards-doc                                  # docs/guards.md against the guard fixtures only
cargo ci                                                # lint, then the workspace test suite
cargo build --release                                   # target/release/rulebearing (checks doc links)
cargo test --workspace --all-features
cargo llvm-cov --workspace --all-features --fail-under-lines 70 && scripts/coverage-per-crate.sh 70
cargo mutants --package rb-model --package rb-rules --package xtask   # a survivor fails CI
scripts/mutants-diff.sh origin/main                     # the same, over the lines changed since the merge base
cargo deny check licenses advisories bans sources       # needs cargo-deny
typos && actionlint && git ls-files '*.sh' | xargs shellcheck --severity=style
conformance/dependency-cruiser/run.sh                   # gate 1, layers 1 to 4 (needs Node 22)
conformance/dependency-cruiser/scripts/run-layer-5.sh --all        # layer 5: zero-diff on the three oracles (clones them)
conformance/dependency-cruiser/scripts/run-layer-5.sh --mutations  # layer 5: the twelve-mutation branch
scripts/gate2-check.sh && scripts/ratchets.sh && scripts/gate2-ratchet.sh   # gate 2 fixture checks; the conformance ratchets
cargo test -p rb-rules --test gate2 --test gate2_netarchtest -- --nocapture   # gate 2: every ported ArchUnitNET and NetArchTest case
RB_UPDATE_SNAPSHOTS=1 cargo test -p rb-extract-dotnet --test gate2_graphs --test netarchtest_graphs   # regenerate the gate 2 graphs
python3 conformance/archunitnet/tools/port.py          # regenerate the ported ArchUnitNET cases and counts
scripts/gate3-check.sh && scripts/conformance-ratchet.sh 3   # gate 3 fixture checks and its ratchet
cargo test -p rb-rules --test gate3 && cargo test -p rb-cli --test gate3_examples   # gate 3: every ported ArchUnit rule, and ArchUnit's example projects
RB_UPDATE_SNAPSHOTS=1 cargo test -p rb-extract-java --test gate3_graphs   # regenerate the gate 3 graph
JAVA_HOME=<a JDK 21> conformance/archunit/scripts/port.sh   # regenerate gate 3 from ArchUnit's own tests (clones and builds ArchUnit)
cookbook/guards/run.sh --all                            # the guard catalogue: every recipe fixture, byte-compared (RB_UPDATE_SNAPSHOTS=1 rewrites)
cookbook/guards/extract.sh                              # regenerate the element, slice and diagram recipes' graphs from _dotnet-shop and _python-svc (needs the .NET SDK)
cookbook/questions/run.sh --all                         # the docs site's question pages: test, convert, cruise and import-linter import, byte-compared
testbeds/oracles/python.sh <owner/repo>                 # the Python oracle: import-linter against the imported contracts
testbeds/oracles/java.sh <owner/repo>                   # a Java oracle: its ArchUnit tests against the imported rules (needs the row's JDK)
adapters/dotnet/test.sh && wrappers/nuget/smoke.sh      # the .NET adapters at their coverage floor; the dotnet tool installs and runs
rulebearing docs --format reference --out docs/reference/element-rules.md   # the generated element-rule reference
cargo test -p rb-extract-ts --test extract_fixtures -- --nocapture   # layer 1 alone: prints passed/total/ratio
site/build.sh                                           # the docs site into target/site: rb-wasm for the playground, every tracked doc, the released schemas, the link check
(cd site && npm test)                                   # the site generator's tests at the 70% floor
npm --prefix site run test:e2e                          # the playground in headless Chromium against the built site (npx playwright install chromium-headless-shell once)
node site/dist/node/main.js serve target/site           # serve the built site at http://127.0.0.1:8080/
(cd crates/rb-node && npm test)                         # the npm API over the addon: cruise()/format() equal the CLI, the extractors under upstream's specs
crates/rb-node/coverage.sh                              # rb-node's Rust coverage, measured through those tests (scripts/coverage-per-crate.sh calls it)
adapters/java/test.sh && wrappers/maven/smoke.sh        # the Java packages at their coverage floor, then a small project that uses them (needs JDK 21 in JAVA_HOME)
conformance/archunitnet/scripts/spike-b-attribution.sh # .NET attribution over the oracles (needs the .NET SDK)
RB_JAVA_CONTAINER=1 conformance/archunit/scripts/attribution.sh   # Java attribution over the oracles, each built in a container (or with the JDK on the path)
crates/rb-extract-java/tools/build-fixtures.sh 21=<JAVA_HOME> ...   # recompile the Java fixtures (needs the JDKs); RB_UPDATE_SNAPSHOTS=1 cargo test -p rb-extract-java --test extract after it
fuzz/run.sh metadata_reader 600                         # fuzz the metadata reader (nightly toolchain, cargo-fuzz)
wrappers/publish-placeholders.sh --dry-run              # package the four 0.0.1 name reservations (docs/release.md)
wrappers/wasm/pack.sh <version> <out-dir> && wrappers/wasm/smoke.sh <tarball>   # rulebearing-wasm, packed, installed and compared with the CLI (needs wasm-bindgen 0.2.130)
python3 -m pytest eval --cov=eval -p no:cacheprovider   # the eval harness's tests, with test-double agents
wrappers/rules/pack.sh <version> <out-dir> [npm] [nuget] [pypi]   # the rule library's packages from presets/ (docs/release.md)
scripts/cargo-graph.sh > target/cargo-graph.json && ./target/release/rulebearing cruise --config rulebearing.yaml --require-comment-token --graph target/cargo-graph.json   # the self-check CI runs
testbeds/synth/bench.sh                                 # NFR-PERF-01: the 5,500-module synthetic benchmark (docs/perf.md)
testbeds/synth/guard.sh                                 # NFR-PERF-03: guard --watch's check of a saved file on that tree, p95 under 100 ms
testbeds/init/run.sh <checkout> <owner/name>            # regenerate an init fixture
python3 testbeds/bench/scale_table.py --readme README.md   # the README's scale table from testbeds/results/scale.json
scripts/adoption-signals.sh <checkout> --repo <owner/name> --gate <check>   # NFR-ADOPT-01 signals (docs/adoption.md)
./target/release/rulebearing --help
```

The aliases live in `.cargo/config.toml`. `scripts/check-links.sh` and `npm run lint` are thin wrappers over the same code, so all three routes give the same answer.

## Definition of done for a pull request

- The plan and sub-wave it belongs to are named in the description, with the requirement IDs and ADRs.
- `cargo lint` (doc links, rustfmt, clippy, eslint, prettier, ruff, mypy, dotnet format, Spotless, Error Prone), `deny`, `test` (including doc tests), coverage (workspace and per crate), mutation testing, spelling, `actionlint`, `shellcheck` and both conformance gates are green.
- The conformance ratchets did not grow; if a row in a coverage tab is now proven, the plan's status table says so with the run linked.
- New public items have doc comments with links; new crates have the linked header.
- No `unsafe`, no `unwrap`/`expect`/`panic` outside tests, no network, no code execution outside the sandbox.
- No stubs, no-ops or placeholders in production code (see "Things not to do").
- If a decision was made, an ADR was added; if a plan's exit criteria are all met, the plan was moved.

## Things not to do

- Do not put a stub, a no-op, or anything that stands in for real behaviour in production code. That covers a function that returns a fixed or default value in place of doing its work, an empty body, a `todo!()` or `unimplemented!()`, a flag or option that is accepted and ignored, a subcommand or reporter that prints nothing, a predicate that always answers `true` or `false`, and a `TODO` left where the behaviour belongs. Test doubles are allowed, but only in test code: `#[cfg(test)]` modules, `tests/`, `benches/`, `fuzz/` and the test projects of the wrappers, adapters and front-ends. If a feature cannot be delivered in full, leave it out and say so in the plan's status table. When a language cannot answer a predicate, exit 3 with the rule named, as the capability table requires.
- Do not rename or drop a dependency-cruiser key, field, flag or output type. The promise is "nothing is dropped".
- Do not invent a cross-language edge, a heuristic resolution, or a silent false for a predicate a language cannot answer. Exit 3 with the rule named.
- Do not let a vacuous rule pass. Exit 2, `summary.vacuousRules[]` filled.
- Do not raise a ratchet ceiling, widen an `allowed` list, or add an `allowEmpty` to get green. Fix the code or record the exception with `expires` and an owner.
- Do not edit `docs/artifacts/`, an accepted ADR, or a plan's exit criteria to fit the work. Change the work, or write the ADR that changes the decision.
- Do not delete anything under `docs/plans/pending/` or `docs/plans/implemented/`. A file there can only ever be moved, from `pending/` to `implemented/`. That holds for a plan that is superseded or abandoned: it stays where it is and its status table says what became of it. Both folders are git-ignored ([ADR-0039](docs/adr/0039-plans-and-design-kept-local.md)), so git holds no copy of their current contents and a deletion cannot be undone. Git commands count as deleting: `git clean -x` removes the files, and so does checking out and then updating a branch that still tracks them (any branch that predates `46f4462`). Copy both folders out of the checkout before running either, and copy them back afterwards.
- Do not disable a linter rule, add a blanket `allow`, or set `RB_SKIP_DOC_LINK_CHECK` in a script or a workflow to get green. Fix the code or the link.
- Do not silence a surviving mutant with an exclusion, or regenerate a snapshot without saying what changed and why. Both are ways of deleting a test while appearing to keep it.
- Do not unpin a GitHub Action, widen `permissions:`, or add a dependency from a git URL or another registry. The first two need a review, the third needs an ADR.
- Do not commit or publish without being asked. Do not push a placeholder to a registry outside the wave 0E release task.
