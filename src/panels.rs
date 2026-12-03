//! Monitoring panels: processor, memory, graphics card, disks, network, sound.
use crate::*;
use monitor::{bits, bytes, count, MON};
use pop::{button, card, frame, pbar, slider, title, wrap, PAct, PS};
use widgets::{ghz, ping_color, temp_color};

pub const W_SYS: i32 = 460;
pub const W_MEM: i32 = 440;
pub const W_GPU: i32 = 460;
pub const W_DISK: i32 = 440;
pub const W_NET: i32 = 460;
pub const W_VOL: i32 = 400;

// =====================================================================
//  Shared building blocks
// =====================================================================
/// 60 s graph: discreet grid, series (values, colour, filled), axis maximum.
fn graph(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, series: &[(&[f32], &str, bool)], max: f32) {
    for k in 1..4 {
        let gy = y + h * k as f32 / 4.0;
        c.line(x, gy, x + w, gy, hex(ov()), 0.06, 1.0);
    }
    c.line(x, y + h, x + w, y + h, hex(ov()), 0.12, 1.0);
    for (vals, col, fill) in series {
        if vals.len() < 2 {
            continue;
        }
        let step = w / (monitor::HIST - 1) as f32;
        let off = monitor::HIST.saturating_sub(vals.len());
        let pts: Vec<(f32, f32)> = vals.iter().enumerate().map(|(i, v)| (x + (i + off) as f32 * step, y + h - (v.max(0.0) / max.max(1e-6)).clamp(0.0, 1.0) * h)).collect();
        if *fill {
            let mut poly = pts.clone();
            poly.push((pts[pts.len() - 1].0, y + h));
            poly.push((pts[0].0, y + h));
            c.fill_poly(&poly, hex(col), 0.16);
        }
        c.polyline(&pts, hex(col), 1.0, 1.8);
    }
}

/// Stat cell: discreet label, value, detail.
fn stat(c: &mut Canvas, x: f32, y: f32, w: f32, label: &str, val: &str, sub: &str, col: &str) {
    c.fill_rrect(x, y, w, 48.0, 10.0, hex(ov()), 0.045);
    c.text_box(label, 10.0, false, hex(muted()), x + 10.0, y + 5.0, w - 20.0, 15.0, Align::Left);
    c.text_box(&c.fit(val, 14.0, true, w - 20.0), 14.0, true, hex(col), x + 10.0, y + 21.0, w - 20.0, 20.0, Align::Left);
    if !sub.is_empty() {
        let vw = c.measure(val, 14.0, true);
        c.text_box(&c.fit(sub, 10.0, false, w - 26.0 - vw), 10.0, false, hex(muted()), x + 16.0 + vw, y + 24.0, w - 26.0 - vw, 18.0, Align::Left);
    }
}

fn stats_grid(c: &mut Canvas, x: f32, y: f32, w: f32, cells: &[(&str, String, String, &str)]) -> f32 {
    let cols = 3;
    let cw = (w - 8.0 * (cols as f32 - 1.0)) / cols as f32;
    for (i, (l, v, s, col)) in cells.iter().enumerate() {
        let (cx, cy) = (x + (i % cols) as f32 * (cw + 8.0), y + (i / cols) as f32 * 56.0);
        stat(c, cx, cy, cw, l, v, s, col);
    }
    y + ((cells.len() + cols - 1) / cols) as f32 * 56.0
}

fn header(c: &mut Canvas, w: f32, name: &str, sub: &str, big: Option<(String, &str)>) {
    c.text_box(name, 16.0, true, hex(text()), 20.0, 12.0, w - 150.0, 24.0, Align::Left);
    if !sub.is_empty() {
        c.text_box(&c.fit(sub, 11.0, false, w - 150.0), 11.0, false, hex(muted()), 20.0, 36.0, w - 150.0, 16.0, Align::Left);
    }
    if let Some((v, col)) = big {
        c.text_box(&v, 24.0, true, hex(col), w - 140.0, 10.0, 120.0, 40.0, Align::Right);
    }
}

fn legend(c: &mut Canvas, x: f32, y: f32, items: &[(&str, String, &str)]) {
    let mut cx = x;
    for (l, v, col) in items {
        c.fill_rrect(cx, y + 6.0, 8.0, 8.0, 2.5, hex(col), 1.0);
        let t = format!("{} {}", l, v);
        c.text_box(&t, 11.0, false, hex(text()), cx + 13.0, y, 200.0, 20.0, Align::Left);
        cx += 13.0 + c.measure(&t, 11.0, false) + 18.0;
    }
}

fn hbar_row(c: &mut Canvas, x: f32, y: f32, w: f32, label: &str, v: f32, txt: &str, col: &str) {
    c.text_box(&c.fit(label, 11.5, false, 130.0), 11.5, false, hex(text()), x, y, 134.0, 22.0, Align::Left);
    pbar(c, x + 138.0, y + 8.0, w - 138.0 - 66.0, 6.0, v, col);
    c.text_box(txt, 11.5, true, hex(text()), x + w - 62.0, y, 62.0, 22.0, Align::Right);
}

