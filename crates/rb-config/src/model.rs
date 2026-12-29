//! The configuration model: one set of types that both front-ends load into.
//!
//! - Contract: [Wave 1 plan § 1.5](../../../docs/plans/implemented/0001-wave-1-typescript-parity.md#15-interfaces-and-contracts-frozen-by-this-wave)
//!   (the config model)
//! - Decision: [ADR-0005](../../../docs/adr/0005-native-config-superset-and-compat.md) (one model,
//!   two front-ends; every dependency-cruiser key legal at the same place)
//! - Source: [design § Dependency rules](../../../docs/artifacts/design.md#dependency-rules-the-whole-of-dependency-cruiser-1820),
//!   [design § Rule metadata](../../../docs/artifacts/design.md#rule-metadata-that-says-what-to-do),
//!   [coverage § Rules](../../../docs/artifacts/dependency-cruiser-18.2.0-coverage.md#rules)
//! - Requirements: [FR-CFG-01](../../../docs/prd.md#fr-cfg-01), [FR-CFG-07](../../../docs/prd.md#fr-cfg-07),
//!   [FR-RULE-01](../../../docs/prd.md#fr-rule-01)
//!
//! A rule is deserialised from dependency-cruiser's JSON shape, key for key, so a rule written for
//! dependency-cruiser and a rule in a native file are the same value. Every restriction is an
//! `Option` because dependency-cruiser's matchers ask whether a key is *present*
//! (`Object.hasOwn(rule.to, "circular")`), not whether it is truthy; `None` and `Some(false)` are
//! different rules. Defaults (`severity: warn`, `name: unnamed`, `scope: module`) are applied by
//! [`crate::normalize`], exactly where dependency-cruiser applies them.

use std::collections::BTreeMap;
use std::path::PathBuf;

use chrono::NaiveDate;
use rb_model::options::Patterns;
use rb_model::{
    DependencyType, DotnetOptions, JavaOptions, PythonOptions, Severity, TypeScriptOptions,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Which front-end read the configuration, and so which compatibility rules apply
/// ([ADR-0016](../../../docs/adr/0016-linear-time-regex-and-strict-compat.md)).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CompatMode {
    /// A `.dependency-cruiser.*` file: dependency-cruiser's semantics, native additions warned.
    #[default]
    DependencyCruiser,
    /// A `rulebearing.*` file.
    Native,
}

/// A loaded, validated and normalised configuration.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Config {
    /// `$schema`, as written.
    pub schema: Option<String>,
    /// The `extends` chain as written in the root file, before resolution.
    pub extends: Vec<String>,
    /// `defines`, native only.
    pub defines: BTreeMap<String, Define>,
    /// Per-language options.
    pub languages: Languages,
    /// Every option that is not per-language.
    pub options: Options,
    /// The rule families.
    pub rules: Rules,
    /// `options.knownViolations`, read path only in wave 1
    /// ([Wave 1 plan § 1.6](../../../docs/plans/implemented/0001-wave-1-typescript-parity.md#16-decisions-applied-and-decisions-to-make)).
    pub known_violations: Vec<KnownViolation>,
    /// Whether a known-violations list was given, empty or not: `summary.baselineSize` is
    /// written then, as upstream writes it for any `knownViolations` array.
    pub known_violations_given: bool,
    /// The front-end that read the root file.
    pub compat: CompatMode,
    /// The file the configuration came from, when it came from a file.
    pub origin: Option<PathBuf>,
    /// The canonical, dependency-cruiser-shaped JSON after `extends` and `defines`, before
    /// normalisation: what `summary.ruleSetUsed` and `config convert` start from.
    pub canonical: Map<String, Value>,
    /// Problems that did not stop loading.
    pub warnings: Vec<ConfigWarning>,
    /// Every file read to build the configuration, for the `attest` receipt.
    pub files: Vec<PathBuf>,
    /// Whether JavaScript was evaluated by Node (`--config-via-node`), recorded in `optionsUsed`.
    pub via_node: bool,
    /// `allowEmpty`, native only: the rules and ratchets named as allowed to match nothing,
    /// already applied to each rule's `meta.allow_empty`
    /// ([ADR-0032](../../../docs/adr/0032-liveness-follows-the-configuration-format.md)).
    pub allow_empty: Vec<String>,
    /// `telemetry`, native only and read from the root file alone: the opt-in for usage counts,
    /// off unless the file says otherwise
    /// ([ADR-0076](../../../docs/adr/0076-usage-counts-are-counted-and-printed-but-not-sent.md)).
    pub telemetry: Telemetry,
}

/// `telemetry`: whether this repository counts its own use of the tool. Both switches are off
/// unless written; nothing is ever sent in this release, so the counts stay on the machine
/// (ADR-0076).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Telemetry {
    /// Count the commands run and the rules that fire, per calendar month, under
    /// `.graph/usage/`; `rulebearing --usage-counts print` shows the counts. Sending them is not
    /// available in this release: nothing leaves the machine.
    #[serde(default)]
    pub enabled: bool,
    /// Count in a CI environment too (`CI` set and not `false` or `0`); without it a CI run
    /// counts nothing.
    #[serde(default)]
    pub ci_allowed: bool,
}

/// A problem found while loading that does not make the configuration invalid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigWarning {
    /// The rule concerned, when there is one.
    pub rule: Option<String>,
    /// What is wrong and what to do about it.
    pub message: String,
}

impl ConfigWarning {
    /// A warning about the configuration as a whole.
    pub fn general(message: impl Into<String>) -> Self {
        Self {
            rule: None,
            message: message.into(),
        }
    }

    /// A warning about one rule.
    pub fn about(rule: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            rule: Some(rule.into()),
            message: message.into(),
        }
    }
}

/// `languages`: what is per-language. Wave 1 reads TypeScript; the others are parsed so a file
/// written for wave 2 already loads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Languages {
    /// `languages.typescript`, merged with dependency-cruiser's flat option names.
    pub typescript: TypeScriptOptions,
    /// `languages.dotnet`.
    pub dotnet: Option<DotnetOptions>,
    /// `languages.python`.
    pub python: Option<PythonOptions>,
    /// `languages.java`.
    pub java: Option<JavaOptions>,
}

