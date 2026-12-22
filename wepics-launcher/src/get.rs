use std::path::PathBuf;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

use crate::config::{
    DatabaseLocation, EngineMode, LauncherConfig, Layout, MediaLocation, binary_name, launcher_name,
};
use crate::engine;
use crate::install::{self, InstallOptions};
use crate::library;
use crate::platform;
use crate::storage;
use crate::tray;
use crate::ui;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, clap::ValueEnum)]
pub enum InstallScope {
    #[default]
    User,
    System,
}

#[derive(Clone, Debug, Default)]
pub struct GetOptions {
    pub scope: Option<InstallScope>,
    pub engine: Option<EngineMode>,
    pub dir: Option<PathBuf>,
    pub version: Option<String>,
    pub yes: bool,
    pub no_path: bool,
    pub no_autostart: bool,
    pub no_start: bool,
    pub media: Option<MediaLocation>,
    pub media_dir: Option<PathBuf>,
    pub database: Option<DatabaseLocation>,
}

/// Interactive bootstrap installer. It asks for the scope and destination
/// before touching the filesystem, then delegates the actual download/extract
/// to the shared installer implementation.
pub fn run(opts: &GetOptions) -> Result<()> {
    println!("Wepics Server installer");

    let scope = choose_scope(opts.scope);
    if scope == InstallScope::System && !platform::is_admin() {
        println!("Administrator privileges are required for a system install.");
        println!("Restarting the installer with elevated privileges...");
        platform::elevate_self()?;
        return Ok(());
    }

    let engine = choose_engine(opts.engine);
    let default_dir = scope_default_dir(scope);
    let install_dir = choose_dir(opts.dir.clone(), &default_dir)?;

    let mut already_confirmed = false;
    let mut existing_cfg: Option<LauncherConfig> = None;
    let existing_binary = install_dir.join(binary_name());
    if install_dir.is_dir() && existing_binary.is_file() {
        let installed = install::server_version(&existing_binary)
            .unwrap_or_else(|| "unknown version".to_string());
        println!();
        println!(
            "Found Wepics Server ({installed}) in {}",
            install_dir.display()
        );
        let action = ui::choose(
            "What do you want to do?",
            &[
                "Update and restart (keep data)",
                "Stop and uninstall",
                "Cancel",
            ],
            0,
        );
        match action {
            0 => {
                let mut old_cfg = LauncherConfig::load_from(&install_dir.join("launcher.toml"))
                    .unwrap_or_default();
                old_cfg.native.install_dir = install_dir.clone();
                let old_layout = Layout::new(&old_cfg);
                let old_status = engine::status(&old_cfg, &old_layout);
                let running = matches!(&old_status, engine::Status::Running { pid: Some(_), .. });
                if running {
                    println!("Stopping the running server before updating...");
                    engine::stop(&old_cfg, &old_layout)?;
                } else if matches!(old_status, engine::Status::Running { pid: None, .. }) {
                    println!(
                        "Port {} is used by another server; continuing without stopping it.",
                        old_cfg.server.http_port
                    );
                }
                tray::stop_if_running(&old_layout)?;
                platform::stop_installation_processes(&install_dir)?;
                existing_cfg = Some(old_cfg);
                already_confirmed = true;
            }
            1 => {
                let mut old_cfg = LauncherConfig::load_from(&install_dir.join("launcher.toml"))
                    .unwrap_or_default();
                old_cfg.native.install_dir = install_dir.clone();
                let old_layout = Layout::new(&old_cfg);
                let _ = engine::stop(&old_cfg, &old_layout);
                let _ = tray::stop_if_running(&old_layout);
                platform::stop_installation_processes(&install_dir)?;
                let _ = platform::disable_autostart();
                let _ = platform::disable_system_autostart();
                install::remove_installed_files(&old_layout)?;
                println!("Wepics Server was stopped and removed; data/ and media/ were kept.");
                return Ok(());
            }
            _ => {
                println!("Cancelled. Nothing was changed.");
                return Ok(());
            }
        }
    }

    let updating = existing_cfg.is_some();
    let mut cfg = existing_cfg.unwrap_or_default();
    cfg.engine.mode = engine;
    cfg.startup.engine = engine;
    cfg.native.install_dir = install_dir.clone();
    if !updating && scope == InstallScope::System {
        let (data, media) = system_data_dirs();
        cfg.native.data = data;
        cfg.native.media = media;
    }
    let library_dirs = choose_storage(opts, &mut cfg)?;
    let preview = Layout::new(&cfg);

    println!();
    println!("  Scope:     {}", scope_label(scope));
    println!("  Engine:    {engine}");
    println!("  Directory: {}", install_dir.display());
    if cfg.storage.media == MediaLocation::Library {
        println!("  Media:     Virtual Library");
    } else {
        println!("  Media:     {}", preview.media_dir.display());
    }
    println!("  Database:  {}", preview.database_path.display());
    println!(
        "  Version:   {}",
        opts.version.as_deref().unwrap_or("latest")
    );
    println!();

    if !already_confirmed
        && !opts.yes
        && !ui::confirm(
            &format!("Install Wepics Server into {}?", install_dir.display()),
            true,
        )
    {
        println!("Cancelled. Nothing was changed.");
        return Ok(());
    }

    if engine == EngineMode::Docker {
        ensure_docker()?;
    }

    install::run(
        &mut cfg,
        &InstallOptions {
            engine: Some(engine),
            dir: Some(install_dir.clone()),
            version: opts.version.clone(),
            force: true,
            no_start: true,
            skip_confirm: true,
        },
    )?;

    let launcher = install_dir.join(launcher_name());
    if !launcher.is_file() {
        bail!(
            "installation finished but the launcher was not found at {}",
            launcher.display()
        );
    }

    // Updates keep the existing config.toml, but the storage keys must follow
    // the media/database choice the user just made.
    let layout = Layout::new(&cfg);
    storage::write_server_storage(&cfg, &layout)?;
    if cfg.storage.media == MediaLocation::Library {
        library::initialize_library(&cfg, &library_dirs)?;
    }

    if scope == InstallScope::System {
        platform::prepare_system_dirs(&cfg.native.data, &cfg.native.media)?;
    }

    let add_path = !opts.no_path
        && ui::confirm(
            &format!(
                "Add {} to {} PATH?",
                install_dir.display(),
                if scope == InstallScope::System {
                    "system"
                } else {
                    "user"
                }
            ),
            true,
        );
    if add_path {
        if scope == InstallScope::System {
            platform::add_to_system_path(&install_dir)?;
            println!("Added Wepics to the system PATH.");
        } else {
            platform::add_to_path(&install_dir)?;
            println!(
                "Added {} to PATH. Open a new terminal to use `wepics`.",
                install_dir.display()
            );
        }
    }

    let autostart = if scope == InstallScope::System {
        !opts.no_autostart
            && ui::confirm(
                "Start Wepics Server automatically when the system boots (before login)?",
                true,
            )
    } else {
        !opts.no_autostart && ui::confirm("Start Wepics Server when you log in?", true)
    };
    cfg.startup.enabled = autostart;
    cfg.startup.with_tray = scope == InstallScope::User;
    if autostart {
        if scope == InstallScope::System {
            platform::enable_system_autostart(&launcher)?;
            println!("Installed system startup task/unit.");
        } else {
            platform::enable_autostart(&launcher, true)?;
            println!("Installed login autostart.");
        }
    }

    let config_path = install_dir.join("launcher.toml");
    let saved = cfg.save_to(&config_path)?;
    println!("Saved {}", saved.display());

    if ui::confirm(
        "Trust the local self-signed HTTPS certificate? (browsers will not warn)",
        false,
    ) {
        let layout = Layout::new(&cfg);
        match crate::cert::trust_certificate(&layout, scope == InstallScope::System) {
            Ok(path) => println!("Trusted {}", path.display()),
            Err(err) => ui::warn(format!(
                "Could not add the certificate to the trust store: {err:#}"
            )),
        }
    }

    let use_tray = scope == InstallScope::User && tray_expected();
    let should_start = !opts.no_start && ui::confirm("Start Wepics Server now?", true);
    if should_start {
        start_server_and_tray(&launcher, &install_dir, use_tray)?;
    } else if use_tray {
        println!();
        println!("Run `wepics start --tray` when you are ready.");
    } else {
        println!();
        println!("Run `wepics start` when you are ready.");
    }

    if !should_start {
        println!();
        println!(
            "Web UI: {} (unless that port is busy; `wepics status` shows the real one).",
            engine::https_url_for(cfg.server.https_port)
        );
    }
    Ok(())
}

