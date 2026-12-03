#![windows_subsystem = "windows"]
//! Replacement taskbar: weather + Claude widgets, pinned and open apps, Start, clock.
mod data;
mod gfx;
mod net;
mod bar;
mod pop;
mod theme;
mod extra;
mod tray;
mod mods;
mod launcher;
mod media;
mod monitor;
mod audio;
mod widgets;
mod panels;
mod desks;
mod bt;
mod parts;
mod wlan;
mod apps;
mod geo;
mod prof;
mod clip;
mod more;
mod sbar;

use bar::*;
use data::*;
use pop::*;
use theme::*;
use gfx::{hex, Align, Canvas, Fonts};
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering::Relaxed};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tiny_skia::{IntSize, Pixmap};
use windows::core::{w, Interface, BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::AF_UNSPEC;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GetLocalTime, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Weather widget width: computed when drawing from the city and the sky (f32 bits).
pub static W_WEATHER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub fn weather_w() -> f32 {
    let v = f32::from_bits(W_WEATHER.load(Relaxed));
    if v > 0.0 { v } else { 178.0 }
}
/// Claude widget width: computed when drawing from the percentages and durations.
pub static W_CLAUDE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub fn claude_w() -> f32 {
    let v = f32::from_bits(W_CLAUDE.load(Relaxed));
    if v > 0.0 { v } else { 218.0 }
}
const WM_DATA: u32 = WM_APP + 1;
const WM_APPBAR: u32 = WM_APP + 2;
/// a desktop switch has just finished: on-screen marker
pub const WM_DESK: u32 = WM_APP + 9;
/// direct switch to a desktop (on the main thread, which may take the foreground)
pub const WM_DESK_JUMP: u32 = WM_APP + 11;
/// low battery of a Bluetooth device
pub const WM_BT_LOW: u32 = WM_APP + 10;
const T_KEEP: usize = 1;
const T_DRAW: usize = 2;
const T_TASKS: usize = 3;
const T_FS: usize = 4;
const T_SOON: usize = 5;
const T_HOVER: usize = 6;
const T_UNHOVER: usize = 7;
const T_MODS: usize = 8;
const T_ANIM: usize = 9;
const T_TOAST: usize = 10;
const DASH_URL: &str = "http://localhost:8080";

// ---------- state ----------
pub struct Shared {
    pub weather: Option<Weather>,
    pub quota: Option<Quota>,
    pub usage: Option<Usage>,
    pub rate: f64,
}
pub static SHARED: Mutex<Shared> = Mutex::new(Shared { weather: None, quota: None, usage: None, rate: 0.0 });
pub static CPU_HIST: Mutex<Vec<f32>> = Mutex::new(Vec::new());

pub const NZ: usize = 5;

impl Cfg {
    /// Islands: 0 left, 1 center, 2 right, 3 between left and center, 4 between center and right.
    pub fn zones(&self) -> [Vec<String>; NZ] {
        [self.left.clone(), self.center.clone(), self.right.clone(), self.midl.clone(), self.midr.clone()]
    }
    pub fn set_zones(&mut self, z: [Vec<String>; NZ]) {
        let [a, b, c, d, e] = z;
        self.left = a;
        self.center = b;
        self.right = c;
        self.midl = d;
        self.midr = e;
    }
    pub fn zone(&self, z: usize) -> &Vec<String> {
        match z {
            0 => &self.left,
            1 => &self.center,
            3 => &self.midl,
            4 => &self.midr,
            _ => &self.right,
        }
    }
    pub fn all_items(&self) -> impl Iterator<Item = &String> {
        self.left.iter().chain(self.center.iter()).chain(self.right.iter()).chain(self.midl.iter()).chain(self.midr.iter())
    }
}

/// Widgets shown somewhere: main bar and bars of other screens (measurements to run).
pub(crate) fn live_items() -> Vec<String> {
    let scr = sbar::active(); // before taking CFG (active() takes it too)
    let c = CFG.lock().unwrap();
    let mut v: Vec<String> = c.all_items().cloned().collect();
    if scr {
        v.extend(c.screen.iter().chain(c.screen_l.iter()).chain(c.screen_r.iter()).cloned());
    }
    v
}

pub(crate) struct Cfg {
    lat: Option<f64>,
    lon: Option<f64>,
    city: String,
    pins: Option<Vec<String>>,
    replace: bool,
    left: Vec<String>,
    center: Vec<String>,
    right: Vec<String>,
    midl: Vec<String>, // optional island between left and center
    midr: Vec<String>, // optional island between center and right
    theme: usize,
    accent: Option<usize>,
    style: u8,       // 0 islands, 1 floating bar, 2 full band
    top: bool,       // bar at the top of the screen
    opacity: f32,    // background opacity (0.2 - 1)
    blur: bool,      // acrylic blur behind the bar and panels
    corners: u8,     // 0 rounded, 1 small, 2 square
    seconds: bool,   // seconds in the clock
    per_mon: bool,   // one bar per screen, each with the apps of its screen
    screen: Vec<String>, // content of the other screens' bars (center)
    screen_l: Vec<String>, // left island of the other screens
    screen_r: Vec<String>, // right island of the other screens
    labels: bool,    // window titles next to the icons
    previews: bool,  // window previews on hover
    tray_hidden: Vec<String>,
    tray_order: Vec<String>, // chosen order of the notification icons
    desk_names: Vec<String>, // names of the 9 desktops (cells of the 3x3 grid)
    desk_center: Option<usize>, // Windows desktop placed in the center of the grid
    desk_keys: bool,            // Ctrl+Win+arrows move in the grid (instead of Windows)
    opts: Vec<(String, Vec<String>)>, // shown elements of the composite widgets
    hotkey: bool,    // Alt+Space / Alt+F2: launcher
}
static CFG: Mutex<Cfg> = Mutex::new(Cfg {
    lat: None, lon: None, city: String::new(), pins: None, replace: false, left: Vec::new(), center: Vec::new(), right: Vec::new(), midl: Vec::new(), midr: Vec::new(),
    theme: 0, accent: None, style: 0, top: false, opacity: 0.62, blur: true, corners: 0, seconds: false, labels: false, previews: true, tray_hidden: Vec::new(), tray_order: Vec::new(), desk_names: Vec::new(), desk_center: None, desk_keys: true, opts: Vec::new(), hotkey: true, per_mon: true, screen: Vec::new(), screen_l: Vec::new(), screen_r: Vec::new(),
});

/// Bar at the top of the screen? (always at the top if the Windows taskbar stays visible)
pub fn at_top() -> bool {
    let c = CFG.lock().unwrap();
    c.top || !c.replace
}
#[derive(Clone, Copy)]
pub struct SysSnap {
    pub cpu: f32,
    pub ram: f32,
    pub bat: Option<(u8, bool)>,
}
static SYS: Mutex<SysSnap> = Mutex::new(SysSnap { cpu: 0.0, ram: 0.0, bat: None });
pub static NETNAME: Mutex<String> = Mutex::new(String::new());
static NET: Mutex<(u8, u8)> = Mutex::new((0, 0)); // (0 none / 1 cable / 2 wifi, signal %)
static VOL: Mutex<(f32, bool)> = Mutex::new((0.0, false));
fn default_layout(c: &mut Cfg) {
    let v = |a: &[&str]| a.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    c.left = v(&["weather", "claude", "media"]);
    c.center = v(&["start", "tasks"]);
    c.right = v(&["tray", "network", "volume", "netspeed", "sys", "battery", "clock", "showdesk"]);
}
static FONTS: OnceLock<Fonts> = OnceLock::new();
static HBAR: AtomicIsize = AtomicIsize::new(0);
static HIDDEN: AtomicBool = AtomicBool::new(false);
static FS_OFF: AtomicI32 = AtomicI32::new(0);
static REGISTERED: AtomicBool = AtomicBool::new(false);
static PREV_TB_STATE: AtomicIsize = AtomicIsize::new(0);
static MSG_TASKBAR: AtomicI32 = AtomicI32::new(0);
static TX_WEATHER: Mutex<Option<mpsc::Sender<()>>> = Mutex::new(None);
static TX_CLAUDE: Mutex<Option<mpsc::Sender<()>>> = Mutex::new(None);

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Start,
    Item(usize),
    Weather,
    Claude,
    Network,
    Volume,
    Sys,
    Battery,
    Clock,
    Tray(usize),
    Mod(&'static str),
}
fn module_id(a: Act) -> &'static str {
    match a {
        Act::Start => "start",
        Act::Item(_) => "tasks",
        Act::Weather => "weather",
        Act::Claude => "claude",
        Act::Network => "network",
        Act::Volume => "volume",
        Act::Sys => "sys",
        Act::Battery => "battery",
        Act::Clock => "clock",
        Act::Tray(_) => "tray",
        Act::Mod(id) => id,
    }
}
#[derive(Clone, Copy)]
pub struct Rect4 {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
#[derive(Clone)]
struct Item {
    key: String,
    label: String,
    pin: Option<usize>, // index in the pins
    windows: Vec<isize>,
    icon: Option<Arc<Pixmap>>,
    active: bool,
}
struct Pin {
    path: String, // shortcut to launch
    exe: String,  // target program (lowercase), to recognize open windows
    name: String,
}
struct Ui {
    items: Vec<Item>,
    pins: Vec<Pin>,
    icons: Vec<(String, Option<Arc<Pixmap>>)>,
    rects: Vec<(Rect4, Act)>,
    hover: Option<Act>,
    #[allow(dead_code)]
    tracking: bool,
    #[allow(dead_code)]
    clock: String,
    hover_slot: Option<(u8, usize)>,
    drag: Option<Drag>,
    lay: Layout,
    badges: Vec<(Rect4, u8, usize)>,
}
static UI: Mutex<Ui> = Mutex::new(Ui { items: Vec::new(), pins: Vec::new(), icons: Vec::new(), rects: Vec::new(), hover: None, tracking: false, clock: String::new(), hover_slot: None, drag: None, lay: Layout::EMPTY, badges: Vec::new() });

pub(crate) fn is_ours(h: HWND) -> bool {
    let v = h.0 as isize;
    v == HBAR.load(Relaxed) || ISLW.iter().any(|i| i.load(Relaxed) == v) || v == GHOST.load(Relaxed) || POPS.lock().unwrap().iter().any(|p| p.hwnd == v)
}

fn hbar() -> HWND {
    HWND(HBAR.load(Relaxed) as *mut c_void)
}

// ---------- configuration ----------
fn cfg_path() -> std::path::PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_default().join("bar.json")
}

