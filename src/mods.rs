//! Small widgets: search, media player, network speed, system graph, Pomodoro timer,
//! keep awake, keyboard, recycle bin, notifications, virtual desktops, power, show desktop.
use crate::*;
use std::time::Instant;
use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED};

/// (id, name, description) — for the widget gallery.
pub const IDS: [(&str, &str, &str); 12] = [
    ("search", "Search", "Apps, maths · Alt+Space"),
    ("media", "Player", "Current track, play/pause"),
    ("netspeed", "Network speed", "Live download and upload"),
    ("graph", "System graph", "CPU and memory graphs"),
    ("timer", "Timer", "Pomodoro, wheel = duration"),
    ("caffeine", "Keep awake", "Prevents sleep"),
    ("keyboard", "Keyboard", "Layout FR, EN…"),
    ("recycle", "Recycle Bin", "Open or empty"),
    ("notif", "Notifications", "Notification center"),
    ("desktops", "Desktops", "Virtual desktops"),
    ("power", "Power", "Sleep, restart…"),
    ("showdesk", "Show desktop", "Corner to minimize everything"),
];

/// Every widget: those of this module then those of `widgets`.
pub fn all() -> impl Iterator<Item = &'static (&'static str, &'static str, &'static str)> {
    IDS.iter().chain(widgets::IDS.iter()).chain(more::IDS.iter())
}

pub fn is_mod(id: &str) -> bool {
    all().any(|m| m.0 == id)
}

pub fn label(id: &str) -> Option<&'static str> {
    all().find(|m| m.0 == id).map(|m| m.1)
}

pub fn static_id(id: &str) -> &'static str {
    all().find(|m| m.0 == id).map(|m| m.0).unwrap_or("")
}

// ---------- state ----------
pub static NETSPD: Mutex<(f64, f64)> = Mutex::new((0.0, 0.0));
pub static NET_HIST: Mutex<Vec<(f64, f64)>> = Mutex::new(Vec::new());
pub static RAM_HIST: Mutex<Vec<f32>> = Mutex::new(Vec::new());
struct Timer {
    end: Option<Instant>,
    minutes: u32,
    paused_left: Option<u64>,
    done_at: Option<Instant>,
}
static TIMER: Mutex<Timer> = Mutex::new(Timer { end: None, minutes: 25, paused_left: None, done_at: None });
static CAF: AtomicBool = AtomicBool::new(false);
static KBD: Mutex<String> = Mutex::new(String::new());
static RECYCLE: Mutex<(i64, i64)> = Mutex::new((0, 0));

/// Network sampling (called every 2 s by the system thread).
pub fn sample_net(prev: &mut Option<(u64, u64, Instant)>) {
    use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
    unsafe {
        let mut t: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut t).is_err() || t.is_null() {
            return;
        }
        let n = (*t).NumEntries as usize;
        let rows = std::slice::from_raw_parts((*t).Table.as_ptr(), n);
        let (mut i, mut o) = (0u64, 0u64);
        for r in rows {
            let hw = r.InterfaceAndOperStatusFlags._bitfield & 1 != 0;
            if hw && r.OperStatus == IfOperStatusUp && r.Type != 24 {
                i += r.InOctets;
                o += r.OutOctets;
            }
        }
        FreeMibTable(t as *const c_void);
        let now = Instant::now();
        if let Some((pi, po, pt)) = *prev {
            let dt = now.duration_since(pt).as_secs_f64().max(0.1);
            let (d, u) = (i.saturating_sub(pi) as f64 / dt, o.saturating_sub(po) as f64 / dt);
            *NETSPD.lock().unwrap() = (d, u);
            let mut h = NET_HIST.lock().unwrap();
            h.push((d, u));
            if h.len() > 60 {
                h.remove(0);
            }
        }
        *prev = Some((i, o, now));
    }
}

pub fn push_ram(v: f32) {
    let mut h = RAM_HIST.lock().unwrap();
    h.push(v);
    if h.len() > 60 {
        h.remove(0);
    }
}

