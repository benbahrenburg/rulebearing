//! The command-line surface: every subcommand and flag, declared once with `clap`.
//!
//! - Coverage: [coverage § Command line](../../../docs/artifacts/dependency-cruiser-18.2.0-coverage.md#command-line)
//!   (dependency-cruiser's flags, same names and short forms)
//! - Source: [design § The subcommands a guard reaches for](../../../docs/artifacts/design.md#the-subcommands-a-guard-reaches-for)
//! - Plan: [Wave 1, Step 13](../../../docs/plans/implemented/0001-wave-1-typescript-parity.md#step-13-rb-cli-cruise-fmt-exit-codes-flags-1d)
//! - Requirements: [FR-CLI-01](../../../docs/prd.md#fr-cli-01), [FR-CLI-08](../../../docs/prd.md#fr-cli-08)
//!
//! Flag names and short forms are dependency-cruiser's (`-T`, `-f`, `-I`, `-F`, `-R`, `-x`, `-X`,
//! `-P`, `-p`, `-m`, `-i` on `cruise`; `-T`, `-f`, `-I`, `-F`, `-R`, `-H`, `-x`, `-S`, `-e`, `-p`
//! on `fmt`). The help text is a committed snapshot (`tests/help.txt`), because flag parity is a
//! promise ([ADR-0024](../../../docs/adr/0024-test-quality-gates.md)).

use clap::{Args, Parser, Subcommand, ValueEnum};

use crate::exit::ExitCodeMode;

/// The exit-code table, printed under every help text
/// ([ADR-0008](../../../docs/adr/0008-exit-code-contract.md), [ADR-0030](../../../docs/adr/0030-the-reporter-decides-the-error-count-exit.md)).
pub const EXIT_CODES: &str = "Exit codes:
  0       no error-severity violation
  1-255   the number of error-severity violations, capped at 255, from a reporter that gates:
          err, err-long, null, teamcity, azure-devops, github-annotations, agent
          (json, csv and text exit 0, as in dependency-cruiser)
  2       the run cannot be trusted: zero modules, an unsupported file, a vacuous rule, or a
          .NET graph read with --mode source deciding a gate (--allow-approximate-gate lets a
          local script have the count)
  3       the configuration is invalid
A run with exactly 2 or 3 error violations also exits 2 or 3; the report says which it was.
--exit-code-mode strict exits 10 + n for n error violations instead (capped at 255), so 2 and 3
only ever mean an untrustworthy run and an invalid configuration.";

/// `rulebearing`: one architecture rule set for TypeScript, .NET, Python and Java.
#[derive(Debug, Parser)]
#[command(
    name = "rulebearing",
    version,
    about = "rulebearing: one architecture rule set for TypeScript, .NET, Python and Java",
    disable_help_subcommand = true,
    args_conflicts_with_subcommands = true,
    after_help = EXIT_CODES
)]
pub struct Cli {
    /// The subcommand; absent only with `--usage-counts`.
    #[command(subcommand)]
    pub command: Option<Command>,
    /// `print`: this month's usage counts, as a send would carry them; counted only with
    /// `telemetry.enabled`, and never sent in this release (ADR-0076)
    #[arg(long, value_enum, value_name = "print", hide_possible_values = true)]
    pub usage_counts: Option<UsageCounts>,
}

/// What `--usage-counts` does. `print` is the only action: there is no send in this release
/// ([ADR-0076](../../../docs/adr/0076-usage-counts-are-counted-and-printed-but-not-sent.md)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum UsageCounts {
    /// Print this month's usage-counts payload to stdout.
    Print,
}

