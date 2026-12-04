//! Runtime logging.
//!
//! The configuration lives in [`crate::config::log`]; this module turns the
//! resolved sinks into `tracing` layers. Every sink gets its own layer with a
//! filter that first maps the event target to a logical module, then checks the
//! module route and the effective level:
//!
//! ```text
//! event <= min(module.level, sink.level)
//! ```
//!
//! `Off` on either side disables the event. File sinks are written through
//! `tracing-appender`'s non-blocking worker; rotation uses local dates so the
//! file name matches the local timestamps inside it. Every file gets a startup
//! marker, and CSV files get their header before the first row.

pub mod access;

mod format;

use std::collections::BTreeSet;
use std::error::Error;
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::Local;
use tracing::Metadata;
use tracing_appender::non_blocking::{NonBlocking, WorkerGuard};
use tracing_subscriber::Registry;
use tracing_subscriber::filter::{LevelFilter, filter_fn};
use tracing_subscriber::fmt;
use tracing_subscriber::layer::{Layer, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;

use crate::config::log::{Ansi, Format, Level, LogConfig, OnError, Rotation, SinkConfig, SinkKind};
use format::{ACCESS_CSV_HEADER, EventFormatter, GENERAL_CSV_HEADER, format_timestamp};

type BoxedLayer = Box<dyn Layer<Registry> + Send + Sync>;

/// Keeps the non-blocking file writers alive for the lifetime of the process.
///
/// Dropping this value flushes the queues; `main` holds it until shutdown.
#[derive(Default)]
pub struct LogGuards {
    _workers: Vec<WorkerGuard>,
}

/// Installs the global `tracing` subscriber described by `cfg`.
///
/// Sinks that cannot be opened are disabled. With `on_error = "warn"` the
/// server keeps starting; with `on_error = "fail"` the first failure is
/// returned. If every active sink fails, a stderr fallback at `warn` is
/// installed so the failure itself is visible.
pub fn init(cfg: &LogConfig) -> Result<LogGuards, Box<dyn Error>> {
    let shared = Arc::new(cfg.clone());
    let mut layers: Vec<BoxedLayer> = Vec::new();
    let mut workers = Vec::new();
    let mut used = BTreeSet::new();

    used.extend(cfg.default.iter().cloned());
    for module in cfg.modules.values() {
        used.extend(module.sinks.iter().cloned());
    }

    let started = format_timestamp();
    let mut attempted = false;
    let mut failures = Vec::new();

    for name in used {
        let Some(sink) = cfg.sinks.get(&name) else {
            // Resolution validates every reference; this is only a safety net.
            continue;
        };
        if sink.level == Level::Off {
            continue;
        }
        attempted = true;
        let access_only = sink_is_access_only(cfg, &name);

        match sink.kind {
            SinkKind::Stderr => {
                write_stream_marker(
                    &mut std::io::stderr(),
                    &name,
                    sink,
                    &started,
                    cfg.on_error,
                    &mut failures,
                )?;
                let ansi = ansi_enabled(sink, std::io::stderr().is_terminal());
                layers.push(build_layer(
                    std::io::stderr,
                    &name,
                    sink,
                    ansi,
                    access_only,
                    &shared,
                ));
            }
            SinkKind::Stdout => {
                write_stream_marker(
                    &mut std::io::stdout(),
                    &name,
                    sink,
                    &started,
                    cfg.on_error,
                    &mut failures,
                )?;
                let ansi = ansi_enabled(sink, std::io::stdout().is_terminal());
                layers.push(build_layer(
                    std::io::stdout,
                    &name,
                    sink,
                    ansi,
                    access_only,
                    &shared,
                ));
            }
            SinkKind::File => match file_writer(sink, access_only, &started) {
                Ok((writer, guard)) => {
                    workers.push(guard);
                    layers.push(build_layer(
                        writer,
                        &name,
                        sink,
                        false,
                        access_only,
                        &shared,
                    ));
                }
                Err(err) => {
                    let message = format!("log sink `{name}` is unavailable: {err}");
                    if cfg.on_error == OnError::Fail {
                        return Err(message.into());
                    }
                    failures.push(message);
                }
            },
        }
    }

    for failure in &failures {
        eprintln!("warning: {failure}");
    }

    if layers.is_empty() && attempted {
        eprintln!("warning: no log sink is available; falling back to stderr at warn level");
        let layer = fmt::layer()
            .with_writer(std::io::stderr)
            .event_format(EventFormatter {
                format: Format::Text,
                ansi: stderr_ansi(),
                access_only: false,
            })
            .with_filter(LevelFilter::WARN);
        layers.push(Box::new(layer));
    }

    tracing_subscriber::registry()
        .with(layers)
        .try_init()
        .map_err(|err| format!("cannot initialize logging: {err}"))?;

    Ok(LogGuards { _workers: workers })
}

fn build_layer<W>(
    writer: W,
    name: &str,
    sink: &SinkConfig,
    ansi: bool,
    access_only: bool,
    config: &Arc<LogConfig>,
) -> BoxedLayer
where
    W: for<'writer> fmt::MakeWriter<'writer> + Send + Sync + 'static,
{
    let sink_name = name.to_string();
    let sink_level = sink.level;
    let routes = config.clone();
    let filter = move |metadata: &Metadata<'_>| {
        let module = module_for_target(metadata.target());
        let Some(route) = routes.modules.get(module) else {
            return false;
        };
        if !route.sinks.iter().any(|sink| sink == &sink_name) {
            return false;
        }
        allows(event_level(metadata.level()), route.level, sink_level)
    };

    Box::new(
        fmt::layer()
            .with_writer(writer)
            .event_format(EventFormatter {
                format: sink.format,
                ansi,
                access_only,
            })
            .with_filter(filter_fn(filter)),
    )
}

