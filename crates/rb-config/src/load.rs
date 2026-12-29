//! Loading: one file in, one [`Config`] out.
//!
//! - Contract: [Wave 1 plan § 1.5](../../../docs/plans/implemented/0001-wave-1-typescript-parity.md#15-interfaces-and-contracts-frozen-by-this-wave)
//!   (`load(path, opts) -> Result<Config, ConfigError>`; every error is exit 3)
//! - Decisions: [ADR-0005](../../../docs/adr/0005-native-config-superset-and-compat.md),
//!   [ADR-0006](../../../docs/adr/0006-embedded-quickjs-config-evaluator.md),
//!   [ADR-0008](../../../docs/adr/0008-exit-code-contract.md)
//! - Plan: [Wave 1, Steps 1 to 3](../../../docs/plans/implemented/0001-wave-1-typescript-parity.md#step-1-config-model-and-the-two-front-ends-1a)
//! - Requirements: [FR-CFG-01](../../../docs/prd.md#fr-cfg-01) to [FR-CFG-06](../../../docs/prd.md#fr-cfg-06)
//!
//! The stages, in order: read the file; map a native file onto the canonical shape; resolve and
//! merge `extends`, depth first, as dependency-cruiser does; substitute `defines`; expand the
//! shorthands; check every key; normalise the rule set and compile its patterns; split the
//! options into the TypeScript extractor's block and the rest.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use rb_model::{DotnetOptions, JavaOptions, PythonOptions, TypeScriptOptions};
use serde_json::{Map, Value};

use crate::extends::{self, Target};
use crate::js::{self, Kind, Limits};
use crate::model::{
    CompatMode, Config, Define, DependencyRules, KnownViolation, Languages, Options, Ratchet,
    Rules, Telemetry,
};
use crate::read::{self, Evaluation, Syntax};
use crate::{ConfigError, ConfigFormat, defines, native, normalize, shorthands};

/// How to load.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoadOptions {
    /// The repository root the JavaScript sandbox may read under. Default: the nearest folder
    /// above the configuration holding `.git`, else the configuration's folder.
    pub root: Option<PathBuf>,
    /// The format, overriding detection by name (`--config-format`).
    pub format: Option<ConfigFormat>,
    /// Refuse what dependency-cruiser would refuse (`--strict-compat`).
    pub strict_compat: bool,
    /// Evaluate JavaScript with Node (`--config-via-node`).
    pub via_node: bool,
    /// Sandbox limits.
    pub limits: Limits,
}

/// The repository root for a configuration in `dir`.
pub fn repository_root(dir: &Path) -> PathBuf {
    dir.ancestors()
        .find(|d| d.join(".git").exists())
        .unwrap_or(dir)
        .to_path_buf()
}

fn evaluation(opts: &LoadOptions) -> Evaluation {
    Evaluation {
        via_node: opts.via_node,
        limits: opts.limits,
    }
}

fn as_object(value: Value, file: &Path) -> Result<Map<String, Value>, ConfigError> {
    match value {
        Value::Object(map) => Ok(map),
        other => Err(ConfigError::Invalid(format!(
            "{}: a configuration must be an object, not {}",
            file.display(),
            match other {
                Value::Array(_) => "an array",
                Value::Null => "null",
                _ => "a scalar",
            }
        ))),
    }
}

/// Maps a parsed file onto the canonical shape, deciding its format.
fn canonical_of(
    value: Map<String, Value>,
    format: Option<ConfigFormat>,
) -> Result<(Map<String, Value>, CompatMode), ConfigError> {
    let native = match format {
        Some(ConfigFormat::Native) => true,
        Some(ConfigFormat::DependencyCruiser) => false,
        None => native::looks_native(&value),
    };
    if native {
        Ok((native::to_canonical(&value)?, CompatMode::Native))
    } else {
        Ok((value, CompatMode::DependencyCruiser))
    }
}

/// Loads the configuration at `path`.
///
/// # Errors
/// Every [`ConfigError`]; the command line maps each to exit 3.
pub fn load(path: &Path, opts: &LoadOptions) -> Result<Config, ConfigError> {
    let file = read_canonical(path, opts)?;
    let mut files = file.files;
    let mut config = assemble(
        file.canonical,
        file.compat,
        &file.dir,
        &file.root,
        opts,
        &mut files,
    )?;
    config.origin = Some(file.path);
    config.files = files.into_iter().collect();
    config.via_node = opts.via_node;
    Ok(config)
}

/// The configuration at `path` in the canonical shape with `extends` merged and nothing else
/// applied: the stage dependency-cruiser's `assertRuleSetValid` checks against its schema, which
/// is what conformance layer 4 validates.
///
/// # Errors
/// See [`load`].
pub fn merged(path: &Path, opts: &LoadOptions) -> Result<Map<String, Value>, ConfigError> {
    let mut file = read_canonical(path, opts)?;
    resolve_extends(
        file.canonical,
        &file.dir,
        &file.root,
        opts,
        (&mut Vec::new(), &mut Vec::new()),
        &mut file.files,
    )
}

/// [`merged`] for the configuration `spec` names, resolved as an `extends` entry written in
/// `base_dir` is (a path, a package under `node_modules`, or a bundled preset), by a caller that
/// has already read the configurations in `visited` (the keys [`extends::Target::key`] gives;
/// absolute paths for files): reaching one of them again, `spec` itself or anything it extends,
/// is circular. Returns the canonical shape and every configuration read, `spec`'s first and
/// then each it extends, depth first: dependency-cruiser's `extractDepcruiseConfig(fileName,
/// alreadyVisited, baseDirectory)` adds each to its set.
///
/// # Errors
/// See [`load`]; [`ConfigError::Extends`] for a circular chain or a `spec` nothing matches.
pub fn merged_after(
    spec: &str,
    base_dir: &Path,
    opts: &LoadOptions,
    visited: &[String],
) -> Result<(Map<String, Value>, Vec<String>), ConfigError> {
    let target = extends::resolve(spec, base_dir)?;
    let key = match &target {
        Target::File(path) => path.canonicalize().map_or_else(
            |_| target.key(),
            |p| {
                rb_model::without_verbatim(&p)
                    .to_string_lossy()
                    .into_owned()
            },
        ),
        _ => target.key(),
    };
    if visited.contains(&key) {
        return Err(ConfigError::Extends {
            spec: spec.to_owned(),
            reason: format!("the chain is circular: {} -> {key}", visited.join(" -> ")),
        });
    }
    let mut visiting = visited.to_vec();
    let mut read = Vec::new();
    let canonical = if let Target::File(path) = target {
        let mut file = read_canonical(&path, opts)?;
        visiting.push(key.clone());
        read.push(key);
        resolve_extends(
            file.canonical,
            &file.dir,
            &file.root,
            opts,
            (&mut visiting, &mut read),
            &mut file.files,
        )?
    } else {
        // A preset is read as the one `extends` entry of an empty configuration.
        let mut canonical = Map::new();
        canonical.insert("extends".into(), Value::String(spec.to_owned()));
        let root = opts
            .root
            .clone()
            .unwrap_or_else(|| repository_root(base_dir));
        resolve_extends(
            canonical,
            base_dir,
            &root,
            opts,
            (&mut visiting, &mut read),
            &mut BTreeSet::new(),
        )?
    };
    Ok((canonical, read))
}

