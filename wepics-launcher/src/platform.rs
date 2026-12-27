use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::config::Layout;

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
        use std::fs::OpenOptions;
        use std::os::windows::io::IntoRawHandle;
        use windows_sys::Win32::System::Console::{
            FreeConsole, GetConsoleProcessList, GetConsoleWindow, STD_ERROR_HANDLE,
            STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindowVisible, SW_HIDE, ShowWindow};

        let mut pids = [0_u32; 2];
        let count = unsafe { GetConsoleProcessList(pids.as_mut_ptr(), pids.len() as u32) };
        if count <= 1 {
            // A console created by Explorer/Run/Start menu is detached instead
            // of only hidden: this also closes a Windows Terminal tab/window
            // and prevents the window from reappearing later. Point the
            // standard handles at NUL first so later println! calls still work.
            let null = |write: bool| {
                let file = if write {
                    OpenOptions::new().write(true).open("NUL")
                } else {
                    OpenOptions::new().read(true).open("NUL")
                }
                .ok()?;
                Some(file.into_raw_handle())
            };
            if let Some(handle) = null(true) {
                unsafe {
                    SetStdHandle(STD_OUTPUT_HANDLE, handle as _);
                    SetStdHandle(STD_ERROR_HANDLE, handle as _);
                }
            }
            if let Some(handle) = null(false) {
                unsafe {
                    SetStdHandle(STD_INPUT_HANDLE, handle as _);
                }
            }
            let window = unsafe { GetConsoleWindow() };
            if !window.is_null() && unsafe { IsWindowVisible(window) } != 0 {
                unsafe {
                    ShowWindow(window, SW_HIDE);
                }
            }
            unsafe {
                FreeConsole();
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
    #[cfg(not(windows))]
    let _ = dir;

    #[cfg(windows)]
    {
        update_windows_path("add", "Machine", dir)?;
    }

    Ok(())
}

/// Install the command shims (or symlinks) in the layout's shim directory.
///
/// Only the shim directory is added to PATH. On Windows this writes `.cmd`
/// wrappers so `wepics` can later point at the future GUI App CLI; on Unix it
/// installs a single `wepics` symlink to the launcher.
pub fn install_shims(layout: &Layout, launcher: &Path) -> Result<()> {
    fs::create_dir_all(&layout.shim_dir)
        .with_context(|| format!("cannot create {}", layout.shim_dir.display()))?;

    #[cfg(windows)]
    {
        let launcher_rel = relative_path(&layout.shim_dir, launcher)
            .unwrap_or_else(|| launcher.to_path_buf())
            .to_string_lossy()
            .replace('/', "\\");
        let app = layout.paths.app_dir().join("wepics.exe");
        let app_rel = relative_path(&layout.shim_dir, &app)
            .unwrap_or(app)
            .to_string_lossy()
            .replace('/', "\\");

        let launcher_shim = format!("@echo off\r\n\"%~dp0{launcher_rel}\" %*\r\n");
        fs::write(layout.shim_dir.join("wepics-launcher.cmd"), launcher_shim)
            .with_context(|| format!("cannot write shim in {}", layout.shim_dir.display()))?;

        let alias = format!(
            "@echo off\r\nsetlocal\r\nset \"APP=%~dp0{app_rel}\"\r\nif exist \"%APP%\" (\r\n  \"%APP%\" %*\r\n) else (\r\n  \"%~dp0{launcher_rel}\" %*\r\n)\r\n"
        );
        fs::write(layout.shim_dir.join("wepics.cmd"), alias)
            .with_context(|| format!("cannot write shim in {}", layout.shim_dir.display()))?;
    }

    #[cfg(unix)]
    {
        let _ = launcher;
        let link = layout.shim_dir.join("wepics");
        let target =
            relative_path(&layout.shim_dir, launcher).unwrap_or_else(|| launcher.to_path_buf());
        remove_link_or_file(&link);
        std::os::unix::fs::symlink(&target, &link)
            .with_context(|| format!("cannot link {}", link.display()))?;

        // Legacy releases also exposed `wepics-server`; remove a stale link.
        let server_link = layout.shim_dir.join("wepics-server");
        remove_link_or_file(&server_link);
        if layout.paths.portable {
            let server_target = relative_path(&layout.shim_dir, &layout.server_binary)
                .unwrap_or_else(|| layout.server_binary.clone());
            let _ = std::os::unix::fs::symlink(server_target, &server_link);
        }
    }

    Ok(())
}

/// Add the shim directory to user or system PATH.
pub fn add_shims_to_path(layout: &Layout, system: bool) -> Result<()> {
    #[cfg(windows)]
    {
        if system {
            add_to_system_path(&layout.shim_dir)
        } else {
            add_to_path(&layout.shim_dir)
        }
    }
    #[cfg(unix)]
    {
        let _ = system;
        if system {
            // The system shim lives in /usr/bin (or /usr/local/bin on macOS),
            // which is already on PATH.
            Ok(())
        } else {
            add_to_path(&layout.shim_dir)
        }
    }
}

/// Remove the command shims and PATH entry added by [`install_shims`].
pub fn remove_shims(layout: &Layout, system: bool) -> Result<()> {
    #[cfg(windows)]
    {
        for name in ["wepics.cmd", "wepics-launcher.cmd"] {
            let _ = fs::remove_file(layout.shim_dir.join(name));
        }
        let _ = remove_dir_if_empty(&layout.shim_dir);
        if system {
            remove_from_windows_path(&layout.shim_dir, "Machine")?;
        } else {
            remove_from_windows_path(&layout.shim_dir, "User")?;
        }
    }
    #[cfg(unix)]
    {
        let _ = system;
        remove_link_or_file(&layout.shim_dir.join("wepics"));
        remove_link_or_file(&layout.shim_dir.join("wepics-launcher"));
        let _ = remove_dir_if_empty(&layout.shim_dir);
        if !system {
            remove_from_shell_rc(&layout.shim_dir);
        }
    }
    Ok(())
}

#[cfg(unix)]
fn remove_link_or_file(path: &Path) {
    let _ = fs::remove_file(path);
}

fn remove_dir_if_empty(path: &Path) -> std::io::Result<()> {
    if fs::read_dir(path)?.next().is_none() {
        fs::remove_dir(path)?;
    }
    Ok(())
}

/// Creates OS integration entries for a native install:
/// Start Menu shortcuts + uninstall registration on Windows, a `.desktop`
/// entry on Linux, and nothing extra on macOS (the `.app` bundle and
/// LaunchAgent cover it).
pub fn install_os_integration(layout: &Layout, launcher: &Path, system: bool) -> Result<()> {
    #[cfg(windows)]
    {
        crate::platform::windows_install_integration(layout, launcher, system)?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = (system, launcher);
        if let Some(applications) = &layout.paths.applications_dir {
            fs::create_dir_all(applications)?;
            let desktop = applications.join("wepics-server.desktop");
            let exec = format!("\"{}\"", launcher.display());
            let contents = format!(
                "[Desktop Entry]\nType=Application\nName=Wepics Server\nComment=Run Wepics Server\nExec={exec}\nTerminal=false\nCategories=Graphics;Viewer;\n"
            );
            fs::write(&desktop, contents)
                .with_context(|| format!("cannot write {}", desktop.display()))?;
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = (layout, launcher, system);
    }
    Ok(())
}

/// Removes Start Menu / desktop / uninstall registration entries.
pub fn remove_os_integration(layout: &Layout, system: bool) -> Result<()> {
    #[cfg(windows)]
    {
        crate::platform::windows_remove_integration(layout, system)?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = system;
        if let Some(applications) = &layout.paths.applications_dir {
            let _ = fs::remove_file(applications.join("wepics-server.desktop"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = (layout, system);
    }
    Ok(())
}

#[cfg(windows)]
fn windows_install_integration(layout: &Layout, launcher: &Path, system: bool) -> Result<()> {
    let start_menu = layout
        .paths
        .start_menu_dir
        .clone()
        .unwrap_or_else(|| layout.install_dir.clone());
    fs::create_dir_all(&start_menu)?;
    let shortcut_script = r#"
$ws = New-Object -ComObject WScript.Shell
$s = $ws.CreateShortcut($env:WEPICS_LNK)
$s.TargetPath = $env:WEPICS_TARGET
$s.Arguments = $env:WEPICS_ARGS
$s.Save()
"#;
    for (name, target, args) in [
        (
            "Wepics Server.lnk".to_string(),
            launcher.to_path_buf(),
            String::new(),
        ),
        (
            "Wepics.lnk".to_string(),
            layout.launcher_binary_path.clone(),
            String::new(),
        ),
    ] {
        let mut command = hidden("powershell");
        command
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                shortcut_script,
            ])
            .env("WEPICS_LNK", start_menu.join(&name))
            .env("WEPICS_TARGET", &target)
            .env("WEPICS_ARGS", args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let status = command.status().context("cannot run powershell")?;
        if !status.success() {
            bail!("cannot create the Start Menu shortcut {name}");
        }
    }

    let root = if system { "HKLM" } else { "HKCU" };
    let key = format!(r"{root}\Software\Microsoft\Windows\CurrentVersion\Uninstall\Wepics.Server");
    let uninstall = format!("\"{}\" uninstall", launcher.display());
    let quiet = format!("\"{}\" uninstall --yes", launcher.display());
    let icon = format!("{},0", launcher.display());
    let entries = [
        ("DisplayName", "Wepics Server".to_string()),
        ("DisplayVersion", env!("CARGO_PKG_VERSION").to_string()),
        ("Publisher", "Wepics".to_string()),
        (
            "InstallLocation",
            layout.paths.install_root.display().to_string(),
        ),
        ("DisplayIcon", icon),
        ("UninstallString", uninstall),
        ("QuietUninstallString", quiet),
    ];
    for (name, value) in entries {
        let _ = hidden("reg")
            .args(["add", &key, "/v", name, "/t", "REG_SZ", "/d", &value, "/f"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    for (name, value) in [("NoModify", "1"), ("NoRepair", "1")] {
        let _ = hidden("reg")
            .args([
                "add",
                &key,
                "/v",
                name,
                "/t",
                "REG_DWORD",
                "/d",
                value,
                "/f",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    Ok(())
}

#[cfg(windows)]
fn windows_remove_integration(layout: &Layout, system: bool) -> Result<()> {
    if let Some(start_menu) = &layout.paths.start_menu_dir {
        let _ = fs::remove_file(start_menu.join("Wepics Server.lnk"));
        let _ = fs::remove_file(start_menu.join("Wepics.lnk"));
        let _ = fs::remove_dir(start_menu);
    }
    let root = if system { "HKLM" } else { "HKCU" };
    let key = format!(r"{root}\Software\Microsoft\Windows\CurrentVersion\Uninstall\Wepics.Server");
    let _ = hidden("reg")
        .args(["delete", &key, "/f"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    Ok(())
}

/// Update one PATH entry atomically from PowerShell: read the raw registry value
/// without expanding `%VARIABLES%`, preserve the value kind, and leave PATH
/// untouched if the value cannot be read or is already in the desired state.
#[cfg(windows)]
const UPDATE_WINDOWS_PATH_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
$op = $env:WEPICS_PATH_OP
$scope = $env:WEPICS_PATH_SCOPE
$dir = $env:WEPICS_PATH_DIR
if ([string]::IsNullOrWhiteSpace($dir)) { exit 2 }
if ($scope -eq 'User') {
  $root = [Microsoft.Win32.Registry]::CurrentUser
  $sub = 'Environment'
} elseif ($scope -eq 'Machine') {
  $root = [Microsoft.Win32.Registry]::LocalMachine
  $sub = 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment'
} else { exit 2 }
function Normalize-PathEntry($value) {
  if ($null -eq $value) { return '' }
  $t = ([string]$value).Trim()
  $q = [string][char]34
  if (($t.Length -ge 2) -and $t.StartsWith($q) -and $t.EndsWith($q)) { $t = $t.Substring(1, $t.Length - 2) }
  $t = $t.TrimEnd([char]92)
  if ($t -eq '') { return '' }
  return $t.ToLowerInvariant()
}
$target = Normalize-PathEntry $dir
if ($target -eq '') { exit 2 }
try { $key = $root.OpenSubKey($sub, $true) } catch { exit 3 }
if ($null -eq $key) { exit 3 }
try {
  $raw = $key.GetValue('Path', $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
  if ($null -eq $raw) { $kind = [Microsoft.Win32.RegistryValueKind]::ExpandString } else { $kind = $key.GetValueKind('Path') }
} catch { $key.Close(); exit 4 }
$rawText = if ($null -eq $raw) { '' } else { [string]$raw }
if ($op -eq 'remove') {
  if ($null -eq $raw) { $key.Close(); exit 0 }
  $kept = New-Object System.Collections.Generic.List[string]
  $changed = $false
  foreach ($entry in ($rawText -split ';')) {
    if ((Normalize-PathEntry $entry) -eq $target) { $changed = $true } else { $kept.Add([string]$entry) }
  }
  if (-not $changed) { $key.Close(); exit 0 }
  $newText = $kept -join ';'
} elseif ($op -eq 'add') {
  if ($rawText -ne '') {
    foreach ($entry in ($rawText -split ';')) {
      if ((Normalize-PathEntry $entry) -eq $target) { $key.Close(); exit 0 }
    }
  }
  if ($rawText -eq '') { $newText = $dir }
  elseif ($rawText.EndsWith(';')) { $newText = $rawText + $dir }
  else { $newText = $rawText + ';' + $dir }
} else { $key.Close(); exit 2 }
try { $key.SetValue('Path', $newText, $kind) } catch { $key.Close(); exit 5 }
$key.Close()
exit 0
"#;

#[cfg(windows)]
fn update_windows_path(op: &str, scope: &str, dir: &Path) -> Result<()> {
    let mut command = hidden("powershell");
    command.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        UPDATE_WINDOWS_PATH_SCRIPT,
    ]);
    command.env("WEPICS_PATH_OP", op);
    command.env("WEPICS_PATH_SCOPE", scope);
    command.env("WEPICS_PATH_DIR", dir.display().to_string());
    let status = command.status().context("cannot run powershell")?;
    if !status.success() {
        bail!("cannot update the Windows {scope} PATH");
    }
    Ok(())
}

#[cfg(windows)]
fn remove_from_windows_path(dir: &Path, scope: &str) -> Result<()> {
    update_windows_path("remove", scope, dir)
}

#[cfg(not(windows))]
fn remove_from_shell_rc(dir: &Path) {
    let rc = shell_rc_file();
    let Ok(existing) = fs::read_to_string(&rc) else {
        return;
    };
    let dir_text = dir.display().to_string();
    let mut out = String::new();
    let mut skip = false;
    for line in existing.lines() {
        if line.contains("# >>> wepics >>>") {
            skip = true;
            continue;
        }
        if line.contains("# <<< wepics <<<") {
            skip = false;
            continue;
        }
        if !skip {
            out.push_str(line);
            out.push('\n');
        }
        let _ = dir_text;
    }
    let _ = fs::write(rc, out);
}

fn relative_path(from_dir: &Path, to: &Path) -> Option<PathBuf> {
    use std::path::Component;

    let from: Vec<Component<'_>> = from_dir.components().collect();
    let target: Vec<Component<'_>> = to.components().collect();
    if from.first() != target.first() {
        return None;
    }
    let mut common = 0;
    while common < from.len() && common < target.len() {
        let left = from[common].as_os_str().to_string_lossy();
        let right = target[common].as_os_str().to_string_lossy();
        if left.eq_ignore_ascii_case(&right) {
            common += 1;
        } else {
            break;
        }
    }
    let mut out = PathBuf::new();
    for _ in common..from.len() {
        out.push("..");
    }
    for component in &target[common..] {
        out.push(component.as_os_str());
    }
    if out.as_os_str().is_empty() {
        out.push(".");
    }
    Some(out)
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
    #[cfg(windows)]
    {
        update_windows_path("add", "User", dir)?;
    }

    #[cfg(not(windows))]
    {
        if path_contains(dir) {
            return Ok(());
        }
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
            .args(["enable", "wepics-server.service"])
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
            .args(["disable", "wepics-server.service"])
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
    base.join("autostart").join("wepics-launcher.desktop")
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
    PathBuf::from("/etc/systemd/system/wepics-server.service")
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

/// Owner of a listening TCP port, when the OS can report it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortOwner {
    pub pid: u32,
    pub name: String,
    pub path: Option<PathBuf>,
}

impl PortOwner {
    pub fn is_wepics_server(&self) -> bool {
        let name = self.name.to_ascii_lowercase();
        if name.contains("wepics-server") {
            return true;
        }
        self.path
            .as_ref()
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.to_ascii_lowercase().starts_with("wepics-server"))
    }

    pub fn describe(&self) -> String {
        let mut value = format!(
            "PID {} ({})",
            self.pid,
            if self.name.is_empty() {
                "?"
            } else {
                &self.name
            }
        );
        if let Some(path) = &self.path
            && !path.as_os_str().is_empty()
        {
            value.push_str(&format!(", {}", path.display()));
        }
        value
    }
}

/// Checks whether a local TCP port is currently occupied.
pub fn port_in_use(port: u16) -> bool {
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::time::Duration;

    let local: SocketAddr = ([127, 0, 0, 1], port).into();
    if TcpStream::connect_timeout(&local, Duration::from_millis(200)).is_ok() {
        return true;
    }
    let bind_addr: SocketAddr = ([0, 0, 0, 0], port).into();
    match TcpListener::bind(bind_addr) {
        Ok(listener) => {
            drop(listener);
            false
        }
        Err(err) => matches!(
            err.kind(),
            std::io::ErrorKind::AddrInUse | std::io::ErrorKind::PermissionDenied
        ),
    }
}

/// Finds the process listening on `port`. Returns `None` when the port is
/// free or the OS cannot report the owner.
pub fn port_owner(port: u16) -> Option<PortOwner> {
    #[cfg(windows)]
    {
        let script = r#"
$ErrorActionPreference = 'SilentlyContinue'
$port = [int]$env:WEPICS_PORT
$pidValue = $null
$conn = Get-NetTCPConnection -State Listen -LocalPort $port -ErrorAction SilentlyContinue | Select-Object -First 1
if ($conn) { $pidValue = $conn.OwningProcess }
if (-not $pidValue) {
    $line = netstat -ano -p TCP | Select-String -Pattern ":$port\s" | Select-Object -First 1
    if ($line) { $pidValue = ($line.Line -split '\s+')[-1] }
}
if ($pidValue) {
    $p = Get-Process -Id $pidValue -ErrorAction SilentlyContinue
    if ($p) {
        $path = ''
        try { $path = $p.Path } catch { }
        Write-Output ("{0}`t{1}`t{2}" -f $p.Id, $p.ProcessName, $path)
    } else {
        Write-Output ("{0}`t`t" -f $pidValue)
    }
}
"#;
        let output = hidden("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                script,
            ])
            .env("WEPICS_PORT", port.to_string())
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let line = text.lines().find(|line| !line.trim().is_empty())?;
        let mut parts = line.trim().splitn(3, '\t');
        let pid = parts.next()?.trim().parse::<u32>().ok()?;
        let name = parts.next().unwrap_or("").trim().to_string();
        let path = parts
            .next()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);
        Some(PortOwner { pid, name, path })
    }

    #[cfg(not(windows))]
    {
        let output = hidden("lsof")
            .args(["-nP", "-iTCP", &port.to_string(), "-sTCP:LISTEN", "-t"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        let pid = if output.status.success() {
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .find_map(|line| line.trim().parse::<u32>().ok())?
        } else {
            return None;
        };
        let name = Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "comm="])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "?".to_string());
        let path = {
            #[cfg(target_os = "linux")]
            {
                std::fs::read_link(format!("/proc/{pid}/exe")).ok()
            }
            #[cfg(not(target_os = "linux"))]
            {
                let _ = pid;
                None
            }
        };
        Some(PortOwner { pid, name, path })
    }
}

/// Native warning dialog used by the tray (where no console is available).
#[cfg(windows)]
pub fn show_warning(title: &str, message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK, MessageBoxW};
    let title: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let message: Vec<u16> = message.encode_utf16().chain(Some(0)).collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONWARNING,
        );
    }
}

/// Native Yes/No warning dialog used by the tray.
#[cfg(windows)]
pub fn confirm_warning(title: &str, message: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IDYES, MB_ICONWARNING, MB_YESNO, MessageBoxW,
    };
    let title: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let message: Vec<u16> = message.encode_utf16().chain(Some(0)).collect();
    let result = unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_YESNO | MB_ICONWARNING,
        )
    };
    result == IDYES
}

#[cfg(target_os = "macos")]
pub fn show_warning(title: &str, message: &str) {
    let script = format!(
        "display alert \"{}\" message \"{}\" as warning",
        title.replace('"', "\\\""),
        message.replace('"', "\\\"")
    );
    let _ = hidden("osascript")
        .args(["-e", &script])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(target_os = "macos")]
pub fn confirm_warning(title: &str, message: &str) -> bool {
    let script = format!(
        "display dialog \"{}\" with title \"{}\" buttons {{\"No\", \"Yes\"}} default button \"Yes\" with icon caution",
        message.replace('"', "\\\""),
        title.replace('"', "\\\"")
    );
    let output = hidden("osascript")
        .args(["-e", &script])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    output.ok().is_some_and(|out| {
        out.status.success() && String::from_utf8_lossy(&out.stdout).contains("Yes")
    })
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn show_warning(title: &str, message: &str) {
    if command_exists("zenity") {
        let _ = hidden("zenity")
            .args(["--warning", "--title", title, "--text", message])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    } else if command_exists("kdialog") {
        let _ = hidden("kdialog")
            .args(["--title", title, "--warning", message])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    } else {
        eprintln!("warning: {title}: {message}");
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn confirm_warning(title: &str, message: &str) -> bool {
    if command_exists("zenity") {
        return hidden("zenity")
            .args([
                "--question",
                "--title",
                title,
                "--text",
                message,
                "--ok-label",
                "Yes",
                "--cancel-label",
                "No",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
    }
    if command_exists("kdialog") {
        return hidden("kdialog")
            .args(["--title", title, "--yesno", message])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
    }
    eprintln!("warning: {title}: {message}");
    false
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

    #[test]
    fn relative_path_walks_up_from_the_shim_directory() {
        let base = Path::new("/tmp/Wepics");
        let shims = base.join("Shims");
        let launcher = base.join("Server").join("wepics-launcher");
        assert_eq!(
            relative_path(&shims, &launcher).unwrap(),
            PathBuf::from("../Server/wepics-launcher")
        );
    }

    #[test]
    fn installs_portable_shims() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = crate::config::LauncherConfig::default();
        cfg.native.install_dir = dir.path().to_path_buf();
        let layout = crate::config::Layout::new(&cfg);
        let launcher = layout.install_dir.join(crate::config::launcher_name());
        install_shims(&layout, &launcher).unwrap();
        #[cfg(windows)]
        {
            let shim = std::fs::read_to_string(layout.shim_dir.join("wepics.cmd")).unwrap();
            assert!(shim.contains("..\\wepics-launcher.exe"));
            assert!(shim.contains("..\\App\\wepics.exe"));
            assert!(layout.shim_dir.join("wepics-launcher.cmd").is_file());
        }
        #[cfg(unix)]
        {
            let link = layout.shim_dir.join("wepics");
            assert!(
                std::fs::symlink_metadata(&link)
                    .unwrap()
                    .file_type()
                    .is_symlink()
            );
            assert_eq!(
                std::fs::read_link(&link).unwrap(),
                PathBuf::from("../wepics-launcher")
            );
            assert_eq!(
                std::fs::read_link(layout.shim_dir.join("wepics-server")).unwrap(),
                PathBuf::from("../wepics-server")
            );
        }
    }
}
