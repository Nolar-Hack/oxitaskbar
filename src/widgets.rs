//! Monitoring and utility widgets: processor, cores, memory, GPU, disks, Wi-Fi, Ethernet,
//! latency, network graph, uptime, IP address, heaviest process, microphone,
//! audio output, dark mode, screenshot, lock, clipboard, emoji, cryptocurrencies,
//! moon phase, world clock, shortcuts (Task Manager, files, terminal,
//! calculator, settings, Bluetooth).
use crate::*;
use monitor::{bits, bytes, MON};

/// (id, name, description) for the gallery.
pub const IDS: &[(&str, &str, &str)] = &[
    ("cpu", "Processor", "Load, actual frequency"),
    ("cores", "Cores", "Load of each core"),
    ("ram", "Memory", "RAM usage"),
    ("gpu", "Graphics card", "Load, temperature"),
    ("disk", "Disks", "Activity, read/write"),
    ("wifi", "Wi-Fi", "Network, Wi-Fi speed"),
    ("ethernet", "Ethernet", "Cable, wired speed"),
    ("traffic", "Network traffic", "Speeds, graph, latency, IP"),
    ("apps", "Applications", "CPU, memory, GPU per app"),
    ("ping", "Latency", "Ping to the internet"),
    ("netgraph", "Network graph", "↓ ↑ graphs over 60 s"),
    ("topproc", "Active process", "Heaviest on CPU"),
    ("uptime", "Uptime", "Since startup"),
    ("ip", "IP address", "Local IP · click = copy"),
    ("mic", "Microphone", "Mute / unmute the microphone"),
    ("audioout", "Audio output", "Headset, speakers… click = next"),
    ("darkmode", "Dark mode", "Windows light / dark theme"),
    ("screenshot", "Screenshot", "Screenshot (Win+Shift+S)"),
    ("lock", "Lock", "Lock the session"),
    ("clipboard", "Clipboard", "Clipboard history"),
    ("emoji", "Emoji", "Emoji panel (Win+.)"),
    ("crypto", "Crypto", "Bitcoin and Ethereum in €"),
    ("moon", "Moon", "Moon phase"),
    ("worldclock", "World clock", "New York, Tokyo…"),
    ("taskmgr", "Task Manager", "Ctrl+Shift+Esc"),
    ("files", "Files", "File Explorer"),
    ("terminal", "Terminal", "Windows Terminal"),
    ("calc", "Calculator", "Open the calculator"),
    ("settings", "Settings", "Windows Settings"),
    ("bluetooth", "Bluetooth", "Bluetooth devices"),
];

pub fn is_widget(id: &str) -> bool {
    IDS.iter().any(|m| m.0 == id)
}

fn row(k: usize) -> f32 {
    ISL_Y + 2.0 + if k == 0 { ROW1 } else { ROW2 }
}

/// Discreet label on the left, value on the right.
fn lv(c: &mut Canvas, x: f32, w: f32, k: usize, label: &str, val: &str, col: &str, bold: bool) {
    if !label.is_empty() {
        c.text_box(label, 10.5, false, hex(muted()), x, row(k), w, ROW_H, Align::Left);
    }
    c.text_box(val, 11.5, bold, hex(col), x, row(k), w, ROW_H, if label.is_empty() { Align::Left } else { Align::Right });
}

pub fn spark(c: &mut Canvas, vals: &[f32], x: f32, y: f32, w: f32, h: f32, max: f32, col: &str, fill: bool) {
    if vals.len() < 2 || max <= 0.0 {
        return;
    }
    let step = w / (monitor::HIST - 1) as f32;
    let off = monitor::HIST.saturating_sub(vals.len());
    let pts: Vec<(f32, f32)> = vals.iter().enumerate().map(|(i, v)| (x + (i + off) as f32 * step, y + h - (v.max(0.0) / max).clamp(0.0, 1.0) * h)).collect();
    if fill {
        let mut poly = pts.clone();
        poly.push((pts[pts.len() - 1].0, y + h));
        poly.push((pts[0].0, y + h));
        c.fill_poly(&poly, hex(col), 0.20);
    }
    c.polyline(&pts, hex(col), 1.0, 1.4);
}

pub fn temp_color(t: f32) -> &'static str {
    if t >= 85.0 {
        "#E5484D"
    } else if t >= 70.0 {
        "#F5A524"
    } else {
        "#3DBE7A"
    }
}
pub fn ping_color(ms: f32) -> &'static str {
    if ms >= 120.0 {
        "#E5484D"
    } else if ms >= 50.0 {
        "#F5A524"
    } else {
        "#3DBE7A"
    }
}

pub fn ghz(mhz: f32) -> String {
    if mhz >= 1000.0 {
        format!("{:.2} GHz", mhz / 1000.0)
    } else {
        format!("{:.0} MHz", mhz)
    }
}

pub fn uptime() -> (u64, String) {
    let s = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() } / 1000;
    let (d, h, m) = (s / 86400, (s % 86400) / 3600, (s % 3600) / 60);
    (s, if d > 0 { format!("{} d {} h", d, h) } else if h > 0 { format!("{} h {:02}", h, m) } else { format!("{} min", m) })
}

fn local_ip() -> (String, &'static str) {
    let m = MON.lock().unwrap();
    for (i, k) in [(&m.eth, "Ethernet"), (&m.wifi, "Wi-Fi")] {
        if let Some(i) = i.as_ref().filter(|i| i.up && !i.ipv4.is_empty()) {
            return (i.ipv4.clone(), k);
        }
    }
    (String::new(), "")
}

