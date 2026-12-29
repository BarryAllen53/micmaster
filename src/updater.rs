use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
const FEED: &str = "https://api.github.com/repos/BarryAllen53/micmaster/releases/latest";
const USER_AGENT: &str = concat!("MicMaster/", env!("CARGO_PKG_VERSION"), " updater");
const ZIP_ASSET: &str = "micmaster-windows-x64.zip";
const SETUP_ASSET: &str = "micmaster-setup.exe";
const EXE_NAME: &str = "micmaster.exe";
const OLD_EXE: &str = "micmaster.exe.old";
const UNINSTALLER: &str = "unins000.exe";
const STAGE_DIR: &str = "update";
const VERSION_FILE: &str = "version.txt";
const RESTART_FILE: &str = "restart.txt";
const PART_FILE: &str = "download.part";
const MAX_DOWNLOAD: u64 = 256 * 1024 * 1024;
const WAIT_MS: u32 = 30_000;

#[derive(Clone, PartialEq, Debug)]
pub enum Status {
    Idle,
    Checking,
    UpToDate,
    Downloading(String),
    Ready(String),
    Failed(String),
}

#[derive(Deserialize)]
pub struct Release {
    pub tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

pub struct Staged {
    pub version: String,
    file: PathBuf,
    setup: bool,
}

pub struct Updater {
    feed: String,
    dir: PathBuf,
    status: Arc<Mutex<Status>>,
    busy: Arc<AtomicBool>,
}

fn parse_version(text: &str) -> Option<Vec<u64>> {
    text.trim().trim_start_matches(['v', 'V']).split('.').map(|p| p.parse().ok()).collect()
}

pub fn newer(candidate: &str, current: &str) -> bool {
    matches!((parse_version(candidate), parse_version(current)), (Some(a), Some(b)) if a > b)
}

pub fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

pub fn installed(dir: &Path) -> bool {
    dir.join(UNINSTALLER).is_file()
}

pub fn staged(dir: &Path) -> Option<Staged> {
    let stage = dir.join(STAGE_DIR);
    let version = fs::read_to_string(stage.join(VERSION_FILE)).ok()?.trim().to_string();
    if !newer(&version, CURRENT) {
        return None;
    }
    let setup = installed(dir);
    let file = stage.join(if setup { SETUP_ASSET } else { EXE_NAME });
    file.is_file().then_some(Staged { version, file, setup })
}

pub fn cleanup(dir: &Path) {
    let _ = fs::remove_file(dir.join(OLD_EXE));
    if staged(dir).is_none() {
        let _ = fs::remove_dir_all(dir.join(STAGE_DIR));
    }
}

pub fn restart_args(args: &[String], config: &Path, background: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--config" | "--after-update" => i += 2,
            "--background" => i += 1,
            other => {
                out.push(other.to_string());
                i += 1;
            }
        }
    }
    out.push("--config".to_string());
    out.push(config.display().to_string());
    if background {
        out.push("--background".to_string());
    }
    out
}

pub fn wait_for(pid: u32) {
    use winapi::um::handleapi::CloseHandle;
    use winapi::um::processthreadsapi::OpenProcess;
    use winapi::um::synchapi::WaitForSingleObject;
    use winapi::um::winnt::SYNCHRONIZE;
    unsafe {
        let handle = OpenProcess(SYNCHRONIZE, 0, pid);
        if !handle.is_null() {
            WaitForSingleObject(handle, WAIT_MS);
            CloseHandle(handle);
        }
    }
}

pub fn resume(dir: &Path, pid: u32) -> Option<Vec<String>> {
    wait_for(pid);
    let stage = dir.join(STAGE_DIR);
    let args = fs::read_to_string(stage.join(RESTART_FILE)).ok().map(|t| t.lines().filter(|l| !l.is_empty()).map(String::from).collect());
    let _ = fs::remove_file(dir.join(OLD_EXE));
    if fs::remove_dir_all(&stage).is_err() {
        std::thread::spawn(move || {
            for _ in 0..120 {
                std::thread::sleep(Duration::from_secs(1));
                if fs::remove_dir_all(&stage).is_ok() || !stage.exists() {
                    break;
                }
            }
        });
    }
    args
}

pub fn install(staged: &Staged, args: &[String]) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("The program location could not be found: {e}"))?;
    let dir = exe.parent().ok_or("The program folder could not be found.")?;
    let stage = dir.join(STAGE_DIR);
    fs::write(stage.join(RESTART_FILE), args.join("\n")).map_err(|e| format!("Could not prepare the restart: {e}"))?;
    let _ = fs::remove_file(stage.join(VERSION_FILE));
    let pid = std::process::id().to_string();
    if staged.setup {
        return Command::new(&staged.file)
            .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/NOCANCEL"])
            .arg(format!("/WAITPID={pid}"))
            .spawn()
            .map(drop)
            .map_err(|e| format!("Could not start the installer: {e}"));
    }
    let old = dir.join(OLD_EXE);
    let _ = fs::remove_file(&old);
    fs::rename(&exe, &old).map_err(|e| format!("Could not move the running program aside: {e}"))?;
    if let Err(e) = fs::rename(&staged.file, &exe) {
        let _ = fs::rename(&old, &exe);
        return Err(format!("Could not put the new version in place: {e}"));
    }
    match Command::new(&exe).arg("--after-update").arg(&pid).spawn() {
        Ok(_) => Ok(()),
        Err(e) => {
            let _ = fs::rename(&exe, &staged.file);
            let _ = fs::rename(&old, &exe);
            Err(format!("Could not start the new version: {e}"))
        }
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(20))).timeout_global(Some(Duration::from_secs(600))).build().into()
}

