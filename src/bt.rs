//! Bluetooth: paired and connected devices (classic Bluetooth API), battery level of each
//! device (device property Windows fills in for headsets, mice, controllers…).
use crate::*;
use windows::Win32::Devices::Bluetooth::*;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Foundation::DEVPROPKEY;

#[derive(Clone)]
pub struct Dev {
    pub name: String,
    pub connected: bool,
    pub battery: Option<u8>,
    pub kind: &'static str, // glyph
}

pub struct Bt {
    pub devs: Vec<Dev>,
    pub radio: bool,
    pub loaded: bool,
    warned: Vec<String>,
}
pub static BT: Mutex<Bt> = Mutex::new(Bt { devs: Vec::new(), radio: false, loaded: false, warned: Vec::new() });
static RUNNING: AtomicBool = AtomicBool::new(false);
/// true while a widget or the Bluetooth panel is shown
pub static WANTED: AtomicBool = AtomicBool::new(false);

const BATTERY: DEVPROPKEY = DEVPROPKEY { fmtid: windows::core::GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5), pid: 2 };
const FRIENDLY: DEVPROPKEY = DEVPROPKEY { fmtid: windows::core::GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };

fn glyph_for(cod: u32, name: &str) -> &'static str {
    let major = (cod >> 8) & 0x1F;
    let minor = (cod >> 2) & 0x3F;
    let l = name.to_lowercase();
    match major {
        4 => "\u{E7F6}",
        2 => "\u{E8EA}",
        1 => "\u{E7F8}",
        5 if minor & 0x10 != 0 && minor & 0x20 == 0 => "\u{E765}",
        5 if minor & 0x20 != 0 => "\u{E962}",
        5 => "\u{E7FC}",
        _ if l.contains("mouse") || l.contains("souris") || l.contains("mx ") => "\u{E962}",
        _ if l.contains("keyboard") || l.contains("clavier") => "\u{E765}",
        _ if l.contains("controller") || l.contains("manette") || l.contains("xbox") || l.contains("dualsense") => "\u{E7FC}",
        _ if l.contains("buds") || l.contains("airpods") || l.contains("wh-") || l.contains("wf-") || l.contains("headphone") || l.contains("casque") => "\u{E7F6}",
        _ => "\u{E702}",
    }
}

