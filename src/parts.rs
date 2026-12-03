//! Option widgets: each subject (processor, memory, graphics card, disks, Wi-Fi, Ethernet,
//! traffic, sound) is its own widget, and its right click ticks the elements it shows.
//! Also: choice of notification area icons, gallery sorted by category.
use crate::*;
use extra::MItem;
use widgets::{spark, temp_color};
use monitor::{bits, bytes, MON};

/// (widget, [(element, label)], default elements)
pub const COMPOSITES: &[(&str, &[(&str, &str)], &[&str])] = &[
    (
        "cpu",
        &[("cpu.pct", "Load (%)"), ("cpu.freq", "Frequency"), ("cpu.temp", "Temperature"), ("cores", "Load per core"), ("cpu.graph", "Graph"), ("topproc", "Most active process")],
        &["cpu.pct"],
    ),
    ("ram", &[("ram.pct", "Usage (%)"), ("ram.used", "GB used"), ("ram.graph", "Graph")], &["ram.pct"]),
    (
        "gpu",
        &[("gpu.pct", "Load (%)"), ("gpu.temp", "Temperature"), ("gpu.vram", "Video memory"), ("gpu.fan", "Fan"), ("gpu.power", "Usage"), ("gpu.graph", "Graph")],
        &["gpu.pct", "gpu.temp"],
    ),
    ("disk", &[("disk.act", "Activity (%)"), ("disk.rw", "Read / write"), ("disk.free", "Free space on C:"), ("disk.graph", "Graph")], &["disk.act"]),
    (
        "wifi",
        &[("wifi.icon", "Icon (bars)"), ("wifi.name", "Network name"), ("wifi.signal", "Signal strength"), ("wifi.band", "Band and standard"), ("wifi.speed", "Speeds ↓ ↑"), ("wifi.graph", "Traffic graph")],
        &["wifi.icon"],
    ),
    ("ethernet", &[("eth.icon", "Icon"), ("eth.link", "Link speed"), ("eth.speed", "Speeds ↓ ↑"), ("eth.graph", "Traffic graph")], &["eth.icon"]),
    ("traffic", &[("netspeed", "Speeds ↓ ↑"), ("netgraph", "Graph"), ("ping", "Latency"), ("ip", "IP address")], &["netspeed"]),
    ("apps", &[("apps.cpu", "Heaviest on CPU"), ("apps.ram", "Heaviest on memory"), ("apps.gpu", "Heaviest on GPU")], &["apps.cpu"]),
    ("volume", &[("vol.icon", "Icon"), ("vol.pct", "Level (%)"), ("audioout", "Audio output"), ("mic", "Microphone")], &["vol.icon"]),
];

const BASE: u32 = 400; // 400 + 10 x widget index + element index
const BASE_TRAY: u32 = 740; // 400 + 10 x 34 widgets at most

type Comp = (&'static str, &'static [(&'static str, &'static str)], &'static [&'static str]);
/// Every option widget: those here then those of the `more` module.
fn all_comps() -> impl Iterator<Item = &'static Comp> {
    COMPOSITES.iter().chain(more::COMPOSITES.iter())
}

fn find(id: &str) -> Option<(usize, &'static Comp)> {
    all_comps().enumerate().find(|(_, c)| c.0 == id)
}

pub fn defs(id: &str) -> &'static [(&'static str, &'static str)] {
    find(id).map(|(_, c)| c.1).unwrap_or(&[])
}

pub fn is_composite(id: &str) -> bool {
    find(id).is_some()
}

/// Widget an element belongs to (None for an ordinary widget).
pub fn composite_of(part: &str) -> Option<&'static str> {
    all_comps().find(|c| c.1.iter().any(|p| p.0 == part)).map(|c| c.0)
}

fn defaults(id: &str) -> Vec<String> {
    find(id).map(|(_, c)| c.2.iter().map(|s| s.to_string()).collect()).unwrap_or_default()
}

/// Shown elements of a widget, in list order.
pub fn parts(id: &str) -> Vec<&'static str> {
    let chosen: Vec<String> = CFG.lock().unwrap().opts.iter().find(|o| o.0 == id).map(|o| o.1.clone()).unwrap_or_else(|| defaults(id));
    let v: Vec<&'static str> = defs(id).iter().map(|p| p.0).filter(|p| chosen.iter().any(|c| c == p)).collect();
    if v.is_empty() {
        defs(id).first().map(|p| vec![p.0]).unwrap_or_default()
    } else {
        v
    }
}