// =====================================================================
//  Processor
// =====================================================================
pub fn h_sys() -> i32 {
    800
}

pub fn draw_sys(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    let m = MON.lock().unwrap().clone();
    let threads = m.cores.len();
    let sub = format!("{}{}", m.cpu_name, if m.phys > 0 { format!(" · {} cores, {} threads", m.phys, threads) } else { String::new() });
    header(c, w, "Processor", &sub, Some((format!("{}%", rd(m.cpu as f64)), pct_color(m.cpu as f64))));
    let hist = CPU_HIST.lock().unwrap().clone();
    card(c, 16.0, 62.0, w - 32.0, 112.0);
    graph(c, 28.0, 72.0, w - 56.0, 92.0, &[(&hist, "#4CC2FF", true)], 100.0);
    c.text_box("60 s", 9.5, false, hex(muted()), 30.0, 150.0, 40.0, 14.0, Align::Left);
    // cores
    title(c, "LOAD PER CORE", 20.0, 184.0);
    let n = threads.max(1);
    let gx = 20.0;
    let cw = (w - 40.0) / n as f32;
    for (i, v) in m.cores.iter().enumerate() {
        let bx = gx + i as f32 * cw + 3.0;
        let bw = cw - 6.0;
        c.fill_rrect(bx, 204.0, bw, 44.0, 4.0, hex(ov()), 0.07);
        let hh = (44.0 * v / 100.0).max(2.0);
        c.fill_rrect(bx, 248.0 - hh, bw, hh, 4.0, hex(pct_color(*v as f64)), 0.9);
        c.text_box(&format!("{}", rd(*v as f64)), 9.5, true, hex(text()), bx, 250.0, bw, 14.0, Align::Center);
    }
    // stats
    let cells = [
        ("Frequency", ghz(m.mhz), format!("base {:.1}", m.base_mhz / 1000.0), text()),
        ("Kernel time", format!("{} %", rd(m.kernel as f64)), "of total".to_string(), text()),
        ("Uptime", widgets::uptime().1, String::new(), text()),
        ("Processes", m.procs.to_string(), String::new(), text()),
        ("Threads", count(m.threads as f32), String::new(), text()),
        ("Handles", count(m.handles as f32), String::new(), text()),
        ("Context switches", count(m.ctx), "/ s".to_string(), text()),
        ("System calls", count(m.syscalls), "/ s".to_string(), text()),
        ("Interruptions", count(m.interrupts), "/ s".to_string(), text()),
        ("Queue", format!("{:.0}", m.queue), "threads".to_string(), text()),
        ("OxiTaskBar", format!("{:.2} %", m.self_cpu), bytes(m.self_mem), accent()),
        (
            "Thermal zone",
            m.thermal.map(|t| format!("{:.0} °C", t)).unwrap_or_else(|| "—".into()),
            if m.thermal.is_some() { "ACPI".to_string() } else { "not exposed".to_string() },
            m.thermal.map(temp_color).unwrap_or(muted()),
        ),
    ];
    let y = stats_grid(c, 16.0, 274.0, w - 32.0, &cells);
    // memory (shortcut to the memory panel)
    let my = y + 6.0;
    let hv = hover == Some(PAct::Goto(Panel::Mem));
    if hv {
        c.fill_rrect(12.0, my - 4.0, w - 24.0, 40.0, 9.0, hex(ov()), 0.08);
    }
    title(c, "MEMORY  ›", 20.0, my);
    let rp = if m.ram_total > 0 { m.ram_used as f32 / m.ram_total as f32 } else { 0.0 };
    c.text_box(&format!("{} / {}", bytes(m.ram_used), bytes(m.ram_total)), 11.5, true, hex(text()), w - 220.0, my - 2.0, 200.0, 18.0, Align::Right);
    pbar(c, 20.0, my + 20.0, w - 40.0, 7.0, rp, pct_color(rp as f64 * 100.0));
    rects.push((Rect4 { x: 12.0, y: my - 4.0, w: w - 24.0, h: 40.0 }, PAct::Goto(Panel::Mem)));
    // processes
    let py = my + 46.0;
    title(c, "HEAVIEST PROCESSES (CPU)", 20.0, py);
    if m.top_cpu.is_empty() {
        c.text_box("Measuring…", 11.5, false, hex(muted()), 20.0, py + 22.0, 200.0, 20.0, Align::Left);
    }
    let pmax = m.top_cpu.first().map(|p| p.1).unwrap_or(1.0).max(1.0);
    for (i, (name, p)) in m.top_cpu.iter().take(6).enumerate() {
        hbar_row(c, 20.0, py + 20.0 + i as f32 * 24.0, w - 40.0, name, p / pmax, &format!("{:.1} %", p), "#4CC2FF");
    }
    let bw = button(c, rects, 20.0, h - 50.0, "Task Manager", PAct::TaskMgr, hover, true);
    button(c, rects, 20.0 + bw + 10.0, h - 50.0, "Resource Monitor", PAct::Url("resmon.exe"), hover, false);
}