// ---------- moon ----------
/// (phase 0..1: 0 new, 0.5 full; illumination 0..1)
pub fn moon_phase() -> (f64, f64) {
    let jd = data::now() as f64 / 86400.0 + 2440587.5;
    let p = ((jd - 2451550.1) / 29.530588853).rem_euclid(1.0);
    (p, (1.0 - (2.0 * std::f64::consts::PI * p).cos()) / 2.0)
}
pub fn moon_name(p: f64) -> &'static str {
    match ((p * 8.0) + 0.5) as usize % 8 {
        0 => "New moon",
        1 => "Waxing crescent",
        2 => "First quarter",
        3 => "Waxing gibbous",
        4 => "Full moon",
        5 => "Waning gibbous",
        6 => "Last quarter",
        _ => "Waning crescent",
    }
}
pub fn draw_moon(c: &mut Canvas, cx: f32, cy: f32, r: f32, p: f64) {
    c.circle(cx, cy, r, hex(ov()), 0.16);
    let k = (2.0 * std::f64::consts::PI * p).cos() as f32 * r;
    let s = if p < 0.5 { 1.0 } else { -1.0 };
    let mut pts: Vec<(f32, f32)> = Vec::new();
    for i in 0..=24 {
        let t = (-90.0 + 180.0 * i as f32 / 24.0).to_radians();
        pts.push((cx + s * r * t.cos(), cy + r * t.sin()));
    }
    for i in (0..=24).rev() {
        let t = (-90.0 + 180.0 * i as f32 / 24.0).to_radians();
        pts.push((cx + s * k * t.cos(), cy + r * t.sin()));
    }
    c.fill_poly(&pts, hex("#F1E6B8"), 1.0);
}

// ---------- world clock ----------
const ZONES: [(&str, &str, &str); 6] = [
    ("NY", "New York", "Eastern Standard Time"),
    ("TYO", "Tokyo", "Tokyo Standard Time"),
    ("LON", "London", "GMT Standard Time"),
    ("SF", "San Francisco", "Pacific Standard Time"),
    ("SYD", "Sydney", "AUS Eastern Standard Time"),
    ("UTC", "Universal time", "UTC"),
];
fn zone_time(key: &str) -> Option<(u16, u16, u16)> {
    use windows::Win32::System::Time::*;
    unsafe {
        let utc = windows::Win32::System::SystemInformation::GetSystemTime();
        if key == "UTC" {
            return Some((utc.wHour, utc.wMinute, utc.wDayOfWeek));
        }
        let mut i = 0u32;
        loop {
            let mut d = DYNAMIC_TIME_ZONE_INFORMATION::default();
            if EnumDynamicTimeZoneInformation(i, &mut d) != 0 {
                return None;
            }
            i += 1;
            let name = String::from_utf16_lossy(&d.TimeZoneKeyName[..d.TimeZoneKeyName.iter().position(|&c| c == 0).unwrap_or(0)]);
            if name == key {
                let mut l = windows::Win32::Foundation::SYSTEMTIME::default();
                SystemTimeToTzSpecificLocalTimeEx(Some(&d), &utc, &mut l).ok()?;
                return Some((l.wHour, l.wMinute, l.wDayOfWeek));
            }
        }
    }
}
fn zone_cache() -> Vec<(String, String)> {
    // time zones are recomputed at most once every 20 s (registry enumeration)
    static C: Mutex<(Option<Instant>, Vec<(String, String)>)> = Mutex::new((None, Vec::new()));
    let mut g = C.lock().unwrap();
    if g.0.map(|t| t.elapsed().as_secs() < 20).unwrap_or(false) {
        return g.1.clone();
    }
    let now = unsafe { GetLocalTime() };
    let v: Vec<(String, String)> = ZONES
        .iter()
        .map(|(s, _, k)| {
            let t = zone_time(k).map(|(h, m, d)| {
                let delta = if d == now.wDayOfWeek { "" } else if (d + 7 - now.wDayOfWeek) % 7 == 1 { " +1" } else { " −1" };
                format!("{:02}:{:02}{}", h, m, delta)
            });
            (s.to_string(), t.unwrap_or_else(|| "--:--".into()))
        })
        .collect();
    *g = (Some(Instant::now()), v.clone());
    v
}

// ---------- crypto ----------
#[derive(Clone, Copy, Default)]
pub struct Coin {
    pub eur: f64,
    pub change: f64,
}
pub static CRYPTO: Mutex<(Coin, Coin, bool)> = Mutex::new((Coin { eur: 0.0, change: 0.0 }, Coin { eur: 0.0, change: 0.0 }, false));
static CRYPTO_ON: AtomicBool = AtomicBool::new(false);
fn crypto_start() {
    if CRYPTO_ON.swap(true, Relaxed) {
        return;
    }
    std::thread::spawn(|| loop {
        if let Some(b) = net::get("https://api.coingecko.com/api/v3/simple/price?ids=bitcoin,ethereum&vs_currencies=eur&include_24hr_change=true", 8000) {
            if let Ok(j) = serde_json::from_str::<serde_json::Value>(&b) {
                let coin = |k: &str| Coin { eur: j[k]["eur"].as_f64().unwrap_or(0.0), change: j[k]["eur_24h_change"].as_f64().unwrap_or(0.0) };
                let (btc, eth) = (coin("bitcoin"), coin("ethereum"));
                if btc.eur > 0.0 {
                    *CRYPTO.lock().unwrap() = (btc, eth, true);
                    notify();
                }
            }
        }
        std::thread::sleep(Duration::from_secs(300));
    });
}
pub fn euros(v: f64) -> String {
    let n = v.round() as i64;
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('\u{202F}');
        }
        out.push(ch);
    }
    out + " €"
}

// ---------- dark mode ----------
const PERSO: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
pub fn windows_dark() -> bool {
    use windows::Win32::System::Registry::*;
    let mut v = 1u32;
    let mut sz = 4u32;
    unsafe {
        let _ = RegGetValueW(HKEY_CURRENT_USER, PERSO, w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut c_void), Some(&mut sz));
    }
    v == 0
}
unsafe fn set_windows_dark(dark: bool) {
    use windows::Win32::System::Registry::*;
    let v: u32 = if dark { 0 } else { 1 };
    for name in [w!("AppsUseLightTheme"), w!("SystemUsesLightTheme")] {
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, PERSO, name, REG_DWORD.0, Some(&v as *const u32 as *const c_void), 4);
    }
    std::thread::spawn(|| {
        let s = w!("ImmersiveColorSet");
        let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(s.as_ptr() as isize), SMTO_ABORTIFHUNG, 300, None);
    });
}