/// Every option that is not an extractor option: the filters applied after extraction, the
/// derivation switches, the reporter settings and the rest of dependency-cruiser's option set
/// ([coverage § Options](../../../docs/artifacts/dependency-cruiser-18.2.0-coverage.md#options)).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    /// `focus`: the modules to show with their neighbours.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<FilterOption>,
    /// `focusDepth`, the command-line form of `focus.depth`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus_depth: Option<Value>,
    /// `reaches`: the modules whose dependents to show.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reaches: Option<FilterOption>,
    /// `highlight`: the modules to mark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight: Option<FilterOption>,
    /// `collapse`: a pattern or a folder depth.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collapse: Option<Value>,
    /// Always derive `dependents[]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force_derive_dependents: Option<bool>,
    /// Skip derivations no rule reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_analysis_not_in_rules: Option<bool>,
    /// Compute instability metrics (wave 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metrics: Option<bool>,
    /// The link prefix reporters put before a path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    /// The link suffix reporters put after a path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suffix: Option<String>,
    /// `progress`: `{ type: none | cli-feedback | performance-log | ndjson }`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<Value>,
    /// `reporterOptions`, verbatim; each reporter reads its own key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reporter_options: Option<Value>,
    /// `cache`, normalised as dependency-cruiser normalises it ([`CacheSetting`]); `--cache`,
    /// `--cache-strategy` and `--no-cache` are laid over it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache: Option<CacheSetting>,
    /// `outputType`, when a config pins one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_type: Option<String>,
    /// `outputTo`, when a config pins one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_to: Option<String>,
    /// `baseline`: the default baseline mode and the severity of stale entries
    /// ([ADR-0080](../../../docs/adr/0080-gate-1-moves-to-dependency-cruiser-18-7-0.md)).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<BaselineOptions>,
    /// `ignoreKnown`: `false` keeps known violations at their rule's severity while still
    /// counting which entries are stale, as upstream's `softenKnownViolations` does. Absent means
    /// the known violations apply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ignore_known: Option<bool>,
    /// `affected`: `true` for the changes since `main`, a revision, or `false`. dependency-cruiser
    /// reads it from the command line only and ignores it in a configuration; a native
    /// configuration applies it as `--affected` would (`rb-cli`'s `affected` module). Never in
    /// `optionsUsed`, where dependency-cruiser does not share it either.
    #[serde(default, skip_serializing)]
    pub affected: Option<AffectedOption>,
    /// The `resolve` block of the webpack configuration, evaluated: from `--webpack-config-json`,
    /// or from `webpackConfig.fileName` in the sandbox ([`crate::webpack`]). The TypeScript
    /// extractor lays it over its resolver. Never read from or written to a file: `optionsUsed`
    /// reports `webpackConfig` as written, as upstream does.
    #[serde(skip)]
    pub webpack_config_json: Option<Value>,
}

/// `options.baseline`: how the baseline is updated, and what a stale entry weighs
/// ([ADR-0080](../../../docs/adr/0080-gate-1-moves-to-dependency-cruiser-18-7-0.md),
/// [ADR-0037](../../../docs/adr/0037-baseline-modes.md),
/// [FR-CFG-01](../../../docs/prd.md#fr-cfg-01)).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BaselineOptions {
    /// What a baseline holds after an update: the `baseline` reporter and the default of
    /// `rulebearing baseline --baseline-mode`. Default: `full`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<BaselineMode>,
    /// The severity of a stale baseline entry. `error` adds each one to
    /// `summary.advisedExitCode`. Default: `warn`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale_entries_severity: Option<Severity>,
}

/// `options.baseline.mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum BaselineMode {
    /// Every current violation.
    Full,
    /// The baseline less the entries no violation matches; never adds one.
    ShrinkOnly,
    /// The baseline's entries, unchanged in content.
    Format,
}

/// `options.cache` after normalisation: off (`false`, or `--no-cache`), or the folder, strategy
/// and compression ([coverage § Options](../../../docs/artifacts/dependency-cruiser-18.2.0-coverage.md#options)
/// row `cache`, [Wave 3, Step 1](../../../docs/plans/implemented/0003-wave-3-operations-surface-inner-loop.md#21-steps-for-sub-wave-3a-cache---affected-diff---exit-code-mode-strict)).
/// It serialises as dependency-cruiser's `optionsUsed.cache` does: `false`, or the object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheSetting {
    /// `cache: false` or `--no-cache`.
    Off,
    /// The cache is on.
    On(rb_model::CacheOptions),
}

impl CacheSetting {
    /// The options when the cache is on.
    pub fn options(&self) -> Option<&rb_model::CacheOptions> {
        match self {
            Self::Off => None,
            Self::On(options) => Some(options),
        }
    }

    /// The folder `cache: true` or `--cache` without a folder means: Rulebearing's for a native
    /// configuration, dependency-cruiser's for a dependency-cruiser one.
    pub fn default_folder(compat: CompatMode) -> &'static str {
        match compat {
            CompatMode::Native => rb_model::CacheOptions::DEFAULT_FOLDER,
            CompatMode::DependencyCruiser => rb_model::CacheOptions::DEPENDENCY_CRUISER_FOLDER,
        }
    }

    /// `normalizeCacheOptions`: `true` is the default folder, a string is the folder, an object
    /// has its missing `folder` and `strategy` filled in, `false` is off.
    ///
    /// # Errors
    /// A message naming what is wrong with any other value.
    pub fn normalise(value: &Value, compat: CompatMode) -> Result<Self, String> {
        let folder = Self::default_folder(compat);
        match value {
            Value::Bool(false) => Ok(Self::Off),
            Value::Bool(true) => Ok(Self::On(rb_model::CacheOptions::in_folder(folder))),
            Value::String(named) if !named.is_empty() => {
                Ok(Self::On(rb_model::CacheOptions::in_folder(named.clone())))
            }
            Value::Object(map) => {
                let mut filled = map.clone();
                filled
                    .entry("folder")
                    .or_insert_with(|| Value::String(folder.to_owned()));
                serde_json::from_value::<rb_model::CacheOptions>(Value::Object(filled))
                    .map(Self::On)
                    .map_err(|e| {
                        format!("{e}; use folder (a path), strategy (metadata or content) and compress (true or false)")
                    })
            }
            other => Err(format!(
                "{other} is not a cache setting; use true, false, a folder, or {{ folder, strategy, compress }}"
            )),
        }
    }
}

impl Serialize for CacheSetting {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Off => serializer.serialize_bool(false),
            Self::On(options) => options.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for CacheSetting {
    /// Reads the normalised forms only (`false`, or the object with its folder), as
    /// [`CacheSetting::normalise`] writes them.
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Written {
            Off(bool),
            On(rb_model::CacheOptions),
        }
        match Written::deserialize(deserializer)? {
            Written::Off(false) => Ok(Self::Off),
            Written::Off(true) => Err(serde::de::Error::custom(
                "cache: true must be normalised to a folder first",
            )),
            Written::On(options) => Ok(Self::On(options)),
        }
    }
}
/// `options.affected`, in dependency-cruiser's shape (`string | boolean`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum AffectedOption {
    /// `true`: the changes since `main`; `false`: off.
    Enabled(bool),
    /// The changes since this revision.
    Revision(String),
}

impl AffectedOption {
    /// The revision to compare with, or `None` when the option is off.
    pub fn revision(&self) -> Option<&str> {
        match self {
            Self::Enabled(true) => Some(DEFAULT_AFFECTED_REVISION),
            Self::Enabled(false) => None,
            Self::Revision(revision) => Some(revision),
        }
    }
}

