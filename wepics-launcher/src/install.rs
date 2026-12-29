use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::config::{EngineMode, LauncherConfig, Layout, release_asset, target_platform};
use crate::engine;
use crate::platform;
use crate::ui;

const RELEASES_URL: &str = "https://github.com/Kopchan/wepics-axum/releases";
const RELEASE_API: &str = "https://api.github.com/repos/Kopchan/wepics-axum/releases";

#[derive(Clone, Debug, Default)]
pub struct InstallOptions {
    pub engine: Option<EngineMode>,
    pub dir: Option<PathBuf>,
    pub version: Option<String>,
    pub force: bool,
    pub no_start: bool,
    pub skip_confirm: bool,
}

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: u64,
}

pub fn run(cfg: &mut LauncherConfig, opts: &InstallOptions) -> Result<()> {
    let engine = choose_engine(cfg, opts.engine);
    cfg.engine.mode = engine;
    cfg.startup.engine = engine;

    let install_dir = choose_install_dir(cfg, opts.dir.clone())?;
    if !opts.skip_confirm
        && !ui::confirm(
            &format!(
                "Install Wepics Server ({engine}) into {}?",
                install_dir.display()
            ),
            true,
        )
    {
        println!("Cancelled. Nothing was changed.");
        return Ok(());
    }

    cfg.native.install_dir = install_dir.clone();
    let layout = Layout::new(cfg);

    match engine {
        EngineMode::Native => install_native(cfg, &layout, opts)?,
        EngineMode::Docker => install_docker(cfg, &layout, opts)?,
    }

    fs::create_dir_all(&layout.media_dir)
        .with_context(|| format!("cannot create {}", layout.media_dir.display()))?;
    if let Some(parent) = layout.database_path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    fs::create_dir_all(&layout.site_override_dir)
        .with_context(|| format!("cannot create {}", layout.site_override_dir.display()))?;
    crate::setup::write_server_config(cfg, &layout)?;

    let saved = cfg.save_to(&layout.config_path)?;
    crate::tui::note(&format!(
        "Launcher configuration: {}",
        crate::tui::display_path(&saved)
    ));

    if !opts.no_start && ui::confirm("Start Wepics Server now?", true) {
        engine::start(cfg, &layout)?;
    }

    if !opts.skip_confirm {
        println!();
        crate::tui::note("Next steps:");
        crate::tui::note("  wepics setup    add it to PATH and configure login startup");
        crate::tui::note("  wepics status   show the current state");
    }
    Ok(())
}

fn choose_engine(cfg: &LauncherConfig, requested: Option<EngineMode>) -> EngineMode {
    if let Some(engine) = requested {
        return engine;
    }
    if !ui::interactive() {
        return cfg.engine.mode;
    }
    let default = if cfg.engine.mode == EngineMode::Native {
        0
    } else {
        1
    };
    let choice = ui::choose(
        "Which engine should run Wepics Server?",
        &["native (portable binary)", "docker (container image)"],
        default,
    );
    if choice == 0 {
        EngineMode::Native
    } else {
        EngineMode::Docker
    }
}

fn choose_install_dir(cfg: &LauncherConfig, requested: Option<PathBuf>) -> Result<PathBuf> {
    let default = if cfg.native.install_dir.as_os_str().is_empty() {
        crate::config::default_install_dir()
    } else {
        cfg.native.install_dir.clone()
    };
    let dir = match requested {
        Some(dir) => dir,
        None => {
            let value = ui::ask("Install directory", &default.display().to_string());
            PathBuf::from(value)
        }
    };
    if dir.as_os_str().is_empty() {
        bail!("the install directory is empty");
    }
    Ok(dir)
}