fn file_writer(
    sink: &SinkConfig,
    access_only: bool,
    started: &str,
) -> Result<(NonBlocking, WorkerGuard), Box<dyn Error>> {
    let path = sink
        .path
        .as_deref()
        .ok_or_else(|| "file sink has no path".to_string())?;
    let directory = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let filename = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("`{}` has no valid file name", path.display()))?;

    std::fs::create_dir_all(directory)
        .map_err(|err| format!("cannot create `{}`: {err}", directory.display()))?;

    let (prefix, suffix) = split_filename(filename);
    let header = if sink.format == Format::Csv {
        Some(if access_only {
            ACCESS_CSV_HEADER
        } else {
            GENERAL_CSV_HEADER
        })
    } else {
        None
    };

    let mut writer = LocalFileWriter::new(
        directory.to_path_buf(),
        prefix.to_string(),
        suffix.map(str::to_string),
        sink.rotate,
        header,
    );
    write_startup_marker(&mut writer, sink.format, started)
        .and_then(|()| writer.flush())
        .map_err(|err| {
            format!(
                "cannot write the startup marker to `{}`: {err}",
                path.display()
            )
        })?;

    Ok(tracing_appender::non_blocking(writer))
}

/// Appends to a file that rotates on local-time day/hour boundaries.
///
/// `tracing-appender` rotates in UTC; the log timestamps here use the local
/// offset, so the file name must follow local time as well. The writer is used
/// by `tracing-appender`'s non-blocking worker, so it only sees one thread.
struct LocalFileWriter {
    directory: PathBuf,
    prefix: String,
    suffix: Option<String>,
    rotation: Rotation,
    header: Option<&'static str>,
    period: String,
    file: Option<BufWriter<File>>,
}

impl LocalFileWriter {
    fn new(
        directory: PathBuf,
        prefix: String,
        suffix: Option<String>,
        rotation: Rotation,
        header: Option<&'static str>,
    ) -> Self {
        Self {
            directory,
            prefix,
            suffix,
            rotation,
            header,
            period: String::new(),
            file: None,
        }
    }

    fn open_for(&mut self, period: &str) -> std::io::Result<()> {
        let current =
            self.file.is_some() && (self.rotation == Rotation::Never || period == self.period);
        if current {
            return Ok(());
        }

        self.flush()?;

        let name = local_file_name(&self.prefix, period, self.suffix.as_deref(), self.rotation);
        let path = self.directory.join(name);
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let mut file = BufWriter::new(file);

        if let Some(header) = self.header
            && file.get_ref().metadata()?.len() == 0
        {
            file.write_all(header.as_bytes())?;
        }

        self.file = Some(file);
        self.period = period.to_string();
        Ok(())
    }
}

impl Write for LocalFileWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let period = local_period(self.rotation);
        self.open_for(&period)?;
        self.file
            .as_mut()
            .expect("file is open after open_for")
            .write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        if let Some(file) = self.file.as_mut() {
            file.flush()?;
        }
        Ok(())
    }
}

fn write_startup_marker<W: Write>(
    writer: &mut W,
    format: Format,
    started: &str,
) -> std::io::Result<()> {
    match format {
        Format::Text => writeln!(writer, "{started}  INFO server: server started"),
        Format::Json => {
            let object = serde_json::json!({
                "timestamp": started,
                "level": "INFO",
                "module": "server",
                "target": "server",
                "fields": {"message": "server started"}
            });
            writeln!(writer, "{object}")
        }
        Format::Csv | Format::Tabbed => {
            writeln!(writer, "# wepics-server started {started}")
        }
    }
}

