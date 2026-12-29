use crate::audio::{device_ref, list_inputs, list_outputs, position_of, Engine};
use crate::config::{Config, DeviceRef};
use crate::dsp::smart::{register_name, MIC_LABELS};
use crate::meters::Meters;
use crate::params::{sections, Section};
use crate::presets::{self, Preset};
use crate::recorder::{self, Recording};
use crate::tray::{self, Entry, Tray};
use crate::updater::{self, Status, Updater};
use cpal::traits::HostTrait;
use native_windows_gui as nwg;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MARGIN: i32 = 12;
const LABEL_W: i32 = 230;
const FIELD_X: i32 = MARGIN + LABEL_W + 8;
const FIELD_W: i32 = 440;
const WIDTH: i32 = FIELD_X + FIELD_W + MARGIN;
const ROW: i32 = 34;
const RETRY: Duration = Duration::from_secs(3);
pub const TITLE: &str = "MicMaster - studio microphone processor";
pub const WINDOW_CLASS: &str = "NativeWindowsGuiWindow";
const RAW_HANDLER_ID: usize = 0x1_0001;
const MENU_OPEN: u32 = 1;
const MENU_RUN: u32 = 2;
const MENU_BYPASS: u32 = 3;
const MENU_NOISE: u32 = 4;
const MENU_MANAGE: u32 = 5;
const MENU_STARTUP: u32 = 6;
const MENU_EXIT: u32 = 7;
const MENU_UPDATE: u32 = 8;
const FIRST_UPDATE_CHECK: Duration = Duration::from_secs(5);
const UPDATE_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const CHECK_TEXT: &str = "Check &for updates";
const RECORD_TEXT: &str = "Be&gin Opus recording";
const FINISH_TEXT: &str = "Finish recordin&g";
const MENU_RECORD: u32 = 9;
const MENU_PRESET_BASE: u32 = 100;

#[derive(PartialEq, Clone, Copy)]
enum ValueMode {
    Number,
    Switch,
    Choice,
}

#[derive(Default)]
pub struct Controls {
    pub window: nwg::Window,
    pub input_label: nwg::Label,
    pub input_combo: nwg::ComboBox<String>,
    pub output_label: nwg::Label,
    pub output_combo: nwg::ComboBox<String>,
    pub refresh_btn: nwg::Button,
    pub start_btn: nwg::Button,
    pub bypass_chk: nwg::CheckBox,
    pub preset_label: nwg::Label,
    pub preset_combo: nwg::ComboBox<String>,
    pub use_preset_btn: nwg::Button,
    pub delete_preset_btn: nwg::Button,
    pub startup_chk: nwg::CheckBox,
    pub record_btn: nwg::Button,
    pub recordings_btn: nwg::Button,
    pub update_btn: nwg::Button,
    pub new_preset_label: nwg::Label,
    pub new_preset_edit: nwg::TextInput,
    pub create_preset_btn: nwg::Button,
    pub effect_label: nwg::Label,
    pub effect_combo: nwg::ComboBox<String>,
    pub fx_label: nwg::Label,
    pub fx_combo: nwg::ComboBox<String>,
    pub enabled_chk: nwg::CheckBox,
    pub settings_label: nwg::Label,
    pub settings_list: nwg::ListBox<String>,
    pub value_label: nwg::Label,
    pub value_edit: nwg::TextInput,
    pub value_chk: nwg::CheckBox,
    pub value_combo: nwg::ComboBox<String>,
    pub apply_btn: nwg::Button,
    pub reset_effect_btn: nwg::Button,
    pub reset_all_btn: nwg::Button,
    pub status_label: nwg::Label,
    pub status_box: nwg::TextBox,
    pub timer: nwg::AnimationTimer,
}

struct State {
    cfg: Config,
    path: PathBuf,
    sections: Vec<Section>,
    inputs: Vec<DeviceRef>,
    outputs: Vec<DeviceRef>,
    engine: Option<Engine>,
    recording: Option<Recording>,
    last_recording: Option<PathBuf>,
    want_running: bool,
    problem: Option<String>,
    retry_at: Option<Instant>,
    meters: Arc<Meters>,
    bypass: Arc<AtomicBool>,
    presets: Vec<Preset>,
}

pub struct App {
    c: Controls,
    s: RefCell<State>,
    tray: RefCell<Option<Tray>>,
    told_about_tray: Cell<bool>,
    last_focus: Cell<usize>,
    fx_active: Cell<bool>,
    fx_start: Cell<usize>,
    tip: RefCell<String>,
    updater: Option<Updater>,
    update_seen: RefCell<Status>,
    manual_check: Cell<bool>,
    next_check: Cell<Instant>,
    args: Vec<String>,
    updated: bool,
}

pub struct Launch {
    pub config: PathBuf,
    pub background: bool,
    pub args: Vec<String>,
    pub feed: Option<String>,
    pub updated: bool,
}

fn enable_mnemonic(label: &nwg::Label) {
    use winapi::um::winuser::{GetWindowLongW, InvalidateRect, SetWindowLongW, GWL_STYLE, SS_NOPREFIX};
    if let Some(hwnd) = label.handle.hwnd() {
        unsafe {
            let style = GetWindowLongW(hwnd, GWL_STYLE);
            SetWindowLongW(hwnd, GWL_STYLE, style & !(SS_NOPREFIX as i32));
            InvalidateRect(hwnd, std::ptr::null(), 1);
        }
    }
}

fn label(parent: &nwg::Window, out: &mut nwg::Label, text: &str, pos: (i32, i32), size: (i32, i32)) -> Result<(), nwg::NwgError> {
    nwg::Label::builder().parent(parent).text(text).position(pos).size(size).build(out)?;
    enable_mnemonic(out);
    Ok(())
}