fn install_native(cfg: &LauncherConfig, layout: &Layout, opts: &InstallOptions) -> Result<()> {
    fs::create_dir_all(&layout.install_dir)
        .with_context(|| format!("cannot create {}", layout.install_dir.display()))?;

    let release = fetch_release(opts.version.as_deref())?;
    let (os, arch) = target_platform();
    let wanted = release_asset(release.tag_name.trim_start_matches('v'), os, arch);
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name == wanted)
        .or_else(|| {
            release.assets.iter().find(|asset| {
                asset.name.contains("portable")
                    && asset.name.contains(os)
                    && asset.name.contains(arch)
            })
        });

    let Some(asset) = asset else {
        let names = release
            .assets
            .iter()
            .map(|asset| format!("  {}", asset.name))
            .collect::<Vec<_>>()
            .join("\n");
        bail!(
            "release {} has no portable asset for {os}/{arch} (expected {wanted}).\nAssets:\n{names}\nRelease page: {}",
            release.tag_name,
            release.html_url
        );
    };

    if layout.server_binary.is_file() && !opts.force {
        let installed = server_version(&layout.server_binary);
        if let Some(version) = &installed {
            crate::tui::note(&format!("Installed server: {version}"));
        }
        if !ui::confirm(
            &format!(
                "Install {} over the existing files? The database will be backed up first.",
                release.tag_name
            ),
            true,
        ) {
            crate::tui::error("Cancelled");
            return Ok(());
        }
    }

    if matches!(
        engine::status(cfg, layout),
        engine::Status::Running { pid: Some(_), .. }
    ) {
        crate::tui::note("Stopping the running server before replacing its files...");
        engine::stop(cfg, layout)?;
    }
    if crate::tray::running_pid(cfg).is_some() {
        crate::tui::note("Stopping the running tray before replacing its files...");
        crate::tray::stop_if_running(layout)?;
    }
    platform::stop_installation_processes(&layout.install_dir)?;

    let temp = temp_dir()?;
    let result = (|| -> Result<()> {
        let archive = temp.join(&asset.name);
        crate::tui::note(&format!(
            "Downloading {} ({:.1} MiB)...",
            asset.name,
            asset.size as f64 / 1024.0 / 1024.0
        ));
        download(&asset.browser_download_url, &archive)?;

        let unpack = temp.join("unpack");
        fs::create_dir_all(&unpack)?;
        extract(&archive, &unpack)?;

        let root = find_server_root(&unpack)
            .with_context(|| format!("{} does not contain wepics-server", asset.name))?;
        let previous_version = server_version(&layout.server_binary);
        if let Some(backup) = crate::backup::backup_layout_database(
            layout,
            previous_version
                .as_deref()
                .and_then(|value| value.strip_prefix("wepics-server ")),
        )? {
            crate::tui::note(&format!(
                "Database backup: {}",
                crate::tui::display_path(&backup)
            ));
        }
        copy_archive(&root, layout)?;
        fs::create_dir_all(&layout.media_dir)?;
        fs::create_dir_all(&layout.logs_dir)?;
        fs::create_dir_all(&layout.site_override_dir)?;
        Ok(())
    })();

    let _ = fs::remove_dir_all(&temp);
    result?;

    if !layout.server_binary.is_file() {
        bail!(
            "installation finished but {} is missing",
            layout.server_binary.display()
        );
    }
    if let Some(version) = server_version(&layout.server_binary) {
        crate::tui::note(&format!("Installed Wepics Server {version}"));
    } else {
        crate::tui::note(&format!(
            "Installed Wepics Server into {}",
            crate::tui::display_path(&layout.install_dir)
        ));
    }
    crate::tui::note(&format!(
        "  server: {}",
        crate::tui::display_path(&layout.server_binary)
    ));
    crate::tui::note(&format!(
        "  data:   {}",
        crate::tui::display_path(&layout.data_dir)
    ));
    crate::tui::note(&format!(
        "  media:  {}",
        crate::tui::display_path(&layout.media_dir)
    ));
    Ok(())
}

fn install_docker(cfg: &LauncherConfig, layout: &Layout, _opts: &InstallOptions) -> Result<()> {
    if !platform::command_exists("docker") {
        bail!(
            "Docker is not installed. Install Docker Desktop or Docker Engine, then run `wepics install` again."
        );
    }
    if !docker_compose_available() {
        bail!("the `docker compose` plugin is not available");
    }

    fs::create_dir_all(&layout.install_dir)?;
    fs::create_dir_all(&layout.media_dir)?;
    if let Some(backup) = crate::backup::backup_layout_database(layout, None)? {
        crate::tui::note(&format!(
            "Database backup: {}",
            crate::tui::display_path(&backup)
        ));
    }
    engine::write_compose(cfg, layout)?;

    crate::tui::note("Wepics Server is configured for Docker.");
    crate::tui::note(&format!("  image:   {}", cfg.docker.image));
    crate::tui::note(&format!(
        "  compose: {}",
        crate::tui::display_path(&layout.compose_file)
    ));
    crate::tui::note(&format!(
        "  media:   {}",
        crate::tui::display_path(&layout.media_dir)
    ));

    if ui::confirm("Download the container image now?", true) {
        let status = Command::new("docker")
            .args(["compose", "-f"])
            .arg(&layout.compose_file)
            .args(["-p", &cfg.docker.project, "pull"])
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .status()
            .context("cannot run docker compose pull")?;
        if !status.success() {
            ui::warn("docker compose pull failed; the image will be pulled on first start");
        }
    }
    Ok(())
}