fn fetch(agent: &ureq::Agent, url: &str, accept: &str) -> Result<Vec<u8>, String> {
    let mut response = agent.get(url).header("User-Agent", USER_AGENT).header("Accept", accept).call().map_err(|e| format!("Could not reach the update server: {e}"))?;
    response.body_mut().with_config().limit(MAX_DOWNLOAD).read_to_vec().map_err(|e| format!("The download did not finish: {e}"))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn verify(data: &[u8], sums: &[u8]) -> Result<(), String> {
    let text = String::from_utf8_lossy(sums);
    let expected = text.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
    if expected.len() == 64 && expected == hex(&Sha256::digest(data)) {
        Ok(())
    } else {
        Err("The download is damaged: its checksum does not match the release.".to_string())
    }
}

pub fn extract(data: &[u8]) -> Result<Vec<u8>, String> {
    let damaged = |e: zip::result::ZipError| format!("The downloaded archive could not be opened: {e}");
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).map_err(damaged)?;
    let file = archive.by_name(EXE_NAME).map_err(damaged)?;
    let mut out = Vec::new();
    file.take(MAX_DOWNLOAD + 1).read_to_end(&mut out).map_err(|e| format!("The downloaded archive could not be read: {e}"))?;
    if out.len() as u64 > MAX_DOWNLOAD {
        return Err("The downloaded archive is far larger than a real update.".to_string());
    }
    if out.starts_with(b"MZ") {
        Ok(out)
    } else {
        Err("The downloaded archive does not contain a valid program.".to_string())
    }
}

fn set(status: &Mutex<Status>, value: Status) {
    if let Ok(mut s) = status.lock() {
        *s = value;
    }
}

fn download_latest(feed: &str, dir: &Path, status: &Mutex<Status>) -> Result<Option<String>, String> {
    let agent = agent();
    let release: Release =
        serde_json::from_slice(&fetch(&agent, feed, "application/vnd.github+json")?).map_err(|e| format!("The update server sent an unexpected answer: {e}"))?;
    let version = release.tag_name.trim().trim_start_matches(['v', 'V']).to_string();
    if !newer(&version, CURRENT) {
        return Ok(None);
    }
    if staged(dir).is_some_and(|s| s.version == version) {
        return Ok(Some(version));
    }
    set(status, Status::Downloading(version.clone()));
    let setup = installed(dir);
    let name = if setup { SETUP_ASSET } else { ZIP_ASSET };
    let url =
        |n: &str| release.assets.iter().find(|a| a.name == n).map(|a| a.browser_download_url.clone()).ok_or_else(|| format!("Version {version} has no {n} download."));
    let data = fetch(&agent, &url(name)?, "application/octet-stream")?;
    let sums = fetch(&agent, &url(&format!("{name}.sha256"))?, "application/octet-stream")?;
    verify(&data, &sums)?;
    let payload = if setup { data } else { extract(&data)? };
    let stage = dir.join(STAGE_DIR);
    let saved = |e: std::io::Error| format!("Could not save the update in the MicMaster folder: {e}");
    let _ = fs::remove_dir_all(&stage);
    fs::create_dir_all(&stage).map_err(saved)?;
    let part = stage.join(PART_FILE);
    fs::write(&part, &payload).map_err(saved)?;
    fs::rename(&part, stage.join(if setup { SETUP_ASSET } else { EXE_NAME })).map_err(saved)?;
    fs::write(stage.join(VERSION_FILE), &version).map_err(saved)?;
    Ok(Some(version))
}

impl Updater {
    pub fn new(feed: Option<String>) -> Option<Self> {
        Some(Self { feed: feed.unwrap_or_else(|| FEED.to_string()), dir: exe_dir()?, status: Arc::new(Mutex::new(Status::Idle)), busy: Arc::new(AtomicBool::new(false)) })
    }

    pub fn status(&self) -> Status {
        self.status.lock().map(|s| s.clone()).unwrap_or(Status::Idle)
    }

    pub fn staged(&self) -> Option<Staged> {
        staged(&self.dir)
    }

    pub fn check(&self) {
        if (matches!(self.status(), Status::Ready(_)) && self.staged().is_some()) || self.busy.swap(true, Ordering::SeqCst) {
            return;
        }
        set(&self.status, Status::Checking);
        let (feed, dir, status, busy) = (self.feed.clone(), self.dir.clone(), self.status.clone(), self.busy.clone());
        std::thread::spawn(move || {
            let result = match download_latest(&feed, &dir, &status) {
                Ok(Some(version)) => Status::Ready(version),
                Ok(None) => Status::UpToDate,
                Err(e) => Status::Failed(e),
            };
            set(&status, result);
            busy.store(false, Ordering::SeqCst);
        });
    }
}