pub fn build_controls() -> Result<Controls, nwg::NwgError> {
    let mut c = Controls::default();
    let mut font = nwg::Font::default();
    nwg::Font::builder().family("Segoe UI").size(18).build(&mut font)?;
    nwg::Font::set_global_default(Some(font));

    let mut y = MARGIN;
    let height = 20 * ROW + 148;
    nwg::Window::builder().flags(nwg::WindowFlags::WINDOW | nwg::WindowFlags::MINIMIZE_BOX).size((WIDTH, height)).center(true).title(TITLE).build(&mut c.window)?;
    let w = &c.window;

    label(w, &mut c.input_label, "&Input device (microphone):", (MARGIN, y + 4), (LABEL_W, 24))?;
    nwg::ComboBox::builder().parent(w).position((FIELD_X, y)).size((FIELD_W, 300)).build(&mut c.input_combo)?;
    y += ROW;
    label(w, &mut c.output_label, "&Output device (processed audio goes here):", (MARGIN, y + 4), (LABEL_W, 24))?;
    nwg::ComboBox::builder().parent(w).position((FIELD_X, y)).size((FIELD_W, 300)).build(&mut c.output_combo)?;
    y += ROW + 4;

    nwg::Button::builder().parent(w).text("&Refresh device lists").position((MARGIN, y)).size((200, 30)).build(&mut c.refresh_btn)?;
    nwg::Button::builder().parent(w).text("&Start processing").position((MARGIN + 210, y)).size((200, 30)).build(&mut c.start_btn)?;
    nwg::CheckBox::builder()
        .parent(w)
        .text("&Bypass (send raw microphone)")
        .position((MARGIN + 420, y + 3))
        .size((WIDTH - MARGIN * 2 - 420, 26))
        .build(&mut c.bypass_chk)?;
    y += ROW + 14;

    label(w, &mut c.preset_label, "&Preset:", (MARGIN, y + 4), (LABEL_W, 24))?;
    nwg::ComboBox::builder().parent(w).position((FIELD_X, y)).size((FIELD_W, 300)).build(&mut c.preset_combo)?;
    y += ROW;
    nwg::Button::builder().parent(w).text("&Use preset").position((FIELD_X, y)).size((140, 30)).build(&mut c.use_preset_btn)?;
    nwg::Button::builder().parent(w).text("Delete t&his preset").position((FIELD_X + 150, y)).size((180, 30)).build(&mut c.delete_preset_btn)?;
    y += ROW + 4;
    label(w, &mut c.new_preset_label, "Ne&w preset name (saves the current settings):", (MARGIN, y + 4), (LABEL_W, 24))?;
    nwg::TextInput::builder()
        .parent(w)
        .flags(nwg::TextInputFlags::VISIBLE | nwg::TextInputFlags::TAB_STOP)
        .position((FIELD_X, y))
        .size((FIELD_W - 200, 28))
        .build(&mut c.new_preset_edit)?;
    nwg::Button::builder().parent(w).text("&Create preset").position((FIELD_X + FIELD_W - 190, y)).size((190, 28)).build(&mut c.create_preset_btn)?;
    y += ROW + 4;
    nwg::CheckBox::builder().parent(w).text("Start with Windows in the bac&kground").position((MARGIN, y + 2)).size((380, 26)).build(&mut c.startup_chk)?;
    nwg::Button::builder().parent(w).text(CHECK_TEXT).position((MARGIN + 390, y)).size((WIDTH - MARGIN * 2 - 390, 30)).build(&mut c.update_btn)?;
    y += ROW + 4;
    nwg::Button::builder().parent(w).text(RECORD_TEXT).position((MARGIN, y)).size((380, 30)).build(&mut c.record_btn)?;
    nwg::Button::builder().parent(w).text("Open m&y recordings folder").position((MARGIN + 390, y)).size((WIDTH - MARGIN * 2 - 390, 30)).build(&mut c.recordings_btn)?;
    y += ROW + 14;

    label(w, &mut c.effect_label, "&Effect (processing chain):", (MARGIN, y + 4), (LABEL_W, 24))?;
    nwg::ComboBox::builder().parent(w).position((FIELD_X, y)).size((FIELD_W, 500)).build(&mut c.effect_combo)?;
    y += ROW;
    label(w, &mut c.fx_label, "Creative effects, e&xtras (FX):", (MARGIN, y + 4), (LABEL_W, 24))?;
    nwg::ComboBox::builder().parent(w).position((FIELD_X, y)).size((FIELD_W, 500)).build(&mut c.fx_combo)?;
    y += ROW;
    nwg::CheckBox::builder().parent(w).text("Effect e&nabled").position((FIELD_X, y)).size((FIELD_W, 26)).build(&mut c.enabled_chk)?;
    y += ROW;

    label(w, &mut c.settings_label, "Se&ttings of this effect:", (MARGIN, y), (WIDTH - MARGIN * 2, 22))?;
    y += 24;
    nwg::ListBox::builder().parent(w).position((MARGIN, y)).size((WIDTH - MARGIN * 2, 150)).build(&mut c.settings_list)?;
    y += 156;

    label(w, &mut c.value_label, "New &value for the selected setting:", (MARGIN, y + 4), (LABEL_W, 24))?;
    nwg::TextInput::builder()
        .parent(w)
        .flags(nwg::TextInputFlags::VISIBLE | nwg::TextInputFlags::TAB_STOP)
        .position((FIELD_X, y))
        .size((FIELD_W - 130, 28))
        .build(&mut c.value_edit)?;
    nwg::CheckBox::builder().parent(w).flags(nwg::CheckBoxFlags::TAB_STOP).position((FIELD_X, y + 1)).size((FIELD_W, 26)).build(&mut c.value_chk)?;
    nwg::ComboBox::builder().parent(w).flags(nwg::ComboBoxFlags::TAB_STOP).position((FIELD_X, y)).size((FIELD_W, 300)).build(&mut c.value_combo)?;
    nwg::Button::builder().parent(w).text("&Apply").position((FIELD_X + FIELD_W - 120, y)).size((120, 28)).build(&mut c.apply_btn)?;
    y += ROW + 4;

    nwg::Button::builder().parent(w).text("Reset this effect to &defaults").position((MARGIN, y)).size((260, 30)).build(&mut c.reset_effect_btn)?;
    nwg::Button::builder().parent(w).text("Reset a&ll effects to defaults").position((MARGIN + 270, y)).size((260, 30)).build(&mut c.reset_all_btn)?;
    y += ROW + 10;

    label(w, &mut c.status_label, "Status and live &meters (updates when not focused):", (MARGIN, y), (WIDTH - MARGIN * 2, 22))?;
    y += 24;
    nwg::TextBox::builder()
        .parent(w)
        .flags(nwg::TextBoxFlags::VISIBLE | nwg::TextBoxFlags::TAB_STOP | nwg::TextBoxFlags::VSCROLL | nwg::TextBoxFlags::AUTOVSCROLL)
        .readonly(true)
        .position((MARGIN, y))
        .size((WIDTH - MARGIN * 2, 100))
        .build(&mut c.status_box)?;

    nwg::AnimationTimer::builder().parent(w).interval(Duration::from_millis(500)).active(true).build(&mut c.timer)?;
    Ok(c)
}

fn hum_report(hz: f32, t60: f32) -> String {
    let hum = if hz > 0.0 { format!("Mains hum at {hz:.0} Hz is being removed.") } else { "No mains hum detected.".to_string() };
    if t60 > 0.0 {
        format!("{hum} Room echo time measured at about {:.0} ms.", t60 * 1000.0)
    } else {
        hum
    }
}

fn tone_report(m: &Meters, enabled: bool) -> String {
    if !enabled {
        return "\r\nAuto tone balance is off.".to_string();
    }
    if m.tone_active.get() < 0.5 {
        return "\r\nTone: listening to your voice, keep talking for a moment.".to_string();
    }
    let d: Vec<f32> = m.tone_detected.iter().map(|v| v.get()).collect();
    let c: Vec<f32> = m.tone_correction.iter().map(|v| v.get()).collect();
    let words = [
        ("too much bass, boomy", "lacking bass, thin"),
        ("muddy low mids", "too little warmth"),
        ("harsh presence", "lacking presence, unclear"),
        ("too much air, hissy", "lacking air, dull"),
    ];
    let lows = (d[0] + d[1]) / 2.0;
    let highs = (d[2] + d[3]) / 2.0;
    let overall = if highs - lows < -4.0 {
        "dark (more low tone than high tone)"
    } else if highs - lows > 4.0 {
        "bright (more high tone than low tone)"
    } else {
        "balanced between low and high tone"
    };
    let details: Vec<&str> = d.iter().zip(words.iter()).filter(|(v, _)| v.abs() > 3.0).map(|(v, w)| if *v > 0.0 { w.0 } else { w.1 }).collect();
    let details = if details.is_empty() { String::new() } else { format!(": {}", details.join(", ")) };
    format!("\r\nDetected tone: {overall}{details}. Auto correction: bass {:+.1}, warmth {:+.1}, presence {:+.1}, air {:+.1} dB.", c[0], c[1], c[2], c[3])
}