pub fn speed(b: f64) -> String {
    if b >= 1048576.0 {
        format!("{:.1} MB/s", b / 1048576.0)
    } else if b >= 1024.0 {
        format!("{:.0} KB/s", b / 1024.0)
    } else {
        format!("{:.0} B/s", b)
    }
}

unsafe fn kbd_layout() -> String {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
    let fg = GetForegroundWindow();
    let tid = GetWindowThreadProcessId(fg, None);
    let hkl = GetKeyboardLayout(tid);
    let lang = (hkl.0 as usize & 0xFFFF) as u16;
    match lang & 0x3FF {
        0x0C => "FR",
        0x09 => "EN",
        0x07 => "DE",
        0x0A => "ES",
        0x10 => "IT",
        0x16 => "PT",
        0x13 => "NL",
        0x19 => "RU",
        0x11 => "JA",
        0x04 => "ZH",
        0x12 => "KO",
        _ => "??",
    }
    .to_string()
}

unsafe fn recycle_info() -> (i64, i64) {
    let mut q = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    if SHQueryRecycleBinW(PCWSTR::null(), &mut q).is_ok() {
        (q.i64NumItems, q.i64Size)
    } else {
        (0, 0)
    }
}

/// One-second tick: timer, keyboard, recycle bin. Returns true if a redraw is needed.
pub unsafe fn tick(present: &[String]) -> bool {
    let present = &parts::expand(present);
    static N: AtomicI32 = AtomicI32::new(0);
    let n = N.fetch_add(1, Relaxed);
    let mut ch = false;
    let has = |id: &str| present.iter().any(|p| p == id);
    if has("timer") {
        let mut t = TIMER.lock().unwrap();
        if let Some(end) = t.end {
            ch = true;
            if Instant::now() >= end {
                t.end = None;
                t.done_at = Some(Instant::now());
                drop(t);
                let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONINFORMATION);
                extra::PV.lock().unwrap().tip = "Timer done!\nTime to take a break".to_string();
                if let Some(cx) = act_center_pub(Act::Mod("timer")) {
                    open(2, Panel::Tip, cx, None);
                }
            }
        } else if t.done_at.map(|d| d.elapsed().as_secs() < 8).unwrap_or(false) {
            ch = true;
        }
    }
    if has("keyboard") {
        let k = kbd_layout();
        let mut g = KBD.lock().unwrap();
        if *g != k {
            *g = k;
            ch = true;
        }
    }
    if has("recycle") && n % 10 == 0 {
        let r = recycle_info();
        let mut g = RECYCLE.lock().unwrap();
        if *g != r {
            *g = r;
            ch = true;
        }
    }
    if has("media") && media::tick() {
        ch = true;
    }
    if more::tick(present, n) {
        ch = true;
    }
    let p0 = prof::cpu_ms();
    if has("desktops") && desks::tick(n) {
        ch = true;
    }
    prof::add("tick: desktops", p0);
    // what the monitor must measure: widgets shown + open panel
    let panel = POPS.lock().unwrap()[0].panel;
    use monitor::*;
    let pw = match panel {
        Some(Panel::Sys) => W_TOP | W_CPU | W_FAST,
        Some(Panel::Mem) => W_CPU | W_FAST,
        Some(Panel::Gpu) => W_GPU | W_FAST,
        Some(Panel::Disk) => W_DISK | W_FAST,
        Some(Panel::Network) => W_PING | W_IP | W_NET | W_FAST,
        _ => 0,
    };
    monitor::WANT.store(widgets::wants(present) | pw, Relaxed);
    bt::WANTED.store(has("bluetooth") || panel == Some(Panel::Bluetooth), Relaxed);
    apps::WANT.store(has("apps") as u32 | if panel == Some(Panel::Apps) { 2 } else { 0 }, Relaxed);
    if (has("mic") || has("audioout")) && n % 3 == 0 {
        audio::refresh();
    }
    static SIG: Mutex<String> = Mutex::new(String::new());
    let p0 = prof::cpu_ms();
    let sig = widgets::signature(present);
    prof::add("tick: signature", p0);
    {
        let mut g = SIG.lock().unwrap();
        if *g != sig {
            *g = sig;
            ch = true;
        }
    }
    ch
}