// =====================================================================
//  Memory
// =====================================================================
pub fn h_mem() -> i32 {
    600
}

pub fn draw_mem(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    let m = MON.lock().unwrap().clone();
    let p = if m.ram_total > 0 { m.ram_used as f64 / m.ram_total as f64 * 100.0 } else { 0.0 };
    header(c, w, "Memory", &format!("{} installed", bytes(m.ram_total)), Some((format!("{}%", rd(p)), pct_color(p))));
    card(c, 16.0, 62.0, w - 32.0, 104.0);
    graph(c, 28.0, 72.0, w - 56.0, 84.0, &[(&m.ram_hist, "#A78BFA", true)], 100.0);
    let cells = [
        ("Used", bytes(m.ram_used), String::new(), text()),
        ("Available", bytes(m.ram_total.saturating_sub(m.ram_used)), String::new(), "#3DBE7A"),
        ("Cached", bytes(m.cache), String::new(), text()),
        ("Paged pool", bytes(m.paged), String::new(), text()),
        ("Non-paged pool", bytes(m.nonpaged), String::new(), text()),
        ("Page faults", count(m.page_faults), "/ s".to_string(), text()),
    ];
    let y = stats_grid(c, 16.0, 176.0, w - 32.0, &cells);
    title(c, "COMMITTED MEMORY (RAM + PAGE FILE)", 20.0, y + 4.0);
    c.text_box(&format!("{} / {}", bytes(m.commit), bytes(m.commit_limit)), 11.5, true, hex(text()), w - 200.0, y + 2.0, 180.0, 18.0, Align::Right);
    let cp = if m.commit_limit > 0 { m.commit as f32 / m.commit_limit as f32 } else { 0.0 };
    pbar(c, 20.0, y + 24.0, w - 40.0, 7.0, cp, pct_color(cp as f64 * 100.0));
    let py = y + 46.0;
    title(c, "HEAVIEST PROCESSES (MEMORY)", 20.0, py);
    let procs = PS.lock().unwrap().procs.clone();
    let pmax = procs.first().map(|p| p.1).unwrap_or(1).max(1) as f32;
    for (i, (n, b)) in procs.iter().take(7).enumerate() {
        hbar_row(c, 20.0, py + 20.0 + i as f32 * 24.0, w - 40.0, n, *b as f32 / pmax, &bytes(*b), "#A78BFA");
    }
    button(c, rects, 20.0, h - 50.0, "Task Manager", PAct::TaskMgr, hover, true);
}

// =====================================================================
//  Graphics card
// =====================================================================
pub fn h_gpu() -> i32 {
    let n = MON.lock().unwrap().engines.len().clamp(3, 7) as i32;
    424 + n * 24
}

pub fn draw_gpu(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    let m = MON.lock().unwrap().clone();
    let sub = format!("{}{}", if m.gpu_name.is_empty() { "Graphics card".into() } else { m.gpu_name.clone() }, if m.vram_total > 0 { format!(" · {} of VRAM", bytes(m.vram_total)) } else { String::new() });
    header(c, w, "Graphics card", &sub, Some((format!("{}%", rd(m.gpu as f64)), pct_color(m.gpu as f64))));
    card(c, 16.0, 62.0, w - 32.0, 112.0);
    graph(c, 28.0, 72.0, w - 56.0, 84.0, &[(&m.gpu_hist, "#4CC2FF", true), (&m.temp_hist, "#E8A07A", false)], 100.0);
    let mut lg = vec![("Load", format!("{} %", rd(m.gpu as f64)), "#4CC2FF")];
    if let Some(t) = m.gpu_temp {
        lg.push(("Temperature", format!("{:.0} °C", t), "#E8A07A"));
    }
    legend(c, 28.0, 156.0, &lg);
    title(c, "ENGINES", 20.0, 184.0);
    if m.engines.is_empty() {
        c.text_box("Measuring…", 11.5, false, hex(muted()), 20.0, 204.0, 200.0, 20.0, Align::Left);
    }
    for (i, (name, v)) in m.engines.iter().take(7).enumerate() {
        hbar_row(c, 20.0, 202.0 + i as f32 * 24.0, w - 40.0, name, v / 100.0, &format!("{} %", rd(*v as f64)), "#4CC2FF");
    }
    let y0 = 202.0 + m.engines.len().clamp(3, 7) as f32 * 24.0 + 8.0;
    let na = || ("—".to_string(), muted());
    let (tv, tc) = m.gpu_temp.map(|t| (format!("{:.0} °C", t), temp_color(t))).unwrap_or_else(na);
    let cells = [
        ("Temperature", tv, String::new(), tc),
        ("Fan", m.gpu_fan.map(|f| format!("{}", f)).unwrap_or("—".into()), if m.gpu_fan.is_some() { "tr/min".into() } else { String::new() }, text()),
        ("Power", m.gpu_power.map(|p| format!("{:.0} %", p)).unwrap_or("—".into()), if m.gpu_power.is_some() { "of max".into() } else { String::new() }, text()),
        ("GPU clock", m.gpu_mhz.map(ghz).unwrap_or("—".into()), m.gpu_mhz_max.map(|x| format!("max {}", ghz(x))).unwrap_or_default(), text()),
        ("Memory clock", m.vram_mhz.map(ghz).unwrap_or("—".into()), String::new(), text()),
        ("Shared memory", bytes(m.shared_used), "used".into(), text()),
    ];
    let y = stats_grid(c, 16.0, y0, w - 32.0, &cells);
    title(c, "DEDICATED VIDEO MEMORY", 20.0, y + 4.0);
    c.text_box(&format!("{} / {}", bytes(m.vram_used), bytes(m.vram_total)), 11.5, true, hex(text()), w - 200.0, y + 2.0, 180.0, 18.0, Align::Right);
    let vp = if m.vram_total > 0 { m.vram_used as f32 / m.vram_total as f32 } else { 0.0 };
    pbar(c, 20.0, y + 24.0, w - 40.0, 7.0, vp, pct_color(vp as f64 * 100.0));
    let bw = button(c, rects, 20.0, h - 50.0, "Task Manager", PAct::TaskMgr, hover, true);
    button(c, rects, 20.0 + bw + 10.0, h - 50.0, "Graphics settings", PAct::Url("ms-settings:display-advancedgraphics"), hover, false);
}

