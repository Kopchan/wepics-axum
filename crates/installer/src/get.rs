use std::path::PathBuf;

use anyhow::{Result, bail};

use wepics_manager::config::{EngineMode, LauncherConfig, Layout, MediaLocation, binary_name};
pub use wepics_manager::configure::InstallScope;
use wepics_manager::configure::{self, ConfigureOverrides};
use wepics_manager::engine;
use wepics_manager::install::{self, InstallOptions};
use wepics_manager::platform;
use wepics_manager::tui;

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
    pub database: Option<wepics_manager::config::DatabaseLocation>,
}

/// Interactive bootstrap installer. Installation-specific stages are followed
/// by the same shared server configuration wizard used by `wepics setup`.
pub fn run(opts: &GetOptions) -> Result<()> {
    tui::intro("Wepics Get Installer", env!("CARGO_PKG_VERSION"));
    let result = run_inner(opts);
    match result {
        Ok(true) => Ok(()),
        Ok(false) => {
            tui::outro();
            Ok(())
        }
        Err(err) if tui::is_cancelled(&err) => {
            tui::outro();
            Ok(())
        }
        Err(err) => {
            tui::outro();
            Err(err)
        }
    }
}

fn run_inner(opts: &GetOptions) -> Result<bool> {
    tui::stage(
        1,
        2,
        "Installation setup",
        &["scope, destination and existing installation."],
    );

    let scope = choose_scope(opts.scope)?;
    if scope == InstallScope::System && !platform::is_admin() {
        println!("Administrator privileges are required for a system install.");
        println!("Restarting the installer with elevated privileges...");
        platform::elevate_self()?;
        return Ok(false);
    }

    let default_dir = scope_default_dir(scope);
    let install_dir = choose_dir(opts.dir.clone(), &default_dir)?;

    let mut already_confirmed = false;
    let mut existing_cfg: Option<LauncherConfig> = None;
    let existing_binary = install_dir.join(binary_name());
    if install_dir.is_dir() && existing_binary.is_file() {
        let installed = install::server_version(&existing_binary)
            .unwrap_or_else(|| "unknown version".to_string());
        let version = installed
            .strip_prefix("wepics-server ")
            .map(|value| format!("v{value}"))
            .unwrap_or(installed);
        tui::info_item(
            "Found Wepics Server",
            &format!("{version}  {}", tui::display_path(&install_dir)),
        );
        let action = tui::select(
            "What do you want to do?",
            &[
                "Update and restart (keep data, back up database)".to_string(),
                "Stop and uninstall".to_string(),
                "Cancel".to_string(),
            ],
            0,
        )?;
        match action {
            0 => {
                let old_layout = existing_layout(&install_dir);
                let mut old_cfg =
                    LauncherConfig::load_from(&old_layout.config_path).unwrap_or_default();
                old_cfg.native.install_dir = install_dir.clone();
                let old_layout = Layout::new(&old_cfg);
                let old_status = engine::status(&old_cfg, &old_layout);
                let running = matches!(&old_status, engine::Status::Running { pid: Some(_), .. });
                if running {
                    tui::note("Stopping the running server before updating...");
                    engine::stop(&old_cfg, &old_layout)?;
                } else if matches!(old_status, engine::Status::Running { pid: None, .. }) {
                    tui::note(&format!(
                        "Port {} is used by another server; continuing without stopping it.",
                        old_cfg.server.http_port
                    ));
                }
                wepics_manager::tray::stop_if_running(&old_layout)?;
                platform::stop_installation_processes(&install_dir)?;
                existing_cfg = Some(old_cfg);
                already_confirmed = true;
            }
            1 => {
                let old_layout = existing_layout(&install_dir);
                let mut old_cfg =
                    LauncherConfig::load_from(&old_layout.config_path).unwrap_or_default();
                old_cfg.native.install_dir = install_dir.clone();
                let old_layout = Layout::new(&old_cfg);
                let _ = engine::stop(&old_cfg, &old_layout);
                let _ = wepics_manager::tray::stop_if_running(&old_layout);
                platform::stop_installation_processes(&install_dir)?;
                let _ = platform::disable_autostart();
                let _ = platform::disable_system_autostart();
                install::remove_shims_and_integration(&old_layout, scope == InstallScope::System)?;
                install::remove_installed_files(&old_layout)?;
                tui::done("Wepics Server was stopped and removed; data/ and media/ were kept.");
                return Ok(false);
            }
            _ => {
                tui::error("Cancelled. Nothing was changed.");
                return Ok(false);
            }
        }
    }

    let updating = existing_cfg.is_some();
    let mut cfg = existing_cfg.unwrap_or_default();
    cfg.native.install_dir = install_dir.clone();
    let _ = updating;

    if !already_confirmed
        && !opts.yes
        && !tui::confirm(
            &format!(
                "Install Wepics Server into {}?",
                tui::display_path(&install_dir)
            ),
            true,
        )?
    {
        tui::error("Cancelled. Nothing was changed.");
        return Ok(false);
    }

    let overrides = ConfigureOverrides {
        engine: opts.engine,
        media: opts.media,
        media_dir: opts.media_dir.clone(),
        database: opts.database,
        no_path: opts.no_path,
        no_autostart: opts.no_autostart,
        no_start: opts.no_start,
    };

    // Server configuration phase: identical stages and prompts as `wepics setup`.
    let answers = configure::prompt(&mut cfg, scope, &overrides)?;
    let preview = Layout::new(&cfg);

    tui::boxed(
        "Installation summary",
        &[
            format!("Scope:     {}", scope.label()),
            format!("Engine:    {}", answers.engine),
            format!("Directory: {}", tui::display_path(&install_dir)),
            if answers.media == MediaLocation::Library {
                "Media:     Virtual Library".to_string()
            } else {
                format!("Media:     {}", tui::display_path(&preview.media_dir))
            },
            format!("Database:  {}", tui::display_path(&preview.database_path)),
            format!("Version:   {}", opts.version.as_deref().unwrap_or("latest")),
        ],
    );

    if answers.engine == EngineMode::Docker {
        ensure_docker()?;
    }

    tui::done("Installing Wepics Server");
    install::run(
        &mut cfg,
        &InstallOptions {
            engine: Some(answers.engine),
            dir: Some(install_dir.clone()),
            version: opts.version.clone(),
            force: true,
            no_start: true,
            skip_confirm: true,
        },
    )?;
    println!("{}", tui::bar());

    let installed_layout = Layout::new(&cfg);
    let launcher = installed_layout.launcher_binary_path.clone();
    if !launcher.is_file() {
        bail!(
            "installation finished but the launcher was not found at {}",
            launcher.display()
        );
    }

    configure::apply(&mut cfg, scope, &answers, &launcher, &install_dir)
}

