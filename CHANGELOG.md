# Changelog

All notable changes to MicMaster are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [1.7.0] - 2026-12-29

### Security

- **Settings and preset files are checked before use.** Values outside the range the window allows are moved to the nearest allowed value, so a damaged or crafted file can no longer ask for extreme gains or huge amounts of memory.
- **An update archive has a size limit when it is unpacked**, so a crafted archive cannot fill the memory.
- **Fuzz tests** feed random settings, typed values and update files to MicMaster on every pull request and every week.

### Added

- **Opus recording.** *Begin Opus recording* in the window or in the menu of the notification area icon records the processed voice in stereo at 48 kHz, at 510 kbps by default. Files go to the *MicMaster* folder in your Music folder.
- **The leveler rides loud phrases separately.** A fast part turns a loud phrase down and lets go when it ends, and a slow part follows your usual level.
- **A bus compressor after the creative effects** holds the level when effects such as bass boost add a lot of energy.
- **New noise reducer, written from scratch.** It follows the IMCRA and OMLSA methods from speech enhancement research. It keeps learning the background noise even while you talk, judges for every frequency whether your voice is there, and removes the noise with a log-spectral gain that leaves no watery or robotic artifacts. In a test with steady noise 13 dB below the voice, it lowered the noise in the pauses by 15.5 dB and changed the voice level by only 0.3 dB. When the noise suddenly got 12 dB louder, it was back to 15 dB of reduction within the first second; the old reducer managed 5.6 dB. It adds about 21 ms of delay.
- **Room echo reduction that measures your room.** It estimates the late reverberation of the room from the sound itself and measures the echo time (RT60) from how your voice dies away after each phrase. The status box shows the measured echo time.
- **Note correction in the style of Melodyne.** It listens ahead, splits your singing into notes and moves each whole note onto the scale, so vibrato, scoops and expression inside the note stay as sung. It has pitch center, pitch drift, vibrato, note transition and look-ahead controls. In tests every note of a melody landed within 3 cents and the singer's vibrato was kept.
- **Automatic key.** Note correction and autotune can find the key of your song from the notes you sing, and the status box shows it. It decides by which seven notes you use rather than by the home note, so it does not confuse keys a fifth apart, such as G major and D major. When two keys fit equally well, the notes of both are allowed. Notes from outside the key that you sing often, such as the raised seventh in a minor song, become part of the scale, and an outside note you sing within about 30 cents is kept as you meant it. In tests with songs in G major, B major and E minor, sung with scoops, vibrato and up to 35 cents of error, every note landed on the right note.
- **Pitch correction fixes.** Two notes a semitone apart, sung close together in pitch, were merged into one note and corrected to a pitch between them. Autotune mistook the singer's own vibrato for a slide and stopped correcting, and after a scoop into a note it corrected against a pitch it had not caught up with yet, so notes came out up to half a semitone off. All three are fixed.
- **Flex-tune and natural vibrato** in autotune. Flex-tune leaves notes sung far from the scale alone, and natural vibrato keeps your own vibrato even with an instant retune speed.

### Changed