fn act_center_pub(a: Act) -> Option<i32> {
    let ox = unsafe { bar_origin().0 };
    UI.lock().unwrap().rects.iter().find(|(_, x)| *x == a).map(|(r, _)| ox + (r.x + r.w / 2.0) as i32)
}

// ---------- widths and drawing ----------
pub fn width(id: &str) -> f32 {
    match id {
        "search" => 168.0,
        "media" => media::width(),
        "netspeed" => 70.0,
        "graph" => 96.0,
        "timer" => {
            let t = TIMER.lock().unwrap();
            if t.end.is_some() || t.paused_left.is_some() {
                82.0
            } else {
                ICON_W
            }
        }
        "showdesk" => 10.0,
        id if widgets::is_widget(id) => widgets::width(id),
        _ => ICON_W,
    }
}

fn hover_bg(c: &mut Canvas, x: f32, w: f32, on: bool) {
    if on {
        if w <= ICON_W {
            hover_icon(c, x, w, None);
        } else {
            hover_text(c, x, w);
        }
    }
}

fn spark(c: &mut Canvas, vals: &[f32], x: f32, y: f32, w: f32, h: f32, col: &str) {
    if vals.len() < 2 {
        return;
    }
    let step = w / 59.0;
    let off = 60usize.saturating_sub(vals.len());
    let pts: Vec<(f32, f32)> = vals.iter().enumerate().map(|(i, v)| (x + (i + off) as f32 * step, y + h - (v / 100.0).clamp(0.0, 1.0) * h)).collect();
    let mut poly = pts.clone();
    poly.push((pts[pts.len() - 1].0, y + h));
    poly.push((pts[0].0, y + h));
    c.fill_poly(&poly, hex(col), 0.18);
    c.polyline(&pts, hex(col), 1.0, 1.4);
}

