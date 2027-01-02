//! Logging configuration: named sinks, module routing and inheritance.
//!
//! This module describes the contents of the `[log]` table. The three layers
//! (`server.toml`, environment, command line) are merged by name: a higher
//! layer may override a single field of a sink or a module without repeating
//! the rest.
//!
//! Every sink inherits `level`, `format`, `rotate` and `ansi` from the global
//! block when the field is not set on the sink itself. Modules inherit their
//! level from `[log]` and their sinks from `[log].default`, except `access`,
//! which defaults to `access_file`.
//!
//! The built-in defaults are always the lowest layer, so a configuration that
//! only overrides one field keeps the rest of the default setup.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use serde::Deserialize;

use super::loader::resolve_path;

/// Generates a lowercase string enum with `FromStr` and `Display`.
macro_rules! string_enum {
    ($name:ident, default = $default:ident, {
        $($variant:ident => $text:literal),+ $(,)?
    }) => {
        string_enum!(@base $name, { $($variant => $text),+ });

        impl Default for $name {
            fn default() -> Self {
                Self::$default
            }
        }
    };
    ($name:ident, {
        $($variant:ident => $text:literal),+ $(,)?
    }) => {
        string_enum!(@base $name, { $($variant => $text),+ });
    };
    (@base $name:ident, { $($variant:ident => $text:literal),+ }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
        #[serde(rename_all = "lowercase")]
        pub enum $name {
            $($variant),+
        }

        impl $name {
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text),+
                }
            }
        }

        impl FromStr for $name {
            type Err = String;

            fn from_str(value: &str) -> Result<Self, Self::Err> {
                match value.trim().to_ascii_lowercase().as_str() {
                    $($text => Ok(Self::$variant),)+
                    _ => Err(format!(
                        "expected one of {}",
                        [$($text),+].join(", ")
                    )),
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str((*self).as_str())
            }
        }
    };
}

string_enum!(Level, default = Info, {
    Off => "off",
    Error => "error",
    Warn => "warn",
    Info => "info",
    Debug => "debug",
    Trace => "trace",
});

string_enum!(Format, default = Text, {
    Text => "text",
    Json => "json",
    Csv => "csv",
    Tabbed => "tabbed",
});

string_enum!(Rotation, default = Daily, {
    Never => "never",
    Hourly => "hourly",
    Daily => "daily",
});

string_enum!(Ansi, default = Auto, {
    Auto => "auto",
    Always => "always",
    Never => "never",
});

string_enum!(SinkKind, {
    Stderr => "stderr",
    Stdout => "stdout",
    File => "file",
});

string_enum!(OnError, default = Warn, {
    Warn => "warn",
    Fail => "fail",
});

/// Concrete modules the server knows about. `preview` is only an alias for
/// `thumbnail` and `transcode`.
pub const MODULES: &[&str] = &[
    "core",
    "http",
    "access",
    "db",
    "indexer",
    "thumbnail",
    "transcode",
    "storage",
];

/// Group aliases accepted in `[log.modules]`.
pub const MODULE_ALIASES: &[&str] = &["preview"];

/// Effective logging configuration after merging all layers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogConfig {
    pub level: Level,
    pub format: Format,
    pub rotate: Rotation,
    pub ansi: Ansi,
    /// Sinks used by modules that do not override `sinks`.
    pub default: Vec<String>,
    /// What to do when a sink cannot be opened at startup.
    pub on_error: OnError,
    pub sinks: BTreeMap<String, SinkConfig>,
    /// Concrete modules only; `preview` is expanded during resolution.
    pub modules: BTreeMap<String, ModuleConfig>,
}

/// One resolved named sink.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SinkConfig {
    pub kind: SinkKind,
    pub level: Level,
    pub format: Format,
    pub rotate: Rotation,
    pub ansi: Ansi,
    /// Destination file for `SinkKind::File`; `None` for streams.
    pub path: Option<PathBuf>,
}

/// One resolved module route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleConfig {
    pub level: Level,
    pub sinks: Vec<String>,
}

impl LogConfig {
    /// Built-in configuration, without the file, environment or command line.
    pub fn defaults() -> Self {
        LogOverrides::default()
            .resolve(Path::new(""), &Path::new("data").join("logs"))
            .expect("built-in logging defaults are valid")
    }
}

/// Partial values of the `[log]` table from one configuration layer.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct LogOverrides {
    pub(crate) level: Option<Level>,
    pub(crate) format: Option<Format>,
    pub(crate) rotate: Option<Rotation>,
    pub(crate) ansi: Option<Ansi>,
    pub(crate) on_error: Option<OnError>,
    pub(crate) default: Option<Vec<String>>,
    pub(crate) sinks: BTreeMap<String, SinkOverrides>,
    pub(crate) modules: BTreeMap<String, ModuleOverrides>,
}

