//! Extra widgets, each with its display options (right click › Show):
//! USB devices (eject), sun (sunrise, sunset, arc), time progress, stopwatch,
//! notes, breaks (20-20-20 reminder) and a “fetch”-style system info card.
use crate::*;
use pop::{button, frame, PAct};
use monitor::{wstr, MON};
use windows::Win32::System::SystemInformation::GetSystemTime;

/// (id, name, description) for the gallery.
pub const IDS: &[(&str, &str, &str)] = &[
    ("devices", "Devices", "USB drives, eject"),
    ("sun", "Sun", "Sunrise, sunset, day length"),
    ("progress", "Time progress", "Day, week, month, year in %"),
    ("chrono", "Stopwatch", "Click = start / pause, laps"),
    ("notes", "Notes", "A scratchpad always at hand"),
    ("breaks", "Breaks", "20-20-20 reminder for the eyes"),
    ("fetch", "System info", "neofetch style: OS, CPU, GPU…"),
];

/// Options (elements) of each widget, added to the option widgets of `parts`.
pub const COMPOSITES: &[(&str, &[(&str, &str)], &[&str])] = &[
    ("devices", &[("dev.icon", "Icon"), ("dev.name", "Device name"), ("dev.free", "Free space")], &["dev.icon"]),
    ("sun", &[("sun.next", "Next sunrise or sunset"), ("sun.both", "Sunrise and sunset"), ("sun.arc", "Sun path"), ("sun.len", "Day length")], &["sun.next"]),
    (
        "progress",
        &[("prog.day", "Day"), ("prog.week", "Week"), ("prog.month", "Month"), ("prog.year", "Year"), ("prog.num", "Week number")],
        &["prog.day", "prog.year"],
    ),
    ("chrono", &[("chrono.time", "Time"), ("chrono.lap", "Last lap")], &["chrono.time"]),
    ("notes", &[("note.icon", "Icon"), ("note.text", "First line")], &["note.icon"]),
    ("breaks", &[("brk.ring", "Ring"), ("brk.time", "Time before the break")], &["brk.ring"]),
    ("fetch", &[("fetch.logo", "Logo"), ("fetch.user", "User and machine"), ("fetch.os", "Windows version")], &["fetch.logo"]),
];

pub fn owns(p: &str) -> bool {
    ["dev.", "sun.", "prog.", "chrono.", "note.", "brk.", "fetch."].iter().any(|k| p.starts_with(k))
}

pub fn elem_w(p: &str) -> f32 {
    match p {
        "dev.icon" | "note.icon" | "fetch.logo" => ICON_W,
        "brk.ring" | "sun.arc" => 40.0,
        "dev.name" => 96.0,
        "dev.free" | "sun.next" | "sun.both" | "sun.len" | "chrono.lap" => 62.0,
        "chrono.time" => 66.0,
        "brk.time" => 64.0,
        "prog.num" => 40.0,
        "note.text" => 130.0,
        "fetch.user" => 120.0,
        "fetch.os" => 86.0,
        _ if p.starts_with("prog.") => 60.0,
        _ => 40.0,
    }
}

pub fn is_icon(p: &str) -> bool {
    matches!(p, "dev.icon" | "note.icon" | "fetch.logo")
}

pub fn category(id: &str) -> Option<usize> {
    Some(match id {
        "devices" | "fetch" => 0,
        "sun" | "progress" => 3,
        "chrono" | "notes" | "breaks" => 4,
        _ => return None,
    })
}

// =====================================================================
//  Small drawing tools
// =====================================================================
fn cap_val(c: &mut Canvas, x: f32, w: f32, cap: &str, val: &str, col: &str) {
    let (cap, val) = (c.fit(cap, 9.5, false, w), c.fit(val, 11.5, true, w));
    let bw = c.measure(&cap, 9.5, false).max(c.measure(&val, 11.5, true)).min(w);
    let bx = x + ((w - bw) / 2.0).max(0.0);
    c.text_box(&cap, 9.5, false, hex(muted()), bx, ISL_Y + 4.0, bw + 2.0, 16.0, Align::Left);
    c.text_box(&val, 11.5, true, hex(col), bx, ISL_Y + 20.0, bw + 2.0, 18.0, Align::Left);
}

fn glyph(c: &mut Canvas, x: f32, w: f32, g: &str, col: &str) {
    c.text_box(g, GLYPH_PX, false, hex(col), x, ISL_Y, w, ISL_H, Align::Center);
}

/// Four-pane logo (system info).
fn win_logo(c: &mut Canvas, cx: f32, cy: f32, s: f32, cols: [&str; 4]) {
    let g = s * 0.12;
    let q = (s - g) / 2.0;
    let (x0, y0) = (cx - s / 2.0, cy - s / 2.0);
    for (k, (dx, dy)) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].iter().enumerate() {
        c.fill_rrect(x0 + dx * (q + g), y0 + dy * (q + g), q, q, q * 0.18, hex(cols[k]), 1.0);
    }
}

/// Eject symbol (triangle + bar).
fn eject_icon(c: &mut Canvas, cx: f32, cy: f32, col: &str) {
    c.fill_poly(&[(cx - 6.0, cy + 1.0), (cx + 6.0, cy + 1.0), (cx, cy - 6.0)], hex(col), 1.0);
    c.fill_rrect(cx - 6.0, cy + 3.5, 12.0, 2.5, 1.0, hex(col), 1.0);
}

fn local_time() -> SYSTEMTIME {
    unsafe { GetLocalTime() }
}

fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}
fn days_in_month(y: i32, m: u16) -> u32 {
    match m {
        2 => if is_leap(y) { 29 } else { 28 },
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}
fn day_of_year(t: &SYSTEMTIME) -> u32 {
    (1..t.wMonth).map(|m| days_in_month(t.wYear as i32, m)).sum::<u32>() + t.wDay as u32
}
/// ISO 8601 week number.
fn iso_week(t: &SYSTEMTIME) -> u32 {
    let wd = if t.wDayOfWeek == 0 { 7 } else { t.wDayOfWeek as i32 }; // 1 = Monday
    let doy = day_of_year(t) as i32;
    let w = (doy - wd + 10) / 7;
    let y = t.wYear as i32;
    let weeks_in = |yy: i32| {
        // 53 weeks if January 1st is a Thursday, or a Wednesday in a leap year
        let jan1 = (1 + 5 * ((yy - 1) % 4) + 4 * ((yy - 1) % 100) + 6 * ((yy - 1) % 400)) % 7; // 0 = Sunday
        if jan1 == 4 || (jan1 == 3 && is_leap(yy)) { 53 } else { 52 }
    };
    if w < 1 {
        weeks_in(y - 1) as u32
    } else if w > weeks_in(y) {
        1
    } else {
        w as u32
    }
}

// =====================================================================
//  USB devices
// =====================================================================
#[derive(Clone, PartialEq)]
pub struct Drive {
    pub letter: char,
    pub label: String,
    pub model: String,
    pub total: u64,
    pub free: u64,
}
pub static DRIVES: Mutex<Vec<Drive>> = Mutex::new(Vec::new());
static DEV_BUSY: Mutex<Option<char>> = Mutex::new(None);

unsafe fn open_volume(letter: char) -> Option<HANDLE> {
    use windows::Win32::Storage::FileSystem::*;
    let p = wide(&format!("\\\\.\\{}:", letter));
    CreateFileW(PCWSTR(p.as_ptr()), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None).ok()
}

/// (USB bus?, maker + model) through IOCTL_STORAGE_QUERY_PROPERTY.
unsafe fn storage_info(h: HANDLE) -> (bool, String) {
    use windows::Win32::System::IO::DeviceIoControl;
    let q = [0u32; 3]; // StorageDeviceProperty, PropertyStandardQuery
    let mut out = vec![0u8; 1024];
    let mut n = 0u32;
    if DeviceIoControl(h, 0x002D_1400, Some(q.as_ptr() as *const c_void), 12, Some(out.as_mut_ptr() as *mut c_void), out.len() as u32, Some(&mut n), None).is_err() || n < 32 {
        return (false, String::new());
    }
    let rd32 = |o: usize| u32::from_le_bytes([out[o], out[o + 1], out[o + 2], out[o + 3]]) as usize;
    let s_at = |o: usize| -> String {
        if o == 0 || o >= n as usize {
            return String::new();
        }
        let end = out[o..n as usize].iter().position(|&b| b == 0).map(|e| o + e).unwrap_or(n as usize);
        String::from_utf8_lossy(&out[o..end]).trim().to_string()
    };
    let model = [s_at(rd32(12)), s_at(rd32(16))].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ");
    (rd32(28) == 7, model)
}

fn scan_drives() -> Vec<Drive> {
    use windows::Win32::Storage::FileSystem::*;
    let mut v = Vec::new();
    unsafe {
        let mask = GetLogicalDrives();
        for i in 0..26u32 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let letter = (b'A' + i as u8) as char;
            let root = wide(&format!("{}:\\", letter));
            let t = GetDriveTypeW(PCWSTR(root.as_ptr()));
            if t != 2 && t != 3 {
                continue; // removable or fixed (USB disk)
            }
            let (usb, model) = match open_volume(letter) {
                Some(h) => {
                    let r = storage_info(h);
                    let _ = CloseHandle(h);
                    r
                }
                None => (false, String::new()),
            };
            if t == 3 && !usb {
                continue;
            }
            let mut name = [0u16; 64];
            let _ = GetVolumeInformationW(PCWSTR(root.as_ptr()), Some(&mut name), None, None, None, None);
            let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
            if GetDiskFreeSpaceExW(PCWSTR(root.as_ptr()), Some(&mut avail), Some(&mut total), Some(&mut free)).is_err() {
                continue; // empty card reader
            }
            let label = wstr(&name);
            v.push(Drive { letter, label: if label.is_empty() { if t == 2 { "USB drive".into() } else { "USB disk".into() } } else { label }, model, total, free: avail });
        }
    }
    v
}

pub fn dev_rescan(announce: bool) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        let new = scan_drives();
        let old = std::mem::replace(&mut *DRIVES.lock().unwrap(), new.clone());
        if announce {
            for d in new.iter().filter(|d| !old.iter().any(|o| o.letter == d.letter)) {
                unsafe { extra::toast(&format!("Plugged in: {} ({}:) · {} free", d.label, d.letter, monitor::bytes(d.free)), Some(Act::Mod("devices"))) };
            }
            for d in old.iter().filter(|o| !new.iter().any(|d| d.letter == o.letter)) {
                unsafe { extra::toast(&format!("Removed: {} ({}:)", d.label, d.letter), Some(Act::Mod("devices"))) };
            }
        }
        unsafe { pop::refresh_open() };
        DIRTY_MORE.store(true, Relaxed);
    });
}

/// WM_DEVICECHANGE: a volume arrives or leaves.
pub fn device_change(wp: usize) {
    if (wp == 0x8000 || wp == 0x8004) && present("devices") {
        dev_rescan(true);
    }
}

/// Clean eject (like “Safely Remove Hardware”).
unsafe fn eject(letter: char) -> Result<(), String> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::*;
    use windows::Win32::System::IO::DeviceIoControl;
    let num = |h: HANDLE| -> Option<(u32, u32)> {
        let mut o = [0u32; 3];
        let mut n = 0u32;
        DeviceIoControl(h, 0x002D_1080, None, 0, Some(o.as_mut_ptr() as *mut c_void), 12, Some(&mut n), None).ok()?;
        Some((o[0], o[1]))
    };
    let h = open_volume(letter).ok_or("volume not found")?;
    let target = num(h);
    let _ = CloseHandle(h);
    let target = target.ok_or("disk number not found")?;
    let guid = windows::core::GUID::from_u128(0x53f56307_b6bf_11d0_94f2_00a0c91efb8b);
    let set = SetupDiGetClassDevsW(Some(&guid), PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE).map_err(|_| "disk list unavailable")?;
    let mut devinst = None;
    for i in 0.. {
        let mut ifd = SP_DEVICE_INTERFACE_DATA { cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
        if SetupDiEnumDeviceInterfaces(set, None, &guid, i, &mut ifd).is_err() {
            break;
        }
        let mut buf = vec![0u32; 256];
        let det = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
        (*det).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
        let mut dd = SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
        if SetupDiGetDeviceInterfaceDetailW(set, &ifd, Some(det), (buf.len() * 4) as u32, None, Some(&mut dd)).is_err() {
            continue;
        }
        let path = PCWSTR((*det).DevicePath.as_ptr());
        use windows::Win32::Storage::FileSystem::*;
        if let Ok(hd) = CreateFileW(path, 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) {
            let n = num(hd);
            let _ = CloseHandle(hd);
            if n == Some(target) {
                devinst = Some(dd.DevInst);
                break;
            }
        }
    }
    let _ = SetupDiDestroyDeviceInfoList(set);
    let devinst = devinst.ok_or("device not found")?;
    let mut parent = 0u32;
    if CM_Get_Parent(&mut parent, devinst, 0) != CR_SUCCESS {
        return Err("parent not found".into());
    }
    let mut last = String::new();
    for _ in 0..3 {
        let mut veto = PNP_VETO_TYPE(0);
        let mut name = [0u16; 260];
        if CM_Request_Device_EjectW(parent, Some(&mut veto), Some(&mut name), 0) == CR_SUCCESS && veto.0 == 0 {
            return Ok(());
        }
        last = if veto.0 != 0 { "the device is in use".into() } else { "refused by Windows".into() };
        std::thread::sleep(Duration::from_millis(300));
    }
    Err(last)
}

fn dev_draw(c: &mut Canvas, p: &str, x: f32, w: f32) {
    let g = DRIVES.lock().unwrap();
    let d = g.first();
    match p {
        "dev.icon" => {
            glyph(c, x, w, "\u{E88E}", if d.is_some() { text() } else { dim() });
            if g.len() > 1 {
                let (bx, by) = (x + w - 9.0, ISL_Y + 10.0);
                c.circle(bx, by, 6.5, hex(accent()), 1.0);
                c.text_box(&g.len().to_string(), 9.0, true, hex("#FFFFFF"), bx - 6.5, by - 6.5, 13.0, 13.0, Align::Center);
            }
        }
        "dev.name" => match d {
            Some(d) => cap_val(c, x, w, &format!("USB ({}:)", d.letter), &d.label, text()),
            None => cap_val(c, x, w, "USB", "None", muted()),
        },
        "dev.free" => match d {
            Some(d) => {
                let pc = if d.total > 0 { 100.0 - d.free as f64 / d.total as f64 * 100.0 } else { 0.0 };
                cap_val(c, x, w, "Free", &monitor::bytes(d.free), pct_color(pc));
            }
            None => cap_val(c, x, w, "Free", "—", muted()),
        },
        _ => {}
    }
}

