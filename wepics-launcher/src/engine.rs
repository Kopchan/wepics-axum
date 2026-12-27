use std::fs::{self, File, OpenOptions};
use std::io::{IsTerminal, Read, Seek, SeekFrom, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::config::{EngineMode, LauncherConfig, Layout};
use crate::platform;
use crate::ports;

#[derive(Clone, Debug)]
pub enum Status {
    NotInstalled(String),
    Stopped,
    Running { url: String, pid: Option<u32> },
}

impl Status {
    pub fn is_running(&self) -> bool {
        matches!(self, Self::Running { .. })
    }
}

fn resume_flag_path(layout: &Layout) -> PathBuf {
    layout.runtime_dir.join("server-resume")
}

/// Whether the next tray launch should start the server because it was running
/// when the tray/server last exited.
pub fn resume_requested(layout: &Layout) -> bool {
    fs::read_to_string(resume_flag_path(layout))
        .map(|value| value.trim() == "1")
        .unwrap_or(false)
}

/// Persist whether the server should be restored on the next tray launch.
pub fn set_resume_requested(layout: &Layout, value: bool) {
    let path = resume_flag_path(layout);
    if value {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, "1");
    } else {
        let _ = fs::remove_file(path);
    }
}

pub fn status(cfg: &LauncherConfig, layout: &Layout) -> Status {
    match cfg.engine.mode {
        EngineMode::Native => native_status(cfg, layout),
        EngineMode::Docker => docker_status(cfg, layout),
    }
}

fn native_status(cfg: &LauncherConfig, layout: &Layout) -> Status {
    if !layout.server_binary.is_file() {
        return Status::NotInstalled(format!(
            "server binary not found at {}",
            layout.server_binary.display()
        ));
    }

    if let Some(pid) = read_pid(layout) {
        if platform::process_alive(pid) {
            let (_, https_port) = running_ports(cfg, layout);
            return Status::Running {
                url: https_url_for(https_port),
                pid: Some(pid),
            };
        }
        let _ = fs::remove_file(&layout.pid_file);
    }

    let ports = ports::effective_ports(cfg, layout);
    if platform::port_in_use(ports.http) {
        match platform::port_owner(ports.http) {
            Some(owner) => {
                if owner.is_wepics_server()
                    && ports::owner_matches_layout(&owner, layout)
                    && health_ok(ports.http)
                {
                    return Status::Running {
                        url: https_url_for(ports.https),
                        pid: Some(owner.pid),
                    };
                }
            }
            None => {
                // Older/unsupported systems may not expose the owner process.
                if health_ok(ports.http) {
                    return Status::Running {
                        url: https_url_for(ports.https),
                        pid: None,
                    };
                }
            }
        }
    }

    Status::Stopped
}

fn docker_status(cfg: &LauncherConfig, layout: &Layout) -> Status {
    if !layout.compose_file.is_file() {
        return Status::NotInstalled(format!(
            "compose file not found at {}",
            layout.compose_file.display()
        ));
    }
    if !platform::command_exists("docker") {
        return Status::NotInstalled("Docker is not installed or not on PATH".to_string());
    }

    let mut command = Command::new("docker");
    platform::hide_console(&mut command);
    let output = command
        .args([
            "inspect",
            "--format",
            "{{.State.Running}}",
            &cfg.docker.container,
        ])
        .output();
    match output {
        Ok(output) if output.status.success() => {
            if String::from_utf8_lossy(&output.stdout).trim() == "true" {
                Status::Running {
                    url: https_url_for(cfg.server.https_port),
                    pid: None,
                }
            } else {
                Status::Stopped
            }
        }
        _ => Status::Stopped,
    }
}

pub fn start(cfg: &mut LauncherConfig, layout: &Layout) -> Result<()> {
    start_with_mode(cfg, layout, false)
}

/// Start requested from the tray/menu-less process: port conflicts are
/// resolved with native warning dialogs instead of terminal prompts.
pub fn start_from_tray(cfg: &mut LauncherConfig, layout: &Layout) -> Result<()> {
    start_with_mode(cfg, layout, true)
}