fn write_stream_marker<W: Write>(
    writer: &mut W,
    name: &str,
    sink: &SinkConfig,
    started: &str,
    on_error: OnError,
    failures: &mut Vec<String>,
) -> Result<(), Box<dyn Error>> {
    if let Err(err) =
        write_startup_marker(writer, sink.format, started).and_then(|()| writer.flush())
    {
        let message = format!("log sink `{name}` startup marker failed: {err}");
        if on_error == OnError::Fail {
            return Err(message.into());
        }
        failures.push(message);
    }
    Ok(())
}

fn split_filename(filename: &str) -> (&str, Option<&str>) {
    match filename.rsplit_once('.') {
        Some((prefix, suffix)) if !prefix.is_empty() && !suffix.is_empty() => {
            (prefix, Some(suffix))
        }
        _ => (filename, None),
    }
}

fn local_period(rotation: Rotation) -> String {
    match rotation {
        Rotation::Never => String::new(),
        Rotation::Hourly => Local::now().format("%Y-%m-%d-%H").to_string(),
        Rotation::Daily => Local::now().format("%Y-%m-%d").to_string(),
    }
}

fn local_file_name(prefix: &str, period: &str, suffix: Option<&str>, rotation: Rotation) -> String {
    let base = if rotation == Rotation::Never {
        prefix.to_string()
    } else {
        format!("{prefix}.{period}")
    };

    match suffix {
        Some(suffix) => format!("{base}.{suffix}"),
        None => base,
    }
}

fn sink_is_access_only(cfg: &LogConfig, name: &str) -> bool {
    let mut access = false;
    for (module, config) in &cfg.modules {
        if config.sinks.iter().any(|sink| sink == name) {
            if module != "access" {
                return false;
            }
            access = true;
        }
    }
    access
}

fn allows(event: Level, module: Level, sink: Level) -> bool {
    event <= module && event <= sink
}

fn event_level(level: &tracing::Level) -> Level {
    if *level == tracing::Level::ERROR {
        Level::Error
    } else if *level == tracing::Level::WARN {
        Level::Warn
    } else if *level == tracing::Level::INFO {
        Level::Info
    } else if *level == tracing::Level::DEBUG {
        Level::Debug
    } else {
        Level::Trace
    }
}

fn ansi_enabled(sink: &SinkConfig, terminal: bool) -> bool {
    match sink.ansi {
        Ansi::Always => true,
        Ansi::Never => false,
        Ansi::Auto => terminal && no_color(),
    }
}

fn stderr_ansi() -> bool {
    std::io::stderr().is_terminal() && no_color()
}

fn no_color() -> bool {
    std::env::var_os("NO_COLOR").is_none()
}

/// Maps a `tracing` target to the logical module from `[log.modules]`.
///
/// The longest matching prefix wins, so `controllers::v1::thumb` beats
/// `controllers`.
pub fn module_for_target(target: &str) -> &'static str {
    const TARGETS: &[(&str, &str)] = &[
        ("wepics_server::access", "access"),
        ("wepics_server::controllers::v1::thumb", "thumbnail"),
        ("wepics_server::controllers::v1::transc", "transcode"),
        ("wepics_server::http", "http"),
        ("wepics_server::db", "db"),
        ("wepics_server::core", "core"),
        ("wepics_server::controllers", "http"),
        ("wepics_server::routes", "http"),
        ("wepics_server::layers::static_cache", "storage"),
        ("wepics_server::layers", "http"),
        ("wepics_server::cors", "http"),
        ("wepics_server::error", "http"),
        ("wepics_server::models", "db"),
        ("wepics_server::resolvers", "db"),
        ("wepics_server::indexer", "indexer"),
        ("wepics_server::hubs::indexer", "indexer"),
        ("wepics_server::hubs::sync_tracker", "indexer"),
        ("wepics_server::hubs::thumb", "thumbnail"),
        ("wepics_server::hubs::transcode", "transcode"),
        ("wepics_server::helpers::thumb", "thumbnail"),
        ("wepics_server::helpers::animation", "thumbnail"),
        ("wepics_server::helpers::video", "transcode"),
        ("wepics_server::storage", "storage"),
        ("wepics_server", "core"),
        ("sqlx", "db"),
        ("axum", "http"),
        ("tower_http", "http"),
        ("hyper", "http"),
        ("h2", "http"),
        ("vips", "thumbnail"),
        ("lofty", "indexer"),
        ("mp4parse", "indexer"),
        ("matroska", "indexer"),
        ("imagesize", "indexer"),
    ];

    let mut best_len = 0;
    let mut best = "core";

    for (prefix, module) in TARGETS {
        let matches = target == *prefix
            || target
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with("::"));
        if matches && prefix.len() > best_len {
            best_len = prefix.len();
            best = module;
        }
    }

    best
}