/// List of items in the bar, option widgets expanded.
pub fn expand(present: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for p in present {
        out.push(p.clone());
        if is_composite(p) {
            out.extend(parts(p).iter().map(|s| s.to_string()));
        }
    }
    out
}

fn set_parts(c: &mut Cfg, id: &str, v: Vec<String>) {
    match c.opts.iter_mut().find(|o| o.0 == id) {
        Some(o) => o.1 = v,
        None => c.opts.push((id.to_string(), v)),
    }
}

pub fn toggle(id: &str, part: &str) {
    let mut cur: Vec<String> = parts(id).iter().map(|s| s.to_string()).collect();
    if let Some(i) = cur.iter().position(|p| p == part) {
        if cur.len() > 1 {
            cur.remove(i);
        }
    } else {
        cur.push(part.to_string());
    }
    set_parts(&mut CFG.lock().unwrap(), id, cur);
    save_cfg();
}

/// “SHOW” entries of the menu of an option widget or of the notification area.
pub unsafe fn menu_items(id: &str) -> Vec<MItem> {
    let mut v = Vec::new();
    if let Some((ci, c)) = find(id) {
        let on = parts(id);
        v.push(MItem::header("SHOW"));
        for (k, (p, label)) in c.1.iter().enumerate() {
            v.push(MItem::new(label, BASE + ci as u32 * 10 + k as u32).chk(on.contains(p)));
        }
        v.push(MItem::sep());
    } else if id == "tray" {
        let (hidden, icons) = {
            let c = CFG.lock().unwrap();
            (c.tray_hidden.clone(), tray::ICONS.lock().unwrap().clone())
        };
        v.push(MItem::header("ICONS SHOWN IN THE BAR"));
        for (i, ic) in icons.iter().enumerate().take(39) {
            if ic.hidden || ic.icon.is_none() || tray::sys_kind(ic).is_some() {
                continue;
            }
            let name = tray::label(i);
            v.push(MItem::new(&name, BASE_TRAY + i as u32).chk(!hidden.contains(&ic.key)).icon(ic.icon.clone()));
        }
        v.push(MItem::sep());
    }
    v
}

/// Option checkbox; Some(widget) if the id was ours (the menu stays open).
pub unsafe fn action(id: u32) -> Option<&'static str> {
    if (BASE_TRAY..BASE_TRAY + 40).contains(&id) {
        tray::toggle_hidden((id - BASE_TRAY) as usize);
        redraw();
        return Some("tray");
    }
    if !(BASE..BASE_TRAY).contains(&id) {
        return None;
    }
    let (ci, k) = (((id - BASE) / 10) as usize, ((id - BASE) % 10) as usize);
    let c = all_comps().nth(ci)?;
    let (p, _) = c.1.get(k)?;
    toggle(c.0, p);
    redraw();
    Some(c.0)
}

// =====================================================================
//  Migration of old configurations
// =====================================================================
/// Old widgets → (option widget, elements).
fn legacy(id: &str, opts: &[(String, Vec<String>)]) -> Option<Vec<(&'static str, Vec<&'static str>)>> {
    let one = |p: &str| -> Vec<(&'static str, Vec<&'static str>)> {
        match p {
            "net.icon" => vec![("wifi", vec!["wifi.icon"])],
            "wifi" => vec![("wifi", vec!["wifi.name", "wifi.speed"])],
            "ethernet" => vec![("ethernet", vec!["eth.icon", "eth.link"])],
            "sys.cpuram" => vec![("cpu", vec!["cpu.pct"]), ("ram", vec!["ram.pct"])],
            "cpu" => vec![("cpu", vec!["cpu.pct", "cpu.freq"])],
            "ram" => vec![("ram", vec!["ram.pct", "ram.used"])],
            "gpu" => vec![("gpu", vec!["gpu.pct", "gpu.temp"])],
            "disk" => vec![("disk", vec!["disk.act"])],
            "graph" => vec![("cpu", vec!["cpu.graph"]), ("ram", vec!["ram.graph"])],
            "uptime" => vec![("uptime", vec![])],
            p => match composite_of(p) {
                Some(c) => vec![(c, vec![defs(c).iter().find(|d| d.0 == p).map(|d| d.0).unwrap_or("")])],
                None => vec![],
            },
        }
    };
    match id {
        "network" | "sys" => {
            let def: &[&str] = if id == "network" { &["net.icon"] } else { &["sys.cpuram"] };
            let ps: Vec<String> = opts.iter().find(|o| o.0 == id).map(|o| o.1.clone()).unwrap_or_else(|| def.iter().map(|s| s.to_string()).collect());
            Some(ps.iter().flat_map(|p| one(p)).collect())
        }
        "graph" => Some(one("graph")),
        p if composite_of(p).is_some() => Some(one(p)),
        _ => None,
    }
}

