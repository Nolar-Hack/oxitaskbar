//! Task Manager-style app monitor: processor, memory, graphics card and
//! disk per app (processes grouped by executable), sort by column, filter
//! apps / all processes, foreground, end task with confirmation.
use crate::*;
use pop::{button, frame, PAct};
use std::collections::HashMap;
use monitor::MON;

#[derive(Clone, Default)]
pub struct App {
    pub key: String,  // lowercase executable
    pub name: String, // readable name
    pub pids: Vec<u32>,
    pub cpu: f32,
    pub mem: u64, // private memory (like Task Manager)
    pub gpu: f32,
    pub vram: u64,
    pub disk: f64, // bytes/s
    pub threads: u32,
    pub handles: u32,
    pub win: Option<isize>,
    pub icon: Option<Arc<Pixmap>>,
    pub critical: bool,
    pub system: bool, // Windows process (session 0 or system kernel)
}

pub struct St {
    pub apps: Vec<App>,
    pub nproc: usize,
    pub loaded: bool,
    pub sort: u8, // 0 name, 1 cpu, 2 memory, 3 gpu, 4 disk
    pub bg: bool,  // user background process
    pub sys: bool, // system process
    pub confirm: Option<String>,
    pub scroll: usize,
    pub shown: Vec<String>,
}
pub static ST: Mutex<St> = Mutex::new(St { apps: Vec::new(), nproc: 0, loaded: false, sort: 1, bg: false, sys: false, confirm: None, scroll: 0, shown: Vec::new() });
/// 1: widget shown, 2: panel open
pub static WANT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);

const SYSTEM: &[&str] = &[
    "system", "registry", "smss.exe", "csrss.exe", "wininit.exe", "services.exe", "lsass.exe", "lsaiso.exe", "winlogon.exe", "svchost.exe", "fontdrvhost.exe", "dwm.exe",
    "memory compression", "secure system", "audiodg.exe", "spoolsv.exe", "sihost.exe", "ctfmon.exe", "taskhostw.exe", "runtimebroker.exe", "searchhost.exe", "startmenuexperiencehost.exe",
    "shellexperiencehost.exe", "textinputhost.exe", "dllhost.exe", "conhost.exe", "wudfhost.exe", "smartscreen.exe", "securityhealthservice.exe", "msmpeng.exe", "nissrv.exe",
];

/// Lowercase name of our executable, whatever it is called on disk.
pub fn own_exe() -> &'static str {
    static N: OnceLock<String> = OnceLock::new();
    N.get_or_init(|| std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase())).unwrap_or_default())
}

const CRITICAL: &[&str] = &[
    "system", "registry", "smss.exe", "csrss.exe", "wininit.exe", "services.exe", "lsass.exe", "lsaiso.exe", "winlogon.exe", "svchost.exe", "fontdrvhost.exe", "dwm.exe",
    "memory compression", "secure system", "explorer.exe", "sihost.exe", "ctfmon.exe", "audiodg.exe", "spoolsv.exe",
];

// ---------- measuring ----------
struct Prev {
    t: Instant,
    cpu: HashMap<u32, i64>,
    io: HashMap<u32, u64>,
}

struct Proc {
    pid: u32,
    name: String,
    cpu_time: i64,
    io: u64,
    mem: u64,
    threads: u32,
    handles: u32,
    session: u32,
}

