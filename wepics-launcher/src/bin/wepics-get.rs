use std::path::PathBuf;

use clap::Parser;
use wepics_launcher::config::{DatabaseLocation, EngineMode, MediaLocation};
use wepics_launcher::get::{self, InstallScope};

#[derive(Debug, Parser)]
#[command(
    name = "wepics-get",
    bin_name = "wepics-get",
    disable_version_flag = true,
    about = "Interactive Wepics Server installer"
)]
struct Cli {
    /// Install for one user profile or for all users
    #[arg(long, value_enum)]
    scope: Option<InstallScope>,
    /// Engine to install: native or docker
    #[arg(long, value_enum)]
    engine: Option<EngineMode>,
    /// Install directory (defaults to the platform data directory)
    #[arg(long)]
    dir: Option<PathBuf>,
    /// Release tag to install, for example 0.2.1
    #[arg(long)]
    version: Option<String>,
    /// Do not ask for confirmation
    #[arg(short = 'y', long)]
    yes: bool,
    /// Do not offer to add the install folder to PATH
    #[arg(long)]
    no_path: bool,
    /// Do not offer login or system-boot autostart
    #[arg(long)]
    no_autostart: bool,
    /// Do not offer to start the server after installing
    #[arg(long)]
    no_start: bool,
    /// Media storage: internal (inside the install folder) or external
    #[arg(long, value_enum)]
    media: Option<MediaLocation>,
    /// Media folder for external media (defaults to ~/Pictures/Wepics)
    #[arg(long)]
    media_dir: Option<PathBuf>,
    /// Database location: internal, inside or beside the media folder
    #[arg(long, value_enum)]
    database: Option<DatabaseLocation>,
}

fn main() {
    wepics_launcher::tui::enable_ansi();
    let cli = Cli::parse();
    let options = get::GetOptions {
        scope: cli.scope,
        engine: cli.engine,
        dir: cli.dir,
        version: cli.version,
        yes: cli.yes,
        no_path: cli.no_path,
        no_autostart: cli.no_autostart,
        no_start: cli.no_start,
        media: cli.media,
        media_dir: cli.media_dir,
        database: cli.database,
    };
    if let Err(err) = get::run(&options) {
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}
