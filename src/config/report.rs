//! Colored startup report.
//!
//! The report is assembled from plain strings first and painted afterwards, so
//! alignment does not depend on ANSI escapes and tests can ask for a plain
//! version with [`Palette::plain`].
//!
//! Colors are enabled only on a terminal and can be disabled with `NO_COLOR`.

use std::fmt::Display;
use std::io::IsTerminal;
use std::net::SocketAddr;
use std::path::Path;

use crate::config::AppConfig;
use crate::config::probe::ToolSupport;
use crate::config::support::{self, MediaSupport};
use crate::config::tls::{TlsInfo, TlsStatus};
use crate::config::tools::{Capabilities, binary_version};
use crate::helpers::video::TRANSCODE_FPS;

const HEADER: &str = "1;36";
const LABEL: &str = "38;5;30";
const DATA: &str = "97";
const GRAY: &str = "90";
const GREEN: &str = "32";
const PURPLE: &str = "35";
const RED: &str = "31";
const YELLOW: &str = "33";
const DARK_YELLOW: &str = "38;5;178";

const LABEL_WIDTH: usize = 9;

/// ANSI colors for the startup report.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    enabled: bool,
}

impl Palette {
    fn detect() -> Self {
        let force = ["WEPICS_FORCE_COLOR", "CLICOLOR_FORCE"].iter().any(|name| {
            std::env::var_os(name)
                .map(|value| !value.is_empty() && value != "0")
                .unwrap_or(false)
        });
        Self {
            enabled: (std::io::stdout().is_terminal() || force)
                && std::env::var_os("NO_COLOR").is_none(),
        }
    }

    /// Plain text without escape sequences, for tests and redirected output.
    pub fn plain() -> Self {
        Self { enabled: false }
    }

    #[cfg(test)]
    fn colored() -> Self {
        Self { enabled: true }
    }