// =====================================================================
//  Disks
// =====================================================================
pub fn h_disk() -> i32 {
    let m = MON.lock().unwrap();
    let d = m.disk_act.len().clamp(1, 4) as i32;
    let v = m.drives.len().clamp(1, 6) as i32;
    300 + d * 24 + v * 46
}

pub fn draw_disk(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    let m = MON.lock().unwrap().clone();
    header(c, w, "Disks", &format!("{} volume{}", m.drives.len(), if m.drives.len() != 1 { "s" } else { "" }), Some((format!("{}%", rd(m.disk_active as f64)), pct_color(m.disk_active as f64))));
    card(c, 16.0, 62.0, w - 32.0, 112.0);
    let mx = m.disk_hr.iter().chain(m.disk_hw.iter()).cloned().fold(1048576.0, f32::max);
    graph(c, 28.0, 72.0, w - 56.0, 84.0, &[(&m.disk_hr, "#4CC2FF", true), (&m.disk_hw, "#E8A07A", false)], mx);
    c.text_box(&format!("max {}", mods::speed(mx as f64)), 9.5, false, hex(muted()), w - 160.0, 74.0, 128.0, 14.0, Align::Right);
    legend(c, 28.0, 152.0, &[("Read", mods::speed(m.disk_r), "#4CC2FF"), ("Write", mods::speed(m.disk_w), "#E8A07A")]);
    title(c, "ACTIVITY PER PHYSICAL DISK", 20.0, 184.0);
    for (i, (n, v)) in m.disk_act.iter().take(4).enumerate() {
        hbar_row(c, 20.0, 202.0 + i as f32 * 24.0, w - 40.0, &format!("Disk {}", n), v / 100.0, &format!("{} %", rd(*v as f64)), pct_color(*v as f64));
    }
    let vy = 202.0 + m.disk_act.len().clamp(1, 4) as f32 * 24.0 + 10.0;
    title(c, "VOLUMES", 20.0, vy);
    for (i, d) in m.drives.iter().take(6).enumerate() {
        let y = vy + 20.0 + i as f32 * 46.0;
        let hv = hover == Some(PAct::Drive(i));
        if hv {
            c.fill_rrect(12.0, y - 2.0, w - 24.0, 44.0, 9.0, hex(ov()), 0.08);
        }
        let g = match d.kind {
            2 => "\u{E88E}",
            4 => "\u{E8CE}",
            _ => "\u{EDA2}",
        };
        c.text_box(g, 18.0, false, hex(accent()), 18.0, y, 30.0, 40.0, Align::Center);
        let used = d.total - d.free;
        let lab = format!("{} {}", d.root.trim_end_matches('\\'), if d.label.is_empty() { if d.kind == 2 { "Removable" } else { "Local disk" } } else { &d.label });
        c.text_box(&c.fit(&lab, 12.0, true, w - 260.0), 12.0, true, hex(text()), 56.0, y + 2.0, w - 260.0, 18.0, Align::Left);
        c.text_box(&format!("{} free of {}", bytes(d.free), bytes(d.total)), 11.0, false, hex(muted()), w - 220.0, y + 2.0, 200.0, 18.0, Align::Right);
        let f = used as f32 / d.total.max(1) as f32;
        pbar(c, 56.0, y + 26.0, w - 76.0, 6.0, f, if f > 0.9 { "#E5484D" } else if f > 0.75 { "#F5A524" } else { "#4CC2FF" });
        rects.push((Rect4 { x: 12.0, y: y - 2.0, w: w - 24.0, h: 44.0 }, PAct::Drive(i)));
    }
    let bw = button(c, rects, 20.0, h - 50.0, "Storage", PAct::Url("ms-settings:storagesense"), hover, true);
    button(c, rects, 20.0 + bw + 10.0, h - 50.0, "Disk Management", PAct::Url("diskmgmt.msc"), hover, false);
}