/// A configuration file read and mapped onto the canonical shape, before `extends`.
struct CanonicalFile {
    path: PathBuf,
    dir: PathBuf,
    root: PathBuf,
    canonical: Map<String, Value>,
    compat: CompatMode,
    files: BTreeSet<PathBuf>,
}

fn read_canonical(path: &Path, opts: &LoadOptions) -> Result<CanonicalFile, ConfigError> {
    let path = path.canonicalize().map_err(|e| ConfigError::Read {
        file: path.to_path_buf(),
        reason: e.to_string(),
    })?;
    let dir = path.parent().unwrap_or(Path::new(".")).to_path_buf();
    let root = opts.root.clone().unwrap_or_else(|| repository_root(&dir));
    let syntax = Syntax::of(&path).unwrap_or(Syntax::JavaScript);
    let read = read::read_file(&path, syntax, &root, evaluation(opts))?;
    let format = opts.format.or_else(|| {
        path.file_name()
            .and_then(|n| n.to_str())
            .and_then(ConfigFormat::detect)
    });
    let (canonical, compat) = canonical_of(as_object(read.value, &path)?, format)?;
    Ok(CanonicalFile {
        path,
        dir,
        root,
        canonical,
        compat,
        files: read.files.into_iter().collect(),
    })
}

/// Loads configuration text read from somewhere other than a file (`--config -`).
///
/// # Errors
/// See [`load`].
pub fn load_text(
    text: &str,
    syntax: Syntax,
    base_dir: &Path,
    opts: &LoadOptions,
) -> Result<Config, ConfigError> {
    let root = opts
        .root
        .clone()
        .unwrap_or_else(|| repository_root(base_dir));
    let name = base_dir.join("<stdin>");
    let value = read::parse_text(text, syntax, &name, &root, opts.limits)?;
    let (canonical, compat) = canonical_of(as_object(value, &name)?, opts.format)?;
    let mut files = BTreeSet::new();
    assemble(canonical, compat, base_dir, &root, opts, &mut files)
}

/// Builds a configuration from a canonical value already in memory (the rule set a
/// dependency-cruiser specification hands to `rulebearing validate`).
///
/// # Errors
/// See [`load`].
pub fn from_canonical(
    canonical: Map<String, Value>,
    compat: CompatMode,
) -> Result<Config, ConfigError> {
    let dir = std::env::current_dir().unwrap_or_default();
    let mut files = BTreeSet::new();
    assemble(
        canonical,
        compat,
        &dir,
        &dir,
        &LoadOptions::default(),
        &mut files,
    )
}

/// Resolves `extends` in `canonical`, depth first.
fn resolve_extends(
    mut canonical: Map<String, Value>,
    base_dir: &Path,
    root: &Path,
    opts: &LoadOptions,
    (visiting, read): (&mut Vec<String>, &mut Vec<String>),
    files: &mut BTreeSet<PathBuf>,
) -> Result<Map<String, Value>, ConfigError> {
    let entries = extends::entries(&canonical)?;
    canonical.remove("extends");
    for entry in entries {
        let target = extends::resolve(&entry, base_dir)?;
        let key = target.key();
        if visiting.contains(&key) {
            return Err(ConfigError::Extends {
                spec: entry,
                reason: format!("the chain is circular: {} -> {key}", visiting.join(" -> ")),
            });
        }
        visiting.push(key.clone());
        read.push(key);
        let (value, dir) = match &target {
            Target::File(path) => {
                let syntax = Syntax::of(path).unwrap_or(Syntax::JavaScript);
                let read = read::read_file(path, syntax, root, evaluation(opts))?;
                files.extend(read.files);
                (read.value, path.parent().unwrap_or(base_dir).to_path_buf())
            }
            Target::DependencyCruiserPreset(name) => {
                let virtual_name = PathBuf::from(format!("rb:dc-preset/{name}"));
                let evaluated =
                    js::evaluate_text(&virtual_name, "", Kind::CommonJs, root, opts.limits)?;
                (evaluated.value, base_dir.to_path_buf())
            }
            Target::NativePreset(name, text) => {
                let value = crate::yaml::from_str(text).map_err(|e| ConfigError::Parse {
                    file: PathBuf::from(format!("rulebearing:{name}")),
                    reason: e.to_string(),
                })?;
                (value, base_dir.to_path_buf())
            }
        };
        let (loaded, _) = canonical_of(as_object(value, Path::new(&entry))?, None)?;
        let loaded = resolve_extends(loaded, &dir, root, opts, (visiting, read), files)?;
        visiting.pop();
        canonical = extends::merge(&canonical, &loaded)?;
    }
    Ok(canonical)
}

/// The option keys that belong to the TypeScript extractor's block.
fn typescript_keys() -> Vec<String> {
    let schema = schemars::schema_for!(TypeScriptOptions);
    schema
        .as_value()
        .get("properties")
        .and_then(Value::as_object)
        .map(|p| p.keys().cloned().collect())
        .unwrap_or_default()
}

/// dependency-cruiser's `normalizeFilterOption` for `focus`, `reaches` and `highlight`.
fn filter_option(value: &Value) -> Option<Value> {
    let mut filter = match value {
        Value::String(_) | Value::Array(_) => {
            let mut map = Map::new();
            map.insert("path".into(), value.clone());
            map
        }
        Value::Object(map) => map.clone(),
        _ => return None,
    };
    if let Some(Value::Array(paths)) = filter.get("path") {
        let joined = paths
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("|");
        filter.insert("path".into(), Value::String(joined));
    }
    Some(Value::Object(filter))
}