fn start_with_mode(cfg: &mut LauncherConfig, layout: &Layout, tray: bool) -> Result<()> {
    match cfg.engine.mode {
        EngineMode::Native => start_native(cfg, layout, tray),
        EngineMode::Docker => {
            let proceed = if tray {
                ports::resolve_for_tray(cfg, layout)?
            } else {
                ports::resolve_for_start(cfg, layout)?
            };
            if !proceed {
                return Ok(());
            }
            start_docker(cfg, layout)
        }
    }
}

fn start_native(cfg: &mut LauncherConfig, layout: &Layout, tray: bool) -> Result<()> {
    match native_status(cfg, layout) {
        Status::Running { url, .. } => {
            println!("Wepics Server is already running at {url}");
            set_resume_requested(layout, true);
            return Ok(());
        }
        Status::NotInstalled(reason) => {
            bail!("{reason}. Run `wepics install` first.");
        }
        Status::Stopped => {}
    }

    if let Some(conflict) = ports::check_conflicts(cfg, layout)
        .into_iter()
        .find(|conflict| conflict.kind == ports::ConflictKind::OwnServer)
    {
        println!("Wepics Server is already running ({})", conflict.headline());
        set_resume_requested(layout, true);
        return Ok(());
    }

    let proceed = if tray {
        ports::resolve_for_tray(cfg, layout)?
    } else {
        ports::resolve_for_start(cfg, layout)?
    };
    if !proceed {
        return Ok(());
    }
    let effective_ports = ports::effective_ports(cfg, layout);

    layout.ensure_runtime_dirs()?;
    let log_offset = fs::metadata(&layout.console_log)
        .map(|metadata| metadata.len())
        .unwrap_or(0);
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&layout.console_log)
        .with_context(|| format!("cannot open {}", layout.console_log.display()))?;
    let log_err = log.try_clone().context("cannot duplicate the log handle")?;

    let build = |breakaway: bool| -> Result<Command> {
        let explicit = crate::storage::explicit_server_paths(layout);
        let mut command = Command::new(&layout.server_binary);
        command
            .current_dir(&layout.install_dir)
            .arg("--serve-http-port")
            .arg(effective_ports.http.to_string())
            .arg("--serve-https-port")
            .arg(effective_ports.https.to_string());
        // `server.toml` is the source of truth when it explicitly sets path
        // keys. Only fall back to the launcher paths for older configs that do
        // not define them yet.
        if !explicit.data {
            command.arg("--path-data").arg(&layout.data_dir);
        }
        if !explicit.media {
            command.arg("--path-media").arg(&layout.media_dir);
        }
        if !explicit.cache {
            command.arg("--path-cache").arg(&layout.cache_dir);
        }
        if !explicit.site {
            command.arg("--path-site").arg(&layout.site_dir);
        }
        if !explicit.site_override {
            command
                .arg("--path-site-override")
                .arg(&layout.site_override_dir);
        }
        if !explicit.certificate {
            command
                .arg("--path-certificate")
                .arg(&layout.certificate_dir);
        }
        if !explicit.logs {
            command.arg("--path-logs").arg(&layout.logs_dir);
        }
        if !explicit.runtime {
            command.arg("--path-runtime").arg(&layout.runtime_dir);
        }
        if !explicit.database {
            command.arg("--path-database").arg(&layout.database_path);
        }

        let vips = layout.tools_dir.join("vips");
        if vips.is_dir() {
            command.arg("--tools-vips-home").arg(&vips);
        }
        let ffmpeg_dir = layout.tools_dir.join("ffmpeg");
        let ffmpeg = ffmpeg_dir.join(if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        });
        let ffprobe = ffmpeg_dir.join(if cfg!(windows) {
            "ffprobe.exe"
        } else {
            "ffprobe"
        });
        if ffmpeg.is_file() {
            command.arg("--tools-ffmpeg").arg(&ffmpeg);
        }
        if ffprobe.is_file() {
            command.arg("--tools-ffprobe").arg(&ffprobe);
        }

        if std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none() {
            command.env("WEPICS_FORCE_COLOR", "1");
        }

        command
            .stdin(Stdio::null())
            .stdout(Stdio::from(log.try_clone()?))
            .stderr(Stdio::from(log_err.try_clone()?));
        if breakaway {
            platform::detach_command(&mut command);
        } else {
            platform::detach_command_with(&mut command, false);
        }
        Ok(command)
    };

    let mut child = match build(true)?.spawn() {
        Ok(child) => child,
        Err(_) => build(false)?
            .spawn()
            .with_context(|| format!("cannot start {}", layout.server_binary.display()))?,
    };
    let pid = child.id();
    write_pid(layout, pid)?;

    let started = wait_for_start(
        cfg,
        layout,
        Some(&mut child),
        log_offset,
        Duration::from_secs(30),
    );
    let startup_log = read_log_from(&layout.console_log, log_offset).unwrap_or_default();
    match started {
        Wait::Ready => {
            print_startup_log(&startup_log);
            set_resume_requested(layout, true);
            Ok(())
        }
        Wait::Exited => {
            let _ = fs::remove_file(&layout.pid_file);
            let tail = if startup_log.trim().is_empty() {
                tail_text(&layout.console_log, 30)
            } else {
                startup_log
            };
            bail!(
                "server exited during startup. Last log lines:\n{tail}\nLog: {}",
                layout.console_log.display()
            );
        }
        Wait::Timeout => {
            print_startup_log(&startup_log);
            println!("startup is still in progress; check `wepics logs` if it does not respond");
            set_resume_requested(layout, true);
            Ok(())
        }
    }
}

