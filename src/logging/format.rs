//! Event formatting for the four sink formats.
//!
//! `text` and `json` are general-purpose; `csv` writes a header once per file
//! and then one row per event; `tabbed` is the nginx-like access format and is
//! only valid for a sink used exclusively by the `access` module.

use std::fmt;

use chrono::Local;
use serde_json::{Map, Value};
use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber};
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields};
use tracing_subscriber::registry::LookupSpan;

use crate::config::log::Format;

use super::module_for_target;

/// Header written once at the start of a general CSV file.
pub(crate) const GENERAL_CSV_HEADER: &str = "timestamp,level,module,target,message,fields\n";

/// Header written once at the start of an access CSV file.
pub(crate) const ACCESS_CSV_HEADER: &str = "timestamp,ip,host,status,method,bytes_in,bytes_out,duration_ms,uri,user_agent,referer,origin\n";

pub(crate) struct EventFormatter {
    pub format: Format,
    pub ansi: bool,
    pub access_only: bool,
}

impl<S, N> FormatEvent<S, N> for EventFormatter
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        _ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let metadata = event.metadata();
        let timestamp = format_timestamp();
        let level = level_name(metadata.level());
        let module = module_for_target(metadata.target());
        let target = short_target(metadata.target());

        let mut fields = Fields::default();
        event.record(&mut fields);

        match self.format {
            Format::Text => write_text(&mut writer, self.ansi, &timestamp, level, module, &fields),
            Format::Json => write_json(&mut writer, &timestamp, level, module, target, &fields),
            Format::Csv => write_csv(
                &mut writer,
                self.access_only,
                &timestamp,
                level,
                module,
                target,
                &fields,
            ),
            Format::Tabbed => write_tabbed(&mut writer, &timestamp, &fields),
        }
    }
}

fn write_text(
    writer: &mut Writer<'_>,
    ansi: bool,
    timestamp: &str,
    level: &str,
    module: &str,
    fields: &Fields,
) -> fmt::Result {
    if ansi {
        write!(
            writer,
            "{timestamp} {}{level:>5}\x1b[0m \x1b[36m{module}\x1b[0m: ",
            level_color(level)
        )?;
    } else {
        write!(writer, "{timestamp} {level:>5} {module}: ")?;
    }

    writer.write_str(&fields.message)?;
    for (key, value) in &fields.values {
        write!(writer, " {key}={}", scalar_text(value))?;
    }
    writer.write_char('\n')
}

fn write_json(
    writer: &mut Writer<'_>,
    timestamp: &str,
    level: &str,
    module: &str,
    target: &str,
    fields: &Fields,
) -> fmt::Result {
    let mut object = Map::new();
    object.insert(
        "timestamp".to_string(),
        Value::String(timestamp.to_string()),
    );
    object.insert("level".to_string(), Value::String(level.to_string()));
    object.insert("module".to_string(), Value::String(module.to_string()));
    object.insert("target".to_string(), Value::String(target.to_string()));

    let mut values = fields.object();
    if !fields.message.is_empty() {
        let mut with_message = Map::new();
        with_message.insert("message".to_string(), Value::String(fields.message.clone()));
        with_message.extend(values);
        values = with_message;
    }
    object.insert("fields".to_string(), Value::Object(values));

    writer.write_str(&Value::Object(object).to_string())?;
    writer.write_char('\n')
}

fn write_csv(
    writer: &mut Writer<'_>,
    access_only: bool,
    timestamp: &str,
    level: &str,
    module: &str,
    target: &str,
    fields: &Fields,
) -> fmt::Result {
    let columns = if access_only {
        let host = present(fields.text("host"));
        let path = fields.text("path");
        let query = fields.text("query");
        vec![
            timestamp.to_string(),
            present(fields.text("ip")),
            host.clone(),
            fields.number("status").to_string(),
            present(fields.text("method")),
            fields.number("bytes_in").to_string(),
            fields.number("bytes_out").to_string(),
            fields.number("duration_ms").to_string(),
            request_uri(&host, &path, &query),
            present(fields.text("user_agent")),
            present(fields.text("referer")),
            present(fields.text("origin")),
        ]
    } else {
        vec![
            timestamp.to_string(),
            level.to_string(),
            module.to_string(),
            target.to_string(),
            fields.message.clone(),
            Value::Object(fields.object()).to_string(),
        ]
    };

    for (index, column) in columns.iter().enumerate() {
        if index > 0 {
            writer.write_char(',')?;
        }
        writer.write_str(&csv_escape(column))?;
    }
    writer.write_char('\n')
}

fn write_tabbed(writer: &mut Writer<'_>, timestamp: &str, fields: &Fields) -> fmt::Result {
    let host = present(fields.text("host"));
    let path = fields.text("path");
    let query = fields.text("query");

    writeln!(
        writer,
        "{timestamp} \t{} \t{} {} \t↓{} \t↑{} \t{}ms \t{} \t\"{}\" \t{} \t{}",
        present(fields.text("ip")),
        fields.number("status"),
        present(fields.text("method")),
        human_bytes(fields.number("bytes_in")),
        human_bytes(fields.number("bytes_out")),
        fields.number("duration_ms"),
        request_uri(&host, &path, &query),
        sanitize(&present(fields.text("user_agent"))),
        sanitize(&present(fields.text("referer"))),
        sanitize(&present(fields.text("origin"))),
    )
}