const NOTE_NAMES: [&str; 12] = ["C", "C sharp", "D", "D sharp", "E", "F", "F sharp", "G", "G sharp", "A", "A sharp", "B"];

fn note_name(midi: f32) -> String {
    let n = midi.round() as i32;
    format!("{} {}", NOTE_NAMES[n.rem_euclid(12) as usize], n.div_euclid(12) - 1)
}

fn mix_report(m: &Meters, c: &Config) -> String {
    let mut out = String::new();
    if c.smart_mix.enabled {
        let hz = m.voice_hz.get();
        if hz > 0.0 {
            let mic = MIC_LABELS[(m.mic_kind.get().round().max(0.0) as usize).min(MIC_LABELS.len() - 1)];
            out.push_str(&format!(
                "
Smart mix: {} voice (about {hz:.0} Hz), microphone type: {mic}.",
                register_name(hz)
            ));
        } else {
            out.push_str(
                "
Smart mix: listening to your voice and microphone, keep talking for a moment.",
            );
        }
    }
    if c.resonance.enabled {
        let (hz, db) = (m.resonance_hz.get(), m.resonance_db.get());
        if hz < 0.0 {
            out.push_str(
                "
Resonance suppressor: learning your voice, keep talking for a few seconds.",
            );
        } else if db < 0.5 {
            out.push_str(
                "
Resonance suppressor: no dirty frequencies found.",
            );
        } else {
            out.push_str(&format!(
                "
Resonance suppressor: cutting {hz:.0} Hz by {db:.1} dB."
            ));
        }
    }
    out
}

fn tune_report(m: &Meters, enabled: bool) -> String {
    if !enabled {
        return String::new();
    }
    let (sung, target) = (m.tune_detected.get(), m.tune_target.get());
    if sung <= 0.0 {
        return "\r\nPitch correction: no pitched voice detected.".to_string();
    }
    let cents = ((sung - sung.round()) * 100.0).round() as i32;
    let off = match cents {
        0 => "in tune".to_string(),
        c if c > 0 => format!("{c} cents sharp"),
        c => format!("{} cents flat", -c),
    };
    let key = m.tune_key.get();
    let key_text = if key >= 0.0 {
        let k = key.round() as usize;
        format!(" Key found from your singing: {} {}.", NOTE_NAMES[k % 12], if k >= 12 { "minor" } else { "major" })
    } else {
        String::new()
    };
    format!("\r\nPitch correction: you sing {} ({off}), corrected to {}.{key_text}", note_name(sung), note_name(target))
}

fn cable_hint(outputs: &[DeviceRef]) -> Option<usize> {
    outputs.iter().position(|d| {
        let n = d.name.to_lowercase();
        n.contains("cable input") || n.contains("voicemeeter input") || n.contains("virtual")
    })
}

impl App {
    pub fn run(launch: Launch) -> Result<(), nwg::NwgError> {
        nwg::init()?;
        let Launch { config: path, background, args, feed, updated } = launch;
        let c = build_controls()?;
        let saved_devices = matches!(Config::load(&path), Ok(Some(ref cfg)) if cfg.input_device.is_some() && cfg.output_device.is_some());
        let cfg = match Config::load(&path) {
            Ok(Some(cfg)) => cfg,
            Ok(None) => Config::default(),
            Err(e) => {
                nwg::modal_error_message(&c.window, "MicMaster", &format!("{e:#}\n\nDefault settings will be used."));
                Config::default()
            }
        };
        let sections = sections(&cfg);
        let app = Rc::new(App {
            c,
            s: RefCell::new(State {
                cfg,
                path,
                sections,
                inputs: Vec::new(),
                outputs: Vec::new(),
                engine: None,
                recording: None,
                last_recording: None,
                want_running: false,
                problem: None,
                retry_at: None,
                meters: Arc::new(Meters::default()),
                bypass: Arc::new(AtomicBool::new(false)),
                presets: Vec::new(),
            }),
            tray: RefCell::new(None),
            told_about_tray: Cell::new(false),
            last_focus: Cell::new(0),
            fx_active: Cell::new(false),
            fx_start: Cell::new(usize::MAX),
            tip: RefCell::new(String::new()),
            updater: Updater::new(feed),
            update_seen: RefCell::new(Status::Idle),
            manual_check: Cell::new(false),
            next_check: Cell::new(Instant::now() + FIRST_UPDATE_CHECK),
            args,
            updated,
        });
        app.refresh_devices();
        app.refresh_presets();
        app.fill_effects(0);
        app.prepare_autostart();
        if saved_devices {
            app.start(false);
        }
        app.update_status(true);
        let tray_ready = app.create_tray();

        let handler_app = app.clone();
        let handler = nwg::full_bind_event_handler(&app.c.window.handle, move |evt, _data, handle| {
            handler_app.on_event(evt, handle);
        });
        let raw = app.bind_tray_messages()?;
        if !(background && saved_devices && tray_ready) {
            app.show_window();
        }
        if updated {
            if let Some(t) = app.tray.borrow().as_ref() {
                t.notify("MicMaster was updated", &format!("Version {} is now running.", updater::CURRENT));
            }
        }
        nwg::dispatch_thread_events();
        nwg::unbind_raw_event_handler(&raw)?;
        nwg::unbind_event_handler(&handler);
        app.finish_recording();
        app.s.borrow_mut().engine = None;
        app.tray.borrow_mut().take();
        Ok(())
    }

    fn hwnd(&self) -> winapi::shared::windef::HWND {
        self.c.window.handle.hwnd().unwrap_or(std::ptr::null_mut())
    }

    fn create_tray(&self) -> bool {
        let mut tray = Tray::new(self.hwnd());
        tray::set_window_icon(self.hwnd(), tray.icon());
        let tip = self.tip_text();
        let ok = tray.add(&tip);
        *self.tip.borrow_mut() = tip;
        *self.tray.borrow_mut() = Some(tray);
        ok
    }

    fn tray_shown(&self) -> bool {
        self.tray.borrow().as_ref().is_some_and(|t| t.is_shown())
    }

    fn bind_tray_messages(self: &Rc<Self>) -> Result<nwg::RawEventHandler, nwg::NwgError> {
        use winapi::um::shellapi::{NIN_KEYSELECT, NIN_SELECT};
        use winapi::um::winuser::WM_CONTEXTMENU;
        let weak = Rc::downgrade(self);
        let show_msg = tray::show_message_id();
        let taskbar_msg = tray::taskbar_created_id();
        nwg::bind_raw_event_handler(&self.c.window.handle, RAW_HANDLER_ID, move |_hwnd, msg, w, l| {
            let app = weak.upgrade()?;
            if msg == tray::TRAY_MESSAGE {
                match (l as u32) & 0xffff {
                    NIN_SELECT | NIN_KEYSELECT => app.show_window(),
                    WM_CONTEXTMENU => app.tray_menu((w & 0xffff) as i16 as i32, ((w >> 16) & 0xffff) as i16 as i32),
                    _ => {}
                }
                Some(0)
            } else if msg == show_msg {
                app.show_window();
                Some(0)
            } else {
                if msg == taskbar_msg {
                    let tip = app.tip_text();
                    if let Some(t) = app.tray.borrow_mut().as_mut() {
                        t.add(&tip);
                    }
                }
                None
            }
        })
    }