pub fn migrate(c: &mut Cfg) {
    let opts = c.opts.clone();
    let had: Vec<String> = c.all_items().cloned().collect();
    let mut touched: Vec<(String, Vec<String>)> = Vec::new();
    let mut changed = false;
    for z in 0..NZ as u8 {
        let old = zone_mut(c, z).clone();
        let mut new: Vec<String> = Vec::new();
        for id in old {
            let Some(list) = legacy(&id, &opts) else {
                new.push(id);
                continue;
            };
            changed = true;
            for (comp, ps) in list {
                let comp_present = new.iter().any(|x| x == comp) || touched.iter().any(|t| t.0 == comp);
                if !comp_present {
                    new.push(comp.to_string());
                }
                if ps.is_empty() {
                    continue;
                }
                match touched.iter_mut().find(|t| t.0 == comp) {
                    Some(t) => t.1.extend(ps.iter().map(|s| s.to_string())),
                    None => touched.push((comp.to_string(), ps.iter().map(|s| s.to_string()).collect())),
                }
            }
        }
        *zone_mut(c, z) = new;
    }
    if !changed {
        return;
    }
    // a widget already present keeps its elements on top of those joining it
    for (comp, ps) in touched {
        let mut cur: Vec<String> = if had.contains(&comp) { opts.iter().find(|o| o.0 == comp).map(|o| o.1.clone()).unwrap_or_else(|| defaults(&comp)) } else { Vec::new() };
        for p in ps {
            if !cur.contains(&p) {
                cur.push(p);
            }
        }
        set_parts(c, &comp, cur);
    }
    c.opts.retain(|o| o.0 != "network" && o.0 != "sys");
    // possible duplicates of one widget: keep the first
    let mut seen: Vec<String> = Vec::new();
    for z in 0..NZ as u8 {
        zone_mut(c, z).retain(|x| {
            if is_composite(x) {
                if seen.contains(x) {
                    return false;
                }
                seen.push(x.clone());
            }
            true
        });
    }
}

// =====================================================================
//  Elements drawn here (the others are existing widgets: cores, speeds…)
// =====================================================================
pub fn is_elem(p: &str) -> bool {
    p.contains('.') && !matches!(p, "net.icon" | "vol.icon" | "sys.cpuram")
}

pub fn elem_w(p: &str) -> f32 {
    match p {
        _ if more::owns(p) => more::elem_w(p),
        "wifi.icon" | "eth.icon" => ICON_W,
        "cpu.pct" | "ram.pct" | "gpu.pct" => 40.0,
        "vol.pct" => 38.0,
        "cpu.temp" | "gpu.temp" | "gpu.power" | "disk.act" => 44.0,
        "cpu.freq" => 54.0,
        "ram.used" | "gpu.vram" | "eth.link" => 58.0,
        "disk.free" => 62.0,
        "gpu.fan" => 64.0,
        "wifi.signal" => 66.0,
        "wifi.band" => 70.0,
        "wifi.name" => 92.0,
        "disk.rw" | "wifi.speed" | "eth.speed" => 74.0,
        "wifi.graph" | "eth.graph" | "disk.graph" => 84.0,
        _ if p.ends_with(".graph") => 70.0,
        _ if p.starts_with("apps.") => 118.0,
        _ => 40.0,
    }
}

pub fn elem_is_icon(p: &str) -> bool {
    matches!(p, "wifi.icon" | "eth.icon") || more::is_icon(p)
}

/// Discreet caption on top, value below.
fn cv(c: &mut Canvas, x: f32, w: f32, cap: &str, val: &str, col: &str) {
    // the block (caption + value) is centered in its cell, left-aligned inside
    let (cap, val) = (c.fit(cap, 9.5, false, w), c.fit(val, 11.5, true, w));
    let bw = c.measure(&cap, 9.5, false).max(c.measure(&val, 11.5, true)).min(w);
    let bx = x + ((w - bw) / 2.0).max(0.0);
    c.text_box(&cap, 9.5, false, hex(muted()), bx, ISL_Y + 4.0, bw + 2.0, 16.0, Align::Left);
    c.text_box(&val, 11.5, true, hex(col), bx, ISL_Y + 20.0, bw + 2.0, 18.0, Align::Left);
}