/// Every wave 1 subcommand.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Extract, evaluate and report: dependency-cruiser's `depcruise`.
    Cruise(Box<CruiseArgs>),
    /// Re-report a saved result without extracting: dependency-cruiser's `depcruise-fmt`.
    Fmt(FmtArgs),
    /// One run, one report across sibling repositories: each with its own rules and cache, and
    /// fleet-wide rules over their union, joined by the edges edges.yaml declares
    Fleet(Box<crate::cmd::fleet::FleetArgs>),
    /// Every rule, its family, severity and statistics
    Rules(crate::cmd::rules::RulesArgs),
    /// One rule: its sentence, its violations and the edges it matched
    Explain(crate::cmd::explain::ExplainArgs),
    /// Run each rule's examples against a synthetic graph
    Test(crate::cmd::test_rules::TestArgs),
    /// Would this import be allowed? Answers from the graph, before the import is written
    CanImport(crate::cmd::can_import::CanImportArgs),
    /// The edges a ratchet counts, against its budget
    Count(crate::cmd::count::CountArgs),
    /// The edges matching a from and to pair, as count counts them
    Query(crate::cmd::query::QueryArgs),
    /// Convert, expand or lint a configuration
    #[command(subcommand)]
    Config(crate::cmd::config::ConfigCommand),
    /// Install agent hooks
    #[command(subcommand)]
    Hooks(crate::cmd::hooks::HooksCommand),
    /// A brief for an agent starting a session
    Summary(crate::cmd::summary::SummaryArgs),
    /// Answer the Stop hook ahead of time into .graph/guard/findings.json; with --watch, keep
    /// the answer current as files are saved until standard input closes
    Guard(crate::cmd::guard::GuardArgs),
    /// The query commands as MCP tools, or the findings as editor diagnostics over LSP, from one
    /// warm graph over standard input and output
    Serve(crate::serve::ServeArgs),
    /// What a file is subject to, before an edit
    Impact(crate::cmd::impact::ImpactArgs),
    /// Where a new module with these imports would be legal
    Place(crate::cmd::place::PlaceArgs),
    /// With --plan RULE: the cheapest verified refactor of each kind (move, port, invert) for
    /// each violation of the rule, as JSON; nothing is edited
    Fix(crate::cmd::fix_plan::FixArgs),
    /// Draft a rule from globs, a selector or one forbidden edge, with what it matches today
    Propose(crate::cmd::propose::ProposeArgs),
    /// Render the rules as AGENTS.md, a contributing table or a Claude Code skill
    Docs(crate::cmd::docs::DocsArgs),
    /// The decision records the rules cite, checked; `decisions new` scaffolds one
    Decisions(crate::cmd::decisions::DecisionsArgs),
    /// Write or verify a receipt of the configuration, inputs and results
    Attest(crate::cmd::attest::AttestArgs),
    /// Write a first configuration from what the repository holds, passing on its first run
    Init(crate::cmd::init::InitArgs),
    /// Put an existing dependency-cruiser configuration behind a green gate, with a baseline
    Adopt(crate::cmd::adopt::AdoptArgs),
    /// Write the current violations to a known-violations file, as depcruise-baseline does
    Baseline(crate::cmd::baseline::BaselineArgs),
    /// Added and removed edges, new and resolved violations and moved ratchets between two
    /// results, or between a revision and the working tree
    Diff(crate::cmd::diff::DiffArgs),
    /// The pull-request comment: what the change did against its base, with the fix for each new
    /// violation, as Markdown to post; nothing is sent
    PrComment(crate::cmd::pr_comment::PrCommentArgs),
    /// Summarise the architecture at a release into .graph/snapshots, for changelog and
    /// rules --unused
    Snapshot(crate::cmd::snapshot::SnapshotArgs),
    /// The architecture between two snapshots in words: new edges across boundaries, retired
    /// rules, ratchets that fell
    Changelog(crate::cmd::changelog::ChangelogArgs),
    /// Translate ArchUnitNET, NetArchTest, import-linter or eslint rules into a rulebearing.yaml
    #[command(subcommand)]
    Import(crate::cmd::import::ImportCommand),
    /// Wrap an SVG read from stdin in the page dot-webpage writes: dependency-cruiser's
    /// depcruise-wrap-stream-in-html
    WrapHtml(crate::cmd::wrap_html::WrapHtmlArgs),
    /// Conformance gate 1 layer 2's protocol (hidden).
    #[command(hide = true)]
    Validate(ProtocolArgs),
    /// Conformance gate 1 layer 3's protocol (hidden).
    #[command(hide = true)]
    Report(ProtocolArgs),
}

