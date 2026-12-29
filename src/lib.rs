pub mod audio;
pub mod channels;
pub mod config;
pub mod dsp;
pub mod gui;
pub mod meters;
pub mod params;
pub mod power;
pub mod presets;
pub mod recorder;
pub mod tray;
pub mod updater;

macro_rules! local_tests {
    () => {
        #[cfg(all(test, local_tests))]
        mod tests;
    };
}

local_tests!();