/// Splits `options` into the TypeScript extractor's block, the rest, and `knownViolations`.
fn split_options(
    canonical: &Map<String, Value>,
    compat: CompatMode,
) -> Result<(TypeScriptOptions, Options, Vec<KnownViolation>), ConfigError> {
    let mut options_map = canonical
        .get("options")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let invalid = |what: &str, e: serde_json::Error| ConfigError::Invalid(format!("`{what}`: {e}"));
    let known_violations: Vec<KnownViolation> = options_map
        .get("knownViolations")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|e| invalid("options.knownViolations", e))?
        .unwrap_or_default();
    let typescript_keys = typescript_keys();
    let mut typescript = Map::new();
    for key in &typescript_keys {
        if let Some(value) = options_map.get(key) {
            typescript.insert(key.clone(), value.clone());
        }
    }
    for key in ["focus", "reaches", "highlight"] {
        if let Some(value) = options_map.get(key).and_then(filter_option) {
            options_map.insert(key.into(), value);
        }
    }
    // `cache` in every form dependency-cruiser takes, normalised against the front-end's default
    // folder before the typed read (Wave 3, Step 1).
    if let Some(value) = options_map.get("cache") {
        let setting = crate::model::CacheSetting::normalise(value, compat)
            .map_err(|e| ConfigError::Invalid(format!("`options.cache`: {e}")))?;
        let written = serde_json::to_value(&setting).map_err(|e| invalid("options.cache", e))?;
        options_map.insert("cache".into(), written);
    }
    let typescript: TypeScriptOptions = serde_json::from_value(Value::Object(typescript))
        .map_err(|e| invalid("options (TypeScript)", e))?;
    let rest: Map<String, Value> = options_map
        .iter()
        .filter(|(k, _)| {
            !typescript_keys.contains(k)
                && !matches!(
                    k.as_str(),
                    "knownViolations" | "rulesFile" | "validate" | "args"
                )
                && normalize::OPTION_KEYS.contains(&k.as_str())
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let options: Options =
        serde_json::from_value(Value::Object(rest)).map_err(|e| invalid("options", e))?;

    Ok((typescript, options, known_violations))
}

fn assemble(
    canonical: Map<String, Value>,
    compat: CompatMode,
    base_dir: &Path,
    root: &Path,
    opts: &LoadOptions,
    files: &mut BTreeSet<PathBuf>,
) -> Result<Config, ConfigError> {
    let written_extends = extends::entries(&canonical)?;
    let schema = canonical
        .get("$schema")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let mut canonical = resolve_extends(
        canonical,
        base_dir,
        root,
        opts,
        (&mut Vec::new(), &mut Vec::new()),
        files,
    )?;
    defines::apply_defines(&mut canonical, base_dir)?;
    let merged = canonical.clone();
    let expanded = shorthands::expand(&mut canonical)?;
    let keys = normalize::check_keys(&canonical, compat, opts.strict_compat)?;
    let mut rules = normalize::rule_set(&canonical)?;
    let mut warnings = keys.warnings;
    warnings.extend(normalize::check_patterns(&rules, opts.strict_compat)?);

    let (typescript, options, known_violations) = split_options(&canonical, compat)?;
    let invalid = |what: &str, e: serde_json::Error| ConfigError::Invalid(format!("`{what}`: {e}"));
    let (dotnet, python, java) = other_languages(&canonical)?;
    let ratchets: Vec<Ratchet> = canonical
        .get("ratchets")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|e| invalid("rules.ratchets", e))?
        .unwrap_or_default();
    let defines = canonical
        .get("defines")
        .cloned()
        .map(serde_json::from_value::<std::collections::BTreeMap<String, Define>>)
        .transpose()
        .map_err(|e| invalid("defines", e))?
        .unwrap_or_default();
    let allow_empty = allow_empty(&canonical, &mut rules, &ratchets)?;
    let telemetry = telemetry(&canonical)?;
    let family = |key: &str| {
        canonical
            .get(key)
            .cloned()
            .unwrap_or(Value::Array(Vec::new()))
    };
    let mut elements = crate::elements::parse_elements(&family("elements"))?;
    let mut slices = crate::elements::parse_slices(&family("slices"))?;
    let mut diagrams = crate::elements::parse_diagrams(&family("diagrams"))?;
    for rule in &mut elements {
        rule.allow_empty |= allow_empty.contains(&rule.name);
    }
    for rule in &mut slices {
        rule.allow_empty |= allow_empty.contains(&rule.name);
    }
    for rule in &mut diagrams {
        rule.allow_empty |= allow_empty.contains(&rule.name);
    }
    Ok(Config {
        schema,
        extends: written_extends,
        defines,
        languages: Languages {
            typescript,
            dotnet,
            python,
            java,
        },
        options,
        rules: Rules {
            dependencies: rules,
            ratchets,
            layers: expanded.layers,
            onion: expanded.onion,
            independence: expanded.independence,
            elements,
            slices,
            diagrams,
        },
        known_violations_given: merged
            .get("options")
            .is_some_and(|o| o.get("knownViolations").is_some()),
        known_violations,
        compat,
        origin: None,
        canonical: merged,
        warnings,
        files: Vec::new(),
        via_node: false,
        allow_empty,
        telemetry,
    })
}

/// The options of every language but TypeScript, each absent when its block is.
type OtherLanguages = (
    Option<DotnetOptions>,
    Option<PythonOptions>,
    Option<JavaOptions>,
);

/// Reads `languages.dotnet`, `languages.python` and `languages.java`.
fn other_languages(canonical: &Map<String, Value>) -> Result<OtherLanguages, ConfigError> {
    let invalid = |what: &str, e: serde_json::Error| ConfigError::Invalid(format!("`{what}`: {e}"));
    let languages = canonical
        .get("languages")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let dotnet: Option<DotnetOptions> = languages
        .get("dotnet")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|e| invalid("languages.dotnet", e))?;
    let python: Option<PythonOptions> = languages
        .get("python")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|e| invalid("languages.python", e))?;
    let java: Option<JavaOptions> = languages
        .get("java")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|e| invalid("languages.java", e))?;
    Ok((dotnet, python, java))
}