    fn show_window(&self) {
        use winapi::um::winuser::{IsIconic, IsWindow, SetFocus, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW};
        let hwnd = self.hwnd();
        unsafe {
            ShowWindow(hwnd, if IsIconic(hwnd) != 0 { SW_RESTORE } else { SW_SHOW });
            SetForegroundWindow(hwnd);
        }
        let focus = self.last_focus.get() as winapi::shared::windef::HWND;
        if !focus.is_null() && unsafe { IsWindow(focus) } != 0 {
            unsafe { SetFocus(focus) };
        } else {
            self.c.input_combo.set_focus();
        }
        self.update_status(true);
    }

    fn hide_to_tray(&self) {
        use winapi::um::winuser::GetFocus;
        self.last_focus.set(unsafe { GetFocus() } as usize);
        if !self.tray_shown() {
            self.exit();
            return;
        }
        if !self.told_about_tray.replace(true) {
            if let Some(t) = self.tray.borrow().as_ref() {
                t.notify("MicMaster is still running", "Open it from its icon in the notification area. Choose Exit in the icon's menu to quit.");
            }
        }
    }

    fn exit(&self) {
        if let Some(t) = self.tray.borrow_mut().as_mut() {
            t.remove();
        }
        nwg::stop_thread_dispatch();
    }

    fn tip_text(&self) -> String {
        let s = self.s.borrow();
        let state = match (&s.engine, s.want_running) {
            _ if s.bypass.load(Ordering::Relaxed) && s.engine.is_some() => "bypass on",
            (Some(_), _) => "processing",
            (None, true) => "problem, retrying",
            (None, false) => "stopped",
        };
        let preset = if s.cfg.preset.is_empty() { "custom settings" } else { s.cfg.preset.as_str() };
        format!("MicMaster: {state}, {preset}")
    }

    fn update_tip(&self) {
        let tip = self.tip_text();
        if *self.tip.borrow() != tip {
            if let Some(t) = self.tray.borrow().as_ref() {
                t.set_tip(&tip);
            }
            *self.tip.borrow_mut() = tip;
        }
    }

    fn tray_menu(&self, x: i32, y: i32) {
        let (running, recording, bypass, noise, current, names) = {
            let s = self.s.borrow();
            (
                s.want_running,
                s.recording.is_some(),
                s.bypass.load(Ordering::Relaxed),
                s.cfg.noise_reduction.enabled,
                s.cfg.preset.clone(),
                s.presets.iter().map(|p| p.name.clone()).collect::<Vec<_>>(),
            )
        };
        let mut preset_entries: Vec<Entry> =
            names.iter().enumerate().map(|(i, n)| Entry::check(MENU_PRESET_BASE + i as u32, &n.replace('&', "&&"), *n == current)).collect();
        preset_entries.push(Entry::Separator);
        preset_entries.push(Entry::item(MENU_MANAGE, "&Manage presets..."));
        let entries = vec![
            Entry::item(MENU_OPEN, "&Open MicMaster"),
            Entry::Separator,
            Entry::item(MENU_RUN, if running { "&Stop processing" } else { "&Start processing" }),
            Entry::item(MENU_RECORD, if recording { "&Finish recording" } else { "Begin Opus &recording" }),
            Entry::check(MENU_BYPASS, "&Bypass (send raw microphone)", bypass),
            Entry::check(MENU_NOISE, "&Noise reduction", noise),
            Entry::Submenu { text: "&Presets".to_string(), entries: preset_entries },
            Entry::Separator,
            Entry::check(MENU_STARTUP, "Start with &Windows", tray::autostart_enabled()),
            match self.ready_version() {
                Some(v) => Entry::item(MENU_UPDATE, &format!("&Update to version {v} and restart")),
                None => Entry::item(MENU_UPDATE, "Check for &updates"),
            },
            Entry::Separator,
            Entry::item(MENU_EXIT, "E&xit MicMaster"),
        ];
        let chosen = tray::popup(self.hwnd(), &entries, MENU_OPEN, x, y);
        match chosen {
            Some(MENU_OPEN) => self.show_window(),
            Some(MENU_MANAGE) => {
                self.show_window();
                self.c.preset_combo.set_focus();
            }
            Some(MENU_EXIT) => self.exit(),
            Some(MENU_UPDATE) => self.update_pressed(),
            other => {
                match other {
                    Some(MENU_RUN) => self.toggle_running(),
                    Some(MENU_RECORD) => self.toggle_recording(),
                    Some(MENU_BYPASS) => {
                        self.c.bypass_chk.set_check_state(if bypass { nwg::CheckBoxState::Unchecked } else { nwg::CheckBoxState::Checked });
                        self.toggle_bypass();
                    }
                    Some(MENU_NOISE) => self.set_noise_reduction(!noise),
                    Some(MENU_STARTUP) => {
                        let on = !tray::autostart_enabled();
                        self.c.startup_chk.set_check_state(if on { nwg::CheckBoxState::Checked } else { nwg::CheckBoxState::Unchecked });
                        self.toggle_autostart();
                    }
                    Some(id) if id >= MENU_PRESET_BASE => {
                        if let Some(name) = names.get((id - MENU_PRESET_BASE) as usize) {
                            self.apply_preset(name);
                        }
                    }
                    _ => {}
                }
                self.update_tip();
                if !self.c.window.visible() {
                    if let Some(t) = self.tray.borrow().as_ref() {
                        t.focus();
                    }
                }
            }
        }
    }

    fn set_noise_reduction(&self, on: bool) {
        {
            let mut s = self.s.borrow_mut();
            s.cfg.noise_reduction.enabled = on;
            if !on {
                s.cfg.noise_suppression.enabled = false;
            }
        }
        self.fill_effects(self.current_section());
        self.push_change(false);
    }

    fn preset_dir(&self) -> PathBuf {
        presets::folder(&self.s.borrow().path)
    }

    fn refresh_presets(&self) {
        let dir = self.preset_dir();
        let list = presets::list(&dir);
        let current = self.s.borrow().cfg.preset.clone();
        let titles: Vec<String> = list.iter().map(|p| if p.builtin { p.name.clone() } else { format!("{} (your preset)", p.name) }).collect();
        let selected = list.iter().position(|p| p.name == current).or(Some(0));
        self.c.preset_combo.set_collection(titles);
        self.c.preset_combo.set_selection(selected);
        self.s.borrow_mut().presets = list;
    }

    fn selected_preset(&self) -> Option<(String, bool)> {
        let i = self.c.preset_combo.selection()?;
        self.s.borrow().presets.get(i).map(|p| (p.name.clone(), p.builtin))
    }

    fn apply_preset(&self, name: &str) {
        let loaded = {
            let s = self.s.borrow();
            presets::load(&presets::folder(&s.path), name, &s.cfg)
        };
        match loaded {
            Ok(cfg) => {
                {
                    let mut s = self.s.borrow_mut();
                    s.sections = sections(&cfg);
                    s.cfg = cfg;
                }
                self.refresh_presets();
                self.fill_effects(self.current_section());
                self.push_change(false);
                self.update_status(true);
            }
            Err(e) => self.error(&format!("Could not load the preset: {e:#}")),
        }
    }