/// Partial values of one `[log.sinks.<name>]` table.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct SinkOverrides {
    #[serde(rename = "type")]
    pub(crate) kind: Option<SinkKind>,
    pub(crate) level: Option<Level>,
    pub(crate) format: Option<Format>,
    pub(crate) rotate: Option<Rotation>,
    pub(crate) ansi: Option<Ansi>,
    pub(crate) file: Option<PathBuf>,
    pub(crate) filename: Option<String>,
}

/// Partial values of one `[log.modules.<name>]` table.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct ModuleOverrides {
    pub(crate) level: Option<Level>,
    pub(crate) sinks: Option<Vec<String>>,
}

impl LogOverrides {
    /// The lowest layer: sinks that exist even when `[log]` is absent.
    pub(crate) fn builtin_defaults() -> Self {
        let mut sinks = BTreeMap::new();
        sinks.insert(
            "stderr".to_string(),
            SinkOverrides {
                kind: Some(SinkKind::Stderr),
                level: Some(Level::Warn),
                ..SinkOverrides::default()
            },
        );
        sinks.insert(
            "stdout".to_string(),
            SinkOverrides {
                kind: Some(SinkKind::Stdout),
                ..SinkOverrides::default()
            },
        );
        sinks.insert(
            "app_file".to_string(),
            SinkOverrides {
                kind: Some(SinkKind::File),
                filename: Some("wepics.log".to_string()),
                ..SinkOverrides::default()
            },
        );
        sinks.insert(
            "access_file".to_string(),
            SinkOverrides {
                kind: Some(SinkKind::File),
                format: Some(Format::Tabbed),
                filename: Some("access.log".to_string()),
                ..SinkOverrides::default()
            },
        );

        let mut modules = BTreeMap::new();
        modules.insert(
            "access".to_string(),
            ModuleOverrides {
                sinks: Some(vec!["access_file".to_string()]),
                ..ModuleOverrides::default()
            },
        );

        Self {
            default: Some(vec!["stderr".to_string(), "app_file".to_string()]),
            sinks,
            modules,
            ..Self::default()
        }
    }

    /// Applies `higher` on top of `self`, field by field.
    pub(crate) fn overlay(&mut self, higher: Self) {
        overlay(&mut self.level, higher.level);
        overlay(&mut self.format, higher.format);
        overlay(&mut self.rotate, higher.rotate);
        overlay(&mut self.ansi, higher.ansi);
        overlay(&mut self.on_error, higher.on_error);
        overlay(&mut self.default, higher.default);
        overlay_sinks(&mut self.sinks, higher.sinks);
        overlay_modules(&mut self.modules, higher.modules);
    }
}

impl SinkOverrides {
    fn overlay(&mut self, higher: Self) {
        overlay(&mut self.kind, higher.kind);
        overlay(&mut self.level, higher.level);
        overlay(&mut self.format, higher.format);
        overlay(&mut self.rotate, higher.rotate);
        overlay(&mut self.ansi, higher.ansi);
        overlay(&mut self.file, higher.file);
        overlay(&mut self.filename, higher.filename);
    }
}

impl ModuleOverrides {
    fn overlay(&mut self, higher: Self) {
        overlay(&mut self.level, higher.level);
        overlay(&mut self.sinks, higher.sinks);
    }
}

fn overlay<T>(lower: &mut Option<T>, higher: Option<T>) {
    if higher.is_some() {
        *lower = higher;
    }
}

fn overlay_sinks(
    lower: &mut BTreeMap<String, SinkOverrides>,
    higher: BTreeMap<String, SinkOverrides>,
) {
    for (name, sink) in higher {
        lower.entry(name).or_default().overlay(sink);
    }
}

fn overlay_modules(
    lower: &mut BTreeMap<String, ModuleOverrides>,
    higher: BTreeMap<String, ModuleOverrides>,
) {
    for (name, module) in higher {
        lower.entry(name).or_default().overlay(module);
    }
}

impl LogOverrides {
    /// Merges the built-in defaults with `self` and validates the result.
    pub(crate) fn resolve(self, base: &Path, log_dir: &Path) -> Result<LogConfig, Box<dyn Error>> {
        let mut merged = Self::builtin_defaults();
        merged.overlay(self);
        merged.resolve_merged(base, log_dir)
    }