fn choose_storage(opts: &GetOptions, cfg: &mut LauncherConfig) -> Result<Vec<PathBuf>> {
    let requested_media = if opts.media_dir.is_some() {
        Some(MediaLocation::External)
    } else {
        opts.media
    };
    let (media, media_dir) = match requested_media {
        Some(media) => {
            let media_dir = match media {
                MediaLocation::Internal | MediaLocation::Library => None,
                MediaLocation::External => Some(match opts.media_dir.clone() {
                    Some(dir) => dir,
                    None => {
                        let layout = Layout::new(cfg);
                        let default = if cfg.storage.media == MediaLocation::External {
                            layout.media_dir
                        } else {
                            storage::default_external_media_dir()
                        };
                        let raw = ui::ask("Media folder", &default.display().to_string());
                        PathBuf::from(raw)
                    }
                }),
            };
            (media, media_dir)
        }
        None => {
            let layout = Layout::new(cfg);
            storage::prompt_media(cfg, &layout)?
        }
    };

    let preview = storage::select(cfg, media, media_dir.clone(), cfg.storage.database)?;
    let database = match opts.database {
        Some(database) => database,
        None => storage::prompt_database(&preview, &preview.media_dir, cfg.storage.database),
    };
    storage::select(cfg, media, media_dir, database)?;

    let mut library_dirs = Vec::new();
    if media == MediaLocation::Library && ui::interactive() {
        let defaults = library::default_media_dirs();
        if !defaults.is_empty() {
            let names: Vec<String> = defaults
                .iter()
                .map(|path| path.display().to_string())
                .collect();
            if ui::confirm(
                &format!("Add your media folders ({})?", names.join(", ")),
                true,
            ) {
                library_dirs = defaults;
            }
        }
    }
    Ok(library_dirs)
}

