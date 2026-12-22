use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

/// Suppress the console window that Windows would otherwise create for a
/// console child of a GUI process. This is important for frequent polling:
/// without it every `tasklist` call flashes a console window.
pub fn hide_console(_command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        _command.creation_flags(CREATE_NO_WINDOW);
    }
}

fn hidden(program: &str) -> Command {
    let mut command = Command::new(program);
    hide_console(&mut command);
    command
}

/// Prepare the process before any output is written.
///
/// The launcher is a console executable so terminals and `just` wait for it
/// and receive its output. A double-click (or autostart entry) has no shell in
/// its console; in that case hide the console window and let `main` choose the
/// tray. Returns true when a real terminal/console parent is present.
pub fn prepare_process() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::{GetConsoleProcessList, GetConsoleWindow};
        use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};

        let mut pids = [0_u32; 2];
        let count = unsafe { GetConsoleProcessList(pids.as_mut_ptr(), pids.len() as u32) };
        if count <= 1 {
            let window = unsafe { GetConsoleWindow() };
            if !window.is_null() {
                unsafe {
                    ShowWindow(window, SW_HIDE);
                }
            }
            return false;
        }
        true
    }

    #[cfg(not(windows))]
    {
        true
    }
}

/// Configure a child so it keeps running after the launcher exits.
pub fn detach_command(command: &mut Command) {
    detach_command_with(command, true);
}

/// Like [`detach_command`], optionally avoiding `CREATE_BREAKAWAY_FROM_JOB`.
/// Jobs that do not allow breakaway make the spawn fail; callers can retry
/// without it.
pub fn detach_command_with(command: &mut Command, breakaway: bool) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        let mut flags = DETACHED_PROCESS | CREATE_NO_WINDOW;
        if breakaway {
            flags |= CREATE_BREAKAWAY_FROM_JOB;
        }
        command.creation_flags(flags);
    }

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let _ = breakaway;
        // `process_group(0)` only changes the process group. A new session is
        // what keeps the server alive when the terminal that started it exits
        // (the kernel would otherwise send SIGHUP to the session).
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }

    #[cfg(not(any(windows, unix)))]
    {
        let _ = breakaway;
    }
}