// =====================================================================
//  Network
// =====================================================================
fn wifi_rows() -> usize {
    let p = PS.lock().unwrap();
    if !p.nets.is_empty() {
        p.nets.len().min(7)
    } else {
        p.profiles.len().min(5)
    }
}

pub fn h_net() -> i32 {
    let denied = PS.lock().unwrap().loc_denied;
    let rows = wifi_rows().max(1) as i32;
    560 + rows * 34 + if denied { 54 } else { 0 }
}

fn iface_card(c: &mut Canvas, y: f32, w: f32, i: Option<&monitor::Iface>, wifi: bool, ws: Option<&wlan::Sig>) {
    card(c, 16.0, y, w - 32.0, 74.0);
    let up = i.map(|i| i.up).unwrap_or(false);
    let (kind, sig) = *NET.lock().unwrap();
    let sig = ws.map(|s| s.quality).unwrap_or(sig);
    if wifi {
        icon_wifi(c, 48.0, y + 34.0, if up { if kind == 2 { sig.max(20) } else { 60 } } else { 0 }, up);
    } else {
        icon_ethernet(c, 48.0, y + 40.0);
        if !up {
            c.line(38.0, y + 50.0, 58.0, y + 28.0, hex("#E5484D"), 0.9, 1.8);
        }
    }
    let name = if wifi {
        let n = NETNAME.lock().unwrap().clone();
        if up && !n.is_empty() && kind == 2 { n } else { "Wi-Fi".into() }
    } else {
        "Ethernet".into()
    };
    c.text_box(&c.fit(&name, 13.5, true, w - 240.0), 13.5, true, hex(if up { text() } else { muted() }), 80.0, y + 8.0, w - 240.0, 20.0, Align::Left);
    let l2 = match i {
        None => "No adapter detected".to_string(),
        Some(i) if !i.up => format!("{} · {}", if wifi { "Disconnected" } else { "Cable unplugged" }, i.desc),
        Some(i) => {
            let mut s = bits(i.speed);
            if let (true, Some(g)) = (wifi, ws) {
                let mut l = vec![format!("Signal {} %", g.quality)];
                if let Some(r) = g.rssi {
                    l.push(format!("{} dBm ({})", r, wlan::verdict(g).0.to_lowercase()));
                }
                if let Some(f) = g.freq_mhz {
                    l.push(wlan::band(f).to_string());
                }
                if let Some(ch) = g.channel {
                    l.push(format!("channel {}", ch));
                }
                if !g.phy.is_empty() {
                    l.push(g.phy.to_string());
                }
                l.push(format!("{} Mb/s", g.rx_mbps.max(g.tx_mbps)));
                s = l.join(" · ");
            } else if wifi && kind == 2 {
                s = format!("Signal {} % · {}", sig, s);
            }
            s
        }
    };
    c.text_box(&c.fit(&l2, 11.0, false, w - 120.0), 11.0, false, hex(muted()), 80.0, y + 28.0, w - 120.0, 16.0, Align::Left);
    if let Some(i) = i.filter(|i| i.up) {
        let l3 = format!("{}{}", if i.ipv4.is_empty() { "—".into() } else { i.ipv4.clone() }, if i.gateway.is_empty() { String::new() } else { format!(" · gateway {}", i.gateway) });
        c.text_box(&c.fit(&l3, 10.5, false, w - 120.0), 10.5, false, hex(muted()), 80.0, y + 46.0, w - 120.0, 16.0, Align::Left);
        c.text_box(&format!("\u{2193} {}", mods::speed(i.down)), 11.5, true, hex("#4CC2FF"), w - 160.0, y + 8.0, 128.0, 18.0, Align::Right);
        c.text_box(&format!("\u{2191} {}", mods::speed(i.upl)), 11.5, true, hex("#E8A07A"), w - 160.0, y + 26.0, 128.0, 18.0, Align::Right);
    }
}