    fn use_preset(&self) {
        if let Some((name, _)) = self.selected_preset() {
            self.apply_preset(&name);
        }
    }

    fn delete_preset(&self) {
        let Some((name, builtin)) = self.selected_preset() else {
            return;
        };
        if builtin {
            self.error("Built-in presets cannot be deleted. Only presets you created can be deleted.");
            return;
        }
        let params = nwg::MessageParams {
            title: "MicMaster",
            content: &format!("Delete the preset \"{name}\"? This cannot be undone."),
            buttons: nwg::MessageButtons::YesNo,
            icons: nwg::MessageIcons::Question,
        };
        if nwg::modal_message(&self.c.window, &params) != nwg::MessageChoice::Yes {
            return;
        }
        if let Err(e) = presets::delete(&self.preset_dir(), &name) {
            self.error(&format!("Could not delete the preset: {e:#}"));
            return;
        }
        {
            let mut s = self.s.borrow_mut();
            if s.cfg.preset == name {
                s.cfg.preset.clear();
            }
        }
        self.save();
        self.refresh_presets();
        self.update_tip();
    }

    fn create_preset(&self) {
        let text = self.c.new_preset_edit.text();
        let saved = {
            let s = self.s.borrow();
            presets::save(&presets::folder(&s.path), &text, &s.cfg)
        };
        match saved {
            Ok(name) => {
                self.s.borrow_mut().cfg.preset = name.clone();
                self.save();
                self.refresh_presets();
                self.c.new_preset_edit.set_text("");
                self.update_tip();
                nwg::modal_info_message(
                    &self.c.window,
                    "MicMaster",
                    &format!("The preset \"{name}\" was saved. It is now in the preset list and in the notification area menu."),
                );
                self.c.preset_combo.set_focus();
            }
            Err(e) => {
                self.error(&format!("{e:#}"));
                self.c.new_preset_edit.set_focus();
            }
        }
    }

    fn prepare_autostart(&self) {
        let on = tray::autostart_enabled();
        if on {
            let path = self.s.borrow().path.clone();
            if let Err(e) = tray::set_autostart(true, &path) {
                self.error(&format!("Could not update the Windows startup entry: {e}"));
            }
        }
        self.c.startup_chk.set_check_state(if on { nwg::CheckBoxState::Checked } else { nwg::CheckBoxState::Unchecked });
    }

    fn toggle_autostart(&self) {
        let on = self.c.startup_chk.check_state() == nwg::CheckBoxState::Checked;
        let path = self.s.borrow().path.clone();
        if let Err(e) = tray::set_autostart(on, &path) {
            self.c.startup_chk.set_check_state(if on { nwg::CheckBoxState::Unchecked } else { nwg::CheckBoxState::Checked });
            self.error(&format!("Could not change the Windows startup setting: {e}"));
        }
    }

    fn on_event(&self, evt: nwg::Event, handle: nwg::ControlHandle) {
        use nwg::Event as E;
        let c = &self.c;
        match evt {
            E::OnWindowClose if handle == c.window.handle => self.hide_to_tray(),
            E::OnTimerTick if handle == c.timer.handle => self.tick(),
            E::OnComboxBoxSelection if handle == c.input_combo.handle => self.device_chosen(true),
            E::OnComboxBoxSelection if handle == c.output_combo.handle => self.device_chosen(false),
            E::OnComboxBoxSelection if handle == c.effect_combo.handle => {
                self.fx_active.set(false);
                self.show_section();
            }
            E::OnComboxBoxSelection if handle == c.fx_combo.handle => {
                self.fx_active.set(true);
                self.show_section();
            }
            E::OnListBoxSelect if handle == c.settings_list.handle => self.show_value(),
            E::OnButtonClick if handle == c.refresh_btn.handle => self.refresh_devices(),
            E::OnButtonClick if handle == c.start_btn.handle => self.toggle_running(),
            E::OnButtonClick if handle == c.bypass_chk.handle => self.toggle_bypass(),
            E::OnButtonClick if handle == c.use_preset_btn.handle => self.use_preset(),
            E::OnButtonClick if handle == c.delete_preset_btn.handle => self.delete_preset(),
            E::OnButtonClick if handle == c.create_preset_btn.handle => self.create_preset(),
            E::OnButtonClick if handle == c.startup_chk.handle => self.toggle_autostart(),
            E::OnButtonClick if handle == c.record_btn.handle => self.toggle_recording(),
            E::OnButtonClick if handle == c.recordings_btn.handle => {
                if let Err(e) = recorder::open_folder() {
                    self.error(&format!("Could not open the recordings folder: {e:#}"));
                }
            }
            E::OnButtonClick if handle == c.update_btn.handle => self.update_pressed(),
            E::OnButtonClick if handle == c.enabled_chk.handle => self.toggle_effect(),
            E::OnButtonClick if handle == c.apply_btn.handle => self.apply_value(),
            E::OnButtonClick if handle == c.value_chk.handle => self.apply_switch(),
            E::OnComboxBoxSelection if handle == c.value_combo.handle => self.apply_choice(),
            E::OnButtonClick if handle == c.reset_effect_btn.handle => self.reset_effect(),
            E::OnButtonClick if handle == c.reset_all_btn.handle => self.reset_all(),
            E::OnKeyEnter if handle == c.window.handle => {
                if c.new_preset_edit.focus() {
                    self.create_preset();
                } else if c.preset_combo.focus() {
                    self.use_preset();
                } else if c.value_edit.focus() {
                    self.apply_value();
                } else if c.settings_list.focus() {
                    self.focus_value();
                }
            }
            _ => {}
        }
    }

    fn error(&self, text: &str) {
        nwg::modal_error_message(&self.c.window, "MicMaster", text);
    }

    fn save(&self) {
        let s = self.s.borrow();
        if let Err(e) = s.cfg.save(&s.path) {
            drop(s);
            self.error(&format!("Could not save settings: {e:#}"));
        }
    }

    fn refresh_devices(&self) {
        let host = cpal::default_host();
        let inputs: Vec<DeviceRef> = list_inputs(&host).iter().map(device_ref).collect();
        let outputs: Vec<DeviceRef> = list_outputs(&host).iter().map(device_ref).collect();
        let mut s = self.s.borrow_mut();
        let in_sel = match &s.cfg.input_device {
            Some(d) => position_of(&inputs, d),
            None => {
                let def = host.default_input_device().map(|d| device_ref(&d));
                let pos = def.and_then(|d| position_of(&inputs, &d)).or((!inputs.is_empty()).then_some(0));
                s.cfg.input_device = pos.map(|p| inputs[p].clone());
                pos
            }
        };
        let out_sel = match &s.cfg.output_device {
            Some(d) => position_of(&outputs, d),
            None => {
                let pos = cable_hint(&outputs);
                s.cfg.output_device = pos.map(|p| outputs[p].clone());
                pos
            }
        };
        self.c.input_combo.set_collection(inputs.iter().map(|d| d.name.clone()).collect());
        self.c.output_combo.set_collection(outputs.iter().map(|d| d.name.clone()).collect());
        self.c.input_combo.set_selection(in_sel);
        self.c.output_combo.set_selection(out_sel);
        s.inputs = inputs;
        s.outputs = outputs;
    }