fn start_docker(cfg: &LauncherConfig, layout: &Layout) -> Result<()> {
    match docker_status(cfg, layout) {
        Status::Running { url, .. } => {
            println!("Wepics Server is already running at {url}");
            set_resume_requested(layout, true);
            return Ok(());
        }
        Status::NotInstalled(reason) => {
            bail!("{reason}. Run `wepics install` first.");
        }
        Status::Stopped => {}
    }

    crate::cert::ensure_local_certificate(layout)?;
    if !layout.compose_file.is_file() {
        write_compose(cfg, layout)?;
    }
    fs::create_dir_all(layout.docker_media_dir())?;

    run_docker_compose(cfg, layout, &["up", "-d"])?;
    set_resume_requested(layout, true);
    println!("Wepics Server started (docker)");
    println!("  {}", https_url_for(cfg.server.https_port));
    Ok(())
}

pub fn stop(cfg: &LauncherConfig, layout: &Layout) -> Result<()> {
    match cfg.engine.mode {
        EngineMode::Native => stop_native(cfg, layout),
        EngineMode::Docker => stop_docker(cfg, layout),
    }
}

fn stop_native(cfg: &LauncherConfig, layout: &Layout) -> Result<()> {
    let effective = ports::effective_ports(cfg, layout);
    let Some(pid) = read_pid(layout) else {
        let own_on_port = [effective.http, effective.https].into_iter().any(|port| {
            platform::port_owner(port).is_some_and(|owner| {
                owner.is_wepics_server() && ports::owner_matches_layout(&owner, layout)
            })
        });
        if own_on_port {
            bail!(
                "the server is running but its PID file is missing; stop it from the process list"
            );
        }
        set_resume_requested(layout, false);
        crate::tui::info("Wepics Server is not running");
        return Ok(());
    };

    if !platform::process_alive(pid) {
        let _ = fs::remove_file(&layout.pid_file);
        set_resume_requested(layout, false);
        crate::tui::info("Wepics Server is not running (removed a stale PID file)");
        return Ok(());
    }

    platform::terminate(pid)?;
    let _ = fs::remove_file(&layout.pid_file);
    set_resume_requested(layout, false);
    crate::tui::info("Wepics Server stopped");
    Ok(())
}

fn stop_docker(cfg: &LauncherConfig, layout: &Layout) -> Result<()> {
    if !layout.compose_file.is_file() {
        set_resume_requested(layout, false);
        println!("Wepics Server is not installed for Docker");
        return Ok(());
    }
    run_docker_compose(cfg, layout, &["down", "--remove-orphans"])?;
    set_resume_requested(layout, false);
    crate::tui::info("Wepics Server stopped");
    Ok(())
}

