use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::config::{EngineMode, LauncherConfig, Layout};
use crate::platform;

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
            return Status::Running {
                url: http_url_for(cfg.server.http_port),
                pid: Some(pid),
            };
        }
        let _ = fs::remove_file(&layout.pid_file);
    }

    if health_ok(cfg.server.http_port) {
        return Status::Running {
            url: http_url_for(cfg.server.http_port),
            pid: None,
        };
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
                    url: http_url_for(cfg.server.http_port),
                    pid: None,
                }
            } else {
                Status::Stopped
            }
        }
        _ => Status::Stopped,
    }
}

pub fn start(cfg: &LauncherConfig, layout: &Layout) -> Result<()> {
    match cfg.engine.mode {
        EngineMode::Native => start_native(cfg, layout),
        EngineMode::Docker => start_docker(cfg, layout),
    }
}

fn start_native(cfg: &LauncherConfig, layout: &Layout) -> Result<()> {
    match native_status(cfg, layout) {
        Status::Running { .. } => {
            println!(
                "Wepics Server is already running at {}",
                http_url_for(cfg.server.http_port)
            );
            return Ok(());
        }
        Status::NotInstalled(reason) => {
            bail!("{reason}. Run `wepics install` first.");
        }
        Status::Stopped => {}
    }

    layout.ensure_runtime_dirs()?;
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&layout.console_log)
        .with_context(|| format!("cannot open {}", layout.console_log.display()))?;
    let log_err = log.try_clone().context("cannot duplicate the log handle")?;

    let build = |breakaway: bool| -> Result<Command> {
        let mut command = Command::new(&layout.server_binary);
        command
            .current_dir(&layout.install_dir)
            .arg("--path-data")
            .arg(&layout.data_dir)
            .arg("--path-public")
            .arg(&layout.public_dir)
            .arg("--path-media")
            .arg(&layout.media_dir)
            .arg("--serve-http-port")
            .arg(cfg.server.http_port.to_string())
            .arg("--serve-https-port")
            .arg(cfg.server.https_port.to_string());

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

    let started = wait_for_http(cfg, Some(&mut child), Duration::from_secs(30));
    match started {
        Wait::Ready => {
            println!("Wepics Server started (native, PID {pid})");
            println!("  {}", http_url_for(cfg.server.http_port));
            Ok(())
        }
        Wait::Exited => {
            let _ = fs::remove_file(&layout.pid_file);
            let tail = tail_text(&layout.console_log, 30);
            bail!(
                "server exited during startup. Last log lines:\n{tail}\nLog: {}",
                layout.console_log.display()
            );
        }
        Wait::Timeout => {
            println!("Wepics Server started (native, PID {pid})");
            println!("  startup is still in progress; check `wepics logs` if it does not respond");
            Ok(())
        }
    }
}

fn start_docker(cfg: &LauncherConfig, layout: &Layout) -> Result<()> {
    match docker_status(cfg, layout) {
        Status::Running { .. } => {
            println!(
                "Wepics Server is already running at {}",
                http_url_for(cfg.server.http_port)
            );
            return Ok(());
        }
        Status::NotInstalled(reason) => {
            bail!("{reason}. Run `wepics install` first.");
        }
        Status::Stopped => {}
    }

    if !layout.compose_file.is_file() {
        write_compose(cfg, layout)?;
    }
    fs::create_dir_all(layout.docker_media_dir())?;

    run_docker_compose(cfg, layout, &["up", "-d"])?;
    println!("Wepics Server started (docker)");
    println!("  {}", http_url_for(cfg.server.http_port));
    Ok(())
}

pub fn stop(cfg: &LauncherConfig, layout: &Layout) -> Result<()> {
    match cfg.engine.mode {
        EngineMode::Native => stop_native(cfg, layout),
        EngineMode::Docker => stop_docker(cfg, layout),
    }
}

fn stop_native(cfg: &LauncherConfig, layout: &Layout) -> Result<()> {
    let Some(pid) = read_pid(layout) else {
        if port_open(cfg.server.http_port) || port_open(cfg.server.https_port) {
            bail!(
                "the server is running but its PID file is missing; stop it from the process list"
            );
        }
        println!("Wepics Server is not running");
        return Ok(());
    };

    if !platform::process_alive(pid) {
        let _ = fs::remove_file(&layout.pid_file);
        println!("Wepics Server is not running (removed a stale PID file)");
        return Ok(());
    }

    platform::terminate(pid)?;
    let _ = fs::remove_file(&layout.pid_file);
    println!("Wepics Server stopped");
    Ok(())
}

fn stop_docker(cfg: &LauncherConfig, layout: &Layout) -> Result<()> {
    if !layout.compose_file.is_file() {
        println!("Wepics Server is not installed for Docker");
        return Ok(());
    }
    run_docker_compose(cfg, layout, &["down", "--remove-orphans"])?;
    println!("Wepics Server stopped");
    Ok(())
}

pub fn restart(cfg: &LauncherConfig, layout: &Layout) -> Result<()> {
    let _ = stop(cfg, layout);
    thread::sleep(Duration::from_millis(500));
    start(cfg, layout)
}

pub fn open(cfg: &LauncherConfig, layout: &Layout) -> Result<()> {
    match status(cfg, layout) {
        Status::Running { .. } => {
            let url = http_url_for(cfg.server.http_port);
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
    println!("  install: {}", layout.install_dir.display());
    println!("  data:    {}", layout.data_dir.display());
    println!("  config:  {}", layout.config_path.display());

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
        Status::Running { .. } => format!(
            "Running ({}) - {}",
            cfg.engine.mode,
            http_url_for(cfg.server.http_port)
        ),
        Status::Stopped => format!("Stopped ({})", cfg.engine.mode),
        Status::NotInstalled(_) => "Not installed".to_string(),
    }
}

pub fn http_url_for(port: u16) -> String {
    format!("http://localhost:{port}")
}

fn wait_for_http(
    cfg: &LauncherConfig,
    mut child: Option<&mut std::process::Child>,
    limit: Duration,
) -> Wait {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        if health_ok(cfg.server.http_port) {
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
    let media = layout.docker_media_dir();
    fs::create_dir_all(&media)?;
    let media_arg = serde_json::to_string(&media.to_string_lossy())?;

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
    volumes:
      - {volume}:/data
      - {media_arg}:/media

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
    let dir = layout.data_dir.join("logs");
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
        assert_eq!(http_url_for(33680), "http://localhost:33680");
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
    fn port_probe_handles_a_free_port() {
        // Port 1 is normally closed for unprivileged test processes.
        assert!(!port_open(1));
    }
}