fn two(c: &mut Canvas, x: f32, w: f32, d: f64, u: f64) {
    pair(c, x, w, [("\u{2193}", mods::speed(d), "#4CC2FF"), ("\u{2191}", mods::speed(u), "#E8A07A")]);
}

/// Two “symbol value” lines, the block centered in its cell.
fn pair(c: &mut Canvas, x: f32, w: f32, rows: [(&str, String, &str); 2]) {
    let bw = (12.0 + c.measure(&rows[0].1, 11.0, true).max(c.measure(&rows[1].1, 11.0, false))).min(w);
    let bx = x + ((w - bw) / 2.0).max(0.0);
    for (k, (sym, v, col)) in rows.iter().enumerate() {
        let y = ISL_Y + 2.0 + if k == 0 { ROW1 } else { ROW2 };
        c.text_box(sym, 10.5, true, hex(col), bx, y, 10.0, ROW_H, Align::Center);
        c.text_box(v, 11.0, k == 0, hex(if k == 0 { text() } else { muted() }), bx + 12.0, y, w - 12.0, ROW_H, Align::Left);
    }
}

/// Labelled graph: name and value on top (in the graph colour), graph below.
fn graph_box(c: &mut Canvas, x: f32, w: f32, label: &str, val: &str, series: &[(&[f32], f32, &str)]) {
    let col = series.first().map(|s| s.2).unwrap_or(muted());
    c.text_box(label, 9.5, true, hex(col), x + 5.0, ISL_Y + 4.0, w - 10.0, 14.0, Align::Left);
    c.text_box(val, 9.5, false, hex(muted()), x + 5.0, ISL_Y + 4.0, w - 10.0, 14.0, Align::Right);
    let (gy, gh) = (ISL_Y + 19.0, ISL_H - 24.0);
    c.fill_rrect(x + 2.0, gy - 1.0, w - 4.0, gh + 2.0, 4.0, hex(ov()), 0.05);
    for (v, max, col) in series {
        spark(c, v, x + 3.0, gy, w - 6.0, gh, *max, col, true);
    }
}

fn hist_max(v: &[f32], floor: f32) -> f32 {
    v.iter().copied().fold(floor, f32::max) * 1.15
}