fn scope_label(scope: InstallScope) -> &'static str {
    match scope {
        InstallScope::User => "user profile",
        InstallScope::System => "all users (system)",
    }
}

fn choose_scope(requested: Option<InstallScope>) -> InstallScope {
    if let Some(scope) = requested {
        return scope;
    }
    if !ui::interactive() {
        return InstallScope::User;
    }
    let choice = ui::choose(
        "Install for whom?",
        &[
            "just me (user profile)",
            "all users (system, can start before login)",
        ],
        0,
    );
    if choice == 0 {
        InstallScope::User
    } else {
        InstallScope::System
    }
}

fn choose_engine(requested: Option<EngineMode>) -> EngineMode {
    if let Some(engine) = requested {
        return engine;
    }
    if !ui::interactive() {
        return EngineMode::Native;
    }
    let choice = ui::choose(
        "Which engine should run Wepics Server?",
        &["native (portable binary)", "docker (container image)"],
        0,
    );
    if choice == 0 {
        EngineMode::Native
    } else {
        EngineMode::Docker
    }
}

fn scope_default_dir(scope: InstallScope) -> PathBuf {
    match scope {
        InstallScope::User => crate::config::default_install_dir(),
        InstallScope::System => system_install_dir(),
    }
}

fn system_install_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(value) = std::env::var_os("ProgramFiles") {
            PathBuf::from(value).join("Wepics").join("Server")
        } else if let Some(value) = std::env::var_os("ProgramFiles(x86)") {
            PathBuf::from(value).join("Wepics").join("Server")
        } else {
            PathBuf::from(r"C:\Program Files\Wepics\Server")
        }
    }

    #[cfg(target_os = "macos")]
    {
        PathBuf::from("/usr/local/lib/wepics")
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        PathBuf::from("/opt/wepics")
    }

    #[cfg(not(any(unix, windows)))]
    {
        PathBuf::from("wepics")
    }
}

fn system_data_dirs() -> (PathBuf, PathBuf) {
    #[cfg(windows)]
    {
        let base = std::env::var_os("ProgramData")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"))
            .join("Wepics");
        (base.join("data"), base.join("media"))
    }

    #[cfg(target_os = "macos")]
    {
        let base = PathBuf::from("/Library/Application Support/Wepics");
        return (base.join("data"), base.join("media"));
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let base = PathBuf::from("/var/lib/wepics");
        (base.join("data"), base.join("media"))
    }

    #[cfg(not(any(unix, windows)))]
    {
        (PathBuf::from("data"), PathBuf::from("media"))
    }
}

fn choose_dir(requested: Option<PathBuf>, default: &std::path::Path) -> Result<PathBuf> {
    let dir = match requested {
        Some(dir) => dir,
        None => PathBuf::from(ui::ask("Install directory", &default.display().to_string())),
    };
    if dir.as_os_str().is_empty() {
        bail!("the install directory is empty");
    }
    Ok(dir)
}

fn ensure_docker() -> Result<()> {
    if install::docker_ready() {
        return Ok(());
    }

    ui::warn("Docker was not found (or `docker compose` is not available).");
    #[cfg(windows)]
    if ui::confirm("Install Docker Desktop with winget now?", false) {
        let status = Command::new("winget")
            .args([
                "install",
                "-e",
                "--id",
                "Docker.DockerDesktop",
                "--source",
                "winget",
                "--accept-package-agreements",
                "--accept-source-agreements",
            ])
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .status()
            .context("cannot run winget")?;
        if !status.success() {
            ui::warn("winget did not complete successfully");
        } else if install::docker_ready() {
            return Ok(());
        }
        bail!(
            "Docker is still not available. Start Docker Desktop (or restart the terminal) and run the installer again."
        );
    }

    bail!(
        "Docker is not available. Install Docker Desktop or Docker Engine, then run the installer again."
    )
}

fn tray_expected() -> bool {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some()
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        true
    }
}

fn start_server_and_tray(
    launcher: &std::path::Path,
    install_dir: &std::path::Path,
    with_tray: bool,
) -> Result<()> {
    // Run `start` in the foreground so the server's colored startup report and
    // actual bound port are visible in this terminal.
    let status = Command::new(launcher)
        .arg("start")
        .current_dir(install_dir)
        .status()
        .with_context(|| format!("cannot start {}", launcher.display()))?;
    if !status.success() {
        bail!("wepics start failed with {status}");
    }

    if with_tray {
        let mut tray_cmd = Command::new(launcher);
        tray_cmd
            .arg("tray")
            .current_dir(install_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        platform::detach_command(&mut tray_cmd);
        tray_cmd
            .spawn()
            .with_context(|| format!("cannot start the tray for {}", launcher.display()))?;
    }
    Ok(())
}
