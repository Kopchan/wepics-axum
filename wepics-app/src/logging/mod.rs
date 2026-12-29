//! Runtime logging for the desktop app.
//!
//! The configuration shape and sink behaviour mirror the server: named sinks,
//! module routing, field-by-field inheritance, local-time daily/hourly file
//! rotation and the same text/json/csv/CSV event formatting.

pub(crate) mod config;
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

use config::{Ansi, Format, Level, LogConfig, OnError, Rotation, SinkConfig, SinkKind};
use format::{EventFormatter, GENERAL_CSV_HEADER, format_timestamp};

type BoxedLayer = Box<dyn Layer<Registry> + Send + Sync>;

/// Keeps the non-blocking file writers alive for the lifetime of the process.
pub(crate) struct LogGuards {
    _workers: Vec<WorkerGuard>,
}

/// Installs the global `tracing` subscriber described by `cfg`.
pub(crate) fn init(cfg: &LogConfig) -> Result<LogGuards, Box<dyn Error>> {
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
            continue;
        };
        if sink.level == Level::Off {
            continue;
        }
        attempted = true;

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
                layers.push(build_layer(std::io::stderr, &name, sink, ansi, &shared));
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
                layers.push(build_layer(std::io::stdout, &name, sink, ansi, &shared));
            }
            SinkKind::File => match file_writer(sink, &started) {
                Ok((writer, guard)) => {
                    workers.push(guard);
                    layers.push(build_layer(writer, &name, sink, false, &shared));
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
                access_only: false,
            })
            .with_filter(filter_fn(filter)),
    )
}

fn file_writer(
    sink: &SinkConfig,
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
    let header = (sink.format == Format::Csv).then_some(GENERAL_CSV_HEADER);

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
        Format::Text => writeln!(writer, "{started}  INFO core: app started"),
        Format::Json => {
            let object = serde_json::json!({
                "timestamp": started,
                "level": "INFO",
                "module": "core",
                "target": "app",
                "fields": {"message": "app started"}
            });
            writeln!(writer, "{object}")
        }
        Format::Csv | Format::Tabbed => {
            writeln!(writer, "# wepics-app started {started}")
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
pub(crate) fn module_for_target(target: &str) -> &'static str {
    for module in config::MODULES {
        if target == *module
            || target
                .strip_prefix(module)
                .is_some_and(|rest| rest.starts_with("::"))
        {
            return module;
        }
    }

    const TARGETS: &[(&str, &str)] = &[
        ("wepics_app::thumbnail", "thumbnail"),
        ("wepics_app::transcode", "transcode"),
        ("wepics_app::ipc", "ipc"),
        ("wepics_app::http", "http"),
        ("wepics_app::storage", "storage"),
        ("wepics_app::ui", "ui"),
        ("wepics_protocol", "ipc"),
        ("ureq", "http"),
        ("wepics_app", "core"),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_map_to_logical_modules() {
        assert_eq!(module_for_target("core"), "core");
        assert_eq!(module_for_target("ipc"), "ipc");
        assert_eq!(module_for_target("wepics_app::ipc"), "ipc");
        assert_eq!(module_for_target("wepics_protocol::client"), "ipc");
        assert_eq!(module_for_target("wepics_app::thumbnail"), "thumbnail");
        assert_eq!(module_for_target("wepics_app::backend"), "core");
        assert_eq!(module_for_target("ureq::agent"), "http");
        assert_eq!(module_for_target("unknown"), "core");
    }

    #[test]
    fn level_filter_uses_the_more_restrictive_side() {
        assert!(allows(Level::Info, Level::Debug, Level::Info));
        assert!(!allows(Level::Debug, Level::Debug, Level::Info));
        assert!(!allows(Level::Info, Level::Off, Level::Info));
    }

    #[test]
    fn log_file_name_time_sits_between_name_and_extension() {
        assert_eq!(
            split_filename("wepics-app.log"),
            ("wepics-app", Some("log"))
        );
        assert_eq!(
            local_file_name("wepics-app", "2026-12-29", Some("log"), Rotation::Daily),
            "wepics-app.2026-12-29.log"
        );
        assert_eq!(
            local_file_name("wepics-app", "", Some("log"), Rotation::Never),
            "wepics-app.log"
        );
    }
}