pub fn draw_elem(c: &mut Canvas, comp: &'static str, p: &str, x: f32, w: f32, rects: &mut Vec<(Rect4, Act)>) {
    let a = if comp == "volume" { Act::Volume } else { Act::Mod(comp) };
    let hv = bar::hover_k(a) > 0.001;
    if hv {
        if elem_is_icon(p) {
            bar::hover_icon(c, x, w, None);
        } else {
            bar::hover_text(c, x, w);
        }
    }
    rects.push((Rect4 { x, y: ISL_Y, w, h: ISL_H }, a));
    if p.starts_with("apps.") {
        apps::draw_elem(c, p, x, w);
        return;
    }
    if more::owns(p) {
        more::draw_elem(c, p, x, w);
        return;
    }
    let m = MON.lock().unwrap();
    let cy = ISL_Y + ISL_H / 2.0;
    match p {
        "cpu.pct" => cv(c, x, w, "CPU", &format!("{}%", rd(m.cpu as f64)), pct_color(m.cpu as f64)),
        "cpu.freq" => cv(c, x, w, "Frequency", &if m.mhz > 0.0 { widgets::ghz(m.mhz) } else { "—".into() }, text()),
        "cpu.temp" => match m.thermal {
            Some(t) => cv(c, x, w, "Temp.", &format!("{:.0} °C", t), temp_color(t)),
            None => cv(c, x, w, "Temp.", "—", muted()),
        },
        "cpu.graph" => {
            let v = CPU_HIST.lock().unwrap().clone();
            graph_box(c, x, w, "CPU", &format!("{}%", rd(m.cpu as f64)), &[(&v, 100.0, "#4CC2FF")]);
        }
        "ram.pct" => {
            let pc = if m.ram_total > 0 { m.ram_used as f64 / m.ram_total as f64 * 100.0 } else { 0.0 };
            cv(c, x, w, "RAM", &format!("{}%", rd(pc)), pct_color(pc));
        }
        "ram.used" => cv(c, x, w, &format!("of {:.0} GB", m.ram_total as f64 / 1073741824.0), &format!("{:.1} GB", m.ram_used as f64 / 1073741824.0), text()),
        "ram.graph" => {
            let pc = if m.ram_total > 0 { m.ram_used as f64 / m.ram_total as f64 * 100.0 } else { 0.0 };
            graph_box(c, x, w, "RAM", &format!("{}%", rd(pc)), &[(&m.ram_hist, 100.0, "#A78BFA")]);
        }
        "gpu.pct" => cv(c, x, w, "GPU", &format!("{}%", rd(m.gpu as f64)), pct_color(m.gpu as f64)),
        "gpu.temp" => match m.gpu_temp {
            Some(t) => cv(c, x, w, "Temp.", &format!("{:.0} °C", t), temp_color(t)),
            None => cv(c, x, w, "Temp.", "—", muted()),
        },
        "gpu.vram" => cv(c, x, w, "VRAM", &bytes(m.vram_used), text()),
        "gpu.fan" => cv(c, x, w, "Fan", &m.gpu_fan.map(|f| if f == 0 { "stopped".to_string() } else { format!("{} RPM", f) }).unwrap_or("—".into()), text()),
        "gpu.power" => cv(c, x, w, "Power", &m.gpu_power.map(|p| format!("{:.0} W", p)).unwrap_or("—".into()), text()),
        "gpu.graph" => graph_box(c, x, w, "GPU", &format!("{}%", rd(m.gpu as f64)), &[(&m.gpu_hist, 100.0, "#3DBE7A")]),
        "disk.act" => cv(c, x, w, "Disk", &format!("{}%", rd(m.disk_active as f64)), pct_color(m.disk_active as f64)),
        "disk.rw" => pair(c, x, w, [("L", mods::speed(m.disk_r), "#4CC2FF"), ("W", mods::speed(m.disk_w), "#E8A07A")]),
        "disk.free" => {
            let d = m.drives.iter().find(|d| d.root.to_uppercase().starts_with("C:")).or(m.drives.first());
            match d {
                Some(d) => {
                    let low = d.total > 0 && (d.free as f64 / d.total as f64) < 0.1;
                    cv(c, x, w, &format!("{} free", d.root.trim_end_matches('\\')), &bytes(d.free), if low { "#E5484D" } else { text() });
                }
                None => cv(c, x, w, "Free", "—", muted()),
            }
        }
        "disk.graph" => {
            let mx = hist_max(&m.disk_hr, 1.0).max(hist_max(&m.disk_hw, 1.0));
            graph_box(c, x, w, "Disk", &format!("{}%", rd(m.disk_active as f64)), &[(&m.disk_hr, mx, "#4CC2FF"), (&m.disk_hw, mx, "#E8A07A")]);
        }
        "wifi.icon" => {
            let up = m.wifi.as_ref().map(|i| i.up).unwrap_or(false);
            let q = m.wsig.as_ref().map(|s| s.quality).unwrap_or(NET.lock().unwrap().1);
            icon_wifi(c, x + w / 2.0, cy + 2.0, if up { q.max(20) } else { 0 }, up);
        }
        "wifi.name" => {
            let up = m.wifi.as_ref().map(|i| i.up).unwrap_or(false);
            let n = m.wsig.as_ref().map(|s| s.ssid.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| NETNAME.lock().unwrap().clone());
            cv(c, x, w, "Wi-Fi", if !up { "disconnected" } else if n.is_empty() { "connected" } else { &n }, if up { text() } else { muted() });
        }
        "wifi.signal" => match &m.wsig {
            Some(s) => {
                let (_, col) = wlan::verdict(s);
                let v = s.rssi.map(|r| format!("{} dBm", r)).unwrap_or(format!("{} %", s.quality));
                cv(c, x, w, &format!("Signal {} %", s.quality), &v, col);
            }
            None => cv(c, x, w, "Signal", "—", muted()),
        },
        "wifi.band" => match &m.wsig {
            Some(s) => {
                let cap = match (s.freq_mhz, s.channel) {
                    (Some(f), Some(ch)) => format!("{} · ch {}", wlan::band(f), ch),
                    (Some(f), None) => wlan::band(f).to_string(),
                    (None, Some(ch)) => format!("channel {}", ch),
                    _ => "Band".into(),
                };
                let v = if s.phy.is_empty() { format!("{} Mb/s", s.rx_mbps) } else { s.phy.to_string() };
                cv(c, x, w, &cap, &v, text());
            }
            None => cv(c, x, w, "Band", "—", muted()),
        },
        "wifi.speed" => {
            let (d, u) = m.wifi.as_ref().map(|i| (i.down, i.upl)).unwrap_or((0.0, 0.0));
            two(c, x, w, d, u);
        }
        "wifi.graph" | "eth.graph" => {
            let i = if p == "wifi.graph" { m.wifi.as_ref() } else { m.eth.as_ref() };
            if let Some(i) = i {
                let mx = hist_max(&i.hd, 2048.0).max(hist_max(&i.hu, 2048.0));
                let lbl = if p == "wifi.graph" { "Wi-Fi" } else { "Eth." };
                graph_box(c, x, w, lbl, &format!("\u{2193}{}", mods::speed(i.down)), &[(&i.hd, mx, "#4CC2FF"), (&i.hu, mx, "#E8A07A")]);
            } else {
                graph_box(c, x, w, if p == "wifi.graph" { "Wi-Fi" } else { "Eth." }, "—", &[]);
            }
        }
        "eth.icon" => {
            let up = m.eth.as_ref().map(|i| i.up).unwrap_or(false);
            icon_ethernet(c, x + w / 2.0, cy + 2.0);
            if !up {
                c.line(x + w / 2.0 - 9.0, cy + 10.0, x + w / 2.0 + 9.0, cy - 8.0, hex("#E5484D"), 0.9, 1.6);
            }
        }
        "eth.link" => match &m.eth {
            Some(i) if i.up => cv(c, x, w, "Ethernet", &bits(i.speed), text()),
            Some(_) => cv(c, x, w, "Ethernet", "unplugged", muted()),
            None => cv(c, x, w, "Ethernet", "missing", muted()),
        },
        "eth.speed" => {
            let (d, u) = m.eth.as_ref().map(|i| (i.down, i.upl)).unwrap_or((0.0, 0.0));
            two(c, x, w, d, u);
        }
        "vol.pct" => {
            drop(m);
            let (v, mute) = *VOL.lock().unwrap();
            cv(c, x, w, "Sound", &if mute { "muted".to_string() } else { format!("{} %", v) }, if mute { muted() } else { text() });
        }
        _ => {}
    }
}