/// Query keys whose values must never be written to the access log.
const REDACTED_QUERY_KEYS: &[&str] = &["sign"];

/// Replaces the value of every sensitive query parameter with `***`.
pub fn redact_query(query: &str) -> String {
    if query.is_empty() {
        return String::new();
    }

    query
        .split('&')
        .map(|pair| {
            let key = pair.split_once('=').map_or(pair, |(key, _)| key);
            if REDACTED_QUERY_KEYS
                .iter()
                .any(|secret| key.eq_ignore_ascii_case(secret))
            {
                format!("{key}=***")
            } else {
                pair.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_map_to_logical_modules() {
        assert_eq!(module_for_target("wepics_server::indexer"), "indexer");
        assert_eq!(module_for_target("wepics_server::indexer::sync"), "indexer");
        assert_eq!(
            module_for_target("wepics_server::hubs::thumb::workers"),
            "thumbnail"
        );
        assert_eq!(
            module_for_target("wepics_server::controllers::v1::thumb"),
            "thumbnail"
        );
        assert_eq!(
            module_for_target("wepics_server::controllers::v1::media"),
            "http"
        );
        assert_eq!(module_for_target("wepics_server::access"), "access");
        assert_eq!(module_for_target("sqlx::query"), "db");
        assert_eq!(module_for_target("tower_http::trace"), "http");
        assert_eq!(module_for_target("unknown"), "core");
        assert_eq!(module_for_target("wepics_server_extra"), "core");
    }

    #[test]
    fn level_filter_uses_the_more_restrictive_side() {
        assert!(allows(Level::Info, Level::Debug, Level::Info));
        assert!(!allows(Level::Debug, Level::Debug, Level::Info));
        assert!(!allows(Level::Debug, Level::Info, Level::Debug));
        assert!(allows(Level::Error, Level::Info, Level::Warn));
        assert!(!allows(Level::Info, Level::Off, Level::Info));
        assert!(!allows(Level::Info, Level::Info, Level::Off));
    }

    #[test]
    fn sensitive_query_values_are_redacted() {
        assert_eq!(
            redact_query("album=42&sign=secret&size=large"),
            "album=42&sign=***&size=large"
        );
        assert_eq!(redact_query("Sign=secret"), "Sign=***");
        assert_eq!(redact_query("sign"), "sign=***");
        assert_eq!(redact_query("sign=a&sign=b"), "sign=***&sign=***");
        assert_eq!(redact_query("token=keep"), "token=keep");
        assert_eq!(redact_query(""), "");
    }

    #[test]
    fn log_file_name_time_sits_between_name_and_extension() {
        assert_eq!(split_filename("wepics.log"), ("wepics", Some("log")));
        assert_eq!(split_filename("app.json.log"), ("app.json", Some("log")));
        assert_eq!(split_filename("wepics"), ("wepics", None));
        assert_eq!(
            local_file_name("wepics", "2026-12-04", Some("log"), Rotation::Daily),
            "wepics.2026-12-04.log"
        );
        assert_eq!(
            local_file_name("wepics", "", Some("log"), Rotation::Never),
            "wepics.log"
        );
    }

    #[test]
    fn csv_header_is_written_once_for_a_new_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.csv");
        let mut writer = LocalFileWriter::new(
            dir.path().to_path_buf(),
            "app".to_string(),
            Some("csv".to_string()),
            Rotation::Never,
            Some("header\n"),
        );

        writer.write_all(b"row\n").unwrap();
        writer.flush().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "header\nrow\n");
    }

    #[test]
    fn startup_markers_match_the_sink_format() {
        let started = "2026-12-04 13:49:25.352 +0700";

        let mut text = Vec::new();
        write_startup_marker(&mut text, Format::Text, started).unwrap();
        assert!(
            String::from_utf8(text)
                .unwrap()
                .contains("INFO server: server started")
        );

        let mut json = Vec::new();
        write_startup_marker(&mut json, Format::Json, started).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(value["fields"]["message"], "server started");
        assert_eq!(value["timestamp"], started);

        for format in [Format::Csv, Format::Tabbed] {
            let mut bytes = Vec::new();
            write_startup_marker(&mut bytes, format, started).unwrap();
            assert!(
                String::from_utf8(bytes)
                    .unwrap()
                    .starts_with("# wepics-server started")
            );
        }
    }

    #[test]
    fn csv_header_is_not_repeated_for_an_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.csv");
        std::fs::write(&path, b"old\n").unwrap();

        let mut writer = LocalFileWriter::new(
            dir.path().to_path_buf(),
            "app".to_string(),
            Some("csv".to_string()),
            Rotation::Never,
            Some("header\n"),
        );

        writer.write_all(b"row\n").unwrap();
        writer.flush().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old\nrow\n");
    }
}