fn load_cfg() {
    let mut c = CFG.lock().unwrap();
    let dir = cfg_path().parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let read = |n: &str| std::fs::read_to_string(dir.join(n)).ok().map(|s| s.trim_start_matches('\u{feff}').to_string()).and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
    if let Some(v) = read("bar.json") {
        c.lat = v["lat"].as_f64();
        c.lon = v["lon"].as_f64();
        c.city = v["city"].as_str().unwrap_or("").to_string();
        c.replace = v["replace"].as_bool().unwrap_or(false);
        c.per_mon = v["per_mon"].as_bool().unwrap_or(true);
        c.screen = v["screen"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()).unwrap_or_else(|| vec!["tasks".to_string()]);
        let list = |k: &str| v[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect::<Vec<_>>()).unwrap_or_default();
        c.screen_l = list("screen_l");
        c.screen_r = list("screen_r");
        let ver = v["ver"].as_i64().unwrap_or(1);
        let zone = |k: &str| v[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect::<Vec<_>>());
        c.left = zone("left").unwrap_or_default();
        c.center = zone("center").unwrap_or_default();
        c.right = zone("right").unwrap_or_default();
        c.midl = zone("midl").unwrap_or_default();
        c.midr = zone("midr").unwrap_or_default();
        let mids = v["mids"].as_u64().unwrap_or(0) as u8;
        bar::MIDS.store(mids | (!c.midl.is_empty()) as u8 | ((!c.midr.is_empty() as u8) << 1), Relaxed);
        if ver < 3 {
            c.left.clear();
            c.center.clear();
            c.right.clear();
        } else if ver < 4 && !c.all_items().any(|x| x == "tray") {
            // new: the notification area
            c.right.insert(0, "sep".to_string());
            c.right.insert(0, "tray".to_string());
        }
        if ver < 5 {
            // new: media player, network speed, “show desktop” corner
            let all: Vec<String> = c.all_items().cloned().collect();
            if !all.iter().any(|x| x == "media") {
                c.left.push("media".into());
            }
            if !all.iter().any(|x| x == "netspeed") {
                let i = c.right.iter().position(|x| x == "sys").unwrap_or(c.right.len().saturating_sub(1).min(2));
                c.right.insert(i, "netspeed".into());
            }
            if !all.iter().any(|x| x == "showdesk") {
                c.right.push("showdesk".into());
            }
        }
        c.pins = v["pins"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect());
        c.theme = v["theme"].as_u64().unwrap_or(0) as usize;
        c.accent = v["accent"].as_u64().map(|a| a as usize);
        c.style = v["style"].as_u64().unwrap_or(0) as u8;
        c.top = v["top"].as_bool().unwrap_or(false);
        c.opacity = v["opacity"].as_f64().unwrap_or(0.62) as f32;
        c.blur = v["blur"].as_bool().unwrap_or(true);
        c.corners = v["corners"].as_u64().unwrap_or(0) as u8;
        c.seconds = v["seconds"].as_bool().unwrap_or(false);
        c.labels = v["labels"].as_bool().unwrap_or(false);
        c.previews = v["previews"].as_bool().unwrap_or(true);
        c.hotkey = v["hotkey"].as_bool().unwrap_or(true);
        c.opts = v["opts"].as_object().map(|o| o.iter().map(|(k, a)| (k.clone(), a.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()).unwrap_or_default())).collect()).unwrap_or_default();
        c.desk_center = v["desk_center"].as_u64().map(|x| x as usize);
        c.desk_keys = v["desk_keys"].as_bool().unwrap_or(true);
        c.desk_names = v["desk_names"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()).unwrap_or_default();
        c.tray_order = v["tray_order"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()).unwrap_or_default();
        if ver < 6 {
            // fewer separators: spacing is enough
            if let Some(p) = c.right.iter().position(|x| x == "tray") {
                if c.right.get(p + 1).map(|x| x == "sep").unwrap_or(false) {
                    c.right.remove(p + 1);
                }
            }
        }
        parts::migrate(&mut c);
        c.tray_hidden = v["tray_hidden"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()).unwrap_or_default();
    } else if let Some(v) = read("weather.json") {
        c.lat = v["lat"].as_f64();
        c.lon = v["lon"].as_f64();
        c.city = v["city"].as_str().unwrap_or("").to_string();
    }
    if c.left.is_empty() && c.center.is_empty() && c.right.is_empty() {
        default_layout(&mut c);
    }
    set_theme(c.theme, c.accent);
}

pub(crate) fn save_cfg() {
    let c = CFG.lock().unwrap();
    let v = serde_json::json!({ "lat": c.lat, "lon": c.lon, "city": c.city, "ver": 8, "replace": c.replace, "pins": c.pins, "left": c.left, "center": c.center, "right": c.right, "midl": c.midl, "midr": c.midr, "mids": bar::MIDS.load(Relaxed), "per_mon": c.per_mon, "screen": c.screen, "screen_l": c.screen_l, "screen_r": c.screen_r,
        "theme": c.theme, "accent": c.accent, "style": c.style, "top": c.top, "opacity": c.opacity, "blur": c.blur, "corners": c.corners, "seconds": c.seconds,
        "labels": c.labels, "previews": c.previews, "hotkey": c.hotkey, "tray_hidden": c.tray_hidden, "tray_order": c.tray_order, "desk_names": c.desk_names, "desk_center": c.desk_center, "desk_keys": c.desk_keys,
        "opts": c.opts.iter().map(|(k, v)| (k.clone(), serde_json::json!(v))).collect::<serde_json::Map<String, serde_json::Value>>() });
    let _ = std::fs::write(cfg_path(), serde_json::to_string_pretty(&v).unwrap_or_default());
}

// ---------- icons ----------
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn hicon_to_pixmap(h: HICON) -> Option<Pixmap> {
    let mut ii = ICONINFO::default();
    GetIconInfo(h, &mut ii).ok()?;
    let mut bm = BITMAP::default();
    GetObjectW(ii.hbmColor.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut c_void));
    let (w, hh) = (bm.bmWidth, bm.bmHeight);
    let result = (|| {
        if w <= 0 || hh <= 0 {
            return None;
        }
        let hdc = GetDC(None);
        let mk = |bits: u16| BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -hh, biPlanes: 1, biBitCount: bits, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
        let mut col = vec![0u8; (w * hh * 4) as usize];
        let mut bi = mk(32);
        GetDIBits(hdc, ii.hbmColor, 0, hh as u32, Some(col.as_mut_ptr() as *mut c_void), &mut bi, DIB_RGB_COLORS);
        let has_alpha = col.chunks_exact(4).any(|p| p[3] != 0);
        if !has_alpha {
            // old icons without an alpha channel: transparency comes from the mask
            let mut mask = vec![0u8; (w * hh * 4) as usize];
            let mut bm2 = mk(32);
            GetDIBits(hdc, ii.hbmMask, 0, hh as u32, Some(mask.as_mut_ptr() as *mut c_void), &mut bm2, DIB_RGB_COLORS);
            for (p, m) in col.chunks_exact_mut(4).zip(mask.chunks_exact(4)) {
                p[3] = if m[0] == 0 { 255 } else { 0 };
            }
        }
        ReleaseDC(None, hdc);
        // BGRA -> premultiplied RGBA
        for p in col.chunks_exact_mut(4) {
            let a = p[3] as u32;
            let (b, g, r) = (p[0] as u32, p[1] as u32, p[2] as u32);
            p[0] = (r * a / 255) as u8;
            p[1] = (g * a / 255) as u8;
            p[2] = (b * a / 255) as u8;
        }
        Pixmap::from_vec(col, IntSize::from_wh(w as u32, hh as u32)?)
    })();
    let _ = DeleteObject(ii.hbmColor.into());
    let _ = DeleteObject(ii.hbmMask.into());
    result
}

pub(crate) unsafe fn file_icon(path: &str) -> Option<Pixmap> {
    let p = wide(path);
    let mut sfi = SHFILEINFOW::default();
    let r = SHGetFileInfoW(PCWSTR(p.as_ptr()), windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0), Some(&mut sfi), std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON);
    if r == 0 || sfi.hIcon.is_invalid() {
        return None;
    }
    let out = hicon_to_pixmap(sfi.hIcon);
    let _ = DestroyIcon(sfi.hIcon);
    out
}