/// Every process in one call (NtQuerySystemInformation, class 5).
unsafe fn processes() -> Vec<Proc> {
    static F: OnceLock<Option<monitor::NtQsi>> = OnceLock::new();
    let f = F.get_or_init(|| monitor::proc_addr(w!("ntdll.dll"), windows::core::s!("NtQuerySystemInformation")).map(|p| std::mem::transmute::<_, monitor::NtQsi>(p)));
    let Some(f) = f else { return Vec::new() };
    let mut buf: Vec<u8> = vec![0; 1 << 20];
    loop {
        let mut ret = 0u32;
        let st = f(5, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, &mut ret);
        if st == 0 {
            break;
        }
        if st as u32 == 0xC0000004 && buf.len() < (64 << 20) {
            buf = vec![0; (ret as usize).max(buf.len() * 2) + 65536];
            continue;
        }
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut off = 0usize;
    loop {
        if off + 256 > buf.len() {
            break; // truncated entry
        }
        let p = buf.as_ptr().add(off);
        let rd32 = |o: usize| std::ptr::read_unaligned(p.add(o) as *const u32);
        let rd64 = |o: usize| std::ptr::read_unaligned(p.add(o) as *const u64);
        let next = rd32(0) as usize;
        let pid = rd64(80) as u32;
        let len = std::ptr::read_unaligned(p.add(56) as *const u16) as usize / 2;
        let sptr = rd64(64) as *const u16;
        let name = if pid == 0 {
            "Idle".to_string()
        } else if sptr.is_null() || len == 0 {
            "System".to_string()
        } else {
            String::from_utf16_lossy(std::slice::from_raw_parts(sptr, len))
        };
        out.push(Proc {
            pid,
            name,
            cpu_time: (rd64(40) + rd64(48)) as i64,
            io: rd64(232).wrapping_add(rd64(240)),
            mem: rd64(8),
            threads: rd32(4),
            handles: rd32(96),
            session: rd32(100),
        });
        if next == 0 {
            break;
        }
        off += next;
    }
    out
}

/// Main visible window of each process (pid -> hwnd).
unsafe fn windows_by_pid() -> HashMap<u32, isize> {
    let mut m: HashMap<u32, isize> = HashMap::new();
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
        let m = &mut *(lp.0 as *mut HashMap<u32, isize>);
        if !IsWindowVisible(h).as_bool() || GetWindowTextLengthW(h) == 0 || is_ours(h) {
            return TRUE;
        }
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        if ex & WS_EX_TOOLWINDOW.0 != 0 {
            return TRUE;
        }
        // window hidden by the app itself (touch keyboard…); those of other desktops
        // (hidden by the shell) are still apps
        let mut cloak = 0u32;
        let _ = windows::Win32::Graphics::Dwm::DwmGetWindowAttribute(h, windows::Win32::Graphics::Dwm::DWMWA_CLOAKED, &mut cloak as *mut u32 as *mut c_void, 4);
        if cloak & 1 != 0 {
            return TRUE;
        }
        if let Ok(o) = GetWindow(h, GW_OWNER) {
            if !o.0.is_null() {
                return TRUE;
            }
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        // Store app: the frame belongs to ApplicationFrameHost, the content to the real process
        let mut cls = [0u16; 32];
        let n = GetClassNameW(h, &mut cls) as usize;
        if String::from_utf16_lossy(&cls[..n]) == "ApplicationFrameWindow" {
            unsafe extern "system" fn child(c: HWND, lp: LPARAM) -> BOOL {
                let (host, out) = &mut *(lp.0 as *mut (u32, u32));
                let mut p = 0u32;
                GetWindowThreadProcessId(c, Some(&mut p));
                if p != *host {
                    *out = p;
                    return FALSE;
                }
                TRUE
            }
            let mut st = (pid, 0u32);
            let _ = EnumChildWindows(Some(h), Some(child), LPARAM(&mut st as *mut _ as isize));
            if st.1 != 0 {
                pid = st.1;
            }
        }
        m.entry(pid).or_insert(h.0 as isize);
        TRUE
    }
    let _ = EnumWindows(Some(each), LPARAM(&mut m as *mut _ as isize));
    m
}

unsafe fn image_path(pid: u32) -> Option<String> {
    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n);
    let _ = CloseHandle(h);
    r.ok()?;
    Some(String::from_utf16_lossy(&buf[..n as usize]))
}