    fn device_chosen(&self, input: bool) {
        let restart = {
            let mut s = self.s.borrow_mut();
            let (combo, list) = if input { (&self.c.input_combo, &s.inputs) } else { (&self.c.output_combo, &s.outputs) };
            let Some(d) = combo.selection().and_then(|i| list.get(i).cloned()) else {
                return;
            };
            if input {
                s.cfg.input_device = Some(d);
            } else {
                s.cfg.output_device = Some(d);
            }
            s.want_running
        };
        self.save();
        if restart {
            self.start(true);
        }
    }

    fn start(&self, report: bool) {
        let resume = self.finish_recording();
        let result = {
            let mut s = self.s.borrow_mut();
            s.engine = None;
            s.want_running = true;
            s.meters = Arc::new(Meters::default());
            let r = Engine::start(&s.cfg, s.meters.clone(), s.bypass.clone());
            match r {
                Ok(engine) => {
                    s.engine = Some(engine);
                    s.problem = None;
                    s.retry_at = None;
                    Ok(())
                }
                Err(e) => {
                    let text = format!("{e:#}");
                    s.problem = Some(text.clone());
                    s.retry_at = Some(Instant::now() + RETRY);
                    Err(text)
                }
            }
        };
        self.c.start_btn.set_text("&Stop processing");
        if let Err(text) = result {
            if report {
                self.error(&format!("Could not start audio: {text}\n\nMicMaster will keep retrying every 3 seconds."));
            }
        } else if resume {
            self.begin_recording();
        }
        self.update_status(true);
    }

    fn stop(&self) {
        self.finish_recording();
        {
            let mut s = self.s.borrow_mut();
            s.engine = None;
            s.want_running = false;
            s.problem = None;
            s.retry_at = None;
        }
        self.c.start_btn.set_text("&Start processing");
        self.update_status(true);
    }

    fn toggle_running(&self) {
        let running = self.s.borrow().want_running;
        if running {
            self.stop();
        } else {
            self.save();
            self.start(true);
        }
    }

    fn begin_recording(&self) {
        let started = {
            let s = self.s.borrow();
            s.engine.as_ref().map(|e| e.record(s.cfg.recording.bitrate_kbps))
        };
        match started {
            Some(Ok(recording)) => {
                self.s.borrow_mut().recording = Some(recording);
                self.c.record_btn.set_text(FINISH_TEXT);
            }
            Some(Err(e)) => self.tell("MicMaster", &format!("Could not start recording: {e:#}"), true),
            None => self.tell("MicMaster", "Start processing first, then begin the recording.", true),
        }
        self.update_status(true);
    }

    fn finish_recording(&self) -> bool {
        let Some(recording) = self.s.borrow_mut().recording.take() else {
            return false;
        };
        self.c.record_btn.set_text(RECORD_TEXT);
        match recording.finish() {
            Ok(path) => self.s.borrow_mut().last_recording = Some(path),
            Err(e) => self.tell("MicMaster", &format!("The recording stopped because of a problem: {e:#}"), true),
        }
        true
    }

    fn toggle_recording(&self) {
        if self.finish_recording() {
            self.update_status(true);
        } else {
            self.begin_recording();
        }
    }

    fn recording_text(&self, s: &State) -> String {
        match (&s.recording, &s.last_recording) {
            (Some(r), _) => {
                let time = r.seconds();
                let lost = match r.lost_blocks() {
                    0 => String::new(),
                    n => format!(" {n} short pieces were lost because the disk was too slow."),
                };
                format!("\r\nRecording to Opus at {:.0} kbps for {}:{:02}, file {}.{lost}", s.cfg.recording.bitrate_kbps, time / 60, time % 60, r.path.display())
            }
            (None, Some(path)) => format!("\r\nLast recording saved: {}.", path.display()),
            (None, None) => String::new(),
        }
    }

    fn toggle_bypass(&self) {
        let on = self.c.bypass_chk.check_state() == nwg::CheckBoxState::Checked;
        self.s.borrow().bypass.store(on, Ordering::Relaxed);
        self.update_status(true);
    }

    fn ready_version(&self) -> Option<String> {
        match &*self.update_seen.borrow() {
            Status::Ready(v) => Some(v.clone()),
            _ => None,
        }
    }

    fn update_text(&self) -> String {
        let state = match &*self.update_seen.borrow() {
            _ if self.updater.is_none() => "not available, the program folder could not be found".to_string(),
            Status::Idle => "the first check runs a few seconds after start".to_string(),
            Status::Checking => "checking for a new version".to_string(),
            Status::UpToDate => "you have the latest version".to_string(),
            Status::Downloading(v) => format!("downloading version {v}"),
            Status::Ready(v) => format!("version {v} is downloaded, press Restart to finish updating"),
            Status::Failed(e) => format!("the last check failed: {}", e.trim_end_matches('.')),
        };
        let just = if self.updated { ", just updated" } else { "" };
        format!("MicMaster version {}{just}. Updates: {state}.", updater::CURRENT)
    }

    fn tell(&self, title: &str, text: &str, error: bool) {
        if self.c.window.visible() {
            if error {
                nwg::modal_error_message(&self.c.window, title, text);
            } else {
                nwg::modal_info_message(&self.c.window, title, text);
            }
        } else if let Some(t) = self.tray.borrow().as_ref() {
            t.notify(title, text);
        }
    }

    fn poll_updates(&self) {
        let Some(u) = &self.updater else {
            return;
        };
        if Instant::now() >= self.next_check.get() {
            self.next_check.set(Instant::now() + UPDATE_INTERVAL);
            u.check();
        }
        let status = u.status();
        if *self.update_seen.borrow() == status {
            return;
        }
        *self.update_seen.borrow_mut() = status.clone();
        let button = match &status {
            Status::Ready(v) => format!("Restart to &finish updating to {v}"),
            _ => CHECK_TEXT.to_string(),
        };
        self.c.update_btn.set_text(&button);
        self.update_status(true);
        let manual = self.manual_check.get();
        match status {
            Status::Ready(v) => {
                self.manual_check.set(false);
                if manual && self.c.window.visible() {
                    let params = nwg::MessageParams {
                        title: "MicMaster",
                        content: &format!("Version {v} has been downloaded and checked. Restart MicMaster now to finish updating? Processing pauses for a few seconds."),
                        buttons: nwg::MessageButtons::YesNo,
                        icons: nwg::MessageIcons::Question,
                    };
                    if nwg::modal_message(&self.c.window, &params) == nwg::MessageChoice::Yes {
                        self.install_update();
                    }
                } else if let Some(t) = self.tray.borrow().as_ref() {
                    t.notify(
                        &format!("MicMaster {v} is ready"),
                        "Choose Update in the icon's menu, or press Restart to finish updating in the window. Otherwise it is installed the next time MicMaster starts.",
                    );
                }
            }
            Status::UpToDate if manual => {
                self.manual_check.set(false);
                self.tell("MicMaster", &format!("You have the latest version, {}.", updater::CURRENT), false);
            }
            Status::Failed(e) if manual => {
                self.manual_check.set(false);
                self.tell("MicMaster", &format!("Could not check for updates. {e}"), true);
            }
            _ => {}
        }
    }