/// Arguments the protocols accept and ignore, so the harness's command lines parse.
#[derive(Debug, Args)]
pub struct ProtocolArgs {
    /// Ignored.
    #[arg(long, hide = true)]
    pub rules: Option<String>,
    /// Ignored.
    #[arg(long, hide = true)]
    pub module: Option<String>,
    /// Ignored.
    #[arg(long, hide = true)]
    pub no_liveness: bool,
    /// The reporter (`report` only).
    #[arg(short = 'T', long)]
    pub output_type: Option<String>,
    /// Read the request from FILE instead of stdin, so a harness never has to hold a pipe open.
    #[arg(long, value_name = "FILE")]
    pub input: Option<String>,
}

/// `--progress` types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ProgressType {
    /// Stage names on stderr as they start.
    CliFeedback,
    /// Stage timings and memory on stderr.
    PerformanceLog,
    /// One JSON object per stage on stderr.
    Ndjson,
    /// Nothing.
    None,
}

/// `--cache-strategy` values
/// ([Wave 3, Step 1](../../../docs/plans/implemented/0003-wave-3-operations-surface-inner-loop.md#21-steps-for-sub-wave-3a-cache---affected-diff---exit-code-mode-strict)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CacheStrategyArg {
    /// git status and diff against the recorded commit, and file size and time.
    Metadata,
    /// Every input hashed.
    Content,
}

impl CacheStrategyArg {
    /// The strategy the options carry.
    pub fn strategy(self) -> rb_model::CacheStrategy {
        match self {
            Self::Metadata => rb_model::CacheStrategy::Metadata,
            Self::Content => rb_model::CacheStrategy::Content,
        }
    }
}

/// `--sidecar` values
/// ([Wave 3, Step 10](../../../docs/plans/implemented/0003-wave-3-operations-surface-inner-loop.md#22-steps-for-sub-wave-3b-the-remaining-reporters-and-the-sidecar),
/// [ADR-0017](../../../docs/adr/0017-coffeescript-livescript-sidecar.md)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SidecarArg {
    /// The repository's dependency-cruiser, run by the node on the path (or `$RULEBEARING_NODE`).
    Node,
}

impl SidecarArg {
    /// The runtime the extractor's options carry.
    pub fn runtime(self) -> rb_model::SidecarRuntime {
        match self {
            Self::Node => rb_model::SidecarRuntime::Node,
        }
    }
}

/// `--mode` values: how the .NET graph is read
/// ([Wave 3, Step 14](../../../docs/plans/implemented/0003-wave-3-operations-surface-inner-loop.md#24-steps-for-sub-wave-3d---mode-source-guard---watch-the-2-s-proof),
/// [ADR-0011](../../../docs/adr/0011-read-dotnet-assemblies-not-source.md)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ModeArg {
    /// From the built assemblies and their portable PDBs: the gate.
    Compiled,
    /// From the .cs files, without a build: namespace-level, every edge approximate, never the
    /// gate.
    Source,
}

impl ModeArg {
    /// The mode the extractor's options carry.
    pub fn mode(self) -> rb_model::DotnetMode {
        match self {
            Self::Compiled => rb_model::DotnetMode::Compiled,
            Self::Source => rb_model::DotnetMode::Source,
        }
    }
}

/// `--baseline-mode` values on `cruise`: dependency-cruiser 18.7.0's, with its meanings
/// ([plan 0011 Step 6](../../../docs/plans/pending/0011-dependency-cruiser-18-7.md#23-steps-for-sub-wave-11c-the-command-line)).
/// `rulebearing baseline` takes the same names with ADR-0037's meanings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum BaselineModeArg {
    /// Replace everything: the current violations (the default)
    Full,
    /// Remove fixed violations, but add no new ones
    ShrinkOnly,
    /// Rewrite the known violations, adding and removing nothing
    Format,
}

