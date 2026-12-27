//! Shared configuration wizard used by `wepics-get` and `wepics setup`.
//!
//! Both entry points ask the same stages in the same order:
//! engine → media/database storage → PATH → autostart → certificate → start.
//! Prompting only mutates the in-memory config; files are written by [`apply`].

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

use crate::config::{
    DatabaseLocation, EngineMode, LauncherConfig, Layout, MediaLocation, internal_media_dir,
};
use crate::{cert, engine, library, platform, ports, storage, tui};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, clap::ValueEnum)]
pub enum InstallScope {
    #[default]
    User,
    System,
}

impl InstallScope {
    pub fn label(self) -> &'static str {
        match self {
            Self::User => "user profile",
            Self::System => "all users (system)",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ConfigureOverrides {
    pub engine: Option<EngineMode>,
    pub media: Option<MediaLocation>,
    pub media_dir: Option<PathBuf>,
    pub database: Option<DatabaseLocation>,
    pub no_path: bool,
    pub no_autostart: bool,
    pub no_start: bool,
}

#[derive(Clone, Debug)]
pub struct ConfigureAnswers {
    pub engine: EngineMode,
    pub media: MediaLocation,
    pub media_dir: Option<PathBuf>,
    pub database: DatabaseLocation,
    pub add_path: bool,
    pub autostart: bool,
    pub with_tray: bool,
    pub trust_cert: bool,
    pub start_now: bool,
}

fn show_choice(label: &str, value: &str) {
    tui::done(label);
    println!("{}  {}", tui::bar(), tui::green(value));
}

pub fn detect_scope(cfg: &LauncherConfig) -> InstallScope {
    let data = cfg.native.data.to_string_lossy().to_ascii_lowercase();
    let install = cfg
        .native
        .install_dir
        .to_string_lossy()
        .to_ascii_lowercase();
    let system_install = crate::config::system_install_dir()
        .to_string_lossy()
        .to_ascii_lowercase();
    if (!install.is_empty() && install == system_install)
        || data.contains("programdata")
        || data.starts_with("/var/lib/wepics")
        || data.contains("/library/application support/wepics")
        || install.contains("program files")
        || install.starts_with("/usr/libexec/wepics")
        || install.starts_with("/usr/local/lib/wepics")
    {
        InstallScope::System
    } else {
        InstallScope::User
    }
}

fn choose_engine(cfg: &LauncherConfig, requested: Option<EngineMode>) -> Result<EngineMode> {
    if let Some(engine) = requested {
        show_choice("Engine", &engine.to_string());
        return Ok(engine);
    }
    let default = if cfg.engine.mode == EngineMode::Docker {
        1
    } else {
        0
    };
    let options = vec![
        "native — portable binary".to_string(),
        "docker — container image".to_string(),
    ];
    let index = tui::select("Which engine should run Wepics Server?", &options, default)?;
    Ok(if index == 0 {
        EngineMode::Native
    } else {
        EngineMode::Docker
    })
}

fn choose_storage(
    cfg: &mut LauncherConfig,
    requested: &ConfigureOverrides,
) -> Result<(MediaLocation, Option<PathBuf>, DatabaseLocation)> {
    let internal = if cfg.storage.media == MediaLocation::Internal {
        Layout::new(cfg).media_dir
    } else {
        internal_media_dir(cfg)
    };
    let external = if cfg.storage.media == MediaLocation::External {
        Layout::new(cfg).media_dir
    } else {
        storage::default_external_media_dir()
    };
    let options = vec![
        format!("Internal — {}", tui::display_path(&internal)),
        format!("External folder — {}", tui::display_path(&external)),
        "Virtual Library — real folders as sources (Pictures, Videos, Music)".to_string(),
    ];
    let forced_media =
        if requested.media_dir.is_some() && requested.media != Some(MediaLocation::Library) {
            Some(MediaLocation::External)
        } else {
            requested.media
        };

    let (media, media_dir) = if let Some(media) = forced_media {
        let chosen = match media {
            MediaLocation::Internal => options[0].clone(),
            MediaLocation::External => options[1].clone(),
            MediaLocation::Library => options[2].clone(),
        };
        show_choice("Where should the media library live?", &chosen);
        match media {
            MediaLocation::External => {
                let dir = match requested.media_dir.clone() {
                    Some(dir) => dir,
                    None => {
                        let default = if cfg.storage.media == MediaLocation::External {
                            Layout::new(cfg).media_dir.display().to_string()
                        } else {
                            external.display().to_string()
                        };
                        PathBuf::from(tui::input("Media folder", &default)?)
                    }
                };
                (media, Some(dir))
            }
            _ => (media, None),
        }
    } else {
        let default = match cfg.storage.media {
            MediaLocation::Internal => 0,
            MediaLocation::External => 1,
            MediaLocation::Library => 2,
        };
        match tui::select("Where should the media library live?", &options, default)? {
            0 => (MediaLocation::Internal, None),
            1 => {
                let default = if cfg.storage.media == MediaLocation::External {
                    Layout::new(cfg).media_dir.display().to_string()
                } else {
                    external.display().to_string()
                };
                let raw = tui::input("Media folder", &default)?;
                (MediaLocation::External, Some(PathBuf::from(raw)))
            }
            _ => (MediaLocation::Library, None),
        }
    };

    let preview = storage::select(cfg, media, media_dir.clone(), cfg.storage.database)?;
    let database_options = vec![
        format!(
            "Internal — {}",
            tui::display_path(
                &preview.database_path_for(&preview.media_dir, DatabaseLocation::Internal)
            )
        ),
        format!(
            "Inside the media folder — {}",
            tui::display_path(
                &preview.database_path_for(&preview.media_dir, DatabaseLocation::Inside)
            )
        ),
        format!(
            "Beside the media folder — {}",
            tui::display_path(
                &preview.database_path_for(&preview.media_dir, DatabaseLocation::Beside)
            )
        ),
    ];
    let database = if let Some(database) = requested.database {
        show_choice(
            "Where should the database (metadata) live?",
            &database_options[match database {
                DatabaseLocation::Internal => 0,
                DatabaseLocation::Inside => 1,
                DatabaseLocation::Beside => 2,
            }],
        );
        database
    } else {
        let default = match cfg.storage.database {
            DatabaseLocation::Internal => 0,
            DatabaseLocation::Inside => 1,
            DatabaseLocation::Beside => 2,
        };
        match tui::select(
            "Where should the database (metadata) live?",
            &database_options,
            default,
        )? {
            0 => DatabaseLocation::Internal,
            1 => DatabaseLocation::Inside,
            _ => DatabaseLocation::Beside,
        }
    };
    storage::select(cfg, media, media_dir.clone(), database)?;
    if media == MediaLocation::Library {
        let _ = library::run_editor(cfg)?;
    }
    Ok((media, media_dir, database))
}

pub fn prompt(
    cfg: &mut LauncherConfig,
    scope: InstallScope,
    overrides: &ConfigureOverrides,
) -> Result<ConfigureAnswers> {
    tui::stage(
        2,
        2,
        "Server configuration",
        &["engine, media/database, PATH, autostart, certificate and start options."],
    );
    let engine = choose_engine(cfg, overrides.engine)?;
    cfg.engine.mode = engine;
    cfg.startup.engine = engine;

    let port_layout = Layout::new(cfg);
    let effective = ports::effective_ports(cfg, &port_layout);
    cfg.server.http_port = effective.http;
    cfg.server.https_port = effective.https;
    ports::resolve_for_configure(cfg, &port_layout)?;

    let (media, media_dir, database) = choose_storage(cfg, overrides)?;
    let layout = Layout::new(cfg);
    let portable = layout.paths.portable;

    let path_label = format!(
        "Add {} to {} PATH?",
        tui::display_path(&layout.shim_dir),
        match scope {
            InstallScope::User => "user",
            InstallScope::System => "system",
        }
    );
    let add_path = if portable {
        show_choice(&path_label, "No (portable)");
        false
    } else if overrides.no_path {
        show_choice(&path_label, "No");
        false
    } else {
        tui::confirm(&path_label, true)?
    };

    let autostart_label = match scope {
        InstallScope::System => {
            "Start Wepics Server automatically when the system boots (before login)?"
        }
        InstallScope::User => "Start Wepics Server when you log in?",
    };
    let autostart = if portable {
        show_choice(autostart_label, "No (portable)");
        false
    } else if overrides.no_autostart {
        show_choice(autostart_label, "No");
        false
    } else {
        tui::confirm(autostart_label, false)?
    };
    let with_tray = if scope == InstallScope::User && autostart {
        tui::confirm("Show the tray icon after login?", cfg.startup.with_tray)?
    } else {
        false
    };

    let trust_cert = tui::confirm(
        "Trust the local self-signed HTTPS certificate? (browsers will not warn)",
        false,
    )?;
    let start_now = if overrides.no_start {
        show_choice("Start Wepics Server now?", "No");
        false
    } else {
        tui::confirm("Start Wepics Server now?", true)?
    };

    Ok(ConfigureAnswers {
        engine,
        media,
        media_dir,
        database,
        add_path,
        autostart,
        with_tray,
        trust_cert,
        start_now,
    })
}

pub fn tray_expected() -> bool {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some()
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        true
    }
}

pub fn start_installation(launcher: &Path, install_dir: &Path, with_tray: bool) -> Result<()> {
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

/// Applies the answers gathered by [`prompt`]. The caller is responsible for
/// having installed the files first (for `wepics-get`).
pub fn apply(
    cfg: &mut LauncherConfig,
    scope: InstallScope,
    answers: &ConfigureAnswers,
    launcher: &Path,
    install_dir: &Path,
) -> Result<bool> {
    cfg.engine.mode = answers.engine;
    cfg.startup.engine = answers.engine;
    cfg.native.install_dir = install_dir.to_path_buf();
    storage::select(
        cfg,
        answers.media,
        answers.media_dir.clone(),
        answers.database,
    )?;
    let layout = Layout::new(cfg);

    fs::create_dir_all(&layout.media_dir)
        .with_context(|| format!("cannot create {}", layout.media_dir.display()))?;
    if let Some(parent) = layout.database_path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    fs::create_dir_all(&layout.site_override_dir)
        .with_context(|| format!("cannot create {}", layout.site_override_dir.display()))?;
    if scope == InstallScope::System {
        platform::prepare_system_dirs(&layout.data_dir, &layout.media_dir)?;
    }
    storage::write_server_storage(cfg, &layout)?;
    ports::sync_server_ports(cfg, &layout, cfg.server.http_port, cfg.server.https_port)?;
    if answers.media == MediaLocation::Library {
        library::initialize_library(cfg, &[])?;
    }

    let portable = layout.paths.portable;
    platform::install_shims(&layout, launcher)?;
    if !portable {
        platform::install_os_integration(&layout, launcher, scope == InstallScope::System)?;
        if answers.add_path {
            platform::add_shims_to_path(&layout, scope == InstallScope::System)?;
            println!(
                "{}  Added {} to PATH.",
                tui::bar(),
                tui::display_path(&layout.shim_dir)
            );
        }
    }

    cfg.startup.enabled = !portable && answers.autostart;
    cfg.startup.engine = answers.engine;
    cfg.startup.with_tray = !portable && answers.with_tray;
    if !portable {
        match (scope, answers.autostart) {
            (InstallScope::System, true) => {
                platform::enable_system_autostart(launcher)?;
                println!("{}  Installed system startup task/unit.", tui::bar());
            }
            (InstallScope::System, false) => {
                let _ = platform::disable_system_autostart();
                let _ = platform::disable_autostart();
            }
            (InstallScope::User, true) => {
                platform::enable_autostart(launcher, answers.with_tray)?;
                println!("{}  Installed login autostart.", tui::bar());
            }
            (InstallScope::User, false) => {
                let _ = platform::disable_autostart();
                let _ = platform::disable_system_autostart();
            }
        }
    }

    let saved = cfg.save_to(&layout.config_path)?;
    println!("{}  Saved {}", tui::bar(), tui::display_path(&saved));

    if answers.trust_cert {
        match cert::trust_certificate(&layout, scope == InstallScope::System) {
            Ok(path) => println!("{}  Trusted {}", tui::bar(), tui::display_path(&path)),
            Err(err) => tui::action_warning(
                "Trust the local self-signed HTTPS certificate?",
                &format!("Could not add the certificate to the trust store: {err:#}"),
            ),
        }
    }

    if answers.start_now {
        tui::done("Starting Wepics Server");
        let with_tray = scope == InstallScope::User && tray_expected();
        start_installation(launcher, install_dir, with_tray)?;
        Ok(true)
    } else {
        println!();
        tui::done("Ready");
        if scope == InstallScope::User && tray_expected() {
            tui::note("Run `wepics start --tray` when you are ready.");
        } else {
            tui::note("Run `wepics start` when you are ready.");
        }
        tui::note(&format!(
            "Web UI: {}",
            engine::https_url_for(cfg.server.https_port)
        ));
        Ok(false)
    }
}
