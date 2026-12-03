//! Notification area: a "Shell_TrayWnd" window of ours receives the apps' Shell_NotifyIcon
//! (like RetroBar / Cairo) and forwards them to Explorer, which stays in sync.
//! Icons keep their real actions: click, double click, the app's context menu.
use crate::*;
use windows::core::GUID;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;

#[derive(Clone)]
pub struct TIcon {
    pub hwnd: u32,
    pub uid: u32,
    pub guid: GUID,
    pub cb: u32,
    pub ver: u32,
    pub tip: String,
    pub icon: Option<Arc<Pixmap>>,
    pub hidden: bool,
    pub key: String,
    pub pid: u32,
}
pub static ICONS: Mutex<Vec<TIcon>> = Mutex::new(Vec::new());
static TRAYW: AtomicIsize = AtomicIsize::new(0);
static EXPL: AtomicIsize = AtomicIsize::new(0);
static LAST_CLICK: Mutex<(usize, u32)> = Mutex::new((usize::MAX, 0));
pub const MORE: usize = usize::MAX;
const SLOT: f32 = ICON_W;

/// Explorer's real taskbar (not our window with the same name).
pub unsafe fn explorer_tray() -> HWND {
    let cached = EXPL.load(Relaxed);
    if cached != 0 && IsWindow(Some(HWND(cached as *mut c_void))).as_bool() {
        return HWND(cached as *mut c_void);
    }
    let ours = TRAYW.load(Relaxed);
    let mut after: Option<HWND> = None;
    loop {
        let Ok(h) = FindWindowExW(None, after, w!("Shell_TrayWnd"), PCWSTR::null()) else { return HWND::default() };
        if h.0.is_null() {
            return HWND::default();
        }
        if h.0 as isize != ours {
            EXPL.store(h.0 as isize, Relaxed);
            return h;
        }
        after = Some(h);
    }
}

fn rd_u32(b: &[u8], o: usize) -> u32 {
    b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).unwrap_or(0)
}

fn rd_wstr(b: &[u8], o: usize, n: usize) -> String {
    let mut v = Vec::with_capacity(n);
    for k in 0..n {
        let i = o + k * 2;
        let Some(s) = b.get(i..i + 2) else { break };
        let c = u16::from_le_bytes([s[0], s[1]]);
        if c == 0 {
            break;
        }
        v.push(c);
    }
    String::from_utf16_lossy(&v)
}

fn rd_guid(b: &[u8], o: usize) -> GUID {
    match b.get(o..o + 16) {
        Some(s) => GUID::from_values(u32::from_le_bytes([s[0], s[1], s[2], s[3]]), u16::from_le_bytes([s[4], s[5]]), u16::from_le_bytes([s[6], s[7]]), [s[8], s[9], s[10], s[11], s[12], s[13], s[14], s[15]]),
        None => GUID::zeroed(),
    }
}

unsafe fn key_of(hwnd: u32, uid: u32) -> (String, u32) {
    let mut pid = 0u32;
    GetWindowThreadProcessId(HWND(hwnd as usize as *mut c_void), Some(&mut pid));
    let exe = exe_of(HWND(hwnd as usize as *mut c_void));
    let stem = std::path::Path::new(&exe).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    (format!("{}#{}", stem, uid), pid)
}

/// NIM_* message received from an app (NOTIFYICONDATA structure with 32-bit handles).
fn log(s: &str) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::args().any(|a| a == "--tray-log")) {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(cfg_path().with_file_name("tray.log")) {
            let _ = writeln!(f, "{}", s);
        }
    }
}