/// Shared tooltip of an option widget.
pub fn tip(comp: &str) -> Option<String> {
    let m = MON.lock().unwrap();
    match comp {
        "wifi" => {
            let i = m.wifi.as_ref()?;
            let mut t = format!("Wi-Fi · {}", if i.up { "connected" } else { "disconnected" });
            if let Some(s) = &m.wsig {
                let (vd, _) = wlan::verdict(s);
                t = format!("{} · {}", if s.ssid.is_empty() { "Wi-Fi".into() } else { s.ssid.clone() }, vd);
                t += &format!("\nSignal {} %{}", s.quality, s.rssi.map(|r| format!(" · {} dBm", r)).unwrap_or_default());
                let mut l = Vec::new();
                if let Some(f) = s.freq_mhz {
                    l.push(wlan::band(f).to_string());
                }
                if let Some(ch) = s.channel {
                    l.push(format!("channel {}", ch));
                }
                if !s.phy.is_empty() {
                    l.push(s.phy.to_string());
                }
                l.push(format!("link {} Mb/s", s.rx_mbps.max(s.tx_mbps)));
                t += &format!("\n{}", l.join(" · "));
            }
            t += &format!("\n\u{2193} {}   \u{2191} {}", mods::speed(i.down), mods::speed(i.upl));
            Some(t)
        }
        "apps" => Some(apps::tip()),
        _ => {
            drop(m);
            more::tip(comp)
        }
    }
}

// =====================================================================
//  Gallery by category
// =====================================================================
pub const CATS: [&str; 6] = ["SYSTEM AND HARDWARE", "NETWORK, SOUND AND MEDIA", "WINDOWS AND DESKTOPS", "INFORMATION", "TOOLS AND SHORTCUTS", "LAYOUT"];

pub fn category(id: &str) -> usize {
    if let Some(k) = more::category(id) {
        return k;
    }
    match id {
        "cpu" | "ram" | "gpu" | "disk" | "apps" | "uptime" | "battery" | "bluetooth" => 0,
        "wifi" | "ethernet" | "traffic" | "volume" | "media" => 1,
        "start" | "tasks" | "search" | "desktops" | "showdesk" | "tray" => 2,
        "clock" | "weather" | "claude" | "worldclock" | "moon" | "crypto" => 3,
        "sep" | "gap" => 5,
        _ => 4,
    }
}

/// What the gallery no longer offers on its own: the elements of option widgets.
pub fn gallery_hidden(id: &str) -> bool {
    matches!(id, "network" | "sys" | "graph") || (composite_of(id).is_some() && !is_composite(id))
}