unsafe fn prop_bytes(set: HDEVINFO, d: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<Vec<u8>> {
    let mut ty = windows::Win32::Devices::Properties::DEVPROPTYPE::default();
    let mut buf = vec![0u8; 512];
    let mut need = 0u32;
    SetupDiGetDevicePropertyW(set, d, key, &mut ty, Some(&mut buf), Some(&mut need), 0).ok()?;
    buf.truncate(need as usize);
    Some(buf)
}

/// (name, battery %) of every present device that reports a battery.
unsafe fn batteries() -> Vec<(String, u8)> {
    let mut out = Vec::new();
    let Ok(set) = SetupDiGetClassDevsW(None, PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_ALLCLASSES) else { return out };
    let mut i = 0;
    loop {
        let mut d = SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
        if SetupDiEnumDeviceInfo(set, i, &mut d).is_err() {
            break;
        }
        i += 1;
        let Some(b) = prop_bytes(set, &d, &BATTERY) else { continue };
        let Some(&pct) = b.first() else { continue };
        let name = prop_bytes(set, &d, &FRIENDLY)
            .map(|v| {
                let w: Vec<u16> = v.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
                String::from_utf16_lossy(&w)
            })
            .unwrap_or_default();
        if pct <= 100 && !name.is_empty() {
            out.push((name, pct));
        }
    }
    let _ = SetupDiDestroyDeviceInfoList(set);
    out
}

/// Base name of a device: “WH-1000XM3 Hands-Free AG” -> “WH-1000XM3”.
fn base_name(n: &str) -> String {
    let mut s = n.to_string();
    for suf in [" Hands-Free AG", " Hands-Free", " Avrcp Transport", " Stereo", " LE"] {
        if let Some(p) = s.find(suf) {
            s.truncate(p);
        }
    }
    s.trim().to_string()
}

unsafe fn load() -> (Vec<Dev>, bool) {
    let mut devs: Vec<Dev> = Vec::new();
    let sp = BLUETOOTH_DEVICE_SEARCH_PARAMS {
        dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
        fReturnAuthenticated: true.into(),
        fReturnRemembered: true.into(),
        fReturnUnknown: false.into(),
        fReturnConnected: true.into(),
        fIssueInquiry: false.into(),
        cTimeoutMultiplier: 0,
        hRadio: HANDLE::default(),
    };
    let mut info = BLUETOOTH_DEVICE_INFO { dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32, ..Default::default() };
    let mut radio = false;
    if let Ok(f) = BluetoothFindFirstDevice(&sp, &mut info) {
        radio = true;
        loop {
            let n = info.szName.iter().position(|&c| c == 0).unwrap_or(0);
            let name = String::from_utf16_lossy(&info.szName[..n]);
            if !name.is_empty() && !devs.iter().any(|d| d.name == name) {
                devs.push(Dev { kind: glyph_for(info.ulClassofDevice, &name), name, connected: info.fConnected.as_bool(), battery: None });
            }
            info = BLUETOOTH_DEVICE_INFO { dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32, ..Default::default() };
            if BluetoothFindNextDevice(f, &mut info).is_err() {
                break;
            }
        }
        let _ = BluetoothFindDeviceClose(f);
    } else {
        // no classic device: does the radio exist?
        let rp = BLUETOOTH_FIND_RADIO_PARAMS { dwSize: std::mem::size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32 };
        let mut h = HANDLE::default();
        if let Ok(f) = BluetoothFindFirstRadio(&rp, &mut h) {
            radio = true;
            let _ = CloseHandle(h);
            let _ = BluetoothFindRadioClose(f);
        }
    }
    // batteries: attached to classic devices, or Bluetooth LE devices (mice, keyboards…)
    for (n, pct) in batteries() {
        let b = base_name(&n);
        match devs.iter_mut().find(|d| d.name == b || n.starts_with(&d.name) || d.name.starts_with(&b)) {
            Some(d) => {
                d.battery = Some(d.battery.map_or(pct, |x| x.max(pct)));
            }
            None => devs.push(Dev { kind: glyph_for(0, &b), name: b, connected: true, battery: Some(pct) }),
        }
    }
    devs.sort_by(|a, b| b.connected.cmp(&a.connected).then(b.battery.is_some().cmp(&a.battery.is_some())).then(a.name.cmp(&b.name)));
    (devs, radio)
}

/// Starts the update thread (every 30 s while shown).
pub fn start() {
    if RUNNING.swap(true, Relaxed) {
        return;
    }
    std::thread::spawn(|| loop {
        if WANTED.load(Relaxed) {
            refresh_now();
        }
        for _ in 0..30 {
            std::thread::sleep(Duration::from_secs(1));
            if FORCE.swap(false, Relaxed) {
                break;
            }
        }
    });
}
static FORCE: AtomicBool = AtomicBool::new(false);
pub fn refresh_soon() {
    FORCE.store(true, Relaxed);
}

pub fn refresh_now() {
    let (devs, radio) = unsafe { load() };
    let mut low: Option<(String, u8)> = None;
    {
        let mut g = BT.lock().unwrap();
        for d in devs.iter().filter(|d| d.connected) {
            if let Some(p) = d.battery {
                if p <= 15 && !g.warned.contains(&d.name) {
                    g.warned.push(d.name.clone());
                    low = Some((d.name.clone(), p));
                } else if p > 25 {
                    g.warned.retain(|w| *w != d.name);
                }
            }
        }
        g.devs = devs;
        g.radio = radio;
        g.loaded = true;
    }
    notify();
    if let Some((n, p)) = low {
        LOW.lock().unwrap().replace((n, p));
        let _ = unsafe { PostMessageW(Some(hbar()), WM_BT_LOW, WPARAM(0), LPARAM(0)) };
    }
}
pub static LOW: Mutex<Option<(String, u8)>> = Mutex::new(None);

/// Device featured in the bar: connected, preferably with a battery.
pub fn main_dev() -> Option<Dev> {
    let g = BT.lock().unwrap();
    g.devs.iter().find(|d| d.connected && d.battery.is_some()).or_else(|| g.devs.iter().find(|d| d.connected)).cloned()
}

pub fn bat_color(p: u8) -> &'static str {
    if p <= 15 {
        "#E5484D"
    } else if p <= 35 {
        "#F5A524"
    } else {
        "#3DBE7A"
    }
}