pub const DEV_W: i32 = 440;
pub fn dev_size() -> (i32, i32) {
    let n = DRIVES.lock().unwrap().len().max(1) as i32;
    (DEV_W, 62 + n * 70 + 62)
}

pub fn dev_panel(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    let g = DRIVES.lock().unwrap().clone();
    let busy = *DEV_BUSY.lock().unwrap();
    c.text_box("Devices", 16.0, true, hex(text()), 20.0, 12.0, w - 40.0, 24.0, Align::Left);
    let sub = if g.is_empty() { "No USB drive plugged in".to_string() } else { format!("{} USB storage device{}", g.len(), if g.len() != 1 { "s" } else { "" }) };
    c.text_box(&sub, 11.0, false, hex(muted()), 20.0, 36.0, w - 40.0, 16.0, Align::Left);
    for (i, d) in g.iter().enumerate() {
        let y = 62.0 + i as f32 * 70.0;
        let hv = matches!(hover, Some(PAct::DevOpen(k)) | Some(PAct::DevEject(k)) if k == i);
        c.fill_rrect(12.0, y, w - 24.0, 64.0, 10.0, hex(if hv { accent() } else { ov() }), if hv { 0.10 } else { 0.05 });
        c.fill_rrect(22.0, y + 10.0, 34.0, 34.0, 9.0, hex(accent()), 0.16);
        c.text_box("\u{E88E}", 15.0, false, hex(accent()), 22.0, y + 10.0, 34.0, 34.0, Align::Center);
        let tx = 66.0;
        let tw = w - tx - 100.0;
        c.text_box(&c.fit(&format!("{} ({}:)", d.label, d.letter), 12.5, true, tw), 12.5, true, hex(text()), tx, y + 6.0, tw, 18.0, Align::Left);
        if !d.model.is_empty() {
            c.text_box(&c.fit(&d.model, 10.0, false, tw), 10.0, false, hex(muted()), tx, y + 23.0, tw, 14.0, Align::Left);
        }
        let used = if d.total > 0 { 1.0 - d.free as f32 / d.total as f32 } else { 0.0 };
        c.fill_rrect(tx, y + 42.0, tw, 5.0, 2.5, hex(ov()), 0.12);
        c.fill_rrect(tx, y + 42.0, (tw * used).max(5.0), 5.0, 2.5, hex(pct_color(used as f64 * 100.0)), 1.0);
        c.text_box(&format!("{} free of {}", monitor::bytes(d.free), monitor::bytes(d.total)), 9.5, false, hex(muted()), tx, y + 47.0, tw, 14.0, Align::Left);
        // buttons: open, eject
        for (k, act) in [PAct::DevOpen(i), PAct::DevEject(i)].iter().enumerate() {
            let bx = w - 92.0 + k as f32 * 38.0;
            let by = y + 16.0;
            let hb = hover == Some(*act);
            let red = k == 1 && hb;
            c.fill_rrect(bx, by, 32.0, 32.0, 8.0, hex(if red { "#E5484D" } else if hb { accent() } else { ov() }), if red { 0.85 } else if hb { 0.25 } else { 0.08 });
            if k == 0 {
                c.text_box("\u{E838}", 13.0, false, hex(text()), bx, by, 32.0, 32.0, Align::Center);
            } else if busy == Some(d.letter) {
                c.text_box("…", 13.0, true, hex(text()), bx, by, 32.0, 32.0, Align::Center);
            } else {
                eject_icon(c, bx + 16.0, by + 16.0, if red { "#FFFFFF" } else { text() });
            }
            rects.push((Rect4 { x: bx, y: by, w: 32.0, h: 32.0 }, *act));
        }
    }
    if g.is_empty() {
        c.text_box("Plug in a USB drive: it will show up here with its free space.", 11.0, false, hex(dim()), 20.0, 70.0, w - 40.0, 40.0, Align::Left);
    }
    let by = h - 50.0;
    let bw = button(c, rects, 20.0, by, "This PC", PAct::Url("shell:MyComputerFolder"), hover, false);
    button(c, rects, 20.0 + bw + 10.0, by, "Windows devices", PAct::Url("ms-settings:connecteddevices"), hover, false);
}

// =====================================================================
//  Sun
// =====================================================================
/// Local time - UTC offset, in minutes.
fn tz_minutes() -> i32 {
    unsafe {
        let (l, u) = (GetLocalTime(), GetSystemTime());
        let lm = l.wHour as i32 * 60 + l.wMinute as i32;
        let um = u.wHour as i32 * 60 + u.wMinute as i32;
        let mut d = lm - um;
        if d > 840 {
            d -= 1440;
        } else if d < -720 {
            d += 1440;
        }
        d
    }
}

/// (sunrise, sunset, solar noon) in local minutes; angle 90.833° (sunrise) or 96° (civil dawn).
fn sun_times(lat: f64, lon: f64, doy: u32, zenith: f64) -> Option<(f64, f64, f64)> {
    let g = 2.0 * std::f64::consts::PI / 365.0 * (doy as f64 - 1.0);
    let eq = 229.18 * (0.000075 + 0.001868 * g.cos() - 0.032077 * g.sin() - 0.014615 * (2.0 * g).cos() - 0.040849 * (2.0 * g).sin());
    let decl = 0.006918 - 0.399912 * g.cos() + 0.070257 * g.sin() - 0.006758 * (2.0 * g).cos() + 0.000907 * (2.0 * g).sin() - 0.002697 * (3.0 * g).cos() + 0.00148 * (3.0 * g).sin();
    let la = lat.to_radians();
    let cos_ha = zenith.to_radians().cos() / (la.cos() * decl.cos()) - la.tan() * decl.tan();
    let tz = tz_minutes() as f64;
    let noon = 720.0 - 4.0 * lon - eq + tz;
    if !(-1.0..=1.0).contains(&cos_ha) {
        return None; // polar day or night
    }
    let ha = cos_ha.acos().to_degrees();
    Some((720.0 - 4.0 * (lon + ha) - eq + tz, 720.0 - 4.0 * (lon - ha) - eq + tz, noon))
}

fn hm(m: f64) -> String {
    let m = m.rem_euclid(1440.0).round() as i32;
    format!("{}:{:02}", m / 60, m % 60)
}

struct Sun {
    rise: f64,
    set: f64,
    noon: f64,
    dawn: Option<f64>,
    dusk: Option<f64>,
    now: f64,
    tomorrow_rise: f64,
}

fn sun() -> Option<Sun> {
    let (lat, lon) = {
        let c = CFG.lock().unwrap();
        (c.lat?, c.lon?)
    };
    let t = local_time();
    let doy = day_of_year(&t);
    let (rise, set, noon) = sun_times(lat, lon, doy, 90.833)?;
    let civ = sun_times(lat, lon, doy, 96.0);
    let tomorrow_rise = sun_times(lat, lon, doy % 365 + 1, 90.833).map(|s| s.0).unwrap_or(rise);
    Some(Sun { rise, set, noon, dawn: civ.map(|c| c.0), dusk: civ.map(|c| c.1), now: t.wHour as f64 * 60.0 + t.wMinute as f64 + t.wSecond as f64 / 60.0, tomorrow_rise })
}