// =====================================================================
//  Widths, drawing, previews, tooltips
// =====================================================================
pub fn width(id: &str) -> f32 {
    match id {
        "cpu" | "gpu" => 62.0,
        "ram" => 66.0,
        "disk" => 72.0,
        "cores" => {
            let n = MON.lock().unwrap().cores.len().max(4);
            (n as f32 * 5.0 + 10.0).max(ICON_W)
        }
        "wifi" => 108.0,
        "ethernet" => 100.0,
        "ping" => 58.0,
        "netgraph" => 96.0,
        "topproc" => 92.0,
        "uptime" => 64.0,
        "ip" => 98.0,
        "audioout" => 120.0,
        "crypto" => 92.0,
        "worldclock" => 84.0,
        "bluetooth" => {
            if bt::main_dev().and_then(|d| d.battery).is_some() {
                58.0
            } else {
                ICON_W
            }
        }
        _ => ICON_W,
    }
}

pub fn is_icon(id: &str) -> bool {
    width(id) <= ICON_W
}

pub fn draw(c: &mut Canvas, id: &str, x: f32, w: f32, hv: bool) {
    let cy = ISL_Y + ISL_H / 2.0;
    if hv {
        if w <= ICON_W {
            hover_icon(c, x, w, None);
        } else {
            hover_text(c, x, w);
        }
    }
    let glyph = |c: &mut Canvas, g: &str, col: &str| c.text_box(g, GLYPH_PX, false, hex(col), x, ISL_Y, w, ISL_H, Align::Center);
    match id {
        "cpu" => {
            let m = MON.lock().unwrap();
            lv(c, x, w, 0, "CPU", &format!("{}%", rd(m.cpu as f64)), pct_color(m.cpu as f64), true);
            lv(c, x, w, 1, "", &if m.mhz > 0.0 { ghz(m.mhz) } else { "—".into() }, muted(), false);
        }
        "ram" => {
            let m = MON.lock().unwrap();
            let p = if m.ram_total > 0 { m.ram_used as f64 / m.ram_total as f64 * 100.0 } else { 0.0 };
            lv(c, x, w, 0, "RAM", &format!("{}%", rd(p)), pct_color(p), true);
            lv(c, x, w, 1, "", &format!("{:.1} GB", m.ram_used as f64 / 1073741824.0), muted(), false);
        }
        "gpu" => {
            let m = MON.lock().unwrap();
            lv(c, x, w, 0, "GPU", &format!("{}%", rd(m.gpu as f64)), pct_color(m.gpu as f64), true);
            match m.gpu_temp {
                Some(t) => lv(c, x, w, 1, "", &format!("{:.0} °C", t), temp_color(t), false),
                None => lv(c, x, w, 1, "", &bytes(m.vram_used), muted(), false),
            }
        }
        "disk" => {
            let m = MON.lock().unwrap();
            lv(c, x, w, 0, "Disk", &format!("{}%", rd(m.disk_active as f64)), pct_color(m.disk_active as f64), true);
            lv(c, x, w, 1, "", &mods::speed(m.disk_r + m.disk_w), muted(), false);
        }
        "cores" => {
            let m = MON.lock().unwrap();
            let n = m.cores.len().max(1);
            let bw = 3.0;
            let step = (w - 10.0) / n as f32;
            let (top, hgt) = (ISL_Y + 9.0, ISL_H - 18.0);
            for (i, v) in m.cores.iter().enumerate() {
                let bx = x + 5.0 + i as f32 * step + (step - bw) / 2.0;
                c.fill_rrect(bx, top, bw, hgt, 1.5, hex(ov()), 0.10);
                let hh = (hgt * v / 100.0).max(1.5);
                c.fill_rrect(bx, top + hgt - hh, bw, hh, 1.5, hex(pct_color(*v as f64)), 1.0);
            }
        }
        "wifi" => {
            let m = MON.lock().unwrap();
            let (kind, sig) = *NET.lock().unwrap();
            let name = NETNAME.lock().unwrap().clone();
            let up = m.wifi.as_ref().map(|i| i.up).unwrap_or(false);
            icon_wifi(c, x + 13.0, cy + 1.0, if up { sig.max(20) } else { 0 }, up);
            let tx = x + 30.0;
            let t1 = if up { if name.is_empty() || kind != 2 { "Wi-Fi".to_string() } else { name } } else { "Wi-Fi".into() };
            c.text_box(&c.fit(&t1, 11.5, true, w - 30.0), 11.5, true, hex(if up { text() } else { muted() }), tx, row(0), w - 30.0, ROW_H, Align::Left);
            let t2 = match &m.wifi {
                Some(i) if i.up => format!("\u{2193}{}", mods::speed(i.down)),
                Some(_) => "disconnected".into(),
                None => "missing".into(),
            };
            c.text_box(&t2, 10.5, false, hex(muted()), tx, row(1), w - 30.0, ROW_H, Align::Left);
        }
        "ethernet" => {
            let m = MON.lock().unwrap();
            let up = m.eth.as_ref().map(|i| i.up).unwrap_or(false);
            icon_ethernet(c, x + 13.0, cy + 1.0);
            if !up {
                c.line(x + 4.0, cy + 10.0, x + 22.0, cy - 8.0, hex("#E5484D"), 0.9, 1.6);
            }
            let tx = x + 30.0;
            c.text_box("Ethernet", 11.5, true, hex(if up { text() } else { muted() }), tx, row(0), w - 30.0, ROW_H, Align::Left);
            let t2 = match &m.eth {
                Some(i) if i.up => format!("\u{2193}{}", mods::speed(i.down)),
                Some(_) => "unplugged".into(),
                None => "missing".into(),
            };
            c.text_box(&t2, 10.5, false, hex(muted()), tx, row(1), w - 30.0, ROW_H, Align::Left);
        }
        "ping" => {
            let m = MON.lock().unwrap();
            match m.ping {
                Some(p) => lv(c, x, w, 0, "", &format!("{:.0} ms", p), ping_color(p), true),
                None => lv(c, x, w, 0, "", if m.ping_sent == 0 { "…" } else { "lost" }, if m.ping_sent == 0 { muted() } else { "#E5484D" }, true),
            }
            let mx = m.ping_hist.iter().cloned().fold(20.0, f32::max);
            spark(c, &m.ping_hist, x, row(1) + 3.0, w, ROW_H - 6.0, mx, "#A78BFA", false);
        }
        "netgraph" => {
            let m = MON.lock().unwrap();
            let sum = |a: Option<&Vec<f32>>, b: Option<&Vec<f32>>| -> Vec<f32> {
                let e: Vec<f32> = Vec::new();
                let (a, b) = (a.unwrap_or(&e), b.unwrap_or(&e));
                let n = a.len().max(b.len());
                (0..n)
                    .map(|i| {
                        let ga = (i + a.len()).checked_sub(n).and_then(|j| a.get(j)).copied().unwrap_or(0.0);
                        let gb = (i + b.len()).checked_sub(n).and_then(|j| b.get(j)).copied().unwrap_or(0.0);
                        ga + gb
                    })
                    .collect()
            };
            let d = sum(m.wifi.as_ref().map(|i| &i.hd), m.eth.as_ref().map(|i| &i.hd));
            let u = sum(m.wifi.as_ref().map(|i| &i.hu), m.eth.as_ref().map(|i| &i.hu));
            let mx = d.iter().chain(u.iter()).cloned().fold(32768.0, f32::max);
            c.fill_rrect(x + 4.0, ISL_Y + 6.0, w - 8.0, ISL_H - 12.0, 6.0, hex(ov()), 0.05);
            spark(c, &d, x + 6.0, ISL_Y + 9.0, w - 12.0, ISL_H - 18.0, mx, "#4CC2FF", true);
            spark(c, &u, x + 6.0, ISL_Y + 9.0, w - 12.0, ISL_H - 18.0, mx, "#E8A07A", false);
        }
        "topproc" => {
            let m = MON.lock().unwrap();
            match m.top_cpu.first() {
                Some((n, p)) => {
                    c.text_box(&c.fit(n, 11.5, true, w), 11.5, true, hex(text()), x, row(0), w, ROW_H, Align::Left);
                    c.text_box(&format!("{:.0} % CPU", p), 10.5, false, hex(pct_color(*p as f64 * 2.0)), x, row(1), w, ROW_H, Align::Left);
                }
                None => {
                    c.text_box("Processes", 11.5, true, hex(muted()), x, row(0), w, ROW_H, Align::Left);
                    c.text_box("measuring…", 10.5, false, hex(muted()), x, row(1), w, ROW_H, Align::Left);
                }
            }
        }
        "uptime" => {
            let (_, s) = uptime();
            c.text_box(&s, 11.5, true, hex(text()), x, row(0), w, ROW_H, Align::Left);
            c.text_box("on", 10.5, false, hex(muted()), x, row(1), w, ROW_H, Align::Left);
        }
        "ip" => {
            let (ip, k) = local_ip();
            c.text_box(if ip.is_empty() { "—" } else { &ip }, 11.5, true, hex(text()), x, row(0), w, ROW_H, Align::Left);
            c.text_box(if k.is_empty() { "offline" } else { k }, 10.5, false, hex(muted()), x, row(1), w, ROW_H, Align::Left);
        }
        "mic" => {
            let (mute, has) = {
                let d = audio::DEVS.lock().unwrap();
                (d.mic_mute, d.has_mic)
            };
            glyph(c, "\u{E720}", if mute || !has { muted() } else { text() });
            if mute || !has {
                c.line(x + w / 2.0 - 8.0, cy - 8.0, x + w / 2.0 + 8.0, cy + 8.0, hex("#E5484D"), 1.0, 2.0);
            }
        }
        "audioout" => {
            let d = audio::DEVS.lock().unwrap();
            let cur = d.outs.iter().find(|o| o.default);
            let name = cur.map(|o| audio::short(&o.name)).unwrap_or_else(|| "No output".into());
            let g = cur.map(|o| audio::glyph(&o.name, false)).unwrap_or("\u{E7F5}");
            c.text_box(g, 14.0, false, hex(accent()), x, ISL_Y, 24.0, ISL_H, Align::Center);
            c.text_box(&c.fit(&name, 11.5, true, w - 28.0), 11.5, true, hex(text()), x + 26.0, row(0), w - 28.0, ROW_H, Align::Left);
            c.text_box(&format!("{} output{}", d.outs.len(), if d.outs.len() != 1 { "s" } else { "" }), 10.5, false, hex(muted()), x + 26.0, row(1), w - 28.0, ROW_H, Align::Left);
        }
        "darkmode" => {
            let dark = windows_dark();
            glyph(c, if dark { "\u{E708}" } else { "\u{E706}" }, if dark { "#A78BFA" } else { "#F5A524" });
        }
        "screenshot" => glyph(c, "\u{E722}", text()),
        "lock" => glyph(c, "\u{E72E}", text()),
        "clipboard" => glyph(c, "\u{E77F}", text()),
        "emoji" => glyph(c, "\u{E76E}", text()),
        "taskmgr" => glyph(c, "\u{E9D9}", text()),
        "files" => glyph(c, "\u{E8B7}", "#F5C542"),
        "terminal" => glyph(c, "\u{E756}", text()),
        "calc" => glyph(c, "\u{E8EF}", text()),
        "settings" => glyph(c, "\u{E713}", text()),
        "bluetooth" => match bt::main_dev() {
            Some(d) if d.battery.is_some() => {
                let p = d.battery.unwrap_or(0);
                let t = format!("{}%", p);
                let bw = 22.0 + c.measure(&t, 11.5, true);
                let bx = x + ((w - bw) / 2.0).max(0.0);
                c.text_box(d.kind, 14.0, false, hex(text()), bx, ISL_Y, 18.0, ISL_H, Align::Center);
                c.text_box(&t, 11.5, true, hex(if p <= 20 { bt::bat_color(p) } else { text() }), bx + 22.0, ISL_Y, w, ISL_H, Align::Left);
            }
            Some(_) => glyph(c, "\u{E702}", "#4CC2FF"),
            None => glyph(c, "\u{E702}", muted()),
        },
        "moon" => {
            let (p, _) = moon_phase();
            draw_moon(c, x + w / 2.0, cy, 8.5, p);
        }
        "crypto" => {
            crypto_start();
            let (btc, _, ok) = *CRYPTO.lock().unwrap();
            if ok {
                let col = if btc.change >= 0.0 { "#3DBE7A" } else { "#E5484D" };
                lv(c, x, w, 0, "BTC", &format!("{}{:.1}%", if btc.change >= 0.0 { "+" } else { "" }, btc.change), col, true);
                lv(c, x, w, 1, "", &euros(btc.eur), text(), false);
            } else {
                lv(c, x, w, 0, "BTC", "…", muted(), true);
            }
        }
        "worldclock" => {
            let z = zone_cache();
            for k in 0..2 {
                if let Some((s, t)) = z.get(k) {
                    c.text_box(s, 10.5, false, hex(muted()), x, row(k), 30.0, ROW_H, Align::Left);
                    c.text_box(t, 11.5, k == 0, hex(text()), x + 28.0, row(k), w - 28.0, ROW_H, Align::Left);
                }
            }
        }
        _ => {}
    }
}