/// Small horizontal battery.
pub fn battery_icon(c: &mut Canvas, x: f32, cy: f32, p: u8) {
    let col = bat_color(p);
    c.stroke_rrect(x, cy - 4.5, 17.0, 9.0, 2.2, hex(muted()), 0.9, 1.2);
    c.fill_rrect(x + 17.6, cy - 1.8, 1.6, 3.6, 0.8, hex(muted()), 0.9);
    c.fill_rrect(x + 1.8, cy - 2.7, 13.4 * (p as f32 / 100.0).clamp(0.08, 1.0), 5.4, 1.2, hex(col), 1.0);
}

// ---------- panel ----------
pub fn panel_size() -> (i32, i32) {
    let n = BT.lock().unwrap().devs.len().clamp(1, 10) as i32;
    (380, 64 + n * 48 + 74)
}

pub fn draw_panel(c: &mut Canvas, w: f32, h: f32, hover: Option<pop::PAct>, rects: &mut Vec<(Rect4, pop::PAct)>) {
    use pop::PAct;
    pop::frame(c, w, h);
    let g = BT.lock().unwrap();
    c.text_box("Bluetooth", 16.0, true, hex(text()), 20.0, 12.0, 200.0, 24.0, Align::Left);
    let nc = g.devs.iter().filter(|d| d.connected).count();
    let sub = if !g.loaded {
        "Searching…".to_string()
    } else if !g.radio && g.devs.is_empty() {
        "Bluetooth off or missing".to_string()
    } else {
        format!("{} device{} connected · {} paired", nc, if nc != 1 { "s" } else { "" }, g.devs.len())
    };
    c.text_box(&sub, 11.0, false, hex(muted()), 20.0, 36.0, w - 40.0, 16.0, Align::Left);
    if g.loaded && g.devs.is_empty() {
        c.text_box("No paired device", 11.5, false, hex(muted()), 20.0, 70.0, w - 40.0, 20.0, Align::Left);
    }
    for (i, d) in g.devs.iter().take(10).enumerate() {
        let y = 62.0 + i as f32 * 48.0;
        let hv = hover == Some(PAct::BtDev(i));
        if hv || d.connected {
            c.fill_rrect(12.0, y, w - 24.0, 44.0, 10.0, hex(ov()), if hv { 0.10 } else { 0.05 });
        }
        c.fill_rrect(22.0, y + 7.0, 30.0, 30.0, 9.0, hex(if d.connected { accent() } else { ov() }), if d.connected { 0.18 } else { 0.08 });
        c.text_box(d.kind, 14.0, false, hex(if d.connected { accent() } else { muted() }), 22.0, y + 7.0, 30.0, 30.0, Align::Center);
        c.text_box(&c.fit(&d.name, 12.5, d.connected, w - 190.0), 12.5, d.connected, hex(text()), 62.0, y + 5.0, w - 190.0, 18.0, Align::Left);
        c.text_box(if d.connected { "Connected" } else { "Paired" }, 10.5, false, hex(if d.connected { "#3DBE7A" } else { muted() }), 62.0, y + 23.0, 120.0, 16.0, Align::Left);
        if let Some(p) = d.battery {
            battery_icon(c, w - 98.0, y + 22.0, p);
            c.text_box(&format!("{} %", p), 12.0, true, hex(bat_color(p)), w - 74.0, y + 12.0, 52.0, 20.0, Align::Right);
        }
        rects.push((Rect4 { x: 12.0, y, w: w - 24.0, h: 44.0 }, PAct::BtDev(i)));
    }
    let by = h - 50.0;
    let bw = pop::button(c, rects, 20.0, by, "Bluetooth settings", PAct::Url("ms-settings:bluetooth"), hover, true);
    pop::button(c, rects, 20.0 + bw + 10.0, by, "Add a device", PAct::Url("ms-settings-connectabledevices:devicediscovery"), hover, false);
}