/// The revision `--affected` compares with when given no value, as dependency-cruiser's
/// command line does.
pub const DEFAULT_AFFECTED_REVISION: &str = "main";

/// `focus`, `reaches`, `highlight`: the pattern form or the compound form.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FilterOption {
    /// The paths the filter matches, joined.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// `focus.depth`: how many steps of neighbours to show. Default 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<u32>,
}

/// The rule families.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rules {
    /// `rules.dependencies`, which is dependency-cruiser's rule set.
    pub dependencies: DependencyRules,
    /// `rules.ratchets`.
    pub ratchets: Vec<Ratchet>,
    /// `rules.layers`, already expanded into `dependencies.forbidden`; kept for `config expand`.
    pub layers: Vec<LayersShorthand>,
    /// `rules.independence`, already expanded into `dependencies.forbidden`.
    pub independence: Vec<IndependenceShorthand>,
    /// The `onion` entries.
    pub onion: Vec<OnionShorthand>,
    /// `rules.elements` ([`crate::elements`]).
    pub elements: Vec<crate::elements::ElementRule>,
    /// `rules.slices`.
    pub slices: Vec<crate::elements::SliceRule>,
    /// `rules.diagrams`.
    pub diagrams: Vec<crate::elements::DiagramRule>,
}

impl Rules {
    /// Every dependency rule in the order dependency-cruiser evaluates them, with its family.
    pub fn all_dependency_rules(&self) -> impl Iterator<Item = (Family, &Rule)> {
        self.dependencies
            .forbidden
            .iter()
            .map(|r| (Family::Forbidden, r))
            .chain(
                self.dependencies
                    .allowed
                    .iter()
                    .map(|r| (Family::Allowed, r)),
            )
            .chain(
                self.dependencies
                    .required
                    .iter()
                    .map(|r| (Family::Required, r)),
            )
    }
}

/// Which list a dependency rule came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    /// `forbidden[]`.
    Forbidden,
    /// `allowed[]`.
    Allowed,
    /// `required[]`.
    Required,
}

impl Family {
    /// The key under `rules.dependencies`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Forbidden => "forbidden",
            Self::Allowed => "allowed",
            Self::Required => "required",
        }
    }
}

/// dependency-cruiser's rule set: `forbidden`, `allowed` with `allowedSeverity`, `required`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DependencyRules {
    /// `forbidden[]`, normalised: `ignore` rules removed.
    pub forbidden: Vec<Rule>,
    /// `allowed[]`, normalised: every rule named `not-in-allowed`.
    pub allowed: Vec<Rule>,
    /// `allowedSeverity`, present when `allowed` is.
    pub allowed_severity: Option<Severity>,
    /// `required[]`, normalised.
    pub required: Vec<Rule>,
}

/// The metadata every rule of every family carries
/// ([design § Rule metadata](../../../docs/artifacts/design.md#rule-metadata-that-says-what-to-do)).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RuleMeta {
    /// The rule name. Default `unnamed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Why the rule exists; carries the decision token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    /// `error`, `warn`, `info` or `ignore`. Default `warn`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
    /// How soon its violations are read: `high`, `medium` (the default) or `low`. It orders
    /// output and never changes the exit code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<Priority>,
    /// The imperative to follow when the rule fires.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// Edges that must pass and edges that must fail; `rulebearing test` runs them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub examples: Option<Examples>,
    /// Who answers for the rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// The last day the rule applies; the run fails the day after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub expires: Option<NaiveDate>,
    /// The release the rule arrived in ([`crate::version`]); informational.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    /// The release the rule was deprecated in; the rule is still evaluated and still live
    /// ([ADR-0007](../../../docs/adr/0007-vacuous-rules-fail-by-default.md)).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deprecated: Option<String>,
    /// The rule that takes over from this one; `config lint` checks it exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced_by: Option<String>,
    /// Opt out of liveness ([ADR-0007](../../../docs/adr/0007-vacuous-rules-fail-by-default.md)).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_empty: bool,
}

impl RuleMeta {
    /// The name, with dependency-cruiser's default.
    pub fn name(&self) -> &str {
        self.name.as_deref().unwrap_or("unnamed")
    }

    /// The severity, with dependency-cruiser's default.
    pub fn severity(&self) -> Severity {
        self.severity.unwrap_or(Severity::Warn)
    }
}

/// `ArchUnit`'s `Priority`: how soon a rule's violations are read. The `agent` reporter orders
/// rules by it after their fix cost, `err` and `err-long` print the higher nearest the summary; it
/// never changes a severity or the exit code
/// ([ADR-0043](../../../docs/adr/0043-archunit-vocabulary-in-the-graph-and-the-rules.md)).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum Priority {
    /// First.
    High,
    /// What a rule without a priority has.
    Medium,
    /// Last.
    Low,
}

impl Priority {
    /// The value, as written.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
        }
    }
}

/// `examples`: `"from -> to"` strings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Examples {
    /// Edges the rule must allow.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed: Vec<String>,
    /// Edges the rule must flag.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forbidden: Vec<String>,
}

/// `scope`: module, folder, or (an addition) project.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    /// The default: the rule compares modules.
    #[default]
    Module,
    /// The rule compares folders.
    Folder,
    /// The rule compares projects: the `.csproj` or package each module belongs to, aggregated
    /// as folders are ([ADR-0066](../../../docs/adr/0066-project-scope-and-the-project-layer.md)).
    /// A native configuration's addition.
    Project,
}

/// One dependency rule, in dependency-cruiser's shape plus the native metadata.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    /// Name, comment, severity and the native metadata.
    #[serde(flatten)]
    pub meta: RuleMeta,
    /// `module`, `folder` or `project`. Default `module`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<Scope>,
    /// The selecting side of a dependency rule.
    #[serde(default)]
    pub from: FromRestriction,
    /// The target side.
    #[serde(default)]
    pub to: ToRestriction,
    /// The module restriction of a dependents or required rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<ModuleRestriction>,
    /// Rulebearing addition, native configurations only
    /// ([ADR-0038](../../../docs/adr/0038-a-rule-narrows-the-graph-it-sees.md)). What to take out
    /// of the graph before this rule is evaluated: its direct edges and every chain it follows
    /// see the rest. On `forbidden` rules only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graph: Option<GraphFilter>,
}

