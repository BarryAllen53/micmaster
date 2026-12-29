# MicMaster

[![CI](https://github.com/BarryAllen53/micmaster/actions/workflows/ci.yml/badge.svg)](https://github.com/BarryAllen53/micmaster/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/BarryAllen53/micmaster)](https://github.com/BarryAllen53/micmaster/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

MicMaster is a real-time studio voice processor for Windows. It takes your microphone, runs it through a full mixing and mastering chain, and sends the result to any output device. Route that output into a virtual audio cable and every voice chat program (TeamTalk, Discord, Zoom, OBS and others) hears the processed voice.

The whole interface is built from standard Windows controls, so it works with screen readers such as NVDA and JAWS. Every control has a keyboard shortcut.

## Features

- **Noise handling:** a studio-grade noise reducer that learns the background noise even while you talk and removes it without the watery or robotic sound, room echo reduction that measures the echo time of your room by itself, automatic 50 or 60 Hz hum removal, optional AI noise suppression (RNNoise) for loud changing noise, and a background noise guard in five frequency bands that keeps hiss, rumble and room sound from being boosted by the mix.
- **Voice-aware noise gate:** opens only for your own voice, stays open between words, mutes right after you stop talking, and turns down distant talkers and voices leaking from your headphones.
- **Breath and mouth noise reducer:** turns down breaths, sips and mouth clicks between phrases.
- **Pop filter:** catches P and B plosives.
- **Automatic tone balance:** measures whether your voice sounds dark or bright and gently corrects bass, warmth, presence and air.
- **Mixing:** leveler, corrective EQ, dynamic EQ, fast peak compressor, smooth parallel opto compressor, tone EQ, 3-band multiband compressor, exciter and saturation.
- **Mastering:** mastering EQ, 4-band mastering compressor and a true-peak lookahead limiter.
- **Runs in the background:** closing the window keeps MicMaster running in the notification area, with a menu for start and stop, bypass, noise reduction, presets, starting with Windows and exit.
- **Presets:** six built-in presets and your own saved presets, available from the window and the notification area menu.
- **Live changes:** effect settings apply instantly without dropouts and are saved automatically.
- **Automatic updates:** new releases are downloaded from GitHub in the background, checked and installed inside the program, without opening a browser.
- **Smart mix:** finds out whether your voice is low, medium or high and what kind of microphone you have (headset, laptop array, condenser, dynamic, phone), and adapts the low cut, mud, presence, harshness, air, de-esser and master tone to both.
- **Dirty frequency suppressor:** learns the resonances of your room, microphone and voice over a few seconds of speech and cuts them automatically, without a manual EQ.
- **Mix finish:** de-esser keyed on the sibilance, auto master loudness, and an anti-aliased clipper and true peak limiter at the very end, after the creative effects.
- **Opus recording:** records the processed voice to an Opus file in stereo at 48 kHz and up to 510 kbps, the highest the codec offers.
- **Pitch correction for singing:** a live autotune in the style of the classic studio tools, with retune speed, humanize, flex-tune and natural vibrato, and a note correction in the style of Melodyne that listens ahead, finds each whole note you sing and moves it onto the scale while keeping your vibrato, slides and expression. Both can find the key of your song by themselves.
- **Creative effects (FX):** 24 effects and 14 reverbs in a separate list, such as harmonizer, octaver, flanger, phaser, tape, overdrive and underwater. Switch on as many as you like at once. Reverb and echo duck while you speak.
- **Live status:** input and output levels, voice detection, gate state, detected tone and the reduction of every effect, readable as text.

## Signal chain

1. Input gain and low cut filter
2. AI noise suppression (off unless you turn it on)
3. Noise reduction (background noise, hum and room echo)
4. Background noise guard
5. Pop filter
6. Noise gate
7. Breath and mouth noise reducer
8. Leveler
9. Auto tone balance
10. Corrective EQ
11. Smart mix (voice pitch and microphone type)
12. Resonance suppressor
13. Dynamic EQ
14. Peak compressor
15. Opto compressor
16. Tone EQ
17. Multiband compressor
18. Exciter
19. Saturation
20. De-esser
21. Mastering EQ
22. Mastering multiband compressor
23. Auto master
24. Creative effects (FX) and their bus compressor
25. Output gain, clipper and limiter

The chain adds about 40 ms of delay on top of the audio buffer, most of it from the voice detection lookahead that keeps word beginnings from being cut. The resonance suppressor adds 20 ms more while it is on.

## How the mix adapts

These stages work together and need no setup. They listen only while you speak, change slowly (over a second or two) and every change is limited to a few decibels.

- **Voice pitch.** Smart mix tracks the average pitch of your voice. A low voice gets a gentler low cut, less mud and more presence, a high voice gets a firmer low cut, a little more body and less harshness and air. The de-esser moves with the pitch (about 5.3 kHz for a deep voice, 8.7 kHz for a high one) and auto master shapes the final tone the same way. The status box shows the voice as low, medium or high.
- **Microphone type.** The type comes from the device name (for example *Headset*, *Array*, *Blue Yeti*, *Hands-Free*) and from what your voice sounds like: bandwidth, bass and noise level. You can also choose it by hand in *Smart mix*. Headsets get a stronger low cut and less boxiness, laptop and array microphones get a firm low cut and more presence, condensers get less harshness, dynamic microphones get more presence and air, and a narrow band phone or Bluetooth headset gets no treble boost where there is no treble. The type measured from the sound is an estimate; if it is wrong, pick the right type in *Smart mix*.
- **Dirty frequencies.** The resonance suppressor averages the spectrum of your voice while you speak. A narrow peak that stays put while your pitch moves is a resonance of the room, the microphone or the way you hold it, and it is cut by up to 8 dB (adjustable), with the cut following slowly. Mains hum is removed separately by noise reduction. The status box names the frequency being cut.
- **Your voice only.** The gate learns how loud your own voice is. The leveler, auto tone balance, smart mix, resonance suppressor and auto master listen only while you speak yourself, so people, birds or a television behind you do not make them turn anything up.
- **Leveler.** It has two parts: a slow one that follows your usual voice level, and a fast one that rides down a loud phrase and lets go as soon as it is over. One shout does not leave your normal voice quiet. When the microphone itself is noisy, the leveler boosts less.
- **Level.** Auto master moves the loudness of your voice toward a target level, at most 6 dB either way, and keeps its setting while you are silent. At the very end, after the creative effects, the clipper rounds off stray peaks above its ceiling and the limiter catches the rest.
- **Sidechain links.** The de-esser is keyed on the sibilance of your voice compared with the whole voice, the gate, the leveler and the noise guard follow the voice detector, and reverb and echo get quieter while you speak (*FX ducking*) and swell back in the pauses.


## Creative effects (FX)

The **Creative effects, extras (FX)** list sits below the **Effect** list. Pick an effect there, switch it on with **Effect enabled** and change its settings in the list below, exactly like the processing effects. Several effects can be on together. They run after auto master and before the output gain, clipper and limiter, in this order:

1. Note correction, autotune, pitch shifter, robot voice, vocoder, bass boost, telephone and radio
2. Harmonizer, octaver, overdrive, bitcrusher, tape, underwater, vibrato, flanger, phaser, tremolo, auto-wah and trance gate
3. 8D audio
4. Chorus, voice doubler and auto-pan
5. Echo
6. Reverbs, mixed in parallel

The first group works on the microphone mixed to mono. When no effect from the first two groups is on, a stereo microphone keeps its stereo image. A gentle bus compressor after the effects holds the level steady when effects such as bass boost add a lot of energy, and the clipper and limiter come after it.

- **Note correction** works like Melodyne, live. It listens a little ahead (120 ms by default), finds where each note you sing starts and ends, and moves the whole note onto the scale in one piece, so the vibrato, scoops and expression inside the note stay exactly as you sang them. Use it when you want to sound in tune without any trace of autotune.
  - *Pitch center* moves the average of each note onto the scale; at 100 every note lands on it.
  - *Pitch drift correction* steadies slow wandering inside a held note without touching the vibrato.
  - *Vibrato* keeps your vibrato at 100, removes it at 0 and doubles it at 200.
  - *Note transition* sets how smoothly one note glides into the next.
  - *Look-ahead* is how far ahead it listens. More finds each note better but adds delay, so it suits recording and streaming rather than singing along to a track you hear live.
- **Autotune** corrects the pitch you sing to the nearest note of the chosen key and scale, or of the notes you allow yourself in the custom scale. Pick a **Style** to start: Natural keeps your expression, Pop is tight and polished, Hard is the instant robotic effect. Then fine-tune:
  - *Retune speed* is how fast the pitch moves to the note, *correction amount* how far, and *humanize* how much of the drift in held notes is kept, so long notes do not sound frozen.
  - *Flex-tune* corrects only notes you sing close to the target and leaves deliberate notes between the keys alone. At 0 every note is corrected.
  - *Natural vibrato* keeps your own vibrato at 100 even with a fast retune speed, removes it at 0 and makes it wider above 100.
  - *Slide protection* leaves slides, glides and ornaments alone while your pitch is moving, and corrects the note when you land on it. Without it every nağme is pulled into steps of whole notes. It is on in every style; the style *Singing with ornaments* suits makam and arabesque singing.
  - *Scale* includes the Turkish makams Rast, Uşşak and Hüseyni, Hicaz, Hicazkar, Buselik, Kürdi and Çargah, built from the 53 comma intervals of the Arel-Ezgi-Uzdilek theory, so notes such as segâh keep their own pitch. Choose the karar note as *Key* and move it with *Fine tune of the key* if your instrument is tuned differently. Quarter tones and a free 53 comma grid are there for other music. The comma values are the textbook ones; trust your own ear if your tradition tunes a note differently.
  - *Key* can be **Automatic**: it listens to the notes you sing for a few seconds, finds the key and shows it in the status box. Until it is sure, it corrects to the nearest semitone. It goes by which notes you sing, so keys a fifth apart are not mixed up. If a note that would tell two keys apart has not come up yet, the notes of both keys are allowed. A note from outside the key that you sing often (such as the raised seventh in minor) becomes part of the scale, and an outside note you sing within about 30 cents of its pitch is kept, not pulled to a neighbour. With Automatic, the *Scale* setting is not used.
  - *Added vibrato* puts a vibrato on held notes, *formant shift* makes the voice sound smaller or bigger without changing the pitch, and *tuning of A* follows a track tuned to 432 Hz or another reference.
  - *Voice type* matters for delay: a high voice needs about 16 ms, a medium voice 28 ms and the automatic wide range 35 ms.
  Both track one voice at a time (no chords), leave breaths and consonants such as s and t untouched, and work best on a clean microphone signal. If both are on, note correction runs first and autotune after it.
- **Pitch shifter** makes the voice deeper or higher by up to an octave.
- **Bass boost** raises the low end by 0 to 24 dB at a frequency you choose, with optional harmonics so the bass stays audible on small speakers.
- **8D audio** turns the voice around your head. Use headphones. Choose the time for one turn, the direction or back and forth movement, the width and the front and back effect.
- **Robot voice** is a ring modulator with metallic ringing. **Vocoder** lets your voice play a synthesizer: sawtooth, square, major or minor chord, or noise for a whisper.
- **Harmonizer** adds two extra voices at the intervals you choose, **octaver** adds an octave below and above, **vibrato** and **tremolo** move the pitch and the volume, **flanger** and **phaser** sweep the sound, **auto-wah** opens a filter the louder you speak, **trance gate** chops the voice in rhythm, **auto-pan** moves it between the ears, and **voice doubler** adds a second take on each side.
- **Overdrive and distortion**, **bitcrusher** (lo-fi and retro game), **tape** (warm saturation with wow and flutter) and **underwater** change the character of the voice. *Formant shift* in the pitch shifter makes the voice smaller or bigger.
- **Reverbs:** vocal reverb, small room, bathroom, bright plate, concert hall, cathedral, cave, canyon, spring, stadium, garage, vintage plate, tunnel and warehouse. Each has its own level, decay time, room size, darkness and pre-delay.
- **FX ducking** makes reverbs and echo quieter while you speak, by up to the amount you set, so the voice stays clear and the tail fills the pauses.

Effect settings are stored in presets together with everything else.

## Channels and quality

MicMaster opens the microphone at the best format it offers: the highest sample rate up to 192 kHz, every channel and the best bit depth, preferring 32-bit float. Processing runs at the microphone's own rate, so nothing is resampled on the way in. The status box shows the format of both devices.

Stereo, 5.1 and 7.1 microphones are processed with all their channels. The dynamics effects (gate, compressors, leveler, limiter and so on) read every channel together and change them by the same amount, so the stereo image stays where it is. If the output device has fewer or more channels, the sound is folded down or spread out to match: a mono microphone is sent to both sides of a stereo output.

Choose the channels in **General**, **Channels**. A change applies when processing restarts.

- **Automatic:** all channels of the microphone (the default).
- **Mono:** all channels mixed into one.
- **Stereo**, **5.1 surround** or **7.1 surround:** the microphone's channels mapped to that layout.
- **Channel 1 only** to **Channel 8 only:** one channel of the microphone. If it does not have that channel, all channels are mixed.

If Windows delivers sound late, the buffer grows by 10 ms at a time, up to three times the size you set, and the sound fades instead of clicking. The status box counts such glitches.

The live sound is never compressed. It goes to the output device as uncompressed audio, because a codec such as Opus could only take quality away and add delay there; the voice chat program encodes it itself.

## Recording to Opus

Press **Begin Opus recording** (Alt+G) while processing is on, and **Finish recording** when you are done. The menu of the notification area icon has the same command. The file is saved in the *MicMaster* folder inside your Music folder, and **Open my recordings folder** (Alt+Y) opens it. The status box shows the length and the file name.

Recordings are stereo at 48 kHz, the highest rate Opus has. The bitrate is in **General**, from 64 to 510 kbps, and starts at 510. A recording is also finished and saved when you stop processing or the audio device disappears. If a change restarts processing, it continues in a new file.

**General** also has quick on and off switches for noise reduction, the noise gate, the breath and mouth noise reducer, the background noise guard, the pop filter, the leveler, auto tone balance, smart mix, the resonance suppressor, the de-esser, auto master and the clipper.

## Requirements

- Windows 10 or Windows 11, 64-bit
- A virtual audio cable to pass the processed voice to other programs, for example [VB-Audio Virtual Cable](https://vb-audio.com/Cable/)

## Installation

From the [latest release](https://github.com/BarryAllen53/micmaster/releases/latest), download one of these:

- `micmaster-setup.exe`, the installer. It installs MicMaster for your Windows account without administrator rights, in `%LOCALAPPDATA%\Programs\MicMaster`, and adds a Start menu shortcut. MicMaster can be removed from Installed apps in Windows Settings.
- `micmaster-windows-x64.zip`, the portable version. Unzip it into its own folder and run `micmaster.exe`.

Windows SmartScreen may warn that the program is unrecognized, because it is not code signed. Choose More info, then Run anyway.

Settings are saved in `micmaster.json` in the folder the program is started from. The Start menu shortcut starts it from the installation folder.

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
  - Check for updates, or Update to the downloaded version and restart
  - Exit MicMaster
- To reach the notification area with the keyboard, press Windows+B, then use the arrow keys. Hidden icons are behind the "Show hidden icons" button.
- **Start with Windows in the background** starts MicMaster hidden in the notification area when you sign in. If no devices are chosen yet, the window opens instead.

Only one copy of MicMaster runs at a time. Starting it again opens the window of the copy that is already running.

## Updates

MicMaster checks the [GitHub releases](https://github.com/BarryAllen53/micmaster/releases) a few seconds after it starts and every 6 hours. When a new version is out, it downloads it in the background and checks its SHA-256 checksum. Nothing is opened in your browser.

When the download is ready, a notification appears. Then either:

- press **Restart to finish updating** in the window, or choose **Update** in the notification area menu, or
- do nothing, and the update is installed the next time MicMaster starts.

MicMaster restarts by itself on the new version with the same settings. Processing pauses for a few seconds. **Check for updates** checks right away. The status box shows the version and the update state.

## Presets

A preset changes the effects. Your devices, channels, buffer and input and output gain stay as they are.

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
| Alt+F | Check for updates, or restart to finish updating |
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
- **Words are cut:** raise **Hold after you stop talking** in the Noise gate, or raise **Voice focus** if you speak very softly.
- **Distant voices or voices from your headphones are sent:** lower **Voice focus** in the Noise gate.
- **An update fails:** the status box says why. A portable copy needs a folder you can write to, so do not unzip it into Program Files.
- **Crackles:** raise **Buffer** in General.
- **Your voice still has room echo:** raise **Room echo reduction** in Noise reduction and talk for a few seconds; the echo time it measures is shown in the status box. Echo of your own speakers coming back into the microphone is a different problem: use headphones.
- **Singing sounds robotic:** in Autotune choose the Natural style, raise *Retune speed* and *Humanize*, or use Note correction instead.

## Contributing

Bug reports, ideas and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md) first. Security problems go through [SECURITY.md](SECURITY.md).

## License

MicMaster is released under the [MIT License](LICENSE). It uses [nnnoiseless](https://github.com/jneem/nnnoiseless), a Rust port of RNNoise, for the optional AI noise suppression and for voice detection, and [unsafe-libopus](https://github.com/DCNick3/unsafe-libopus), a Rust translation of the [Opus](https://opus-codec.org) reference encoder (BSD 3-Clause), for recording.