    fn resolve_merged(self, base: &Path, log_dir: &Path) -> Result<LogConfig, Box<dyn Error>> {
        let level = self.level.unwrap_or_default();
        let format = self.format.unwrap_or_default();
        let rotate = self.rotate.unwrap_or_default();
        let ansi = self.ansi.unwrap_or_default();
        let on_error = self.on_error.unwrap_or_default();

        for name in self.sinks.keys() {
            validate_name("log.sinks", name)?;
        }
        for name in self.modules.keys() {
            validate_name("log.modules", name)?;
            if !MODULES.contains(&name.as_str()) && !MODULE_ALIASES.contains(&name.as_str()) {
                return Err(unknown_module(name).into());
            }
        }

        let default = validate_sink_list(
            "log.default",
            self.default
                .unwrap_or_else(|| vec!["stderr".to_string(), "app_file".to_string()]),
        )?;

        let mut sinks = BTreeMap::new();
        let mut files: BTreeMap<PathBuf, String> = BTreeMap::new();

        for (name, sink) in &self.sinks {
            let kind = sink
                .kind
                .ok_or_else(|| format!("log.sinks.{name}.type is required"))?;

            let path = match kind {
                SinkKind::File => match (&sink.file, &sink.filename) {
                    (Some(_), Some(_)) => {
                        return Err(format!(
                            "log.sinks.{name}: use either `file` or `filename`, not both"
                        )
                        .into());
                    }
                    (None, None) => {
                        return Err(format!(
                            "log.sinks.{name}: type = \"file\" needs `file` or `filename`"
                        )
                        .into());
                    }
                    (Some(file), None) => {
                        if file.as_os_str().is_empty() {
                            return Err(format!("log.sinks.{name}.file must not be empty").into());
                        }
                        Some(resolve_path(base, file.clone()))
                    }
                    (None, Some(filename)) => {
                        validate_filename(name, filename)?;
                        Some(log_dir.join(filename))
                    }
                },
                SinkKind::Stderr | SinkKind::Stdout => {
                    if sink.file.is_some() || sink.filename.is_some() {
                        return Err(format!(
                            "log.sinks.{name}: `file` and `filename` are only valid for type = \"file\""
                        )
                        .into());
                    }
                    None
                }
            };

            if let Some(path) = &path
                && let Some(other) = files.insert(path.clone(), name.clone())
            {
                return Err(format!(
                    "log.sinks.{other} and log.sinks.{name} both write to `{}`",
                    path.display()
                )
                .into());
            }

            let sink_level = sink.level.unwrap_or(level);
            let sink_format = sink.format.unwrap_or(format);
            let sink_rotate = sink.rotate.unwrap_or(rotate);
            let sink_ansi = if kind == SinkKind::File || sink_format == Format::Json {
                Ansi::Never
            } else {
                sink.ansi.unwrap_or(ansi)
            };

            sinks.insert(
                name.clone(),
                SinkConfig {
                    kind,
                    level: sink_level,
                    format: sink_format,
                    rotate: sink_rotate,
                    ansi: sink_ansi,
                    path,
                },
            );
        }

        for sink in &default {
            if !sinks.contains_key(sink) {
                return Err(format!("log.default references unknown sink `{sink}`").into());
            }
        }

        let preview = self.modules.get("preview");
        let mut modules = BTreeMap::new();

        for name in MODULES {
            let own = self.modules.get(*name);
            let group = if *name == "thumbnail" || *name == "transcode" {
                preview
            } else {
                None
            };

            let module_level = own
                .and_then(|module| module.level)
                .or_else(|| group.and_then(|module| module.level))
                .unwrap_or(level);
            let module_sinks = own
                .and_then(|module| module.sinks.clone())
                .or_else(|| group.and_then(|module| module.sinks.clone()))
                .unwrap_or_else(|| default.clone());
            let module_sinks =
                validate_sink_list(&format!("log.modules.{name}.sinks"), module_sinks)?;

            for sink in &module_sinks {
                if !sinks.contains_key(sink) {
                    return Err(format!(
                        "log.modules.{name}.sinks references unknown sink `{sink}`"
                    )
                    .into());
                }
            }

            modules.insert(
                (*name).to_string(),
                ModuleConfig {
                    level: module_level,
                    sinks: module_sinks,
                },
            );
        }

        for (name, sink) in &sinks {
            if sink.kind != SinkKind::File && matches!(sink.format, Format::Csv | Format::Tabbed) {
                return Err(format!(
                    "log.sinks.{name}.format = \"{}\" is only valid for type = \"file\"",
                    sink.format
                )
                .into());
            }
            if sink.format == Format::Tabbed {
                let used = modules
                    .values()
                    .any(|module| module.sinks.iter().any(|sink| sink == name));
                if !used {
                    continue;
                }

                let access = modules
                    .get("access")
                    .is_some_and(|module| module.sinks.iter().any(|sink| sink == name));
                let only_access = modules.iter().all(|(module, config)| {
                    module == "access" || !config.sinks.iter().any(|sink| sink == name)
                });
                if !access || !only_access {
                    return Err(format!(
                        "log.sinks.{name}.format = \"tabbed\" is only valid for access-only sinks"
                    )
                    .into());
                }
            }
        }

        Ok(LogConfig {
            level,
            format,
            rotate,
            ansi,
            default,
            on_error,
            sinks,
            modules,
        })
    }
}