/// Stay alive while the server is running. Used by boot tasks/services so the
/// manager keeps the server in its process tree.
pub fn wait_until_stopped(cfg: &LauncherConfig, layout: &Layout) -> Result<()> {
    while status(cfg, layout).is_running() {
        thread::sleep(Duration::from_secs(1));
    }
    Ok(())
}

pub fn restart(cfg: &mut LauncherConfig, layout: &Layout) -> Result<()> {
    let _ = stop(cfg, layout);
    thread::sleep(Duration::from_millis(500));
    start(cfg, layout)
}

pub fn restart_from_tray(cfg: &mut LauncherConfig, layout: &Layout) -> Result<()> {
    let _ = stop(cfg, layout);
    thread::sleep(Duration::from_millis(500));
    start_from_tray(cfg, layout)
}

pub fn open(cfg: &LauncherConfig, layout: &Layout) -> Result<()> {
    match status(cfg, layout) {
        Status::Running { url, .. } => {
            platform::open_url(&url)?;
            println!("Opened {url}");
        }
        _ => {
            bail!("Wepics Server is not running. Start it with `wepics start`.");
        }
    }
    Ok(())
}

pub fn print_status(cfg: &LauncherConfig, layout: &Layout) {
    println!("Wepics launcher");
    println!("  engine:  {}", cfg.engine.mode);
    println!(
        "  install: {}",
        crate::tui::display_path(&layout.install_dir)
    );
    println!("  data:    {}", crate::tui::display_path(&layout.data_dir));
    println!("  media:   {}", crate::tui::display_path(&layout.media_dir));
    println!(
        "  database: {}",
        crate::tui::display_path(&layout.database_path)
    );
    println!(
        "  config:  {}",
        crate::tui::display_path(&layout.config_path)
    );

    match status(cfg, layout) {
        Status::Running { url, pid } => {
            let pid = pid.map(|pid| format!(", PID {pid}")).unwrap_or_default();
            println!("  status:  running{pid}");
            println!("  url:     {url}");
        }
        Status::Stopped => println!("  status:  stopped"),
        Status::NotInstalled(reason) => {
            println!("  status:  not installed ({reason})");
            println!("  install: run `wepics install`");
        }
    }

    let startup = match platform::autostart_description() {
        Some(description) => format!("enabled ({description})"),
        None if cfg.startup.enabled => {
            "enabled in config, but no startup entry was found".to_string()
        }
        None => "disabled".to_string(),
    };
    println!("  startup: {startup}");
    if cfg.startup.enabled {
        println!(
            "  tray:    {}",
            if cfg.startup.with_tray { "yes" } else { "no" }
        );
    }
}

/// Short status line used by the tray menu.
pub fn status_line(cfg: &LauncherConfig, layout: &Layout) -> String {
    match status(cfg, layout) {
        Status::Running { url, .. } => {
            format!("Running ({}) - {url}", cfg.engine.mode)
        }
        Status::Stopped => format!("Stopped ({})", cfg.engine.mode),
        Status::NotInstalled(_) => "Not installed".to_string(),
    }
}

pub fn https_url_for(port: u16) -> String {
    format!("https://localhost:{port}")
}

fn running_ports(cfg: &LauncherConfig, layout: &Layout) -> (u16, u16) {
    let effective = ports::effective_ports(cfg, layout);
    let text = read_log_from(&layout.console_log, 0).unwrap_or_default();
    (
        parse_http_port(&text).unwrap_or(effective.http),
        parse_https_port(&text).unwrap_or(effective.https),
    )
}

fn wait_for_start(
    cfg: &LauncherConfig,
    layout: &Layout,
    mut child: Option<&mut std::process::Child>,
    log_offset: u64,
    limit: Duration,
) -> Wait {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        let text = read_log_from(&layout.console_log, log_offset).unwrap_or_default();
        let effective = ports::effective_ports(cfg, layout);
        let http_port = parse_http_port(&text).unwrap_or(effective.http);
        if health_ok(http_port) {
            return Wait::Ready;
        }
        if let Some(child) = child.as_deref_mut()
            && matches!(child.try_wait(), Ok(Some(_)))
        {
            return Wait::Exited;
        }
        thread::sleep(Duration::from_millis(250));
    }
    Wait::Timeout
}

