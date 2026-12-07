#![windows_subsystem = "windows"]

mod audio;
mod config;
mod dsp;
mod gui;
mod meters;
mod params;
mod presets;
mod tray;

use std::path::PathBuf;

macro_rules! local_tests {
    () => {
        #[cfg(all(test, local_tests))]
        mod tests;
    };
}

local_tests!();

fn config_path() -> PathBuf {
    let args: Vec<String> = std::env::args().collect();
    args.iter().position(|a| a == "--config").and_then(|i| args.get(i + 1)).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("micmaster.json"))
}

fn main() {
    let Some(_instance) = tray::claim_single_instance(gui::WINDOW_CLASS, gui::TITLE) else {
        return;
    };
    let background = std::env::args().any(|a| a == "--background");
    if let Err(e) = gui::App::run(config_path(), background) {
        native_windows_gui::simple_message("MicMaster", &format!("Could not open the window: {e}"));
    }
}