pub(crate) unsafe fn window_icon(hwnd: HWND) -> Option<Pixmap> {
    for kind in [1usize, 2, 0] {
        let mut r = 0usize;
        if SendMessageTimeoutW(hwnd, WM_GETICON, WPARAM(kind), LPARAM(0), SMTO_ABORTIFHUNG, 60, Some(&mut r)).0 != 0 && r != 0 {
            if let Some(p) = hicon_to_pixmap(HICON(r as *mut c_void)) {
                return Some(p);
            }
        }
    }
    None
}

// ---------- open windows + pins ----------
unsafe fn exe_of(hwnd: HWND) -> String {
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
    let mut buf = [0u16; 520];
    let mut n = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
    let _ = CloseHandle(h);
    if ok {
        String::from_utf16_lossy(&buf[..n as usize]).to_lowercase()
    } else {
        String::new()
    }
}

unsafe extern "system" fn enum_cb(hwnd: HWND, lp: LPARAM) -> BOOL {
    let v = &mut *(lp.0 as *mut Vec<isize>);
    if is_ours(hwnd) || !IsWindowVisible(hwnd).as_bool() || GetWindowTextLengthW(hwnd) == 0 {
        return TRUE;
    }
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    let appw = ex & WS_EX_APPWINDOW.0 != 0;
    if ex & WS_EX_TOOLWINDOW.0 != 0 && !appw {
        return TRUE;
    }
    if let Ok(o) = GetWindow(hwnd, GW_OWNER) {
        if !o.0.is_null() && !appw {
            return TRUE;
        }
    }
    let mut cloaked = 0u32;
    let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut c_void, 4);
    if cloaked != 0 {
        return TRUE;
    }
    let mut cls = [0u16; 64];
    let n = GetClassNameW(hwnd, &mut cls) as usize;
    let cls = String::from_utf16_lossy(&cls[..n]);
    if matches!(cls.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
        return TRUE;
    }
    v.push(hwnd.0 as isize);
    TRUE
}

fn load_pins_from_windows() -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(ad) = std::env::var("APPDATA") {
        let dir = std::path::Path::new(&ad).join("Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar");
        if let Ok(rd) = std::fs::read_dir(dir) {
            let mut v: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().map(|x| x.eq_ignore_ascii_case("lnk")).unwrap_or(false)).collect();
            v.sort();
            out = v.into_iter().map(|p| p.to_string_lossy().to_string()).collect();
        }
    }
    out
}

unsafe fn link_target(path: &str) -> String {
    let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else { return String::new() };
    let Ok(pf) = link.cast::<IPersistFile>() else { return String::new() };
    let p = wide(path);
    if pf.Load(PCWSTR(p.as_ptr()), STGM_READ).is_err() {
        return String::new();
    }
    let mut buf = [0u16; 520];
    let mut fd = WIN32_FIND_DATAW::default();
    if link.GetPath(&mut buf, &mut fd, 0).is_err() {
        return String::new();
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
    String::from_utf16_lossy(&buf[..n]).to_lowercase()
}

unsafe fn rebuild_pins() {
    let paths = CFG.lock().unwrap().pins.clone().unwrap_or_default();
    let mut ui = UI.lock().unwrap();
    ui.pins = paths
        .iter()
        .map(|p| {
            let name = std::path::Path::new(p).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let exe = if p.to_lowercase().ends_with(".lnk") { link_target(p) } else { p.to_lowercase() };
            Pin { path: p.clone(), exe, name }
        })
        .collect();
}

/// Rebuilds the button list (pins + open apps); returns true if something changed.
unsafe fn refresh_tasks() -> bool {
    let mut hs: Vec<isize> = Vec::new();
    let _ = EnumWindows(Some(enum_cb), LPARAM(&mut hs as *mut Vec<isize> as isize));
    let fg = GetForegroundWindow().0 as isize;
    // grouping by program (UWP windows stay separate)
    let mut groups: Vec<(String, String, Vec<isize>)> = Vec::new(); // (key, title, windows)
    for h in hs {
        let hw = HWND(h as *mut c_void);
        let exe = exe_of(hw);
        let mut t = [0u16; 256];
        let n = GetWindowTextW(hw, &mut t) as usize;
        let title = String::from_utf16_lossy(&t[..n]);
        let key = if exe.ends_with("applicationframehost.exe") || exe.is_empty() { format!("{}#{}", exe, h) } else { exe.clone() };
        if let Some(g) = groups.iter_mut().find(|g| g.0 == key) {
            g.2.push(h);
        } else {
            groups.push((key, title, vec![h]));
        }
    }
    let mut ui = UI.lock().unwrap();
    let mut items: Vec<Item> = Vec::new();
    let mut used = vec![false; groups.len()];
    for (pi, pin) in ui.pins.iter().enumerate() {
        let mut it = Item { key: format!("pin:{}", pin.path), label: pin.name.clone(), pin: Some(pi), windows: vec![], icon: None, active: false };
        if !pin.exe.is_empty() {
            if let Some(gi) = groups.iter().position(|g| g.0 == pin.exe) {
                used[gi] = true;
                it.windows = groups[gi].2.clone();
                it.label = groups[gi].1.clone();
            }
        }
        it.icon_key_set(&pin.path, &pin.exe);
        items.push(it);
    }
    for (gi, g) in groups.iter().enumerate() {
        if used[gi] {
            continue;
        }
        let mut it = Item { key: g.0.clone(), label: g.1.clone(), pin: None, windows: g.2.clone(), icon: None, active: false };
        it.icon_key_set("", g.0.split('#').next().unwrap_or(""));
        items.push(it);
    }
    // icons (cached per program)
    for it in items.iter_mut() {
        it.active = it.windows.iter().any(|w| *w == fg);
        let ik = it.key.split('#').next().unwrap_or("").to_string();
        let cache_key = if let Some(pi) = it.pin { format!("pin:{}", ui.pins[pi].path) } else { ik.clone() };
        if !ui.icons.iter().any(|(k, _)| *k == cache_key) {
            let mut ic: Option<Pixmap> = None;
            if let Some(pi) = it.pin {
                ic = file_icon(&ui.pins[pi].path);
            }
            if ic.is_none() {
                if ik.ends_with("applicationframehost.exe") || ik.is_empty() {
                    if let Some(w) = it.windows.first() {
                        ic = window_icon(HWND(*w as *mut c_void));
                    }
                } else {
                    ic = file_icon(&ik);
                }
            }
            if ic.is_none() {
                if let Some(w) = it.windows.first() {
                    ic = window_icon(HWND(*w as *mut c_void));
                }
            }
            ui.icons.push((cache_key.clone(), ic.map(Arc::new)));
        }
        it.icon = ui.icons.iter().find(|(k, _)| *k == cache_key).and_then(|(_, v)| v.clone());
    }
    // one bar per screen: the other screens get their apps, the main bar keeps
    // its own (and the pins)
    if sbar::active() {
        let all = items.clone();
        drop(ui);
        sbar::update(&all);
        ui = UI.lock().unwrap();
        items = items
            .into_iter()
            .filter_map(|mut it| {
                it.windows.retain(|w| sbar::on_main(*w));
                it.active = it.windows.iter().any(|w| *w == fg);
                if it.windows.is_empty() && it.pin.is_none() {
                    None
                } else {
                    Some(it)
                }
            })
            .collect();
    }
    let changed = items.len() != ui.items.len() || items.iter().zip(ui.items.iter()).any(|(a, b)| a.key != b.key || a.active != b.active || a.windows != b.windows || a.label != b.label);
    if changed {
        ui.items = items;
    }
    changed
}

impl Item {
    fn icon_key_set(&mut self, _path: &str, _exe: &str) {}
}

// ---------- drawing ----------
fn rd(v: f64) -> i32 {
    v.round() as i32
}

fn pill(_c: &mut Canvas, _w: f32, _h: f32) {}

/// Shared grid of the two-line info widgets (weather, Claude, system, speed).
pub const ROW1: f32 = 2.0;
pub const ROW2: f32 = 20.0;
pub const ROW_H: f32 = 18.0;

fn draw_weather(c: &mut Canvas, w: f32, h: f32, wx: Option<&Weather>, city: &str) {
    pill(c, w, h);
    let Some(x) = wx else {
        c.text_box("Weather…", 12.0, false, hex(muted()), 0.0, 0.0, w, h, Align::Center);
        return;
    };
    pop::wx_icon(c, 17.0, h / 2.0, 28.0, x.code, x.day);
    // column 1: temperature and sky, city below (abbreviated, capped width)
    let lx = 38.0;
    let ts = format!("{}°", rd(x.t));
    let tw = c.measure(&ts, 16.5, true);
    let desc = wx_desc(x.code);
    let city_s = city.replace("Saint-", "St-").replace("Sainte-", "Ste-");
    let c1 = (tw + 5.0 + c.measure(desc, 11.0, false)).max(c.measure(&city_s, 10.5, false)).clamp(60.0, 104.0);
    let col2 = lx + c1 + 10.0;
    // columns 2 and 3: each value centered above the one below
    let (tmin, tmax) = (format!("\u{2193}{}°", rd(x.min)), format!("\u{2191}{}°", rd(x.max)));
    let rain = format!("{}%", x.pop);
    let aqi = x.aqi.map(|a| format!("{}", rd(a)));
    let ca = c.measure(&tmin, 11.5, true).max(10.0 + c.measure(&rain, 11.5, true));
    let cb = c.measure(&tmax, 11.5, true).max(aqi.as_ref().map(|a| 9.0 + c.measure(a, 11.5, true)).unwrap_or(0.0));
    let want = col2 + ca + 10.0 + cb + 14.0; // the bold degree sign renders a little wider than measured
    if (want - w).abs() > 0.5 {
        W_WEATHER.store(want.to_bits(), Relaxed);
        DIRTY.store(true, Relaxed);
    }
    c.text_box(&ts, 16.5, true, hex(text()), lx, ROW1 - 1.0, tw + 2.0, ROW_H + 2.0, Align::Left);
    c.text_box(&c.fit(desc, 11.0, false, c1 - tw - 5.0), 11.0, false, hex(muted()), lx + tw + 5.0, ROW1 + 1.0, c1 - tw - 5.0, ROW_H, Align::Left);
    c.text_box(&c.fit(&city_s, 10.5, false, c1), 10.5, false, hex(muted()), lx, ROW2, c1, ROW_H, Align::Left);
    let (ax, bx) = (col2, col2 + ca + 10.0);
    // column A: min / rain
    c.text_box(&tmin, 11.5, true, hex("#4CC2FF"), ax, ROW1, ca, ROW_H, Align::Center);
    let rw = 10.0 + c.measure(&rain, 11.5, true);
    let rx = ax + (ca - rw) / 2.0;
    let (dx, dy) = (rx + 3.5, ROW2 + ROW_H / 2.0 + 1.5);
    c.circle(dx, dy, 3.3, hex("#5AA9E6"), 1.0);
    c.fill_poly(&[(dx - 3.1, dy - 1.0), (dx, dy - 7.5), (dx + 3.1, dy - 1.0)], hex("#5AA9E6"), 1.0);
    c.text_box(&rain, 11.5, true, hex("#5AA9E6"), rx + 10.0, ROW2, rw, ROW_H, Align::Left);
    // column B: max / air quality
    c.text_box(&tmax, 11.5, true, hex("#E8A07A"), bx, ROW1, cb, ROW_H, Align::Center);
    if let (Some(a), Some(at)) = (x.aqi, aqi.as_ref()) {
        let col = hex(aqi_color(a));
        let aw = 9.0 + c.measure(at, 11.5, true);
        let qx = bx + (cb - aw) / 2.0;
        c.circle(qx + 3.5, ROW2 + ROW_H / 2.0, 3.5, col, 1.0);
        c.text_box(at, 11.5, true, col, qx + 9.0, ROW2, aw, ROW_H, Align::Left);
    }
}

/// Small progress ring (quota, load…).
pub fn ring(c: &mut Canvas, cx: f32, cy: f32, r: f32, pct: f64, col: &str) {
    c.polyline(&pop::arc_n(cx, cy, r, 0.0, 360.0), hex(ov()), 0.14, 2.2);
    let f = (pct / 100.0).clamp(0.0, 1.0) as f32;
    if f > 0.005 {
        c.polyline(&pop::arc_n(cx, cy, r, -90.0, -90.0 + 360.0 * f), hex(col), 1.0, 2.2);
    }
}

fn draw_claude(c: &mut Canvas, w: f32, h: f32, q: Option<&Quota>) {
    pill(c, w, h);
    // columns: name | session (5 h) | week, each as wide as its longest content
    let cell_w = |c: &Canvas, v: &Option<(f64, i64)>| match v {
        Some((pct, reset)) => 14.0 + c.measure(&format!("{}%", rd(*pct)), 11.5, true) + 5.0 + c.measure(&reset_short(*reset), 10.5, false),
        None => 24.0,
    };
    let mut cols = [0f32; 2];
    let mut any = false;
    if let Some(q) = q {
        for p in [&q.perso, &q.backup] {
            if p.error.is_empty() && (p.session.is_some() || p.week.is_some()) {
                any = true;
                cols[0] = cols[0].max(cell_w(c, &p.session));
                cols[1] = cols[1].max(cell_w(c, &p.week));
            }
        }
    }
    let sx = 9.0 + c.measure("Backup", 11.5, true) + 9.0;
    let wx = sx + cols[0] + 12.0;
    let want = if any { wx + cols[1] + 10.0 } else { sx + c.measure("not connected", 10.5, false) + 12.0 };
    if (want - w).abs() > 0.5 {
        W_CLAUDE.store(want.to_bits(), Relaxed);
        DIRTY.store(true, Relaxed);
    }
    for (i, name) in ["Perso", "Backup"].iter().enumerate() {
        let ry = if i == 0 { ROW1 } else { ROW2 };
        let p = q.map(|q| if i == 0 { &q.perso } else { &q.backup });
        let active = q.map(|q| q.active.eq_ignore_ascii_case(name)).unwrap_or(false);
        if active {
            c.circle(2.0, ry + ROW_H / 2.0, 2.0, hex(accent()), 1.0);
        }
        c.text_box(name, 11.5, true, hex(if active { accent() } else { text() }), 9.0, ry, sx - 9.0, ROW_H, Align::Left);
        match p {
            Some(p) if p.error.is_empty() && (p.session.is_some() || p.week.is_some()) => {
                for (k, v) in [p.session, p.week].iter().enumerate() {
                    let x0 = if k == 0 { sx } else { wx };
                    let end = if k == 0 { wx - 4.0 } else { w };
                    match v {
                        Some((pct, reset)) => {
                            ring(c, x0 + 5.5, ry + ROW_H / 2.0, 5.0, *pct, pct_color(*pct));
                            let ps = format!("{}%", rd(*pct));
                            let pw = c.measure(&ps, 11.5, true);
                            c.text_box(&ps, 11.5, true, hex(pct_color(*pct)), x0 + 14.0, ry, pw + 2.0, ROW_H, Align::Left);
                            c.text_box(&reset_short(*reset), 10.5, false, hex(muted()), x0 + 14.0 + pw + 5.0, ry, end - (x0 + 14.0 + pw + 5.0), ROW_H, Align::Left);
                        }
                        None => c.text_box("—", 11.5, true, hex(muted()), x0 + 14.0, ry, 30.0, ROW_H, Align::Left),
                    }
                }
            }
            _ => {
                let msg = if q.is_some() { "not connected" } else { "…" };
                c.text_box(msg, 10.5, false, hex(dim()), sx, ry, w - sx, ROW_H, Align::Left);
            }
        }
    }
}

unsafe fn screen_w() -> f32 {
    let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(mon, &mut mi);
    (mi.rcMonitor.right - mi.rcMonitor.left) as f32
}

fn clock_text() -> (String, String) {
    let t = unsafe { GetLocalTime() };
    let secs = CFG.lock().unwrap().seconds;
    let tm = if secs { format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond) } else { format!("{:02}:{:02}", t.wHour, t.wMinute) };
    (tm, format!("{:02}/{:02}/{}", t.wDay, t.wMonth, t.wYear))
}