pub fn draw(c: &mut Canvas, id: &str, x: f32, w: f32, hover: Option<Act>, rects: &mut Vec<(Rect4, Act)>) {
    let sid = static_id(id);
    let a = Act::Mod(sid);
    let _ = hover;
    let hv = hover_k(a) > 0.001;
    let cy = ISL_Y + ISL_H / 2.0;
    match id {
        "search" => {
            c.fill_rrect(x, ISL_Y + 7.0, w, 30.0, 15.0f32.min(rad() + 7.0), hex(ov()), if hv { 0.14 } else { 0.07 });
            c.text_box("\u{E721}", 12.0, false, hex(accent()), x + 6.0, ISL_Y + 7.0, 26.0, 30.0, Align::Center);
            c.text_box("Search", 12.0, false, hex(muted()), x + 32.0, ISL_Y + 7.0, w - 80.0, 30.0, Align::Left);
            c.fill_rrect(x + w - 50.0, ISL_Y + 14.0, 42.0, 16.0, 5.0, hex(ov()), 0.10);
            c.text_box("Alt+␣", 9.5, true, hex(muted()), x + w - 50.0, ISL_Y + 14.0, 42.0, 16.0, Align::Center);
        }
        "media" => media::draw(c, x, w, hover, rects),
        "netspeed" => {
            hover_bg(c, x, w, hv);
            let (d, u) = *NETSPD.lock().unwrap();
            for (k, (v, arrow, col)) in [(d, "\u{2193}", "#4CC2FF"), (u, "\u{2191}", "#E8A07A")].iter().enumerate() {
                let y = ISL_Y + 2.0 + if k == 0 { ROW1 } else { ROW2 };
                c.text_box(arrow, 11.5, true, hex(col), x, y, 10.0, ROW_H, Align::Center);
                c.text_box(&speed(*v), 11.5, k == 0, hex(if k == 0 { text() } else { muted() }), x + 13.0, y, w - 13.0, ROW_H, Align::Left);
            }
        }
        "graph" => {
            hover_bg(c, x, w, hv);
            let cpu = CPU_HIST.lock().unwrap().clone();
            let ram = RAM_HIST.lock().unwrap().clone();
            c.fill_rrect(x + 6.0, ISL_Y + 6.0, w - 12.0, ISL_H - 12.0, 6.0, hex(ov()), 0.05);
            spark(c, &ram, x + 8.0, ISL_Y + 9.0, w - 16.0, ISL_H - 18.0, "#A78BFA");
            spark(c, &cpu, x + 8.0, ISL_Y + 9.0, w - 16.0, ISL_H - 18.0, "#4CC2FF");
        }
        "timer" => {
            hover_bg(c, x, w, hv);
            let t = TIMER.lock().unwrap();
            let left = t.end.map(|e| e.saturating_duration_since(Instant::now()).as_secs()).or(t.paused_left);
            let done = t.done_at.map(|d| d.elapsed().as_secs() < 8).unwrap_or(false);
            let total = (t.minutes * 60) as f32;
            let (rx, ry) = (x + 21.0, cy);
            c.polyline(&pop::arc_n(rx, ry, 11.0, 0.0, 360.0), hex(ov()), 0.15, 3.0);
            if let Some(l) = left {
                let f = (l as f32 / total).clamp(0.0, 1.0);
                if f > 0.0 {
                    c.polyline(&pop::arc_n(rx, ry, 11.0, -90.0, -90.0 + 360.0 * f), hex(if t.paused_left.is_some() { muted() } else { accent() }), 1.0, 3.0);
                }
                c.text_box(&format!("{:02}:{:02}", l / 60, l % 60), 12.5, true, hex(text()), x + 36.0, ISL_Y, w - 40.0, ISL_H, Align::Left);
            } else {
                c.text_box(if done { "\u{E73E}" } else { "\u{E916}" }, 11.0, false, hex(if done { "#3DBE7A" } else { text() }), rx - 10.0, ry - 10.0, 20.0, 20.0, Align::Center);
            }
        }
        "caffeine" => {
            hover_bg(c, x, w, hv);
            let on = CAF.load(Relaxed);
            if on {
                c.fill_rrect(x + 5.0, ISL_Y + 6.0, w - 10.0, ISL_H - 12.0, 8.0, hex(accent()), 0.25);
            }
            c.text_box(if on { "\u{E706}" } else { "\u{E708}" }, GLYPH_PX, false, hex(if on { accent() } else { text() }), x, ISL_Y, w, ISL_H, Align::Center);
        }
        "keyboard" => {
            hover_bg(c, x, w, hv);
            let k = KBD.lock().unwrap().clone();
            c.stroke_rrect(x + 6.0, cy - 10.0, w - 12.0, 20.0, 5.0, hex(muted()), 0.8, 1.2);
            c.text_box(if k.is_empty() { "FR" } else { &k }, 10.5, true, hex(text()), x, cy - 10.0, w, 20.0, Align::Center);
        }
        "recycle" => {
            hover_bg(c, x, w, hv);
            let (n, _) = *RECYCLE.lock().unwrap();
            c.text_box("\u{E74D}", GLYPH_PX, false, hex(text()), x, ISL_Y, w, ISL_H, Align::Center);
            if n > 0 {
                let s = if n > 99 { "99+".to_string() } else { n.to_string() };
                let bw = c.measure(&s, 8.5, true) + 8.0;
                c.fill_rrect(x + w - bw - 2.0, ISL_Y + 6.0, bw, 13.0, 6.5, hex(accent()), 1.0);
                c.text_box(&s, 8.5, true, hex(on_accent()), x + w - bw - 2.0, ISL_Y + 6.0, bw, 13.0, Align::Center);
            }
        }
        "notif" => {
            hover_bg(c, x, w, hv);
            c.text_box("\u{EA8F}", GLYPH_PX, false, hex(text()), x, ISL_Y, w, ISL_H, Align::Center);
        }
        "desktops" => {
            hover_bg(c, x, w, hv);
            desks::draw_widget(c, x, w);
        }
        "power" => {
            hover_bg(c, x, w, hv);
            c.text_box("\u{E7E8}", GLYPH_PX, false, hex(if hv { "#E5484D" } else { text() }), x, ISL_Y, w, ISL_H, Align::Center);
        }
        "showdesk" => {
            if hv {
                c.fill_rrect(x + 2.0, ISL_Y + 6.0, w - 4.0, ISL_H - 12.0, 3.0, hex(accent()), 0.55);
            }
        }
        id => widgets::draw(c, id, x, w, hv),
    }
    if id != "media" {
        rects.push((Rect4 { x, y: 0.0, w, h: BAR_H as f32 }, a));
    }
}