/// `graph` on a rule: the edges and modules taken out of the graph the rule sees
/// ([ADR-0038](../../../docs/adr/0038-a-rule-narrows-the-graph-it-sees.md)).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GraphFilter {
    /// Edges removed, each `{ from, to }`: an edge whose importer's path matches `from` and whose
    /// resolved target matches `to` (a side left out matches every edge). An entry that matches
    /// no edge of the graph makes the rule vacuous unless the rule has `allowEmpty`:
    /// import-linter's unmatched-ignore alerting.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ignore: Vec<IgnoredEdges>,
    /// Every edge carrying any of these dependency types is removed (`[type-only]`: imports under
    /// `if TYPE_CHECKING:`). Unlike `to.dependencyTypesNot`, this cuts chains too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependency_types_not: Option<Vec<DependencyType>>,
    /// Modules whose path matches lose every edge from or to them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modules_not: Option<Patterns>,
    /// On a reachability rule, a chain continues only from a module whose path matches; the
    /// chain's start and end need not match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chains_through: Option<Patterns>,
    /// Imports led to another module, each `{ to, into }`: an edge whose resolved target matches
    /// `to` leads to the module `into` in the rule's graph, before the other keys apply, and an
    /// edge a redirect leads back to its importer is removed. grimp's attribution of an import of
    /// a module it does not walk to the root package that holds it
    /// ([ADR-0051](../../../docs/adr/0051-a-rule-redirects-the-imports-it-sees.md)).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub redirect: Vec<RedirectedImports>,
    /// Package identifiers (`com.shop..`): only an edge whose two ends are in a package one of
    /// them names remains. On direct rules only
    /// ([ADR-0087](../../../docs/adr/0087-layers-by-name-and-a-graph-narrowed-by-type.md)).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub packages: Option<Patterns>,
    /// Dependencies between types that do not count, each `{ from, to }`, patterns over full
    /// names: an edge is removed when every type dependency behind it is one of them. An entry
    /// that matches no dependency makes the rule vacuous, as an `ignore` entry does. On direct
    /// rules only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ignore_types: Vec<IgnoredEdges>,
}

impl GraphFilter {
    /// Whether nothing is written.
    pub fn is_empty(&self) -> bool {
        self.ignore.is_empty()
            && self.dependency_types_not.is_none()
            && self.modules_not.is_none()
            && self.chains_through.is_none()
            && self.redirect.is_empty()
            && self.packages.is_none()
            && self.ignore_types.is_empty()
    }

    /// Whether a key is written that reads the types behind an edge, which only a direct rule
    /// can ask.
    pub fn reads_types(&self) -> bool {
        self.packages.is_some() || !self.ignore_types.is_empty()
    }
}

/// One `graph.redirect` entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RedirectedImports {
    /// Paths the edge's resolved target must match.
    pub to: Patterns,
    /// The module path the edge leads to instead, as the document writes `source`.
    pub into: String,
}

/// One `graph.ignore` entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IgnoredEdges {
    /// Paths the importing module must match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Patterns>,
    /// Paths (or, for a module outside the repository, names) the edge's resolved target must
    /// match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Patterns>,
}

impl Rule {
    /// The name, with the default applied.
    pub fn name(&self) -> &str {
        self.meta.name()
    }

    /// The severity, with the default applied.
    pub fn severity(&self) -> Severity {
        self.meta.severity()
    }

    /// Whether the rule is about modules rather than edges: an orphan, reachability or
    /// dependents rule (dependency-cruiser's `isModuleOnlyRule`).
    pub fn is_module_only(&self) -> bool {
        self.from.orphan.is_some() || self.to.reachable.is_some() || self.module.is_some()
    }

    /// Whether the rule compares folders.
    pub fn is_folder_scope(&self) -> bool {
        self.scope == Some(Scope::Folder)
    }

    /// Whether the rule compares projects.
    pub fn is_project_scope(&self) -> bool {
        self.scope == Some(Scope::Project)
    }
}

/// One vocabulary value or a list of them, as `dependencyTypes` is written: `dotnet` or
/// `[inherits, implements]`. A value outside the vocabulary is a configuration error naming it,
/// never a restriction that quietly matches nothing; so is an empty list, which would match
/// nothing (`language: []`) or everything (`dependencyKindNot: []`). Only the Rulebearing
/// additions use this type; dependency-cruiser's own lists keep their upstream shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OneOrMany<T>(pub Vec<T>);

impl<T> OneOrMany<T> {
    /// The values, in the order written.
    pub fn as_slice(&self) -> &[T] {
        &self.0
    }
}

impl<T: Serialize> Serialize for OneOrMany<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.0.as_slice() {
            [one] => one.serialize(serializer),
            many => many.serialize(serializer),
        }
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for OneOrMany<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // Buffered as JSON so a wrong value reports the vocabulary's own message ("`x` is not a
        // valid language") rather than an untagged enum's.
        match Value::deserialize(deserializer)? {
            Value::Array(items) if items.is_empty() => Err(serde::de::Error::custom(
                "an empty list matches nothing (or, negated, everything); name at least one value or leave the key out",
            )),
            Value::Array(items) => items
                .into_iter()
                .map(|item| T::deserialize(item).map_err(serde::de::Error::custom))
                .collect::<Result<Vec<T>, D::Error>>()
                .map(Self),
            one => T::deserialize(one)
                .map(|value| Self(vec![value]))
                .map_err(serde::de::Error::custom),
        }
    }
}

impl<T: JsonSchema> JsonSchema for OneOrMany<T> {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        format!("OneOrMany_{}", T::schema_name()).into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        let one = generator.subschema_for::<T>();
        schemars::json_schema!({
            "anyOf": [one.clone(), { "type": "array", "minItems": 1, "items": one }]
        })
    }
}

/// The cross-language keys a dependency rule's `from` and `to` carry in a native configuration
/// ([design § Dependency rules](../../../docs/artifacts/design.md#dependency-rules-the-whole-of-dependency-cruiser-1820),
/// "Cross-language additions"). Each reads a module addition the extractors record: `language`,
/// `namespaces[]`, `project`, and the assembly of the types the code layer places in the file.
/// A module that does not carry the property matches neither the key nor its `Not` form, as
/// dependency-cruiser's `licenseNot` needs a licence. A `.dependency-cruiser.*` file never sees
/// them: the loader refuses them there (exit 3).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrossLanguageKeys {
    /// Rulebearing addition, native configurations only. The languages the module must be in
    /// (`typescript`, `javascript`, `dotnet`, `python`), one or a list; compared with the
    /// module's `language`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<OneOrMany<rb_model::Language>>,
    /// Rulebearing addition, native configurations only. Patterns, any of which one of the
    /// module's `namespaces[]` must match (.NET namespaces; Python dotted module names).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<Patterns>,
    /// Rulebearing addition, native configurations only. Patterns none of the module's
    /// `namespaces[]` may match; a module without `namespaces` does not match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace_not: Option<Patterns>,
    /// Rulebearing addition, native configurations only. Patterns the module's `project` must
    /// match: the `.csproj` (or loaded assembly) path for .NET, the top-level package for Python.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<Patterns>,
    /// Rulebearing addition, native configurations only. Patterns the module's `project` must
    /// not match; a module without `project` does not match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_not: Option<Patterns>,
    /// Rulebearing addition, native configurations only. Patterns the .NET assembly name must
    /// match (`CleanArchitecture.Web`, not the file name): the `assembly` of the types the code
    /// layer declares in the module's file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assembly: Option<Patterns>,
    /// Rulebearing addition, native configurations only. Patterns the assembly name must not
    /// match; a module the code layer places no type in does not match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assembly_not: Option<Patterns>,
}