/// Reads `telemetry`, the usage-counts opt-in: off when absent
/// ([ADR-0076](../../../docs/adr/0076-usage-counts-are-counted-and-printed-but-not-sent.md)).
fn telemetry(canonical: &Map<String, Value>) -> Result<Telemetry, ConfigError> {
    canonical
        .get("telemetry")
        .cloned()
        .map(serde_json::from_value::<Telemetry>)
        .transpose()
        .map_err(|e| ConfigError::Invalid(format!("`telemetry`: {e}")))
        .map(Option::unwrap_or_default)
}

/// Reads `allowEmpty` (a native file's named liveness exceptions) and applies it: each named
/// dependency rule gets `meta.allow_empty`, and `allowed[N]` names the Nth `allowed` entry; an
/// element, slice or diagram rule may be named too, and the caller applies those once parsed. A name
/// that is no rule or ratchet is an error, so an exception cannot outlive the rule it excused
/// ([ADR-0032](../../../docs/adr/0032-liveness-follows-the-configuration-format.md)).
fn allow_empty(
    canonical: &Map<String, Value>,
    rules: &mut DependencyRules,
    ratchets: &[Ratchet],
) -> Result<Vec<String>, ConfigError> {
    let Some(value) = canonical.get("allowEmpty") else {
        return Ok(Vec::new());
    };
    let names: Vec<String> = serde_json::from_value(value.clone()).map_err(|_| {
        ConfigError::Invalid("`allowEmpty` must be a list of rule and ratchet names".into())
    })?;
    // Rules as written, before normalisation drops `ignore` rules: naming one is not an error.
    // The element, slice and diagram families are applied by the caller once parsed.
    let written: BTreeSet<&str> = ["forbidden", "required", "elements", "slices", "diagrams"]
        .iter()
        .filter_map(|list| canonical.get(*list).and_then(Value::as_array))
        .flatten()
        .filter_map(|rule| rule.get("name").and_then(Value::as_str))
        .collect();
    for name in &names {
        let allowed_index = name
            .strip_prefix("allowed[")
            .and_then(|rest| rest.strip_suffix(']'))
            .and_then(|index| index.parse::<usize>().ok());
        let known = written.contains(name.as_str())
            || ratchets.iter().any(|r| &r.name == name)
            || allowed_index.is_some_and(|i| i < rules.allowed.len());
        if !known {
            return Err(ConfigError::Invalid(format!(
                "`allowEmpty` names `{name}`, which is no rule or ratchet in this configuration; remove it from the list"
            )));
        }
        if let Some(rule) = allowed_index.and_then(|i| rules.allowed.get_mut(i)) {
            rule.meta.allow_empty = true;
        }
        for rule in rules
            .forbidden
            .iter_mut()
            .chain(rules.required.iter_mut())
            .filter(|r| r.name() == name)
        {
            rule.meta.allow_empty = true;
        }
    }
    Ok(names)
}

/// The default known-violations file: dependency-cruiser's, so `--ignore-known` and a
/// `depcruise-baseline` file keep working after the switch
/// ([coverage § Command line](../../../docs/artifacts/dependency-cruiser-18.2.0-coverage.md#command-line)).
pub const DEFAULT_KNOWN_VIOLATIONS_FILE: &str = ".dependency-cruiser-known-violations.json";

/// Parses a known-violations file: a JSON array of `knownViolations` entries, the shape
/// `depcruise-baseline` and `rulebearing baseline` write.
///
/// # Errors
/// [`ConfigError::Parse`] when the text is not JSON, [`ConfigError::Invalid`] when it is not an
/// array of entries.
pub fn known_violations_text(file: &Path, text: &str) -> Result<Vec<KnownViolation>, ConfigError> {
    let value: Value = serde_json::from_str(text).map_err(|e| ConfigError::Parse {
        file: file.to_path_buf(),
        reason: e.to_string(),
    })?;
    if !value.is_array() {
        return Err(ConfigError::Invalid(format!(
            "{}: a known-violations file is a JSON array of entries (write one with `rulebearing baseline`)",
            file.display()
        )));
    }
    serde_json::from_value(value).map_err(|e| {
        ConfigError::Invalid(format!("{}: an entry is malformed: {e}", file.display()))
    })
}

/// Reads a known-violations file ([`known_violations_text`]).
///
/// # Errors
/// [`ConfigError::Read`] naming the file when it cannot be read, as dependency-cruiser's
/// `--ignore-known` refuses a file that does not exist; otherwise as [`known_violations_text`].
pub fn known_violations_file(file: &Path) -> Result<Vec<KnownViolation>, ConfigError> {
    let text = std::fs::read_to_string(file).map_err(|e| ConfigError::Read {
        file: file.to_path_buf(),
        reason: format!("{e}; write one with `rulebearing baseline`"),
    })?;
    known_violations_text(file, &text)
}

#[cfg(test)]
mod options_of_18_7 {
    use super::*;
    use crate::model::{BaselineMode, BaselineOptions};
    use rb_model::Severity;
    use serde_json::json;

    fn load(options: &Value) -> Result<Config, ConfigError> {
        from_canonical(
            json!({ "options": options })
                .as_object()
                .cloned()
                .unwrap_or_default(),
            CompatMode::DependencyCruiser,
        )
    }

    #[test]
    fn baseline_is_typed_for_every_mode_and_severity() -> Result<(), ConfigError> {
        for (name, mode) in [
            ("full", BaselineMode::Full),
            ("shrink-only", BaselineMode::ShrinkOnly),
            ("format", BaselineMode::Format),
        ] {
            let config = load(&json!({ "baseline": { "mode": name } }))?;
            assert_eq!(
                config.options.baseline,
                Some(BaselineOptions {
                    mode: Some(mode),
                    stale_entries_severity: None
                })
            );
        }
        for severity in Severity::ALL {
            let config =
                load(&json!({ "baseline": { "staleEntriesSeverity": severity.as_str() } }))?;
            assert_eq!(
                config
                    .options
                    .baseline
                    .and_then(|b| b.stale_entries_severity),
                Some(*severity)
            );
        }
        Ok(())
    }

    #[test]
    fn baseline_no_longer_warns() -> Result<(), ConfigError> {
        let config = load(&json!({ "baseline": { "mode": "full" } }))?;
        assert!(config.warnings.is_empty(), "{:?}", config.warnings);
        Ok(())
    }