fn choose_scope(requested: Option<InstallScope>) -> Result<InstallScope> {
    if let Some(scope) = requested {
        tui::done("Install for whom?");
        println!("{}  {}", tui::bar(), tui::green(scope.label()));
        return Ok(scope);
    }
    if !wepics_manager::ui::interactive() {
        return Ok(InstallScope::User);
    }
    let choice = tui::select(
        "Install for whom?",
        &[
            "just me (user profile)".to_string(),
            "all users (system, can start before login)".to_string(),
        ],
        0,
    )?;
    Ok(if choice == 0 {
        InstallScope::User
    } else {
        InstallScope::System
    })
}

fn scope_default_dir(scope: InstallScope) -> PathBuf {
    match scope {
        InstallScope::User => wepics_manager::config::default_install_dir(),
        InstallScope::System => wepics_manager::config::system_install_dir(),
    }
}

fn existing_layout(install_dir: &std::path::Path) -> Layout {
    let mut probe = LauncherConfig::default();
    probe.native.install_dir = install_dir.to_path_buf();
    Layout::new(&probe)
}

fn choose_dir(requested: Option<PathBuf>, default: &std::path::Path) -> Result<PathBuf> {
    let dir = match requested {
        Some(dir) => {
            tui::done("Install directory");
            println!("{}  {}", tui::bar(), tui::dim(tui::display_path(&dir)));
            dir
        }
        None => PathBuf::from(tui::input(
            "Install directory",
            &default.display().to_string(),
        )?),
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

    tui::warning("Docker was not found (or `docker compose` is not available).");
    #[cfg(windows)]
    if tui::confirm("Install Docker Desktop with winget now?", false)? {
        use std::process::{Command, Stdio};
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
            .map_err(|err| anyhow::anyhow!("cannot run winget: {err}"))?;
        if !status.success() {
            tui::warning("winget did not complete successfully");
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
