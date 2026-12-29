use std::path::Path;
use winapi::shared::minwindef::{DWORD, FALSE, LPARAM, UINT, WPARAM};
use winapi::shared::windef::{HICON, HMENU, HWND};
use winapi::shared::winerror::{ERROR_ALREADY_EXISTS, ERROR_SUCCESS};
use winapi::um::errhandlingapi::GetLastError;
use winapi::um::handleapi::CloseHandle;
use winapi::um::shellapi::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETFOCUS, NIM_SETVERSION, NOTIFYICONDATAW,
    NOTIFYICON_VERSION_4,
};
use winapi::um::synchapi::CreateMutexW;
use winapi::um::winnt::HANDLE;
use winapi::um::winreg::{RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
use winapi::um::winuser::{
    AppendMenuW, CreateIcon, CreatePopupMenu, DestroyIcon, DestroyMenu, FindWindowW, PostMessageW, RegisterWindowMessageW, SendMessageW, SetForegroundWindow,
    SetMenuDefaultItem, TrackPopupMenuEx, ICON_BIG, ICON_SMALL, MF_CHECKED, MF_POPUP, MF_SEPARATOR, MF_STRING, TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP,
    WM_NULL, WM_SETICON,
};

pub const TRAY_MESSAGE: UINT = WM_APP + 1;
const TRAY_ID: UINT = 1;
const ICON_SIZE: usize = 32;
const MUTEX_NAME: &str = "Local\\MicMaster.SingleInstance";
const SHOW_MESSAGE: &str = "MicMaster.ShowWindow";
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "MicMaster";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn copy_wide(dst: &mut [u16], s: &str) {
    let src: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
    dst[..src.len()].copy_from_slice(&src);
    dst[src.len()] = 0;
}

pub fn show_message_id() -> UINT {
    let name = wide(SHOW_MESSAGE);
    unsafe { RegisterWindowMessageW(name.as_ptr()) }
}

pub fn taskbar_created_id() -> UINT {
    let name = wide("TaskbarCreated");
    unsafe { RegisterWindowMessageW(name.as_ptr()) }
}

pub struct InstanceGuard(HANDLE);

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub fn claim_single_instance(window_class: &str, window_title: &str) -> Option<InstanceGuard> {
    let name = wide(MUTEX_NAME);
    let handle = unsafe { CreateMutexW(std::ptr::null_mut(), FALSE, name.as_ptr()) };
    if handle.is_null() {
        return None;
    }
    if unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
        return Some(InstanceGuard(handle));
    }
    unsafe { CloseHandle(handle) };
    let class = wide(window_class);
    let title = wide(window_title);
    let existing = unsafe { FindWindowW(class.as_ptr(), title.as_ptr()) };
    if !existing.is_null() {
        unsafe { PostMessageW(existing, show_message_id(), 0, 0) };
    }
    None
}

fn paint_microphone() -> Vec<[u8; 4]> {
    let n = ICON_SIZE as f32;
    let body = [0x2f, 0x80, 0xed, 0xff];
    let stand = [0x1b, 0x4f, 0x9c, 0xff];
    let mut px = vec![[0u8; 4]; ICON_SIZE * ICON_SIZE];
    for y in 0..ICON_SIZE {
        for x in 0..ICON_SIZE {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let cx = n / 2.0;
            let capsule_y = fy.clamp(9.0, 14.0);
            let in_capsule = ((fx - cx).powi(2) + (fy - capsule_y).powi(2)).sqrt() <= 6.0 && (3.0..=20.0).contains(&fy);
            let r = ((fx - cx).powi(2) + (fy - 14.0).powi(2)).sqrt();
            let in_arc = fy >= 14.0 && (8.5..=10.5).contains(&r);
            let in_stem = (fx - cx).abs() <= 1.2 && (24.0..=28.0).contains(&fy);
            let in_base = (fx - cx).abs() <= 6.0 && (27.0..=29.5).contains(&fy);
            let color = if in_capsule {
                Some(body)
            } else if in_arc || in_stem || in_base {
                Some(stand)
            } else {
                None
            };
            if let Some([r, g, b, a]) = color {
                px[y * ICON_SIZE + x] = [b, g, r, a];
            }
        }
    }
    px
}

pub fn make_icon() -> HICON {
    let px = paint_microphone();
    let xor: Vec<u8> = px.iter().flatten().copied().collect();
    let and = [0u8; ICON_SIZE * ICON_SIZE / 8];
    unsafe { CreateIcon(std::ptr::null_mut(), ICON_SIZE as i32, ICON_SIZE as i32, 1, 32, and.as_ptr(), xor.as_ptr()) }
}

pub(crate) fn set_window_icon(hwnd: HWND, icon: HICON) {
    unsafe {
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL as WPARAM, icon as LPARAM);
        SendMessageW(hwnd, WM_SETICON, ICON_BIG as WPARAM, icon as LPARAM);
    }
}

