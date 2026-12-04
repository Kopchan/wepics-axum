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
//! `tracing-appender`, so the configured `daily`/`hourly` rotation works without
//! blocking the async runtime.

pub mod access;

use std::collections::BTreeSet;
use std::error::Error;
use std::io::IsTerminal;
use std::path::Path;
use std::sync::Arc;

use tracing::Metadata;
use tracing_appender::non_blocking::{NonBlocking, WorkerGuard};
use tracing_appender::rolling::{RollingFileAppender, Rotation as AppRotation};
use tracing_subscriber::Registry;
use tracing_subscriber::filter::{LevelFilter, filter_fn};
use tracing_subscriber::fmt;
use tracing_subscriber::layer::{Layer, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;

use crate::config::log::{Ansi, Format, Level, LogConfig, OnError, Rotation, SinkConfig, SinkKind};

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

        match sink.kind {
            SinkKind::Stderr => {
                let ansi = ansi_enabled(sink, std::io::stderr().is_terminal());
                layers.push(build_layer(std::io::stderr, &name, sink, ansi, &shared));
            }
            SinkKind::Stdout => {
                let ansi = ansi_enabled(sink, std::io::stdout().is_terminal());
                layers.push(build_layer(std::io::stdout, &name, sink, ansi, &shared));
            }
            SinkKind::File => match file_writer(sink) {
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
            .with_ansi(stderr_ansi())
            .with_target(true)
            .with_timer(fmt::time::ChronoUtc::rfc_3339())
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

    match sink.format {
        Format::Text => Box::new(
            fmt::layer()
                .with_writer(writer)
                .with_ansi(ansi)
                .with_target(true)
                .with_timer(fmt::time::ChronoUtc::rfc_3339())
                .with_filter(filter_fn(filter)),
        ),
        Format::Json => Box::new(
            fmt::layer()
                .json()
                .with_writer(writer)
                .with_ansi(ansi)
                .with_target(true)
                .with_timer(fmt::time::ChronoUtc::rfc_3339())
                .with_filter(filter_fn(filter)),
        ),
    }
}

fn file_writer(sink: &SinkConfig) -> Result<(NonBlocking, WorkerGuard), Box<dyn Error>> {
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

    let rotation = match sink.rotate {
        Rotation::Never => AppRotation::NEVER,
        Rotation::Hourly => AppRotation::HOURLY,
        Rotation::Daily => AppRotation::DAILY,
    };
    let appender = RollingFileAppender::builder()
        .rotation(rotation)
        .filename_prefix(filename)
        .build(directory)
        .map_err(|err| format!("cannot open `{}`: {err}", path.display()))?;

    Ok(tracing_appender::non_blocking(appender))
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
}