    fn paint(&self, code: &str, text: impl Display) -> String {
        if self.enabled {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    fn header(&self, text: impl Display) -> String {
        self.paint(HEADER, text)
    }

    fn label(&self, text: impl Display) -> String {
        self.paint(LABEL, text)
    }

    fn data(&self, text: impl Display) -> String {
        self.paint(DATA, text)
    }

    fn gray(&self, text: impl Display) -> String {
        self.paint(GRAY, text)
    }

    fn dark_yellow(&self, text: impl Display) -> String {
        self.paint(DARK_YELLOW, text)
    }

    fn bracket(&self, text: &str, color: &str) -> String {
        if next_token(text).is_none() {
            return self.paint(color, format!("[{text}]"));
        }

        let inner = self.highlight_note(text, color);
        format!(
            "{}{}{}",
            self.paint(color, "["),
            inner,
            self.paint(color, "]")
        )
    }

    /// Paints external tool names dark yellow and a following `missing` red.
    fn highlight_note(&self, text: &str, base: &str) -> String {
        let mut out = String::new();
        let mut rest = text;

        while let Some((index, token, kind)) = next_token(rest) {
            if index > 0 {
                out.push_str(&self.paint(base, &rest[..index]));
            }
            match kind {
                TokenKind::Tool => out.push_str(&self.dark_yellow(token)),
                TokenKind::Missing => out.push_str(&self.paint(RED, token)),
            }
            rest = &rest[index + token.len()..];
        }
        if !rest.is_empty() {
            out.push_str(&self.paint(base, rest));
        }

        out
    }

    fn status(&self, status: Status) -> String {
        let code = match status {
            Status::Ok => GREEN,
            Status::Disabled => PURPLE,
            Status::Missing => RED,
        };
        self.paint(code, status.text())
    }
}

#[derive(Clone, Copy)]
enum TokenKind {
    Tool,
    Missing,
}

fn next_token(text: &str) -> Option<(usize, &'static str, TokenKind)> {
    let mut best: Option<(usize, &'static str, TokenKind)> = None;

    for tool in ["libvips", "ffmpeg", "ffprobe"] {
        if let Some(index) = text.find(tool) {
            best = pick_earlier(best, (index, tool, TokenKind::Tool));
        }
    }
    if let Some(index) = text.find("missing") {
        best = pick_earlier(best, (index, "missing", TokenKind::Missing));
    }

    best
}

fn pick_earlier(
    current: Option<(usize, &'static str, TokenKind)>,
    candidate: (usize, &'static str, TokenKind),
) -> Option<(usize, &'static str, TokenKind)> {
    match current {
        Some(existing) if existing.0 <= candidate.0 => Some(existing),
        _ => Some(candidate),
    }
}

#[derive(Debug, Clone, Copy)]
enum Status {
    Ok,
    Disabled,
    Missing,
}

impl Status {
    fn text(self) -> &'static str {
        match self {
            Self::Ok => "[OK]",
            Self::Disabled => "[DISABLED]",
            Self::Missing => "[MISSING]",
        }
    }
}

enum Note {
    Gray(String),
    Yellow(String),
}

struct Row {
    label: &'static str,
    data: String,
    unsupported: Vec<String>,
    missing: Vec<&'static str>,
    note: Option<Note>,
    extra: Option<Note>,
}

impl Row {
    fn new(label: &'static str, data: impl Into<String>, note: impl Into<String>) -> Self {
        Self {
            label,
            data: data.into(),
            unsupported: Vec::new(),
            missing: Vec::new(),
            note: Some(Note::Gray(note.into())),
            extra: None,
        }
    }

    fn output(label: &'static str, data: impl Into<String>) -> Self {
        Self {
            label,
            data: data.into(),
            unsupported: Vec::new(),
            missing: Vec::new(),
            note: None,
            extra: None,
        }
    }

    fn list(
        label: &'static str,
        values: &[String],
        note: impl Into<String>,
        supported: impl Fn(&str) -> bool,
    ) -> Option<Self> {
        if values.is_empty() {
            return None;
        }

        let mut ok = Vec::new();
        let mut unsupported = Vec::new();
        for value in values {
            if supported(value) {
                ok.push(value.clone());
            } else {
                unsupported.push(value.clone());
            }
        }

        Some(Self {
            label,
            data: ok.join(","),
            unsupported,
            missing: Vec::new(),
            note: Some(Note::Gray(note.into())),
            extra: None,
        })
    }

    fn extensions(
        label: &'static str,
        values: &[String],
        note: impl Into<String>,
        supported: impl Fn(&str) -> bool,
    ) -> Option<Self> {
        Self::list(label, &support::display_extensions(values), note, supported)
    }
}

/// Everything the startup block needs to print.
pub struct Report<'a> {
    pub config: &'a AppConfig,
    pub capabilities: Capabilities,
    pub support: &'a ToolSupport,
    pub tls: TlsInfo,
    pub static_written: usize,
    pub http_addr: SocketAddr,
    pub https_addr: SocketAddr,
}

impl Report<'_> {
    pub fn print(&self) {
        let palette = Palette::detect();

        for line in self.lines(palette) {
            println!("{line}");
        }
    }

    /// Plain or colored lines, without printing. Used by tests.
    pub fn lines(&self, palette: Palette) -> Vec<String> {
        let mut lines = Vec::new();
        lines.extend(self.table(palette, "Index:", self.index_rows()));
        lines.extend(self.table(palette, "Thumbnail:", self.thumbnail_rows()));
        lines.extend(self.table(palette, "Transcode:", self.transcode_rows()));
        lines.extend(self.tools(palette));
        lines.extend(self.paths(palette));
        lines
    }

    fn index_rows(&self) -> Vec<Row> {
        let support = &self.config.indexer.support;
        let caps = self.capabilities;
        let tools = self.support;
        let mut rows = Vec::new();

        push_list(
            &mut rows,
            "images",
            &support.images,
            "self:imagesize",
            |extension| tools.imagesize(extension),
        );
        push_list_missing(
            &mut rows,
            "vectors",
            &support.vectors,
            "indexed without dimensions",
            |extension| caps.vips && tools.vips(extension),
            if caps.vips { &[] } else { &["libvips"] },
        );
        push_list(
            &mut rows,
            "animas",
            &support.animations,
            if caps.ffprobe {
                "ffprobe"
            } else {
                "imagesize; ffprobe missing"
            },
            |extension| tools.imagesize(extension),
        );
        push_list(
            &mut rows,
            "audios",
            &support.audio,
            "self:lofty",
            |extension| tools.lofty(extension),
        );

        let native = support.native_video_containers();
        let extra = support.ffprobe_video_containers();
        let native = support::display_extensions(&native);
        let extra = support::display_extensions(&extra);

        let mut native_ok = Vec::new();
        let mut unsupported = Vec::new();
        for extension in &native {
            if tools.native_video(extension) {
                native_ok.push(extension.clone());
            } else {
                unsupported.push(extension.clone());
            }
        }
        let mut extra_ok = Vec::new();
        if caps.ffprobe {
            for extension in &extra {
                if tools.ffmpeg_container(extension) {
                    extra_ok.push(extension.clone());
                } else {
                    unsupported.push(extension.clone());
                }
            }
        } else {
            unsupported.extend(extra.iter().cloned());
        }
        let mut data_parts = Vec::new();
        if !native_ok.is_empty() {
            data_parts.push(native_ok.join(","));
        }
        if !extra_ok.is_empty() {
            data_parts.push(extra_ok.join(","));
        }

        if !data_parts.is_empty() || !unsupported.is_empty() {
            rows.push(Row {
                label: "videos",
                data: data_parts.join("+"),
                unsupported,
                missing: if !caps.ffprobe && !extra.is_empty() {
                    vec!["ffprobe"]
                } else {
                    Vec::new()
                },
                note: Some(Note::Gray("self:mp4parse,matroska".to_string())),
                extra: (caps.ffprobe && !extra.is_empty())
                    .then(|| Note::Gray("ffprobe".to_string())),
            });
        }

        rows
    }

    fn thumbnail_rows(&self) -> Vec<Row> {
        let support = &self.config.indexer.support;
        let caps = self.capabilities;
        let tools = self.support;
        let mut rows = Vec::new();

        push_list_missing(
            &mut rows,
            "images",
            &support.images,
            if caps.vips {
                "libvips"
            } else {
                "redirects to original"
            },
            |extension| caps.vips && tools.vips(extension),
            if caps.vips { &[] } else { &["libvips"] },
        );
        push_list_missing(
            &mut rows,
            "vectors",
            &support.vectors,
            if caps.vips {
                "libvips"
            } else {
                "redirects to original"
            },
            |extension| caps.vips && tools.vips(extension),
            if caps.vips { &[] } else { &["libvips"] },
        );
        let anima_missing: &[&str] = match (caps.ffmpeg, caps.vips) {
            (false, false) => &["ffmpeg", "libvips"],
            (false, true) => &["ffmpeg"],
            (true, false) => &["libvips"],
            (true, true) => &[],
        };
        push_list_missing(
            &mut rows,
            "animas",
            &support.animations,
            animation_note(caps.ffmpeg, caps.vips),
            |extension| {
                (caps.ffmpeg && tools.ffmpeg_container(extension))
                    || (caps.vips && tools.vips(extension))
            },
            anima_missing,
        );
        push_list_missing(
            &mut rows,
            "audios",
            &support.audio,
            if caps.vips {
                "self:lofty, libvips"
            } else {
                "self:lofty"
            },
            |extension| caps.vips && tools.lofty(extension),
            if caps.vips { &[] } else { &["libvips"] },
        );
        push_list_missing(
            &mut rows,
            "videos",
            &support.video_containers,
            video_note(caps.ffmpeg, caps.vips),
            |extension| caps.ffmpeg && tools.ffmpeg_container(extension),
            if caps.ffmpeg { &[] } else { &["ffmpeg"] },
        );
        if caps.ffmpeg {
            push_values(
                &mut rows,
                "codecs",
                &support.video_codecs,
                codec_note(support),
                |codec| tools.codec(codec),
            );
        }
        rows.push(Row::output("output", "webp[Q90]"));

        rows
    }

    fn transcode_rows(&self) -> Vec<Row> {
        let support = &self.config.indexer.support;
        let caps = self.capabilities;
        let transcode = &self.config.preview.transcode;
        let tools = self.support;
        let mut rows = Vec::new();

        if !transcode.enabled {
            rows.push(Row::new(
                "output",
                "disabled",
                "preview.transcode.enabled = false",
            ));
            return rows;
        }
        if !caps.ffmpeg {
            rows.push(Row::new(
                "output",
                "unavailable",
                "ffmpeg missing; redirects to the original",
            ));
            return rows;
        }
        let Some(encoder) = caps.encoder else {
            rows.push(Row::new(
                "output",
                "unavailable",
                "no usable H.264 encoder; redirects to the original",
            ));
            return rows;
        };

        push_list(
            &mut rows,
            "animas",
            &support.animations,
            "ffmpeg",
            |extension| tools.ffmpeg_container(extension),
        );
        push_list(
            &mut rows,
            "videos",
            &support.video_containers,
            "ffmpeg",
            |extension| tools.ffmpeg_container(extension),
        );
        push_values(
            &mut rows,
            "codecs",
            &support.video_codecs,
            codec_note(support),
            |codec| tools.codec(codec),
        );

        let bitrate = encoder.target_bitrate_kbps(1280, 720);
        rows.push(Row::output(
            "output",
            format!(
                "mp4/h264, first {} sec, {} fps, {} kbps (~ for 720p)",
                transcode.seconds, TRANSCODE_FPS, bitrate
            ),
        ));

        rows
    }

    fn tools(&self, palette: Palette) -> Vec<String> {
        let caps = self.capabilities;
        let disabled = &self.config.tools.disabled;
        let mut rows = Vec::new();

        let vips_data = if caps.vips {
            let version = ::vips::version_string();
            match crate::config::vips::resolved_prefix() {
                Some(prefix) => format!("{version} {}", display_path(&prefix)),
                None => version.to_string(),
            }
        } else {
            "-".to_string()
        };
        rows.push(ToolRow {
            label: "libvips",
            status: Some(tool_status(disabled, "vips", caps.vips)),
            data: vips_data,
            note: "(still previews, frame resizing)".to_string(),
        });

        rows.push(tool_row(
            disabled,
            "ffprobe",
            "ffprobe",
            caps.ffprobe,
            &self.config.tools.ffprobe,
            "(non-native metadata)",
        ));
        rows.push(tool_row(
            disabled,
            "ffmpeg",
            "ffmpeg",
            caps.ffmpeg,
            &self.config.tools.ffmpeg,
            "(frames and transcodes)",
        ));

        let (encoder_data, encoder_note) = match caps.encoder {
            Some(encoder) => (encoder.name().to_string(), format!("({})", encoder.label())),
            None => ("none".to_string(), "(no usable H.264 encoder)".to_string()),
        };
        rows.push(ToolRow {
            label: "encoder",
            status: None,
            data: encoder_data,
            note: encoder_note,
        });

        let status_width = rows
            .iter()
            .filter_map(|row| row.status)
            .map(|status| status.text().len())
            .max()
            .unwrap_or(0);
        let data_width = rows
            .iter()
            .filter(|row| row.status.is_some() && !row.data.is_empty())
            .map(|row| row.data.chars().count())
            .max()
            .unwrap_or(0);

        let mut lines = vec![palette.header("Tools:")];
        for row in rows {
            let label = palette.label(format!("{:<LABEL_WIDTH$}", row.label));
            let mut line = format!(" {label}");
            if let Some(status) = row.status {
                line.push_str(&palette.status(status));
                line.push_str(&" ".repeat(status_width - status.text().len() + 1));
            }
            if row.note.is_empty() {
                line.push_str(&palette.data(row.data));
            } else if row.status.is_some() {
                line.push_str(&palette.data(format!("{:<data_width$}", row.data)));
                line.push(' ');
                line.push_str(&palette.gray(row.note));
            } else {
                line.push_str(&palette.data(row.data));
                line.push(' ');
                line.push_str(&palette.gray(row.note));
            }
            lines.push(line);
        }

        lines
    }

    fn paths(&self, palette: Palette) -> Vec<String> {
        let cfg = self.config;
        let mut lines = Vec::new();

        lines.push(path_line(
            palette,
            "Public",
            &display_path(&cfg.path.public),
            None,
        ));
        lines.push(path_line(
            palette,
            "Data",
            &display_path(&cfg.path.data),
            None,
        ));
        lines.push(path_line(
            palette,
            "Config",
            &display_path(&cfg.path.config),
            None,
        ));

        let tls_note = match self.tls.status {
            TlsStatus::Loaded => Note::Gray("loading certificate".to_string()),
            TlsStatus::Generated => Note::Yellow("generated self-signed certificate".to_string()),
            TlsStatus::Fallback => Note::Yellow("set but not readable; using default".to_string()),
        };
        lines.push(path_line(
            palette,
            "TLS",
            &display_path(&self.tls.cert_path),
            Some(tls_note),
        ));

        lines.push(path_line(
            palette,
            "Cache",
            &display_path(&cfg.path.cache),
            None,
        ));
        let static_note = if self.static_written > 0 {
            Note::Yellow(format!("compressed {} files", self.static_written))
        } else {
            Note::Gray("is up to date".to_string())
        };
        lines.push(path_line(
            palette,
            "Static",
            &display_path(&cfg.compressed_public_dir()),
            Some(static_note),
        ));
        lines.push(path_line(
            palette,
            "Media",
            &display_path(&cfg.path.media),
            None,
        ));
        lines.push(path_line(
            palette,
            "PID",
            &std::process::id().to_string(),
            None,
        ));

        match &cfg.serve.public_url {
            Some(url) => lines.push(path_line(palette, "BaseURL", url, None)),
            None => lines.push(format!(
                "{}{}",
                palette.header(format!("{:<10}", "BaseURL:")),
                palette.gray("(request host)")
            )),
        }

        lines.push(path_line(
            palette,
            "HTTP",
            &format!("http://{}", self.http_addr),
            None,
        ));
        lines.push(path_line(
            palette,
            "HTTPS",
            &format!("https://{}", self.https_addr),
            None,
        ));

        lines
    }

    fn table(&self, palette: Palette, title: &str, rows: Vec<Row>) -> Vec<String> {
        let data_width = rows
            .iter()
            .filter(|row| row.note.is_some())
            .map(|row| cell_plain(&row.data, &row.unsupported).chars().count())
            .max()
            .unwrap_or(0);

        let mut lines = vec![palette.header(title)];
        for row in rows {
            let Row {
                label,
                data,
                unsupported,
                missing,
                note,
                extra,
            } = row;
            let label = palette.label(format!("{:<LABEL_WIDTH$}", label));
            let mut line = format!(" {label}");

            match note {
                Some(note) => {
                    let cell = cell_colored(palette, &data, &unsupported);
                    let padding = data_width - cell_plain(&data, &unsupported).chars().count();
                    line.push_str(&cell);
                    line.push_str(&" ".repeat(padding));
                    line.push(' ');
                    line.push_str(&self.note(palette, &note));

                    if !unsupported.is_empty() {
                        if missing.is_empty() {
                            line.push(' ');
                            line.push_str(&palette.paint(RED, "-[unsupported]"));
                        } else {
                            for tool in &missing {
                                line.push(' ');
                                line.push_str(&missing_suffix(palette, tool));
                            }
                        }
                    }
                    if let Some(extra) = extra {
                        line.push(' ');
                        line.push_str(&palette.gray("+"));
                        line.push_str(&self.note(palette, &extra));
                    }
                }
                None => {
                    line.push_str(&cell_colored(palette, &data, &unsupported));
                }
            }
            lines.push(line);
        }

        lines
    }

    fn note(&self, palette: Palette, note: &Note) -> String {
        match note {
            Note::Gray(text) => palette.bracket(text, GRAY),
            Note::Yellow(text) => palette.bracket(text, YELLOW),
        }
    }
}

struct ToolRow {
    label: &'static str,
    status: Option<Status>,
    data: String,
    note: String,
}

fn tool_row(
    disabled: &[String],
    label: &'static str,
    tool: &str,
    available: bool,
    path: &Path,
    note: &'static str,
) -> ToolRow {
    let data = if available {
        match binary_version(path) {
            Some(version) => format!("{} {}", short_version(&version), display_path(path)),
            None => display_path(path),
        }
    } else {
        display_path(path)
    };

    ToolRow {
        label,
        status: Some(tool_status(disabled, tool, available)),
        data,
        note: note.to_string(),
    }
}

fn tool_status(disabled: &[String], tool: &str, available: bool) -> Status {
    if disabled.iter().any(|entry| entry == tool) {
        Status::Disabled
    } else if available {
        Status::Ok
    } else {
        Status::Missing
    }
}

fn push_list(
    rows: &mut Vec<Row>,
    label: &'static str,
    values: &[String],
    note: &str,
    supported: impl Fn(&str) -> bool,
) {
    push_list_missing(rows, label, values, note, supported, &[]);
}

fn push_list_missing(
    rows: &mut Vec<Row>,
    label: &'static str,
    values: &[String],
    note: &str,
    supported: impl Fn(&str) -> bool,
    missing: &'static [&'static str],
) {
    if let Some(mut row) = Row::extensions(label, values, note, supported) {
        row.missing = missing.to_vec();
        rows.push(row);
    }
}

fn push_values(
    rows: &mut Vec<Row>,
    label: &'static str,
    values: &[String],
    note: &str,
    supported: impl Fn(&str) -> bool,
) {
    if let Some(row) = Row::list(label, values, note, supported) {
        rows.push(row);
    }
}

fn codec_note(support: &MediaSupport) -> &'static str {
    if support.has_wildcard_codec() {
        "ffmpeg; unknown codecs are attempted"
    } else {
        "ffmpeg"
    }
}