pub fn preview(c: &mut Canvas, id: &str, cx: f32, cy: f32) {
    let g = match id {
        "search" => {
            c.fill_rrect(cx - 44.0, cy - 11.0, 88.0, 22.0, 11.0, hex(ov()), 0.10);
            c.text_box("\u{E721}  Search", 10.5, false, hex(muted()), cx - 44.0, cy - 11.0, 88.0, 22.0, Align::Center);
            return;
        }
        "media" => "\u{E768}",
        "netspeed" => {
            c.text_box("\u{2193} 2.4 MB/s", 10.5, true, hex("#4CC2FF"), cx - 40.0, cy - 15.0, 80.0, 15.0, Align::Center);
            c.text_box("\u{2191} 120 KB/s", 10.5, true, hex("#E8A07A"), cx - 40.0, cy + 1.0, 80.0, 15.0, Align::Center);
            return;
        }
        "graph" => {
            let v: Vec<f32> = (0..60).map(|i| 40.0 + 30.0 * ((i as f32) / 6.0).sin()).collect();
            spark(c, &v, cx - 40.0, cy - 14.0, 80.0, 28.0, "#4CC2FF");
            return;
        }
        "timer" => "\u{E916}",
        "caffeine" => "\u{E706}",
        "keyboard" => {
            c.stroke_rrect(cx - 15.0, cy - 10.0, 30.0, 20.0, 5.0, hex(muted()), 0.9, 1.2);
            c.text_box("FR", 10.5, true, hex(text()), cx - 15.0, cy - 10.0, 30.0, 20.0, Align::Center);
            return;
        }
        "recycle" => "\u{E74D}",
        "notif" => "\u{EA8F}",
        "desktops" => "\u{E7C4}",
        "power" => "\u{E7E8}",
        "showdesk" => {
            c.line(cx, cy - 14.0, cx, cy + 14.0, hex(ov()), 0.5, 2.0);
            return;
        }
        id => {
            widgets::preview(c, id, cx, cy);
            return;
        }
    };
    c.text_box(g, 20.0, false, hex(accent()), cx - 20.0, cy - 16.0, 40.0, 32.0, Align::Center);
}

// ---------- tooltips ----------
pub fn tip(id: &str) -> Option<String> {
    Some(match id {
        "search" => "Launcher\nApps, windows, maths, commands · Alt+Space".into(),
        "media" => return media::tip(),
        "netspeed" => {
            let (d, u) = *NETSPD.lock().unwrap();
            format!("Network speed\n\u{2193} {}   \u{2191} {}", speed(d), speed(u))
        }
        "graph" => {
            let s = *SYS.lock().unwrap();
            format!("Processor {} % (blue) · Memory {} % (purple)\nClick for the system monitor", rd(s.cpu as f64), rd(s.ram as f64))
        }
        "timer" => {
            let t = TIMER.lock().unwrap();
            if t.end.is_some() {
                "Timer running\nClick: pause · right click: options".into()
            } else if t.paused_left.is_some() {
                "Timer paused\nClick: resume · right click: options".into()
            } else {
                format!("Timer {} min\nClick: start · wheel: set the duration", t.minutes)
            }
        }
        "caffeine" => {
            if CAF.load(Relaxed) {
                "Keep awake ON\nThe screen and PC stay on · click to turn off".into()
            } else {
                "Keep awake off\nClick to prevent sleep".into()
            }
        }
        "keyboard" => "Keyboard layout\nClick to switch (Win+Space)".into(),
        "recycle" => {
            let (n, s) = *RECYCLE.lock().unwrap();
            format!("Recycle Bin: {} item{} · {:.1} MB\nClick: open · right click: empty", n, if n != 1 { "s" } else { "" }, s as f64 / 1048576.0)
        }
        "notif" => "Notifications\nClick: notification center · right click: quick settings".into(),
        "desktops" => {
            let d = desks::DS.lock().unwrap();
            let cell = desks::cell_of(d.current);
            drop(d);
            format!("Desktop {} · {}\nClick: desktop grid · Ctrl+Win+arrows to move", cell + 1, desks::name(cell))
        }
        "power" => "Power\nLock, sleep, restart, shut down".into(),
        "showdesk" => "Show desktop".into(),
        id => return widgets::tip(id),
    })
}