unsafe fn handle_notify(b: &[u8]) -> bool {
    log(&format!("len={} sig={:x} msg={} hwnd={:x} uid={} flags={:x} exe={}", b.len(), rd_u32(b, 0), rd_u32(b, 4), rd_u32(b, 12), rd_u32(b, 16), rd_u32(b, 20), exe_of(HWND(rd_u32(b, 12) as usize as *mut c_void))));
    if b.len() < 8 + 300 || rd_u32(b, 0) != 0x34753423 {
        return false;
    }
    let msg = rd_u32(b, 4);
    let n = 8;
    let hwnd = rd_u32(b, n + 4);
    let uid = rd_u32(b, n + 8);
    let flags = rd_u32(b, n + 12);
    let guid = if flags & 0x20 != 0 && b.len() >= n + 952 { rd_guid(b, n + 936) } else { GUID::zeroed() };
    let mut icons = ICONS.lock().unwrap();
    let idx = icons.iter().position(|i| if guid != GUID::zeroed() && i.guid != GUID::zeroed() { i.guid == guid } else { i.hwnd == hwnd && i.uid == uid });
    match msg {
        2 => {
            // NIM_DELETE
            if let Some(i) = idx {
                icons.remove(i);
            }
            return true;
        }
        4 => {
            // NIM_SETVERSION
            if let Some(i) = idx {
                icons[i].ver = rd_u32(b, n + 800);
            }
            log(&format!("  setversion idx={:?} ver={}", idx, rd_u32(b, n + 800)));
            return true;
        }
        0 | 1 => {}
        _ => return true,
    }
    // like Explorer: modifying an unknown icon fails, which makes the app
    // redo a full NIM_ADD (with its callback message, needed for clicks)
    let unknown_modify = msg == 1 && idx.map(|i| icons[i].cb == 0).unwrap_or(true) && flags & 0x01 == 0;
    let i = match idx {
        Some(i) => i,
        None => {
            if msg == 1 && hwnd == 0 {
                return false;
            }
            let (key, pid) = key_of(hwnd, uid);
            icons.push(TIcon { hwnd, uid, guid, cb: 0, ver: 0, tip: String::new(), icon: None, hidden: false, key, pid });
            icons.len() - 1
        }
    };
    let ic = &mut icons[i];
    if hwnd != 0 {
        ic.hwnd = hwnd;
    }
    if guid != GUID::zeroed() {
        ic.guid = guid;
    }
    if flags & 0x01 != 0 {
        ic.cb = rd_u32(b, n + 16);
    }
    if flags & 0x02 != 0 {
        let h = rd_u32(b, n + 20);
        if h != 0 {
            ic.icon = hicon_to_pixmap(HICON(h as i32 as isize as *mut c_void)).map(Arc::new);
            log(&format!("  icon {:x} -> {}", h, ic.icon.is_some()));
        }
    }
    if flags & 0x04 != 0 {
        ic.tip = rd_wstr(b, n + 24, 128);
    }
    if flags & 0x08 != 0 {
        let (st, mask) = (rd_u32(b, n + 280), rd_u32(b, n + 284));
        if mask & 1 != 0 {
            ic.hidden = st & 1 != 0;
        }
    }
    !unknown_modify
}

/// Answer to Shell_NotifyIconGetRect: position of the icon on screen.
unsafe fn icon_rect_query(b: &[u8]) -> Option<LRESULT> {
    if b.len() < 40 {
        return None;
    }
    let msg = rd_u32(b, 4);
    let wide64 = b.len() >= 44;
    let hwnd = rd_u32(b, 16);
    let uid = rd_u32(b, if wide64 { 24 } else { 20 });
    let guid = rd_guid(b, if wide64 { 28 } else { 24 });
    let i = {
        let icons = ICONS.lock().unwrap();
        icons.iter().position(|i| if guid != GUID::zeroed() && i.guid != GUID::zeroed() { i.guid == guid } else { i.hwnd == hwnd && i.uid == uid })?
    };
    let r = UI.lock().unwrap().rects.iter().find(|(_, a)| *a == Act::Tray(i)).map(|(r, _)| *r)?;
    let (ox, oy) = bar_origin();
    let (l, t, rr, bb) = (ox + r.x as i32, oy + r.y as i32, ox + (r.x + r.w) as i32, oy + (r.y + r.h) as i32);
    let pack = |x: i32, y: i32| LRESULT(((x as u32 & 0xFFFF) | ((y as u32 & 0xFFFF) << 16)) as isize);
    Some(if msg == 2 { pack(rr, bb) } else { pack(l, t) })
}

unsafe fn forward(wp: WPARAM, lp: LPARAM) -> LRESULT {
    let ex = explorer_tray();
    if ex.0.is_null() {
        return LRESULT(0);
    }
    let mut r = 0usize;
    let _ = SendMessageTimeoutW(ex, WM_COPYDATA, wp, lp, SMTO_ABORTIFHUNG, 2500, Some(&mut r));
    LRESULT(r as isize)
}