fn cell_plain(data: &str, unsupported: &[String]) -> String {
    if unsupported.is_empty() {
        data.to_string()
    } else {
        format!("{data}-{}", unsupported.join(","))
    }
}

fn cell_colored(palette: Palette, data: &str, unsupported: &[String]) -> String {
    let mut cell = palette.data(data);
    if !unsupported.is_empty() {
        cell.push_str(&palette.gray("-"));
        cell.push_str(&palette.paint(RED, unsupported.join(",")));
    }
    cell
}

fn missing_suffix(palette: Palette, tool: &str) -> String {
    format!(
        "{}{}{}",
        palette.paint(RED, "-["),
        palette.dark_yellow(tool),
        palette.paint(RED, " missing]")
    )
}

fn animation_note(ffmpeg: bool, vips: bool) -> &'static str {
    match (ffmpeg, vips) {
        (true, true) => "ffmpeg frame, libvips",
        (true, false) => "ffmpeg frame",
        (false, true) => "libvips first frame",
        (false, false) => "unavailable",
    }
}

fn video_note(ffmpeg: bool, vips: bool) -> &'static str {
    match (ffmpeg, vips) {
        (true, true) => "ffmpeg frame, libvips",
        (true, false) => "ffmpeg frame",
        (false, _) => "unavailable",
    }
}

