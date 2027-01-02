use std::path::PathBuf;

use clap::{Parser, Subcommand};

use wepics_manager::config::{DatabaseLocation, EngineMode, MediaLocation};

#[derive(Debug, Parser)]
#[command(
    name = "wepics",
    version,
    about = "Install, run and manage a Wepics Server",
    long_about = "Wepics Server launcher. Without arguments it opens an interactive menu in a terminal, or the tray icon when started without a console."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Add the launcher to PATH, configure login startup and write config files
    Setup,
    /// Download and install or update Wepics Server
    Install {
        /// Engine to install: native or docker
        #[arg(long, value_enum)]
        engine: Option<EngineMode>,
        /// Install directory (defaults to the platform data directory)
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Release tag to install, for example 0.2.1
        #[arg(long)]
        version: Option<String>,
        /// Replace existing files without asking
        #[arg(long)]
        force: bool,
        /// Do not offer to start the server after installing
        #[arg(long)]
        no_start: bool,
    },
    /// Start the server in the background
    Start {
        /// Also open the tray icon
        #[arg(long)]
        tray: bool,
        /// Keep this process alive while the server runs (for task/service managers)
        #[arg(long)]
        wait: bool,
    },
    /// Stop the server
    Stop,
    /// Restart the server
    Restart {
        /// Also open the tray icon
        #[arg(long)]
        tray: bool,
    },
    /// Show the engine, install, startup and server state
    Status,
    /// Open the web interface in the default browser
    Open,
    /// Show the server log
    Logs {
        /// Keep following the log
        #[arg(short, long)]
        follow: bool,
    },
    /// Show current settings and the server defaults
    Config {
        /// Write a server config server.toml when it does not exist
        #[arg(long)]
        write: bool,
    },
    /// Edit the virtual Library tree (sources, folders and enabled state)
    Library,
    /// Back up the SQLite database before an update
    Backup {
        /// Server configuration file to read path.database from
        #[arg(long)]
        server_config: Option<PathBuf>,
        /// Database file (overrides --server-config)
        #[arg(long)]
        database: Option<PathBuf>,
        /// Fallback database file when the config has no path.database
        #[arg(long)]
        fallback_database: Option<PathBuf>,
        /// Output folder (defaults to a Backups folder next to the database)
        #[arg(long)]
        output: Option<PathBuf>,
        /// Label included in the backup filename (for example the old version)
        #[arg(long)]
        label: Option<String>,
    },
    /// Configure where the media library and the database live
    Storage {
        /// Media storage: internal (inside the install folder) or external
        #[arg(long, value_enum)]
        media: Option<MediaLocation>,
        /// Folder for external media (defaults to the current folder)
        #[arg(long)]
        media_dir: Option<PathBuf>,
        /// Database location: internal, inside or beside the media folder
        #[arg(long, value_enum)]
        database: Option<DatabaseLocation>,
        /// Add the standard Pictures, Videos and Music folders as library sources
        #[arg(long)]
        default_sources: bool,
    },
    /// Set HTTP/HTTPS ports in launcher.toml and server.toml
    Ports {
        #[arg(long)]
        http: u16,
        #[arg(long)]
        https: u16,
    },
    /// Stop, remove program files and OS integration; keeps data/media unless --purge
    Uninstall {
        /// Also remove databases, media, caches, logs and configuration
        #[arg(long)]
        purge: bool,
        /// Do not ask for confirmation
        #[arg(short = 'y', long)]
        yes: bool,
    },
    /// Trust the local HTTPS certificate in the browser certificate store
    TrustCert {
        /// Add to the machine-wide trust store instead of the current user
        #[arg(long)]
        system: bool,
    },
    /// Pass arguments to wepics-server (admin create, --help, ...)
    #[command(disable_help_flag = true, disable_help_subcommand = true)]
    Cli {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Start the tray icon in the background
    Tray {
        /// Keep the tray in this process and block until it exits
        #[arg(long)]
        foreground: bool,
    },
    /// Force the interactive console menu
    Menu,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_passthrough_keeps_hyphenated_arguments() {
        let cli = Cli::try_parse_from([
            "wepics",
            "cli",
            "admin",
            "create",
            "--login",
            "admin",
            "--password",
            "secret",
        ])
        .unwrap();
        match cli.command {
            Some(Command::Cli { args }) => {
                assert_eq!(args[0], "admin");
                assert!(args.contains(&"--password".to_string()));
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn cli_passthrough_keeps_help_for_the_server() {
        let cli = Cli::try_parse_from(["wepics", "cli", "--help"]).unwrap();
        match cli.command {
            Some(Command::Cli { args }) => assert_eq!(args, vec!["--help".to_string()]),
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn cli_passthrough_keeps_admin_help() {
        let cli = Cli::try_parse_from(["wepics", "cli", "admin", "-h"]).unwrap();
        match cli.command {
            Some(Command::Cli { args }) => {
                assert_eq!(args, vec!["admin".to_string(), "-h".to_string()])
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn install_accepts_an_engine() {
        let cli = Cli::try_parse_from(["wepics", "install", "--engine", "docker"]).unwrap();
        match cli.command {
            Some(Command::Install { engine, .. }) => {
                assert_eq!(engine, Some(EngineMode::Docker));
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }
}