fn pid_of(inst: &str) -> Option<u32> {
    let s = inst.strip_prefix("pid_")?;
    s.split('_').next()?.parse().ok()
}

struct Gpu {
    q: monitor::Pdh,
    eng: Option<windows::Win32::System::Performance::PDH_HCOUNTER>,
    mem: Option<windows::Win32::System::Performance::PDH_HCOUNTER>,
}

unsafe fn gpu_by_pid(g: &Option<Gpu>) -> (HashMap<u32, f32>, HashMap<u32, u64>) {
    let (mut util, mut vram) = (HashMap::new(), HashMap::new());
    let Some(g) = g else { return (util, vram) };
    g.q.collect();
    // usage: sum per engine, then the busiest engine (like Task Manager)
    let mut per: HashMap<(u32, String), f32> = HashMap::new();
    for (inst, v) in monitor::pdh_array(g.eng) {
        if let Some(pid) = pid_of(&inst) {
            let eng = inst.rsplit("engtype_").next().unwrap_or("").to_string();
            *per.entry((pid, eng)).or_default() += v as f32;
        }
    }
    for ((pid, _), v) in per {
        let e = util.entry(pid).or_insert(0.0f32);
        *e = e.max(v.min(100.0));
    }
    for (inst, v) in monitor::pdh_array(g.mem) {
        if let Some(pid) = pid_of(&inst) {
            *vram.entry(pid).or_default() += v as u64;
        }
    }
    (util, vram)
}