impl BaselineModeArg {
    /// The mode `options.baseline.mode` carries.
    pub fn mode(self) -> rb_config::model::BaselineMode {
        match self {
            Self::Full => rb_config::model::BaselineMode::Full,
            Self::ShrinkOnly => rb_config::model::BaselineMode::ShrinkOnly,
            Self::Format => rb_config::model::BaselineMode::Format,
        }
    }
}

/// When to colour terminal output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
pub enum ColorChoice {
    /// When stdout is a terminal and `NO_COLOR` is not set.
    #[default]
    Auto,
    /// Always.
    Always,
    /// Never.
    Never,
}

/// What a rule that matches nothing does to a run
/// ([ADR-0032](../../../docs/adr/0032-liveness-follows-the-configuration-format.md)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Liveness {
    /// Fails the run with exit 2 (the default for a native configuration).
    Strict,
    /// Reported in `summary.vacuousRules` and on stderr, without changing the exit code (the
    /// default for a dependency-cruiser configuration, which dependency-cruiser does not check).
    Warn,
    /// Not checked.
    Off,
}

impl Liveness {
    /// The mode of a run: `--no-liveness` or `--liveness` when given, else by the format of the
    /// root configuration file; off without a configuration.
    pub fn of(flag: Option<Self>, no_liveness: bool, config: Option<&rb_config::Config>) -> Self {
        match (config, no_liveness, flag) {
            (None, _, _) | (_, true, _) => Self::Off,
            (_, false, Some(mode)) => mode,
            (Some(config), false, None) => match config.compat {
                rb_config::CompatMode::Native => Self::Strict,
                rb_config::CompatMode::DependencyCruiser => Self::Warn,
            },
        }
    }
}

/// The configuration flags `cruise` and the agent commands share.
#[derive(Debug, Clone, Default, Args)]
#[allow(clippy::struct_excessive_bools)] // each is a command-line flag; dependency-cruiser names them
pub struct ConfigArgs {
    /// Read rules and options from FILE (`-` for stdin); without a value, look for
    /// rulebearing.{yaml,yml,json,jsonc,toml} or .dependency-cruiser.{js,cjs,mjs,json,yaml,yml}
    #[arg(short = 'c', long, value_name = "FILE", num_args = 0..=1, default_missing_value = "")]
    pub config: Option<String>,
    /// dependency-cruiser's older name for --config
    #[arg(long, value_name = "FILE", num_args = 0..=1, default_missing_value = "", hide = true)]
    pub validate: Option<String>,
    /// Run without a configuration, even when one is present
    #[arg(long)]
    pub no_config: bool,
    /// The configuration format when it cannot be told from the name: native or dependency-cruiser
    #[arg(long, value_name = "FORMAT")]
    pub config_format: Option<String>,
    /// Evaluate a JavaScript configuration with the local Node instead of the sandbox
    #[arg(long)]
    pub config_via_node: bool,
    /// Refuse what dependency-cruiser would refuse (nested quantifiers, Rulebearing additions)
    #[arg(long)]
    pub strict_compat: bool,
    /// Require a decision token (`adr:NNNN` or `plan:<slug>`) in every rule's comment
    #[arg(long)]
    pub require_comment_token: bool,
}

/// `--ignore-known [file]` and `--no-ignore-known`, on `cruise` and `fmt`
/// ([coverage § Command line](../../../docs/artifacts/dependency-cruiser-18.2.0-coverage.md#command-line)).
/// The last of the two on a command line wins, as with dependency-cruiser's negatable option.
#[derive(Debug, Clone, Default, Args)]
pub struct KnownArgs {
    /// Ignore the known violations saved in FILE, in place of options.knownViolations
    /// (default: .dependency-cruiser-known-violations.json)
    #[arg(long, value_name = "FILE", num_args = 0..=1,
          default_missing_value = rb_config::load::DEFAULT_KNOWN_VIOLATIONS_FILE,
          overrides_with = "no_ignore_known")]
    pub ignore_known: Option<String>,
    /// Apply no known violations, options.knownViolations included: every finding at its rule's
    /// severity
    #[arg(long, overrides_with = "ignore_known")]
    pub no_ignore_known: bool,
}