pub fn preview(c: &mut Canvas, id: &str, cx: f32, cy: f32) {
    let g = match id {
        "cpu" | "ram" | "gpu" | "disk" => {
            let (l, v, col) = match id {
                "cpu" => ("CPU", "23%", "#3DBE7A"),
                "ram" => ("RAM", "41%", "#3DBE7A"),
                "gpu" => ("GPU", "67%", "#F5A524"),
                _ => ("Disk", "4%", "#3DBE7A"),
            };
            c.text_box(l, 10.5, false, hex(muted()), cx - 34.0, cy - 15.0, 68.0, 15.0, Align::Left);
            c.text_box(v, 11.5, true, hex(col), cx - 34.0, cy - 15.0, 68.0, 15.0, Align::Right);
            c.text_box(match id { "cpu" => "4.21 GHz", "ram" => "13.2 GB", "gpu" => "54 °C", _ => "12 MB/s" }, 10.5, false, hex(muted()), cx - 34.0, cy + 1.0, 68.0, 15.0, Align::Right);
            return;
        }
        "cores" => {
            for i in 0..12 {
                let v = [30.0, 80.0, 20.0, 55.0, 10.0, 95.0, 40.0, 25.0, 70.0, 15.0, 50.0, 35.0][i];
                let bx = cx - 33.0 + i as f32 * 5.5;
                c.fill_rrect(bx, cy - 13.0, 3.0, 26.0, 1.5, hex(ov()), 0.10);
                c.fill_rrect(bx, cy + 13.0 - 26.0 * v / 100.0, 3.0, 26.0 * v / 100.0, 1.5, hex(pct_color(v as f64)), 1.0);
            }
            return;
        }
        "netgraph" | "ping" | "traffic" => {
            let v: Vec<f32> = (0..60).map(|i| 40.0 + 30.0 * ((i as f32) / 5.0).sin() + (i % 7) as f32 * 3.0).collect();
            spark(c, &v, cx - 40.0, cy - 14.0, 80.0, 28.0, 100.0, if id == "ping" { "#A78BFA" } else { "#4CC2FF" }, id != "ping");
            return;
        }
        "wifi" => {
            icon_wifi(c, cx, cy + 2.0, 80, true);
            return;
        }
        "ethernet" => {
            icon_ethernet(c, cx, cy + 2.0);
            return;
        }
        "moon" => {
            draw_moon(c, cx, cy, 13.0, moon_phase().0);
            return;
        }
        "crypto" => {
            c.text_box("BTC +2.1%", 10.5, true, hex("#3DBE7A"), cx - 40.0, cy - 15.0, 80.0, 15.0, Align::Center);
            c.text_box("87 432 €", 10.5, false, hex(text()), cx - 40.0, cy + 1.0, 80.0, 15.0, Align::Center);
            return;
        }
        "worldclock" => {
            c.text_box("NY 03:12", 10.5, true, hex(text()), cx - 40.0, cy - 15.0, 80.0, 15.0, Align::Center);
            c.text_box("TYO 17:12", 10.5, false, hex(muted()), cx - 40.0, cy + 1.0, 80.0, 15.0, Align::Center);
            return;
        }
        "uptime" => "\u{E916}",
        "topproc" => "\u{E9D9}",
        "ip" => "\u{E968}",
        "mic" => "\u{E720}",
        "audioout" => "\u{E7F6}",
        "darkmode" => "\u{E708}",
        "screenshot" => "\u{E722}",
        "lock" => "\u{E72E}",
        "clipboard" => "\u{E77F}",
        "emoji" => "\u{E76E}",
        "taskmgr" => "\u{E9D9}",
        "files" => "\u{E8B7}",
        "terminal" => "\u{E756}",
        "calc" => "\u{E8EF}",
        "settings" => "\u{E713}",
        "bluetooth" => "\u{E702}",
        "apps" => "\u{E71D}",
        id => {
            if more::preview(c, id, cx, cy) {
                return;
            }
            "?"
        }
    };
    c.text_box(g, 20.0, false, hex(accent()), cx - 20.0, cy - 16.0, 40.0, 32.0, Align::Center);
}

