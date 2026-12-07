# MicMaster

[![CI](https://github.com/BarryAllen53/micmaster/actions/workflows/ci.yml/badge.svg)](https://github.com/BarryAllen53/micmaster/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/BarryAllen53/micmaster)](https://github.com/BarryAllen53/micmaster/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

MicMaster is a real-time studio voice processor for Windows. It takes your microphone, runs it through a full mixing and mastering chain, and sends the result to any output device. Route that output into a virtual audio cable and every voice chat program (TeamTalk, Discord, Zoom, OBS and others) hears the processed voice.

The whole interface is built from standard Windows controls, so it works with screen readers such as NVDA and JAWS. Every control has a keyboard shortcut.

## Features

- **Noise handling:** AI noise suppression (RNNoise), spectral noise reduction for hiss, automatic 50 or 60 Hz hum removal, room echo reduction, and a background noise guard that keeps mic rumble from being boosted by the mix.
- **Voice-aware noise gate:** opens only for your own voice, stays open between words, mutes fully when you stop talking, and ignores quieter voices leaking from your headphones.
- **Breath and mouth noise reducer:** turns down breaths, sips and mouth clicks between phrases.
- **Pop filter:** catches P and B plosives.
- **Automatic tone balance:** measures whether your voice sounds dark or bright and gently corrects bass, warmth, presence and air.
- **Mixing:** leveler, corrective EQ, dynamic EQ, fast peak compressor, smooth parallel opto compressor, tone EQ, 3-band multiband compressor, exciter and saturation.
- **Mastering:** mastering EQ, 4-band mastering compressor and a true-peak lookahead limiter.
- **Runs in the background:** closing the window keeps MicMaster running in the notification area, with a menu for start and stop, bypass, noise reduction, presets, starting with Windows and exit.
- **Presets:** six built-in presets and your own saved presets, available from the window and the notification area menu.
- **Live changes:** effect settings apply instantly without dropouts and are saved automatically.
- **Live status:** input and output levels, voice detection, gate state, detected tone and the reduction of every effect, readable as text.

## Signal chain

1. Input gain and low cut filter
2. AI noise suppression
3. Noise reduction (hiss, hum and room echo)
4. Pop filter
5. Noise gate
6. Breath and mouth noise reducer
7. Leveler
8. Corrective EQ
9. Auto tone balance
10. Dynamic EQ
11. Peak compressor
12. Opto compressor
13. Tone EQ
14. Multiband compressor
15. Exciter
16. Saturation
17. Mastering EQ
18. Mastering multiband compressor
19. Background noise guard
20. Output gain and limiter

Processing runs at 48 kHz. The chain adds about 40 ms of delay on top of the audio buffer, most of it from the voice detection lookahead that keeps word beginnings from being cut.

## Requirements

- Windows 10 or Windows 11, 64-bit
- A virtual audio cable to pass the processed voice to other programs, for example [VB-Audio Virtual Cable](https://vb-audio.com/Cable/)

## Installation

Download `micmaster-windows-x64.zip` from the [latest release](https://github.com/BarryAllen53/micmaster/releases/latest), unzip it into its own folder and run `micmaster.exe`. Settings are saved in `micmaster.json` in the folder the program is started from.

### Building from source

Install Rust from [rustup.rs](https://rustup.rs), then:

```powershell
git clone https://github.com/BarryAllen53/micmaster.git
cd micmaster
cargo build --release
.\target\release\micmaster.exe
```

## Quick start

1. Choose your microphone in **Input device**.
2. Choose the virtual cable's playback side, for example **CABLE Input**, in **Output device**.
3. Press **Start processing**.
4. In your voice chat program, choose the cable's recording side, for example **CABLE Output**, as the microphone.
5. Turn off that program's own automatic gain control and noise suppression, so it does not undo the processing.

Use **Bypass** to compare your raw microphone with the processed voice.

## Running in the background

Closing the window does not stop MicMaster. It keeps processing and stays in the notification area, the hidden icons next to the clock.

- Click the icon, or select it with the keyboard and press Enter, to open the window.
- Right-click the icon, or select it and press the Applications key or Shift+F10, to open its menu:
  - Open MicMaster
  - Start or stop processing
  - Bypass
  - Noise reduction
  - Presets
  - Start with Windows
  - Exit MicMaster
- To reach the notification area with the keyboard, press Windows+B, then use the arrow keys. Hidden icons are behind the "Show hidden icons" button.
- **Start with Windows in the background** starts MicMaster hidden in the notification area when you sign in. If no devices are chosen yet, the window opens instead.

Only one copy of MicMaster runs at a time. Starting it again opens the window of the copy that is already running.

## Presets

A preset changes the effects. Your devices, microphone channel, buffer and input and output gain stay as they are.

| Preset | For |
| --- | --- |
| Studio voice | The full mix and master, the default |
| Natural voice (light processing) | Gentle compression, no coloring effects |
| Broadcast voice (radio style) | Dense, present, radio-like voice |
| Headset for games and chat | Headset microphones close to the mouth |
| Noisy room | Strong noise, echo and leak reduction |
| Clean (noise removal only) | Only noise removal, gate and limiter |

To save your own preset, type a name in **New preset name** and press **Create preset**. Saved presets are stored as files in the `presets` folder next to the settings file, and appear in the preset list and in the notification area menu.

## Keyboard shortcuts

| Shortcut | Control |
| --- | --- |
| Alt+I | Input device |
| Alt+O | Output device |
| Alt+R | Refresh device lists |
| Alt+S | Start or stop processing |
| Alt+B | Bypass |
| Alt+P | Preset list |
| Alt+U | Use the selected preset |
| Alt+H | Delete the selected preset |
| Alt+W | New preset name |
| Alt+C | Create preset from the current settings |
| Alt+K | Start with Windows in the background |
| Alt+E | Effect list |
| Alt+N | Effect enabled |
| Alt+T | Settings of the selected effect |
| Alt+V | Value of the selected setting |
| Alt+A | Apply a typed value |
| Alt+D | Reset this effect to defaults |
| Alt+L | Reset all effects to defaults |
| Alt+M | Status and live meters |

In the preset list, Enter uses the selected preset. In the settings list, press Enter to jump to the value. On and off settings are check boxes, multiple choice settings are drop-down lists and numbers are typed and applied with Enter.

## Command line

```powershell
micmaster.exe --config D:\profiles\podcast.json
```

`--config` chooses another settings file. `--background` starts MicMaster hidden in the notification area.

## Troubleshooting

- **Other people hear nothing:** check that the voice chat program uses the cable's recording side and that MicMaster says "Running" in the status box.
- **Words are cut:** raise **Hold** in the Noise gate, or raise **Ignore voices this much quieter than yours** if you speak very softly.
- **Voices from your headphones are sent:** lower **Ignore voices this much quieter than yours**.
- **Crackles:** raise **Buffer** in General.

## Contributing

Bug reports, ideas and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md) first. Security problems go through [SECURITY.md](SECURITY.md).

## License

MicMaster is released under the [MIT License](LICENSE). It uses [nnnoiseless](https://github.com/jneem/nnnoiseless), a Rust port of RNNoise, for AI noise suppression.