fn sun_draw(c: &mut Canvas, p: &str, x: f32, w: f32) {
    let Some(s) = sun() else {
        cap_val(c, x, w, "Sun", "—", muted());
        return;
    };
    let day = s.now >= s.rise && s.now < s.set;
    match p {
        "sun.next" => {
            if s.now < s.rise {
                cap_val(c, x, w, "\u{2191} Sunrise", &hm(s.rise), "#F2B84B");
            } else if day {
                cap_val(c, x, w, "\u{2193} Sunset", &hm(s.set), "#E8A07A");
            } else {
                cap_val(c, x, w, "\u{2191} Sunrise", &hm(s.tomorrow_rise), "#F2B84B");
            }
        }
        "sun.both" => {
            let bw = 12.0 + c.measure("00:00", 11.0, true);
            let bx = x + ((w - bw) / 2.0).max(0.0);
            for (k, (sym, v, col)) in [("\u{2191}", s.rise, "#F2B84B"), ("\u{2193}", s.set, "#E8A07A")].iter().enumerate() {
                let y = ISL_Y + 2.0 + if k == 0 { ROW1 } else { ROW2 };
                c.text_box(sym, 10.5, true, hex(col), bx, y, 10.0, ROW_H, Align::Center);
                c.text_box(&hm(*v), 11.0, k == 0, hex(if k == 0 { text() } else { muted() }), bx + 12.0, y, w, ROW_H, Align::Left);
            }
        }
        "sun.len" => {
            let l = (s.set - s.rise).max(0.0);
            cap_val(c, x, w, "Day", &format!("{}h{:02}", (l / 60.0) as i32, (l % 60.0) as i32), text());
        }
        "sun.arc" => {
            let (cx, by, r) = (x + w / 2.0, ISL_Y + ISL_H - 10.0, (w / 2.0 - 5.0).min(16.0));
            let n = 24;
            let pts: Vec<(f32, f32)> = (0..=n).map(|i| {
                let a = std::f32::consts::PI * (1.0 - i as f32 / n as f32);
                (cx + r * a.cos(), by - r * a.sin())
            }).collect();
            c.polyline(&pts, hex(muted()), 0.5, 1.2);
            c.line(cx - r - 3.0, by, cx + r + 3.0, by, hex(muted()), 0.5, 1.0);
            if day {
                let f = ((s.now - s.rise) / (s.set - s.rise)).clamp(0.0, 1.0) as f32;
                let a = std::f32::consts::PI * (1.0 - f);
                c.circle(cx + r * a.cos(), by - r * a.sin(), 4.5, hex("#F2B84B"), 1.0);
            } else {
                c.circle(cx, by + 4.0, 3.0, hex("#B8B8F0"), 0.8);
            }
        }
        _ => {}
    }
}

fn sun_tip() -> String {
    let Some(s) = sun() else { return "Sun\nChoose a city (Weather widget) to compute sunrise and sunset".into() };
    let l = (s.set - s.rise).max(0.0);
    let mut t = format!("Sun · {}\nSunrise {} · sunset {}\nDay length {}h{:02} · solar noon {}", CFG.lock().unwrap().city, hm(s.rise), hm(s.set), (l / 60.0) as i32, (l % 60.0) as i32, hm(s.noon));
    if let (Some(a), Some(b)) = (s.dawn, s.dusk) {
        t += &format!("\nDawn {} · dusk {}", hm(a), hm(b));
    }
    if s.now < s.rise {
        let m = s.rise - s.now;
        t += &format!("\nSunrise in {}h{:02}", (m / 60.0) as i32, (m % 60.0) as i32);
    } else if s.now < s.set {
        let m = s.set - s.now;
        t += &format!("\nSunset in {}h{:02}", (m / 60.0) as i32, (m % 60.0) as i32);
    }
    t
}

// =====================================================================
//  Time progress
// =====================================================================
/// (day, week, month, year) in %.
fn progress() -> [f64; 4] {
    let t = local_time();
    let secs = t.wHour as f64 * 3600.0 + t.wMinute as f64 * 60.0 + t.wSecond as f64;
    let day = secs / 86400.0;
    let wd = if t.wDayOfWeek == 0 { 6.0 } else { t.wDayOfWeek as f64 - 1.0 };
    let dim = days_in_month(t.wYear as i32, t.wMonth) as f64;
    let diy = if is_leap(t.wYear as i32) { 366.0 } else { 365.0 };
    [day * 100.0, (wd + day) / 7.0 * 100.0, (t.wDay as f64 - 1.0 + day) / dim * 100.0, (day_of_year(&t) as f64 - 1.0 + day) / diy * 100.0]
}

fn prog_draw(c: &mut Canvas, p: &str, x: f32, w: f32) {
    if p == "prog.num" {
        let t = local_time();
        cap_val(c, x, w, "Wk", &iso_week(&t).to_string(), accent());
        return;
    }
    let pr = progress();
    let (k, label, col) = match p {
        "prog.day" => (0, "Day", "#4CC2FF"),
        "prog.week" => (1, "Wk", "#3DBE7A"),
        "prog.month" => (2, "Month", "#A78BFA"),
        _ => (3, "", "#E8A07A"),
    };
    let year = local_time().wYear.to_string();
    let label = if k == 3 { year.as_str() } else { label };
    let v = pr[k];
    let (bx, bw) = (x + 5.0, w - 10.0);
    c.text_box(label, 9.5, true, hex(col), bx, ISL_Y + 5.0, bw, 14.0, Align::Left);
    c.text_box(&format!("{}%", v.floor() as i32), 9.5, false, hex(muted()), bx, ISL_Y + 5.0, bw, 14.0, Align::Right);
    let by = ISL_Y + 24.0;
    c.fill_rrect(bx, by, bw, 6.0, 3.0, hex(ov()), 0.12);
    c.fill_rrect(bx, by, (bw * (v / 100.0) as f32).max(6.0), 6.0, 3.0, hex(col), 1.0);
}

fn prog_tip() -> String {
    let pr = progress();
    let t = local_time();
    let diy = if is_leap(t.wYear as i32) { 366 } else { 365 };
    format!(
        "Time progress\nDay {:.1} % · week {:.1} %\nMonth {:.1} % · year {:.2} %\nWeek {} · day {} of {} · {} days left",
        pr[0], pr[1], pr[2], pr[3], iso_week(&t), day_of_year(&t), diy, diy - day_of_year(&t)
    )
}

// =====================================================================
//  Stopwatch
// =====================================================================
struct Chrono {
    start: Option<Instant>,
    acc: Duration,
    laps: Vec<Duration>,
}
static CHRONO: Mutex<Chrono> = Mutex::new(Chrono { start: None, acc: Duration::ZERO, laps: Vec::new() });

fn chrono_now(c: &Chrono) -> Duration {
    c.acc + c.start.map(|s| s.elapsed()).unwrap_or_default()
}

fn dur(d: Duration, tenths: bool) -> String {
    let s = d.as_secs();
    let base = if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) };
    if tenths && s < 3600 {
        format!("{}.{}", base, d.subsec_millis() / 100)
    } else {
        base
    }
}