// ---------- actions ----------
pub unsafe fn click(id: &str) {
    match id {
        "search" => launcher::open(),
        "media" => media::click(),
        "netspeed" => pop::toggle_panel(Panel::Network, Act::Mod("netspeed")),
        "graph" => pop::toggle_panel(Panel::Sys, Act::Mod("graph")),
        "timer" => {
            let mut t = TIMER.lock().unwrap();
            t.done_at = None;
            if let Some(end) = t.end {
                t.paused_left = Some(end.saturating_duration_since(Instant::now()).as_secs());
                t.end = None;
            } else if let Some(l) = t.paused_left.take() {
                t.end = Some(Instant::now() + Duration::from_secs(l));
            } else {
                t.end = Some(Instant::now() + Duration::from_secs(t.minutes as u64 * 60));
            }
            drop(t);
            redraw();
        }
        "caffeine" => {
            let on = !CAF.load(Relaxed);
            CAF.store(on, Relaxed);
            if on {
                SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
            } else {
                SetThreadExecutionState(ES_CONTINUOUS);
            }
            redraw();
            extra::show_hover(Act::Mod("caffeine"));
        }
        "keyboard" => key_combo(&[VK_LWIN, VK_SPACE]),
        "recycle" => open_url("shell:RecycleBinFolder"),
        "notif" => key_combo(&[VK_LWIN, VIRTUAL_KEY(b'N' as u16)]),
        "desktops" => pop::toggle_panel(Panel::Desks, Act::Mod("desktops")),
        "power" => extra::bar_menu(Some("power")),
        "showdesk" => key_combo(&[VK_LWIN, VIRTUAL_KEY(b'D' as u16)]),
        "mediapp" => {
            media::action(0);
            redraw();
        }
        id => widgets::click(static_id(id)),
    }
}

pub unsafe fn wheel(id: &str, d: f32) {
    match id {
        "timer" => {
            {
                let mut t = TIMER.lock().unwrap();
                if t.end.is_none() && t.paused_left.is_none() {
                    let m = t.minutes as i32 + if d > 0.0 { 5 } else { -5 };
                    t.minutes = m.clamp(5, 180) as u32;
                }
            }
            extra::show_hover(Act::Mod("timer"));
        }
        "media" => media::wheel(d),
        "desktops" => desks::step(if d > 0.0 { -1 } else { 1 }, 0),
        id => {
            widgets::wheel(id, d);
        }
    }
}

pub unsafe fn middle(id: &str) {
    if id == "media" {
        media::action(2);
    }
}