pub fn start() {
    if RUNNING.swap(true, Relaxed) {
        return;
    }
    load_view();
    std::thread::spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let ncpu = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
        let mut prev: Option<Prev> = None;
        let mut gpu: Option<Gpu> = None;
        let mut paths: HashMap<u32, Option<String>> = HashMap::new();
        let mut names: HashMap<String, (String, Option<Arc<Pixmap>>)> = HashMap::new();
        loop {
            let want = WANT.load(Relaxed);
            if want == 0 {
                prev = None;
                gpu = None;
                std::thread::sleep(Duration::from_millis(700));
                continue;
            }
            if gpu.is_none() {
                if let Some(q) = monitor::Pdh::new() {
                    let eng = q.add("\\GPU Engine(*)\\Utilization Percentage");
                    let mem = q.add("\\GPU Process Memory(*)\\Dedicated Usage");
                    q.collect();
                    gpu = Some(Gpu { q, eng, mem });
                }
            }
            let p0 = prof::cpu_ms();
            let procs = processes();
            prof::add("apps: processes", p0);
            let p0 = prof::cpu_ms();
            let now = Instant::now();
            let (gutil, gvram) = gpu_by_pid(&gpu);
            prof::add("apps: gpu (pdh)", p0);
            let p0 = prof::cpu_ms();
            let wins = windows_by_pid();
            prof::add("apps: windows", p0);
            let pg = prof::cpu_ms();
            let dt = prev.as_ref().map(|p| now.duration_since(p.t).as_secs_f64()).unwrap_or(0.0);
            let mut groups: HashMap<String, App> = HashMap::new();
            let mut cur_cpu = HashMap::new();
            let mut cur_io = HashMap::new();
            let live: std::collections::HashSet<u32> = procs.iter().map(|p| p.pid).collect();
            paths.retain(|k, _| live.contains(k));
            for p in &procs {
                if p.pid == 0 {
                    continue;
                }
                cur_cpu.insert(p.pid, p.cpu_time);
                cur_io.insert(p.pid, p.io);
                let key = p.name.to_lowercase();
                let a = groups.entry(key.clone()).or_insert_with(|| App {
                    key: key.clone(),
                    critical: CRITICAL.contains(&key.as_str()) || key == own_exe() || p.session == 0,
                    system: SYSTEM.contains(&key.as_str()) || p.session == 0,
                    ..Default::default()
                });
                if p.session == 0 {
                    a.critical = true;
                    a.system = true;
                }
                a.pids.push(p.pid);
                a.mem += p.mem;
                a.threads += p.threads;
                a.handles += p.handles;
                if let Some(pr) = &prev {
                    if dt > 0.1 {
                        if let Some(t0) = pr.cpu.get(&p.pid) {
                            a.cpu += ((p.cpu_time - t0).max(0) as f64 / 1e7 / dt / ncpu * 100.0) as f32;
                        }
                        if let Some(i0) = pr.io.get(&p.pid) {
                            a.disk += p.io.saturating_sub(*i0) as f64 / dt;
                        }
                    }
                }
                if let Some(g) = gutil.get(&p.pid) {
                    a.gpu = a.gpu.max(*g);
                }
                a.vram += gvram.get(&p.pid).copied().unwrap_or(0);
                if a.win.is_none() {
                    a.win = wins.get(&p.pid).copied();
                }
            }
            prev = Some(Prev { t: now, cpu: cur_cpu, io: cur_io });
            // readable names and icons (once per executable)
            for a in groups.values_mut() {
                if !names.contains_key(&a.key) {
                    let path = a.pids.iter().find_map(|pid| paths.entry(*pid).or_insert_with(|| image_path(*pid)).clone());
                    let nm = path.as_deref().and_then(extra::friendly_name).filter(|s| !s.trim().is_empty() && !s.contains("Operating System") && !s.contains("Système d")).unwrap_or_else(|| {
                        if a.key == "explorer.exe" {
                            return "File Explorer".to_string();
                        }
                        let k = a.key.trim_end_matches(".exe");
                        let mut c = k.chars();
                        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
                    });
                    let ic = path.as_deref().and_then(|p| file_icon(p)).map(Arc::new);
                    // no path (access denied): try again later
                    if path.is_some() || a.critical {
                        names.insert(a.key.clone(), (nm.clone(), ic.clone()));
                    }
                    a.name = nm;
                    a.icon = ic;
                } else {
                    let (n, i) = names[&a.key].clone();
                    a.name = n;
                    a.icon = i;
                }
            }
            let nproc = procs.len().saturating_sub(1);
            {
                let mut s = ST.lock().unwrap();
                s.apps = groups.into_values().filter(|a| a.key != "idle").collect();
                s.nproc = nproc;
                s.loaded = dt > 0.0;
            }
            prof::add("apps: grouping", pg);
            notify();
            std::thread::sleep(Duration::from_millis(if want & 2 != 0 { 1000 } else { 2000 }));
        }
    });
}

/// Sorted and filtered list, as displayed.
pub fn sorted(s: &St) -> Vec<App> {
    let mut v: Vec<App> = s.apps.iter().filter(|a| if a.system { s.sys } else { a.win.is_some() || s.bg }).cloned().collect();
    match s.sort {
        0 => v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
        2 => v.sort_by(|a, b| b.mem.cmp(&a.mem)),
        3 => v.sort_by(|a, b| b.gpu.partial_cmp(&a.gpu).unwrap_or(std::cmp::Ordering::Equal).then(b.vram.cmp(&a.vram))),
        4 => v.sort_by(|a, b| b.disk.partial_cmp(&a.disk).unwrap_or(std::cmp::Ordering::Equal)),
        _ => v.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal).then(b.mem.cmp(&a.mem))),
    }
    v
}

/// The heaviest ones, across all apps (for the bar).
pub fn top(by: u8) -> Option<App> {
    let s = ST.lock().unwrap();
    // the user's apps, not Windows processes (dwm, svchost…)
    let mut v: Vec<&App> = s.apps.iter().filter(|a| !a.system && a.key != own_exe()).collect();
    match by {
        2 => v.sort_by(|a, b| b.mem.cmp(&a.mem)),
        3 => v.sort_by(|a, b| b.gpu.partial_cmp(&a.gpu).unwrap_or(std::cmp::Ordering::Equal)),
        _ => v.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal)),
    }
    v.first().map(|a| (*a).clone())
}