pub fn tip(id: &str) -> Option<String> {
    if let Some(t) = parts::tip(id) {
        return Some(t);
    }
    let m = MON.lock().unwrap();
    Some(match id {
        "cpu" => format!(
            "{}\nLoad {} % (kernel {} %) · {}\n{} processes · {} threads · click for details",
            if m.cpu_name.is_empty() { "Processor" } else { &m.cpu_name },
            rd(m.cpu as f64),
            rd(m.kernel as f64),
            ghz(m.mhz),
            m.procs,
            m.threads
        ),
        "cores" => {
            let s: Vec<String> = m.cores.iter().enumerate().map(|(i, v)| format!("{}:{}", i, rd(*v as f64))).collect();
            format!("Load per core (%)\n{}", s.join("  "))
        }
        "ram" => format!(
            "Memory {} / {}\nCommitted {} / {} · cache {}",
            bytes(m.ram_used),
            bytes(m.ram_total),
            bytes(m.commit),
            bytes(m.commit_limit),
            bytes(m.cache)
        ),
        "gpu" => {
            let mut s = format!("{}\nLoad {} % · VRAM {} / {}", if m.gpu_name.is_empty() { "Graphics card" } else { &m.gpu_name }, rd(m.gpu as f64), bytes(m.vram_used), bytes(m.vram_total));
            if let Some(t) = m.gpu_temp {
                s += &format!("\n{:.0} °C", t);
                if let Some(f) = m.gpu_fan {
                    s += &format!(" · fan {} RPM", f);
                }
                if let Some(f) = m.gpu_mhz {
                    s += &format!(" · {}", ghz(f));
                }
            }
            s
        }
        "disk" => format!("Disks: activity {} %\nRead {} · write {}", rd(m.disk_active as f64), mods::speed(m.disk_r), mods::speed(m.disk_w)),
        "wifi" => match &m.wifi {
            Some(i) => format!(
                "{} · {}\n{}{}\n\u{2193} {}   \u{2191} {}",
                if NETNAME.lock().unwrap().is_empty() { "Wi-Fi".to_string() } else { NETNAME.lock().unwrap().clone() },
                if i.up { "connected" } else { "disconnected" },
                bits(i.speed),
                if i.ipv4.is_empty() { String::new() } else { format!(" · {}", i.ipv4) },
                mods::speed(i.down),
                mods::speed(i.upl)
            ),
            None => "No Wi-Fi adapter".into(),
        },
        "ethernet" => match &m.eth {
            Some(i) if i.up => format!("Ethernet connected · {}\n{}\n\u{2193} {}   \u{2191} {}", bits(i.speed), i.ipv4, mods::speed(i.down), mods::speed(i.upl)),
            Some(i) => format!("Ethernet: cable unplugged\n{}", i.desc),
            None => "No Ethernet adapter".into(),
        },
        "ping" => {
            let ok: Vec<f32> = m.ping_hist.iter().cloned().filter(|v| *v >= 0.0).collect();
            let avg = if ok.is_empty() { 0.0 } else { ok.iter().sum::<f32>() / ok.len() as f32 };
            let jit = if ok.len() > 1 { ok.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f32>() / (ok.len() - 1) as f32 } else { 0.0 };
            format!("Latency to 1.1.1.1\nAverage {:.0} ms · jitter {:.0} ms · lost {} / {}", avg, jit, m.ping_lost, m.ping_sent)
        }
        "netgraph" => "Network traffic over 60 s\nBlue: download · orange: upload".into(),
        "topproc" => {
            let s: Vec<String> = m.top_cpu.iter().take(5).map(|(n, p)| format!("{} {:.0} %", n, p)).collect();
            format!("Heaviest processes\n{}", if s.is_empty() { "measuring…".into() } else { s.join(" · ") })
        }
        "uptime" => {
            let (s, _) = uptime();
            format!("Up for {} d {} h {:02} min", s / 86400, (s % 86400) / 3600, (s % 3600) / 60)
        }
        "ip" => {
            drop(m);
            let (ip, k) = local_ip();
            let pubip = MON.lock().unwrap().public_ip.clone();
            format!("Local IP ({}): {}\nPublic IP: {}\nClick: copy the local IP", if k.is_empty() { "—" } else { k }, if ip.is_empty() { "—" } else { &ip }, if pubip.is_empty() { "…" } else { &pubip })
        }
        "mic" => {
            drop(m);
            let d = audio::DEVS.lock().unwrap();
            let name = d.ins.iter().find(|i| i.default).map(|i| i.name.clone()).unwrap_or_else(|| "No microphone".into());
            format!("{}\n{} · level {} %\nClick: mute/unmute · wheel: level", name, if d.mic_mute { "MUTED" } else { "active" }, rd(d.mic_level as f64 * 100.0))
        }
        "audioout" => {
            drop(m);
            let d = audio::DEVS.lock().unwrap();
            let name = d.outs.iter().find(|o| o.default).map(|o| o.name.clone()).unwrap_or_default();
            format!("Output: {}\nClick: next output · right click: choose · wheel: volume", name)
        }
        "darkmode" => format!("Windows in {} mode\nClick to switch", if windows_dark() { "dark" } else { "light" }),
        "screenshot" => "Screenshot\nArea, window or full screen (Win+Shift+S)".into(),
        "lock" => "Lock the session (Win+L)".into(),
        "clipboard" => {
            let n = clip::ST.lock().unwrap().items.len();
            if n == 0 { "Clipboard".into() } else { format!("Clipboard · {} item{}", n, if n != 1 { "s" } else { "" }) }
        }
        "emoji" => "Emoji and symbols (Win+.)".into(),
        "taskmgr" => "Task Manager (Ctrl+Shift+Esc)".into(),
        "files" => "File Explorer (Win+E)".into(),
        "terminal" => "Windows Terminal".into(),
        "calc" => "Calculator".into(),
        "settings" => "Windows Settings (Win+I)".into(),
        "bluetooth" => {
            let g = bt::BT.lock().unwrap();
            let mut t = String::from("Bluetooth");
            for d in g.devs.iter().filter(|d| d.connected) {
                t += &format!("\n{}{}", d.name, d.battery.map(|p| format!(" · {} %", p)).unwrap_or_default());
            }
            if !g.devs.iter().any(|d| d.connected) {
                t += "\nNo device connected";
            }
            t
        }
        "moon" => {
            let (p, ill) = moon_phase();
            let to_full = ((0.5 - p).rem_euclid(1.0) * 29.53).round();
            let to_new = ((1.0 - p).rem_euclid(1.0) * 29.53).round();
            format!("{} · {} % lit\nFull moon in {} d · new moon in {} d", moon_name(p), rd(ill * 100.0), to_full, to_new)
        }
        "crypto" => {
            let (b, e, ok) = *CRYPTO.lock().unwrap();
            if !ok {
                "Crypto prices\nloading…".into()
            } else {
                format!(
                    "Bitcoin {} ({:+.1} % 24 h)\nEthereum {} ({:+.1} % 24 h)\nSource: CoinGecko · updated every 5 min",
                    euros(b.eur),
                    b.change,
                    euros(e.eur),
                    e.change
                )
                
            }
        }
        "worldclock" => {
            let z = zone_cache();
            let lines: Vec<String> = ZONES.iter().zip(z.iter()).map(|(a, b)| format!("{} {}", a.1, b.1)).collect();
            format!("World clock\n{}", lines.join(" · "))
        }
        _ => return None,
    })
}