/// Menu entries specific to a widget (ids 200 and up).
pub unsafe fn menu(id: &str) -> Vec<extra::MItem> {
    use extra::MItem;
    let mut v = Vec::new();
    match id {
        "timer" => {
            v.push(MItem::header("TIMER"));
            for (k, m) in [5u32, 15, 25, 45, 60].iter().enumerate() {
                v.push(MItem::new(&format!("{} minutes", m), 200 + k as u32).g("\u{E916}"));
            }
            v.push(MItem::new("Shut down", 210).g("\u{E71A}"));
            v.push(MItem::sep());
        }
        "recycle" => {
            v.push(MItem::header("RECYCLE BIN"));
            v.push(MItem::new("Open the Recycle Bin", 220).g("\u{E8B7}"));
            v.push(MItem::new("Empty the Recycle Bin", 221).g("\u{E74D}").danger());
            v.push(MItem::sep());
        }
        "notif" => {
            v.push(MItem::header("NOTIFICATIONS"));
            v.push(MItem::new("Notification center", 230).hint("Win+N"));
            v.push(MItem::new("Quick settings", 231).hint("Win+A"));
            v.push(MItem::new("Notification settings", 232).g("\u{E713}"));
            v.push(MItem::sep());
        }
        "power" => {
            v.push(MItem::header("POWER"));
            v.push(MItem::new("Lock", 240).g("\u{E72E}").hint("Win+L"));
            v.push(MItem::new("Sleep", 241).g("\u{E708}"));
            v.push(MItem::new("Sign out", 242).g("\u{E748}"));
            v.push(MItem::sep());
            v.push(MItem::new("Restart", 243).g("\u{E777}").danger());
            v.push(MItem::new("Shut down", 244).g("\u{E7E8}").danger());
            return v;
        }
        "desktops" => {
            v.push(MItem::header("DESKTOPS"));
            v.push(MItem::new("Desktop grid", 212).g("\u{E7C4}"));
            v.push(MItem::new("Task view", 213).g("\u{E7C4}").hint("Win+Tab"));
            v.push(MItem::new("Back to the main desktop", 214).g("\u{E80F}"));
            v.push(MItem::new("Rename this desktop…", 215).g("\u{E70F}"));
            v.push(MItem::new("Make this desktop the main one (center)", 217).g("\u{E80F}"));
            v.push(MItem::new("Ctrl+Win+arrows in the grid", 218).chk(CFG.lock().unwrap().desk_keys));
            if desks::DS.lock().unwrap().count < 9 {
                v.push(MItem::new("Create the 9 desktops", 216).g("\u{E710}"));
            }
            v.push(MItem::sep());
        }
        "caffeine" => {
            v.push(MItem::header("KEEP AWAKE"));
            v.push(MItem::new("Prevent sleep", 250).chk(CAF.load(Relaxed)));
            v.push(MItem::new("Power options", 251).g("\u{E713}"));
            v.push(MItem::sep());
        }
        "media" => return media::menu(),
        id => return widgets::menu(id),
    }
    v
}

pub unsafe fn menu_action(id: u32) {
    match id {
        200..=204 => {
            let m = [5u32, 15, 25, 45, 60][(id - 200) as usize];
            let mut t = TIMER.lock().unwrap();
            t.minutes = m;
            t.paused_left = None;
            t.done_at = None;
            t.end = Some(Instant::now() + Duration::from_secs(m as u64 * 60));
        }
        210 => {
            let mut t = TIMER.lock().unwrap();
            t.end = None;
            t.paused_left = None;
        }
        212 => click("desktops"),
        213 => key_combo(&[VK_LWIN, VK_TAB]),
        214 => desks::go(desks::CENTER),
        215 => {
            let cur = desks::cell_of(desks::DS.lock().unwrap().current);
            pop::toggle_panel(Panel::Desks, Act::Mod("desktops"));
            desks::start_edit(cur);
            pop::refresh_open();
        }
        216 => desks::create_all(),
        217 => desks::set_center_current(),
        218 => desks::toggle_keys(),
        220 => open_url("shell:RecycleBinFolder"),
        221 => {
            let _ = SHEmptyRecycleBinW(Some(hbar()), PCWSTR::null(), 0);
            *RECYCLE.lock().unwrap() = recycle_info();
        }
        230 => key_combo(&[VK_LWIN, VIRTUAL_KEY(b'N' as u16)]),
        231 => key_combo(&[VK_LWIN, VIRTUAL_KEY(b'A' as u16)]),
        232 => open_url("ms-settings:notifications"),
        240 => {
            let _ = windows::Win32::System::Shutdown::LockWorkStation();
        }
        241 => {
            let _ = std::process::Command::new("rundll32.exe").args(["powrprof.dll,SetSuspendState", "0,1,0"]).spawn();
        }
        242 => {
            let _ = std::process::Command::new("shutdown.exe").args(["/l"]).creation_flags(0x0800_0000).spawn();
        }
        243 => {
            let _ = std::process::Command::new("shutdown.exe").args(["/r", "/t", "0"]).creation_flags(0x0800_0000).spawn();
        }
        244 => {
            let _ = std::process::Command::new("shutdown.exe").args(["/s", "/t", "0"]).creation_flags(0x0800_0000).spawn();
        }
        250 => click("caffeine"),
        251 => open_url("ms-settings:powersleep"),
        260..=279 => media::menu_action(id),
        280..=299 => widgets::menu_action(id),
        _ => {}
    }
    redraw();
}