fn arc_pts(cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Vec<(f32, f32)> {
    let n = 12;
    (0..=n).map(|i| { let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians(); (cx + r * a.cos(), cy + r * a.sin()) }).collect()
}

fn icon_wifi(c: &mut Canvas, cx: f32, cy: f32, signal: u8, ok: bool) {
    let col = hex(text());
    let base = cy + 6.5;
    let lit = if !ok { 0 } else if signal >= 75 { 3 } else if signal >= 50 { 2 } else if signal >= 25 { 1 } else { 1 };
    c.circle(cx, base, 1.7, col, if ok { 1.0 } else { 0.35 });
    for (i, r) in [5.0f32, 9.0, 13.0].iter().enumerate() {
        c.polyline(&arc_pts(cx, base, *r, -135.0, -45.0), col, if i < lit { 1.0 } else { 0.28 }, 2.0);
    }
    if !ok {
        c.line(cx - 8.0, cy - 8.0, cx + 8.0, cy + 8.0, hex("#FF5050"), 1.0, 2.0);
    }
}

fn icon_ethernet(c: &mut Canvas, cx: f32, cy: f32) {
    let col = hex(text());
    c.stroke_rrect(cx - 8.0, cy - 8.0, 16.0, 11.0, 2.0, col, 1.0, 1.8);
    c.line(cx, cy + 3.0, cx, cy + 7.0, col, 1.0, 1.8);
    c.line(cx - 6.0, cy + 8.0, cx + 6.0, cy + 8.0, col, 1.0, 1.8);
}

fn icon_volume(c: &mut Canvas, cx: f32, cy: f32, vol: f32, muted: bool) {
    let col = hex(text());
    let x = cx - 3.0;
    c.fill_poly(&[(x - 7.0, cy - 3.5), (x - 3.0, cy - 3.5), (x + 2.0, cy - 8.0), (x + 2.0, cy + 8.0), (x - 3.0, cy + 3.5), (x - 7.0, cy + 3.5)], col, 1.0);
    if muted || vol < 0.005 {
        c.line(x + 6.0, cy - 4.0, x + 13.0, cy + 4.0, hex("#FF5050"), 1.0, 1.8);
        c.line(x + 13.0, cy - 4.0, x + 6.0, cy + 4.0, hex("#FF5050"), 1.0, 1.8);
    } else {
        c.polyline(&arc_pts(x + 2.0, cy, 6.0, -50.0, 50.0), col, 1.0, 1.8);
        c.polyline(&arc_pts(x + 2.0, cy, 10.5, -50.0, 50.0), col, if vol > 0.5 { 1.0 } else { 0.28 }, 1.8);
    }
}

// ---------- docking to the screen + Windows taskbar ----------
pub(crate) unsafe fn monitor() -> RECT {
    let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(mon, &mut mi);
    mi.rcMonitor
}

static LAST_DOCK: Mutex<Option<(i32, i32, i32, i32, bool)>> = Mutex::new(None);

unsafe fn dock(hwnd: HWND, bottom: bool) {
    let mut abd = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: hwnd, uCallbackMessage: WM_APPBAR, ..Default::default() };
    if !REGISTERED.swap(true, Relaxed) {
        SHAppBarMessage(ABM_NEW, &mut abd);
    }
    let m = monitor();
    abd.uEdge = if bottom { ABE_BOTTOM } else { ABE_TOP };
    abd.rc = RECT { left: m.left, right: m.right, top: if bottom { m.bottom - BAR_H } else { m.top }, bottom: if bottom { m.bottom } else { m.top + BAR_H } };
    SHAppBarMessage(ABM_QUERYPOS, &mut abd);
    if bottom {
        abd.rc.top = abd.rc.bottom - BAR_H;
    } else {
        abd.rc.bottom = abd.rc.top + BAR_H;
    }
    let key = (abd.rc.left, abd.rc.top, abd.rc.right, abd.rc.bottom, bottom);
    {
        let mut l = LAST_DOCK.lock().unwrap();
        if *l == Some(key) {
            return; // nothing changed: do not re-trigger the other windows
        }
        *l = Some(key);
    }
    SHAppBarMessage(ABM_SETPOS, &mut abd);
}