pub unsafe fn kill(key: &str) {
    let pids: Vec<u32> = ST.lock().unwrap().apps.iter().find(|a| a.key == key && !a.critical).map(|a| a.pids.clone()).unwrap_or_default();
    for pid in pids {
        if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
            let _ = TerminateProcess(h, 1);
            let _ = CloseHandle(h);
        }
    }
}

// ---------- panel ----------
pub const W: i32 = 660;
const ROWS: usize = 14;
const ROW: f32 = 32.0;
const TOP: f32 = 96.0;
// columns: (title, right x, sort)
const COLS: [(&str, f32, u8); 4] = [("Processor", 380.0, 1), ("Memory", 470.0, 2), ("GPU", 540.0, 3), ("Disk", 618.0, 4)];

pub fn panel_h() -> i32 {
    (TOP + ROWS as f32 * ROW + 62.0) as i32
}

fn heat(c: &mut Canvas, x: f32, y: f32, w: f32, k: f32) {
    if k > 0.005 {
        c.fill_rrect(x, y + 3.0, w, ROW - 6.0, 6.0, hex(if k > 0.6 { "#E5484D" } else if k > 0.3 { "#F5A524" } else { accent() }), (0.06 + k * 0.30).min(0.36));
    }
}

pub fn draw_panel(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    let m = MON.lock().unwrap().clone();
    let mut s = ST.lock().unwrap();
    c.text_box("Applications", 16.0, true, hex(text()), 20.0, 12.0, 220.0, 24.0, Align::Left);
    let ram_p = if m.ram_total > 0 { m.ram_used as f64 / m.ram_total as f64 * 100.0 } else { 0.0 };
    let napps = s.apps.iter().filter(|a| a.win.is_some() && !a.system).count();
    let sub = format!("{} apps · {} processes · CPU {} % · RAM {} % · GPU {} %", napps, s.nproc, rd(m.cpu as f64), rd(ram_p), rd(m.gpu as f64));
    c.text_box(&sub, 11.0, false, hex(muted()), 20.0, 36.0, w - 40.0, 16.0, Align::Left);
    // filter
    // toggles: system / background processes (apps are always shown)
    let mut fx = w - 20.0;
    let (nsys, nbg) = (s.apps.iter().filter(|a| a.system).count(), s.apps.iter().filter(|a| a.win.is_none() && !a.system).count());
    for (label, n, sys) in [("System", nsys, true), ("Background", nbg, false)] {
        let label = format!("{} ({})", label, n);
        let bw = c.measure(&label, 11.0, true) + 40.0;
        fx -= bw;
        let on = if sys { s.sys } else { s.bg };
        let hv = hover == Some(PAct::AppFilter(sys));
        c.fill_rrect(fx, 12.0, bw, 24.0, 12.0, hex(if on { accent() } else { ov() }), if on { 0.9 } else if hv { 0.14 } else { 0.06 });
        // checkbox
        let (bx, byy) = (fx + 10.0, 18.0);
        c.stroke_rrect(bx, byy, 12.0, 12.0, 3.0, hex(if on { on_accent() } else { muted() }), 0.9, 1.3);
        if on {
            c.text_box("\u{E73E}", 9.0, false, hex(on_accent()), bx, byy, 12.0, 12.0, Align::Center);
        }
        c.text_box(&label, 11.0, true, hex(if on { on_accent() } else { text() }), fx + 26.0, 12.0, bw - 32.0, 24.0, Align::Left);
        rects.push((Rect4 { x: fx, y: 12.0, w: bw, h: 24.0 }, PAct::AppFilter(sys)));
        fx -= 6.0;
    }
    // column headers (click = sort)
    let hy = 64.0;
    let sort = s.sort;
    let hdr = |c: &mut Canvas, rects: &mut Vec<(Rect4, PAct)>, label: &str, x: f32, wd: f32, key: u8, right: bool| {
        let on = sort == key;
        let hv = hover == Some(PAct::AppSort(key));
        if hv {
            c.fill_rrect(x - 4.0, hy, wd + 8.0, 24.0, 6.0, hex(ov()), 0.08);
        }
        let t = if on { format!("{}{}", label, if key == 0 { " ▲" } else { " ▼" }) } else { label.to_string() };
        c.text_box(&t, 10.5, true, hex(if on { accent() } else { muted() }), x, hy, wd, 24.0, if right { Align::Right } else { Align::Left });
        rects.push((Rect4 { x: x - 4.0, y: hy, w: wd + 8.0, h: 24.0 }, PAct::AppSort(key)));
    };
    hdr(c, rects, "Name", 24.0, 200.0, 0, false);
    let colw = [80.0, 82.0, 62.0, 72.0];
    for (k, (t, xr, key)) in COLS.iter().enumerate() {
        hdr(c, rects, t, xr - colw[k], colw[k], *key, true);
    }
    c.fill_rrect(16.0, TOP - 4.0, w - 32.0, 1.0, 0.0, hex(ov()), 0.10);
    let list = sorted(&s);
    let max_scroll = list.len().saturating_sub(ROWS);
    if s.scroll > max_scroll {
        s.scroll = max_scroll;
    }
    s.shown = list.iter().skip(s.scroll).take(ROWS).map(|a| a.key.clone()).collect();
    let ncpu_total = 100.0f32;
    for (i, a) in list.iter().skip(s.scroll).take(ROWS).enumerate() {
        let y = TOP + i as f32 * ROW;
        let hv = matches!(hover, Some(PAct::AppRow(r)) | Some(PAct::AppKill(r)) if r == i);
        if hv {
            c.fill_rrect(12.0, y, w - 24.0, ROW, 8.0, hex(ov()), 0.08);
        }
        // column heat
        heat(c, COLS[0].1 - colw[0], y, colw[0] + 6.0, a.cpu / ncpu_total * 2.0);
        heat(c, COLS[1].1 - colw[1], y, colw[1] + 6.0, if m.ram_total > 0 { (a.mem as f64 / m.ram_total as f64 * 4.0) as f32 } else { 0.0 });
        heat(c, COLS[2].1 - colw[2], y, colw[2] + 6.0, a.gpu / 100.0 * 1.5);
        heat(c, COLS[3].1 - colw[3], y, colw[3] + 6.0, (a.disk / 50e6) as f32);
        match &a.icon {
            Some(ic) => c.icon(ic, 22.0, y + 7.0, 18.0),
            None => {
                c.fill_rrect(22.0, y + 7.0, 18.0, 18.0, 5.0, hex(ov()), 0.12);
            }
        }
        let n = if a.pids.len() > 1 { format!("{} ({})", a.name, a.pids.len()) } else { a.name.clone() };
        let maxw = COLS[0].1 - colw[0] - 60.0;
        c.text_box(&c.fit(&n, 12.0, a.win.is_some(), maxw), 12.0, a.win.is_some(), hex(text()), 48.0, y, maxw, ROW, Align::Left);
        let vals = [
            format!("{} %", if a.cpu >= 10.0 { format!("{:.0}", a.cpu) } else { format!("{:.1}", a.cpu) }),
            monitor::bytes(a.mem),
            if a.gpu >= 0.5 { format!("{:.0} %", a.gpu) } else { "0 %".into() },
            if a.disk >= 1024.0 { mods::speed(a.disk) } else { "0".into() },
        ];
        for (k, v) in vals.iter().enumerate() {
            let col = if k == 0 { pct_color(a.cpu as f64 * 2.0) } else { text() };
            let col = if (k == 0 && a.cpu < 1.0) || (k == 2 && a.gpu < 0.5) || (k == 3 && a.disk < 1024.0) { muted() } else { col };
            c.text_box(v, 11.5, false, hex(col), COLS[k].1 - colw[k], y, colw[k], ROW, Align::Right);
        }
        rects.push((Rect4 { x: 12.0, y, w: w - 58.0, h: ROW }, PAct::AppRow(i)));
        // end task (two clicks)
        if !a.critical {
            let confirm = s.confirm.as_deref() == Some(a.key.as_str());
            let kx = w - 40.0;
            if confirm {
                c.fill_rrect(kx - 78.0, y + 5.0, 104.0, ROW - 10.0, 8.0, hex("#E5484D"), 0.95);
                c.text_box("End task?", 10.5, true, hex("#FFFFFF"), kx - 78.0, y + 5.0, 104.0, ROW - 10.0, Align::Center);
                rects.push((Rect4 { x: kx - 78.0, y, w: 104.0, h: ROW }, PAct::AppKill(i)));
            } else if hv {
                let khv = hover == Some(PAct::AppKill(i));
                c.fill_rrect(kx, y + 5.0, 26.0, ROW - 10.0, 7.0, hex(if khv { "#E5484D" } else { ov() }), if khv { 0.95 } else { 0.10 });
                c.text_box("\u{E711}", 10.0, false, hex(if khv { "#FFFFFF" } else { muted() }), kx, y + 5.0, 26.0, ROW - 10.0, Align::Center);
                rects.push((Rect4 { x: kx, y, w: 26.0, h: ROW }, PAct::AppKill(i)));
            }
        }
    }
    if !s.loaded {
        c.text_box("Measuring…", 12.0, false, hex(muted()), 20.0, TOP + 10.0, 300.0, 20.0, Align::Left);
    } else if list.len() > ROWS {
        let shown_to = (s.scroll + ROWS).min(list.len());
        c.text_box(&format!("{}–{} of {} · wheel to scroll", s.scroll + 1, shown_to, list.len()), 10.5, false, hex(muted()), 20.0, h - 74.0, 300.0, 16.0, Align::Left);
    }
    drop(s);
    let by = h - 50.0;
    let bw = button(c, rects, 20.0, by, "Task Manager", PAct::Url("taskmgr"), hover, true);
    button(c, rects, 20.0 + bw + 10.0, by, "Resource Monitor", PAct::Url("resmon"), hover, false);
    c.text_box("Click: show the app · ✕: end task", 10.5, false, hex(muted()), w - 300.0, by, 280.0, 34.0, Align::Right);
}