    #[test]
    fn a_wrong_value_is_a_named_error() {
        for options in [
            json!({ "baseline": { "mode": "partial" } }),
            json!({ "baseline": { "staleEntriesSeverity": "fatal" } }),
            json!({ "baseline": { "unknown": true } }),
            json!({ "baseline": "full" }),
            json!({ "ignoreKnown": "yes" }),
            json!({ "detectImportsInAmbientModules": "yes" }),
            json!({ "reporterOptions": { "markdown": { "showStaleBaselineDetails": "yes" } } }),
            json!({ "reporterOptions": { "markdown": { "staleBaselineHeader": true } } }),
            json!({ "reporterOptions": { "markdown": { "collapseStaleBaseline": "yes" } } }),
            json!({ "reporterOptions": { "markdown": { "collapseStaleBaselineMessage": 1 } } }),
            json!({ "reporterOptions": { "markdown": { "staleBaselineIntro": false } } }),
        ] {
            assert!(load(&options).is_err(), "{options}");
        }
    }

    #[test]
    fn the_new_keys_load() -> Result<(), ConfigError> {
        let config = load(&json!({
            "ignoreKnown": false,
            "detectImportsInAmbientModules": true,
            "reporterOptions": { "markdown": {
                "showStaleBaselineDetails": true, "staleBaselineHeader": "h",
                "collapseStaleBaseline": false, "collapseStaleBaselineMessage": "m",
                "staleBaselineIntro": "i",
            } },
        }))?;
        assert_eq!(config.options.ignore_known, Some(false));
        assert_eq!(
            config
                .languages
                .typescript
                .detect_imports_in_ambient_modules,
            Some(true)
        );
        Ok(())
    }

    #[test]
    fn a_list_counts_as_given_even_when_empty() -> Result<(), ConfigError> {
        assert!(load(&json!({ "knownViolations": [] }))?.known_violations_given);
        assert!(!load(&json!({}))?.known_violations_given);
        Ok(())
    }