unsafe fn windows_taskbar(hide: bool) {
    let tray = tray::explorer_tray();
    if tray.0.is_null() {
        return;
    }
    let mut abd = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: tray, ..Default::default() };
    if hide {
        if PREV_TB_STATE.load(Relaxed) == 0 {
            PREV_TB_STATE.store(SHAppBarMessage(ABM_GETSTATE, &mut abd) as isize + 1000, Relaxed);
        }
        abd.lParam = LPARAM(ABS_AUTOHIDE as isize);
        SHAppBarMessage(ABM_SETSTATE, &mut abd);
        let _ = ShowWindow(tray, SW_HIDE);
    } else {
        let prev = PREV_TB_STATE.swap(0, Relaxed);
        abd.lParam = LPARAM(if prev >= 1000 { prev - 1000 } else { ABS_ALWAYSONTOP as isize });
        SHAppBarMessage(ABM_SETSTATE, &mut abd);
        let _ = ShowWindow(tray, SW_SHOWNA);
    }
}

unsafe fn apply_mode() {
    let replace = CFG.lock().unwrap().replace;
    sbar::secondary_taskbars(replace && CFG.lock().unwrap().per_mon);
    if replace {
        windows_taskbar(true);
    } else {
        windows_taskbar(false);
    }
    *LAST_DOCK.lock().unwrap() = None;
    dock(hbar(), !at_top());
    redraw();
}

unsafe fn shutdown() {
    tray::stop();
    sbar::shutdown();
    windows_taskbar(false);
    let mut abd = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: hbar(), ..Default::default() };
    if REGISTERED.swap(false, Relaxed) {
        SHAppBarMessage(ABM_REMOVE, &mut abd);
    }
}

// ---------- actions ----------
fn open_url(u: &str) {
    let w = wide(u);
    unsafe {
        ShellExecuteW(None, w!("open"), PCWSTR(w.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

pub(crate) unsafe fn key_combo(keys: &[VIRTUAL_KEY]) {
    let mut inputs: Vec<INPUT> = Vec::new();
    let mk = |k: VIRTUAL_KEY, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, time: 0, dwExtraInfo: 0 } } };
    for k in keys {
        inputs.push(mk(*k, false));
    }
    for k in keys.iter().rev() {
        inputs.push(mk(*k, true));
    }
    SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
}

unsafe fn activate(h: isize) {
    let hw = HWND(h as *mut c_void);
    if IsIconic(hw).as_bool() {
        let _ = ShowWindow(hw, SW_RESTORE);
    }
    let _ = SetForegroundWindow(hw);
}

unsafe fn click_item(i: usize) {
    let (wins, pin_path) = {
        let ui = UI.lock().unwrap();
        let Some(it) = ui.items.get(i) else { return };
        (it.windows.clone(), it.pin.and_then(|p| ui.pins.get(p)).map(|p| p.path.clone()))
    };
    match wins.len() {
        0 => {
            if let Some(p) = pin_path {
                // the app is starting: its tile pulses until its window opens
                if let Some(k) = UI.lock().unwrap().items.get(i).map(|it| it.key.clone()) {
                    bar::fx_launch(&k);
                }
                open_url(&p);
            }
        }
        1 => {
            let hw = HWND(wins[0] as *mut c_void);
            if GetForegroundWindow() == hw && !IsIconic(hw).as_bool() {
                let _ = ShowWindow(hw, SW_MINIMIZE);
            } else {
                activate(wins[0]);
            }
        }
        _ => {
            // several windows: previews to choose from; if already shown, go to the next one
            if extra::PV.lock().unwrap().shown == Some(Act::Item(i)) {
                extra::hide_hover();
                cycle_item(i, 1);
            } else {
                extra::show_hover(Act::Item(i));
            }
        }
    }
}

/// Activates the next (or previous) window of a group.
unsafe fn cycle_item(i: usize, dir: i32) {
    let wins = UI.lock().unwrap().items.get(i).map(|it| it.windows.clone()).unwrap_or_default();
    if wins.is_empty() {
        return;
    }
    let fg = GetForegroundWindow().0 as isize;
    let cur = wins.iter().position(|w| *w == fg);
    let n = wins.len() as i32;
    let next = match cur {
        Some(c) => ((c as i32 + dir).rem_euclid(n)) as usize,
        None => 0,
    };
    activate(wins[next]);
}

/// Middle click: new instance of an app, mute for the volume.
unsafe fn act_middle(a: Act) {
    match a {
        Act::Item(i) => {
            let path = {
                let ui = UI.lock().unwrap();
                ui.items.get(i).map(|it| it.pin.and_then(|p| ui.pins.get(p)).map(|p| p.path.clone()).unwrap_or_else(|| it.windows.first().map(|h| exe_of(HWND(*h as *mut c_void))).unwrap_or_default()))
            };
            if let Some(p) = path.filter(|p| !p.is_empty()) {
                if let Some(k) = UI.lock().unwrap().items.get(i).map(|it| it.key.clone()) {
                    bar::fx_launch(&k);
                }
                extra::launch(&p, false);
                extra::toast("New window…", Some(a));
            }
        }
        Act::Volume => {
            toggle_mute();
            let m = VOL.lock().unwrap().1;
            extra::toast(if m { "Sound muted\nMiddle click to unmute" } else { "Sound unmuted" }, Some(a));
        }
        Act::Clock => key_combo(&[VK_LWIN, VIRTUAL_KEY(b'N' as u16)]),
        Act::Tray(i) => tray::middle(i),
        Act::Mod(id) => mods::middle(id),
        _ => {}
    }
}

pub(crate) fn zone_mut<'a>(c: &'a mut Cfg, z: u8) -> &'a mut Vec<String> {
    match z {
        0 => &mut c.left,
        1 => &mut c.center,
        3 => &mut c.midl,
        4 => &mut c.midr,
        _ => &mut c.right,
    }
}

unsafe fn act_click(a: Act) {
    match a {
        Act::Start => key_combo(&[VK_LWIN]),
        Act::Item(i) => click_item(i),
        Act::Claude => pop::toggle_panel(Panel::Claude, a),
        Act::Weather => pop::toggle_panel(Panel::Weather, a),
        Act::Clock => pop::toggle_panel(Panel::Calendar, a),
        Act::Network => pop::toggle_panel(Panel::Network, a),
        Act::Volume => pop::toggle_panel(Panel::Volume, a),
        Act::Sys => pop::toggle_panel(Panel::Sys, a),
        Act::Battery => open_url("ms-settings:batterysaver"),
        Act::Tray(i) => tray::click(i, false),
        Act::Mod(id) => mods::click(id),
    }
}

use extra::{bar_menu, item_menu};

thread_local! {
    static AUDIO: std::cell::RefCell<Option<IAudioEndpointVolume>> = const { std::cell::RefCell::new(None) };
}

unsafe fn audio() -> Option<IAudioEndpointVolume> {
    AUDIO.with(|a| {
        let mut a = a.borrow_mut();
        if a.is_none() {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
            *a = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok();
        }
        a.clone()
    })
}

unsafe fn poll_volume() -> bool {
    let r = audio().and_then(|a| Some((a.GetMasterVolumeLevelScalar().ok()?, a.GetMute().ok()?.as_bool())));
    match r {
        Some(v) => {
            let mut g = VOL.lock().unwrap();
            let ch = (g.0 - v.0).abs() > 0.004 || g.1 != v.1;
            *g = v;
            ch
        }
        None => {
            AUDIO.with(|a| *a.borrow_mut() = None);
            false
        }
    }
}

unsafe fn poll_volume_value() -> (f32, bool) {
    poll_volume();
    *VOL.lock().unwrap()
}

unsafe fn adjust_volume(d: f32) {
    if let Some(a) = audio() {
        let cur = a.GetMasterVolumeLevelScalar().unwrap_or(0.0);
        let _ = a.SetMasterVolumeLevelScalar((cur + d).clamp(0.0, 1.0), std::ptr::null());
        poll_volume();
    }
}