pub struct Tray {
    hwnd: HWND,
    icon: HICON,
    added: bool,
}

impl Tray {
    pub fn new(hwnd: HWND) -> Self {
        Self { hwnd, icon: make_icon(), added: false }
    }

    pub fn icon(&self) -> HICON {
        self.icon
    }

    pub fn is_shown(&self) -> bool {
        self.added
    }

    fn data(&self) -> NOTIFYICONDATAW {
        let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as DWORD;
        d.hWnd = self.hwnd;
        d.uID = TRAY_ID;
        d
    }

    pub fn add(&mut self, tip: &str) -> bool {
        let mut d = self.data();
        d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        d.uCallbackMessage = TRAY_MESSAGE;
        d.hIcon = self.icon;
        copy_wide(&mut d.szTip, tip);
        self.added = unsafe { Shell_NotifyIconW(NIM_ADD, &mut d) } != 0;
        if self.added {
            let mut v = self.data();
            unsafe {
                *v.u.uVersion_mut() = NOTIFYICON_VERSION_4;
                Shell_NotifyIconW(NIM_SETVERSION, &mut v);
            }
        }
        self.added
    }

    pub fn set_tip(&self, tip: &str) {
        if !self.added {
            return;
        }
        let mut d = self.data();
        d.uFlags = NIF_TIP | NIF_SHOWTIP;
        copy_wide(&mut d.szTip, tip);
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &mut d) };
    }

    pub fn notify(&self, title: &str, text: &str) {
        if !self.added {
            return;
        }
        let mut d = self.data();
        d.uFlags = NIF_INFO;
        d.dwInfoFlags = NIIF_INFO;
        copy_wide(&mut d.szInfoTitle, title);
        copy_wide(&mut d.szInfo, text);
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &mut d) };
    }

    pub fn focus(&self) {
        if self.added {
            let mut d = self.data();
            unsafe { Shell_NotifyIconW(NIM_SETFOCUS, &mut d) };
        }
    }

    pub fn remove(&mut self) {
        if self.added {
            let mut d = self.data();
            unsafe { Shell_NotifyIconW(NIM_DELETE, &mut d) };
            self.added = false;
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.remove();
        unsafe { DestroyIcon(self.icon) };
    }
}

pub enum Entry {
    Item { id: u32, text: String, checked: bool },
    Separator,
    Submenu { text: String, entries: Vec<Entry> },
}

impl Entry {
    pub fn item(id: u32, text: &str) -> Self {
        Entry::Item { id, text: text.to_string(), checked: false }
    }

    pub fn check(id: u32, text: &str, checked: bool) -> Self {
        Entry::Item { id, text: text.to_string(), checked }
    }
}

fn build_menu(entries: &[Entry]) -> HMENU {
    let menu = unsafe { CreatePopupMenu() };
    for e in entries {
        match e {
            Entry::Item { id, text, checked } => {
                let t = wide(text);
                let flags = MF_STRING | if *checked { MF_CHECKED } else { 0 };
                unsafe { AppendMenuW(menu, flags, *id as usize, t.as_ptr()) };
            }
            Entry::Separator => unsafe {
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            },
            Entry::Submenu { text, entries } => {
                let sub = build_menu(entries);
                let t = wide(text);
                unsafe { AppendMenuW(menu, MF_STRING | MF_POPUP, sub as usize, t.as_ptr()) };
            }
        }
    }
    menu
}

pub(crate) fn popup(hwnd: HWND, entries: &[Entry], default_id: u32, x: i32, y: i32) -> Option<u32> {
    let menu = build_menu(entries);
    let chosen = unsafe {
        SetMenuDefaultItem(menu, default_id, FALSE as u32);
        SetForegroundWindow(hwnd);
        let id = TrackPopupMenuEx(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, x, y, hwnd, std::ptr::null_mut());
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        id
    };
    (chosen > 0).then_some(chosen as u32)
}

fn startup_command(config: &Path) -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\" --background --config \"{}\"", exe.display(), config.display()))
}

pub fn autostart_enabled() -> bool {
    let key = wide(RUN_KEY);
    let value = wide(RUN_VALUE);
    let mut size: DWORD = 0;
    let status = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), std::ptr::null_mut(), &mut size) };
    status == ERROR_SUCCESS as i32
}

pub fn set_autostart(enabled: bool, config: &Path) -> Result<(), String> {
    let key = wide(RUN_KEY);
    let value = wide(RUN_VALUE);
    let status = if enabled {
        let command = startup_command(config).ok_or("the program location could not be found")?;
        let data = wide(&command);
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), winapi::um::winnt::REG_SZ, data.as_ptr().cast(), (data.len() * 2) as DWORD) }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr()) }
    };
    if status == ERROR_SUCCESS as i32 {
        Ok(())
    } else {
        Err(format!("Windows refused the change (error {status})"))
    }
}