fn validate_name(kind: &str, name: &str) -> Result<(), Box<dyn Error>> {
    let valid = !name.is_empty()
        && name.len() <= 64
        && name.as_bytes()[0].is_ascii_lowercase()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        && !name.contains("__");

    if !valid {
        return Err(format!(
            "{kind} name `{name}` must match [a-z][a-z0-9_]* and must not contain `__`"
        )
        .into());
    }

    Ok(())
}

fn validate_sink_list(key: &str, values: Vec<String>) -> Result<Vec<String>, Box<dyn Error>> {
    if values.is_empty() {
        return Err(
            format!("{key} must not be empty; set level = \"off\" to disable logging").into(),
        );
    }

    let mut seen = BTreeSet::new();
    let mut cleaned = Vec::with_capacity(values.len());

    for value in values {
        let value = value.trim();
        if value.is_empty() {
            return Err(format!("{key} must not contain empty entries").into());
        }
        validate_name(key, value)?;
        if !seen.insert(value.to_string()) {
            return Err(format!("{key} contains duplicate sink `{value}`").into());
        }
        cleaned.push(value.to_string());
    }

    Ok(cleaned)
}

fn unknown_module(name: &str) -> String {
    format!(
        "log.modules.{name}: unknown module (known: {}; aliases: {})",
        MODULES.join(", "),
        MODULE_ALIASES.join(", ")
    )
}

fn validate_filename(name: &str, filename: &str) -> Result<(), Box<dyn Error>> {
    let invalid = filename.is_empty()
        || filename == "."
        || filename == ".."
        || filename
            .chars()
            .any(|ch| matches!(ch, '/' | '\\' | ':' | '\0'));

    if invalid {
        return Err(format!(
            "log.sinks.{name}.filename must be a plain file name without path separators"
        )
        .into());
    }

    Ok(())
}

/// Reads every `LOG_*` variable. Unknown names and fields are errors so a typo
/// cannot silently change which sink receives an event.
pub(crate) fn env_overrides() -> Result<LogOverrides, Box<dyn Error>> {
    let mut overrides = LogOverrides::default();

    for (key, value) in std::env::vars_os() {
        let Some(key) = key.to_str() else {
            continue;
        };
        if !key.starts_with("LOG_") {
            continue;
        }
        let value = value.to_string_lossy();
        apply_env_var(&mut overrides, key, &value)?;
    }

    Ok(overrides)
}