// =====================================================================
//  Actions
// =====================================================================
pub unsafe fn click(id: &'static str) {
    let a = Act::Mod(id);
    match id {
        "cpu" | "cores" | "topproc" | "uptime" => pop::toggle_panel(Panel::Sys, a),
        "apps" => pop::toggle_panel(Panel::Apps, a),
        "ram" => pop::toggle_panel(Panel::Mem, a),
        "gpu" => pop::toggle_panel(Panel::Gpu, a),
        "disk" => pop::toggle_panel(Panel::Disk, a),
        "wifi" | "ethernet" | "ping" | "netgraph" => pop::toggle_panel(Panel::Network, a),
        "ip" => {
            let (ip, _) = local_ip();
            if !ip.is_empty() {
                launcher::copy_text(&ip);
                extra::toast(&format!("Copied: {}", ip), Some(a));
            }
        }
        "mic" => {
            if let Some(m) = audio::toggle_mic() {
                redraw();
                extra::toast(if m { "Microphone muted" } else { "Microphone unmuted" }, Some(a));
            } else {
                extra::toast("No microphone detected", Some(a));
            }
        }
        "audioout" => match audio::cycle_output() {
            Some(n) => {
                redraw();
                extra::toast(&format!("Output: {}", audio::short(&n)), Some(a));
            }
            None => pop::toggle_panel(Panel::Volume, a),
        },
        "darkmode" => {
            let d = !windows_dark();
            set_windows_dark(d);
            redraw();
            extra::toast(if d { "Windows in dark mode" } else { "Windows in light mode" }, Some(a));
        }
        "screenshot" => open_url("ms-screenclip:"),
        "lock" => {
            let _ = windows::Win32::System::Shutdown::LockWorkStation();
        }
        "clipboard" => clip::open(),
        "emoji" => {
            focus_bar_screen();
            key_combo(&[VK_LWIN, VK_OEM_PERIOD])
        }
        "taskmgr" => key_combo(&[VK_CONTROL, VK_SHIFT, VK_ESCAPE]),
        "files" => open_url("explorer.exe"),
        "terminal" => open_url("wt.exe"),
        "calc" => open_url("calc.exe"),
        "settings" => open_url("ms-settings:"),
        "bluetooth" => {
            bt::refresh_soon();
            pop::toggle_panel(Panel::Bluetooth, Act::Mod("bluetooth"));
        }
        "crypto" => open_url("https://www.coingecko.com/en/coins/bitcoin"),
        "moon" | "worldclock" => extra::show_hover(a),
        _ => {
            more::click(id);
        }
    }
}