    fn update_pressed(&self) {
        let Some(u) = &self.updater else {
            self.tell("MicMaster", "Updates are not available because the program folder could not be found.", true);
            return;
        };
        if self.ready_version().is_some() {
            self.install_update();
            return;
        }
        self.manual_check.set(true);
        self.next_check.set(Instant::now() + UPDATE_INTERVAL);
        u.check();
        self.poll_updates();
    }

    fn install_update(&self) {
        let Some(staged) = self.updater.as_ref().and_then(|u| u.staged()) else {
            self.tell("MicMaster", "The downloaded update is missing. MicMaster will download it again.", true);
            self.update_pressed_again();
            return;
        };
        self.save();
        let args = updater::restart_args(&self.args, &self.s.borrow().path, !self.c.window.visible());
        match updater::install(&staged, &args) {
            Ok(()) => self.exit(),
            Err(e) => self.tell("MicMaster", &format!("Could not install version {}. {e}", staged.version), true),
        }
    }

    fn update_pressed_again(&self) {
        *self.update_seen.borrow_mut() = Status::Idle;
        self.c.update_btn.set_text(CHECK_TEXT);
        self.update_pressed();
    }

    fn tick(&self) {
        if self.s.borrow().recording.as_ref().is_some_and(|r| r.failed()) {
            self.finish_recording();
        }
        if self.s.borrow().engine.as_ref().is_some_and(|e| e.fault().is_some()) && self.finish_recording() {
            self.tell("MicMaster", "The audio device stopped, so the recording was finished and saved.", true);
        }
        let retry = {
            let mut s = self.s.borrow_mut();
            if let Some(fault) = s.engine.as_ref().and_then(|e| e.fault()) {
                s.engine = None;
                s.problem = Some(fault);
                s.retry_at = Some(Instant::now() + RETRY);
            }
            s.want_running && s.engine.is_none() && s.retry_at.is_some_and(|t| Instant::now() >= t)
        };
        if retry {
            self.start(false);
        }
        self.poll_updates();
        self.update_tip();
        self.update_status(false);
    }

    fn update_status(&self, force: bool) {
        if (self.c.status_box.focus() || !self.c.window.visible()) && !force {
            return;
        }
        let s = self.s.borrow();
        let m = &s.meters;
        let state = match (&s.engine, s.want_running, &s.problem) {
            (Some(e), _, _) => format!("Running: {}.", e.description),
            (None, true, Some(p)) => format!("Problem: {p}. Retrying every 3 seconds."),
            (None, true, None) => "Starting.".to_string(),
            (None, false, _) => "Stopped. Press Start processing to begin.".to_string(),
        };
        let bypass = if s.bypass.load(Ordering::Relaxed) { " Bypass is on: the raw microphone is being sent." } else { "" };
        let preset = if s.cfg.preset.is_empty() { "custom settings".to_string() } else { s.cfg.preset.clone() };
        let mut text = format!("{state}{bypass}\r\nPreset: {preset}.{}\r\n{}", self.recording_text(&s), self.update_text());
        if s.engine.is_some() {
            let tone_text = format!(
                "{}{}{}",
                tone_report(m, s.cfg.auto_tone.enabled),
                mix_report(m, &s.cfg),
                tune_report(m, s.cfg.fx.autotune.enabled || s.cfg.fx.note_tune.enabled)
            );
            text.push_str(&format!(
                "\r\nInput level {:.0} dB, output level {:.0} dB.\r\nVoice detected: {} ({:.0} percent). Gate {}. Breath and mouth noise reducer {}. Background noise reduced by {:.1} dB. {}\r\n{}\r\nReductions: pop filter {:.1} dB, dynamic EQ {:.1} dB, peak compressor {:.1} dB, opto compressor {:.1} dB, multiband {:.1} dB, mastering multiband {:.1} dB, background noise guard {:.1} dB, limiter {:.1} dB, de-esser {:.1} dB, clipper {:.1} dB. Leveler gain {:+.1} dB, auto master gain {:+.1} dB.\r\nBuffer {:.0} ms. Audio glitches since start: {}.",
                m.input_db.get().max(-99.0),
                m.output_db.get().max(-99.0),
                if m.vad.get() > 0.5 { "yes" } else { "no" },
                m.vad.get() * 100.0,
                if m.gate_open.get() > 0.5 { "open" } else { "closed" },
                if m.breath.get() > 0.5 { "reducing a sound" } else { "idle" },
                m.noise_reduction_db.get(),
                hum_report(m.hum_hz.get(), m.room_t60.get()),
                tone_text,
                m.pop_gr.get(),
                m.dynamic_eq_gr.get(),
                m.compressor_gr.get(),
                m.opto_gr.get(),
                m.multiband_gr.get(),
                m.master_gr.get(),
                m.guard_gr.get(),
                m.limiter_gr.get(),
                m.deess_gr.get(),
                m.clip_gr.get(),
                m.leveler_db.get(),
                m.master_gain_db.get(),
                m.buffer_ms.get(),
                m.xruns.load(Ordering::Relaxed),
            ));
        }
        drop(s);
        if self.c.status_box.text() != text {
            self.c.status_box.set_text(&text);
        }
    }

    fn split_titles(&self) -> (Vec<String>, Vec<String>) {
        let s = self.s.borrow();
        let start = s.sections.iter().position(|sec| sec.fx).unwrap_or(s.sections.len());
        self.fx_start.set(start);
        let mut main: Vec<String> = s.sections.iter().map(|sec| sec.title(&s.cfg)).collect();
        let fx = main.split_off(start);
        (main, fx)
    }

    fn fill_effects(&self, select: usize) {
        let (main, fx) = self.split_titles();
        let start = main.len();
        let in_fx = select >= start && !fx.is_empty();
        let main_selection = if in_fx { self.c.effect_combo.selection().unwrap_or(0) } else { select };
        let fx_selection = if in_fx { select - start } else { self.c.fx_combo.selection().unwrap_or(0) };
        let main_selection = main_selection.min(main.len().saturating_sub(1));
        let fx_selection = fx_selection.min(fx.len().saturating_sub(1));
        self.c.effect_combo.set_collection(main);
        self.c.effect_combo.set_selection(Some(main_selection));
        self.c.fx_combo.set_collection(fx);
        self.c.fx_combo.set_selection(Some(fx_selection));
        self.fx_active.set(in_fx);
        self.show_section();
    }

    fn current_section(&self) -> usize {
        if self.fx_active.get() {
            self.fx_start.get() + self.c.fx_combo.selection().unwrap_or(0)
        } else {
            self.c.effect_combo.selection().unwrap_or(0)
        }
    }