- **The noise guard works in five frequency bands and runs before every boost.** It used to be one band at the end of the chain, so it could not lower hiss while there was any other sound.
- **Only your own voice drives the automatic stages.** The gate learns your voice level, and the leveler, auto tone balance, smart mix, resonance suppressor and auto master listen only to that voice.
- **Output gain, clipper and limiter are now the last stages, after the creative effects.** The effects used to come after the limiter, so a strong bass boost was distorted by the safety limiter.
- **Clipper, exciter and saturation are anti-aliased**, and the limiter measures true peaks with a 12-tap interpolator instead of a 4-point curve.
- **The multiband compressors split the voice with phase-aligned crossovers**, so the bands add up evenly again.
- **Audio threads run with real-time priority**, and the buffer grows by itself when Windows delivers sound late.
- **Autotune rebuilt from scratch.** Pitch is now detected with the McLeod method and shifted with pitch-synchronous overlap-add, with grains aligned to the waveform, so the voice keeps its tone and no warble is added. Humanize now keeps the natural drift of long notes, and slide protection only steps aside for real slides, not for vibrato. In a test a slide stayed within 7 cents of the sung pitch, against 44 cents with the protection off. Delay is 16 ms for a high voice, 28 ms for a medium voice and 35 ms on the wide range.
- **AI noise suppression (RNNoise) is now off by default.** The new noise reducer handles ordinary background noise with better sound quality. RNNoise is still there as extra help for loud changing noise such as keyboards and traffic, and the Noisy room and Clean presets turn it on. The quick noise reduction switch now switches the new reducer.
- The pitch tracker and the noise reducer use a faster real-signal FFT, and pitch marks are placed with a coarse-to-fine search, so pitch effects use about half the processor time they did.
- **Auto master measures loudness the way streaming services do.** It now uses the K-weighting of ITU-R BS.1770 (the curve behind LUFS) and averages the power of every channel, so the default target of -19 matches the usual -19 LUFS for mono speech, and a stereo microphone with out-of-phase channels is no longer read as too quiet.
- **Stages no longer fight each other.** Auto tone balance now runs before the corrective EQ and smart mix, so it corrects the microphone and room instead of undoing the corrective EQ and the voice-pitch shaping of smart mix. The de-esser now runs after the exciter and saturation, so it also catches the sibilance they add.
- **The exciter adds only harmonics.** It used to add a plain treble boost as well, which stacked with the tone EQ and made the voice harsh.
- **Gentler peak compressor.** The default is now 3 to 1 with a 5 ms attack and 120 ms release instead of 4 to 1, 2 ms and 60 ms, which keeps consonants clear and stops low voices from distorting and pumping.
- **Smart mix keeps the fundamental of a low voice.** Its low cut now stays below 70 percent of your voice pitch.
- **Presets:** Broadcast voice has less presence and air boost (3 and 2.5 dB instead of 4 and 4) and a 5 to 1 compressor. Natural voice uses a 10 ms compressor attack. Noisy room turns the exciter off and limits automatic boosts, so background noise is not brought up.

### Fixed

- **The level dropped suddenly after a loud phrase.** In a test with a phrase 14 dB louder, the normal voice after it was 7.4 dB too quiet for two seconds; now it is under 3 dB.
- **Hiss rose when other people, birds or other sounds were in the background.** In a test with a voice 14 dB below yours and noise reduction off, the chain raised the hiss by 20.3 dB; now it is 5.4 dB. With no background sound it was 15.5 dB and is now 2.3 dB.
- **Windows slowed MicMaster down in the background.** Its power saving made the same processing about three times slower whenever the window was closed or not in front, which could break up the sound. MicMaster now asks Windows for full speed.
- The bottom of the status box was cut off by the window.
- Clicks when the buffer ran empty or too full, when bypass was switched, and small level jumps when a setting was changed. The glitch counter in the status box now counts late and dropped audio too.
- The RØDE PodMic and Podcaster were recognised as condenser microphones; dynamic microphones are now checked first. Device names that only contain "studio", or a word that merely contains "sco", are no longer taken as a known microphone type.

## [1.6.1] - 2026-12-08

### Fixed

- A stereo microphone was heard as mono as soon as any FX was on. Every effect now runs on each channel separately and keeps the stereo image. Only the 8D effect makes the signal mono, and turning it off brings the stereo image back.

## [1.6.0] - 2026-12-08

### Added

- **Smart mix** follows your voice. It measures the pitch of your voice and adapts the low cut, mud, body, presence, harshness and air to a low, medium or high voice, and it recognises the microphone type (headset, laptop or array, condenser, dynamic, phone or Bluetooth) from the device name and from the sound, and adapts to that too. Everything moves slowly and in small steps, and the microphone type can be chosen by hand.
- **Resonance suppressor** finds and cuts dirty frequencies. It learns the resonances of your room, microphone and voice while you speak and cuts them by up to 8 dB, and the status box names the frequency being cut. It adds 20 ms of delay while on.
- **De-esser** keyed on the sibilance of your voice, which follows the pitch of your voice.
- **Auto master** keeps the voice at a steady loudness and shapes the final tone to the pitch of your voice.
- **Clipper** that rounds off stray peaks above a ceiling, before the limiter.
- **14 new effects (FX):** harmonizer, octaver, flanger, phaser, tremolo, vibrato, overdrive and distortion, bitcrusher, tape, underwater, trance gate, auto-wah, auto-pan and voice doubler. The pitch shifter also gets a formant shift.
- **6 new reverbs:** spring, stadium, garage, vintage plate, tunnel and warehouse, 14 in all.
- **FX ducking:** reverbs and echo get quieter while you speak and swell back in the pauses.