pub unsafe fn wheel(id: &str, d: f32) -> bool {
    match id {
        "mic" => {
            let lv = audio::DEVS.lock().unwrap().mic_level;
            audio::set_mic_level((lv + if d > 0.0 { 0.05 } else { -0.05 }).clamp(0.0, 1.0));
            extra::show_hover(Act::Mod("mic"));
            true
        }
        "audioout" => {
            adjust_volume(d * 0.02);
            redraw();
            true
        }
        _ => more::wheel(id, d),
    }
}

/// Menu entries (ids 280 to 299: audio devices).
pub unsafe fn menu(id: &str) -> Vec<extra::MItem> {
    use extra::MItem;
    let mut v = Vec::new();
    match id {
        "audioout" | "mic" => {
            audio::refresh();
            let d = audio::DEVS.lock().unwrap().clone();
            let (title, list, base) = if id == "mic" { ("MICROPHONE", &d.ins, 290) } else { ("AUDIO OUTPUT", &d.outs, 280) };
            v.push(MItem::header(title));
            for (k, o) in list.iter().take(10).enumerate() {
                v.push(MItem::new(&o.name, base + k as u32).chk(o.default));
            }
            if id == "mic" {
                v.push(MItem::new(if d.mic_mute { "Unmute the microphone" } else { "Mute the microphone" }, 299).g("\u{E720}"));
            }
            v.push(MItem::sep());
        }
        id => v.extend(more::menu(id)),
    }
    v
}

pub unsafe fn menu_action(id: u32) {
    match id {
        280..=289 => {
            let d = audio::DEVS.lock().unwrap().outs.get((id - 280) as usize).cloned();
            if let Some(o) = d {
                audio::set_default(&o.id);
                extra::toast(&format!("Output: {}", audio::short(&o.name)), None);
            }
        }
        290..=298 => {
            let d = audio::DEVS.lock().unwrap().ins.get((id - 290) as usize).cloned();
            if let Some(o) = d {
                audio::set_default(&o.id);
                extra::toast(&format!("Microphone: {}", audio::short(&o.name)), None);
            }
        }
        299 => click("mic"),
        _ => {}
    }
}