pub fn docker_ready() -> bool {
    platform::command_exists("docker") && docker_compose_available()
}

fn docker_compose_available() -> bool {
    Command::new("docker")
        .args(["compose", "version"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn fetch_release(version: Option<&str>) -> Result<Release> {
    let base = std::env::var("WEPICS_RELEASE_API").unwrap_or_else(|_| RELEASE_API.to_string());
    let url = match version {
        Some(version) => {
            let tag = if version.starts_with('v') {
                version.to_string()
            } else {
                format!("v{version}")
            };
            format!("{base}/tags/{tag}")
        }
        None => format!("{base}/latest"),
    };

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(60))
        .user_agent(concat!("wepics-launcher/", env!("CARGO_PKG_VERSION")))
        .build();

    let mut request = agent.get(&url).set("Accept", "application/vnd.github+json");
    if let Ok(token) =
        std::env::var("WEPICS_GITHUB_TOKEN").or_else(|_| std::env::var("GITHUB_TOKEN"))
    {
        request = request.set("Authorization", &format!("Bearer {token}"));
    }

    let response = request.call().map_err(|err| {
        anyhow::anyhow!(
            "cannot read the latest release from {url}: {err}. Download manually from {RELEASES_URL}"
        )
    })?;
    let text = response
        .into_string()
        .context("cannot read the release response")?;
    serde_json::from_str::<Release>(&text).context("the release response is not valid JSON")
}

fn download(url: &str, destination: &Path) -> Result<()> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(300))
        .user_agent(concat!("wepics-launcher/", env!("CARGO_PKG_VERSION")))
        .build();
    let response = agent
        .get(url)
        .call()
        .with_context(|| format!("cannot download {url}"))?;
    let total = response
        .header("Content-Length")
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);
    let mut reader = response.into_reader();
    let mut file = File::create(destination)
        .with_context(|| format!("cannot create {}", destination.display()))?;
    let mut buffer = [0_u8; 64 * 1024];
    let mut written = 0_u64;
    let mut last_report = 0_u64;
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])?;
        written += read as u64;
        if total > 0 && written.saturating_sub(last_report) >= 4 * 1024 * 1024 {
            last_report = written;
            if ui::interactive() {
                print!(
                    "\r\x1b[2K{}  {:.1} / {:.1} MiB",
                    crate::tui::bar(),
                    written as f64 / 1024.0 / 1024.0,
                    total as f64 / 1024.0 / 1024.0
                );
                let _ = io::stdout().flush();
            }
        }
    }
    if ui::interactive() && total > 0 {
        println!();
    }
    if total > 0 && written != total {
        bail!("download is incomplete: expected {total} bytes, received {written}");
    }
    Ok(())
}

fn extract(archive: &Path, destination: &Path) -> Result<()> {
    let name = archive
        .file_name()
        .and_then(OsStr::to_str)
        .unwrap_or_default();
    if name.ends_with(".zip") {
        extract_zip(archive, destination)
    } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        extract_tar_gz(archive, destination)
    } else {
        bail!("unsupported archive format: {}", archive.display())
    }
}

fn extract_zip(archive: &Path, destination: &Path) -> Result<()> {
    let file = File::open(archive)?;
    let mut zip = zip::ZipArchive::new(file).context("cannot read the zip archive")?;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index)?;
        let Some(name) = entry.enclosed_name() else {
            continue;
        };
        if !safe_relative(&name) {
            continue;
        }
        let out = destination.join(&name);
        if entry.is_dir() {
            fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut target = File::create(&out)?;
        io::copy(&mut entry, &mut target)?;
        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&out, fs::Permissions::from_mode(mode));
        }
    }
    Ok(())
}