enum Wait {
    Ready,
    Exited,
    Timeout,
}

fn read_log_from(path: &Path, offset: u64) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    let start = (offset as usize).min(bytes.len());
    Some(String::from_utf8_lossy(&bytes[start..]).into_owned())
}

fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

fn parse_bound_port(text: &str, label: &str) -> Option<u16> {
    let plain = strip_ansi(text);
    for line in plain.lines().rev() {
        let Some((_, rest)) = line.split_once(label) else {
            continue;
        };
        let address = rest.split_whitespace().next()?;
        let port = address.rsplit(':').next()?;
        if let Ok(port) = port.parse() {
            return Some(port);
        }
    }
    None
}

fn parse_http_port(text: &str) -> Option<u16> {
    parse_bound_port(text, "HTTP:")
}

fn parse_https_port(text: &str) -> Option<u16> {
    parse_bound_port(text, "HTTPS:")
}

fn print_startup_log(text: &str) {
    let text = text.trim_end();
    if !text.is_empty() {
        println!("{text}");
        println!();
    }
}

pub fn port_open(port: u16) -> bool {
    connect(port).is_some()
}

/// Checks the server's `/health` endpoint. A port may be occupied by something
/// else, so a TCP connection alone is not enough for status.
fn health_ok(port: u16) -> bool {
    let Some(mut stream) = connect(port) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let request =
        format!("GET /health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    if stream.write_all(request.as_bytes()).is_err() {
        return false;
    }
    let mut buffer = [0_u8; 64];
    let Ok(read) = stream.read(&mut buffer) else {
        return false;
    };
    let response = String::from_utf8_lossy(&buffer[..read]);
    response.starts_with("HTTP/1.1 200") || response.starts_with("HTTP/1.0 200")
}

fn connect(port: u16) -> Option<TcpStream> {
    let address = format!("127.0.0.1:{port}");
    let mut addrs = address.to_socket_addrs().ok()?;
    let addr = addrs.next()?;
    TcpStream::connect_timeout(&addr, Duration::from_millis(300)).ok()
}

fn read_pid(layout: &Layout) -> Option<u32> {
    let text = fs::read_to_string(&layout.pid_file).ok()?;
    text.trim().parse().ok()
}

fn write_pid(layout: &Layout, pid: u32) -> Result<()> {
    if let Some(parent) = layout.pid_file.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&layout.pid_file, pid.to_string())
        .with_context(|| format!("cannot write {}", layout.pid_file.display()))
}