fn apply_env_var(
    overrides: &mut LogOverrides,
    key: &str,
    value: &str,
) -> Result<(), Box<dyn Error>> {
    match key {
        "LOG_LEVEL" => {
            overrides.level = Some(parse_env_value(key, value)?);
            return Ok(());
        }
        "LOG_FORMAT" => {
            overrides.format = Some(parse_env_value(key, value)?);
            return Ok(());
        }
        "LOG_ROTATE" => {
            overrides.rotate = Some(parse_env_value(key, value)?);
            return Ok(());
        }
        "LOG_ANSI" => {
            overrides.ansi = Some(parse_env_value(key, value)?);
            return Ok(());
        }
        "LOG_ON_ERROR" => {
            overrides.on_error = Some(parse_env_value(key, value)?);
            return Ok(());
        }
        "LOG_DEFAULT" => {
            let list = split_list(value);
            if list.is_empty() {
                return Err(format!(
                    "{key} must not be empty; set LOG_LEVEL=off to disable logging"
                )
                .into());
            }
            overrides.default = Some(list);
            return Ok(());
        }
        _ => {}
    }

    if let Some(rest) = key.strip_prefix("LOG_SINK__") {
        let mut parts = rest.split("__");
        let name = parts.next().unwrap_or_default().to_ascii_lowercase();
        let field = parts.next().unwrap_or_default().to_ascii_uppercase();

        if parts.next().is_some() || name.is_empty() || field.is_empty() {
            return Err(format!(
                "invalid logging variable `{key}`; expected LOG_SINK__NAME__FIELD"
            )
            .into());
        }
        validate_name("log.sinks", &name)?;

        let sink = overrides.sinks.entry(name).or_default();
        match field.as_str() {
            "TYPE" => sink.kind = Some(parse_env_value(key, value)?),
            "LEVEL" => sink.level = Some(parse_env_value(key, value)?),
            "FORMAT" => sink.format = Some(parse_env_value(key, value)?),
            "ROTATE" => sink.rotate = Some(parse_env_value(key, value)?),
            "ANSI" => sink.ansi = Some(parse_env_value(key, value)?),
            "FILE" => sink.file = Some(PathBuf::from(value)),
            "FILENAME" => sink.filename = Some(value.to_string()),
            _ => return Err(format!("unknown sink field `{field}` in `{key}`").into()),
        }
        return Ok(());
    }

    if let Some(rest) = key.strip_prefix("LOG_MODULE__") {
        let mut parts = rest.split("__");
        let name = parts.next().unwrap_or_default().to_ascii_lowercase();
        let field = parts.next().unwrap_or_default().to_ascii_uppercase();

        if parts.next().is_some() || name.is_empty() || field.is_empty() {
            return Err(format!(
                "invalid logging variable `{key}`; expected LOG_MODULE__NAME__FIELD"
            )
            .into());
        }
        validate_name("log.modules", &name)?;
        if !MODULES.contains(&name.as_str()) && !MODULE_ALIASES.contains(&name.as_str()) {
            return Err(unknown_module(&name).into());
        }

        let module = overrides.modules.entry(name).or_default();
        match field.as_str() {
            "LEVEL" => module.level = Some(parse_env_value(key, value)?),
            "SINKS" => {
                let list = split_list(value);
                if list.is_empty() {
                    return Err(format!("{key} must not be empty").into());
                }
                module.sinks = Some(list);
            }
            _ => return Err(format!("unknown module field `{field}` in `{key}`").into()),
        }
        return Ok(());
    }

    Err(format!("unknown logging variable `{key}`").into())
}

fn parse_env_value<T>(key: &str, value: &str) -> Result<T, Box<dyn Error>>
where
    T: FromStr,
    T::Err: fmt::Display,
{
    value
        .parse()
        .map_err(|err| format!("invalid {key} `{value}`: {err}").into())
}

/// Applies one `--log-sink <NAME>.<FIELD>=<VALUE>` argument.
pub(crate) fn apply_cli_sink(
    overrides: &mut LogOverrides,
    raw: &str,
) -> Result<(), Box<dyn Error>> {
    let (path, value) = raw
        .split_once('=')
        .ok_or_else(|| "expected --log-sink <NAME>.<FIELD>=<VALUE>".to_string())?;
    let (name, field) = path
        .split_once('.')
        .ok_or_else(|| "expected --log-sink <NAME>.<FIELD>=<VALUE>".to_string())?;

    validate_name("log.sinks", name)?;
    let sink = overrides.sinks.entry(name.to_string()).or_default();

    match field.to_ascii_lowercase().as_str() {
        "type" => sink.kind = Some(parse_cli_value("type", value)?),
        "level" => sink.level = Some(parse_cli_value("level", value)?),
        "format" => sink.format = Some(parse_cli_value("format", value)?),
        "rotate" => sink.rotate = Some(parse_cli_value("rotate", value)?),
        "ansi" => sink.ansi = Some(parse_cli_value("ansi", value)?),
        "file" => sink.file = Some(PathBuf::from(value)),
        "filename" => sink.filename = Some(value.to_string()),
        _ => {
            return Err(format!(
                "unknown sink field `{field}`; expected type, level, format, rotate, ansi, file, filename"
            )
            .into());
        }
    }

    Ok(())
}

/// Applies one `--log-module <NAME>.<FIELD>=<VALUE>` argument.
pub(crate) fn apply_cli_module(
    overrides: &mut LogOverrides,
    raw: &str,
) -> Result<(), Box<dyn Error>> {
    let (path, value) = raw
        .split_once('=')
        .ok_or_else(|| "expected --log-module <NAME>.<FIELD>=<VALUE>".to_string())?;
    let (name, field) = path
        .split_once('.')
        .ok_or_else(|| "expected --log-module <NAME>.<FIELD>=<VALUE>".to_string())?;

    validate_name("log.modules", name)?;
    if !MODULES.contains(&name) && !MODULE_ALIASES.contains(&name) {
        return Err(unknown_module(name).into());
    }

    let module = overrides.modules.entry(name.to_string()).or_default();
    match field.to_ascii_lowercase().as_str() {
        "level" => module.level = Some(parse_cli_value("level", value)?),
        "sinks" => {
            let list = split_list(value);
            if list.is_empty() {
                return Err(format!("--log-module {name}.sinks must not be empty").into());
            }
            module.sinks = Some(list);
        }
        _ => {
            return Err(format!("unknown module field `{field}`; expected level or sinks").into());
        }
    }

    Ok(())
}