fn extract_tar_gz(archive: &Path, destination: &Path) -> Result<()> {
    let file = File::open(archive)?;
    let decoder = flate2::read::GzDecoder::new(file);
    let mut tar = tar::Archive::new(decoder);
    tar.unpack(destination)
        .context("cannot unpack the tar archive")?;
    Ok(())
}

fn safe_relative(path: &Path) -> bool {
    !path.components().any(|component| {
        matches!(
            component,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    })
}

fn find_server_root(root: &Path) -> Option<PathBuf> {
    if root.join(crate::config::binary_name()).is_file() {
        return Some(root.to_path_buf());
    }
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = fs::read_dir(&dir).ok()?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.join(crate::config::binary_name()).is_file() {
                    return Some(path);
                }
                stack.push(path);
            }
        }
    }
    None
}

fn copy_tree(source: &Path, destination: &Path) -> Result<()> {
    fs::create_dir_all(destination)?;
    let current = std::env::current_exe().ok();
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == "data" {
            // Never overwrite the database, certificates or configuration.
            continue;
        }
        let from = entry.path();
        let to = destination.join(&name);
        if from.is_dir() {
            copy_tree(&from, &to)?;
        } else {
            if let Some(current) = &current
                && same_file(current, &to)
            {
                // A running Windows executable cannot replace itself.
                continue;
            }
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(&from, &to)
                .with_context(|| format!("cannot copy {} to {}", from.display(), to.display()))?;
            #[cfg(unix)]
            {
                let permissions = fs::metadata(&from)?.permissions();
                fs::set_permissions(&to, permissions)?;
            }
        }
    }
    Ok(())
}

fn same_file(left: &Path, right: &Path) -> bool {
    if cfg!(windows) {
        left.to_string_lossy()
            .eq_ignore_ascii_case(&right.to_string_lossy())
    } else {
        left == right
    }
}

pub fn server_version(path: &Path) -> Option<String> {
    let mut command = Command::new(path);
    command.arg("--version").stdin(Stdio::null());
    #[cfg(windows)]
    {
        let base = path.parent()?;
        let tools_dir = [base.join("Tools"), base.join("tools")]
            .into_iter()
            .find(|dir| dir.is_dir())?;
        let tools = tools_dir.join("vips").join("bin");
        if tools.is_dir() {
            let mut paths = vec![tools];
            paths.extend(std::env::split_paths(&std::env::var_os("PATH")?));
            command.env("PATH", std::env::join_paths(paths).ok()?);
        }
    }
    #[cfg(unix)]
    {
        let base = path.parent()?;
        let tools_dir = [base.join("tools"), base.join("Tools")]
            .into_iter()
            .find(|dir| dir.is_dir())?;
        let tools = tools_dir.join("vips").join("lib");
        if tools.is_dir() {
            let key = if cfg!(target_os = "macos") {
                "DYLD_LIBRARY_PATH"
            } else {
                "LD_LIBRARY_PATH"
            };
            let mut paths = vec![tools];
            if let Some(current) = std::env::var_os(key) {
                paths.extend(std::env::split_paths(&current));
            }
            command.env(key, std::env::join_paths(paths).ok()?);
        }
    }
    let output = command.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines()
        .next()
        .map(|line| line.trim().to_string())
        .filter(|line| !line.is_empty())
}

/// Copy the unpacked release into the resolved installation layout.
///
/// Site files and tools go to their resolved directories (which are inside an
/// app bundle on macOS and UpperCamelCase on installed Windows/macOS layouts).
/// `data/`, `wepics-get` and (for installed layouts) the archive's portable
/// `shims/` are not copied.
fn copy_archive(source: &Path, layout: &Layout) -> Result<()> {
    fs::create_dir_all(&layout.install_dir)?;
    let current = std::env::current_exe().ok();
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name_text) = name.to_str() else {
            continue;
        };
        if name_text == "data" || name_text.starts_with("wepics-get") {
            continue;
        }
        let from = entry.path();
        if from.is_dir() {
            match name_text {
                "site" => {
                    copy_tree(&from, &layout.site_dir)?;
                    continue;
                }
                "tools" => {
                    copy_tree(&from, &layout.tools_dir)?;
                    continue;
                }
                "shims" => {
                    if layout.paths.portable {
                        copy_tree(&from, &layout.shim_dir)?;
                    }
                    continue;
                }
                _ => {}
            }
        }
        let to = layout.install_dir.join(&name);
        if from.is_dir() {
            copy_tree(&from, &to)?;
        } else {
            if let Some(current) = &current
                && same_file(current, &to)
            {
                continue;
            }
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(&from, &to)
                .with_context(|| format!("cannot copy {} to {}", from.display(), to.display()))?;
            #[cfg(unix)]
            {
                let permissions = fs::metadata(&from)?.permissions();
                fs::set_permissions(&to, permissions)?;
            }
        }
    }
    ensure_macos_bundle(layout)?;
    Ok(())
}