pub unsafe fn action(a: PAct) {
    match a {
        PAct::AppSort(k) => {
            let mut s = ST.lock().unwrap();
            s.sort = k;
            s.scroll = 0;
            s.confirm = None;
        }
        PAct::AppFilter(sys) => {
            {
                let mut s = ST.lock().unwrap();
                if sys {
                    s.sys = !s.sys;
                } else {
                    s.bg = !s.bg;
                }
                s.scroll = 0;
                s.confirm = None;
            }
            save_view();
        }
        PAct::AppRow(i) => {
            let (win, key) = {
                let mut s = ST.lock().unwrap();
                s.confirm = None;
                let key = s.shown.get(i).cloned();
                (key.as_ref().and_then(|k| s.apps.iter().find(|a| &a.key == k)).and_then(|a| a.win), key)
            };
            let _ = key;
            if let Some(h) = win {
                pop::close(0);
                let hw = HWND(h as *mut c_void);
                if IsIconic(hw).as_bool() {
                    let _ = ShowWindow(hw, SW_RESTORE);
                }
                let _ = SetForegroundWindow(hw);
            }
        }
        PAct::AppKill(i) => {
            let key = ST.lock().unwrap().shown.get(i).cloned();
            let Some(key) = key else { return };
            let confirm = ST.lock().unwrap().confirm.clone();
            if confirm.as_deref() == Some(key.as_str()) {
                ST.lock().unwrap().confirm = None;
                let name = ST.lock().unwrap().apps.iter().find(|a| a.key == key).map(|a| a.name.clone()).unwrap_or_default();
                kill(&key);
                extra::toast(&format!("End task: {}", name), None);
            } else {
                ST.lock().unwrap().confirm = Some(key);
            }
        }
        _ => {}
    }
}