/// Where a query command finds the graph.
#[derive(Debug, Clone, Default, Args)]
pub struct GraphArgs {
    /// A saved cruise result to query (default: .graph/cruise.json when it exists, else a fresh
    /// extraction of the paths)
    #[arg(long, value_name = "FILE")]
    pub graph: Option<String>,
    /// Files, directories and globs to extract when there is no saved graph
    #[arg(value_name = "FILES-OR-DIRECTORIES")]
    pub paths: Vec<String>,
}

/// `cruise`.
#[derive(Debug, Clone, Default, Args)]
#[command(after_help = EXIT_CODES)]
#[allow(clippy::struct_excessive_bools)] // each is one of dependency-cruiser's flags, a parity promise
pub struct CruiseArgs {
    /// Files, directories and globs to cruise
    #[arg(value_name = "FILES-OR-DIRECTORIES")]
    pub paths: Vec<String>,
    /// Configuration
    #[command(flatten)]
    pub config: ConfigArgs,
    /// Evaluate the rules over this graph document instead of extracting (a cruise result, or a
    /// graph built by another tool, such as scripts/cargo-graph.sh for this repository)
    #[arg(long, value_name = "FILE")]
    pub graph: Option<String>,
    /// Output type: err, err-long, err-html, json, text, csv, teamcity, azure-devops,
    /// github-annotations, agent, baseline, sarif, junit, trx, dot, ddot, archi, cdot, flat, fdot,
    /// dot-webpage (or x-dot-webpage), mermaid, d2, metrics, html, markdown, anon, plantuml, null
    #[arg(short = 'T', long, value_name = "TYPE")]
    pub output_type: Option<String>,
    /// plantuml: what the diagram's nodes are (slices, types, namespaces or folders); wins over
    /// reporterOptions.plantuml.from
    #[arg(long, value_name = "NODES", value_parser = ["slices", "types", "namespaces", "folders"])]
    pub from: Option<String>,
    /// Calculate stability metrics (instability, folders)
    #[arg(short = 'm', long, overrides_with = "no_metrics")]
    pub metrics: bool,
    /// Do not calculate stability metrics (the default; the later of --metrics and --no-metrics
    /// wins). Hidden, as dependency-cruiser hides it
    #[arg(long, hide = true, overrides_with = "metrics")]
    pub no_metrics: bool,
    /// File to write output to; - for stdout
    #[arg(short = 'f', long, value_name = "FILE")]
    pub output_to: Option<String>,
    /// Only include modules matching the regex
    #[arg(short = 'I', long, value_name = "REGEX")]
    pub include_only: Option<String>,
    /// Only include modules matching the regex and their neighbours
    #[arg(short = 'F', long, value_name = "REGEX")]
    pub focus: Option<String>,
    /// The depth to focus on: 1 direct neighbours, 2 their neighbours, 0 everything
    #[arg(long, value_name = "NUMBER")]
    pub focus_depth: Option<u32>,
    /// Only include modules matching the regex and every module that reaches them
    #[arg(short = 'R', long, value_name = "REGEX")]
    pub reaches: Option<String>,
    /// Only report the modules changed since REVISION (default main), committed or not, and
    /// every module that reaches them, as dependency-cruiser does; with a rulebearing.* configuration,
    /// also every violation on their edges that leave them. .NET source files map to their types' modules
    #[arg(short = 'A', long, value_name = "REVISION", num_args = 0..=1,
          default_missing_value = rb_config::model::DEFAULT_AFFECTED_REVISION)]
    pub affected: Option<String>,
    /// With --affected or options.affected: how many steps of dependents to include; 0 (the
    /// default) for all
    #[arg(long, value_name = "NUMBER")]
    pub affected_depth: Option<u32>,
    /// Mark modules matching the regex as highlighted
    #[arg(short = 'H', long, value_name = "REGEX")]
    pub highlight: Option<String>,
    /// Exclude all modules matching the regex
    #[arg(short = 'x', long, value_name = "REGEX")]
    pub exclude: Option<String>,
    /// Include modules matching the regex but do not follow their dependencies
    #[arg(short = 'X', long, value_name = "REGEX")]
    pub do_not_follow: Option<String>,
    /// Collapse modules to a folder depth (a single digit) or to the first match of a regex
    #[arg(short = 'S', long, value_name = "REGEX-OR-DEPTH")]
    pub collapse: Option<String>,
    /// The tsconfig to resolve paths and baseUrl from
    #[arg(long, value_name = "FILE", num_args = 0..=1, default_missing_value = "tsconfig.json")]
    pub ts_config: Option<String>,
    /// Resolve as the webpack configuration FILE does (default webpack.config.js), evaluated in
    /// the sandbox
    #[arg(long, value_name = "FILE", num_args = 0..=1, default_missing_value = "webpack.config.js")]
    pub webpack_config: Option<String>,
    /// A webpack configuration, or its `resolve` block, already evaluated to JSON; wins over
    /// --webpack-config and webpackConfig
    #[arg(long, value_name = "FILE")]
    pub webpack_config_json: Option<String>,
    /// Keep TypeScript edges that vanish in compilation: true, false or specify
    #[arg(long, value_name = "VALUE", num_args = 0..=1, default_missing_value = "true")]
    pub ts_pre_compilation_deps: Option<String>,
    /// Create or update a known-violations baseline: write the baseline reporter's output to FILE
    /// with the file's entries as the known violations, and print what changed on stderr. Implies
    /// --no-ignore-known and --no-cache; wins over --output-type and --output-to (default:
    /// .dependency-cruiser-known-violations.json)
    #[arg(long, value_name = "FILE", num_args = 0..=1,
          default_missing_value = rb_config::load::DEFAULT_KNOWN_VIOLATIONS_FILE)]
    pub baseline: Option<String>,
    /// What --baseline and the baseline reporter write; wins over options.baseline.mode
    #[arg(long, value_enum, value_name = "MODE")]
    pub baseline_mode: Option<BaselineModeArg>,
    /// Known violations: the file's entries are reported at severity ignore
    #[command(flatten)]
    pub known: KnownArgs,
    /// How deep to follow dependencies from the roots; 0 for no limit
    #[arg(long, value_name = "NUMBER")]
    pub max_depth: Option<u8>,
    /// Module systems to extract, comma separated: cjs, es6, amd, tsd
    #[arg(long, value_name = "LIST")]
    pub module_systems: Option<String>,
    /// Prefix for links in the reports
    #[arg(short = 'P', long, value_name = "PREFIX")]
    pub prefix: Option<String>,
    /// Suffix for links in the reports
    #[arg(long, value_name = "SUFFIX")]
    pub suffix: Option<String>,
    /// Keep the extraction in FOLDER and re-read only what changed since the last run (default
    /// .graph/cache; node_modules/.cache/dependency-cruiser for a dependency-cruiser
    /// configuration); replaces options.cache
    #[arg(short = 'C', long, value_name = "FOLDER", num_args = 0..=1, default_missing_value = "",
          overrides_with = "no_cache")]
    pub cache: Option<String>,
    /// How the cache finds what changed: metadata (git and file size and time, the default) or
    /// content (every input hashed)
    #[arg(long, value_enum, value_name = "STRATEGY")]
    pub cache_strategy: Option<CacheStrategyArg>,
    /// Do not use the cache, even when options.cache or --cache asks for it. Hidden, as
    /// dependency-cruiser hides it
    #[arg(long, hide = true, overrides_with = "cache")]
    pub no_cache: bool,
    /// Keep symlinked paths rather than their targets
    #[arg(long)]
    pub preserve_symlinks: bool,
    /// Show progress on stderr
    #[arg(short = 'p', long, value_name = "TYPE", num_args = 0..=1, default_missing_value = "cli-feedback")]
    pub progress: Option<ProgressType>,
    /// Show no progress
    #[arg(long)]
    pub no_progress: bool,
    /// Show the languages, extensions and parsers this build supports
    #[arg(short = 'i', long)]
    pub info: bool,
    /// Write a first configuration instead of cruising, as `init` does, never asking: `yes`
    /// (the default), or `x-scripts` to also add run scripts to package.json
    #[arg(long, value_name = "ONESHOT", num_args = 0..=1, default_missing_value = "yes")]
    pub init: Option<String>,
    /// With --init: presets to use, as `init --preset` takes them: languages (typescript,
    /// dotnet, python) instead of the ones found, and frameworks (nextjs, clean-architecture,
    /// django, fastapi, vertical-slices), opinions that are off unless named
    #[arg(
        long,
        value_enum,
        value_delimiter = ',',
        value_name = "PRESET",
        requires = "init"
    )]
    pub preset: Vec<crate::cmd::init::Preset>,
    /// Extract CoffeeScript and LiveScript files (.coffee, .litcoffee, .coffee.md, .ls, .cjsx,
    /// .csx) by running the repository's own dependency-cruiser with Node; their edges are
    /// marked sidecar: true. Without it such a file stops the run (exit 2)
    #[arg(long, value_enum, value_name = "RUNTIME")]
    pub sidecar: Option<SidecarArg>,
    /// How .NET is read: compiled (the default) from the built assemblies and PDBs, or source
    /// from the .cs files without a build, every edge marked approximate; wins over
    /// languages.dotnet.mode
    #[arg(long, value_enum, value_name = "MODE")]
    pub mode: Option<ModeArg>,
    /// Do not check whether rules match anything; the same as --liveness off
    #[arg(long)]
    pub no_liveness: bool,
    /// Rules that match nothing: strict fails the run (exit 2), warn reports them, off skips the
    /// check. Default: strict for a rulebearing.* configuration, warn for a dependency-cruiser one
    /// (ADR-0032)
    #[arg(long, value_enum, value_name = "MODE", conflicts_with = "no_liveness")]
    pub liveness: Option<Liveness>,
    /// json: strip every Rulebearing addition so the output validates against cruise-result 18.2.0
    #[arg(long)]
    pub strict_schema: bool,
    /// agent: the most violations shown per rule
    #[arg(long, value_name = "N")]
    pub max_findings: Option<usize>,
    /// agent: add to each violation shown the verified refactors `fix --plan` prints for it
    #[arg(long)]
    pub with_plans: bool,
    /// Colour terminal output
    #[arg(long, value_enum, default_value_t = ColorChoice::Auto)]
    pub color: ColorChoice,
    /// Answer as a Claude Code Stop hook: the agent report as the reason to keep going when
    /// there are errors, exit 0 always
    #[arg(long)]
    pub from_hook: bool,
    /// How the error count becomes the exit code: default (the count) or strict (10 + the count,
    /// so 2 and 3 are never a count)
    #[arg(long, value_enum, value_name = "MODE", default_value_t = ExitCodeMode::Default)]
    pub exit_code_mode: ExitCodeMode,
    /// Let a run read in source mode (--mode source) decide the exit code, or be written with
    /// --strict-schema, for a local script; without it such a run exits 2, since its edges are
    /// approximate. Never in CI (ADR-0011)
    #[arg(long)]
    pub allow_approximate_gate: bool,
}