/// Create a minimal Info.plist when installing into a macOS `.app` bundle.
fn ensure_macos_bundle(layout: &Layout) -> Result<()> {
    if layout.paths.host != wepics_paths::HostOs::MacOs {
        return Ok(());
    }
    let bin = &layout.install_dir;
    if bin.file_name().and_then(|name| name.to_str()) != Some("MacOS") {
        return Ok(());
    }
    let Some(contents) = bin.parent() else {
        return Ok(());
    };
    if contents.file_name().and_then(|name| name.to_str()) != Some("Contents") {
        return Ok(());
    }
    let plist = contents.join("Info.plist");
    if plist.is_file() {
        return Ok(());
    }
    let version = env!("CARGO_PKG_VERSION");
    let text = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Wepics Server</string>
    <key>CFBundleDisplayName</key><string>Wepics Server</string>
    <key>CFBundleIdentifier</key><string>dev.wepics.server</string>
    <key>CFBundleExecutable</key><string>wepics-launcher</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>{version}</string>
    <key>CFBundleVersion</key><string>{version}</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
"#
    );
    fs::write(&plist, text).with_context(|| format!("cannot write {}", plist.display()))?;
    Ok(())
}

/// Remove installed shims, PATH entries and OS integration entries.
pub fn remove_shims_and_integration(layout: &Layout, system: bool) -> Result<()> {
    let _ = platform::remove_shims(layout, system);
    let _ = platform::remove_os_integration(layout, system);
    Ok(())
}

/// Uninstall Wepics Server. Data, media and configuration are kept unless
/// `purge` is true.
pub fn uninstall(cfg: &LauncherConfig, layout: &Layout, purge: bool) -> Result<()> {
    let system = crate::configure::detect_scope(cfg) == crate::configure::InstallScope::System;
    let _ = engine::stop(cfg, layout);
    let _ = crate::tray::stop_if_running(layout);
    platform::stop_installation_processes(&layout.install_dir)?;
    let _ = platform::disable_autostart();
    let _ = platform::disable_system_autostart();
    remove_shims_and_integration(layout, system)?;

    if purge {
        for dir in [
            &layout.data_dir,
            &layout.cache_dir,
            &layout.logs_dir,
            &layout.runtime_dir,
            &layout.certificate_dir,
            &layout.site_override_dir,
        ] {
            if dir.is_dir() {
                let _ = fs::remove_dir_all(dir);
            }
        }
        if let Some(parent) = layout.config_path.parent() {
            let _ = fs::remove_file(&layout.config_path);
            if parent != layout.data_dir.as_path() {
                let _ = fs::remove_dir(parent);
            }
        }
        let _ = fs::remove_file(&layout.server_config_path);
        if !layout.paths.portable
            && let Some(parent) = layout.server_config_path.parent()
        {
            let _ = fs::remove_file(parent.join("config.toml"));
        }
    }

    remove_installed_files(layout)?;
    if purge {
        // For portable installs data/cache/logs/media live inside the install
        // directory; remove them after the binaries and resources are gone.
        if layout.paths.portable
            && let Some(root) = &layout.paths.portable_root
        {
            for name in ["data", "media", "site-override", "shims"] {
                let path = root.join(name);
                if path.is_dir() {
                    let _ = fs::remove_dir_all(path);
                }
            }
            let _ = fs::remove_dir(root);
        }
    }
    Ok(())
}

