# Test beds

The repositories in [manifest.yaml](manifest.yaml) are the nightly proof ([NFR-CONF-03](../docs/prd.md#nfr-conf-03), [design § Test beds](../docs/artifacts/design.md#test-beds-open-source-repositories-to-validate-against)). Each is cloned at a pinned commit, read-only, and never modified. Nothing from a test bed is committed except the summary the nightly publishes.

## Roles

| Role | What the nightly does in wave 0 | From wave 1 |
| --- | --- | --- |
| `oracle` | Runs the incumbent tool (dependency-cruiser, NetArchTest, ArchUnitNET, ArchUnit or import-linter) with the repository's own configuration and records its output, wall-clock time and peak memory | Rulebearing runs beside it; the findings must agree with zero difference |
| `greenfield` | Records the row as `idle`: there is no incumbent | `rulebearing init` fixtures. semantic-kernel, autogen and the later beds, the two JHipster applications for Java among them, have a nightly job of their own ([`greenfield.sh`](greenfield.sh)): built, the fixture regenerated and compared, init's proposal cruised back; exit 0 is `ok`, and a failure fails the night ([init/README.md](init/README.md)) |
| `scale` | Records the row as `idle` | Rulebearing's timing; a regression over 20% fails the night. aspnetcore, jellyfin, home-assistant and flink (Java) have a job each ([`scale.sh`](scale.sh)): built, configured by `init`, the median of three cruises. n8n, grafana and kibana stay `idle` ([plan 0001 § 3](../docs/plans/implemented/0001-wave-1-typescript-parity.md#3-wave-based-delivery-plan) cuts them) |
| `own` | Records the row as `idle` | The maintainer's own repositories, the first users ([NFR-ADOPT-02](../docs/prd.md#nfr-adopt-02)) |

## Scripts

| Script | Does |
| --- | --- |
| `run.sh <owner/repo> [out]` | Clones one row at its SHA outside this repository (MSBuild, eslint and tsconfig search upward for configuration), runs the incumbent under `/usr/bin/time`, and writes `result.json`, `timing.json` and the tool's output. Status is `ok`, `failed` (the tool reported violations or failing tests), `error` (clone, build or tool failure, with the log named) or `idle` |
| `summarise.mjs <out> [--readme README.md]` | Builds `summary.md` and `summary.json`; with `--readme`, rewrites the table between the `testbeds` markers in the root README |
| `check-regression.sh <summary> [20]` | Fails when a Rulebearing timing grew by more than the threshold against the baseline, the build behind the previous committed summary. `run.sh` times both on the same runner, interleaved, when `RULEBEARING_BASELINE_BIN` is set, because hosted runners differ by more than 20% on the same binary. Passes with a message while no row has a pair |
| `pin.sh [owner/repo ...]` | Re-pins rows to their default branch's head |
| `greenfield.sh <owner/repo> [out]` | The greenfield init proof for one row: clone, the manifest's `build` command, the init fixture regenerated and diffed with the committed one (`fixture.diff`), init's full proposal written and cruised three times. `ok` when the fixture is unchanged and the cruise exits 0, else `failed`; `error` for a clone or build failure. The median cruise is the row's Rulebearing time |
| `scale.sh <owner/repo> [out]` | The scale timing for one row: clone, `build`, `init` for the configuration, three cruises with the JSON reporter; the median is the row's Rulebearing time and the detail counts the modules per language. With `RULEBEARING_BASELINE_BIN` each cruise is paired with one of the baseline on the same runner, after an untimed warm-up and with the order alternating, and `bench/scale_table.py` fails the night when the row is more than 20% (and 2 s or 100 MB) slower or larger than that pair, a time by both its median and its fastest run |
| `lib.sh` | What `greenfield.sh` and `scale.sh` share (manifest fields, the clone, the build, the timing, `result.json`); sourced, never run |
| `bench/stop-hook.sh <owner/repo> <configuration> [results]` | The Stop hook's p95 ([NFR-PERF-02](../docs/prd.md#nfr-perf-02)): clones the row at its SHA without building it, copies the configuration in (the nightly passes `bench/aspnetcore.yaml`), and runs `bench/stop_hook.py`: the hook (`cruise --from-hook --mode source --cache --affected HEAD`) twice untimed so the cache is warm, then once after each of 200 seeded one-line edits (`$RB_STOP_HOOK_EDITS`, `$RB_STOP_HOOK_SEED`), each file restored after its run. Writes `results/stop-hook.json` (p50, p95, p99, the runner's CPU and memory) and exits 1 when the p95 reaches 2 s, 2 when a hook run fails ([docs/perf.md](../docs/perf.md#the-stop-hook-on-a-large-net-solution)) |
| `scripts/coverage_status.py <rows \| check \| tests \| jobs \| write>` | The live coverage tables ([NFR-CONF-03](../docs/prd.md#nfr-conf-03), [ADR-0075](../docs/adr/0075-the-coverage-ledger-is-tracked-and-its-status-is-computed.md)): `rows` derives `conformance/ledger/` from the local coverage tabs, keeping each row's evidence; `check` holds every evidence reference to the tree; `tests` runs the Rust test targets the ledger names; `jobs` records a CI run's job conclusions; `write` computes each row's status from `target/conformance/*.json` and writes `site/data/coverage.json`. A row is proven only when all its evidence passed; the docs site renders the file |

The workflow is [`.github/workflows/nightly-testbeds.yml`](../.github/workflows/nightly-testbeds.yml). It gives each row with an incumbent its own runner, and each greenfield row with an init fixture and each built scale row a job of its own, records the other rows, assembles the summary, runs the regression check, and publishes the summary to the `testbeds-results` branch. `main` accepts changes only through reviewed pull requests, so the README table is refreshed from that branch by pull request:

```sh
git fetch origin testbeds-results && mkdir -p /tmp/tb && git archive origin/testbeds-results | tar -x -C /tmp/tb
node testbeds/summarise.mjs /tmp/tb/rows --readme README.md
```

## Oracle harness

The .NET, Java and Python oracles are compared rule by rule (Java by [plan 0006, Step 9](../docs/plans/pending/0006-java-archunit.md); the others by [plan 0002, Step 11](../docs/plans/implemented/0002-wave-2-dotnet-python-element-rules.md#211-step-11-the-three-importers-and-oracle-agreement-2f), [§ 1.4.5](../docs/plans/implemented/0002-wave-2-dotnet-python-element-rules.md#145-migration-and-oracle-agreement)): the incumbent's own tests or contracts on one side, the same rules migrated with `rulebearing import` on the other. Each script writes `results/<owner>__<repo>.json`, which is committed, and keeps its intermediate files under `out/<owner>__<repo>/`. Each exits 0 when at least one rule was compared and none disagrees or errors, 1 when one disagrees or Rulebearing reports an `<error>` for it (a vacuous or expired rule, which has no verdict to compare), 2 when the row could not be compared (the result file then says why), and 3 when nothing was compared: every test or contract stays with the incumbent or is not imported. A row of that kind has the status `nothing-compared` and `agrees: false`, and the table says "nothing compared"; it is never counted as agreement.

The nightly ([nightly-testbeds.yml](../.github/workflows/nightly-testbeds.yml)) fails an oracle's job on exit 1 and on any code outside the four. Exit 2 and 3 are reported, not failing: each writes a warning annotation, and the committed result file and the table show the row as an error or as nothing compared, so neither reads as agreement. They do not fail the job because both describe the oracle repository (a test project that does not build, rules that all stay with the incumbent), not Rulebearing.

| Script | Does |
| --- | --- |
| `oracles/dotnet.sh <owner/repo> [out]` | For a `netarchtest` or `archunitnet` row: `dotnet build` the `test` project with portable PDBs, `dotnet test --logger trx` (with the row's `filter`), `rulebearing import archunit` over the row's `tests` folder (again with `--graph` over a cruise of the assemblies it names, so that types from packages resolve), `rulebearing cruise -T junit` with the imported rules, then joins each TRX result with the JUnit cases of the rules named from its method |
| `oracles/python.sh <owner/repo> [out]` | For an `import-linter` row: `rulebearing import import-linter` in the row's `dir`, import-linter (pinned in the script) through `oracles/lint_imports_json.py` in a throwaway virtual environment with the imported roots on `PYTHONPATH` (and the row's `pip` packages), `rulebearing cruise -T junit` with the imported rules and `-T json` with none, then joins the two per contract and compares grimp's import graph with Rulebearing's local edges |
| `oracles/java.sh <owner/repo> [out]` | For an `archunit` row with a `test` command: the row's `build` on the JDK its `jdk` names, the row's `test` (the repository's own runner, filtered to its architecture tests), `rulebearing import archunit` over the row's `tests` in its `dir`, `rulebearing cruise -T junit` with the imported rules, then joins each test in the Surefire or Gradle XML with the rules whose source line is in its field or method |
| `oracles/compare.py python\|dotnet\|java` | The join the scripts end with; its module doc lists the verdicts and the kinds of graph difference |
| `oracles/precision.py` | Source mode's precision and recall against compiled mode on one .NET oracle, from the compiled graph `dotnet.sh` writes and a `--mode source` cruise of the same solution, into `results/<owner>__<repo>.source-mode.json`; `--aggregate` joins them into `source-mode-precision.json` for the nightly summary ([docs/source-mode.md](../docs/source-mode.md#what-it-cannot-know)) |
| `oracles/table.py [--readme README.md \| --check README.md]` | Renders the agreement table in the root README from `results/*.json`; `--check` is the CI job that fails on a stale table |

A .NET architecture test is a test whose class is declared in a file under the row's `tests` folder that uses ArchUnitNET or NetArchTest; other tests in the project are out of scope. A test or contract the importer writes commented out is `stays` (a custom predicate or contract type, which stays with the incumbent) or `not-imported` (with the importer's reason), and never counts as a disagreement. A .NET test that runs no rule, one that queries the architecture (`GetTypes()`, `Architecture.Types`) and asserts in C#, is written by the importer as a commented-out entry that stays in ArchUnitNET or NetArchTest, as a custom predicate does; a test the importer writes nothing for is `not-imported`.

A Java architecture test is a test whose class is declared in a `.java` file under the row's `tests` folder that uses ArchUnit; one run through `ArchTests.in(Other.class)` belongs to the member of `Other`. A frozen rule may pass here and fail there: ArchUnit freezes a violation by its line, and an imported exception covers a class or a member. When every violation ArchUnit reports is in a class the exceptions name, the test is `not-imported` with that reason; any other difference is a disagreement. ArchUnit-Examples' tests fail on purpose, so agreement there is both tools failing; which violations each finds is compared by [`gate3_examples.rs`](../crates/rb-cli/tests/gate3_examples.rs) over the same rules.

The imported rules carry the graph import-linter checks a contract over as each rule's `graph` ([ADR-0038](../docs/adr/0038-a-rule-narrows-the-graph-it-sees.md)): `ignore_imports`, `TYPE_CHECKING` imports under `exclude_type_checking_imports`, folders without `__init__.py` below a root package, and chains only through the root packages. A Python contract that still disagrees is re-checked with those imports removed from Rulebearing's graph by the harness; when the re-check keeps the contract, the row carries that `cause`, which points at the translation of a filter, and stays a disagreement.

Run one row locally with the release binary built, reusing checkouts between runs:

```sh
cargo build --release -p rb-cli
RB_TESTBED_CHECKOUTS=/tmp/rb-testbeds testbeds/oracles/python.sh kedro-org/kedro
RB_TESTBED_CHECKOUTS=/tmp/rb-testbeds testbeds/oracles/dotnet.sh onebeyond/monaco
JAVA_HOME=<a JDK 17> RB_TESTBED_CHECKOUTS=/tmp/rb-testbeds testbeds/oracles/java.sh thombergs/buckpal
python3 testbeds/oracles/table.py --readme README.md
```

## Adding or bumping a row

Add one line to `manifest.yaml` with `repo`, `role`, `languages` and `tool`. An oracle also needs `config` (dependency-cruiser) or `solution` and `test` (.NET) or `jdk`, `build` and `test` (Java; also `tests`, the folder `import archunit` reads, default `src/test/java`, and `dir`, the module they are in, default the root). A greenfield or scale row with .NET projects or a Java build needs `build`, the command that builds them at the checkout root (Rulebearing reads the built assemblies, [ADR-0011](../docs/adr/0011-read-dotnet-assemblies-not-source.md), and classes, [ADR-0042](../docs/adr/0042-the-java-class-file-reader-is-hand-written.md)); a Java one also names its `jdk`. Then run `testbeds/pin.sh <owner/repo>` and `testbeds/run.sh <owner/repo>` locally before opening the pull request. Bump a SHA with `pin.sh` in its own pull request, so the nightly figures before and after the bump can be told apart.

Three optional fields make a repository build or run on the Linux runner without changing it. Each row that uses one says why in its `note`.

| Field | Read by | What it does | Example |
| --- | --- | --- | --- |
| `submodules` | `greenfield.sh`, `scale.sh` (the clone in `lib.sh`) | The submodule paths the build needs, each initialised one commit deep at the commit the checkout records; the others stay empty | aspnetcore's Components.Server compiles MessagePack-CSharp from `src/submodules/MessagePack-CSharp` |
| `msbuild` | `run.sh`, `oracles/dotnet.sh` | Extra MSBuild arguments, separated by spaces, for both `dotnet build` and `dotnet test` of a .NET oracle's `test` project | DrJohnMelville/Pdf names its props file `Directory.Build.Props`, which MSBuild finds under the default name only on a case-insensitive file system, so the row passes `-p:_DirectoryBuildPropsFile=Directory.Build.Props` |
| `prepare` | `oracles/python.sh` | A shell command run at the checkout root, in the oracle's virtual environment (its interpreter first on `PATH`, `VIRTUAL_ENV` set), after the environment is made and before either tool reads the tree, so that both read the same generated code; the row's `pip` packages are installed first. A failure is the row's `error` with `prepare.log` | open-metadata/OpenMetadata's `metadata/__init__.py` imports `metadata.generated`, which its `make generate` writes from the JSON schemas: the row installs the ingestion package, runs the pinned model generator and the antlr 4.9.2 tool (downloaded with its SHA-256 checked, run with the runner's Java), as `make generate` does without its JavaScript and install steps |

A greenfield or scale row passes MSBuild properties in its `build` command instead. A property that a repository's own target sets cannot be overridden that way: autogen's integration-test project sets `CreateVenv` inside a target and then runs `uv sync` over its locked Python workspace, so the nightly's `greenfield-init` job installs uv 0.12.5, and the committed fixture was measured with that environment in place.

A row whose incumbent tests do not build or run at the pinned SHA because of the repository itself is bumped to the first upstream commit that fixes it, not patched here: Nager.Date at `124effb` references MSTest.TestAdapter 4.4.0 beside MSTest.TestFramework 4.4.1, which the adapter refuses to load, so `dotnet test` found no tests until upstream `816103d` aligned them.