fn chrono_toggle() {
    let mut c = CHRONO.lock().unwrap();
    match c.start.take() {
        Some(s) => c.acc += s.elapsed(),
        None => c.start = Some(Instant::now()),
    }
}
fn chrono_lap() {
    let mut c = CHRONO.lock().unwrap();
    if c.start.is_some() {
        let t = chrono_now(&c);
        let prev: Duration = c.laps.iter().sum();
        c.laps.push(t.saturating_sub(prev));
    }
}
fn chrono_reset() {
    *CHRONO.lock().unwrap() = Chrono { start: None, acc: Duration::ZERO, laps: Vec::new() };
}

fn chrono_draw(c: &mut Canvas, p: &str, x: f32, w: f32) {
    let ch = CHRONO.lock().unwrap();
    let t = chrono_now(&ch);
    let run = ch.start.is_some();
    match p {
        "chrono.time" => {
            let cap = if run { "\u{25B6} Stopwatch" } else if t.is_zero() { "Stopwatch" } else { "\u{23F8} Pause" };
            cap_val(c, x, w, cap, &dur(t, false), if run { accent() } else if t.is_zero() { muted() } else { text() });
        }
        "chrono.lap" => match ch.laps.last() {
            Some(l) => cap_val(c, x, w, &format!("Lap {}", ch.laps.len()), &dur(*l, false), text()),
            None => cap_val(c, x, w, "Lap", "—", muted()),
        },
        _ => {}
    }
}

fn chrono_tip() -> String {
    let ch = CHRONO.lock().unwrap();
    let mut t = format!("Stopwatch · {}\nClick: {} · right click: lap, reset", dur(chrono_now(&ch), true), if ch.start.is_some() { "pause" } else { "start" });
    let n = ch.laps.len();
    for (i, l) in ch.laps.iter().enumerate().rev().take(6) {
        t += &format!("\nLap {}: {}", i + 1, dur(*l, true));
    }
    if n > 6 {
        t += &format!("\n… and {} more", n - 6);
    }
    t
}

// =====================================================================
//  Notes
// =====================================================================
static NOTE: Mutex<Option<String>> = Mutex::new(None);

fn note_path() -> std::path::PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_default().join("notes.txt")
}

fn note_get() -> String {
    let mut g = NOTE.lock().unwrap();
    if g.is_none() {
        *g = Some(std::fs::read_to_string(note_path()).unwrap_or_default());
    }
    g.clone().unwrap_or_default()
}

fn note_set(s: String) {
    let _ = std::fs::write(note_path(), &s);
    *NOTE.lock().unwrap() = Some(s);
    DIRTY_MORE.store(true, Relaxed);
}

/// Typing in the Notes panel (WM_CHAR).
pub unsafe fn note_chr(ch: u32) {
    let mut s = note_get();
    match ch {
        8 => {
            s.pop();
        }
        13 => s.push('\n'),
        22 => {
            // Ctrl+V
            if let Some(t) = clip_text() {
                s.push_str(&t.replace("\r\n", "\n"));
            }
        }
        23 => {
            // Ctrl+Backspace (0x7F) or Ctrl+W: deletes the last word
            let t = s.trim_end().len();
            s.truncate(t);
            while s.chars().last().map(|c| !c.is_whitespace()).unwrap_or(false) {
                s.pop();
            }
        }
        127 => {
            let t = s.trim_end().len();
            s.truncate(t);
            while s.chars().last().map(|c| !c.is_whitespace()).unwrap_or(false) {
                s.pop();
            }
        }
        9 => s.push_str("    "),
        c if c >= 32 => {
            if let Some(c) = char::from_u32(c) {
                s.push(c);
            }
        }
        _ => return,
    }
    if s.chars().count() <= 20_000 {
        note_set(s);
    }
}

unsafe fn clip_text() -> Option<String> {
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    OpenClipboard(Some(hbar())).ok()?;
    let r = (|| {
        let h = GetClipboardData(13).ok()?;
        let p = GlobalLock(HGLOBAL(h.0)) as *const u16;
        if p.is_null() {
            return None;
        }
        let mut n = 0;
        while *p.add(n) != 0 && n < 200_000 {
            n += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
        let _ = GlobalUnlock(HGLOBAL(h.0));
        Some(s)
    })();
    let _ = CloseClipboard();
    r
}

pub const NOTE_SIZE: (i32, i32) = (440, 420);

pub fn note_panel(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    let s = note_get();
    c.text_box("Notes", 16.0, true, hex(text()), 20.0, 12.0, w - 40.0, 24.0, Align::Left);
    let n = s.chars().count();
    c.text_box(&format!("Saved automatically · {} character{}", n, if n != 1 { "s" } else { "" }), 11.0, false, hex(muted()), 20.0, 36.0, w - 40.0, 16.0, Align::Left);
    let (fx, fy, fw, fh) = (16.0, 60.0, w - 32.0, h - 60.0 - 64.0);
    c.fill_rrect(fx, fy, fw, fh, 10.0, hex(ov()), 0.06);
    c.stroke_rrect(fx + 0.5, fy + 0.5, fw - 1.0, fh - 1.0, 10.0, hex(accent()), 0.6, 1.2);
    // lines (automatic wrapping), the end of the text is shown
    let px = 12.5;
    let lh = 19.0;
    let maxw = fw - 24.0;
    let mut lines: Vec<String> = Vec::new();
    for para in s.split('\n') {
        if para.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut cur = String::new();
        for ch in para.chars() {
            cur.push(ch);
            if c.measure(&cur, px, false) > maxw {
                // cut at the last space if possible
                let cut = cur.rfind(' ').filter(|&i| i > 0);
                match cut {
                    Some(i) => {
                        lines.push(cur[..i].to_string());
                        cur = cur[i + 1..].to_string();
                    }
                    None => {
                        let last = cur.pop().unwrap_or(' ');
                        lines.push(std::mem::take(&mut cur));
                        cur.push(last);
                    }
                }
            }
        }
        lines.push(cur);
    }
    let fit = ((fh - 16.0) / lh) as usize;
    let start = lines.len().saturating_sub(fit);
    let mut y = fy + 8.0;
    for l in &lines[start..] {
        c.text_box(l, px, false, hex(text()), fx + 12.0, y, maxw, lh, Align::Left);
        y += lh;
    }
    if s.is_empty() {
        c.text_box("Type your note… (Ctrl+V to paste)", px, false, hex(dim()), fx + 12.0, fy + 8.0, maxw, lh, Align::Left);
    }
    // cursor at the end
    let last = lines.last().cloned().unwrap_or_default();
    let cx = fx + 12.0 + c.measure(&last, px, false) + 1.0;
    let cy = fy + 8.0 + (lines.len() - start).saturating_sub(1) as f32 * lh;
    c.fill_rrect(cx, cy + 3.0, 1.5, lh - 6.0, 0.5, hex(accent()), 1.0);
    let by = h - 50.0;
    let bw = button(c, rects, 20.0, by, "Copy all", PAct::NoteCopy, hover, false);
    button(c, rects, 20.0 + bw + 10.0, by, "Open the file", PAct::NoteFile, hover, false);
}

fn note_draw(c: &mut Canvas, p: &str, x: f32, w: f32) {
    match p {
        "note.icon" => glyph(c, x, w, "\u{E70B}", text()),
        "note.text" => {
            let s = note_get();
            let first = s.lines().map(|l| l.trim()).find(|l| !l.is_empty()).unwrap_or("");
            if first.is_empty() {
                cap_val(c, x, w, "Note", "empty", muted());
            } else {
                cap_val(c, x, w, "Note", first, text());
            }
        }
        _ => {}
    }
}

// =====================================================================
//  Breaks (20-20-20)
// =====================================================================
struct Breaks {
    since: Option<Instant>,
    on: bool,
}
static BRK: Mutex<Breaks> = Mutex::new(Breaks { since: None, on: true });

fn brk_minutes() -> u64 {
    CFG.lock().unwrap().opts.iter().find(|o| o.0 == "brk.min").and_then(|o| o.1.first()).and_then(|v| v.parse().ok()).unwrap_or(20)
}
fn brk_set_minutes(m: u64) {
    {
        let mut c = CFG.lock().unwrap();
        match c.opts.iter_mut().find(|o| o.0 == "brk.min") {
            Some(o) => o.1 = vec![m.to_string()],
            None => c.opts.push(("brk.min".into(), vec![m.to_string()])),
        }
    }
    save_cfg();
}

fn idle_secs() -> u64 {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    unsafe {
        let mut li = LASTINPUTINFO { cbSize: 8, dwTime: 0 };
        if !GetLastInputInfo(&mut li).as_bool() {
            return 0;
        }
        (windows::Win32::System::SystemInformation::GetTickCount().wrapping_sub(li.dwTime) / 1000) as u64
    }
}

/// (elapsed seconds, interval in seconds, active)
fn brk_state() -> (u64, u64, bool) {
    let b = BRK.lock().unwrap();
    (b.since.map(|s| s.elapsed().as_secs()).unwrap_or(0), brk_minutes() * 60, b.on)
}

fn brk_draw(c: &mut Canvas, p: &str, x: f32, w: f32) {
    let (el, iv, on) = brk_state();
    let left = iv.saturating_sub(el);
    let f = if iv > 0 { el as f64 / iv as f64 } else { 0.0 };
    let col = if !on { dim() } else if left < 120 { "#F5A524" } else { "#3DBE7A" };
    match p {
        "brk.ring" => {
            let cx = x + w / 2.0;
            let cy = ISL_Y + ISL_H / 2.0;
            ring(c, cx, cy, 12.0, if on { f * 100.0 } else { 0.0 }, col);
            let t = if on { format!("{}", (left + 59) / 60) } else { "–".into() };
            c.text_box(&t, 9.5, true, hex(if on { text() } else { muted() }), cx - 12.0, cy - 8.0, 24.0, 16.0, Align::Center);
        }
        "brk.time" => {
            if on {
                cap_val(c, x, w, "Break in", &format!("{} min", (left + 59) / 60), col);
            } else {
                cap_val(c, x, w, "Breaks", "off", muted());
            }
        }
        _ => {}
    }
}

fn brk_tick() {
    let (on, since) = {
        let b = BRK.lock().unwrap();
        (b.on, b.since)
    };
    if !on {
        return;
    }
    let iv = brk_minutes() * 60;
    // away for 5 min: the break already happened
    if since.is_none() || idle_secs() >= 300 {
        BRK.lock().unwrap().since = Some(Instant::now());
        return;
    }
    if since.map(|s| s.elapsed().as_secs() >= iv).unwrap_or(false) {
        BRK.lock().unwrap().since = Some(Instant::now());
        unsafe {
            let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONINFORMATION);
            extra::toast(&format!("Break! {} min of screen time: look far away (20 ft) for 20 seconds", iv / 60), Some(Act::Mod("breaks")));
        }
    }
}