impl CrossLanguageKeys {
    /// The keys written, in their configuration spelling.
    pub fn written(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        for (key, present) in [
            ("language", self.language.is_some()),
            ("namespace", self.namespace.is_some()),
            ("namespaceNot", self.namespace_not.is_some()),
            ("project", self.project.is_some()),
            ("projectNot", self.project_not.is_some()),
            ("assembly", self.assembly.is_some()),
            ("assemblyNot", self.assembly_not.is_some()),
        ] {
            if present {
                out.push(key);
            }
        }
        out
    }

    /// The pattern keys with their configuration spelling, for compilation and normalisation.
    pub fn patterns_mut(&mut self) -> [(&'static str, &mut Option<Patterns>); 6] {
        [
            ("namespace", &mut self.namespace),
            ("namespaceNot", &mut self.namespace_not),
            ("project", &mut self.project),
            ("projectNot", &mut self.project_not),
            ("assembly", &mut self.assembly),
            ("assemblyNot", &mut self.assembly_not),
        ]
    }

    /// The pattern keys with their configuration spelling.
    pub fn patterns(&self) -> [(&'static str, Option<&Patterns>); 6] {
        [
            ("namespace", self.namespace.as_ref()),
            ("namespaceNot", self.namespace_not.as_ref()),
            ("project", self.project.as_ref()),
            ("projectNot", self.project_not.as_ref()),
            ("assembly", self.assembly.as_ref()),
            ("assemblyNot", self.assembly_not.as_ref()),
        ]
    }

    /// Whether the side can only match modules of `language`: its `language` names that one
    /// language and nothing else.
    pub fn only(&self, language: rb_model::Language) -> bool {
        self.language.as_ref().is_some_and(|l| {
            !l.as_slice().is_empty() && l.as_slice().iter().all(|x| *x == language)
        })
    }
}

/// `from`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FromRestriction {
    /// Paths the source must match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<Patterns>,
    /// Paths the source must not match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_not: Option<Patterns>,
    /// Match modules with no edges in or out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orphan: Option<bool>,
    /// The cross-language keys, native configurations only.
    #[serde(flatten)]
    pub cross: CrossLanguageKeys,
}

/// `to`: every restriction dependency-cruiser 18.2.0 defines.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ToRestriction {
    /// Paths the target must match; `$0` to `$9` substitute captures from `from.path`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<Patterns>,
    /// Paths the target must not match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_not: Option<Patterns>,
    /// Match unresolvable targets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub could_not_resolve: Option<bool>,
    /// Match edges on a cycle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub circular: Option<bool>,
    /// Match `import()` edges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamic: Option<bool>,
    /// Match edges formed by an exotic require.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exotically_required: Option<bool>,
    /// The exotic require names to match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exotic_require: Option<Patterns>,
    /// The exotic require names not to match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exotic_require_not: Option<Patterns>,
    /// Match edges that disappear after compilation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_compilation_only: Option<bool>,
    /// Dependency types, any of which matches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependency_types: Option<Vec<DependencyType>>,
    /// Dependency types, none of which may be present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependency_types_not: Option<Vec<DependencyType>>,
    /// Match edges whose target is depended on in more than one way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more_than_one_dependency_type: Option<bool>,
    /// Licences to match (wave 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<Patterns>,
    /// Licences not to match (wave 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license_not: Option<Patterns>,
    /// Cycle members, some of which match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<ViaRestriction>,
    /// Cycle members, all of which match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via_only: Option<ViaRestriction>,
    /// Shorthand for `viaOnly.pathNot`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via_not: Option<Patterns>,
    /// Shorthand for `via.pathNot`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via_some_not: Option<Patterns>,
    /// Match targets more unstable than the source (needs `metrics`, wave 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more_unstable: Option<bool>,
    /// Match targets in a folder above the source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ancestor: Option<bool>,
    /// Reachability: match modules the `from` modules reach (or do not reach).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reachable: Option<bool>,
    /// Rulebearing addition, native configurations only. The kinds of reference, any of which
    /// the edge's `dependencyKind` must be (`import`, `inherits`, `implements`, `field`,
    /// `signature`, `body`, `attribute`, `generic-argument`, `typeof`, `call`), one or a list.
    /// A property of the edge, so it sits on `to` only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependency_kind: Option<OneOrMany<rb_model::DependencyKind>>,
    /// Rulebearing addition, native configurations only. The kinds of reference the edge's
    /// `dependencyKind` may not be; an edge without `dependencyKind` does not match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependency_kind_not: Option<OneOrMany<rb_model::DependencyKind>>,
    /// The cross-language keys over the target module, native configurations only.
    #[serde(flatten)]
    pub cross: CrossLanguageKeys,
}

impl ToRestriction {
    /// The Rulebearing additions written on `to`, in their configuration spelling.
    pub fn additions(&self) -> Vec<&'static str> {
        let mut out = self.cross.written();
        if self.dependency_kind.is_some() {
            out.push("dependencyKind");
        }
        if self.dependency_kind_not.is_some() {
            out.push("dependencyKindNot");
        }
        out
    }
}

/// `via` and `viaOnly`: the pattern form or the object form.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(from = "ViaForm", into = "ViaForm")]
pub struct ViaRestriction {
    /// Cycle members to match.
    pub path: Option<Patterns>,
    /// Cycle members not to match.
    pub path_not: Option<Patterns>,
    /// Dependency types a step must have.
    pub dependency_types: Option<Vec<DependencyType>>,
    /// Dependency types a step must not have.
    pub dependency_types_not: Option<Vec<DependencyType>>,
}

/// The two ways `via` is written.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ViaForm {
    /// `via: "pattern"` or `via: ["a", "b"]`.
    Patterns(Patterns),
    /// `via: { path, pathNot, dependencyTypes, dependencyTypesNot }`.
    Object(ViaObject),
}

/// The object form of `via`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ViaObject {
    /// Cycle members to match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<Patterns>,
    /// Cycle members not to match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_not: Option<Patterns>,
    /// Dependency types a step must have.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependency_types: Option<Vec<DependencyType>>,
    /// Dependency types a step must not have.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependency_types_not: Option<Vec<DependencyType>>,
}

impl From<ViaForm> for ViaRestriction {
    fn from(form: ViaForm) -> Self {
        match form {
            ViaForm::Patterns(path) => Self {
                path: Some(path),
                ..Self::default()
            },
            ViaForm::Object(object) => Self {
                path: object.path,
                path_not: object.path_not,
                dependency_types: object.dependency_types,
                dependency_types_not: object.dependency_types_not,
            },
        }
    }
}