pub fn write_compose(cfg: &LauncherConfig, layout: &Layout) -> Result<()> {
    if let Some(parent) = layout.compose_file.parent() {
        fs::create_dir_all(parent)?;
    }
    crate::cert::ensure_local_certificate(layout)?;
    let media = layout.docker_media_dir();
    fs::create_dir_all(&media)?;
    if let Some(parent) = layout.database_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let media_arg = serde_json::to_string(&media.to_string_lossy())?;
    let cert_dir = layout.certificate_dir.clone();
    let cert_arg = serde_json::to_string(&cert_dir.to_string_lossy())?;

    let mut environment: Vec<(String, String)> = Vec::new();
    let mut extra_volume = String::new();
    match cfg.storage.database {
        crate::config::DatabaseLocation::Internal => {
            let db_dir = layout.database_path.parent().unwrap_or(&layout.data_dir);
            fs::create_dir_all(db_dir)?;
            let db_arg = serde_json::to_string(&db_dir.to_string_lossy())?;
            extra_volume.push_str(&format!("      - {db_arg}:/data/database\n"));
        }
        crate::config::DatabaseLocation::Inside => {
            environment.push((
                "PATH_DATABASE".to_string(),
                "/media/.wepics/wepics.db".to_string(),
            ));
        }
        crate::config::DatabaseLocation::Beside => {
            let db_dir = layout.database_path.parent().unwrap_or(&layout.data_dir);
            let db_arg = serde_json::to_string(&db_dir.to_string_lossy())?;
            extra_volume.push_str(&format!("      - {db_arg}:/db\n"));
            environment.push(("PATH_DATABASE".to_string(), "/db/wepics.db".to_string()));
        }
    }

    if let Some((_mode, root_name)) = crate::storage::server_library_settings(layout) {
        environment.push(("MEDIA_MODE".to_string(), "library".to_string()));
        environment.push(("MEDIA_ROOT_NAME".to_string(), root_name));
        environment.push(("MEDIA_SOURCES_ROOT".to_string(), "/sources".to_string()));
        for source in crate::library::enabled_sources_blocking(layout) {
            let host = serde_json::to_string(&source.real_path)?;
            extra_volume.push_str(&format!("      - {host}:/sources/{}\n", source.id));
        }
    }

    let environment = if environment.is_empty() {
        String::new()
    } else {
        let mut block = String::from("    environment:\n");
        for (key, value) in environment {
            let quoted = serde_json::to_string(&value)?;
            block.push_str(&format!("      {key}: {quoted}\n"));
        }
        block
    };

    let text = format!(
        r#"# Generated by `wepics`. Edit launcher.toml, not this file.
name: {project}

services:
  wepics:
    image: {image}
    container_name: {container}
    restart: unless-stopped
    init: true
    ports:
      - "{http}:80"
      - "{https}:443"
    sysctls:
      net.ipv4.ip_unprivileged_port_start: 0
{environment}    volumes:
      - {volume}:/data
      - {cert_arg}:/data/cert
{extra_volume}      - {media_arg}:/media

volumes:
  {volume}:
    name: {volume}
"#,
        project = cfg.docker.project,
        image = cfg.docker.image,
        container = cfg.docker.container,
        http = cfg.server.http_port,
        https = cfg.server.https_port,
        volume = cfg.docker.data_volume,
    );

    fs::write(&layout.compose_file, text)
        .with_context(|| format!("cannot write {}", layout.compose_file.display()))
}

fn run_docker_compose(cfg: &LauncherConfig, layout: &Layout, args: &[&str]) -> Result<()> {
    if !platform::command_exists("docker") {
        bail!("Docker is not installed or not on PATH");
    }
    let mut command = Command::new("docker");
    if !crate::ui::interactive() {
        platform::hide_console(&mut command);
    }
    let status = command
        .args(["compose", "-f"])
        .arg(&layout.compose_file)
        .args(["-p", &cfg.docker.project])
        .args(args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .context("cannot run docker compose")?;
    if !status.success() {
        bail!("docker compose {} failed", args.join(" "));
    }
    Ok(())
}

pub fn show_logs(cfg: &LauncherConfig, layout: &Layout, follow: bool) -> Result<()> {
    if cfg.engine.mode == EngineMode::Docker {
        let mut command = Command::new("docker");
        command
            .args(["compose", "-f"])
            .arg(&layout.compose_file)
            .args(["-p", &cfg.docker.project, "logs"]);
        if follow {
            command.arg("-f");
        }
        let status = command
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .status()
            .context("cannot run docker compose logs")?;
        if !status.success() {
            bail!("docker compose logs failed");
        }
        return Ok(());
    }

    let file = native_log_file(layout);
    let Some(file) = file else {
        println!("No log file yet. Start the server with `wepics start`.");
        return Ok(());
    };
    println!("{}", file.display());
    print_tail(&file, 120)?;
    if follow {
        follow_file(&file)?;
    }
    Ok(())
}

fn native_log_file(layout: &Layout) -> Option<PathBuf> {
    if layout.console_log.is_file() {
        return Some(layout.console_log.clone());
    }
    let dir = layout.logs_dir.clone();
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension().and_then(|value| value.to_str()) != Some("log") {
                return None;
            }
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some((modified, path))
        })
        .collect();
    files.sort_by_key(|(modified, _)| *modified);
    files.pop().map(|(_, path)| path)
}