- **Creative effects (FX)** in their own list in the window, separate from the processing chain. Each one has its own on and off switch and its own settings, and any number of them can run together: autotune, pitch shifter, bass boost with an adjustable level, 8D audio, robot voice, vocoder, telephone and radio, chorus, echo and eight reverbs (vocal reverb, small room, bathroom, bright plate, concert hall, cathedral, cave and canyon) with adjustable level, decay time, room size, darkness and pre-delay.
- **Autotune keeps slides and ornaments.** When your pitch is moving, as in a nağme, a glide or a scoop, the correction steps aside and your slide is heard as sung, then the note is corrected when you land on it. In a test a slide stayed within 10 cents of the sung pitch, against 110 cents with the protection off. *Slide protection* sets how much is left alone, and the new style *Singing with ornaments* is made for makam and arabesque singing.
- **Turkish makam and microtonal scales** for autotune: Rast, Uşşak and Hüseyni, Hicaz, Hicazkar, Buselik, Kürdi and Çargah in the 53 comma system, quarter tones, and a free 53 comma grid. A note such as segâh is no longer pulled to the nearest piano key. *Fine tune of the key* moves the tonic by up to 50 cents.
- **Autotune** with key, scale (chromatic, major, minor, harmonic minor, pentatonic, blues, dorian, mixolydian, whole tone, or your own choice of notes), tuning of A, correction amount, retune speed, humanize, a natural zone that leaves small deviations alone, added vibrato, formant shift and transpose, plus Natural, Pop and Hard styles. Pitch is tracked to within a few cents and corrected notes land within one cent in tests. A voice type setting (low, medium or high) cuts the delay from 37 ms to as little as 17 ms. The status box shows the note you sing, how many cents off it is, and the note it is corrected to.
- **8D audio** folds the microphone to mono and moves the voice around your head with level, delay and treble differences between the ears, and the voice gets duller when it passes behind you.
- A microphone with one channel now leaves the program as stereo, so the effects can place sound on both sides.

### Changed

- Pitch shifting down by a large amount, such as an octave, now makes an audible lower pitch. It used to leave a perfectly steady voice almost unchanged.
- Presets: the clean preset switches the new stages off, the headset preset selects a headset microphone and the natural preset uses lighter settings.

### Fixed

- A short echo-like burst of sound right after processing started. The chain now listens silently for 0.4 seconds, so every adaptive stage settles on the real microphone signal, then fades the sound in over 80 ms.

### Security

- Updated the audio buffer library, ringbuf, to 0.6 for RUSTSEC-2026-0293.
- GitHub Actions are pinned to exact commits and the release workflow has write access only in its publishing job.

### Removed

- The Claude Security workflows. They need a Claude API key, which the project does not use.

## [1.5.0] - 2026-12-07

### Added

- Stereo, 5.1 and 7.1 microphones are processed with all their channels instead of being mixed to mono. Every effect handles the channels together, so the gate, compressors, leveler and limiter change all of them by the same amount and the stereo image stays in place.
- **Channels** setting in General: Automatic, Mono, Stereo, 5.1 surround, 7.1 surround, or one channel of the microphone. It replaces Microphone channel; an old choice is kept.
- On and off switches in General for the noise gate, the breath and mouth noise reducer, the background noise guard, the pop filter, the leveler and auto tone balance, next to the noise reduction switch.
- The status box shows the channels, sample rate and bit depth of both devices.
- Claude Security checks for pull requests and a weekly scan in GitHub Actions.

### Changed

- The microphone is opened at its best format: the highest sample rate up to 192 kHz, all channels and the best bit depth, with 24-bit and 32-bit formats supported. Processing runs at the microphone's own rate, with no resampling on the way in.
- Higher quality resampling to the output device.
- The output device gets the same channel count when it supports it. Otherwise the sound is folded down or spread out to its channels.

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

[Unreleased]: https://github.com/BarryAllen53/micmaster/compare/v1.7.0...HEAD
[1.7.0]: https://github.com/BarryAllen53/micmaster/compare/v1.6.1...v1.7.0
[1.6.1]: https://github.com/BarryAllen53/micmaster/compare/v1.6.0...v1.6.1
[1.6.0]: https://github.com/BarryAllen53/micmaster/compare/v1.5.0...v1.6.0
[1.5.0]: https://github.com/BarryAllen53/micmaster/compare/v1.4.0...v1.5.0
[1.4.0]: https://github.com/BarryAllen53/micmaster/compare/v1.3.0...v1.4.0
[1.3.0]: https://github.com/BarryAllen53/micmaster/compare/v1.2.0...v1.3.0
[1.2.0]: https://github.com/BarryAllen53/micmaster/releases/tag/v1.2.0