pub fn wheel(d: f32) {
    let mut s = ST.lock().unwrap();
    if d > 0.0 {
        s.scroll = s.scroll.saturating_sub(3);
    } else {
        s.scroll += 3;
    }
}

// ---------- widget elements ----------
pub fn draw_elem(c: &mut Canvas, p: &str, x: f32, w: f32) {
    let by = match p {
        "apps.ram" => 2,
        "apps.gpu" => 3,
        _ => 1,
    };
    let cap = match by {
        2 => "Memory",
        3 => "GPU",
        _ => "Processor",
    };
    let Some(a) = top(by) else {
        c.text_box(cap, 9.5, false, hex(muted()), x, ISL_Y + 3.0, w, 16.0, Align::Left);
        c.text_box("…", 11.5, true, hex(muted()), x, ISL_Y + 19.0, w, 18.0, Align::Left);
        return;
    };
    let (v, col) = match by {
        2 => (format!("RAM {}", monitor::bytes(a.mem)), text()),
        3 => (format!("GPU {:.0} %", a.gpu), pct_color(a.gpu as f64)),
        _ => (format!("CPU {:.0} %", a.cpu), pct_color(a.cpu as f64 * 2.0)),
    };
    // icon + name + value block centered in the cell
    let iw = if a.icon.is_some() { 24.0 } else { 0.0 };
    let name = c.fit(&a.name, 9.5, false, w - iw);
    let bw = (iw + c.measure(&name, 9.5, false).max(c.measure(&v, 11.5, true))).min(w);
    let bx = x + ((w - bw) / 2.0).max(0.0);
    if let Some(ic) = &a.icon {
        c.icon(ic, bx, ISL_Y + (ISL_H - 18.0) / 2.0, 18.0);
    }
    let tx = bx + iw;
    let tw = x + w - tx;
    c.text_box(&name, 9.5, false, hex(muted()), tx, ISL_Y + 4.0, tw, 16.0, Align::Left);
    c.text_box(&v, 11.5, true, hex(col), tx, ISL_Y + 20.0, tw, 18.0, Align::Left);
}

