#![windows_subsystem = "windows"]

mod audio;
mod channels;
mod config;
mod dsp;
mod gui;
mod meters;
mod params;
mod power;
mod presets;
mod recorder;
mod tray;
mod updater;

use std::path::PathBuf;

macro_rules! local_tests {
    () => {
        #[cfg(all(test, local_tests))]
        mod tests;
    };
}

local_tests!();

fn value_of<'a>(args: &'a [String], name: &str) -> Option<&'a String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1))
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let dir = updater::exe_dir();
    let mut updated = false;
    if let (Some(pid), Some(dir)) = (value_of(&args, "--after-update").and_then(|p| p.parse::<u32>().ok()), &dir) {
        updated = true;
        if let Some(saved) = updater::resume(dir, pid) {
            args = saved;
        }
    }
    let Some(_instance) = tray::claim_single_instance(gui::WINDOW_CLASS, gui::TITLE) else {
        return;
    };
    let config = value_of(&args, "--config").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("micmaster.json"));
    let config = std::path::absolute(&config).unwrap_or(config);
    let background = args.iter().any(|a| a == "--background");
    if let Some(dir) = &dir {
        updater::cleanup(dir);
        if let Some(staged) = updater::staged(dir) {
            if updater::install(&staged, &updater::restart_args(&args, &config, background)).is_ok() {
                return;
            }
        }
    }
    power::keep_full_speed();
    let feed = value_of(&args, "--update-feed").cloned();
    let launch = gui::Launch { config, background, args, feed, updated };
    if let Err(e) = gui::App::run(launch) {
        native_windows_gui::simple_message("MicMaster", &format!("Could not open the window: {e}"));
    }
}