/// `fmt`.
#[derive(Debug, Clone, Default, Args)]
#[command(after_help = EXIT_CODES)]
pub struct FmtArgs {
    /// The result to re-report; - for stdin
    #[arg(value_name = "RESULT-JSON")]
    pub input: String,
    /// Output type: any of cruise's (err, err-long, err-html, json, text, csv, teamcity,
    /// azure-devops, github-annotations, agent, baseline, sarif, junit, trx, dot, ddot, archi,
    /// cdot, flat, fdot, dot-webpage (or x-dot-webpage), mermaid, d2, metrics, html, markdown,
    /// anon, null)
    #[arg(short = 'T', long, value_name = "TYPE", default_value = "err")]
    pub output_type: String,
    /// File to write output to; - for stdout
    #[arg(short = 'f', long, value_name = "FILE", default_value = "-")]
    pub output_to: String,
    /// Only include modules matching the regex
    #[arg(short = 'I', long, value_name = "REGEX")]
    pub include_only: Option<String>,
    /// Only include modules matching the regex and their neighbours
    #[arg(short = 'F', long, value_name = "REGEX")]
    pub focus: Option<String>,
    /// The depth to focus on
    #[arg(long, value_name = "NUMBER")]
    pub focus_depth: Option<u32>,
    /// Only include modules matching the regex and every module that reaches them
    #[arg(short = 'R', long, value_name = "REGEX")]
    pub reaches: Option<String>,
    /// Mark modules matching the regex as highlighted
    #[arg(short = 'H', long, value_name = "REGEX")]
    pub highlight: Option<String>,
    /// Exclude all modules matching the regex
    #[arg(short = 'x', long, value_name = "REGEX")]
    pub exclude: Option<String>,
    /// Collapse modules to a folder depth (a single digit) or to the first match of a regex
    #[arg(short = 'S', long, value_name = "REGEX-OR-DEPTH")]
    pub collapse: Option<String>,
    /// Known violations applied to, or taken off, the saved result
    #[command(flatten)]
    pub known: KnownArgs,
    /// Exit with the number of error violations
    #[arg(short = 'e', long)]
    pub exit_code: bool,
    /// With --exit-code: default (the count) or strict (10 + the count, so 2 and 3 are never a
    /// count)
    #[arg(long, value_enum, value_name = "MODE", default_value_t = ExitCodeMode::Default)]
    pub exit_code_mode: ExitCodeMode,
    /// Let a result read in source mode (--mode source) decide the exit code, or be written with
    /// --strict-schema, for a local script; without it such a result exits 2, since its edges
    /// are approximate. Never in CI (ADR-0011)
    #[arg(long)]
    pub allow_approximate_gate: bool,