unsafe extern "system" fn tray_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_COPYDATA && lp.0 != 0 {
        let cds = &*(lp.0 as *const COPYDATASTRUCT);
        let data = if cds.lpData.is_null() || cds.cbData == 0 { &[][..] } else { std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize) };
        log(&format!("copydata type={} len={}", cds.dwData, cds.cbData));
        match cds.dwData {
            1 => {
                let ok = handle_notify(data);
                let _ = forward(wp, lp);
                // Explorer sometimes moves back in front while handling the message: take the lead back
                // right away (otherwise the NIM_ADD following a NIM_DELETE goes to it)
                let first = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).map(|h| h.0 as isize).unwrap_or(0);
                if first != TRAYW.load(Relaxed) {
                    log("  head taken back after forwarding");
                    keep_first_now();
                }
                notify();
                return LRESULT(ok as isize);
            }
            3 => {
                if let Some(r) = icon_rect_query(data) {
                    return r;
                }
                return forward(wp, lp);
            }
            _ => return forward(wp, lp),
        }
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

/// Creates our notification area window and asks apps to (re)declare their icons.
pub unsafe fn start() {
    if TRAYW.load(Relaxed) != 0 {
        return;
    }
    let _ = explorer_tray();
    let hinst = HINSTANCE(GetModuleHandleW(None).map(|h| h.0).unwrap_or(std::ptr::null_mut()));
    let wc = WNDCLASSW { lpfnWndProc: Some(tray_proc), hInstance: hinst, lpszClassName: w!("Shell_TrayWnd"), ..Default::default() };
    RegisterClassW(&wc);
    let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, w!("Shell_TrayWnd"), PCWSTR::null(), WS_POPUP, 0, 0, 0, 0, None, None, Some(hinst), None) else { return };
    TRAYW.store(h.0 as isize, Relaxed);
    let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    // apps declare their icons again on receiving "TaskbarCreated"
    let m = MSG_TASKBAR.load(Relaxed) as u32;
    if m != 0 {
        std::thread::spawn(move || {
            // a single pass: a second one would make some icons get deleted then lost (Bitwarden…)
            std::thread::sleep(Duration::from_millis(1500));
            announce(m);
        });
    }
}

/// Sends “TaskbarCreated” to each window, one by one: some apps (Windows Security
/// in particular) ignore the general broadcast but answer a direct send.
unsafe fn announce(m: u32) {
    let mut r = 0usize;
    let mut answered: Vec<isize> = Vec::new();
    let mine = GetCurrentProcessId();
    let mut wins: Vec<isize> = Vec::new();
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
        (*(lp.0 as *mut Vec<isize>)).push(h.0 as isize);
        BOOL(1)
    }
    let _ = EnumWindows(Some(each), LPARAM(&mut wins as *mut _ as isize));
    let expl_pid = {
        let ex = explorer_tray();
        let mut p = 0u32;
        if !ex.0.is_null() {
            GetWindowThreadProcessId(ex, Some(&mut p));
        }
        p
    };
    let mut order: Vec<(isize, u32)> = Vec::new();
    for h in wins {
        let mut pid = 0u32;
        GetWindowThreadProcessId(HWND(h as *mut c_void), Some(&mut pid));
        if pid != mine {
            order.push((h, pid));
        }
    }
    // Explorer first (its own icons), then we take the lead back before the others
    order.sort_by_key(|(_, p)| (*p != expl_pid) as u8);
    let mut lost = 0;
    let mut explorer_done = false;
    for (h, pid) in order {
        if pid != expl_pid && !explorer_done {
            explorer_done = true;
            std::thread::sleep(Duration::from_millis(400));
            keep_first_now();
        }
        let first = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).map(|h| h.0 as isize).unwrap_or(0);
        if first != TRAYW.load(Relaxed) {
            lost += 1;
            keep_first_now();
        }
        let ok = SendMessageTimeoutW(HWND(h as *mut c_void), m, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, Some(&mut r));
        if r != 0 {
            log(&format!("announce {:x} pid={} ok={} r={}", h, pid, ok.0, r));
            if pid != expl_pid {
                answered.push(h);
            }
        }
    }
    // some apps (Electron…) answer late: keep the lead for 8 more seconds
    for _ in 0..160 {
        std::thread::sleep(Duration::from_millis(50));
        let first = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).map(|h| h.0 as isize).unwrap_or(0);
        if first != TRAYW.load(Relaxed) {
            lost += 1;
            keep_first_now();
        }
    }
    log(&format!("announce: our tray lost first place {} times", lost));
    // targeted re-send: a window that handled the announcement but none of whose icons reached us
    // probably answered while Explorer was in front; only that one is re-sent
    for round in 0..2 {
        let missing: Vec<isize> = {
            let icons = ICONS.lock().unwrap();
            answered.iter().copied().filter(|h| !icons.iter().any(|i| i.hwnd == *h as u32)).collect()
        };
        if missing.is_empty() {
            break;
        }
        for h in &missing {
            keep_first_now();
            log(&format!("re-sent {} to {:x}", round + 1, h));
            let _ = SendMessageTimeoutW(HWND(*h as *mut c_void), m, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, Some(&mut r));
        }
        for _ in 0..80 {
            std::thread::sleep(Duration::from_millis(50));
            let first = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).map(|h| h.0 as isize).unwrap_or(0);
            if first != TRAYW.load(Relaxed) {
                keep_first_now();
            }
        }
    }
    log("announce done");
}

