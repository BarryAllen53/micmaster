# Changelog

All notable changes to MicMaster are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [1.4.0] - 2026-12-07

### Added

- Built-in updater. MicMaster checks GitHub for a new release a few seconds after it starts and every 6 hours, downloads it in the background, checks its SHA-256 checksum and installs it without opening a browser. Install it with **Restart to finish updating** in the window or **Update** in the notification area menu, or it is installed the next time MicMaster starts.
- **Check for updates** button (Alt+F) and notification area menu item.
- Windows installer, `micmaster-setup.exe`, published with every release next to the zip. It installs for the current user without administrator rights and adds a Start menu shortcut. Installed copies update through the installer, unzipped copies update in place.
- The status box shows the MicMaster version and the update state.

### Changed

- The noise gate mutes shortly after you stop talking, with a short fade instead of a long wait.
- Soft syllables and the quiet ends of sentences count as your voice, so the gate and the breath reducer no longer cut words apart.
- Voice focus: in the pauses between your words, sounds much quieter than your own voice, such as people talking across the room and headphone leak, are turned down. It never touches your voice while you talk. Set how much quieter with the voice focus setting in the Noise gate.

## [1.3.0] - 2026-12-07

### Added

- MicMaster keeps running in the notification area when the window is closed. The icon opens the window with a click or Enter, and its menu opens with a right-click, the Applications key or Shift+F10.
- Notification area menu with start and stop, bypass, noise reduction, presets, start with Windows and exit.
- Six built-in presets and your own saved presets, in the window and in the notification area menu.
- Start with Windows in the background option and the `--background` command line switch.
- Only one copy runs at a time. Starting MicMaster again opens the running copy.
- Microphone icon for the window and the notification area.
- The status box shows the current preset.

## [1.2.0] - 2026-12-07

First public release.

### Added

- Real-time processing at 48 kHz from any input device to any output device, with automatic virtual cable detection.
- NVDA-accessible interface built from standard Windows controls, with keyboard shortcuts for every control.
- AI noise suppression (RNNoise).
- Noise reduction: spectral hiss reduction, automatic 50 or 60 Hz hum removal and room echo reduction.
- A single switch in General that turns all noise reduction on or off.
- Voice-aware noise gate with a 30 ms lookahead. It stays open between words, mutes fully after you stop talking and ignores quieter voices leaking from headphones.
- Breath and mouth noise reducer for breaths, sips and clicks between phrases.
- Pop filter for P and B plosives.
- Leveler, corrective EQ, automatic tone balance, dynamic EQ, peak compressor, parallel opto compressor, tone EQ, multiband compressor, exciter and saturation.
- Mastering EQ, 4-band mastering multiband compressor, background noise guard and a true-peak lookahead limiter.
- Live status with levels, voice detection, gate state, detected tone and the reduction of every effect.
- Settings that apply instantly and are saved automatically, with `--config` for separate profiles.

[Unreleased]: https://github.com/BarryAllen53/micmaster/compare/v1.4.0...HEAD
[1.4.0]: https://github.com/BarryAllen53/micmaster/compare/v1.3.0...v1.4.0
[1.3.0]: https://github.com/BarryAllen53/micmaster/compare/v1.2.0...v1.3.0
[1.2.0]: https://github.com/BarryAllen53/micmaster/releases/tag/v1.2.0