fn print_tail(path: &Path, lines: usize) -> Result<()> {
    let text = fs::read_to_string(path).unwrap_or_default();
    let start = text.len().saturating_sub(256 * 1024);
    let text = &text[start..];
    let all: Vec<&str> = text.lines().collect();
    let from = all.len().saturating_sub(lines);
    for line in &all[from..] {
        println!("{line}");
    }
    Ok(())
}

fn tail_text(path: &Path, lines: usize) -> String {
    let text = fs::read_to_string(path).unwrap_or_default();
    let all: Vec<&str> = text.lines().collect();
    let from = all.len().saturating_sub(lines);
    all[from..].join("\n")
}

fn follow_file(path: &Path) -> Result<()> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::End(0))?;
    let mut buffer = [0_u8; 8192];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            thread::sleep(Duration::from_millis(500));
        } else {
            std::io::stdout().write_all(&buffer[..read])?;
            let _ = std::io::stdout().flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_use_localhost() {
        assert_eq!(https_url_for(33643), "https://localhost:33643");
    }

    #[test]
    fn compose_file_uses_the_configured_ports_and_media() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = LauncherConfig::default();
        cfg.native.install_dir = dir.path().to_path_buf();
        cfg.server.http_port = 34080;
        cfg.server.https_port = 34043;
        let layout = Layout::new(&cfg);
        write_compose(&cfg, &layout).unwrap();
        let text = fs::read_to_string(&layout.compose_file).unwrap();
        assert!(text.contains("\"34080:80\""));
        assert!(text.contains("\"34043:443\""));
        assert!(text.contains("wepics-data:/data"));
        assert!(
            text.replace("\\\\", "\\")
                .contains(&layout.media_dir.display().to_string())
        );
    }

    #[test]
    fn compose_file_mounts_an_inside_database() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = LauncherConfig::default();
        cfg.native.install_dir = dir.path().to_path_buf();
        cfg.native.media = dir.path().join("library");
        cfg.storage.media = crate::config::MediaLocation::External;
        cfg.storage.database = crate::config::DatabaseLocation::Inside;
        let layout = Layout::new(&cfg);
        write_compose(&cfg, &layout).unwrap();
        let text = fs::read_to_string(&layout.compose_file).unwrap();
        assert!(text.contains("PATH_DATABASE: \"/media/.wepics/wepics.db\""));
        assert!(
            layout
                .database_path
                .ends_with(Path::new("library").join(".wepics").join("wepics.db"))
        );
    }

    #[test]
    fn compose_file_mounts_a_beside_database() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = LauncherConfig::default();
        cfg.native.install_dir = dir.path().to_path_buf();
        cfg.native.media = dir.path().join("library");
        cfg.storage.media = crate::config::MediaLocation::External;
        cfg.storage.database = crate::config::DatabaseLocation::Beside;
        let layout = Layout::new(&cfg);
        write_compose(&cfg, &layout).unwrap();
        let text = fs::read_to_string(&layout.compose_file).unwrap();
        assert!(text.contains("PATH_DATABASE: \"/db/wepics.db\""));
        assert!(text.replace("\\\\", "\\").contains(&format!(
            "\"{}\":/db",
            layout.database_path.parent().unwrap().display()
        )));
    }

    #[test]
    fn parses_the_bound_port_from_a_colored_startup_report() {
        let text = "\u{1b}[38;5;30mHTTP:\u{1b}[0m     http://0.0.0.0:33681\nHTTPS:    https://0.0.0.0:33644\n";
        assert_eq!(parse_http_port(text), Some(33681));
    }

    #[test]
    fn parses_both_http_and_https_ports() {
        let text = "HTTP:     http://0.0.0.0:33681\nHTTPS:    https://0.0.0.0:33644\n";
        assert_eq!(parse_http_port(text), Some(33681));
        assert_eq!(parse_https_port(text), Some(33644));
    }

    #[test]
    fn port_probe_handles_a_free_port() {
        // Port 1 is normally closed for unprivileged test processes.
        assert!(!port_open(1));
    }
}