    fn show_section(&self) {
        let idx = self.current_section();
        let s = self.s.borrow();
        let Some(sec) = s.sections.get(idx) else {
            return;
        };
        match sec.is_enabled(&s.cfg) {
            Some(on) => {
                self.c.enabled_chk.set_enabled(true);
                self.c.enabled_chk.set_text("Effect e&nabled");
                self.c.enabled_chk.set_check_state(if on { nwg::CheckBoxState::Checked } else { nwg::CheckBoxState::Unchecked });
            }
            None => {
                self.c.enabled_chk.set_check_state(nwg::CheckBoxState::Checked);
                self.c.enabled_chk.set_text("Always on (general settings)");
                self.c.enabled_chk.set_enabled(false);
            }
        }
        let items: Vec<String> = if sec.params.is_empty() {
            vec!["This effect has no adjustable settings. Use the Effect enabled check box to turn it on or off.".to_string()]
        } else {
            sec.params.iter().map(|p| p.list_text(&s.cfg)).collect()
        };
        drop(s);
        self.c.settings_list.set_collection(items);
        self.c.settings_list.set_selection(Some(0));
        self.show_value();
    }

    fn show_value(&self) {
        let c = &self.c;
        let s = self.s.borrow();
        let param = s.sections.get(self.current_section()).and_then(|sec| c.settings_list.selection().and_then(|i| sec.params.get(i)));
        let mode = match param {
            Some(p) if p.is_switch() => {
                c.value_chk.set_text(&p.name);
                let on = p.choice_index(&s.cfg) == 1;
                c.value_chk.set_check_state(if on { nwg::CheckBoxState::Checked } else { nwg::CheckBoxState::Unchecked });
                ValueMode::Switch
            }
            Some(p) => match p.choices() {
                Some(options) => {
                    c.value_combo.set_collection(options.iter().map(|o| o.to_string()).collect());
                    c.value_combo.set_selection(Some(p.choice_index(&s.cfg).min(options.len() - 1)));
                    ValueMode::Choice
                }
                None => {
                    c.value_edit.set_text(&p.value_text(&s.cfg));
                    ValueMode::Number
                }
            },
            None => {
                c.value_edit.set_text("");
                ValueMode::Number
            }
        };
        drop(s);
        c.value_edit.set_visible(mode == ValueMode::Number);
        c.apply_btn.set_visible(mode == ValueMode::Number);
        c.value_chk.set_visible(mode == ValueMode::Switch);
        c.value_combo.set_visible(mode == ValueMode::Choice);
        c.value_label.set_text(match mode {
            ValueMode::Switch => "Turn the selected setting on or off (&value):",
            ValueMode::Choice => "Choose a &value for the selected setting:",
            ValueMode::Number => "New &value for the selected setting:",
        });
        enable_mnemonic(&c.value_label);
    }

    fn focus_value(&self) {
        let c = &self.c;
        if c.value_chk.visible() {
            c.value_chk.set_focus();
        } else if c.value_combo.visible() {
            c.value_combo.set_focus();
        } else {
            c.value_edit.set_focus();
            c.value_edit.set_selection(0..c.value_edit.len());
        }
    }

    fn selected_param(&self) -> Option<(usize, usize)> {
        let item = self.c.settings_list.selection()?;
        let sec = self.current_section();
        let s = self.s.borrow();
        s.sections.get(sec)?.params.get(item)?;
        Some((sec, item))
    }

    fn set_choice_value(&self, index: usize) {
        let Some((sec, item)) = self.selected_param() else {
            return;
        };
        let restart = {
            let mut s = self.s.borrow_mut();
            let State { sections, cfg, .. } = &mut *s;
            let p = &sections[sec].params[item];
            if p.choice_index(cfg) == index {
                return;
            }
            p.set_choice(cfg, index);
            p.needs_restart
        };
        self.refresh_lists();
        self.push_change(restart);
    }

    fn apply_switch(&self) {
        let on = self.c.value_chk.check_state() == nwg::CheckBoxState::Checked;
        self.set_choice_value(usize::from(on));
    }

    fn apply_choice(&self) {
        if let Some(index) = self.c.value_combo.selection() {
            self.set_choice_value(index);
        }
    }

    fn push_change(&self, needs_restart: bool) {
        self.save();
        let s = self.s.borrow();
        if needs_restart {
            let running = s.want_running;
            drop(s);
            if running {
                self.start(true);
            }
        } else if let Some(e) = &s.engine {
            e.update(&s.cfg);
        }
    }

    fn refresh_lists(&self) {
        let sec_idx = self.current_section();
        let item = self.c.settings_list.selection();
        let main_selection = self.c.effect_combo.selection();
        let fx_selection = self.c.fx_combo.selection();
        let (main, fx) = self.split_titles();
        self.c.effect_combo.set_collection(main);
        self.c.effect_combo.set_selection(main_selection);
        self.c.fx_combo.set_collection(fx);
        self.c.fx_combo.set_selection(fx_selection);
        let items: Vec<String> = {
            let s = self.s.borrow();
            match s.sections.get(sec_idx) {
                Some(sec) if !sec.params.is_empty() => sec.params.iter().map(|p| p.list_text(&s.cfg)).collect(),
                _ => return,
            }
        };
        self.c.settings_list.set_collection(items);
        self.c.settings_list.set_selection(item.or(Some(0)));
    }

    fn apply_value(&self) {
        let sec_idx = self.current_section();
        let Some(item) = self.c.settings_list.selection() else {
            self.error("Select a setting in the settings list first.");
            return;
        };
        let text = self.c.value_edit.text();
        let outcome = {
            let mut s = self.s.borrow_mut();
            let State { sections, cfg, .. } = &mut *s;
            match sections.get(sec_idx).and_then(|sec| sec.params.get(item)) {
                Some(p) => p.apply(cfg, &text).map(|_| (p.needs_restart, p.value_text(cfg))),
                None => return,
            }
        };
        match outcome {
            Ok((restart, value)) => {
                self.c.value_edit.set_text(&value);
                self.refresh_lists();
                self.push_change(restart);
                self.c.value_edit.set_selection(0..self.c.value_edit.len());
            }
            Err(msg) => {
                self.error(&msg);
                self.c.value_edit.set_focus();
            }
        }
    }

    fn toggle_effect(&self) {
        let on = self.c.enabled_chk.check_state() == nwg::CheckBoxState::Checked;
        {
            let mut s = self.s.borrow_mut();
            let State { sections, cfg, .. } = &mut *s;
            if let Some(sec) = sections.get(self.current_section()) {
                sec.set_enabled(cfg, on);
            }
        }
        self.refresh_lists();
        self.push_change(false);
    }

    fn reset_effect(&self) {
        let idx = self.current_section();
        {
            let mut s = self.s.borrow_mut();
            let State { sections, cfg, .. } = &mut *s;
            if let Some(sec) = sections.get(idx) {
                sec.reset(cfg);
            }
        }
        self.fill_effects(idx);
        self.push_change(idx == 0);
    }

    fn reset_all(&self) {
        let params = nwg::MessageParams {
            title: "MicMaster",
            content: "Reset every effect to its default settings? Your device choices are kept.",
            buttons: nwg::MessageButtons::YesNo,
            icons: nwg::MessageIcons::Question,
        };
        if nwg::modal_message(&self.c.window, &params) != nwg::MessageChoice::Yes {
            return;
        }
        {
            let mut s = self.s.borrow_mut();
            let fresh = Config {
                input_device: s.cfg.input_device.clone(),
                output_device: s.cfg.output_device.clone(),
                preset: presets::DEFAULT_PRESET.to_string(),
                ..Config::default()
            };
            s.sections = sections(&fresh);
            s.cfg = fresh;
        }
        self.fill_effects(0);
        self.refresh_presets();
        self.push_change(true);
    }
}