/// What the shown widgets ask for (see monitor::WANT).
pub fn wants(present: &[String]) -> u32 {
    let has = |ids: &[&str]| present.iter().any(|p| ids.contains(&p.as_str()));
    let mut w = 0;
    if has(&["gpu"]) {
        w |= monitor::W_GPU;
    }
    if has(&["disk"]) {
        w |= monitor::W_DISK;
    }
    if has(&["ping"]) {
        w |= monitor::W_PING;
    }
    if has(&["topproc"]) {
        w |= monitor::W_TOP;
    }
    if has(&["cpu", "cores", "ram"]) {
        w |= monitor::W_CPU;
    }
    if has(&["wifi", "ethernet", "traffic", "netgraph", "ip"]) {
        w |= monitor::W_NET;
    }
    if has(&["ip", "wifi", "ethernet"]) {
        w |= monitor::W_IP;
    }
    w
}

/// Fingerprint of what the widgets show: the bar is only redrawn when it changes.
pub fn signature(present: &[String]) -> String {
    let m = MON.lock().unwrap();
    let mut s = String::new();
    for id in present {
        use std::fmt::Write;
        let _ = match id.as_str() {
            "cpu" => write!(s, "c{}{}{:?}", rd(m.cpu as f64), (m.mhz / 10.0) as i32, m.thermal.map(|t| t as i32)),
            "cores" => write!(s, "k{:?}", m.cores.iter().map(|v| (v / 4.0) as i32).collect::<Vec<_>>()),
            "ram" => write!(s, "r{}", m.ram_used / 104857600),
            "gpu" => write!(s, "g{}{:?}{}{:?}{:?}", rd(m.gpu as f64), m.gpu_temp.map(|t| t as i32), m.vram_used / 104857600, m.gpu_fan, m.gpu_power.map(|p| p as i32)),
            "disk" => write!(s, "d{}{}{}", rd(m.disk_active as f64), mods::speed(m.disk_r), mods::speed(m.disk_w)),
            "wifi" | "ethernet" | "ip" => write!(
                s,
                "n{:?}{}{}{}{}",
                m.wsig.as_ref().map(|w| (w.quality, w.rssi, w.channel)),
                m.wifi.as_ref().map(|i| mods::speed(i.down)).unwrap_or_default(),
                m.eth.as_ref().map(|i| mods::speed(i.down)).unwrap_or_default(),
                m.wifi.as_ref().map(|i| i.up).unwrap_or(false),
                m.eth.as_ref().map(|i| i.up).unwrap_or(false)
            ),
            "netgraph" => write!(s, "G{}", m.wifi.as_ref().map(|i| i.hd.len()).unwrap_or(0) + m.eth.as_ref().map(|i| i.hd.len()).unwrap_or(0)),
            "ping" => write!(s, "p{:?}{}", m.ping.map(|p| p as i32), m.ping_sent),
            "topproc" => write!(s, "t{:?}", m.top_cpu.first().map(|(n, p)| (n.clone(), *p as i32))),
            "uptime" => write!(s, "u{}", uptime().1),
            "worldclock" => write!(s, "w{}", unsafe { GetLocalTime() }.wMinute),
            "crypto" => write!(s, "x{}", CRYPTO.lock().unwrap().0.eur as i64),
            "bluetooth" => write!(s, "b{:?}", bt::main_dev().map(|d| (d.name, d.battery))),
            "apps" => write!(
                s,
                "a{:?}{:?}{:?}",
                apps::top(1).map(|a| (a.name, a.cpu as i32)),
                apps::top(2).map(|a| (a.name, a.mem / 104857600)),
                apps::top(3).map(|a| (a.name, a.gpu as i32))
            ),
            "darkmode" => write!(s, "m{}", windows_dark()),
            "mic" | "audioout" => {
                let d = audio::DEVS.lock().unwrap();
                write!(s, "a{}{}{}", d.mic_mute, d.outs.iter().position(|o| o.default).unwrap_or(99), d.outs.len())
            }
            id => {
                let x = more::sig(id);
                s.push_str(&x);
                Ok(())
            }
        };
    }
    s
}


/// Win+V and Win+. open on the screen of the active window. If it is on another screen than
/// the bar, we activate the top window of the bar's screen (the paste goes there).
unsafe fn focus_bar_screen() {
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::Graphics::Gdi::{MonitorFromWindow, HMONITOR, MONITOR_DEFAULTTONEAREST};
    let bar = HWND(bar::ISLW[1].load(Relaxed) as *mut c_void);
    if bar.0.is_null() {
        return;
    }
    let mon = MonitorFromWindow(bar, MONITOR_DEFAULTTONEAREST);
    let fg = GetForegroundWindow();
    if !fg.0.is_null() && MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) == mon && !is_ours(fg) {
        return;
    }
    struct Find {
        mon: HMONITOR,
        out: HWND,
    }
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let f = &mut *(l.0 as *mut Find);
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || is_ours(h) {
            return true.into();
        }
        if GetWindow(h, GW_OWNER).map(|o| !o.0.is_null()).unwrap_or(false) {
            return true.into();
        }
        if (GetWindowLongPtrW(h, GWL_EXSTYLE) as u32) & WS_EX_TOOLWINDOW.0 != 0 || GetWindowTextLengthW(h) == 0 {
            return true.into();
        }
        let mut cloak = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloak as *mut u32 as *mut c_void, 4);
        if cloak != 0 || MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) != f.mon {
            return true.into();
        }
        let mut cls = [0u16; 64];
        let n = GetClassNameW(h, &mut cls) as usize;
        let cls = String::from_utf16_lossy(&cls[..n]);
        if matches!(cls.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return true.into();
        }
        f.out = h;
        false.into()
    }
    let mut f = Find { mon, out: HWND::default() };
    let _ = EnumWindows(Some(cb), LPARAM(&mut f as *mut Find as isize));
    let target = if f.out.0.is_null() { GetShellWindow() } else { f.out };
    // dummy key: allows taking the foreground (click received by our window)
    key_combo(&[VIRTUAL_KEY(0xE8)]);
    let _ = SetForegroundWindow(target);
    std::thread::sleep(Duration::from_millis(60));
}
