//! Logging configuration for the desktop app.
//!
//! The `[log]` table has the same shape as `server.toml`: named sinks, module
//! routing and field-by-field inheritance. Values are layered from the file,
//! then `LOG_*` environment variables, then `--log-*` command line flags.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use serde::Deserialize;

/// Replaces the `server`/`Server` component of a path with `app`/`App`.
pub(crate) fn resolve_path(base: &Path, path: PathBuf) -> PathBuf {
    if path.is_absolute() {
        path
    } else {
        base.join(path)
    }
}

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
        pub(crate) enum $name {
            $($variant),+
        }

        impl $name {
            pub(crate) fn as_str(self) -> &'static str {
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

/// Concrete logging modules understood by the app. `preview` is an alias for
/// `thumbnail` and `transcode`.
pub(crate) const MODULES: &[&str] = &[
    "core",
    "http",
    "ipc",
    "ui",
    "thumbnail",
    "transcode",
    "storage",
];

pub(crate) const MODULE_ALIASES: &[&str] = &["preview"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LogConfig {
    pub(crate) level: Level,
    pub(crate) format: Format,
    pub(crate) rotate: Rotation,
    pub(crate) ansi: Ansi,
    pub(crate) default: Vec<String>,
    pub(crate) on_error: OnError,
    pub(crate) sinks: BTreeMap<String, SinkConfig>,
    pub(crate) modules: BTreeMap<String, ModuleConfig>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SinkConfig {
    pub(crate) kind: SinkKind,
    pub(crate) level: Level,
    pub(crate) format: Format,
    pub(crate) rotate: Rotation,
    pub(crate) ansi: Ansi,
    pub(crate) path: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ModuleConfig {
    pub(crate) level: Level,
    pub(crate) sinks: Vec<String>,
}

impl LogConfig {
    /// Built-in configuration without a file, environment or command line.
    #[cfg(test)]
    pub(crate) fn defaults() -> Self {
        LogOverrides::default()
            .resolve(Path::new(""), &Path::new("data").join("logs"))
            .expect("built-in logging defaults are valid")
    }
}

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

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct ModuleOverrides {
    pub(crate) level: Option<Level>,
    pub(crate) sinks: Option<Vec<String>>,
}

impl LogOverrides {
    fn builtin_defaults() -> Self {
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
                filename: Some("wepics-app.log".to_string()),
                ..SinkOverrides::default()
            },
        );

        Self {
            default: Some(vec!["stderr".to_string(), "app_file".to_string()]),
            sinks,
            ..Self::default()
        }
    }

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
                if used {
                    return Err(format!(
                        "log.sinks.{name}.format = \"tabbed\" is not supported by the app"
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

/// Reads every `LOG_*` variable. Unknown names and fields are errors.
pub(crate) fn env_overrides() -> Result<LogOverrides, Box<dyn Error>> {
    let mut overrides = LogOverrides::default();

    for (key, value) in std::env::vars_os() {
        let Some(key) = key.to_str() else {
            continue;
        };
        let value = value.to_string_lossy();
        if !key.starts_with("LOG_") {
            continue;
        }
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

/// The `[log]` block written into a new `app.toml`.
pub(crate) const DEFAULT_TOML: &str = r#"[log]
level = "info"
# text | json | csv (file only)
format = "text"
# daily/hourly files put the timestamp between the name and the extension,
# for example wepics-app.2026-12-29.log
rotate = "daily"
ansi = "auto"
on_error = "warn"
default = ["stderr", "app_file"]
# Modules: core, http, ipc, ui, thumbnail, transcode, storage.
# `preview` is an alias for thumbnail + transcode. Example:
# [log.modules.ipc]
# level = "debug"

[log.sinks.stderr]
type = "stderr"
level = "warn"

[log.sinks.app_file]
type = "file"
# filename is relative to the app logs directory; use file = "..." for a
# custom path.
filename = "wepics-app.log"

# [log.sinks.stdout]
# type = "stdout"
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Root {
        #[serde(default)]
        log: LogOverrides,
    }

    fn parse(text: &str) -> LogOverrides {
        toml::from_str::<Root>(text).unwrap().log
    }

    fn resolve(overrides: LogOverrides) -> LogConfig {
        overrides
            .resolve(Path::new(""), &Path::new("data").join("logs"))
            .unwrap()
    }

    #[test]
    fn default_toml_matches_builtins() {
        assert_eq!(LogConfig::defaults(), resolve(parse(DEFAULT_TOML)));
        let log = LogConfig::defaults();
        assert_eq!(log.level, Level::Info);
        assert_eq!(
            log.sinks["app_file"].path.as_deref(),
            Some(Path::new("data/logs/wepics-app.log"))
        );
        assert_eq!(log.modules["core"].sinks, vec!["stderr", "app_file"]);
    }

    #[test]
    fn preview_alias_and_explicit_module_win() {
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
        assert_eq!(log.modules["transcode"].level, Level::Debug);
        assert_eq!(log.modules["transcode"].sinks, vec!["stdout"]);
    }

    #[test]
    fn invalid_sinks_are_rejected() {
        let err =
            parse("[log.sinks.x]\ntype = \"file\"").resolve(Path::new(""), Path::new("data/logs"));
        assert!(err.is_err());
        let err = parse("[log.sinks.x]\ntype = \"file\"\nfilename = \"../x.log\"")
            .resolve(Path::new(""), Path::new("data/logs"));
        assert!(err.is_err());
    }

    #[test]
    fn env_maps_to_log_fields() {
        let mut overrides = LogOverrides::default();
        apply_env_var(&mut overrides, "LOG_LEVEL", "debug").unwrap();
        apply_env_var(&mut overrides, "LOG_SINK__APP_FILE__LEVEL", "error").unwrap();
        apply_env_var(&mut overrides, "LOG_MODULE__IPC__LEVEL", "trace").unwrap();
        assert_eq!(overrides.level, Some(Level::Debug));
        assert_eq!(overrides.sinks["app_file"].level, Some(Level::Error));
        assert_eq!(overrides.modules["ipc"].level, Some(Level::Trace));
        assert!(apply_env_var(&mut overrides, "LOG_UNKNOWN", "x").is_err());
    }
}