fn brk_tip() -> String {
    let (el, iv, on) = brk_state();
    if !on {
        return "Breaks off\nClick to turn the reminder back on".into();
    }
    format!(
        "Breaks · every {} min\nNext in {} min (screen time {} min)\n20-20-20 rule: every 20 min, look 20 ft away for 20 s\nThe counter restarts if you step away for 5 min · wheel = interval",
        iv / 60,
        (iv.saturating_sub(el) + 59) / 60,
        el / 60
    )
}

// =====================================================================
//  System info card (neofetch style)
// =====================================================================
fn os_info() -> (String, String) {
    static CACHE: OnceLock<(String, String)> = OnceLock::new();
    CACHE.get_or_init(|| os_info_read()).clone()
}

fn os_info_read() -> (String, String) {
    unsafe {
        let k = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
        let build: u32 = monitor::reg_str(k, w!("CurrentBuild")).and_then(|b| b.parse().ok()).unwrap_or(0);
        let ubr = monitor::reg_dword(k, w!("UBR")).unwrap_or(0);
        let mut name = monitor::reg_str(k, w!("ProductName")).unwrap_or_else(|| "Windows".into());
        if build >= 22000 {
            name = name.replace("Windows 10", "Windows 11");
        }
        let dv = monitor::reg_str(k, w!("DisplayVersion")).unwrap_or_default();
        (format!("{}{}", name, if dv.is_empty() { String::new() } else { format!(" {}", dv) }), format!("NT 10.0.{}.{}", build, ubr))
    }
}

/// “Win 11 24H2”: without the edition, for the bar.
fn os_short() -> String {
    let (os, _) = os_info();
    let mut it = os.split_whitespace();
    let (a, b) = (it.next().unwrap_or("Windows"), it.next().unwrap_or(""));
    let dv = os.split_whitespace().last().filter(|l| l.len() <= 5 && l.chars().any(|c| c.is_ascii_digit()) || *l == "Dev" || *l == "Beta" || *l == "Canary").unwrap_or("");
    format!("{} {} {}", if a == "Windows" { "Win" } else { a }, b, dv).trim().to_string()
}

fn user_host() -> String {
    format!("{}@{}", std::env::var("USERNAME").unwrap_or_default().to_lowercase(), std::env::var("COMPUTERNAME").unwrap_or_default().to_lowercase())
}

fn display_info() -> String {
    use windows::Win32::Graphics::Gdi::{EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS};
    unsafe {
        let mut dm = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
        if EnumDisplaySettingsW(PCWSTR::null(), ENUM_CURRENT_SETTINGS, &mut dm).as_bool() {
            let scale = windows::Win32::UI::HiDpi::GetDpiForSystem() as f32 / 96.0 * 100.0;
            format!("{} × {} at {} Hz · scale {:.0} %", dm.dmPelsWidth, dm.dmPelsHeight, dm.dmDisplayFrequency, scale)
        } else {
            String::new()
        }
    }
}

fn fetch_lines() -> Vec<(&'static str, String)> {
    let (os, kernel) = os_info();
    let m = MON.lock().unwrap();
    let mut v = vec![("OS", os), ("Kernel", kernel), ("Uptime", widgets::uptime().1)];
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(m.cores.len());
    v.push(("Processor", format!("{}{}", m.cpu_name, if m.phys > 0 { format!(" ({}c/{}t)", m.phys, threads) } else { String::new() })));
    if !m.gpu_name.is_empty() {
        v.push(("Graphics card", format!("{}{}", m.gpu_name, if m.vram_total > 0 { format!(" · {}", monitor::bytes(m.vram_total)) } else { String::new() })));
    }
    if m.ram_total > 0 {
        v.push(("Memory", format!("{} / {} ({} %)", monitor::bytes(m.ram_used), monitor::bytes(m.ram_total), rd(m.ram_used as f64 / m.ram_total as f64 * 100.0))));
    }
    drop(m);
    v.push(("Screen", display_info()));
    unsafe {
        use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        let (mut a, mut t, mut f) = (0u64, 0u64, 0u64);
        if GetDiskFreeSpaceExW(w!("C:\\"), Some(&mut a), Some(&mut t), Some(&mut f)).is_ok() && t > 0 {
            v.push(("Disk C:", format!("{} / {} ({} % free)", monitor::bytes(t - a), monitor::bytes(t), rd(a as f64 / t as f64 * 100.0))));
        }
    }
    v.push(("Theme", format!("{} · accent {}", if widgets::windows_dark() { "dark" } else { "light" }, accent())));
    v.push(("Bar", format!("OxiTaskBar {} (Rust)", env!("CARGO_PKG_VERSION"))));
    v
}