    #[test]
    fn the_schema_names_the_new_keys() {
        let schema = crate::schema::generate();
        for key in [
            "ignoreKnown",
            "detectImportsInAmbientModules",
            "staleEntriesSeverity",
            "shrink-only",
            "showStaleBaselineDetails",
            "staleBaselineHeader",
            "collapseStaleBaseline",
            "collapseStaleBaselineMessage",
            "staleBaselineIntro",
        ] {
            assert!(schema.contains(key), "{key}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "js-config")]
    use rb_model::Severity;
    use std::error::Error;

    struct Repo(PathBuf);

    impl Repo {
        fn new(name: &str, files: &[(&str, &str)]) -> Result<Self, Box<dyn Error>> {
            let dir = std::env::temp_dir().join(format!("rb-load-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join(".git"))?;
            for (file, text) in files {
                let path = dir.join(file);
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(path, text)?;
            }
            Ok(Self(dir.canonicalize()?))
        }

        fn load(&self, file: &str) -> Result<Config, ConfigError> {
            load(&self.0.join(file), &LoadOptions::default())
        }
    }

    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_cache_option_takes_the_front_end_default_folder() -> Result<(), Box<dyn Error>> {
        use crate::model::CacheSetting;
        let repo = Repo::new(
            "cache",
            &[
                (
                    ".dependency-cruiser.json",
                    r#"{ "options": { "cache": true } }"#,
                ),
                ("rulebearing.yaml", "options:\n  cache: true\n"),
                (
                    "object.yaml",
                    "options:\n  cache:\n    strategy: content\n    compress: true\n",
                ),
                ("wrong.yaml", "options:\n  cache: 7\n"),
            ],
        )?;
        let folder = |c: &Config| {
            c.options
                .cache
                .as_ref()
                .and_then(CacheSetting::options)
                .map(|o| o.folder.clone())
        };
        assert_eq!(
            folder(&repo.load(".dependency-cruiser.json")?).as_deref(),
            Some("node_modules/.cache/dependency-cruiser")
        );
        assert_eq!(
            folder(&repo.load("rulebearing.yaml")?).as_deref(),
            Some(".graph/cache")
        );
        let object = repo.load("object.yaml")?;
        let options = object
            .options
            .cache
            .as_ref()
            .and_then(CacheSetting::options);
        assert_eq!(
            options.map(|o| (o.strategy, o.compressed())),
            Some((rb_model::CacheStrategy::Content, true))
        );
        assert!(matches!(
            repo.load("wrong.yaml"),
            Err(ConfigError::Invalid(m)) if m.contains("options.cache")
        ));
        Ok(())
    }

    #[test]
    fn telemetry_is_off_unless_the_root_file_turns_it_on() -> Result<(), Box<dyn Error>> {
        let repo = Repo::new(
            "telemetry",
            &[
                ("plain.yaml", "forbidden: []\n"),
                ("on.yaml", "telemetry: { enabled: true }\n"),
                ("ci.yaml", "telemetry: { enabled: true, ciAllowed: true }\n"),
                (
                    "extends-on.yaml",
                    "extends: ./plain.yaml\ntelemetry: { enabled: true }\n",
                ),
                ("preset.yaml", "telemetry: { enabled: true }\n"),
                ("from-preset.yaml", "extends: ./preset.yaml\n"),
                ("unknown.yaml", "telemetry: { enabled: true, send: true }\n"),
                ("shape.yaml", "telemetry: yes\n"),
                (
                    ".dependency-cruiser.json",
                    r#"{ "telemetry": { "enabled": true }, "forbidden": [] }"#,
                ),
            ],
        )?;
        assert_eq!(repo.load("plain.yaml")?.telemetry, Telemetry::default());
        assert!(!Telemetry::default().enabled && !Telemetry::default().ci_allowed);
        assert_eq!(
            repo.load("on.yaml")?.telemetry,
            Telemetry {
                enabled: true,
                ci_allowed: false
            }
        );
        assert_eq!(
            repo.load("ci.yaml")?.telemetry,
            Telemetry {
                enabled: true,
                ci_allowed: true
            }
        );
        assert!(
            repo.load("extends-on.yaml")?.telemetry.enabled,
            "the root file's key survives the merge"
        );
        for (file, needle) in [
            ("from-preset.yaml", "file named in `extends`"),
            ("unknown.yaml", "send"),
            ("shape.yaml", "telemetry"),
        ] {
            let message = match repo.load(file) {
                Err(ConfigError::Invalid(message)) => message,
                other => return Err(format!("{file} should be invalid, got {other:?}").into()),
            };
            assert!(message.contains(needle), "{file}: {message}");
        }
        let cruiser = repo.load(".dependency-cruiser.json")?;
        assert!(cruiser.telemetry.enabled);
        assert!(
            cruiser
                .warnings
                .iter()
                .any(|w| w.message.contains("`telemetry` is a Rulebearing addition")),
            "{:?}",
            cruiser.warnings
        );
        Ok(())
    }

    #[test]
    fn allow_empty_names_rules_across_extends() -> Result<(), Box<dyn Error>> {
        let repo = Repo::new(
            "allow-empty",
            &[
                (
                    ".dependency-cruiser.json",
                    r#"{ "forbidden": [
                          { "name": "stale", "from": { "path": "^old/" }, "to": {} },
                          { "name": "live", "from": { "path": "^src/" }, "to": {} },
                          { "name": "quiet", "severity": "ignore", "from": {}, "to": {} } ],
                        "allowed": [{ "from": {}, "to": {} }] }"#,
                ),
                (
                    "rulebearing.yaml",
                    "extends: ./.dependency-cruiser.json\nallowEmpty: [stale, quiet, \"allowed[0]\"]\n",
                ),
                (
                    "wrong.yaml",
                    "extends: ./.dependency-cruiser.json\nallowEmpty: [gone]\n",
                ),
                (
                    "range.yaml",
                    "extends: ./.dependency-cruiser.json\nallowEmpty: [\"allowed[1]\"]\n",
                ),
                ("shape.yaml", "allowEmpty: stale\n"),
                (
                    "families.yaml",
                    "allowEmpty: [el, sl, dg]\nrules:\n  elements:\n    - { name: el, select: { kind: class }, should: { beSealed: true } }\n    - { name: el-live, select: { kind: class }, should: { beSealed: true } }\n  slices:\n    - { name: sl, matching: \"src/(*)/\", should: beFreeOfCycles }\n  diagrams:\n    - { name: dg, select: { kind: type }, adhereTo: d.puml }\n",
                ),
                (
                    "dc-with-list.json",
                    r#"{ "allowEmpty": ["x"], "forbidden": [{ "name": "x", "from": {}, "to": {} }] }"#,
                ),
            ],
        )?;
        let config = repo.load("rulebearing.yaml")?;
        assert_eq!(config.allow_empty, ["stale", "quiet", "allowed[0]"]);
        let excused = |name: &str| {
            config
                .rules
                .dependencies
                .forbidden
                .iter()
                .find(|r| r.name() == name)
                .map(|r| r.meta.allow_empty)
        };
        assert_eq!(excused("stale"), Some(true));
        assert_eq!(excused("live"), Some(false), "only the named rules");
        assert_eq!(
            excused("quiet"),
            None,
            "an ignore rule is dropped, and naming it is fine"
        );
        assert!(config.rules.dependencies.allowed[0].meta.allow_empty);
        for (file, needle) in [
            ("wrong.yaml", "`gone`"),
            ("range.yaml", "`allowed[1]`"),
            ("shape.yaml", "list of rule and ratchet names"),
        ] {
            let message = match repo.load(file) {
                Err(ConfigError::Invalid(message)) => message,
                other => return Err(format!("{file} should be invalid, got {other:?}").into()),
            };
            assert!(message.contains(needle), "{file}: {message}");
        }
        // Element, slice and diagram rules can be named too, and only the named ones are excused.
        let families = repo.load("families.yaml")?;
        let elements: Vec<(&str, bool)> = families
            .rules
            .elements
            .iter()
            .map(|r| (r.name.as_str(), r.allow_empty))
            .collect();
        assert_eq!(elements, [("el", true), ("el-live", false)]);
        assert!(families.rules.slices[0].allow_empty);
        assert!(families.rules.diagrams[0].allow_empty);
        assert!(families.rules.diagrams[0].as_element_rule().allow_empty);
        // In a dependency-cruiser file the key is a native addition: loaded, with a warning.
        let dc = repo.load("dc-with-list.json")?;
        assert!(dc.warnings.iter().any(|w| w.message.contains("allowEmpty")));
        Ok(())
    }

    #[cfg(feature = "js-config")]
    #[test]
    fn merged_is_the_file_with_extends_and_nothing_else() -> Result<(), Box<dyn Error>> {
        let repo = Repo::new(
            "merged",
            &[
                (
                    ".dependency-cruiser.cjs",
                    r#"module.exports = {
  extends: "./base.json",
  forbidden: [{ name: "shared", severity: "error" }],
};"#,
                ),
                (
                    "base.json",
                    r#"{ "forbidden": [{ "name": "shared", "from": {}, "to": { "circular": true } }], "options": { "maxDepth": 2 } }"#,
                ),
            ],
        )?;
        let merged = merged(
            &repo.0.join(".dependency-cruiser.cjs"),
            &LoadOptions::default(),
        )?;
        assert!(merged.get("extends").is_none());
        assert_eq!(merged["options"]["maxDepth"], 2);
        // The rule is merged by name and not normalised: no `scope` is added.
        assert_eq!(
            merged["forbidden"],
            serde_json::json!([{ "name": "shared", "severity": "error", "from": {}, "to": { "circular": true } }])
        );
        assert!(super::merged(&repo.0.join("missing.json"), &LoadOptions::default()).is_err());
        Ok(())
    }

    #[cfg(feature = "js-config")]
    #[test]
    fn a_dependency_cruiser_config_with_extends_and_presets() -> Result<(), Box<dyn Error>> {
        let repo = Repo::new(
            "dc",
            &[
                (
                    ".dependency-cruiser.cjs",
                    r#"module.exports = {
  extends: ["dependency-cruiser/configs/recommended-strict", "./base.json"],
  forbidden: [{ name: "no-circular", severity: "warn" }, { name: "mine", from: { path: ["^a", "^b"] }, to: { path: "^c" } }],
  options: { tsPreCompilationDeps: true, focus: "^src", exclude: "node_modules" },
};"#,
                ),
                (
                    "base.json",
                    r#"{ "options": { "maxDepth": 2, "prefix": "x" } }"#,
                ),
            ],
        )?;
        let config = repo.load(".dependency-cruiser.cjs")?;
        assert_eq!(config.compat, CompatMode::DependencyCruiser);
        let names: Vec<&str> = config
            .rules
            .dependencies
            .forbidden
            .iter()
            .map(crate::model::Rule::name)
            .collect();
        assert!(
            names.contains(&"mine") && names.contains(&"no-orphans"),
            "{names:?}"
        );
        let circular = config
            .rules
            .dependencies
            .forbidden
            .iter()
            .find(|r| r.name() == "no-circular");
        assert_eq!(
            circular.map(crate::model::Rule::severity),
            Some(Severity::Warn),
            "the extender wins"
        );
        assert!(config.languages.typescript.keeps_pre_compilation_deps());
        assert_eq!(config.languages.typescript.max_depth(), 2);
        assert_eq!(config.options.prefix.as_deref(), Some("x"));
        assert_eq!(
            config
                .options
                .focus
                .as_ref()
                .and_then(|f| f.path.as_deref()),
            Some("^src")
        );
        assert_eq!(config.extends.len(), 2);
        assert!(config.files.len() >= 2);
        Ok(())
    }

    #[test]
    fn the_dotnet_preset_sets_the_dotnet_defaults() -> Result<(), Box<dyn Error>> {
        let repo = Repo::new(
            "dotnet-preset",
            &[("rulebearing.yaml", "extends: rulebearing:dotnet\n")],
        )?;
        let config = repo.load("rulebearing.yaml")?;
        let exclude = serde_json::to_string(&config.languages.typescript.exclude)?;
        for part in [
            "(^|/)obj/",
            "(^|/)bin/.+",
            "g\\\\.cs",
            "Designer",
            "GlobalUsings",
        ] {
            assert!(exclude.contains(part), "{part} in {exclude}");
        }
        let orphans = config
            .rules
            .dependencies
            .forbidden
            .iter()
            .find(|r| r.name() == "no-orphans")
            .and_then(|r| r.from.path_not.clone())
            .map(|p| p.joined())
            .unwrap_or_default();
        for part in ["Program", "Startup", "AssemblyInfo", "Migrations"] {
            assert!(orphans.contains(part), "{part} in {orphans}");
        }
        let names: Vec<&str> = config
            .rules
            .dependencies
            .forbidden
            .iter()
            .map(crate::Rule::name)
            .collect();
        assert_eq!(
            names,
            ["no-orphans"],
            "the preset carries its exclusions and nothing else"
        );
        Ok(())
    }

    #[test]
    fn the_python_preset_sets_the_python_defaults() -> Result<(), Box<dyn Error>> {
        let repo = Repo::new(
            "python-preset",
            &[("rulebearing.yaml", "extends: rulebearing:python\n")],
        )?;
        let config = repo.load("rulebearing.yaml")?;
        assert_eq!(
            config.languages.python.as_ref().and_then(|p| p.stubs),
            Some(false)
        );
        let exclude = serde_json::to_string(&config.languages.typescript.exclude)?;
        for folder in [".venv", "venv", "site-packages", "__pycache__"] {
            assert!(exclude.contains(folder), "{exclude}");
        }
        let orphans = config
            .rules
            .dependencies
            .forbidden
            .iter()
            .find(|r| r.name() == "no-orphans")
            .and_then(|r| r.from.path_not.clone())
            .map(|p| p.joined())
            .unwrap_or_default();
        assert!(
            orphans.contains("__main__")
                && orphans.contains("conftest")
                && !orphans.contains("tsconfig"),
            "{orphans}"
        );
        assert!(
            !exclude.contains("obj") && !exclude.contains("node_modules"),
            "rulebearing:python alone excludes nothing of another language's: {exclude}"
        );
        Ok(())
    }

    #[test]
    fn a_native_config_with_every_addition() -> Result<(), Box<dyn Error>> {
        let repo = Repo::new(
            "native",
            &[
                (
                    "rulebearing.yaml",
                    r#"$schema: https://benbahrenburg.github.io/rulebearing/schema/v1.json
extends: [rulebearing:recommended]
defines:
  legacyApps: { fromJson: exceptions.json, select: "[*].app", joinWith: "|" }
languages:
  typescript: { tsPreCompilationDeps: specify }
rules:
  dependencies:
    forbidden:
      - name: no-cross-app-imports
        comment: "adr:0003"
        fix: "Call the other app over its API."
        severity: error
        from: { path: "^apps/([^/]+)/", pathNot: "^apps/(${legacyApps})/" }
        to: { path: "^apps/([^/]+)/", pathNot: "^apps/$1/" }
        examples: { forbidden: ["apps/web/x.ts -> apps/api/y.ts"] }
  ratchets:
    - { name: routes, from: { path: "^apps/" }, to: { path: "^lib/" }, budget: budget.json }
  layers:
    - { name: clean, layers: ["^web/", "^domain/"] }
  independence:
    - { name: features, pattern: "^features/([^/]+)/" }
"#,
                ),
                ("exceptions.json", r#"[{"app": "old"}]"#),
            ],
        )?;
        let config = repo.load("rulebearing.yaml")?;
        assert_eq!(config.compat, CompatMode::Native);
        let rule = config
            .rules
            .dependencies
            .forbidden
            .iter()
            .find(|r| r.name() == "no-cross-app-imports");
        assert_eq!(
            rule.and_then(|r| r.from.path_not.clone())
                .map(|p| p.joined()),
            Some("^apps/(old)/".to_owned())
        );
        assert!(rule.and_then(|r| r.meta.fix.clone()).is_some());
        assert_eq!(config.rules.ratchets.len(), 1);
        assert_eq!(config.rules.layers.len(), 1);
        assert_eq!(config.rules.independence.len(), 1);
        let names: Vec<&str> = config
            .rules
            .dependencies
            .forbidden
            .iter()
            .map(crate::model::Rule::name)
            .collect();
        assert!(
            names.contains(&"clean:2-to-1")
                && names.contains(&"features")
                && names.contains(&"no-circular"),
            "{names:?}"
        );
        assert!(config.warnings.is_empty(), "{:?}", config.warnings);
        assert_eq!(config.defines.len(), 1);
        assert!(config.schema.is_some());
        Ok(())
    }

    #[test]
    fn every_native_syntax_loads_to_the_same_rules() -> Result<(), Box<dyn Error>> {
        let repo = Repo::new(
            "syntaxes",
            &[
                (
                    "rulebearing.yaml",
                    "rules: { dependencies: { forbidden: [{ name: r, from: { path: '^a' }, to: {} }] } }",
                ),
                (
                    "rulebearing.json",
                    r#"{"rules": {"dependencies": {"forbidden": [{"name": "r", "from": {"path": "^a"}, "to": {}}]}}}"#,
                ),
                (
                    "rulebearing.jsonc",
                    "// c\n{\"rules\": {\"dependencies\": {\"forbidden\": [{\"name\": \"r\", \"from\": {\"path\": \"^a\"}, \"to\": {},},]}}}",
                ),
                (
                    "rulebearing.toml",
                    "[[rules.dependencies.forbidden]]\nname = \"r\"\nfrom = { path = \"^a\" }\nto = {}\n",
                ),
            ],
        )?;
        let first = repo.load("rulebearing.yaml")?.rules;
        for file in ["rulebearing.json", "rulebearing.jsonc", "rulebearing.toml"] {
            assert_eq!(repo.load(file)?.rules, first, "{file}");
        }
        Ok(())
    }

    #[test]
    fn stdin_text_loads() -> Result<(), ConfigError> {
        let dir = std::env::temp_dir();
        let config = load_text(
            "forbidden: [{ name: r, from: {}, to: { circular: true } }]",
            Syntax::Yaml,
            &dir,
            &LoadOptions {
                format: Some(ConfigFormat::DependencyCruiser),
                root: Some(dir.clone()),
                ..LoadOptions::default()
            },
        )?;
        assert_eq!(config.rules.dependencies.forbidden.len(), 1);
        Ok(())
    }

    #[test]
    fn errors_are_named() -> Result<(), Box<dyn Error>> {
        let repo = Repo::new(
            "errors",
            &[
                ("a.json", r#"{ "extends": "./b.json" }"#),
                ("b.json", r#"{ "extends": "./a.json" }"#),
                ("array.json", "[]"),
                ("bad-extends.json", r#"{ "extends": "./nope" }"#),
                (
                    "bad-rule.json",
                    r#"{ "forbidden": [{ "from": { "path": "(?<=x)" }, "to": {} }] }"#,
                ),
                ("ts.json", r#"{ "options": { "moduleSystems": ["nope"] } }"#),
            ],
        )?;
        let message = |file: &str| {
            repo.load(file)
                .err()
                .map(|e| e.to_string())
                .unwrap_or_default()
        };
        assert!(message("a.json").contains("circular"));
        assert!(message("array.json").contains("an array"));
        assert!(message("bad-extends.json").contains("./nope"));
        assert!(message("bad-rule.json").contains("lookbehind"));
        assert!(message("ts.json").contains("nope"));
        assert!(
            load(
                Path::new("/definitely/missing.json"),
                &LoadOptions::default()
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn filter_options_normalise() {
        assert_eq!(
            filter_option(&serde_json::json!(["a", "b"])),
            Some(serde_json::json!({ "path": "a|b" }))
        );
        assert_eq!(
            filter_option(&serde_json::json!({ "path": ["a"], "depth": 2 })),
            Some(serde_json::json!({ "path": "a", "depth": 2 }))
        );
        assert_eq!(filter_option(&serde_json::json!(3)), None);
    }

    #[test]
    fn from_canonical_normalises_a_rule_set() -> Result<(), ConfigError> {
        let map = match serde_json::json!({ "forbidden": [{ "from": {}, "to": {} }] }) {
            Value::Object(m) => m,
            _ => Map::new(),
        };
        let config = from_canonical(map, CompatMode::DependencyCruiser)?;
        assert_eq!(config.rules.dependencies.forbidden[0].name(), "unnamed");
        Ok(())
    }

    #[test]
    fn the_repository_root_is_the_git_folder() -> Result<(), Box<dyn Error>> {
        let repo = Repo::new("root", &[("a/b/c.json", "{}")])?;
        assert_eq!(repository_root(&repo.0.join("a/b")), repo.0);
        Ok(())
    }

    #[test]
    fn a_known_violations_file_is_an_array_of_entries() -> Result<(), Box<dyn Error>> {
        let repo = Repo::new(
            "known",
            &[
                (
                    "known.json",
                    r#"[{ "type": "dependency", "from": "a.ts", "to": "b.ts",
                          "rule": { "name": "no-b", "severity": "error" } },
                        { "id": "RB-4f2a9c1e", "expires": "2026-12-31", "owner": "@me", "reason": "port lands" }]"#,
                ),
                ("object.json", r#"{ "knownViolations": [] }"#),
                ("broken.json", "[{"),
                ("wrong.json", r#"[{ "expires": "soon" }]"#),
            ],
        )?;
        let entries = known_violations_file(&repo.0.join("known.json"))?;
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].from.as_deref(), Some("a.ts"));
        assert_eq!(
            entries[0].extra.get("type"),
            Some(&serde_json::json!("dependency"))
        );
        assert_eq!(entries[1].id.as_deref(), Some("RB-4f2a9c1e"));
        assert_eq!(entries[1].owner.as_deref(), Some("@me"));
        assert_eq!(entries[1].reason.as_deref(), Some("port lands"));
        assert_eq!(
            entries[1].expires,
            chrono::NaiveDate::from_ymd_opt(2026, 12, 31)
        );
        let object = known_violations_file(&repo.0.join("object.json"));
        assert!(
            matches!(&object, Err(ConfigError::Invalid(m)) if m.contains("JSON array")),
            "{object:?}"
        );
        assert!(matches!(
            known_violations_file(&repo.0.join("broken.json")),
            Err(ConfigError::Parse { .. })
        ));
        let wrong = known_violations_file(&repo.0.join("wrong.json"));
        assert!(
            matches!(&wrong, Err(ConfigError::Invalid(m)) if m.contains("malformed")),
            "{wrong:?}"
        );
        let missing = known_violations_file(&repo.0.join(DEFAULT_KNOWN_VIOLATIONS_FILE));
        assert!(
            matches!(&missing, Err(ConfigError::Read { reason, .. }) if reason.contains("rulebearing baseline")),
            "{missing:?}"
        );
        Ok(())
    }
}