/// Keeps the version token compact: `n9.1-7-gb19b76de55` becomes `n9.1-7`.
fn short_version(version: &str) -> &str {
    version
        .split_once("-g")
        .map(|(head, _)| head)
        .unwrap_or(version)
}

fn display_path(path: &Path) -> String {
    if path.as_os_str().is_empty() {
        return "-".to_string();
    }
    if let Ok(cwd) = std::env::current_dir()
        && let Ok(relative) = path.strip_prefix(&cwd)
    {
        return relative.display().to_string();
    }
    path.display().to_string()
}

fn path_line(palette: Palette, label: &str, value: &str, note: Option<Note>) -> String {
    let mut line = format!(
        "{}{}",
        palette.header(format!("{:<10}", format!("{label}:"))),
        palette.data(value)
    );
    if let Some(note) = note {
        line.push(' ');
        line.push_str(&match note {
            Note::Gray(text) => palette.bracket(&text, GRAY),
            Note::Yellow(text) => palette.bracket(&text, YELLOW),
        });
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tools::Capabilities;

    fn report_with(config: &AppConfig, caps: Capabilities) -> Report<'_> {
        static SUPPORT: std::sync::OnceLock<ToolSupport> = std::sync::OnceLock::new();
        Report {
            config,
            capabilities: caps,
            support: SUPPORT.get_or_init(ToolSupport::all_supported),
            tls: TlsInfo {
                cert_path: "data/cert/cert.pem".into(),
                status: TlsStatus::Loaded,
            },
            static_written: 0,
            http_addr: "0.0.0.0:33680".parse().unwrap(),
            https_addr: "0.0.0.0:33643".parse().unwrap(),
        }
    }

    fn default_report() -> Report<'static> {
        static CONFIG: std::sync::OnceLock<AppConfig> = std::sync::OnceLock::new();
        report_with(
            CONFIG.get_or_init(AppConfig::defaults),
            Capabilities::assume_available(),
        )
    }

    #[test]
    fn report_has_the_requested_sections_and_order() {
        let text = default_report().lines(Palette::plain()).join("\n");

        let order = [
            "Index:",
            "Thumbnail:",
            "Transcode:",
            "Tools:",
            "Public:",
            "Data:",
            "Config:",
            "TLS:",
            "Cache:",
            "Static:",
            "Media:",
            "PID:",
            "BaseURL:",
            "HTTP:",
            "HTTPS:",
        ];
        let mut previous = 0;
        for section in order {
            let position = text
                .find(section)
                .unwrap_or_else(|| panic!("missing {section}"));
            assert!(position >= previous, "{section} is out of order");
            previous = position;
        }

        assert!(text.contains("self:imagesize"));
        assert!(text.contains("self:lofty"));
        assert!(text.contains("self:mp4parse,matroska"));
        assert!(text.contains("+[ffprobe]"));
        assert!(text.contains("webp[Q90]"));
        assert!(text.contains("first 10 sec, 30 fps"));
        assert!(text.contains("[OK]"));
        assert!(text.contains("PID:"));
        assert!(text.contains("BaseURL:  (request host)"));
        assert!(!text.contains("\u{1b}["));
    }

    #[test]
    fn missing_tools_are_reported_and_explained() {
        let config = AppConfig::defaults();
        let caps = Capabilities {
            vips: false,
            ffmpeg: false,
            ffprobe: false,
            encoder: None,
        };
        let text = report_with(&config, caps)
            .lines(Palette::plain())
            .join("\n");

        assert_eq!(text.matches("[MISSING]").count(), 3);
        assert!(text.contains("(still previews, frame resizing)"));
        assert!(text.contains("webp[Q90]"));
        assert!(text.contains("ffmpeg missing; redirects to the original"));
    }

    #[test]
    fn disabled_tools_are_marked() {
        let mut config = AppConfig::defaults();
        config.tools.disabled = vec!["ffmpeg".to_string()];
        let caps = Capabilities {
            ffmpeg: false,
            ..Capabilities::assume_available()
        };
        let text = report_with(&config, caps)
            .lines(Palette::plain())
            .join("\n");

        assert!(text.contains("[DISABLED]"));
        assert!(text.contains("ffmpeg"));
    }

    #[test]
    fn colors_are_applied_when_enabled() {
        let text = default_report().lines(Palette::colored()).join("\n");

        assert!(text.contains("\u{1b}[1;36mIndex:"));
        assert!(text.contains("\u{1b}[38;5;30mimages"));
        assert!(text.contains("\u{1b}[32m[OK]"));
        assert!(text.contains("\u{1b}[38;5;178mlibvips"));
        // Default statuses are gray.
        assert!(text.contains("\u{1b}[90m[is up to date]"));
        assert!(text.contains("\u{1b}[90m[loading certificate]"));
    }

    #[test]
    fn missing_after_tool_name_is_red() {
        let config = AppConfig::defaults();
        let caps = Capabilities {
            vips: false,
            ffprobe: false,
            ..Capabilities::assume_available()
        };
        let text = report_with(&config, caps)
            .lines(Palette::colored())
            .join("\n");

        assert!(text.contains("\u{1b}[31mmissing"));
        assert!(text.contains("\u{1b}[38;5;178mlibvips"));
        assert!(text.contains("\u{1b}[38;5;178mffprobe"));
    }

    #[test]
    fn missing_tool_replaces_the_unsupported_suffix() {
        let config = AppConfig::defaults();
        let caps = Capabilities {
            vips: false,
            ..Capabilities::assume_available()
        };
        let text = report_with(&config, caps)
            .lines(Palette::plain())
            .join("\n");

        assert!(text.contains("-jpg,png"));
        assert!(text.contains("[redirects to original] -[libvips missing]"));
        assert!(!text.contains("[unsupported]"));
    }

    #[test]
    fn missing_ffprobe_names_extra_containers() {
        let config = AppConfig::defaults();
        let caps = Capabilities {
            ffprobe: false,
            ..Capabilities::assume_available()
        };
        let text = report_with(&config, caps)
            .lines(Palette::plain())
            .join("\n");

        assert!(text.contains(
            "mp4,m4v,mkv,mov,webm-avi,mpg,mpeg [self:mp4parse,matroska] -[ffprobe missing]"
        ));
        assert!(!text.contains("+[ffprobe]"));
    }

    #[test]
    fn unsupported_names_are_marked_red_and_summarized() {
        let config = AppConfig::defaults();
        let support = ToolSupport::none_supported();
        let report = Report {
            config: &config,
            capabilities: Capabilities::assume_available(),
            support: &support,
            tls: TlsInfo {
                cert_path: "data/cert/cert.pem".into(),
                status: TlsStatus::Loaded,
            },
            static_written: 0,
            http_addr: "0.0.0.0:33680".parse().unwrap(),
            https_addr: "0.0.0.0:33643".parse().unwrap(),
        };

        let plain = report.lines(Palette::plain()).join("\n");
        assert!(plain.contains("-[unsupported]"));
        assert!(plain.contains("-jpg,png"));

        let colored = report.lines(Palette::colored()).join("\n");
        assert!(colored.contains("\u{1b}[31mjpg,png"));
        assert!(colored.contains("\u{1b}[31m-[unsupported]"));
    }

    #[test]
    fn work_brackets_are_yellow() {
        let mut report = default_report();
        report.static_written = 3;
        report.tls.status = TlsStatus::Generated;
        let text = report.lines(Palette::colored()).join("\n");

        assert!(text.contains("\u{1b}[33m[compressed 3 files]"));
        assert!(text.contains("\u{1b}[33m[generated self-signed certificate]"));
    }
}