fn parse_cli_value<T>(field: &str, value: &str) -> Result<T, Box<dyn Error>>
where
    T: FromStr,
    T::Err: fmt::Display,
{
    value
        .parse()
        .map_err(|err| format!("invalid `{field}` value `{value}`: {err}").into())
}

fn split_list(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect()
}

/// The `[log]` block written into a new `server.toml`.
pub(crate) const DEFAULT_TOML: &str = r#"[log]
level = "info"
# text | json | csv (file only) | tabbed (access-only file sink)
format = "text"
# daily/hourly files put the timestamp between the name and the extension,
# for example wepics.2026-12-04.log
rotate = "daily"
ansi = "auto"
on_error = "warn"
default = ["stderr", "app_file"]
# Modules: core, http, access, db, indexer, thumbnail, transcode, storage.
# `preview` is an alias for thumbnail + transcode. `access` defaults to
# access_file; other modules use `default`. Example:
# [log.modules.indexer]
# level = "debug"

[log.sinks.stderr]
type = "stderr"
level = "warn"

[log.sinks.app_file]
type = "file"
# filename is relative to data/logs; use file = "..." for a custom path.
filename = "wepics.log"

[log.sinks.access_file]
type = "file"
filename = "access.log"
format = "tabbed"

[log.modules.access]
sinks = ["access_file"]