impl From<ViaRestriction> for ViaForm {
    fn from(via: ViaRestriction) -> Self {
        Self::Object(ViaObject {
            path: via.path,
            path_not: via.path_not,
            dependency_types: via.dependency_types,
            dependency_types_not: via.dependency_types_not,
        })
    }
}

/// `module`: the restriction of a dependents rule or a required rule.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ModuleRestriction {
    /// Modules to match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<Patterns>,
    /// Modules not to match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_not: Option<Patterns>,
    /// Match modules with fewer matching dependents than this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number_of_dependents_less_than: Option<u64>,
    /// Match modules with more matching dependents than this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number_of_dependents_more_than: Option<u64>,
}

/// `rules.ratchets[]`: a count of direct edges that may only fall
/// ([FR-RULE-06](../../../docs/prd.md#fr-rule-06)).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Ratchet {
    /// The ratchet name.
    pub name: String,
    /// Why it exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    /// The imperative to follow when the count rises.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// Sources to count from.
    pub from: FromRestriction,
    /// Targets to count to; `$1` substitutes from `from.path`.
    pub to: ToRestriction,
    /// The budget file, `{ "ceiling": n }`.
    pub budget: String,
    /// Who answers for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// The release it arrived in ([`crate::version`]); informational.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    /// The release it was deprecated in; it is still evaluated
    /// ([ADR-0007](../../../docs/adr/0007-vacuous-rules-fail-by-default.md)).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deprecated: Option<String>,
    /// The rule, shorthand or ratchet that takes over; `config lint` checks it exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced_by: Option<String>,
}

/// `rules.layers[]`: one `forbidden` rule per lower-to-higher pair of a list of paths
/// ([design § Shorthands](../../../docs/artifacts/design.md#shorthands)), or per pair of named
/// layers that may not depend on each other
/// ([ADR-0087](../../../docs/adr/0087-layers-by-name-and-a-graph-narrowed-by-type.md)).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LayersShorthand {
    /// The rule name. A list of paths expands to `<name>:<lower>-to-<higher>`, named layers to
    /// `<name>:<layer>-accessed-by-<other>` and `<name>:<layer>-accesses-<other>`.
    pub name: String,
    /// Why the layering exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    /// The fix shared by every expanded rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// Severity of every expanded rule. Default `error`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
    /// Either path patterns from the highest layer to the lowest, where a lower layer may not
    /// depend on a higher one; or named layers, each with what may access it and what it may
    /// access.
    pub layers: Vec<LayerEntry>,
    /// The language or languages whose code is judged; copied to `from.language` or
    /// `select.language` of every expanded rule. A layer given by package needs it in a repository
    /// that also holds a language without packages, as a hand-written rule needs `from.language`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<OneOrMany<rb_model::Language>>,
    /// Named layers only: which dependencies count. Default `layers`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub considering: Option<Considering>,
    /// Named layers only: dependencies left out, each `{ from, to }`, patterns over the full
    /// names of types, or over paths when every layer is given by `path`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ignore_dependency: Vec<IgnoredEdges>,
    /// Named layers only: every type (every module, when the layers are given by `path`) must be
    /// in a layer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub complete: bool,
    /// The packages, as package identifiers (`..config..`), or the paths that `complete` leaves
    /// out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub complete_ignoring: Option<Patterns>,
    /// Opt out of liveness for every expanded rule.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_empty: bool,
    /// What each expanded rule takes out of its graph, copied to every one
    /// ([ADR-0038](../../../docs/adr/0038-a-rule-narrows-the-graph-it-sees.md)).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graph: Option<GraphFilter>,
    /// How soon its violations are read: `high`, `medium` (the default) or `low`. It orders
    /// output and never changes the exit code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<Priority>,
    /// The release it arrived in ([`crate::version`]); informational.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    /// The release it was deprecated in; it is still evaluated
    /// ([ADR-0007](../../../docs/adr/0007-vacuous-rules-fail-by-default.md)).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deprecated: Option<String>,
    /// The rule, shorthand or ratchet that takes over; `config lint` checks it exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced_by: Option<String>,
}

/// One entry of `layers`: a path pattern or a named layer. One list holds one form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum LayerEntry {
    /// A path pattern, its place in the list being its rank.
    Path(String),
    /// A named layer.
    Named(Box<NamedLayer>),
}

/// A layer by name, as `ArchUnit`'s `layeredArchitecture()` defines one. It is given by exactly
/// one of `package`, `packages` and `path`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NamedLayer {
    /// The name the other layers and the expanded rules use.
    pub name: String,
    /// Package identifiers: `com.shop.web..` is that package and every one below it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<Patterns>,
    /// Regular expressions over the package or namespace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub packages: Option<Patterns>,
    /// Regular expressions over the module's path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<Patterns>,
    /// The layer may be empty; otherwise a layer that selects nothing makes the run fail.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub optional: bool,
    /// Only these layers, and the layer itself, may depend on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub may_only_be_accessed_by_layers: Option<Vec<String>>,
    /// Nothing but the layer itself may depend on it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub may_not_be_accessed_by_any_layer: bool,
    /// It may depend on these layers and itself only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub may_only_access_layers: Option<Vec<String>>,
    /// It may depend on nothing but itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub may_not_access_any_layer: bool,
}

/// Which dependencies a layering judges.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Considering {
    /// Every dependency, those from and to code in no layer and to libraries included.
    All,
    /// Those between two of the layers.
    Layers,
    /// Those whose two ends are in packages these package identifiers name.
    Packages(Patterns),
}

/// What is in a ring of an onion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Ring {
    /// Package identifiers.
    Package(RingPackages),
    /// Regular expressions over the package or namespace.
    Packages(Patterns),
}

/// `{ package: com.shop.domain.. }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RingPackages {
    /// Package identifiers: `com.shop.domain..` is that package and every one below it.
    pub package: Patterns,
}