/// Remove installed program files but keep `data/` and `media/` untouched.
pub fn remove_installed_files(layout: &Layout) -> Result<()> {
    platform::stop_installation_processes(&layout.install_dir)?;
    let uninstaller = layout.install_dir.join("uninstall.exe");
    if uninstaller.is_file()
        && let Ok(status) = Command::new(&uninstaller)
            .arg("/S")
            .current_dir(&layout.install_dir)
            .status()
        && status.success()
    {
        return Ok(());
    }

    let files = [
        "wepics",
        "wepics.exe",
        "wepics-launcher",
        "wepics-launcher.exe",
        "wepics-server",
        "wepics-server.exe",
        "wepics-get",
        "wepics-get.exe",
        "wepics.cmd",
        "wepics.sh",
        "launcher.toml",
        "compose.yaml",
        "uninstall.exe",
    ];
    for name in files {
        let _ = fs::remove_file(layout.install_dir.join(name));
    }
    for dir in ["public", "site", "Site", "tools", "Tools"] {
        let path = layout.install_dir.join(dir);
        if path.is_dir() {
            let _ = fs::remove_dir_all(&path);
        }
    }
    // Installed macOS bundles keep resources outside Contents/MacOS.
    if layout.site_dir != layout.install_dir.join("site")
        && layout.site_dir != layout.install_dir.join("Site")
        && layout.site_dir.is_dir()
    {
        let _ = fs::remove_dir_all(&layout.site_dir);
    }
    if layout.tools_dir != layout.install_dir.join("tools")
        && layout.tools_dir != layout.install_dir.join("Tools")
        && layout.tools_dir.is_dir()
    {
        let _ = fs::remove_dir_all(&layout.tools_dir);
    }
    let stuck: Vec<String> = [
        "wepics.exe",
        "wepics-launcher.exe",
        "wepics-server.exe",
        "wepics",
        "wepics-launcher",
        "wepics-server",
    ]
    .into_iter()
    .filter(|name| layout.install_dir.join(name).exists())
    .map(str::to_string)
    .collect();
    if !stuck.is_empty() {
        bail!(
            "some installed files are still locked: {}. Close running Wepics programs and try again.",
            stuck.join(", ")
        );
    }
    Ok(())
}

fn temp_dir() -> Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("wepics-install-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_parent_components() {
        assert!(!safe_relative(Path::new("../secret")));
        assert!(!safe_relative(Path::new("/etc/passwd")));
        assert!(safe_relative(Path::new(
            "wepics-server_0.2.1/wepics-server"
        )));
    }

    #[test]
    fn extracts_zip_entries_below_the_destination() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("portable.zip");
        {
            let file = File::create(&archive).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            zip.start_file(
                "wepics-server_0.2.1_portable_windows_x64/wepics-server.exe",
                options,
            )
            .unwrap();
            zip.write_all(b"binary").unwrap();
            zip.finish().unwrap();
        }

        let out = dir.path().join("out");
        fs::create_dir_all(&out).unwrap();
        extract_zip(&archive, &out).unwrap();
        let server = out
            .join("wepics-server_0.2.1_portable_windows_x64")
            .join("wepics-server.exe");
        assert_eq!(fs::read(server).unwrap(), b"binary");
    }

    #[test]
    fn finds_the_server_in_a_nested_archive() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("wepics-server_0.2.1_portable_windows_x64");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join(crate::config::binary_name()), b"bin").unwrap();
        assert_eq!(find_server_root(dir.path()).unwrap(), root);
    }

    #[test]
    fn copy_tree_preserves_existing_data() {
        let source = tempfile::tempdir().unwrap();
        let destination = tempfile::tempdir().unwrap();
        fs::write(source.path().join("wepics-server"), b"new").unwrap();
        fs::create_dir_all(source.path().join("data")).unwrap();
        fs::write(source.path().join("data").join("db"), b"new-db").unwrap();
        fs::create_dir_all(destination.path().join("data")).unwrap();
        fs::write(destination.path().join("data").join("db"), b"old-db").unwrap();

        copy_tree(source.path(), destination.path()).unwrap();
        assert_eq!(
            fs::read(destination.path().join("data").join("db")).unwrap(),
            b"old-db"
        );
        assert_eq!(
            fs::read(destination.path().join("wepics-server")).unwrap(),
            b"new"
        );
    }
}