    /// Prefix for links in the reports
    #[arg(short = 'p', long, value_name = "PREFIX")]
    pub prefix: Option<String>,
    /// Where the result came from (rulebearing or dependency-cruiser), or, for plantuml, what the
    /// diagram's nodes are (slices, types, namespaces or folders; wins over
    /// reporterOptions.plantuml.from)
    #[arg(long, value_name = "TOOL-OR-NODES")]
    pub from: Option<String>,
    /// json: strip every Rulebearing addition
    #[arg(long)]
    pub strict_schema: bool,
    /// agent: the most violations shown per rule
    #[arg(long, value_name = "N")]
    pub max_findings: Option<usize>,
    /// Colour terminal output
    #[arg(long, value_enum, default_value_t = ColorChoice::Auto)]
    pub color: ColorChoice,
}

#[cfg(test)]
mod tests {
    use super::*;
    use rb_config::{CompatMode, Config};

    #[test]
    fn liveness_follows_the_flags_then_the_root_file() {
        let native = Config {
            compat: CompatMode::Native,
            ..Config::default()
        };
        let cruiser = Config {
            compat: CompatMode::DependencyCruiser,
            ..Config::default()
        };
        let table = [
            (None, false, None, Liveness::Off),
            (Some(Liveness::Strict), false, None, Liveness::Off),
            (None, false, Some(&native), Liveness::Strict),
            (None, false, Some(&cruiser), Liveness::Warn),
            (None, true, Some(&native), Liveness::Off),
            (Some(Liveness::Warn), false, Some(&native), Liveness::Warn),
            (
                Some(Liveness::Strict),
                false,
                Some(&cruiser),
                Liveness::Strict,
            ),
            (Some(Liveness::Off), false, Some(&cruiser), Liveness::Off),
        ];
        for (flag, no_liveness, config, expected) in table {
            assert_eq!(
                Liveness::of(flag, no_liveness, config),
                expected,
                "{flag:?} {no_liveness} {:?}",
                config.map(|c| c.compat)
            );
        }
    }
}
