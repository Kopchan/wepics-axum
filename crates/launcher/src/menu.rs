use anyhow::Result;

use wepics_manager::config::{LauncherConfig, Layout};
use wepics_manager::engine;
use wepics_manager::install::{self, InstallOptions};
use wepics_manager::platform;
use wepics_manager::setup;
use wepics_manager::ui;

pub fn run(cfg: &mut LauncherConfig) -> Result<()> {
    loop {
        let layout = Layout::new(cfg);
        println!();
        engine::print_status(cfg, &layout);
        println!();
        println!("1) Start");
        println!("2) Stop");
        println!("3) Restart");
        println!("4) Status");
        println!("5) Open in browser");
        println!("6) Show logs");
        println!("7) Setup (PATH, autostart, config)");
        println!("8) Install / update");
        println!("9) Show configuration");
        println!("10) Edit launcher configuration");
        println!("11) Open the install folder");
        println!("12) Edit the virtual Library tree");
        println!("0) Quit");

        let choice = ui::ask("Choose", "0");
        let result = match choice.trim() {
            "1" => engine::start(cfg, &layout),
            "2" => engine::stop(cfg, &layout),
            "3" => engine::restart(cfg, &layout),
            "4" => {
                engine::print_status(cfg, &layout);
                Ok(())
            }
            "5" => engine::open(cfg, &layout),
            "6" => engine::show_logs(cfg, &layout, false),
            "7" => setup::run(cfg),
            "8" => install::run(cfg, &InstallOptions::default()),
            "9" => setup::print_config(cfg, &layout),
            "10" => setup::edit_config(cfg, &layout).and_then(|_| {
                *cfg = LauncherConfig::load()?;
                Ok(())
            }),
            "11" => platform::open_path(&layout.install_dir),
            "12" => wepics_manager::library::run(cfg),
            "0" | "q" | "quit" | "exit" => return Ok(()),
            other => {
                ui::warn(format!("unknown option `{other}`"));
                Ok(())
            }
        };

        if let Err(err) = result {
            ui::warn(format!("{err:#}"));
        }
    }
}