unsafe fn toggle_mute() {
    if let Some(a) = audio() {
        let m = a.GetMute().map(|b| b.as_bool()).unwrap_or(false);
        let _ = a.SetMute(!m, std::ptr::null());
        poll_volume();
        redraw();
    }
}

unsafe fn net_kind() -> u8 {
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER | GAA_FLAG_INCLUDE_GATEWAYS;
    let mut size = 16000u32;
    let mut buf = vec![0u8; size as usize];
    let mut r = GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH), &mut size);
    if r == ERROR_BUFFER_OVERFLOW.0 {
        buf = vec![0u8; size as usize];
        r = GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH), &mut size);
    }
    if r != 0 {
        return 0;
    }
    let mut p = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    let mut best = 0u8;
    while !p.is_null() {
        let a = &*p;
        if a.OperStatus == IfOperStatusUp && !a.FirstGatewayAddress.is_null() {
            match a.IfType {
                71 => return 2,
                6 => best = 1,
                _ => {}
            }
        }
        p = a.Next;
    }
    best
}

/// Network name and signal (0-100) through the WinRT API: does not ask for location permission.
fn wifi_info() -> Option<(String, u8)> {
    use windows::Networking::Connectivity::NetworkInformation;
    let p = NetworkInformation::GetInternetConnectionProfile().ok()?;
    let name = p.ProfileName().ok()?.to_string();
    let bars = p.GetSignalBars().ok()?.Value().ok()?;
    Some((name, (bars as u32 * 20).min(100) as u8))
}

fn trigger_refresh() {
    for tx in [&TX_WEATHER, &TX_CLAUDE] {
        if let Some(t) = tx.lock().unwrap().as_ref() {
            let _ = t.send(());
        }
    }
}

fn hit(x: f32, y: f32) -> Option<Act> {
    let ui = UI.lock().unwrap();
    ui.rects.iter().rev().find(|(r, _)| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h).map(|(_, a)| *a)
}