/// `rules.onion[]`: an onion architecture, as `ArchUnit`'s `onionArchitecture()` defines one.
/// The domain models depend on nothing, the domain services on the models, the application
/// services on both, and an adapter on all three but on no other adapter
/// ([ADR-0087](../../../docs/adr/0087-layers-by-name-and-a-graph-narrowed-by-type.md)).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OnionShorthand {
    /// The rule name; the expanded rules are named as those of named `layers` are, with the
    /// layers `domainModels`, `domainServices`, `applicationServices` and `adapter-<name>`.
    pub name: String,
    /// Why the layering exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    /// The fix shared by every expanded rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// Severity of every expanded rule. Default `error`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
    /// The domain models: regular expressions over the package or namespace, or
    /// `{ package: … }` with package identifiers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain_models: Option<Ring>,
    /// The same for the domain services.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain_services: Option<Ring>,
    /// The same for the application services.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub application_services: Option<Ring>,
    /// The same for each adapter, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub adapters: BTreeMap<String, Ring>,
    /// The language or languages whose code is judged, as for `layers`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<OneOrMany<rb_model::Language>>,
    /// Every ring may be empty.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub optional: bool,
    /// Which dependencies count. Default `all`, as in `ArchUnit`: code in no ring may depend on
    /// no ring.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub considering: Option<Considering>,
    /// Dependencies left out, each `{ from, to }`, patterns over the full names of types.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ignore_dependency: Vec<IgnoredEdges>,
    /// Every type must be in a ring.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub complete: bool,
    /// The packages, as package identifiers, that `complete` leaves out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub complete_ignoring: Option<Patterns>,
    /// How soon its violations are read: `high`, `medium` (the default) or `low`. It orders
    /// output and never changes the exit code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<Priority>,
    /// The release it arrived in ([`crate::version`]); informational.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    /// The release it was deprecated in; it is still evaluated
    /// ([ADR-0007](../../../docs/adr/0007-vacuous-rules-fail-by-default.md)).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deprecated: Option<String>,
    /// The rule, shorthand or ratchet that takes over; `config lint` checks it exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced_by: Option<String>,
}

/// `rules.independence[]`: one `$1` fence
/// ([design § Shorthands](../../../docs/artifacts/design.md#shorthands)).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IndependenceShorthand {
    /// The rule name.
    pub name: String,
    /// Why the modules are independent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    /// The fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// Severity. Default `error`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
    /// A path pattern with exactly one capturing group naming the module, for example
    /// `^apps/web/src/features/([^/]+)/`.
    pub pattern: String,
    /// Opt out of liveness.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_empty: bool,
    /// What the expanded rule takes out of its graph
    /// ([ADR-0038](../../../docs/adr/0038-a-rule-narrows-the-graph-it-sees.md)).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graph: Option<GraphFilter>,
    /// How soon its violations are read: `high`, `medium` (the default) or `low`. It orders
    /// output and never changes the exit code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<Priority>,
    /// The release it arrived in ([`crate::version`]); informational.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    /// The release it was deprecated in; it is still evaluated
    /// ([ADR-0007](../../../docs/adr/0007-vacuous-rules-fail-by-default.md)).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deprecated: Option<String>,
    /// The rule, shorthand or ratchet that takes over; `config lint` checks it exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced_by: Option<String>,
}

/// `defines.<name>`: a value read from a JSON file
/// ([FR-CFG-04](../../../docs/prd.md#fr-cfg-04)).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Define {
    /// The JSON file, relative to the configuration file.
    pub from_json: String,
    /// A path expression: keys, `[*]`, `[n]`, separated by dots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub select: Option<String>,
    /// Joins an array of strings. Default `|`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join_with: Option<String>,
}

/// One `knownViolations` entry: dependency-cruiser's shape, or a Rulebearing id with lifecycle
/// fields.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct KnownViolation {
    /// The stable id, when Rulebearing wrote the entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The violating module.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// The module depended on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// The rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<KnownRule>,
    /// The cycle, for a cycle violation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cycle: Option<Vec<Value>>,
    /// The via chain, for a reachability violation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<Vec<Value>>,
    /// The last day the exception applies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub expires: Option<NaiveDate>,
    /// Who answers for the exception.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// Why the exception stands, and what removes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Every other key, kept so an entry dependency-cruiser wrote round-trips.
    #[serde(flatten)]
    #[schemars(skip)]
    pub extra: BTreeMap<String, Value>,
}