fn request_uri(host: &str, path: &str, query: &str) -> String {
    let mut uri = String::with_capacity(host.len() + path.len() + query.len() + 1);
    uri.push_str(host);
    uri.push_str(path);
    if !query.is_empty() {
        uri.push('?');
        uri.push_str(query);
    }
    uri
}

fn csv_escape(value: &str) -> String {
    if value.contains(',') || value.contains('"') || value.contains('\n') || value.contains('\r') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn present(value: String) -> String {
    if value.is_empty() {
        "-".to_string()
    } else {
        value
    }
}

fn sanitize(value: &str) -> String {
    value
        .chars()
        .map(|ch| match ch {
            '\t' | '\r' | '\n' => ' ',
            other => other,
        })
        .collect()
}

fn human_bytes(bytes: u64) -> String {
    const UNITS: &[(&str, u64)] = &[
        ("T", 1 << 40),
        ("G", 1 << 30),
        ("M", 1 << 20),
        ("K", 1 << 10),
    ];

    for (suffix, unit) in UNITS {
        if bytes >= *unit {
            let value = bytes as f64 / *unit as f64;
            let text = if value >= 10.0 {
                format!("{value:.1}")
            } else {
                format!("{value:.2}")
            };
            return format!("{text}{suffix}");
        }
    }

    bytes.to_string()
}

fn scalar_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

pub(crate) fn format_timestamp() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S%.3f %z").to_string()
}

fn level_name(level: &tracing::Level) -> &'static str {
    if *level == tracing::Level::ERROR {
        "ERROR"
    } else if *level == tracing::Level::WARN {
        "WARN"
    } else if *level == tracing::Level::INFO {
        "INFO"
    } else if *level == tracing::Level::DEBUG {
        "DEBUG"
    } else {
        "TRACE"
    }
}

fn level_color(level: &str) -> &'static str {
    match level {
        "ERROR" => "\x1b[31m",
        "WARN" => "\x1b[33m",
        "INFO" => "\x1b[32m",
        "DEBUG" => "\x1b[34m",
        _ => "\x1b[90m",
    }
}

/// Removes the crate prefix from a tracing target.
pub(crate) fn short_target(target: &str) -> &str {
    target.strip_prefix("wepics_server::").unwrap_or(target)
}

#[derive(Default)]
struct Fields {
    message: String,
    values: Vec<(String, Value)>,
}

impl Fields {
    fn text(&self, name: &str) -> String {
        self.values
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| scalar_text(value))
            .unwrap_or_default()
    }

    fn number(&self, name: &str) -> u64 {
        self.values
            .iter()
            .find(|(key, _)| key == name)
            .and_then(|(_, value)| value.as_u64())
            .unwrap_or(0)
    }

    fn object(&self) -> Map<String, Value> {
        self.values.iter().cloned().collect()
    }
}

impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message = value.to_string();
        } else {
            self.values
                .push((field.name().to_string(), Value::String(value.to_string())));
        }
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.values
            .push((field.name().to_string(), Value::Bool(value)));
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.values
            .push((field.name().to_string(), Value::Number(value.into())));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.values
            .push((field.name().to_string(), Value::Number(value.into())));
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        let value = serde_json::Number::from_f64(value)
            .map(Value::Number)
            .unwrap_or(Value::Null);
        self.values.push((field.name().to_string(), value));
    }

    fn record_error(&mut self, field: &Field, value: &(dyn std::error::Error + 'static)) {
        self.values
            .push((field.name().to_string(), Value::String(value.to_string())));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if field.name() == "message" {
            self.message = format!("{value:?}");
        } else {
            self.values.push((
                field.name().to_string(),
                Value::String(format!("{value:?}")),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_use_the_requested_shape() {
        let value = format_timestamp();
        // 2026-11-27 16:53:04.583 +0700
        assert_eq!(value.len(), 29, "{value}");
        assert_eq!(&value[4..5], "-");
        assert_eq!(&value[7..8], "-");
        assert_eq!(&value[10..11], " ");
        assert_eq!(&value[13..14], ":");
        assert_eq!(&value[16..17], ":");
        assert_eq!(&value[19..20], ".");
        assert_eq!(&value[23..24], " ");
        assert!(value[24..].starts_with('+') || value[24..].starts_with('-'));
    }

    #[test]
    fn targets_lose_the_crate_prefix() {
        assert_eq!(short_target("wepics_server::indexer"), "indexer");
        assert_eq!(short_target("sqlx::query"), "sqlx::query");
    }

    #[test]
    fn byte_sizes_are_human_readable() {
        assert_eq!(human_bytes(0), "0");
        assert_eq!(human_bytes(1024), "1.00K");
        assert_eq!(human_bytes(1044), "1.02K");
        assert_eq!(human_bytes(1_363_148), "1.30M");
        assert_eq!(human_bytes(12_400_000), "11.8M");
    }

    #[test]
    fn csv_values_are_escaped() {
        assert_eq!(csv_escape("plain"), "plain");
        assert_eq!(csv_escape("a,b"), "\"a,b\"");
        assert_eq!(csv_escape("a\"b"), "\"a\"\"b\"");
    }
}