unsafe fn keep_first_now() {
    let h = TRAYW.load(Relaxed);
    if h != 0 {
        let _ = SetWindowPos(HWND(h as *mut c_void), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// Keeps our window in front of Explorer's (FindWindow takes the first in Z order).
pub unsafe fn keep_first() {
    let h = TRAYW.load(Relaxed);
    if h != 0 {
        let _ = SetWindowPos(HWND(h as *mut c_void), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
    // icons of apps that vanished without notice
    let dead = {
        let mut icons = ICONS.lock().unwrap();
        let n = icons.len();
        icons.retain(|i| IsWindow(Some(HWND(i.hwnd as usize as *mut c_void))).as_bool());
        n != icons.len()
    };
    if dead {
        redraw();
    }
}

/// On exit: hand back to Explorer.
pub unsafe fn stop() {
    let h = TRAYW.swap(0, Relaxed);
    if h != 0 {
        let _ = DestroyWindow(HWND(h as *mut c_void));
        let m = MSG_TASKBAR.load(Relaxed) as u32;
        if m != 0 {
            let _ = SendNotifyMessageW(HWND_BROADCAST, m, WPARAM(0), LPARAM(0));
        }
    }
}

// ---------- display ----------
/// Icons shown in the bar (global index) and icons tucked into the panel.
/// Explorer system icon that duplicates a bar widget (sound, network, battery).
pub fn sys_kind(ic: &TIcon) -> Option<&'static str> {
    let exe = ic.key.split('#').next().unwrap_or("").to_lowercase();
    if exe != "explorer" {
        return None;
    }
    let tip = ic.tip.to_lowercase();
    if tip.contains('%') && !["batter", "charge"].iter().any(|k| tip.contains(k)) || ["haut-parleur", "speaker", "volume", "casque", "headphone", "audio"].iter().any(|k| tip.contains(k)) || (ic.uid == 100 && tip.is_empty()) {
        Some("volume")
    } else if ["internet", "wi-fi", "réseau", "network", "ethernet"].iter().any(|k| tip.contains(k)) {
        Some("network")
    } else if ["batter", "alimentation", "power"].iter().any(|k| tip.contains(k)) {
        Some("battery")
    } else {
        None
    }
}

pub fn split(edit: bool) -> (Vec<usize>, Vec<usize>) {
    let (hidden_keys, present, order) = {
        let c = CFG.lock().unwrap();
        let p: Vec<String> = c.all_items().cloned().collect();
        (c.tray_hidden.clone(), p, c.tray_order.clone())
    };
    let icons = ICONS.lock().unwrap();
    let mut shown = Vec::new();
    let mut more = Vec::new();
    for (i, ic) in icons.iter().enumerate() {
        if ic.hidden || ic.icon.is_none() {
            continue;
        }
        // the bar widget already does better: no duplicate
        if let Some(k) = sys_kind(ic) {
            let alias: &[&str] = if k == "network" { &["network", "wifi", "ethernet"] } else { &[k] };
            if present.iter().any(|p| alias.contains(&p.as_str())) {
                continue;
            }
        }
        if !edit && hidden_keys.iter().any(|k| *k == ic.key) {
            more.push(i);
        } else {
            shown.push(i);
        }
    }
    // order chosen by the user (drag an icon onto another)
    let rank = |i: &usize| order.iter().position(|k| *k == icons[*i].key).unwrap_or(usize::MAX);
    shown.sort_by_key(|i| (rank(i), *i));
    more.sort_by_key(|i| (rank(i), *i));
    (shown, more)
}

pub fn index_of(key: &str) -> Option<usize> {
    ICONS.lock().unwrap().iter().position(|ic| ic.key == key)
}

pub fn key_at(i: usize) -> Option<String> {
    ICONS.lock().unwrap().get(i).map(|ic| ic.key.clone())
}

/// Moves icon `key` to the place of icon at index `j`. True if the order changed.
pub fn reorder(key: &str, j: usize) -> bool {
    let target = match key_at(j) {
        Some(t) if t != key => t,
        _ => return false,
    };
    let shown: Vec<String> = {
        let (s, _) = split(false);
        let icons = ICONS.lock().unwrap();
        s.iter().filter_map(|i| icons.get(*i).map(|ic| ic.key.clone())).collect()
    };
    let mut c = CFG.lock().unwrap();
    // the saved order takes the shown order, then the icons already known but absent
    let mut order = shown.clone();
    for k in c.tray_order.iter() {
        if !order.contains(k) {
            order.push(k.clone());
        }
    }
    let (Some(pa), Some(pb)) = (order.iter().position(|k| k == key), order.iter().position(|k| *k == target)) else { return false };
    let v = order.remove(pa);
    order.insert(pb, v);
    c.tray_order = order;
    true
}

pub fn width(edit: bool) -> f32 {
    let (s, m) = split(edit);
    let w = s.len() as f32 * SLOT + if m.is_empty() { 0.0 } else { 26.0 };
    if w == 0.0 && edit { 90.0 } else { w }
}

pub fn draw(c: &mut Canvas, x: f32, _hover: Option<Act>, edit: bool, rects: &mut Vec<(Rect4, Act)>) {
    let (shown, more) = split(edit);
    let hidden_keys = CFG.lock().unwrap().tray_hidden.clone();
    let icons = ICONS.lock().unwrap().clone();
    let mut px = x;
    if !more.is_empty() {
        let a = Act::Tray(MORE);
        let open = POPS.lock().unwrap()[0].panel == Some(Panel::TrayMore);
        if hover_k(a) > 0.001 || open {
            hover_icon(c, px, 24.0, None);
        }
        let up = !at_top();
        c.text_box(if up { "\u{E70E}" } else { "\u{E70D}" }, 11.0, false, hex(muted()), px, ISL_Y, 24.0, ISL_H, Align::Center);
        rects.push((Rect4 { x: px, y: 0.0, w: 24.0, h: BAR_H as f32 }, a));
        px += 26.0;
    }
    if shown.is_empty() && edit {
        c.text_box("Tray", 10.5, false, hex(muted()), x, ISL_Y, 90.0, ISL_H, Align::Center);
    }
    for i in shown {
        let Some(ic) = icons.get(i) else { continue };
        let a = Act::Tray(i);
        if hover_k(a) > 0.001 {
            hover_icon(c, px, SLOT, ic.icon.as_ref().map(|p| bar::tint(p)));
        }
        if let Some(p) = &ic.icon {
            c.icon(p, px + (SLOT - ICON_PX) / 2.0, ISL_Y + (ISL_H - ICON_PX) / 2.0, ICON_PX);
        }
        if edit && hidden_keys.iter().any(|k| *k == ic.key) {
            // hidden: veil + bar
            c.fill_rrect(px + 2.0, ISL_Y + 8.0, SLOT - 4.0, ISL_H - 16.0, 6.0, hex(island()), 0.65);
            c.line(px + 7.0, ISL_Y + ISL_H - 12.0, px + SLOT - 7.0, ISL_Y + 12.0, hex("#E5484D"), 0.9, 1.6);
        }
        rects.push((Rect4 { x: px, y: 0.0, w: SLOT, h: BAR_H as f32 }, a));
        px += SLOT;
    }
}

// ---------- tucked icons panel ----------
pub fn more_size() -> (i32, i32) {
    let n = split(false).1.len().max(1);
    let cols = n.min(6);
    let rows = (n + cols - 1) / cols;
    ((cols as f32 * 44.0 + 24.0).max(236.0) as i32, (rows as f32 * 44.0 + 66.0) as i32)
}

pub fn draw_more(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    let more = split(false).1;
    let icons = ICONS.lock().unwrap().clone();
    let cols = more.len().clamp(1, 6);
    for (k, i) in more.iter().enumerate() {
        let (x, y) = (12.0 + (k % cols) as f32 * 44.0, 12.0 + (k / cols) as f32 * 44.0);
        let a = PAct::TrayIcon(*i);
        if hover == Some(a) {
            c.fill_rrect(x, y, 40.0, 40.0, 8.0, hex(ov()), 0.12);
        }
        if let Some(p) = icons.get(*i).and_then(|ic| ic.icon.clone()) {
            c.icon(&p, x + 10.0, y + 10.0, 20.0);
        }
        rects.push((Rect4 { x, y, w: 40.0, h: 40.0 }, a));
    }
    c.line(12.0, h - 44.0, w - 12.0, h - 44.0, hex(ov()), 0.08, 1.0);
    c.text_box("Middle click: show in the bar", 10.7, false, hex(muted()), 14.0, h - 40.0, w - 28.0, 32.0, Align::Left);
}

pub unsafe fn toggle_hidden(i: usize) {
    let key = ICONS.lock().unwrap().get(i).map(|ic| ic.key.clone());
    let Some(key) = key else { return };
    {
        let mut c = CFG.lock().unwrap();
        if let Some(p) = c.tray_hidden.iter().position(|k| *k == key) {
            c.tray_hidden.remove(p);
        } else {
            c.tray_hidden.push(key);
        }
    }
    save_cfg();
    redraw();
    refresh_open();
}

// ---------- interactions ----------
pub fn tip(i: usize) -> Option<String> {
    if i == MORE {
        let n = split(false).1.len();
        return Some(format!("{} hidden icon{}\nClick to show them", n, if n != 1 { "s" } else { "" }));
    }
    let icons = ICONS.lock().unwrap();
    let ic = icons.get(i)?;
    let t = ic.tip.trim().to_string();
    let name = ic.key.split('#').next().unwrap_or("").to_string();
    Some(if t.is_empty() { name } else { t })
}

/// Anchor point passed to apps: icon center, at the screen-side edge of the bar,
/// so that their menus open above the bar and not below.
unsafe fn anchor(i: usize) -> (i32, i32) {
    let (ox, oy) = bar_origin();
    let r = UI.lock().unwrap().rects.iter().find(|(_, a)| *a == Act::Tray(i)).map(|(r, _)| *r);
    let y = if at_top() { oy + BAR_H - 2 } else { oy + ISL_Y as i32 - 2 };
    match r {
        Some(r) => (ox + (r.x + r.w / 2.0) as i32, y),
        None => {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            (p.x, p.y)
        }
    }
}

unsafe fn send(ic: &TIcon, ev: u32, at: (i32, i32)) {
    let hw = HWND(ic.hwnd as usize as *mut c_void);
    let (wp, lp) = if ic.ver >= 4 {
        (WPARAM(((at.0 as u32 & 0xFFFF) | ((at.1 as u32 & 0xFFFF) << 16)) as usize), LPARAM(((ev & 0xFFFF) | ((ic.uid & 0xFFFF) << 16)) as isize))
    } else {
        (WPARAM(ic.uid as usize), LPARAM(ev as isize))
    };
    let _ = SendNotifyMessageW(hw, ic.cb, wp, lp);
}

/// Click on an icon: we pass the app the same messages as Explorer.
pub unsafe fn click(i: usize, right: bool) {
    if i == MORE {
        if right {
            // right click on ^: choose the shown icons
            extra::bar_menu(Some("tray"));
            return;
        }
        if POPS.lock().unwrap()[0].panel == Some(Panel::TrayMore) {
            close(0);
            return;
        }
        let (x, _) = anchor(MORE);
        open(0, Panel::TrayMore, x, None);
        bar::fx_panel(Some(Act::Tray(MORE)));
        return;
    }
    if EDIT.load(Relaxed) {
        if !right {
            toggle_hidden(i);
        }
        return;
    }
    let ic = ICONS.lock().unwrap().get(i).cloned();
    let Some(ic) = ic else { return };
    if ic.cb == 0 {
        // icon only known from its updates (Defender, Windows sound…): the click cannot be
        // passed to it, so we do the equivalent action ourselves
        fallback(i, &ic, right);
        return;
    }
    let at = anchor(i);
    log(&format!("click right={} key={} hwnd={:x} uid={} cb={:x} ver={} pid={} guid={:?} tip={:?} at={:?}", right, ic.key, ic.hwnd, ic.uid, ic.cb, ic.ver, ic.pid, ic.guid, ic.tip, at));
    let _ = AllowSetForegroundWindow(ic.pid);
    if right {
        send(&ic, WM_RBUTTONDOWN, at);
        send(&ic, WM_RBUTTONUP, at);
        if ic.ver >= 4 {
            send(&ic, WM_CONTEXTMENU, at);
        }
        return;
    }
    let now = windows::Win32::System::SystemInformation::GetTickCount();
    let dbl = {
        let mut l = LAST_CLICK.lock().unwrap();
        let d = l.0 == i && now.wrapping_sub(l.1) < GetDoubleClickTime();
        *l = if d { (usize::MAX, 0) } else { (i, now) };
        d
    };
    if dbl {
        send(&ic, WM_LBUTTONDBLCLK, at);
        send(&ic, WM_LBUTTONUP, at);
    } else {
        send(&ic, WM_LBUTTONDOWN, at);
        send(&ic, WM_LBUTTONUP, at);
        if ic.ver >= 4 {
            send(&ic, WM_USER, at); // NIN_SELECT
        }
    }
}

pub unsafe fn hover(i: usize) {
    let ic = ICONS.lock().unwrap().get(i).cloned();
    if let Some(ic) = ic {
        if ic.cb != 0 {
            send(&ic, WM_MOUSEMOVE, anchor(i));
        }
    }
}

pub unsafe fn middle(i: usize) {
    if i != MORE {
        toggle_hidden(i);
        let key = key_at(i).unwrap_or_default();
        let hidden = CFG.lock().unwrap().tray_hidden.contains(&key);
        extra::toast(if hidden { "Icon tucked into ^\nMiddle-click in the panel to bring it back" } else { "Icon shown in the bar" }, if hidden { Some(Act::Tray(MORE)) } else { Some(Act::Tray(i)) });
    }
}

pub unsafe fn menu_action(_i: usize, _id: u32) {}

unsafe fn fallback(i: usize, ic: &TIcon, right: bool) {
    let exe = ic.key.split('#').next().unwrap_or("").to_lowercase();
    let tip = ic.tip.to_lowercase();
    log(&format!("fallback exe={} tip={:?}", exe, tip));
    if exe.contains("securityhealth") {
        open_url(if right { "windowsdefender://threat" } else { "windowsdefender:" });
    } else if let Some(k) = sys_kind(ic) {
        match (k, right) {
            ("volume", false) => pop::toggle_panel(Panel::Volume, Act::Tray(i)),
            ("volume", true) => open_url("ms-settings:sound"),
            ("network", false) => pop::toggle_panel(Panel::Network, Act::Tray(i)),
            ("network", true) => open_url("ms-settings:network"),
            _ => open_url("ms-settings:batterysaver"),
        }
    } else if ic.pid != 0 {
        // failing that: show the program's main window
        let target = std::cell::Cell::new(HWND::default());
        unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
            let (pid, out) = &*(lp.0 as *const (u32, std::cell::Cell<HWND>));
            let mut p = 0u32;
            GetWindowThreadProcessId(h, Some(&mut p));
            if p == *pid && IsWindowVisible(h).as_bool() && GetWindow(h, GW_OWNER).map(|o| o.0.is_null()).unwrap_or(true) && GetWindowTextLengthW(h) > 0 {
                out.set(h);
                return BOOL(0);
            }
            BOOL(1)
        }
        let data = (ic.pid, target);
        let _ = EnumWindows(Some(each), LPARAM(&data as *const _ as isize));
        let h = data.1.get();
        if !h.0.is_null() {
            activate(h.0 as isize);
        }
    }
}

/// Readable name of an icon: first line of its tooltip, otherwise the program.
pub fn label(i: usize) -> String {
    let icons = ICONS.lock().unwrap();
    let Some(ic) = icons.get(i) else { return String::new() };
    let t = ic.tip.lines().next().unwrap_or("").trim().to_string();
    if !t.is_empty() {
        return t.chars().take(40).collect();
    }
    let k = ic.key.split('#').next().unwrap_or("").to_string();
    let mut ch = k.chars();
    match ch.next() {
        Some(f) => f.to_uppercase().collect::<String>() + ch.as_str(),
        None => "Icon".into(),
    }
}