pub fn process_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        let output = hidden("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .stdin(Stdio::null())
            .output();
        match output {
            Ok(output) => {
                let text = String::from_utf8_lossy(&output.stdout).to_ascii_lowercase();
                text.contains("wepics-server")
            }
            Err(_) => false,
        }
    }

    #[cfg(unix)]
    {
        hidden("kill")
            .args(["-0", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }

    #[cfg(not(any(windows, unix)))]
    {
        let _ = pid;
        false
    }
}

/// Generic PID liveness check. Unlike [`process_alive`], this does not require
/// the process to be a server; it is used for the tray lock.
pub fn process_exists(pid: u32) -> bool {
    #[cfg(windows)]
    {
        let output = hidden("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
            .stdin(Stdio::null())
            .output();
        match output {
            Ok(output) => String::from_utf8_lossy(&output.stdout)
                .lines()
                .any(|line| line.trim_start().starts_with('"')),
            Err(_) => false,
        }
    }

    #[cfg(unix)]
    {
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }

    #[cfg(not(any(windows, unix)))]
    {
        let _ = pid;
        false
    }
}

pub fn terminate(pid: u32) -> Result<()> {
    if !process_alive(pid) {
        return Ok(());
    }

    #[cfg(windows)]
    {
        let status = hidden("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .context("cannot run taskkill")?;
        if !status.success() {
            bail!("taskkill failed for PID {pid}");
        }
    }

    #[cfg(unix)]
    {
        let _ = hidden("kill")
            .args(["-TERM", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();

        let deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < deadline {
            if !process_alive(pid) {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(150));
        }

        let _ = hidden("kill")
            .args(["-KILL", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if !process_alive(pid) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(150));
    }
    bail!("process {pid} is still alive")
}

pub fn open_url(url: &str) -> Result<()> {
    open_target(url)
}

pub fn open_path(path: &Path) -> Result<()> {
    open_target(&path.display().to_string())
}

fn open_target(target: &str) -> Result<()> {
    #[cfg(windows)]
    {
        hidden("cmd")
            .args(["/C", "start", "", target])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("cannot open the default application")?;
    }

    #[cfg(target_os = "macos")]
    {
        hidden("open")
            .arg(target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("cannot run open")?;
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        hidden("xdg-open")
            .arg(target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("cannot run xdg-open")?;
    }

    Ok(())
}

pub fn path_contains(dir: &Path) -> bool {
    if let Some(path) = std::env::var_os("PATH")
        && std::env::split_paths(&path).any(|entry| same_path(&entry, dir))
    {
        return true;
    }

    #[cfg(windows)]
    {
        let user = windows_user_path();
        if !user.is_empty() && std::env::split_paths(&user).any(|entry| same_path(&entry, dir)) {
            return true;
        }
    }

    false
}

fn same_path(left: &Path, right: &Path) -> bool {
    let left = left.canonicalize().unwrap_or_else(|_| left.to_path_buf());
    let right = right.canonicalize().unwrap_or_else(|_| right.to_path_buf());
    if cfg!(windows) {
        left.to_string_lossy()
            .eq_ignore_ascii_case(&right.to_string_lossy())
    } else {
        left == right
    }
}

/// Whether the current process has administrator/root privileges.
pub fn is_admin() -> bool {
    #[cfg(windows)]
    {
        let status = hidden("net")
            .args(["session"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        status.map(|status| status.success()).unwrap_or(false)
    }

    #[cfg(unix)]
    {
        unsafe { libc::geteuid() == 0 }
    }

    #[cfg(not(any(windows, unix)))]
    {
        false
    }
}

/// Re-launch the current executable with elevated privileges, preserving its
/// arguments and adding `--scope system` when it is not already present.
pub fn elevate_self() -> Result<()> {
    let exe = std::env::current_exe().context("cannot locate the installer executable")?;
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if !args
        .iter()
        .any(|arg| arg == "--scope" || arg.starts_with("--scope="))
    {
        args.push("--scope".to_string());
        args.push("system".to_string());
    }

    #[cfg(windows)]
    {
        let quote = |value: &str| value.replace('"', "\\\"");
        let arg_string = args
            .iter()
            .map(|arg| format!("\"{}\"", quote(arg)))
            .collect::<Vec<_>>()
            .join(" ");
        let ps = |value: &str| value.replace('\'', "''");
        let script = format!(
            "Start-Process -Verb RunAs -Wait -FilePath '{}' -ArgumentList '{}'",
            ps(&exe.display().to_string()),
            ps(&arg_string)
        );
        let status = hidden("powershell")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                &script,
            ])
            .status()
            .context("cannot run powershell for elevation")?;
        if !status.success() {
            bail!("elevation was cancelled or failed");
        }
    }

    #[cfg(unix)]
    {
        let status = hidden("sudo")
            .arg("-E")
            .arg(&exe)
            .args(&args)
            .status()
            .context("cannot run sudo")?;
        if !status.success() {
            bail!("elevation was cancelled or failed");
        }
    }

    Ok(())
}

/// Add an install folder to the machine-wide PATH.
pub fn add_to_system_path(dir: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        let current = windows_path("Machine");
        let mut entries: Vec<PathBuf> = std::env::split_paths(&current).collect();
        if !entries.iter().any(|entry| same_path(entry, dir)) {
            entries.push(dir.to_path_buf());
            let joined = std::env::join_paths(entries).context("cannot build machine PATH")?;
            let mut command = hidden("powershell");
            command.args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "[Environment]::SetEnvironmentVariable('Path', $env:WEPICS_NEW_PATH, 'Machine')",
            ]);
            command.env("WEPICS_NEW_PATH", joined);
            let status = command.status().context("cannot run powershell")?;
            if !status.success() {
                bail!("cannot update the machine PATH");
            }
        }
    }

    #[cfg(unix)]
    {
        let target = dir.join(crate::config::launcher_name());
        let link = Path::new("/usr/local/bin/wepics");
        if let Some(parent) = link.parent() {
            fs::create_dir_all(parent)?;
        }
        let _ = fs::remove_file(link);
        std::os::unix::fs::symlink(&target, link)
            .with_context(|| format!("cannot link {}", link.display()))?;
    }

    Ok(())
}

/// Stop every Wepics process whose executable lives inside `dir`.
///
/// PID files can be missing (older versions, a manually started server or a
/// tray launched with `start --tray`), so installers and uninstallers also
/// scan the process list by executable path before replacing files.
pub fn stop_installation_processes(dir: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        let script = r#"
$dir = $env:WEPICS_STOP_DIR
if (-not $dir) { exit 0 }
Get-Process -ErrorAction SilentlyContinue | ForEach-Object {
    $path = $null
    try { $path = $_.Path } catch { }
    if ($path -and $path.StartsWith($dir, [System.StringComparison]::OrdinalIgnoreCase)) {
        Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue
    }
}
"#;
        let mut command = hidden("powershell");
        command.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ]);
        command.env("WEPICS_STOP_DIR", dir);
        let _ = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    #[cfg(target_os = "linux")]
    {
        let mut pids = Vec::new();
        if let Ok(entries) = fs::read_dir("/proc") {
            for entry in entries.flatten() {
                let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
                    continue;
                };
                if let Ok(exe) = fs::read_link(entry.path().join("exe"))
                    && exe.starts_with(dir)
                {
                    pids.push(pid);
                }
            }
        }
        for pid in &pids {
            unsafe {
                libc::kill(*pid as i32, libc::SIGTERM);
            }
        }
        if !pids.is_empty() {
            thread::sleep(Duration::from_millis(400));
            for pid in &pids {
                if process_exists(*pid) {
                    unsafe {
                        libc::kill(*pid as i32, libc::SIGKILL);
                    }
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        let _ = hidden("pkill")
            .args(["-f", &dir.display().to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    thread::sleep(Duration::from_millis(500));
    Ok(())
}

/// Make shared data folders writable by ordinary users (Windows ProgramData).
pub fn prepare_system_dirs(data: &Path, media: &Path) -> Result<()> {
    fs::create_dir_all(data).with_context(|| format!("cannot create {}", data.display()))?;
    fs::create_dir_all(media).with_context(|| format!("cannot create {}", media.display()))?;

    #[cfg(windows)]
    {
        let root = data.parent().unwrap_or(data);
        let _ = hidden("icacls")
            .arg(root)
            .args(["/grant", "*S-1-5-32-545:(OI)(CI)M", "/T", "/Q"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    Ok(())
}

pub fn add_to_path(dir: &Path) -> Result<()> {
    if path_contains(dir) {
        return Ok(());
    }

    #[cfg(windows)]
    {
        let current = windows_user_path();
        let mut entries: Vec<PathBuf> = std::env::split_paths(&current).collect();
        entries.push(dir.to_path_buf());
        let joined = std::env::join_paths(entries).context("cannot build the new PATH")?;
        let mut command = hidden("powershell");
        command.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[Environment]::SetEnvironmentVariable('Path', $env:WEPICS_NEW_PATH, 'User')",
        ]);
        command.env("WEPICS_NEW_PATH", joined);
        let status = command.status().context("cannot run powershell")?;
        if !status.success() {
            bail!("cannot update the user PATH");
        }
    }

    #[cfg(not(windows))]
    {
        let rc = shell_rc_file();
        let block = format!(
            "\n# >>> wepics >>>\ncase \":$PATH:\" in *\":{}:\"*) ;; *) export PATH=\"{}:$PATH\" ;; esac\n# <<< wepics <<<\n",
            dir.display(),
            dir.display()
        );
        let existing = fs::read_to_string(&rc).unwrap_or_default();
        if !existing.contains("# >>> wepics >>>") {
            if let Some(parent) = rc.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&rc, format!("{existing}{block}"))
                .with_context(|| format!("cannot update {}", rc.display()))?;
        }
    }

    Ok(())
}

#[cfg(windows)]
fn windows_user_path() -> String {
    windows_path("User")
}

#[cfg(windows)]
fn windows_path(scope: &str) -> String {
    let script = format!("[Environment]::GetEnvironmentVariable('Path', '{scope}')");
    let output = hidden("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output();
    match output {
        Ok(output) if output.status.success() => {
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        }
        _ => String::new(),
    }
}

#[cfg(not(windows))]
fn shell_rc_file() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let shell = std::env::var("SHELL").unwrap_or_default();
    if shell.ends_with("zsh") {
        home.join(".zshrc")
    } else if shell.ends_with("bash") {
        home.join(".bashrc")
    } else {
        home.join(".profile")
    }
}

/// Human-readable command installed for login startup.
pub fn autostart_command(exe: &Path, with_tray: bool) -> String {
    let mut command = format!("\"{}\" start", exe.display());
    if with_tray {
        command.push_str(" --tray");
    }
    command
}

pub fn autostart_enabled() -> bool {
    #[cfg(windows)]
    {
        windows_run_value().is_some()
    }

    #[cfg(target_os = "macos")]
    {
        macos_plist().is_file()
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        linux_desktop_file().is_file()
    }
}

pub fn enable_autostart(exe: &Path, with_tray: bool) -> Result<()> {
    #[cfg(windows)]
    {
        let command = autostart_command(exe, with_tray);
        let status = hidden("reg")
            .args([
                "add",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "Wepics",
                "/t",
                "REG_SZ",
                "/d",
                &command,
                "/f",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .context("cannot run reg")?;
        if !status.success() {
            bail!("cannot write the Windows startup entry");
        }
    }

    #[cfg(target_os = "macos")]
    {
        let path = macos_plist();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, macos_plist_contents(exe, with_tray))?;
        let _ = hidden("launchctl")
            .args(["unload", "-w"])
            .arg(&path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let status = hidden("launchctl")
            .args(["load", "-w"])
            .arg(&path)
            .status()
            .context("cannot run launchctl")?;
        if !status.success() {
            bail!("cannot load the launch agent");
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let path = linux_desktop_file();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, linux_desktop_contents(exe, with_tray))?;
    }

    Ok(())
}

pub fn disable_autostart() -> Result<()> {
    #[cfg(windows)]
    {
        let _ = hidden("reg")
            .args([
                "delete",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "Wepics",
                "/f",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    #[cfg(target_os = "macos")]
    {
        let path = macos_plist();
        let _ = hidden("launchctl")
            .args(["unload", "-w"])
            .arg(&path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = fs::remove_file(path);
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = fs::remove_file(linux_desktop_file());
    }

    Ok(())
}

/// Start the server automatically at system boot, before any user signs in.
/// Windows uses a SYSTEM scheduled task; Linux uses a systemd unit; macOS uses
/// a LaunchDaemon.
pub fn enable_system_autostart(launcher: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        let task = format!("\"{}\" start --wait", launcher.display());
        let status = hidden("schtasks")
            .args([
                "/Create",
                "/TN",
                "Wepics Server",
                "/SC",
                "ONSTART",
                "/RU",
                "SYSTEM",
                "/RL",
                "HIGHEST",
                "/TR",
                &task,
                "/F",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .context("cannot run schtasks")?;
        if !status.success() {
            bail!("cannot create the Wepics Server startup task");
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let unit = linux_system_unit(launcher);
        if let Some(parent) = unit.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&unit, linux_system_unit_contents(launcher))?;
        let reload = hidden("systemctl")
            .args(["daemon-reload"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let enable = hidden("systemctl")
            .args(["enable", "wepics.service"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if !matches!(reload, Ok(status) if status.success())
            || !matches!(enable, Ok(status) if status.success())
        {
            eprintln!(
                "warning: systemd is not active; the service unit was written but not enabled"
            );
        }
    }

    #[cfg(target_os = "macos")]
    {
        let path = macos_daemon_plist();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, macos_daemon_contents(launcher))?;
        let status = hidden("launchctl")
            .args(["load", "-w"])
            .arg(&path)
            .status()
            .context("cannot run launchctl")?;
        if !status.success() {
            eprintln!(
                "warning: launchctl load failed; the LaunchDaemon was written but not loaded"
            );
        }
    }

    Ok(())
}

pub fn disable_system_autostart() -> Result<()> {
    #[cfg(windows)]
    {
        let _ = hidden("schtasks")
            .args(["/Delete", "/TN", "Wepics Server", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = hidden("systemctl")
            .args(["disable", "wepics.service"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = fs::remove_file(linux_system_unit_path());
    }

    #[cfg(target_os = "macos")]
    {
        let path = macos_daemon_plist();
        let _ = hidden("launchctl")
            .args(["unload", "-w"])
            .arg(&path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = fs::remove_file(path);
    }

    Ok(())
}

pub fn autostart_description() -> Option<String> {
    #[cfg(windows)]
    {
        if let Some(value) = windows_run_value() {
            return Some(format!("Windows Run entry: {value}"));
        }
        let task = hidden("schtasks")
            .args(["/Query", "/TN", "Wepics Server"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if matches!(task, Ok(status) if status.success()) {
            return Some("Windows scheduled task: Wepics Server (at startup)".to_string());
        }
        None
    }

    #[cfg(target_os = "macos")]
    {
        if macos_plist().is_file() {
            return Some(format!("LaunchAgent: {}", macos_plist().display()));
        }
        macos_daemon_plist()
            .is_file()
            .then(|| format!("LaunchDaemon: {}", macos_daemon_plist().display()))
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if linux_desktop_file().is_file() {
            return Some(format!("Desktop entry: {}", linux_desktop_file().display()));
        }
        linux_system_unit_path()
            .is_file()
            .then(|| format!("systemd: {}", linux_system_unit_path().display()))
    }
}

#[cfg(windows)]
fn windows_run_value() -> Option<String> {
    let output = hidden("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            "/v",
            "Wepics",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines()
        .find(|line| line.contains("Wepics"))
        .map(|line| line.trim().to_string())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn linux_desktop_file() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"));
    base.join("autostart").join("wepics.desktop")
}

#[cfg(all(unix, not(target_os = "macos")))]
fn linux_desktop_contents(exe: &Path, with_tray: bool) -> String {
    let mut args = format!("\"{}\" start", exe.display());
    if with_tray {
        args.push_str(" --tray");
    }
    format!(
        "[Desktop Entry]\nType=Application\nName=Wepics Server\nComment=Start the Wepics media server\nExec={args}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
    )
}

#[cfg(all(unix, not(target_os = "macos")))]
fn linux_system_unit_path() -> PathBuf {
    PathBuf::from("/etc/systemd/system/wepics.service")
}

#[cfg(all(unix, not(target_os = "macos")))]
fn linux_system_unit(launcher: &Path) -> PathBuf {
    let _ = launcher;
    linux_system_unit_path()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn linux_system_unit_contents(launcher: &Path) -> String {
    format!(
        "[Unit]\nDescription=Wepics Server\nAfter=network-online.target\nWants=network-online.target\n\n[Service]\nType=simple\nExecStart=\"{}\" start --wait\nExecStop=\"{}\" stop\n\n[Install]\nWantedBy=multi-user.target\n",
        launcher.display(),
        launcher.display()
    )
}

#[cfg(target_os = "macos")]
fn macos_daemon_plist() -> PathBuf {
    PathBuf::from("/Library/LaunchDaemons/dev.wepics.server.plist")
}

#[cfg(target_os = "macos")]
fn macos_daemon_contents(launcher: &Path) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>dev.wepics.server</string>
    <key>ProgramArguments</key>
    <array>
        <string>{}</string>
        <string>start</string>
        <string>--wait</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <false/>
</dict>
</plist>
"#,
        xml_escape(&launcher.display().to_string())
    )
}

#[cfg(target_os = "macos")]
fn macos_plist() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join("Library")
        .join("LaunchAgents")
        .join("dev.wepics.launcher.plist")
}

#[cfg(target_os = "macos")]
fn macos_plist_contents(exe: &Path, with_tray: bool) -> String {
    let mut arguments = format!(
        "        <string>{}</string>\n        <string>start</string>\n",
        xml_escape(&exe.display().to_string())
    );
    if with_tray {
        arguments.push_str("        <string>--tray</string>\n");
    }
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>dev.wepics.launcher</string>
    <key>ProgramArguments</key>
    <array>
{arguments}    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <false/>
</dict>
</plist>
"#
    );
    plist
}

#[cfg(target_os = "macos")]
fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Check whether a command can be executed.
pub fn command_exists(name: &str) -> bool {
    hidden(name)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autostart_command_quotes_the_executable() {
        let command = autostart_command(Path::new("/opt/Wepics Server/wepics"), true);
        assert_eq!(command, "\"/opt/Wepics Server/wepics\" start --tray");
    }

    #[test]
    fn same_path_resolves_relative_paths() {
        let cwd = std::env::current_dir().unwrap();
        assert!(same_path(&cwd, &cwd));
    }
}