/// The rule of a `knownViolations` entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct KnownRule {
    /// The rule name.
    pub name: String,
    /// The severity it had.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cache_form_normalises_as_dependency_cruiser_does() {
        use rb_model::{CacheOptions, CacheStrategy};
        let native = CompatMode::Native;
        let cruiser = CompatMode::DependencyCruiser;
        let table = [
            (
                serde_json::json!(true),
                native,
                Ok(CacheSetting::On(CacheOptions::in_folder(".graph/cache"))),
            ),
            (
                serde_json::json!(true),
                cruiser,
                Ok(CacheSetting::On(CacheOptions::in_folder(
                    "node_modules/.cache/dependency-cruiser",
                ))),
            ),
            (serde_json::json!(false), native, Ok(CacheSetting::Off)),
            (
                serde_json::json!("tmp/c"),
                cruiser,
                Ok(CacheSetting::On(CacheOptions::in_folder("tmp/c"))),
            ),
            (
                serde_json::json!({ "strategy": "content", "compress": true }),
                native,
                Ok(CacheSetting::On(CacheOptions {
                    folder: ".graph/cache".into(),
                    strategy: CacheStrategy::Content,
                    compress: Some(true),
                })),
            ),
            (
                serde_json::json!({ "folder": "f" }),
                cruiser,
                Ok(CacheSetting::On(CacheOptions::in_folder("f"))),
            ),
        ];
        for (value, compat, expected) in table {
            assert_eq!(CacheSetting::normalise(&value, compat), expected, "{value}");
        }
        for wrong in [
            serde_json::json!(3),
            serde_json::json!(""),
            serde_json::json!(null),
            serde_json::json!(["a"]),
            serde_json::json!({ "strategy": "fastest" }),
            serde_json::json!({ "folder": "f", "size": 1 }),
        ] {
            let error = CacheSetting::normalise(&wrong, native);
            assert!(error.is_err(), "{wrong}");
        }
        assert!(
            CacheSetting::normalise(&serde_json::json!({ "strategy": 1 }), native)
                .is_err_and(|e| e.contains("metadata or content"))
        );
    }

    #[test]
    fn a_cache_setting_serialises_as_options_used_records_it() -> Result<(), serde_json::Error> {
        let on = CacheSetting::On(rb_model::CacheOptions::in_folder("x"));
        assert_eq!(
            serde_json::to_string(&on)?,
            r#"{"folder":"x","strategy":"metadata"}"#
        );
        assert_eq!(serde_json::to_string(&CacheSetting::Off)?, "false");
        assert_eq!(
            serde_json::from_str::<CacheSetting>("false")?,
            CacheSetting::Off
        );
        assert_eq!(
            serde_json::from_str::<CacheSetting>(r#"{"folder":"x"}"#)?,
            on
        );
        assert!(serde_json::from_str::<CacheSetting>("true").is_err());
        assert_eq!(on.options().map(|o| o.folder.as_str()), Some("x"));
        assert_eq!(CacheSetting::Off.options(), None);
        Ok(())
    }

    #[test]
    fn affected_takes_dependency_cruisers_string_or_boolean() {
        for (text, option, revision) in [
            ("true", AffectedOption::Enabled(true), Some("main")),
            ("false", AffectedOption::Enabled(false), None),
            (
                r#""origin/dev""#,
                AffectedOption::Revision("origin/dev".into()),
                Some("origin/dev"),
            ),
        ] {
            let parsed: Option<AffectedOption> = serde_json::from_str(text).ok();
            assert_eq!(parsed.as_ref(), Some(&option), "{text}");
            assert_eq!(option.revision(), revision, "{text}");
        }
        assert!(serde_json::from_str::<AffectedOption>("3").is_err());
        let options: Options = serde_json::from_str(r#"{"affected":"HEAD"}"#).unwrap_or_default();
        assert_eq!(
            options.affected,
            Some(AffectedOption::Revision("HEAD".into()))
        );
        let written = serde_json::to_value(&options).unwrap_or_default();
        assert!(
            written.get("affected").is_none(),
            "never reaches optionsUsed: {written}"
        );
    }

    #[test]
    fn a_dependency_cruiser_rule_deserialises_key_for_key() {
        let rule: Rule = serde_json::from_str(
            r#"{"name":"no-cross","severity":"error","comment":"c adr:0003",
                "from":{"path":"^apps/([^/]+)/"},
                "to":{"path":"^apps/([^/]+)/","pathNot":["^apps/$1/","^x"],"circular":false,
                      "dependencyTypesNot":["type-only"],"via":"^a","viaOnly":{"pathNot":"b"}}}"#,
        )
        .unwrap_or_default();
        assert_eq!(rule.name(), "no-cross");
        assert_eq!(rule.severity(), Severity::Error);
        assert_eq!(rule.to.circular, Some(false));
        assert_eq!(
            rule.to.path_not.as_ref().map(Patterns::joined).as_deref(),
            Some("^apps/$1/|^x")
        );
        assert_eq!(
            rule.to.via.as_ref().and_then(|v| v.path.as_ref()),
            Some(&Patterns::One("^a".into()))
        );
        assert_eq!(
            rule.to.via_only.as_ref().and_then(|v| v.path_not.as_ref()),
            Some(&Patterns::One("b".into()))
        );
        assert_eq!(
            rule.to.dependency_types_not,
            Some(vec![DependencyType::TypeOnly])
        );
        assert!(!rule.is_module_only());
        assert!(!rule.is_folder_scope());
    }

    #[test]
    fn defaults_are_dependency_cruisers() {
        let rule = Rule::default();
        assert_eq!(rule.name(), "unnamed");
        assert_eq!(rule.severity(), Severity::Warn);
    }

    #[test]
    fn module_only_and_folder_scope_are_classified() {
        let orphan: Rule =
            serde_json::from_str(r#"{"from":{"orphan":true},"to":{}}"#).unwrap_or_default();
        assert!(orphan.is_module_only());
        let reach: Rule =
            serde_json::from_str(r#"{"from":{},"to":{"reachable":false}}"#).unwrap_or_default();
        assert!(reach.is_module_only());
        let dependents: Rule =
            serde_json::from_str(r#"{"from":{},"module":{"numberOfDependentsLessThan":2}}"#)
                .unwrap_or_default();
        assert!(dependents.is_module_only());
        let folder: Rule =
            serde_json::from_str(r#"{"scope":"folder","from":{},"to":{"circular":true}}"#)
                .unwrap_or_default();
        assert!(folder.is_folder_scope());
    }

    #[test]
    fn native_metadata_round_trips() {
        let text = r#"{"name":"r","fix":"do x","owner":"@me","expires":"2026-12-31","allowEmpty":true,"examples":{"allowed":["a -> b"]},"from":{},"to":{}}"#;
        let rule: Rule = serde_json::from_str(text).unwrap_or_default();
        assert_eq!(rule.meta.fix.as_deref(), Some("do x"));
        assert!(rule.meta.allow_empty);
        assert_eq!(rule.meta.expires, NaiveDate::from_ymd_opt(2026, 12, 31));
        let back = serde_json::to_value(&rule).unwrap_or_default();
        assert_eq!(back["expires"], "2026-12-31");
        assert_eq!(back["examples"]["allowed"][0], "a -> b");
    }

    #[test]
    fn lifecycle_fields_round_trip() {
        let text = r#"{"name":"r","since":"1.2.0","deprecated":"2.0.0","replacedBy":"s","from":{},"to":{}}"#;
        let rule: Rule = serde_json::from_str(text).unwrap_or_default();
        assert_eq!(rule.meta.since.as_deref(), Some("1.2.0"));
        assert_eq!(rule.meta.deprecated.as_deref(), Some("2.0.0"));
        assert_eq!(rule.meta.replaced_by.as_deref(), Some("s"));
        let back = serde_json::to_value(&rule).unwrap_or_default();
        assert_eq!(back["since"], "1.2.0");
        assert_eq!(back["deprecated"], "2.0.0");
        assert_eq!(back["replacedBy"], "s");
        let plain = serde_json::to_value(Rule::default()).unwrap_or_default();
        for key in ["since", "deprecated", "replacedBy"] {
            assert!(plain.get(key).is_none(), "{key} is left out when absent");
        }
    }

    #[test]
    fn families_iterate_in_evaluation_order() {
        let mut rules = Rules::default();
        rules.dependencies.required.push(Rule::default());
        rules.dependencies.forbidden.push(Rule::default());
        rules.dependencies.allowed.push(Rule::default());
        let order: Vec<Family> = rules.all_dependency_rules().map(|(f, _)| f).collect();
        assert_eq!(
            order,
            [Family::Forbidden, Family::Allowed, Family::Required]
        );
        assert_eq!(Family::Allowed.as_str(), "allowed");
    }

    #[test]
    fn one_or_many_refuses_an_empty_list() {
        for text in [
            r#"{"from":{"language":[]},"to":{}}"#,
            r#"{"from":{},"to":{"dependencyKind":[]}}"#,
            r#"{"from":{},"to":{"dependencyKindNot":[]}}"#,
        ] {
            let result = serde_json::from_str::<Rule>(text);
            assert!(
                result
                    .as_ref()
                    .err()
                    .is_some_and(|e| e.to_string().contains("empty list")),
                "{text}: {result:?}"
            );
        }
        let one: Rule = serde_json::from_str(
            r#"{"from":{"language":"dotnet"},"to":{"dependencyKind":["inherits","implements"]}}"#,
        )
        .unwrap_or_default();
        assert_eq!(
            one.from.cross.language.as_ref().map(OneOrMany::as_slice),
            Some(&[rb_model::Language::Dotnet][..])
        );
        assert_eq!(
            one.to.dependency_kind.as_ref().map(|k| k.as_slice().len()),
            Some(2)
        );
        // dependency-cruiser's own lists are untouched: `dependencyTypesNot: []` still loads.
        let upstream: Result<Rule, _> =
            serde_json::from_str(r#"{"from":{},"to":{"dependencyTypesNot":[]}}"#);
        assert!(upstream.is_ok());
    }

    #[test]
    fn warnings_carry_their_rule() {
        assert_eq!(ConfigWarning::about("r", "m").rule.as_deref(), Some("r"));
        assert_eq!(ConfigWarning::general("m").rule, None);
    }
}