pub const FETCH_W: i32 = 620;
pub fn fetch_size() -> (i32, i32) {
    (FETCH_W, 62 + fetch_lines().len() as i32 * 22 + 40 + 62)
}

pub fn fetch_panel(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    let lines = fetch_lines();
    // logo
    let lx = 105.0;
    win_logo(c, lx, 52.0 + lines.len() as f32 * 11.0, 120.0, ["#4CC2FF", "#3DBE7A", "#F5A524", "#E5484D"]);
    let tx = 215.0;
    let uh = user_host();
    c.text_box(&uh, 15.0, true, hex(accent()), tx, 16.0, w - tx - 20.0, 24.0, Align::Left);
    c.fill_rrect(tx, 42.0, c.measure(&uh, 15.0, true), 1.5, 0.5, hex(muted()), 0.6);
    let mut y = 52.0;
    for (k, v) in &lines {
        c.text_box(k, 11.5, true, hex(accent()), tx, y, 120.0, 22.0, Align::Left);
        c.text_box(&c.fit(v, 11.5, false, w - tx - 140.0), 11.5, false, hex(text()), tx + 120.0, y, w - tx - 140.0, 22.0, Align::Left);
        y += 22.0;
    }
    // terminal-style palette
    let cols = ["#1E1E2E", "#E5484D", "#3DBE7A", "#F5A524", "#4CC2FF", "#A78BFA", "#2EC4B6", "#E8E8E8"];
    for (i, col) in cols.iter().enumerate() {
        c.fill_rrect(tx + i as f32 * 26.0, y + 10.0, 22.0, 14.0, 3.0, hex(col), 1.0);
    }
    let by = h - 50.0;
    let bw = button(c, rects, 20.0, by, "Copy", PAct::FetchCopy, hover, false);
    button(c, rects, 20.0 + bw + 10.0, by, "System information", PAct::Url("ms-settings:about"), hover, false);
}

fn fetch_text() -> String {
    let mut t = format!("{}\n", user_host());
    for (k, v) in fetch_lines() {
        t += &format!("{}: {}\n", k, v);
    }
    t
}

fn fetch_draw(c: &mut Canvas, p: &str, x: f32, w: f32) {
    match p {
        "fetch.logo" => win_logo(c, x + w / 2.0, ISL_Y + ISL_H / 2.0, 17.0, ["#4CC2FF", "#3DBE7A", "#F5A524", "#E5484D"]),
        "fetch.user" => {
            let uh = user_host();
            let (u, hst) = uh.split_once('@').unwrap_or((&uh, ""));
            cap_val(c, x, w, u, &format!("@{}", hst), accent());
        }
        "fetch.os" => {
            cap_val(c, x, w, "System", &os_short(), text());
        }
        _ => {}
    }
}

// =====================================================================
//  Shared hooks
// =====================================================================
static DIRTY_MORE: AtomicBool = AtomicBool::new(false);

fn present(id: &str) -> bool {
    live_items().iter().any(|x| x == id)
}

pub fn draw_elem(c: &mut Canvas, p: &str, x: f32, w: f32) {
    match p.split('.').next().unwrap_or("") {
        "dev" => dev_draw(c, p, x, w),
        "sun" => sun_draw(c, p, x, w),
        "prog" => prog_draw(c, p, x, w),
        "chrono" => chrono_draw(c, p, x, w),
        "note" => note_draw(c, p, x, w),
        "brk" => brk_draw(c, p, x, w),
        "fetch" => fetch_draw(c, p, x, w),
        _ => {}
    }
}

pub fn tip(id: &str) -> Option<String> {
    Some(match id {
        "devices" => {
            let g = DRIVES.lock().unwrap();
            if g.is_empty() {
                "Devices\nNo USB drive · click for details".into()
            } else {
                let mut t = String::from("USB devices");
                for d in g.iter() {
                    t += &format!("\n{} ({}:) · {} free of {}", d.label, d.letter, monitor::bytes(d.free), monitor::bytes(d.total));
                }
                t + "\nClick: open, eject"
            }
        }
        "sun" => sun_tip(),
        "progress" => prog_tip(),
        "chrono" => chrono_tip(),
        "notes" => {
            let s = note_get();
            if s.trim().is_empty() {
                "Notes\nClick to write".into()
            } else {
                let l: Vec<&str> = s.lines().filter(|l| !l.trim().is_empty()).take(6).collect();
                format!("Notes\n{}", l.join("\n"))
            }
        }
        "breaks" => brk_tip(),
        "fetch" => format!("{}\n{}", user_host(), os_info().0),
        _ => return None,
    })
}

/// Click on a widget of this module; false if the id is not ours.
pub unsafe fn click(id: &'static str) -> bool {
    let a = Act::Mod(id);
    match id {
        "devices" => {
            dev_rescan(false);
            pop::toggle_panel(Panel::Devices, a);
        }
        "notes" => pop::toggle_panel(Panel::Notes, a),
        "fetch" => pop::toggle_panel(Panel::Fetch, a),
        "chrono" => {
            chrono_toggle();
            redraw();
        }
        "breaks" => {
            let on = {
                let mut b = BRK.lock().unwrap();
                b.on = !b.on;
                b.since = Some(Instant::now());
                b.on
            };
            redraw();
            extra::toast(if on { "Break reminder on" } else { "Break reminder off" }, Some(a));
        }
        "sun" | "progress" => extra::show_hover(a),
        _ => return false,
    }
    true
}

pub unsafe fn wheel(id: &str, d: f32) -> bool {
    match id {
        "breaks" => {
            let m = (brk_minutes() as i64 + if d > 0.0 { 5 } else { -5 }).clamp(5, 120) as u64;
            brk_set_minutes(m);
            redraw();
            extra::show_hover(Act::Mod("breaks"));
            true
        }
        _ => false,
    }
}

/// Menu entries (ids 600 to 699).
pub unsafe fn menu(id: &str) -> Vec<extra::MItem> {
    use extra::MItem;
    let mut v = Vec::new();
    match id {
        "chrono" => {
            let run = CHRONO.lock().unwrap().start.is_some();
            v.push(MItem::header("STOPWATCH"));
            v.push(MItem::new(if run { "Pause" } else { "Start" }, 600).g(if run { "\u{E769}" } else { "\u{E768}" }));
            v.push(MItem::new("Lap", 601).g("\u{E916}"));
            v.push(MItem::new("Reset", 602).g("\u{E72C}"));
            v.push(MItem::sep());
        }
        "breaks" => {
            let cur = brk_minutes();
            v.push(MItem::header("BREAK REMINDER"));
            for (k, m) in [20u64, 30, 45, 60, 90].iter().enumerate() {
                v.push(MItem::new(&format!("Every {} min", m), 610 + k as u32).chk(cur == *m));
            }
            v.push(MItem::new("Start over", 616).g("\u{E72C}"));
            v.push(MItem::sep());
        }
        "devices" => {
            let g = DRIVES.lock().unwrap().clone();
            if !g.is_empty() {
                v.push(MItem::header("EJECT"));
                for (k, d) in g.iter().enumerate().take(8) {
                    v.push(MItem::new(&format!("{} ({}:)", d.label, d.letter), 620 + k as u32).g("\u{E7E8}"));
                }
                v.push(MItem::sep());
            }
        }
        "notes" => {
            v.push(MItem::new("Open in Notepad", 630).g("\u{E8A7}"));
            v.push(MItem::sep());
        }
        _ => {}
    }
    v
}