# [log.sinks.stdout]
# type = "stdout"
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DEFAULT_DATA_DIR;

    #[derive(Deserialize)]
    struct Root {
        #[serde(default)]
        log: LogOverrides,
    }

    fn parse(text: &str) -> LogOverrides {
        toml::from_str::<Root>(text).unwrap().log
    }

    fn try_resolve(overrides: LogOverrides) -> Result<LogConfig, Box<dyn Error>> {
        overrides.resolve(Path::new(""), &Path::new("data").join("logs"))
    }

    fn resolve(overrides: LogOverrides) -> LogConfig {
        try_resolve(overrides).unwrap()
    }

    fn names(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn builtin_defaults_are_documented() {
        let log = LogConfig::defaults();

        assert_eq!(log.level, Level::Info);
        assert_eq!(log.format, Format::Text);
        assert_eq!(log.rotate, Rotation::Daily);
        assert_eq!(log.ansi, Ansi::Auto);
        assert_eq!(log.on_error, OnError::Warn);
        assert_eq!(log.default, names(&["stderr", "app_file"]));

        let stderr = &log.sinks["stderr"];
        assert_eq!(stderr.kind, SinkKind::Stderr);
        assert_eq!(stderr.level, Level::Warn);
        assert_eq!(stderr.format, Format::Text);

        assert_eq!(log.sinks["stdout"].kind, SinkKind::Stdout);

        let app = &log.sinks["app_file"];
        assert_eq!(app.kind, SinkKind::File);
        assert_eq!(app.level, Level::Info);
        assert_eq!(
            app.path.as_deref(),
            Some(
                Path::new(DEFAULT_DATA_DIR)
                    .join("logs")
                    .join("wepics.log")
                    .as_path()
            )
        );
        assert_eq!(app.rotate, Rotation::Daily);
        assert_eq!(app.ansi, Ansi::Never);

        assert_eq!(log.sinks["access_file"].format, Format::Tabbed);
        assert_eq!(log.modules["access"].sinks, names(&["access_file"]));
        assert_eq!(log.modules["core"].sinks, names(&["stderr", "app_file"]));
    }

    #[test]
    fn default_toml_matches_builtins() {
        assert_eq!(LogConfig::defaults(), resolve(parse(DEFAULT_TOML)));
    }

    #[test]
    fn sink_fields_inherit_globals() {
        let log = resolve(parse(
            r#"
[log]
level = "debug"
format = "text"
rotate = "hourly"
ansi = "always"

[log.sinks.console]
type = "stdout"
"#,
        ));

        let sink = &log.sinks["console"];
        assert_eq!(sink.level, Level::Debug);
        assert_eq!(sink.format, Format::Text);
        assert_eq!(sink.rotate, Rotation::Hourly);
        assert_eq!(sink.ansi, Ansi::Always);
    }

    #[test]
    fn explicit_sink_fields_win() {
        let log = resolve(parse(
            r#"
[log]
level = "debug"

[log.sinks.stderr]
level = "error"
"#,
        ));

        let sink = &log.sinks["stderr"];
        assert_eq!(sink.kind, SinkKind::Stderr);
        assert_eq!(sink.level, Level::Error);
        assert_eq!(sink.format, Format::Text);
    }

    #[test]
    fn preview_is_a_group_fallback() {
        let log = resolve(parse(
            r#"
[log.modules.preview]
level = "debug"
sinks = ["stdout"]

[log.modules.thumbnail]
level = "trace"
"#,
        ));

        assert_eq!(log.modules["thumbnail"].level, Level::Trace);
        assert_eq!(log.modules["thumbnail"].sinks, names(&["stdout"]));
        assert_eq!(log.modules["transcode"].level, Level::Debug);
        assert_eq!(log.modules["transcode"].sinks, names(&["stdout"]));
    }

    #[test]
    fn file_paths_are_resolved() {
        let log = resolve(parse(
            r#"
[log.sinks.by_name]
type = "file"
filename = "custom.log"

[log.sinks.by_path]
type = "file"
file = "var/log/custom.log"
"#,
        ));

        assert_eq!(
            log.sinks["by_name"].path.as_deref(),
            Some(Path::new("data/logs/custom.log"))
        );
        assert_eq!(
            log.sinks["by_path"].path.as_deref(),
            Some(Path::new("var/log/custom.log"))
        );

        let absolute = std::env::temp_dir().join("wepics-absolute.log");
        let mut overrides = LogOverrides::default();
        overrides.sinks.insert(
            "absolute".to_string(),
            SinkOverrides {
                kind: Some(SinkKind::File),
                file: Some(absolute.clone()),
                ..SinkOverrides::default()
            },
        );
        let log = resolve(overrides);
        assert_eq!(
            log.sinks["absolute"].path.as_deref(),
            Some(absolute.as_path())
        );
    }

    #[test]
    fn invalid_sinks_are_rejected() {
        assert!(try_resolve(parse("[log.sinks.x]\ntype = \"file\"")).is_err());
        assert!(
            try_resolve(parse(
                "[log.sinks.x]\ntype = \"file\"\nfile = \"a\"\nfilename = \"b\""
            ))
            .is_err()
        );
        assert!(
            try_resolve(parse(
                "[log.sinks.x]\ntype = \"file\"\nfilename = \"../x.log\""
            ))
            .is_err()
        );
        assert!(
            try_resolve(parse(
                "[log.sinks.x]\ntype = \"file\"\nfilename = \"sub/x.log\""
            ))
            .is_err()
        );
        assert!(try_resolve(parse("[log.sinks.x]\ntype = \"stderr\"\nfile = \"x\"")).is_err());
    }

    #[test]
    fn duplicate_file_paths_are_rejected() {
        let mut overrides = LogOverrides::default();
        overrides.sinks.insert(
            "one".to_string(),
            SinkOverrides {
                kind: Some(SinkKind::File),
                filename: Some("same.log".to_string()),
                ..SinkOverrides::default()
            },
        );
        overrides.sinks.insert(
            "two".to_string(),
            SinkOverrides {
                kind: Some(SinkKind::File),
                filename: Some("same.log".to_string()),
                ..SinkOverrides::default()
            },
        );

        assert!(
            overrides
                .resolve(Path::new(""), &Path::new("data").join("logs"))
                .is_err()
        );
    }

    #[test]
    fn empty_lists_are_rejected() {
        assert!(try_resolve(parse("[log]\ndefault = []")).is_err());
        assert!(try_resolve(parse("[log.modules.core]\nsinks = []")).is_err());
    }

    #[test]
    fn unknown_names_are_rejected() {
        assert!(try_resolve(parse("[log]\ndefault = [\"nope\"]")).is_err());
        assert!(try_resolve(parse("[log.modules.core]\nsinks = [\"nope\"]")).is_err());
        assert!(try_resolve(parse("[log.modules.nope]\nlevel = \"info\"")).is_err());
        assert!(try_resolve(parse("[log.sinks.Bad]\ntype = \"stderr\"")).is_err());
    }

    #[test]
    fn env_variables_map_to_named_sinks_and_modules() {
        let mut overrides = LogOverrides::default();
        apply_env_var(&mut overrides, "LOG_LEVEL", "DEBUG").unwrap();
        apply_env_var(&mut overrides, "LOG_SINK__APP_FILE__LEVEL", "error").unwrap();
        apply_env_var(&mut overrides, "LOG_SINK__APP_FILE__ROTATE", "never").unwrap();
        apply_env_var(
            &mut overrides,
            "LOG_MODULE__INDEXER__SINKS",
            "stderr,app_file",
        )
        .unwrap();
        apply_env_var(&mut overrides, "LOG_MODULE__PREVIEW__LEVEL", "trace").unwrap();

        assert_eq!(overrides.level, Some(Level::Debug));
        assert_eq!(overrides.sinks["app_file"].level, Some(Level::Error));
        assert_eq!(overrides.sinks["app_file"].rotate, Some(Rotation::Never));
        assert_eq!(
            overrides.modules["indexer"].sinks,
            Some(names(&["stderr", "app_file"]))
        );
        assert_eq!(overrides.modules["preview"].level, Some(Level::Trace));

        assert!(apply_env_var(&mut overrides, "LOG_SINK__APP_FILE__LEVL", "x").is_err());
        assert!(apply_env_var(&mut overrides, "LOG_UNKNOWN", "x").is_err());
    }

    #[test]
    fn cli_sink_and_module_fields_are_applied() {
        let mut overrides = LogOverrides::default();
        apply_cli_sink(&mut overrides, "app_file.type=file").unwrap();
        apply_cli_sink(&mut overrides, "app_file.filename=custom.log").unwrap();
        apply_cli_sink(&mut overrides, "app_file.level=debug").unwrap();
        apply_cli_module(&mut overrides, "indexer.level=trace").unwrap();
        apply_cli_module(&mut overrides, "access.sinks=access_file,stderr").unwrap();

        assert_eq!(overrides.sinks["app_file"].kind, Some(SinkKind::File));
        assert_eq!(
            overrides.sinks["app_file"].filename.as_deref(),
            Some("custom.log")
        );
        assert_eq!(overrides.sinks["app_file"].level, Some(Level::Debug));
        assert_eq!(overrides.modules["indexer"].level, Some(Level::Trace));
        assert_eq!(
            overrides.modules["access"].sinks,
            Some(names(&["access_file", "stderr"]))
        );

        assert!(apply_cli_sink(&mut overrides, "app_file.level").is_err());
        assert!(apply_cli_sink(&mut overrides, "app_file.nope=x").is_err());
        assert!(apply_cli_module(&mut overrides, "nope.level=info").is_err());
    }

    #[test]
    fn enums_parse_case_insensitively() {
        assert_eq!("INFO".parse::<Level>().unwrap(), Level::Info);
        assert_eq!("Daily".parse::<Rotation>().unwrap(), Rotation::Daily);
        assert_eq!("OFF".parse::<Level>().unwrap(), Level::Off);
        assert_eq!("CSV".parse::<Format>().unwrap(), Format::Csv);
        assert_eq!("Tabbed".parse::<Format>().unwrap(), Format::Tabbed);
        assert!("verbose".parse::<Level>().is_err());
    }

    #[test]
    fn csv_and_tabbed_are_file_only() {
        assert!(
            try_resolve(parse(
                "[log.sinks.console]\ntype = \"stdout\"\nformat = \"csv\""
            ))
            .is_err()
        );
        assert!(
            try_resolve(parse(
                "[log.sinks.console]\ntype = \"stderr\"\nformat = \"tabbed\""
            ))
            .is_err()
        );
    }

    #[test]
    fn tabbed_requires_an_access_only_sink() {
        let log = resolve(parse(
            r#"
[log]
default = ["stderr"]

[log.sinks.tab]
type = "file"
filename = "access.tab"
format = "tabbed"

[log.modules.access]
sinks = ["tab"]
"#,
        ));
        assert_eq!(log.sinks["tab"].format, Format::Tabbed);

        assert!(
            try_resolve(parse(
                r#"
[log]
default = ["tab"]

[log.sinks.tab]
type = "file"
filename = "all.tab"
format = "tabbed"
"#
            ))
            .is_err()
        );
    }

    #[test]
    fn unknown_fields_are_rejected() {
        assert!(toml::from_str::<Root>("[log]\nlevl = \"info\"").is_err());
    }

    #[test]
    fn on_error_and_ansi_are_resolved() {
        let log = resolve(parse("[log]\non_error = \"fail\""));
        assert_eq!(log.on_error, OnError::Fail);

        let log = resolve(parse(
            r#"
[log]
format = "json"
ansi = "always"

[log.sinks.console]
type = "stdout"
"#,
        ));
        assert_eq!(log.sinks["console"].ansi, Ansi::Never);

        let log = resolve(parse(
            r#"
[log]
ansi = "always"

[log.sinks.file]
type = "file"
filename = "x.log"
"#,
        ));
        assert_eq!(log.sinks["file"].ansi, Ansi::Never);
    }
}