pub fn tip() -> String {
    let s = ST.lock().unwrap();
    let mut v: Vec<&App> = s.apps.iter().filter(|a| !a.system).collect();
    v.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal));
    let mut t = String::from("Most active apps");
    for a in v.iter().take(5) {
        t += &format!("\n{} · CPU {:.0} % · {}", a.name, a.cpu, monitor::bytes(a.mem));
    }
    t + "\nClick: app monitor"
}

/// Toggles saved in the config (`opts`: "apps.view" -> ["bg", "sys"]).
fn save_view() {
    let v: Vec<String> = {
        let s = ST.lock().unwrap();
        [("bg", s.bg), ("sys", s.sys)].iter().filter(|x| x.1).map(|x| x.0.to_string()).collect()
    };
    {
        let mut c = CFG.lock().unwrap();
        match c.opts.iter_mut().find(|o| o.0 == "apps.view") {
            Some(o) => o.1 = v,
            None => c.opts.push(("apps.view".into(), v)),
        }
    }
    save_cfg();
}

pub fn load_view() {
    let v = CFG.lock().unwrap().opts.iter().find(|o| o.0 == "apps.view").map(|o| o.1.clone()).unwrap_or_default();
    let mut s = ST.lock().unwrap();
    s.bg = v.iter().any(|x| x == "bg");
    s.sys = v.iter().any(|x| x == "sys");
}