pub fn draw_network(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    let m = MON.lock().unwrap().clone();
    c.text_box("Network", 16.0, true, hex(text()), 20.0, 12.0, 200.0, 24.0, Align::Left);
    // public IP (click = copy)
    let pubtxt = if m.public_ip.is_empty() { "Public IP…".to_string() } else { format!("Public IP {}", m.public_ip) };
    let pw = c.measure(&pubtxt, 11.0, false) + 20.0;
    let hv = hover == Some(PAct::CopyPubIp);
    c.fill_rrect(w - pw - 18.0, 14.0, pw, 22.0, 11.0, hex(ov()), if hv { 0.14 } else { 0.06 });
    c.text_box(&pubtxt, 11.0, false, hex(if hv { text() } else { muted() }), w - pw - 18.0, 14.0, pw, 22.0, Align::Center);
    rects.push((Rect4 { x: w - pw - 18.0, y: 14.0, w: pw, h: 22.0 }, PAct::CopyPubIp));
    iface_card(c, 46.0, w, m.wifi.as_ref(), true, m.wsig.as_ref());
    iface_card(c, 128.0, w, m.eth.as_ref(), false, None);
    // traffic
    title(c, "TRAFFIC (60 S)", 20.0, 212.0);
    let sel = m.wifi.as_ref().filter(|i| i.up).or(m.eth.as_ref().filter(|i| i.up)).or(m.wifi.as_ref());
    let (hd, hu) = sel.map(|i| (i.hd.clone(), i.hu.clone())).unwrap_or_default();
    let mx = hd.iter().chain(hu.iter()).cloned().fold(65536.0, f32::max);
    card(c, 16.0, 230.0, w - 32.0, 110.0);
    graph(c, 28.0, 240.0, w - 56.0, 72.0, &[(&hd, "#4CC2FF", true), (&hu, "#E8A07A", false)], mx);
    c.text_box(&format!("max {}", mods::speed(mx as f64)), 9.5, false, hex(muted()), w - 160.0, 242.0, 128.0, 14.0, Align::Right);
    let (rx, tx) = (m.wifi.as_ref().map(|i| i.rx).unwrap_or(0) + m.eth.as_ref().map(|i| i.rx).unwrap_or(0), m.wifi.as_ref().map(|i| i.tx).unwrap_or(0) + m.eth.as_ref().map(|i| i.tx).unwrap_or(0));
    legend(c, 28.0, 316.0, &[("Received", bytes(rx), "#4CC2FF"), ("Sent", bytes(tx), "#E8A07A")]);
    // latency
    let ly = 352.0;
    title(c, "LATENCY (1.1.1.1)", 20.0, ly);
    let ok: Vec<f32> = m.ping_hist.iter().cloned().filter(|v| *v >= 0.0).collect();
    let avg = if ok.is_empty() { 0.0 } else { ok.iter().sum::<f32>() / ok.len() as f32 };
    let (ptxt, pcol) = match m.ping {
        Some(p) => (format!("{:.0} ms", p), ping_color(p)),
        None => (if m.ping_sent == 0 { "…".into() } else { "lost".into() }, if m.ping_sent == 0 { muted() } else { "#E5484D" }),
    };
    c.text_box(&ptxt, 15.0, true, hex(pcol), 20.0, ly + 18.0, 80.0, 24.0, Align::Left);
    c.text_box(&format!("avg {:.0} ms · lost {}/{}", avg, m.ping_lost, m.ping_sent), 10.5, false, hex(muted()), 20.0, ly + 42.0, 200.0, 16.0, Align::Left);
    let pmx = m.ping_hist.iter().cloned().fold(30.0, f32::max);
    graph(c, 220.0, ly + 18.0, w - 240.0, 38.0, &[(&m.ping_hist, "#A78BFA", true)], pmx);
    // details
    let dns = sel.map(|i| i.dns.clone()).unwrap_or_default();
    let mac = sel.map(|i| i.mac.clone()).unwrap_or_default();
    let det = format!("DNS {} · MAC {}", if dns.is_empty() { "—" } else { &dns }, if mac.is_empty() { "—" } else { &mac });
    c.text_box(&c.fit(&det, 10.5, false, w - 40.0), 10.5, false, hex(muted()), 20.0, ly + 66.0, w - 40.0, 16.0, Align::Left);
    // Wi-Fi
    let (nets, profiles, loading, denied) = {
        let p = PS.lock().unwrap();
        (p.nets.clone(), p.profiles.clone(), p.net_loading, p.loc_denied)
    };
    let wy = ly + 96.0;
    let cur = NETNAME.lock().unwrap().clone();
    if !nets.is_empty() || !denied {
        title(c, if loading { "SEARCHING FOR NETWORKS…" } else { "NEARBY WI-FI NETWORKS" }, 20.0, wy);
        if nets.is_empty() && !loading {
            c.text_box("No Wi-Fi network detected", 11.5, false, hex(muted()), 20.0, wy + 22.0, w - 40.0, 20.0, Align::Left);
        }
        for (i, n) in nets.iter().take(7).enumerate() {
            let y = wy + 18.0 + i as f32 * 34.0;
            let hv = hover == Some(PAct::NetConnect(i));
            if hv || n.current {
                c.fill_rrect(14.0, y, w - 28.0, 30.0, 9.0, hex(ov()), if hv { 0.10 } else { 0.05 });
            }
            for k in 0..4 {
                let on = n.sig as usize >= 20 + k * 20;
                c.fill_rrect(26.0 + k as f32 * 5.5, y + 21.0 - (k as f32 + 1.0) * 4.0, 3.6, (k as f32 + 1.0) * 4.0, 1.2, hex(text()), if on { 1.0 } else { 0.22 });
            }
            c.text_box(&c.fit(&n.ssid, 12.5, n.current, w - 170.0), 12.5, n.current, hex(if n.current { accent() } else { text() }), 56.0, y, w - 170.0, 30.0, Align::Left);
            c.text_box(if n.current { "connected" } else if hv { "connect" } else { "" }, 10.5, true, hex(accent()), w - 140.0, y, 84.0, 30.0, Align::Right);
            if n.secured {
                c.fill_rrect(w - 46.0, y + 14.0, 11.0, 8.0, 2.0, hex(muted()), 0.9);
                c.stroke_rrect(w - 44.0, y + 8.0, 7.0, 8.0, 3.0, hex(muted()), 0.9, 1.4);
            }
            rects.push((Rect4 { x: 14.0, y, w: w - 28.0, h: 30.0 }, PAct::NetConnect(i)));
        }
    } else {
        // without location, Windows hides nearby networks: offer the saved networks instead
        title(c, "SAVED WI-FI NETWORKS", 20.0, wy);
        if profiles.is_empty() {
            c.text_box("No saved network", 11.5, false, hex(muted()), 20.0, wy + 22.0, w - 40.0, 20.0, Align::Left);
        }
        for (i, n) in profiles.iter().take(5).enumerate() {
            let y = wy + 18.0 + i as f32 * 34.0;
            let hv = hover == Some(PAct::NetProfile(i));
            let is_cur = *n == cur;
            if hv || is_cur {
                c.fill_rrect(14.0, y, w - 28.0, 30.0, 9.0, hex(ov()), if hv { 0.10 } else { 0.05 });
            }
            c.text_box("\u{E701}", 13.0, false, hex(if is_cur { accent() } else { muted() }), 20.0, y, 30.0, 30.0, Align::Center);
            c.text_box(&c.fit(n, 12.5, is_cur, w - 190.0), 12.5, is_cur, hex(if is_cur { accent() } else { text() }), 56.0, y, w - 190.0, 30.0, Align::Left);
            c.text_box(if is_cur { "connected" } else if hv { "connect" } else { "" }, 10.5, true, hex(accent()), w - 150.0, y, 128.0, 30.0, Align::Right);
            rects.push((Rect4 { x: 14.0, y, w: w - 28.0, h: 30.0 }, PAct::NetProfile(i)));
        }
        let ny = wy + 18.0 + profiles.len().clamp(1, 5) as f32 * 34.0 + 4.0;
        for (k, l) in wrap(c, "Nearby networks are only visible with location turned on (a Windows rule).", 10.5, w - 40.0).iter().take(2).enumerate() {
            c.text_box(l, 10.5, false, hex(muted()), 20.0, ny + k as f32 * 15.0, w - 40.0, 15.0, Align::Left);
        }
        let bw = button(c, rects, 20.0, ny + 32.0 - 6.0 + 4.0, "Windows list", PAct::Url("ms-availablenetworks:"), hover, false);
        button(c, rects, 20.0 + bw + 8.0, ny + 30.0, "Turn on location", PAct::NetLocation, hover, false);
    }
    let by = h - 50.0;
    let bw = button(c, rects, 20.0, by, "Network settings", PAct::NetSettings, hover, true);
    let _ = bw;
    let rw = c.measure("Refresh", 12.0, true) + 28.0;
    button(c, rects, w - rw - 20.0, by, "Refresh", PAct::Refresh, hover, false);
}