// ---------- full screen / foreground ----------
/// True if an ordinary window (not a menu or a popup) comes in front of `hw`.
unsafe fn covered(hw: HWND) -> bool {
    let mut me = RECT::default();
    let _ = GetWindowRect(hw, &mut me);
    let mine = GetCurrentProcessId();
    let mut cur = hw;
    let mut need = false;
    for _ in 0..400 {
        let Ok(p) = GetWindow(cur, GW_HWNDPREV) else { break };
        if p.0.is_null() {
            break;
        }
        cur = p;
        if !IsWindowVisible(p).as_bool() {
            continue;
        }
        let mut r = RECT::default();
        let _ = GetWindowRect(p, &mut r);
        if r.right <= me.left || r.left >= me.right || r.bottom <= me.top || r.top >= me.bottom {
            continue;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(p, Some(&mut pid));
        if pid == mine {
            continue;
        }
        let style = GetWindowLongW(p, GWL_STYLE) as u32;
        let popup = style & WS_POPUP.0 != 0 && style & WS_CAPTION.0 != WS_CAPTION.0;
        let mut cls = [0u16; 64];
        let n = GetClassNameW(p, &mut cls) as usize;
        let menu = String::from_utf16_lossy(&cls[..n]) == "#32768";
        if menu || (popup && (r.right - r.left) < 1200 && (r.bottom - r.top) < 1000) {
            // a menu or a small popup is open above: leave it in front
            return false;
        }
        need = true;
    }
    need
}

unsafe fn keep_on_top() {
    if HIDDEN.load(Relaxed) {
        return;
    }
    // only raise the bar if a real window covers it; menus and small popups
    // (notification icon menus, USB eject, Start…) stay in front.
    for i in ISLW.iter() {
        let hw = HWND(i.load(Relaxed) as *mut c_void);
        if hw.0.is_null() || !IsWindowVisible(hw).as_bool() {
            continue;
        }
        if covered(hw) {
            let _ = SetWindowPos(hw, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
    if CFG.lock().unwrap().replace {
        if sbar::active() {
            sbar::secondary_taskbars(true);
        }
        let tray = tray::explorer_tray();
        if !tray.0.is_null() && IsWindowVisible(tray).as_bool() {
            let _ = ShowWindow(tray, SW_HIDE);
        }
    }
}

unsafe fn set_hidden(hide: bool) {
    HIDDEN.store(hide, Relaxed);
    if hide {
        for i in ISLW.iter() {
            let hw = HWND(i.load(Relaxed) as *mut c_void);
            if !hw.0.is_null() {
                let _ = ShowWindow(hw, SW_HIDE);
            }
        }
        pop::close(0);
    } else {
        redraw();
        keep_on_top();
    }
}

/// Slow tick (1 s): volume + keeping on top.
unsafe fn tick_keep() {
    static LAST_CLOCK: Mutex<String> = Mutex::new(String::new());
    let ck = clock_text().0;
    let clock_changed = {
        let mut l = LAST_CLOCK.lock().unwrap();
        let ch = *l != ck;
        *l = ck;
        ch
    };
    if (poll_volume() || clock_changed) && !HIDDEN.load(Relaxed) {
        redraw();
    }
    pop::refresh_open();
    if !HIDDEN.load(Relaxed) {
        keep_on_top();
    }
    tray::keep_first();
}

/// Full-screen detection: called every 100 ms and on every active window change.
/// Hides at once; only shows again after 3 stable reads (300 ms) to avoid flicker.
unsafe fn fs_check() {
    sbar::fs_check();
    // Windows' own report misses some browser videos in full screen, so the window itself is
    // checked too. QUNS_BUSY (2) is only trusted when no full-screen window was found on another
    // screen: it is also set by a video in full screen on a secondary screen.
    let st = SHQueryUserNotificationState().map(|s| s.0).unwrap_or(5);
    let here = MonitorFromWindow(hbar(), MONITOR_DEFAULTTOPRIMARY).0 as isize;
    let fw = fullscreen_fg();
    let full = st == 3 || st == 4 || fw.map(|(m, _)| m == here).unwrap_or(st == 2);
    if full {
        FS_OFF.store(0, Relaxed);
        if !HIDDEN.load(Relaxed) {
            set_hidden(true);
        }
    } else {
        let n = FS_OFF.fetch_add(1, Relaxed) + 1;
        if HIDDEN.load(Relaxed) && n >= 3 {
            set_hidden(false);
        }
    }
}

/// The active window if it is in full screen (no title bar, covering its whole screen): returns
/// its screen and its rectangle. Being maximized is not checked: Edge and Chrome keep the
/// maximized flag on a video in full screen, while a plain maximized window has a title bar and
/// stops at the work area.
pub(crate) unsafe fn fullscreen_fg() -> Option<(isize, RECT)> {
    let fg = GetForegroundWindow();
    if fg.0.is_null() || is_ours(fg) {
        return None;
    }
    if GetWindowLongW(fg, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0 {
        return None;
    }
    let mut buf = [0u16; 64];
    let n = GetClassNameW(fg, &mut buf).max(0) as usize;
    let cls = String::from_utf16_lossy(&buf[..n]);
    // desktop, taskbars and Task view cover the screen without being full-screen apps
    if matches!(cls.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "XamlExplorerHostIslandWindow") {
        return None;
    }
    let mut r = RECT::default();
    GetWindowRect(fg, &mut r).ok()?;
    let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !GetMonitorInfoW(mon, &mut mi).as_bool() {
        return None;
    }
    let m = mi.rcMonitor;
    (r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom).then_some((mon.0 as isize, r))
}

unsafe extern "system" fn on_foreground(_h: HWINEVENTHOOK, e: u32, w: HWND, obj: i32, _c: i32, _t: u32, _ms: u32) {
    // browsers keep creating and renaming child windows (tabs, tooltips,
    // accessibility): only top-level windows matter to us
    if e != 0x0003 && (obj != 0 || w.0.is_null() || (GetWindowLongW(w, GWL_STYLE) as u32 & WS_CHILD.0) != 0) {
        return;
    }
    if e == 0x0003 {
        // active window changed: full screen + list, without waiting for the timer
        fs_check();
        if refresh_tasks() {
            redraw();
        }
        if !HIDDEN.load(Relaxed) {
            keep_on_top();
        }
    } else if obj == 0 {
        // window created/closed/minimized: refreshes are batched (80 ms)
        SetTimer(Some(hbar()), T_SOON, 80, None);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if GetWindowLongPtrW(hwnd, GWLP_USERDATA) >= 10 {
        // island window: mouse events
        return island_msg(hwnd, msg, wp, lp).unwrap_or_else(|| DefWindowProcW(hwnd, msg, wp, lp));
    }
    match msg {
        WM_TIMER => {
            match wp.0 {
                T_KEEP => tick_keep(),
                T_FS => fs_check(),
                T_SOON => {
                    let _ = KillTimer(Some(hwnd), T_SOON);
                    if refresh_tasks() {
                        redraw();
                    }
                }
                T_DRAW => redraw(),
                T_HOVER => extra::hover_fire(),
                T_MODS => {
                    let present = live_items();
                    let dirty = DIRTY.swap(false, Relaxed);
                    if (mods::tick(&present) || dirty) && !HIDDEN.load(Relaxed) {
                        redraw();
                        sbar::render_all();
                    }
                    if sbar::moved() && refresh_tasks() {
                        redraw();
                    }
                }
                T_UNHOVER => extra::unhover_fire(),
                T_ANIM => {
                    if !bar::anim_active() {
                        let _ = KillTimer(Some(hwnd), T_ANIM);
                    } else if !bar::anim_fast() {
                        let _ = SetTimer(Some(hwnd), T_ANIM, 40, None);
                    }
                    redraw();
                }
                T_TOAST => {
                    let _ = KillTimer(Some(hwnd), T_TOAST);
                    if POPS.lock().unwrap()[2].panel == Some(Panel::DeskOsd) && desks::DS.lock().unwrap().pending.is_none() {
                        pop::close(2);
                    }
                    if POPS.lock().unwrap()[2].panel == Some(Panel::Tip) {
                        extra::hide_hover();
                    }
                }
                T_TASKS => {
                    // no scan during a drag (button down): avoids stutter
                    let down = (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0;
                    if !down && refresh_tasks() {
                        redraw();
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            match wp.0 {
                10 => desks::step(-1, 0),
                11 => desks::step(1, 0),
                12 => desks::step(0, -1),
                13 => desks::step(0, 1),
                _ => launcher::open(),
            }
            LRESULT(0)
        }
        0x0219 => {
            // WM_DEVICECHANGE: USB drive plugged in or removed
            more::device_change(wp.0);
            LRESULT(1)
        }
        0x031D => {
            // WM_CLIPBOARDUPDATE
            clip::on_update();
            LRESULT(0)
        }
        WM_BT_LOW => {
            if let Some((n, p)) = bt::LOW.lock().unwrap().take() {
                extra::toast(&format!("Low battery: {} ({} %)", n, p), Some(Act::Mod("bluetooth")));
            }
            LRESULT(0)
        }
        WM_DESK_JUMP => {
            if desks::jump(wp.0) {
                desks::DS.lock().unwrap().busy = false;
                desks::show_osd();
                redraw();
            } else {
                desks::go_by_keys(wp.0);
            }
            LRESULT(0)
        }
        WM_DESK => {
            desks::show_osd();
            redraw();
            LRESULT(0)
        }
        WM_DATA => {
            // measurements come from several threads: they are batched, the bar is redrawn at most
            // once per second (T_MODS tick)
            DIRTY.store(true, Relaxed);
            LRESULT(0)
        }
        WM_APPBAR => {
            if wp.0 as u32 == ABN_POSCHANGED {
                dock(hwnd, !at_top());
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            *LAST_DOCK.lock().unwrap() = None;
            dock(hwnd, !at_top());
            sbar::sync();
            refresh_tasks();
            redraw();
            sbar::render_all();
            LRESULT(0)
        }
        WM_DESTROY => {
            shutdown();
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => {
            if msg == MSG_TASKBAR.load(Relaxed) as u32 && msg != 0 {
                // Explorer restarted (or our own announcement): declare ourselves again
                *LAST_DOCK.lock().unwrap() = None;
                REGISTERED.store(false, Relaxed);
                apply_mode();
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
    }
}

// ---------- data (threads) ----------
static DIRTY: AtomicBool = AtomicBool::new(false);

pub fn notify() {
    let h = hbar();
    if !h.0.is_null() {
        unsafe {
            let _ = PostMessageW(Some(h), WM_DATA, WPARAM(0), LPARAM(0));
        }
    }
}

fn fetch_weather() -> bool {
    let (mut lat, mut lon) = {
        let c = CFG.lock().unwrap();
        (c.lat, c.lon)
    };
    if lat.is_none() || lon.is_none() {
        let Some(b) = net::get("https://ipwho.is/", 8000) else { return false };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&b) else { return false };
        if v["success"].as_bool() != Some(true) {
            return false;
        }
        lat = v["latitude"].as_f64();
        lon = v["longitude"].as_f64();
        {
            let mut c = CFG.lock().unwrap();
            c.lat = lat;
            c.lon = lon;
            c.city = v["city"].as_str().unwrap_or("").to_string();
        }
        save_cfg();
    }
    let (Some(lat), Some(lon)) = (lat, lon) else { return false };
    let url = format!("https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,apparent_temperature,relative_humidity_2m,weather_code,is_day,wind_speed_10m,wind_direction_10m&hourly=temperature_2m,precipitation_probability,weather_code,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,precipitation_sum,sunrise,sunset,uv_index_max&timezone=auto&forecast_days=7");
    let Some(f) = net::get(&url, 10000) else { return false };
    let air = net::get(&format!("https://air-quality-api.open-meteo.com/v1/air-quality?latitude={lat}&longitude={lon}&current=european_aqi,us_aqi,pm10,pm2_5,nitrogen_dioxide,ozone,sulphur_dioxide&timezone=auto"), 10000);
    match parse_weather(&f, air.as_deref()) {
        Some(w) => {
            SHARED.lock().unwrap().weather = Some(w);
            true
        }
        None => false,
    }
}

fn start_server() {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut l = LAST.lock().unwrap();
    if l.map(|t| t.elapsed() < Duration::from_secs(60)).unwrap_or(false) {
        return;
    }
    *l = Some(Instant::now());
    // startup command of the local dashboard: optional, read from bar.json
    // (opts.dashboard_cmd: program then arguments). Nothing is launched if it is missing.
    let cmd: Vec<String> = CFG.lock().unwrap().opts.iter().find(|o| o.0 == "dashboard_cmd").map(|o| o.1.clone()).unwrap_or_default();
    if let Some((prog, args)) = cmd.split_first() {
        let _ = std::process::Command::new(prog).args(args).creation_flags(0x0800_0000).spawn();
    }
}

fn main() {
    unsafe {
        if std::env::args().any(|a| a == "--restore") {
            // emergency: gives the original Windows taskbar back
            windows_taskbar(false);
            let _ = ShowWindow(FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).unwrap_or_default(), SW_SHOWNA);
            sbar::secondary_taskbars(false);
            return;
        }
        if std::env::args().any(|a| a == "--deskprobe") {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let _ = std::fs::write("deskprobe.txt", desks::names_probe());
            return;
        }
        if std::env::args().any(|a| a == "--jumptest") {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let r = desks::jump_test();
            let _ = std::fs::write("jumptest.txt", r);
            return;
        }
        if let Some(i) = std::env::args().position(|a| a == "--shot") {
            // off-window render of a panel, for visual checks
            let args: Vec<String> = std::env::args().collect();
            let (name, out) = (args.get(i + 1).cloned().unwrap_or_default(), args.get(i + 2).cloned().unwrap_or_default());
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let Some(fonts) = Fonts::load() else { return };
            let _ = FONTS.set(fonts);
            load_cfg();
            let _ = fetch_weather();
            let q = net::get(&format!("{DASH_URL}/api/quota"), 6000).and_then(|b| parse_quota(&b));
            SHARED.lock().unwrap().quota = q;
            let t = GetLocalTime();
            if let Some(u) = net::get(&format!("{DASH_URL}/api/data"), 25000).and_then(|b| parse_usage(&b, (t.wYear as i64, t.wMonth as i64, t.wDay as i64))) {
                SHARED.lock().unwrap().usage = Some(u);
            }
            if let Some(r) = net::get("https://api.frankfurter.dev/v1/latest?base=USD&symbols=EUR", 8000).and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok()).and_then(|v| v["rates"]["EUR"].as_f64()) {
                SHARED.lock().unwrap().rate = r;
            }
            *VOL.lock().unwrap() = poll_volume_value();
            *NET.lock().unwrap() = (net_kind(), 80);
            *SYS.lock().unwrap() = SysSnap { cpu: 23.0, ram: 41.0, bat: None };
            *CPU_HIST.lock().unwrap() = (0..60).map(|i| 15.0 + 12.0 * ((i as f32) / 5.0).sin() + (i % 7) as f32).collect();
            {
                // options: --shot <panel> <file> [theme] [style]
                let mut c = CFG.lock().unwrap();
                if let Some(t) = args.get(i + 3).and_then(|x| x.parse::<usize>().ok()) {
                    c.theme = t.min(THEMES.len() - 1);
                    c.accent = None;
                }
                if let Some(st) = args.get(i + 4).and_then(|x| x.parse::<u8>().ok()) {
                    c.style = st.min(2);
                }
                set_theme(c.theme, c.accent);
            }
            {
                let mut m = media::MS.lock().unwrap();
                m.active = true;
                m.title = "Midnight City".into();
                m.artist = "M83".into();
                m.album = "Hurry Up, We're Dreaming".into();
                m.app = "Spotify".into();
                m.playing = true;
                m.pos = 95.0;
                m.dur = 243.0;
            }
            // real measurements for the monitoring panels (4 s of samples)
            if ["sys", "mem", "gpu", "disk", "network", "volume", "bar"].contains(&name.as_str()) {
                monitor::WANT.store(0xFF, Relaxed);
                monitor::start();
                audio::refresh();
                let secs = std::env::args().nth(6).and_then(|s| s.parse().ok()).unwrap_or(4u64);
                std::thread::sleep(Duration::from_secs(secs));
            }
            if name == "bar" {
                // 7th argument: item list for the right zone (a try without touching the config)
                if let Some(z) = std::env::args().nth(7) {
                    let v: Vec<String> = z.split(',').map(|x| x.to_string()).collect();
                    let mut c = CFG.lock().unwrap();
                    c.left = v.iter().take_while(|x| *x != "|").cloned().collect();
                    c.right = v.iter().skip_while(|x| *x != "|").skip(1).cloned().collect();
                    c.center = Vec::new();
                }
                rebuild_pins();
                refresh_tasks();
                let sw = 2560.0;
                let (pm, _, _) = bar::draw_bar(sw);
                // wallpaper-like background to judge the transparency
                let mut bg = Pixmap::new(sw as u32, BAR_H as u32 + 40).unwrap();
                let grad = tiny_skia::LinearGradient::new(
                    tiny_skia::Point::from_xy(0.0, 0.0),
                    tiny_skia::Point::from_xy(sw, 0.0),
                    vec![tiny_skia::GradientStop::new(0.0, tiny_skia::Color::from_rgba8(40, 60, 110, 255)), tiny_skia::GradientStop::new(0.5, tiny_skia::Color::from_rgba8(120, 70, 120, 255)), tiny_skia::GradientStop::new(1.0, tiny_skia::Color::from_rgba8(30, 110, 100, 255))],
                    tiny_skia::SpreadMode::Pad,
                    tiny_skia::Transform::identity(),
                )
                .unwrap();
                let mut p = tiny_skia::Paint::default();
                p.shader = grad;
                bg.fill_rect(tiny_skia::Rect::from_xywh(0.0, 0.0, sw, BAR_H as f32 + 40.0).unwrap(), &p, tiny_skia::Transform::identity(), None);
                bg.draw_pixmap(0, 20, pm.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
                let _ = bg.save_png(&out);
                return;
            }
            let panel = match name.as_str() {
                "settings" => Panel::Settings,
                "media" => Panel::Media,
                "launcher" => Panel::Launcher,
                "calendar" => Panel::Calendar,
                "weather" => Panel::Weather,
                "claude" => Panel::Claude,
                "volume" => Panel::Volume,
                "network" => Panel::Network,
                "sys" => Panel::Sys,
                "mem" => Panel::Mem,
                "apps" => Panel::Apps,
                "city" => Panel::City,
                "gpu" => Panel::Gpu,
                "disk" => Panel::Disk,
                "gallery" => Panel::Gallery,
                "desks" => Panel::Desks,
                "deskosd" => Panel::DeskOsd,
                "bluetooth" => Panel::Bluetooth,
                "clip" => Panel::Clip,
                "devices" => Panel::Devices,
                "notes" => Panel::Notes,
                "fetch" => Panel::Fetch,
                _ => Panel::Toolbar,
            };
            pop::shot(panel, &out);
            return;
        }
        let _m = CreateMutexW(None, true, w!("Local\\OxiTaskBarRust")).ok();
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        let _ = SetProcessDPIAware();
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Some(fonts) = Fonts::load() else { return };
        let _ = FONTS.set(fonts);
        load_cfg();
        if std::env::args().any(|a| a == "--replace") {
            CFG.lock().unwrap().replace = true;
        }
        if CFG.lock().unwrap().pins.is_none() {
            CFG.lock().unwrap().pins = Some(load_pins_from_windows());
            save_cfg();
        }
        rebuild_pins();
        MSG_TASKBAR.store(RegisterWindowMessageW(w!("TaskbarCreated")) as i32, Relaxed);

        let hinst = HINSTANCE(GetModuleHandleW(None).map(|h| h.0).unwrap_or(std::ptr::null_mut()));
        let class = w!("OxiTaskBarRust");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst, lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        let m = monitor();
        // invisible anchor window: app bar, timers, messages
        let Ok(hw) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class, w!("OxiTaskBarAnchor"), WS_POPUP, m.left, m.top, 1, 1, None, None, Some(hinst), None) else { return };
        HBAR.store(hw.0 as isize, Relaxed);
        clip::start();
        // islands (left / center / right + two optional), translucent layered windows
        for z in 0..NZ {
            let ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
            if let Ok(ih) = CreateWindowExW(ex, class, w!("OxiTaskBar"), WS_POPUP, m.left, m.top, 10, BAR_H, None, None, Some(hinst), None) {
                SetWindowLongPtrW(ih, GWLP_USERDATA, 10 + z as isize);
                ISLW[z].store(ih.0 as isize, Relaxed);
                let round = CFG.lock().unwrap().style != 2;
                dwm_style(ih, round);
            }
        }
        sbar::sync();
        refresh_tasks();
        apply_mode();
        if !std::env::args().any(|a| a == "--no-tray") {
            tray::start();
        }
        launcher::register_hotkeys();
        desks::start_hook();
        desks::sync_names_soon();
        if std::env::args().any(|a| a == "--edit") {
            set_edit(true);
        }
        SetTimer(Some(hw), T_KEEP, 1000, None);
        SetTimer(Some(hw), T_FS, 100, None);
        SetTimer(Some(hw), T_DRAW, 15_000, None);
        SetTimer(Some(hw), T_TASKS, 1000, None);
        SetTimer(Some(hw), T_MODS, 1000, None);
        media::start();
        monitor::start();
        apps::start();
        audio::refresh();
        bt::start();
        std::thread::spawn(|| {
            let mut prev: Option<(u64, u64)> = None;
            let mut nprev = None;
            loop {
                mods::sample_net(&mut nprev);
                let (mut idle, mut kern, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
                let _ = GetSystemTimes(Some(&mut idle), Some(&mut kern), Some(&mut user));
                let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
                let (i, t) = (ft(idle), ft(kern) + ft(user));
                let cpu = match prev {
                    Some((pi, pt)) if t > pt => (100.0 * (1.0 - (i - pi) as f64 / (t - pt) as f64)).clamp(0.0, 100.0) as f32,
                    _ => 0.0,
                };
                prev = Some((i, t));
                let mut ms = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
                let _ = GlobalMemoryStatusEx(&mut ms);
                let mut ps = SYSTEM_POWER_STATUS::default();
                let _ = GetSystemPowerStatus(&mut ps);
                let bat = if ps.BatteryFlag & 128 != 0 || ps.BatteryLifePercent > 100 { None } else { Some((ps.BatteryLifePercent, ps.ACLineStatus == 1)) };
                {
                    let mut h = CPU_HIST.lock().unwrap();
                    h.push(cpu);
                    if h.len() > 60 {
                        h.remove(0);
                    }
                }
                mods::push_ram(ms.dwMemoryLoad as f32);
                let new = SysSnap { cpu, ram: ms.dwMemoryLoad as f32, bat };
                let ch = {
                    let mut g = SYS.lock().unwrap();
                    let ch = (g.cpu - new.cpu).abs() >= 1.0 || (g.ram - new.ram).abs() >= 1.0 || g.bat != new.bat;
                    *g = new;
                    ch
                };
                let want_net = live_items().iter().any(|x| x == "netspeed" || x == "graph");
                if ch || want_net {
                    notify();
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        });
        let _hook = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT);
        let _hook2 = SetWinEventHook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, None, Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT);
        let _hook3 = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE, None, Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT);
        let _hook4 = SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, None, Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT);
        // window moved (from one screen to another)
        let _hook5 = SetWinEventHook(EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND, None, Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT);

        std::thread::spawn(|| {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            loop {
            let k = net_kind();
            let info = if k == 2 { wifi_info() } else { None };
            // precise quality from the WLAN API if possible, otherwise the Windows bars (20 % steps)
            let precise = if k == 2 { wlan::sample().map(|s| s.quality) } else { None };
            let sig = precise.or(info.as_ref().map(|i| i.1)).unwrap_or(if k == 2 { 60 } else { 0 });
            *NETNAME.lock().unwrap() = info.map(|i| i.0).unwrap_or_default();
            let ch = {
                let mut g = NET.lock().unwrap();
                let ch = *g != (k, sig);
                *g = (k, sig);
                ch
            };
            if ch {
                notify();
            }
            std::thread::sleep(Duration::from_secs(10));
            }
        });
        poll_volume();
        let (tw, rw) = mpsc::channel::<()>();
        *TX_WEATHER.lock().unwrap() = Some(tw);
        std::thread::spawn(move || loop {
            let ok = fetch_weather();
            notify();
            let _ = rw.recv_timeout(Duration::from_secs(if ok { 900 } else { 60 }));
        });
        let (tc, rc) = mpsc::channel::<()>();
        *TX_CLAUDE.lock().unwrap() = Some(tc);
        std::thread::spawn(move || {
            let (mut last_usage, mut last_rate): (Option<Instant>, Option<Instant>) = (None, None);
            loop {
            let q = net::get(&format!("{DASH_URL}/api/quota"), 6000).and_then(|b| parse_quota(&b));
            let ok = q.is_some();
            if ok {
                SHARED.lock().unwrap().quota = q;
                if last_usage.map(|t: Instant| t.elapsed() > Duration::from_secs(240)).unwrap_or(true) {
                    last_usage = Some(Instant::now());
                    let t = GetLocalTime();
                    if let Some(u) = net::get(&format!("{DASH_URL}/api/data"), 25000).and_then(|b| parse_usage(&b, (t.wYear as i64, t.wMonth as i64, t.wDay as i64))) {
                        SHARED.lock().unwrap().usage = Some(u);
                    }
                }
                if last_rate.map(|t: Instant| t.elapsed() > Duration::from_secs(6 * 3600)).unwrap_or(true) {
                    last_rate = Some(Instant::now());
                    if let Some(r) = net::get("https://api.frankfurter.dev/v1/latest?base=USD&symbols=EUR", 8000).and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok()).and_then(|v| v["rates"]["EUR"].as_f64()) {
                        SHARED.lock().unwrap().rate = r;
                    }
                }
            } else {
                start_server();
            }
            notify();
            let _ = rc.recv_timeout(Duration::from_secs(if ok { 120 } else { 10 }));
        }
        });

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        shutdown();
    }
}