pub unsafe fn menu_action(id: u32) {
    match id {
        600 => chrono_toggle(),
        601 => chrono_lap(),
        602 => chrono_reset(),
        610..=614 => brk_set_minutes([20, 30, 45, 60, 90][(id - 610) as usize]),
        616 => BRK.lock().unwrap().since = Some(Instant::now()),
        620..=627 => {
            if let Some(d) = DRIVES.lock().unwrap().get((id - 620) as usize).cloned() {
                start_eject(d);
            }
        }
        630 => {
            note_set(note_get());
            let _ = std::process::Command::new("notepad.exe").arg(note_path()).spawn();
        }
        _ => {}
    }
    redraw();
}

fn start_eject(d: Drive) {
    *DEV_BUSY.lock().unwrap() = Some(d.letter);
    unsafe { pop::refresh_open() };
    std::thread::spawn(move || unsafe {
        let r = eject(d.letter);
        *DEV_BUSY.lock().unwrap() = None;
        match r {
            Ok(()) => extra::toast(&format!("{} ({}:) can be safely removed", d.label, d.letter), Some(Act::Mod("devices"))),
            Err(e) => extra::toast(&format!("Cannot eject: {}", e), Some(Act::Mod("devices"))),
        }
        dev_rescan(false);
    });
}

pub unsafe fn action(a: PAct) {
    match a {
        PAct::DevOpen(i) => {
            if let Some(d) = DRIVES.lock().unwrap().get(i).cloned() {
                pop::close(0);
                open_url(&format!("{}:\\", d.letter));
            }
        }
        PAct::DevEject(i) => {
            if let Some(d) = DRIVES.lock().unwrap().get(i).cloned() {
                start_eject(d);
            }
        }
        PAct::NoteCopy => {
            launcher::copy_text(&note_get());
            extra::toast("Note copied", None);
        }
        PAct::NoteFile => {
            pop::close(0);
            note_set(note_get());
            let _ = std::process::Command::new("notepad.exe").arg(note_path()).spawn();
        }
        PAct::FetchCopy => {
            launcher::copy_text(&fetch_text());
            extra::toast("System info copied", None);
        }
        _ => {}
    }
}

/// Called on every widget timer tick; returns true if a redraw is needed.
pub fn tick(present: &[String], n: i32) -> bool {
    let has = |id: &str| present.iter().any(|p| p == id);
    if has("breaks") {
        brk_tick();
    }
    if has("devices") {
        static INIT: AtomicBool = AtomicBool::new(false);
        if !INIT.swap(true, Relaxed) || n % 15 == 0 {
            // up-to-date free space (copy in progress…)
            let mut g = DRIVES.lock().unwrap();
            for d in g.iter_mut() {
                let root = wide(&format!("{}:\\", d.letter));
                let (mut a, mut t, mut f) = (0u64, 0u64, 0u64);
                if unsafe { windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(PCWSTR(root.as_ptr()), Some(&mut a), Some(&mut t), Some(&mut f)) }.is_ok() {
                    d.free = a;
                }
            }
            if g.is_empty() && n % 60 == 0 || n == 0 {
                drop(g);
                dev_rescan(false);
            }
        }
    }
    DIRTY_MORE.swap(false, Relaxed)
}

/// Display fingerprint (the bar is only redrawn when it changes).
pub fn sig(id: &str) -> String {
    match id {
        "devices" => format!("D{:?}", DRIVES.lock().unwrap().iter().map(|d| (d.letter, d.free / 104857600)).collect::<Vec<_>>()),
        "sun" | "progress" => {
            let t = local_time();
            format!("S{}{}", t.wHour, t.wMinute)
        }
        "chrono" => {
            let c = CHRONO.lock().unwrap();
            format!("C{}{}{}", chrono_now(&c).as_secs(), c.start.is_some(), c.laps.len())
        }
        "breaks" => {
            let (el, iv, on) = brk_state();
            format!("B{}{}{}", el / 60, iv, on)
        }
        "notes" => format!("N{}", note_get().len()),
        _ => String::new(),
    }
}

/// Preview in the gallery.
pub fn preview(c: &mut Canvas, id: &str, cx: f32, cy: f32) -> bool {
    match id {
        "devices" => c.text_box("\u{E88E}", 20.0, false, hex(text()), cx - 20.0, cy - 15.0, 40.0, 30.0, Align::Center),
        "sun" => {
            c.text_box("\u{2191} 7:58", 11.0, true, hex("#F2B84B"), cx - 30.0, cy - 16.0, 60.0, 15.0, Align::Center);
            c.text_box("\u{2193} 17:02", 11.0, false, hex("#E8A07A"), cx - 30.0, cy + 1.0, 60.0, 15.0, Align::Center);
        }
        "progress" => {
            for (k, (v, col)) in [(0.62f32, "#4CC2FF"), (0.92, "#E8A07A")].iter().enumerate() {
                let y = cy - 9.0 + k as f32 * 12.0;
                c.fill_rrect(cx - 30.0, y, 60.0, 6.0, 3.0, hex(ov()), 0.12);
                c.fill_rrect(cx - 30.0, y, 60.0 * v, 6.0, 3.0, hex(col), 1.0);
            }
        }
        "chrono" => c.text_box("1:24.7", 14.0, true, hex(accent()), cx - 34.0, cy - 10.0, 68.0, 20.0, Align::Center),
        "notes" => c.text_box("\u{E70B}", 20.0, false, hex(text()), cx - 20.0, cy - 15.0, 40.0, 30.0, Align::Center),
        "breaks" => {
            ring(c, cx, cy, 12.0, 65.0, "#3DBE7A");
            c.text_box("7", 9.5, true, hex(text()), cx - 12.0, cy - 8.0, 24.0, 16.0, Align::Center);
        }
        "fetch" => win_logo(c, cx, cy, 24.0, ["#4CC2FF", "#3DBE7A", "#F5A524", "#E5484D"]),
        _ => return false,
    }
    true
}

/// Test render: some sample data.
pub fn demo() {
    *DRIVES.lock().unwrap() = vec![
        Drive { letter: 'E', label: "USB drive".into(), model: "SanDisk Ultra".into(), total: 32_000_000_000, free: 21_500_000_000 },
        Drive { letter: 'F', label: "Backups".into(), model: "WD Elements".into(), total: 2_000_000_000_000, free: 380_000_000_000 },
    ];
    *NOTE.lock().unwrap() = Some("Groceries: bread, milk, coffee\nCall the garage before Friday\n\nIdeas for the bar: a widget for colleagues' time zones, a countdown…".into());
}