// =====================================================================
//  Sound: master volume, output, input, apps
// =====================================================================
pub fn h_vol() -> i32 {
    let d = audio::DEVS.lock().unwrap();
    let mix = PS.lock().unwrap().mixer.len().min(8).max(1);
    let (o, i) = (d.outs.len().clamp(1, 8), d.ins.len().clamp(1, 6));
    (104 + 26 + o * 32 + 14 + 26 + i * 32 + 44 + 14 + 26 + mix * 42 + 12) as i32
}

fn dev_row(c: &mut Canvas, rects: &mut Vec<(Rect4, PAct)>, y: f32, w: f32, d: &audio::Dev, input: bool, act: PAct, hover: Option<PAct>) {
    let hv = hover == Some(act);
    if hv || d.default {
        c.fill_rrect(14.0, y, w - 28.0, 30.0, 9.0, hex(ov()), if hv { 0.10 } else { 0.05 });
    }
    // radio button
    c.stroke_rrect(22.0, y + 8.0, 14.0, 14.0, 7.0, hex(if d.default { accent() } else { muted() }), 0.9, 1.5);
    if d.default {
        c.circle(29.0, y + 15.0, 4.0, hex(accent()), 1.0);
    }
    c.text_box(audio::glyph(&d.name, input), 13.0, false, hex(if d.default { accent() } else { muted() }), 42.0, y, 24.0, 30.0, Align::Center);
    c.text_box(&c.fit(&d.name, 12.0, d.default, w - 100.0), 12.0, d.default, hex(text()), 70.0, y, w - 90.0, 30.0, Align::Left);
    rects.push((Rect4 { x: 14.0, y, w: w - 28.0, h: 30.0 }, act));
}

pub fn draw_volume(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    let (vol, mute) = *VOL.lock().unwrap();
    c.text_box("Sound", 16.0, true, hex(text()), 20.0, 12.0, 200.0, 24.0, Align::Left);
    let hv = hover == Some(PAct::VolMute);
    c.fill_rrect(18.0, 46.0, 40.0, 40.0, 11.0, hex(ov()), if hv { 0.16 } else { 0.07 });
    icon_volume(c, 38.0, 66.0, vol, mute);
    rects.push((Rect4 { x: 18.0, y: 46.0, w: 40.0, h: 40.0 }, PAct::VolMute));
    slider(c, rects, 74.0, 66.0, w - 74.0 - 64.0, if mute { 0.0 } else { vol }, PAct::VolSlider, hover);
    c.text_box(&format!("{}", rd((vol * 100.0) as f64)), 15.0, true, hex(if mute { muted() } else { text() }), w - 58.0, 50.0, 40.0, 32.0, Align::Right);
    let d = audio::DEVS.lock().unwrap().clone();
    let mut y = 104.0;
    title(c, "OUTPUT", 20.0, y);
    y += 22.0;
    if d.outs.is_empty() {
        c.text_box("No audio output", 11.5, false, hex(muted()), 20.0, y, w - 40.0, 30.0, Align::Left);
    }
    for (i, o) in d.outs.iter().take(8).enumerate() {
        dev_row(c, rects, y + i as f32 * 32.0, w, o, false, PAct::AudioOut(i), hover);
    }
    y += d.outs.len().clamp(1, 8) as f32 * 32.0 + 14.0;
    title(c, "ENTER", 20.0, y);
    y += 22.0;
    if d.ins.is_empty() {
        c.text_box("No microphone", 11.5, false, hex(muted()), 20.0, y, w - 40.0, 30.0, Align::Left);
    }
    for (i, o) in d.ins.iter().take(6).enumerate() {
        dev_row(c, rects, y + i as f32 * 32.0, w, o, true, PAct::AudioIn(i), hover);
    }
    y += d.ins.len().clamp(1, 6) as f32 * 32.0 + 6.0;
    if d.has_mic {
        let hv = hover == Some(PAct::MicMute);
        c.fill_rrect(18.0, y, 34.0, 32.0, 9.0, hex(if d.mic_mute { "#E5484D" } else { ov() }), if d.mic_mute { 0.25 } else if hv { 0.16 } else { 0.07 });
        c.text_box("\u{E720}", 14.0, false, hex(if d.mic_mute { "#E5484D" } else { text() }), 18.0, y, 34.0, 32.0, Align::Center);
        if d.mic_mute {
            c.line(27.0, y + 8.0, 43.0, y + 24.0, hex("#E5484D"), 1.0, 1.8);
        }
        rects.push((Rect4 { x: 18.0, y, w: 34.0, h: 32.0 }, PAct::MicMute));
        slider(c, rects, 70.0, y + 16.0, w - 70.0 - 64.0, if d.mic_mute { 0.0 } else { d.mic_level }, PAct::MicSlider, hover);
        c.text_box(&format!("{}", rd(d.mic_level as f64 * 100.0)), 12.0, true, hex(muted()), w - 58.0, y, 40.0, 32.0, Align::Right);
    }
    y += 38.0 + 14.0;
    title(c, "APPS", 20.0, y);
    y += 22.0;
    let mix = PS.lock().unwrap().mixer.clone();
    if mix.is_empty() {
        c.text_box("No app is playing sound", 11.5, false, hex(muted()), 20.0, y + 4.0, w - 40.0, 20.0, Align::Left);
    }
    for (i, m) in mix.iter().take(8).enumerate() {
        let ry = y + i as f32 * 42.0;
        c.text_box(&c.fit(&m.name, 12.0, false, 100.0), 12.0, false, hex(text()), 20.0, ry, 104.0, 32.0, Align::Left);
        slider(c, rects, 130.0, ry + 16.0, w - 130.0 - 64.0, if m.mute { 0.0 } else { m.vol }, PAct::MixSlider(i), hover);
        c.text_box(&format!("{}", rd((m.vol * 100.0) as f64)), 12.0, true, hex(muted()), w - 58.0, ry, 40.0, 32.0, Align::Right);
    }
    let _ = h;
}
