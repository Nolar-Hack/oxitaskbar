//! Linux-style virtual desktops: 3x3 grid, main desktop in the center, arrow-key moves
//! (Ctrl+Alt+arrows everywhere, arrows in the panel), custom names, preview of the apps of
//! each desktop, on-screen marker at every switch.
//!
//! Windows only lays its desktops out in one row: the center cell is desktop 1 (the one
//! that already existed), the other cells are desktops 2 to 9 in reading order. The current
//! desktop and the desktop list are read from the registry. We switch straight to a desktop by
//! moving an invisible window of ours there and activating it (see `jump`); Ctrl+Win+arrows as fallback.
use crate::*;
use pop::{button, frame, PAct};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};

pub const CENTER: usize = 4;

/// Index of the Windows desktop placed in the center (the main desktop), chosen at first launch:
/// the one being worked on.
fn center_idx() -> usize {
    CFG.lock().unwrap().desk_center.unwrap_or(0).min(8)
}

/// grid cell (read left to right, top to bottom) -> Windows desktop index:
/// the center is the main desktop, the other cells take the other indexes in order.
pub fn cell_idx(cell: usize) -> usize {
    let c = center_idx();
    if cell == CENTER {
        return c;
    }
    let others: Vec<usize> = (0..9).filter(|i| *i != c).collect();
    let k = if cell < CENTER { cell } else { cell - 1 };
    others[k]
}

/// The current desktop becomes the main desktop (center cell), its neighbours reorder around it.
pub fn set_center_current() {
    let cur = DS.lock().unwrap().current;
    CFG.lock().unwrap().desk_center = Some(cur);
    save_cfg();
    sync_names_soon();
    unsafe { redraw() };
}
const DEFAULT_NAMES: [&str; 9] = ["Communication", "Work", "Development", "Music", "Main", "Passwords", "Modding", "Gaming", "Video"];

pub fn cell_of(idx: usize) -> usize {
    (0..9).find(|&c| cell_idx(c) == idx).unwrap_or(CENTER)
}

pub fn name(cell: usize) -> String {
    let c = CFG.lock().unwrap();
    c.desk_names.get(cell).filter(|s| !s.trim().is_empty()).cloned().unwrap_or_else(|| DEFAULT_NAMES[cell].to_string())
}

pub fn default_names() -> Vec<String> {
    DEFAULT_NAMES.iter().map(|s| s.to_string()).collect()
}

// ---------- state ----------
pub struct DeskWin {
    pub idx: usize,
    pub hwnd: isize,
    pub icon: Option<Arc<Pixmap>>,
}
pub struct Ds {
    pub count: usize,
    pub current: usize,
    pub wins: Vec<DeskWin>,
    pub occupied: [u8; 9],
    pub sel: usize,
    pub edit: Option<(usize, String)>,
    pub busy: bool,
    /// cell targeted while Ctrl+Alt are held (we go there on release)
    pub pending: Option<usize>,
}
pub static DS: Mutex<Ds> = Mutex::new(Ds { count: 1, current: 0, wins: Vec::new(), occupied: [0; 9], sel: CENTER, edit: None, busy: false, pending: None });

fn reg_bin(sub: &str, val: PCWSTR) -> Option<Vec<u8>> {
    let w: Vec<u16> = sub.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut sz = 0u32;
        RegGetValueW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr()), val, RRF_RT_REG_BINARY, None, None, Some(&mut sz)).ok().ok()?;
        let mut b = vec![0u8; sz as usize];
        RegGetValueW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr()), val, RRF_RT_REG_BINARY, None, Some(b.as_mut_ptr() as *mut c_void), Some(&mut sz)).ok().ok()?;
        b.truncate(sz as usize);
        Some(b)
    }
}

/// (desktop ids in order, index of the current desktop)
pub fn read() -> (Vec<[u8; 16]>, usize) {
    let base = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops";
    let ids: Vec<[u8; 16]> = reg_bin(base, w!("VirtualDesktopIDs")).map(|b| b.chunks_exact(16).map(|c| c.try_into().unwrap()).collect()).unwrap_or_default();
    let mut cur = reg_bin(base, w!("CurrentVirtualDesktop"));
    if cur.is_none() {
        let mut sid = 0u32;
        unsafe {
            let _ = windows::Win32::System::RemoteDesktop::ProcessIdToSessionId(GetCurrentProcessId(), &mut sid);
        }
        cur = reg_bin(&format!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\SessionInfo\\{}\\VirtualDesktops", sid), w!("CurrentVirtualDesktop"));
    }
    let idx = cur.and_then(|c| ids.iter().position(|i| i[..] == c[..])).unwrap_or(0);
    (ids, idx)
}

fn guid_bytes(g: &windows::core::GUID) -> [u8; 16] {
    let mut b = [0u8; 16];
    b[..4].copy_from_slice(&g.data1.to_le_bytes());
    b[4..6].copy_from_slice(&g.data2.to_le_bytes());
    b[6..8].copy_from_slice(&g.data3.to_le_bytes());
    b[8..].copy_from_slice(&g.data4);
    b
}

/// App windows of every desktop (with or without an icon).
unsafe fn scan(ids: &[[u8; 16]], icons: bool) -> Vec<DeskWin> {
    let Ok(vdm) = CoCreateInstance::<_, IVirtualDesktopManager>(&VirtualDesktopManager, None, CLSCTX_ALL) else { return Vec::new() };
    let mut wins: Vec<isize> = Vec::new();
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
        let v = &mut *(lp.0 as *mut Vec<isize>);
        if !IsWindowVisible(h).as_bool() || GetWindowTextLengthW(h) == 0 || is_ours(h) {
            return TRUE;
        }
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        let appw = ex & WS_EX_APPWINDOW.0 != 0;
        if ex & WS_EX_TOOLWINDOW.0 != 0 && !appw {
            return TRUE;
        }
        if let Ok(o) = GetWindow(h, GW_OWNER) {
            if !o.0.is_null() && !appw {
                return TRUE;
            }
        }
        v.push(h.0 as isize);
        TRUE
    }
    let _ = EnumWindows(Some(each), LPARAM(&mut wins as *mut _ as isize));
    let mut out = Vec::new();
    let dbg = std::env::var("OXITASKBAR_DESKDBG").is_ok();
    let mut log = String::new();
    for h in wins {
        let hw = HWND(h as *mut c_void);
        if dbg {
            let mut t = [0u16; 80];
            let n = GetWindowTextW(hw, &mut t) as usize;
            let r = vdm.GetWindowDesktopId(hw).map(|g| guid_bytes(&g));
            log += &format!("{:x} {:?} -> {:?}\n", h, String::from_utf16_lossy(&t[..n]), r.map(|b| ids.iter().position(|i| *i == b)));
        }
        let Ok(g) = vdm.GetWindowDesktopId(hw) else { continue };
        let b = guid_bytes(&g);
        let Some(idx) = ids.iter().position(|i| *i == b) else { continue };
        // windows hidden by Windows for another reason (suspended apps) have no desktop
        let icon = if icons { window_icon(hw).map(Arc::new) } else { None };
        out.push(DeskWin { idx, hwnd: h, icon });
    }
    if dbg {
        let _ = std::fs::write("deskdbg.txt", log);
    }
    out
}

/// Light update (registry + occupancy), for the widget. Returns true if the desktop changed.
pub unsafe fn tick(n: i32) -> bool {
    let (ids, cur) = read();
    let mut ch = false;
    {
        let mut d = DS.lock().unwrap();
        if d.current != cur || d.count != ids.len().max(1) {
            ch = true;
        }
        let grew = ids.len().max(1) > d.count;
        d.current = cur;
        d.count = ids.len().max(1);
        if grew {
            sync_names_soon();
        }
    }
    if n % 5 == 2 {
        adopt_windows_names(&ids);
    }
    if n % 3 == 0 || ch {
        let wins = scan(&ids, false);
        let mut occ = [0u8; 9];
        for w in &wins {
            if w.idx < 9 {
                occ[cell_of(w.idx)] = occ[cell_of(w.idx)].saturating_add(1);
            }
        }
        let mut d = DS.lock().unwrap();
        if d.occupied != occ {
            d.occupied = occ;
            ch = true;
        }
    }
    ch
}

/// Opening the panel: icons of each desktop's windows.
pub unsafe fn load_full() {
    let (ids, cur) = read();
    let wins = scan(&ids, true);
    let mut d = DS.lock().unwrap();
    d.count = ids.len().max(1);
    d.current = cur;
    d.sel = cell_of(cur);
    d.edit = None;
    d.wins = wins;
}

// ---------- desktop switching ----------
/// Goes to the desktop of cell `cell` (creating missing desktops), then shows the marker.
fn guid_of(b: &[u8; 16]) -> windows::core::GUID {
    windows::core::GUID {
        data1: u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        data2: u16::from_le_bytes([b[4], b[5]]),
        data3: u16::from_le_bytes([b[6], b[7]]),
        data4: [b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]],
    }
}

static JUMPW: AtomicIsize = AtomicIsize::new(0);

/// Invisible “springboard” window (1 px, transparent, untitled): moving it to a desktop
/// (MoveWindowToDesktop, a public API, allowed for our own windows) then activating it makes
/// Windows switch straight to that desktop, without going through the others.
unsafe extern "system" fn jump_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    DefWindowProcW(h, m, w, l)
}

unsafe fn jump_window() -> HWND {
    let v = JUMPW.load(Relaxed);
    if v != 0 && IsWindow(Some(HWND(v as *mut c_void))).as_bool() {
        return HWND(v as *mut c_void);
    }
    let hinst = GetModuleHandleW(None).unwrap_or_default();
    let class = w!("OxiTaskBarJump");
    let wc = WNDCLASSW { lpfnWndProc: Some(jump_proc), hInstance: hinst.into(), lpszClassName: class, ..Default::default() };
    RegisterClassW(&wc);
    let m = monitor();
    let hw = CreateWindowExW(
        // not WS_EX_TOOLWINDOW: Windows does not put those windows on a desktop
        WS_EX_LAYERED | WS_EX_TRANSPARENT,
        class,
        PCWSTR::null(),
        WS_POPUP,
        (m.left + m.right) / 2,
        (m.top + m.bottom) / 2,
        1,
        1,
        None,
        None,
        Some(hinst.into()),
        None,
    )
    .unwrap_or_default();
    let _ = SetLayeredWindowAttributes(hw, COLORREF(0), 0, LWA_ALPHA);
    JUMPW.store(hw.0 as isize, Relaxed);
    hw
}

/// Test without switching: moves the springboard window (not activated) to another desktop and reads its desktop back.
pub unsafe fn jump_test() -> String {
    let (ids, cur) = read();
    let Some(other) = (0..ids.len()).find(|&i| i != cur) else { return "a single desktop".into() };
    let Ok(vdm) = CoCreateInstance::<_, IVirtualDesktopManager>(&VirtualDesktopManager, None, CLSCTX_ALL) else { return "no VDM".into() };
    let hw = jump_window();
    let _ = ShowWindow(hw, SW_SHOWNOACTIVATE);
    std::thread::sleep(Duration::from_millis(100));
    let pre = vdm.GetWindowDesktopId(hw).map(|g| ids.iter().position(|i| *i == guid_bytes(&g)));
    let mv = vdm.MoveWindowToDesktop(hw, &guid_of(&ids[other]));
    std::thread::sleep(Duration::from_millis(300));
    let got = vdm.GetWindowDesktopId(hw).map(|g| ids.iter().position(|i| *i == guid_bytes(&g)));
    let after = read().1;
    let _ = DestroyWindow(hw);
    format!("before {:?} | current {} -> target {} : move {:?}, window desktop {:?}, current after {}\n", pre.map_err(|e| e.message()), cur, other, mv.map_err(|e| e.message()), got.map_err(|e| e.message()), after)
}

/// Direct switch to desktop `idx` (main thread). False if Windows refuses.
pub unsafe fn jump(idx: usize) -> bool {
    let (ids, cur) = read();
    if idx == cur {
        return true;
    }
    let Some(b) = ids.get(idx) else { return false };
    let Ok(vdm) = CoCreateInstance::<_, IVirtualDesktopManager>(&VirtualDesktopManager, None, CLSCTX_ALL) else { return false };
    let hw = jump_window();
    let _ = ShowWindow(hw, SW_SHOWNOACTIVATE);
    // the window is only put on a desktop a moment after it is shown
    for _ in 0..50 {
        if vdm.GetWindowDesktopId(hw).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    if vdm.MoveWindowToDesktop(hw, &guid_of(b)).is_err() || vdm.GetWindowDesktopId(hw).map(|g| guid_bytes(&g) != *b).unwrap_or(true) {
        let _ = ShowWindow(hw, SW_HIDE);
        return false;
    }
    // dummy key (0xE8, unassigned): Windows only lets the process that received the last input
    // take the foreground; after Ctrl+Alt are released that is no longer us.
    key_combo(&[VIRTUAL_KEY(0xE8)]);
    if !SetForegroundWindow(hw).as_bool() {
        let _ = ShowWindow(hw, SW_HIDE);
        return false;
    }
    // Windows switches desktop; we then hand focus back to the top app of that desktop
    for _ in 0..100 {
        if read().1 == idx {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    if read().1 != idx {
        let _ = ShowWindow(hw, SW_HIDE);
        return false;
    }
    // focus goes back to the top app of that desktop (or the desktop itself if it is empty)
    let top = scan(&ids, false).into_iter().find(|w| w.idx == idx && !IsIconic(HWND(w.hwnd as *mut c_void)).as_bool()).map(|w| w.hwnd);
    match top {
        Some(t) => {
            let _ = SetForegroundWindow(HWND(t as *mut c_void));
        }
        None => {
            let _ = SetForegroundWindow(GetShellWindow());
        }
    }
    let _ = ShowWindow(hw, SW_HIDE);
    true
}

pub fn go(cell: usize) {
    {
        let mut d = DS.lock().unwrap();
        if d.busy {
            return;
        }
        d.busy = true;
    }
    let target = cell_idx(cell);
    // existing desktop: direct switch on the main thread
    if target < read().0.len() {
        unsafe {
            let _ = PostMessageW(Some(hbar()), WM_DESK_JUMP, WPARAM(target), LPARAM(0));
        }
        return;
    }
    std::thread::spawn(move || unsafe {
        let (ids, _) = read();
        let mut count = ids.len().max(1);
        // missing desktops: Ctrl+Win+D creates one at the end (and goes straight there)
        while count <= target {
            key_combo(&[VK_CONTROL, VK_LWIN, VIRTUAL_KEY(b'D' as u16)]);
            std::thread::sleep(Duration::from_millis(300));
            count += 1;
        }
        let _ = PostMessageW(Some(hbar()), WM_DESK_JUMP, WPARAM(target), LPARAM(0));
    });
}

/// Fallback if the direct switch fails: Ctrl+Win+arrows.
pub fn go_by_keys(target: usize) {
    std::thread::spawn(move || unsafe {
        let (_, cur) = read();
        let steps = target as i32 - cur as i32;
        for _ in 0..steps.abs() {
            key_combo(&[VK_CONTROL, VK_LWIN, if steps > 0 { VK_RIGHT } else { VK_LEFT }]);
            std::thread::sleep(Duration::from_millis(90));
        }
        std::thread::sleep(Duration::from_millis(220));
        DS.lock().unwrap().busy = false;
        let _ = PostMessageW(Some(hbar()), WM_DESK, WPARAM(0), LPARAM(0));
    });
}

/// Move in the grid (dx, dy) from the current desktop; no wrapping at the edges.
/// Like KDE: while Ctrl+Alt are held, each arrow moves the targeted cell in the marker,
/// and the desktop switch happens on release. (Sending Ctrl+Win+arrow while the user
/// still holds Alt would give Ctrl+Alt+Win+arrow, which Windows ignores.)
pub fn step(dx: i32, dy: i32) {
    let base = {
        let d = DS.lock().unwrap();
        if d.busy {
            return;
        }
        d.pending
    };
    let c = base.unwrap_or_else(|| cell_of(read().1)) as i32;
    let (x, y) = ((c % 3 + dx).clamp(0, 2), (c / 3 + dy).clamp(0, 2));
    let nc = (y * 3 + x) as usize;
    let first = {
        let mut d = DS.lock().unwrap();
        let first = d.pending.is_none();
        d.pending = Some(nc);
        first
    };
    unsafe { show_osd() };
    if !first {
        return;
    }
    std::thread::spawn(|| unsafe {
        let held = || [VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN, VK_SHIFT].iter().any(|k| GetAsyncKeyState(k.0 as i32) as u16 & 0x8000 != 0);
        let t = Instant::now();
        while held() && t.elapsed() < Duration::from_secs(8) {
            std::thread::sleep(Duration::from_millis(15));
        }
        let target = DS.lock().unwrap().pending.take();
        let cur = cell_of(read().1);
        match target {
            Some(t) if t != cur => go(t),
            _ => {
                let _ = PostMessageW(Some(hbar()), WM_DESK, WPARAM(0), LPARAM(0));
            }
        }
    });
}

/// Creates the 9 desktops and goes back to the main one.
pub fn create_all() {
    let last = (0..9).max_by_key(|&c| cell_idx(c)).unwrap_or(8);
    go(last);
    std::thread::spawn(|| {
        for _ in 0..60 {
            std::thread::sleep(Duration::from_millis(100));
            if !DS.lock().unwrap().busy {
                break;
            }
        }
        go(CENTER);
    });
}

pub const OSD_SIZE: (i32, i32) = (318, 262);

pub unsafe fn show_osd() {
    let _ = tick(0);
    let m = monitor();
    let (w, h) = OSD_SIZE;
    pop::open_xy(2, Panel::DeskOsd, (m.left + m.right) / 2 - w / 2, Some((m.top + m.bottom) / 2 - h / 2));
    let _ = SetTimer(Some(hbar()), T_TOAST, 1100, None);
    pop::refresh_open();
}

// ---------- drawing ----------
/// Mini 3x3 grid for the bar.
pub fn draw_widget(c: &mut Canvas, x: f32, w: f32) {
    let d = DS.lock().unwrap();
    let cur = cell_of(d.current);
    let (cw, ch, g) = (7.0, 5.0, 2.0);
    let (gx, gy) = (x + (w - (3.0 * cw + 2.0 * g)) / 2.0, ISL_Y + (ISL_H - (3.0 * ch + 2.0 * g)) / 2.0);
    for cell in 0..9 {
        let (cx, cy) = (gx + (cell % 3) as f32 * (cw + g), gy + (cell / 3) as f32 * (ch + g));
        let exists = cell_idx(cell) < d.count;
        if cell == cur {
            c.fill_rrect(cx, cy, cw, ch, 1.5, hex(accent()), 1.0);
        } else if d.occupied[cell] > 0 {
            c.fill_rrect(cx, cy, cw, ch, 1.5, hex(text()), 0.55);
        } else if exists {
            c.stroke_rrect(cx + 0.5, cy + 0.5, cw - 1.0, ch - 1.0, 1.5, hex(text()), 0.45, 1.0);
        } else {
            c.fill_rrect(cx, cy, cw, ch, 1.5, hex(ov()), 0.12);
        }
    }
}

pub const CELL_W: f32 = 196.0;
pub const CELL_H: f32 = 118.0;
const GAP: f32 = 12.0;

pub fn panel_size() -> (i32, i32) {
    ((3.0 * CELL_W + 4.0 * GAP + 8.0) as i32, (60.0 + 3.0 * CELL_H + 2.0 * GAP + 78.0) as i32)
}

pub fn draw_panel(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    let d = DS.lock().unwrap();
    let cur = cell_of(d.current);
    c.text_box("Virtual desktops", 16.0, true, hex(text()), 20.0, 12.0, 300.0, 24.0, Align::Left);
    c.text_box(&format!("{} · {}", name(cur), if d.count >= 9 { "9 desktops".to_string() } else { format!("{} desktop{} of 9", d.count, if d.count != 1 { "s" } else { "" }) }), 11.0, false, hex(muted()), 20.0, 36.0, 400.0, 16.0, Align::Left);
    let x0 = (w - (3.0 * CELL_W + 2.0 * GAP)) / 2.0;
    for cell in 0..9 {
        let (cx, cy) = (x0 + (cell % 3) as f32 * (CELL_W + GAP), 62.0 + (cell / 3) as f32 * (CELL_H + GAP));
        let idx = cell_idx(cell);
        let exists = idx < d.count;
        let hv = hover == Some(PAct::DeskCell(cell));
        let is_cur = cell == cur;
        let r = 12.0f32.min(rad() + 4.0);
        c.fill_rrect(cx, cy, CELL_W, CELL_H, r, hex(ov()), if hv { 0.11 } else if exists { 0.055 } else { 0.025 });
        if is_cur {
            c.fill_rrect(cx, cy, CELL_W, CELL_H, r, hex(accent()), 0.10);
            c.stroke_rrect(cx + 1.0, cy + 1.0, CELL_W - 2.0, CELL_H - 2.0, r, hex(accent()), 1.0, 2.0);
        } else if d.sel == cell {
            c.stroke_rrect(cx + 1.0, cy + 1.0, CELL_W - 2.0, CELL_H - 2.0, r, hex(text()), 0.55, 1.5);
        } else {
            c.stroke_rrect(cx + 0.5, cy + 0.5, CELL_W - 1.0, CELL_H - 1.0, r, hex(ov()), 0.08, 1.0);
        }
        rects.push((Rect4 { x: cx, y: cy, w: CELL_W, h: CELL_H }, PAct::DeskCell(cell)));
        // number + name (click on the name = rename)
        let num = format!("{}", cell + 1);
        c.fill_rrect(cx + 10.0, cy + 10.0, 20.0, 20.0, 6.0, hex(if is_cur { accent() } else { ov() }), if is_cur { 1.0 } else { 0.10 });
        c.text_box(&num, 10.5, true, hex(if is_cur { on_accent() } else { muted() }), cx + 10.0, cy + 10.0, 20.0, 20.0, Align::Center);
        let editing = d.edit.as_ref().filter(|e| e.0 == cell).map(|e| e.1.clone());
        let label = editing.clone().unwrap_or_else(|| name(cell));
        let lx = cx + 38.0;
        let lw = CELL_W - 48.0;
        let nh = hover == Some(PAct::DeskRename(cell));
        if editing.is_some() {
            c.fill_rrect(lx - 4.0, cy + 8.0, lw + 2.0, 24.0, 6.0, hex(ov()), 0.14);
            c.stroke_rrect(lx - 4.0, cy + 8.0, lw + 2.0, 24.0, 6.0, hex(accent()), 0.9, 1.2);
            let tw = c.measure(&label, 12.5, true).min(lw - 6.0);
            c.text_box(&c.fit(&label, 12.5, true, lw - 6.0), 12.5, true, hex(text()), lx, cy + 8.0, lw - 6.0, 24.0, Align::Left);
            c.fill_rrect(lx + tw + 1.0, cy + 13.0, 1.5, 14.0, 0.7, hex(accent()), 1.0);
        } else {
            if nh {
                c.fill_rrect(lx - 4.0, cy + 8.0, c.measure(&label, 12.5, true).min(lw) + 26.0, 24.0, 6.0, hex(ov()), 0.10);
                c.text_box("\u{E70F}", 10.0, false, hex(muted()), lx + c.measure(&label, 12.5, true).min(lw - 20.0) + 4.0, cy + 8.0, 16.0, 24.0, Align::Center);
            }
            c.text_box(&c.fit(&label, 12.5, true, lw - 18.0), 12.5, true, hex(if exists { text() } else { muted() }), lx, cy + 8.0, lw - 18.0, 24.0, Align::Left);
        }
        rects.push((Rect4 { x: lx - 4.0, y: cy + 8.0, w: (c.measure(&label, 12.5, true) + 26.0).min(lw + 2.0), h: 24.0 }, PAct::DeskRename(cell)));
        // content
        if !exists {
            c.text_box("+ create this desktop", 11.0, false, hex(muted()), cx, cy + 46.0, CELL_W, CELL_H - 56.0, Align::Center);
            continue;
        }
        let icons: Vec<&DeskWin> = d.wins.iter().filter(|w| w.idx == idx).collect();
        if icons.is_empty() {
            c.text_box(if d.wins.is_empty() && d.occupied[cell] > 0 { "…" } else { "empty" }, 11.0, false, hex(muted()), cx, cy + 46.0, CELL_W, CELL_H - 56.0, Align::Center);
        }
        let per_row = 6;
        for (k, wdw) in icons.iter().take(11).enumerate() {
            let (ix, iy) = (cx + 12.0 + (k % per_row) as f32 * 29.0, cy + 44.0 + (k / per_row) as f32 * 32.0);
            c.fill_rrect(ix, iy, 26.0, 26.0, 7.0, hex(ov()), 0.06);
            match &wdw.icon {
                Some(p) => c.icon(p, ix + 3.0, iy + 3.0, 20.0),
                None => c.text_box("\u{E737}", 12.0, false, hex(muted()), ix, iy, 26.0, 26.0, Align::Center),
            }
        }
        if icons.len() > 11 {
            c.text_box(&format!("+{}", icons.len() - 11), 10.5, true, hex(muted()), cx + 12.0 + 5.0 * 29.0, cy + 76.0, 26.0, 26.0, Align::Center);
        }
        if is_cur {
            c.text_box("current", 9.5, true, hex(accent()), cx + CELL_W - 70.0, cy + CELL_H - 22.0, 60.0, 14.0, Align::Right);
        }
    }
    let fy = 62.0 + 3.0 * CELL_H + 2.0 * GAP + 14.0;
    c.text_box("Ctrl+Win+arrows (or Ctrl+Alt): switch desktop · arrows + Enter here · F2: rename", 10.5, false, hex(muted()), 20.0, fy, w - 40.0, 16.0, Align::Left);
    let by = h - 46.0;
    let mut bx = 20.0;
    if d.count < 9 {
        bx += button(c, rects, bx, by, "Create the 9 desktops", PAct::DeskCreate, hover, true) + 10.0;
    }
    button(c, rects, bx, by, "Task view", PAct::DeskView, hover, d.count >= 9);
}

/// On-screen marker after a desktop switch.
pub fn draw_osd(c: &mut Canvas, w: f32, h: f32) {
    frame(c, w, h);
    let d = DS.lock().unwrap();
    let cur = d.pending.unwrap_or_else(|| cell_of(d.current));
    let here = cell_of(d.current);
    c.text_box(&name(cur), 17.0, true, hex(text()), 0.0, 14.0, w, 26.0, Align::Center);
    let sub = if d.pending.is_some() && cur != here {
        format!("Desktop {} · release to go there{}", cur + 1, if cell_idx(cur) >= d.count { " (it will be created)" } else { "" })
    } else {
        format!("Desktop {}", cur + 1)
    };
    c.text_box(&sub, 10.5, false, hex(muted()), 0.0, 40.0, w, 16.0, Align::Center);
    let (cw, ch, g) = (86.0, 54.0, 8.0);
    let x0 = (w - (3.0 * cw + 2.0 * g)) / 2.0;
    for cell in 0..9 {
        let (cx, cy) = (x0 + (cell % 3) as f32 * (cw + g), 66.0 + (cell / 3) as f32 * (ch + g));
        let exists = cell_idx(cell) < d.count;
        if cell == cur {
            c.fill_rrect(cx, cy, cw, ch, 9.0, hex(accent()), 0.9);
        } else if cell == here {
            c.stroke_rrect(cx + 0.5, cy + 0.5, cw - 1.0, ch - 1.0, 9.0, hex(accent()), 0.8, 1.5);
        } else {
            c.fill_rrect(cx, cy, cw, ch, 9.0, hex(ov()), if exists { 0.08 } else { 0.03 });
            if d.occupied[cell] > 0 {
                c.fill_rrect(cx + cw / 2.0 - 3.0, cy + ch - 10.0, 6.0, 3.0, 1.5, hex(text()), 0.5);
            }
        }
        let n = name(cell);
        c.text_box(&c.fit(&n, 10.0, cell == cur, cw - 8.0), 10.0, cell == cur, hex(if cell == cur { on_accent() } else { muted() }), cx + 4.0, cy, cw - 8.0, ch, Align::Center);
    }
    let _ = h;
}

// ---------- panel keyboard ----------
pub unsafe fn key(vk: u16) -> bool {
    let editing = DS.lock().unwrap().edit.is_some();
    if editing {
        if vk == VK_RETURN.0 {
            commit_edit();
        } else if vk == VK_ESCAPE.0 {
            DS.lock().unwrap().edit = None;
        } else if vk == VK_BACK.0 {
            if let Some(e) = DS.lock().unwrap().edit.as_mut() {
                e.1.pop();
            }
        }
        return true;
    }
    let mut d = DS.lock().unwrap();
    let (x, y) = ((d.sel % 3) as i32, (d.sel / 3) as i32);
    let (nx, ny) = match vk {
        v if v == VK_LEFT.0 => (x - 1, y),
        v if v == VK_RIGHT.0 => (x + 1, y),
        v if v == VK_UP.0 => (x, y - 1),
        v if v == VK_DOWN.0 => (x, y + 1),
        v if v == VK_RETURN.0 => {
            let s = d.sel;
            drop(d);
            pop::close(0);
            go(s);
            return true;
        }
        v if v == VK_F2.0 => {
            let s = d.sel;
            d.edit = Some((s, String::new()));
            return true;
        }
        v if (0x31..=0x39).contains(&v) => {
            drop(d);
            pop::close(0);
            go((vk - 0x31) as usize);
            return true;
        }
        _ => return false,
    };
    d.sel = (ny.clamp(0, 2) * 3 + nx.clamp(0, 2)) as usize;
    true
}

pub fn chr(ch: u32) {
    let mut d = DS.lock().unwrap();
    if let Some(e) = d.edit.as_mut() {
        if let Some(c) = char::from_u32(ch) {
            if !c.is_control() && e.1.chars().count() < 28 {
                e.1.push(c);
            }
        }
    }
}

pub fn start_edit(cell: usize) {
    let mut d = DS.lock().unwrap();
    d.sel = cell;
    d.edit = Some((cell, String::new()));
}

pub unsafe fn commit_edit() {
    let e = DS.lock().unwrap().edit.take();
    if let Some((cell, s)) = e {
        let s = s.trim().to_string();
        {
            let mut c = CFG.lock().unwrap();
            if c.desk_names.len() < 9 {
                c.desk_names = default_names();
            }
            c.desk_names[cell] = if s.is_empty() { DEFAULT_NAMES[cell].to_string() } else { s };
        }
        save_cfg();
        sync_names_soon();
        redraw();
    }
}

// =====================================================================
//  Ctrl+Win+arrows: we replace the Windows shortcut with the grid
// =====================================================================
static HOOKED: AtomicBool = AtomicBool::new(false);
static ARROW_DOWN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static KEYS_ON: AtomicBool = AtomicBool::new(true);

/// Low-level keyboard hook on its own thread (with its message loop), so that a busy
/// main thread never slows typing down.
pub fn start_hook() {
    KEYS_ON.store(CFG.lock().unwrap().desk_keys, Relaxed);
    if HOOKED.swap(true, Relaxed) {
        return;
    }
    std::thread::spawn(|| unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let Ok(_h) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_proc), Some(hinst.into()), 0) else { return };
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

unsafe extern "system" fn ll_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        let vk = k.vkCode as u16;
        let id = match vk {
            x if x == VK_LEFT.0 => 10,
            x if x == VK_RIGHT.0 => 11,
            x if x == VK_UP.0 => 12,
            x if x == VK_DOWN.0 => 13,
            _ => 0,
        };
        let injected = k.flags.0 & LLKHF_INJECTED.0 != 0;
        if id != 0 && !injected && KEYS_ON.load(Relaxed) {
            let down = |v: VIRTUAL_KEY| GetAsyncKeyState(v.0 as i32) as u16 & 0x8000 != 0;
            let win = down(VK_LWIN) || down(VK_RWIN);
            let bit = 1u32 << (id - 10);
            let up_msg = wp.0 as u32 == WM_KEYUP || wp.0 as u32 == WM_SYSKEYUP;
            if up_msg {
                // release of an arrow whose press we swallowed
                if ARROW_DOWN.fetch_and(!bit, Relaxed) & bit != 0 {
                    return LRESULT(1);
                }
            } else if win && down(VK_CONTROL) && !down(VK_MENU) && !down(VK_SHIFT) {
                // a single step per press (no auto-repeat)
                if ARROW_DOWN.fetch_or(bit, Relaxed) & bit == 0 {
                    let _ = PostMessageW(Some(hbar()), WM_HOTKEY, WPARAM(id as usize), LPARAM(0));
                    // dummy key: otherwise releasing Win alone would open the Start menu
                    key_combo(&[VIRTUAL_KEY(0xE8)]);
                }
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

pub fn toggle_keys() {
    {
        let mut c = CFG.lock().unwrap();
        c.desk_keys = !c.desk_keys;
        KEYS_ON.store(c.desk_keys, Relaxed);
    }
    save_cfg();
}

// =====================================================================
//  Desktop names in Windows (Win+Tab): internal Explorer interface
// =====================================================================
const CLSID_IMMERSIVE_SHELL: windows::core::GUID = windows::core::GUID::from_u128(0xC2F03A33_21F5_47FA_B4BB_156362A2F239);
const SID_VDM_INTERNAL: windows::core::GUID = windows::core::GUID::from_u128(0xC5E0CDCA_7B6E_41B2_9FC4_D93975CC467B);
/// (IID of IVirtualDesktopManagerInternal, index of FindDesktop, index of SetDesktopName) per
/// Windows version; a known IID guarantees the table layout (Microsoft changes the IID each
/// time the interface changes).
const VDMI: [(u128, usize, usize); 2] = [
    (0x53F5CA0B_158F_4124_900C_057158060B27, 14, 16), // 24H2 and later
    (0xA3175F2D_239C_4BD2_8AA0_EEBA8B0B138E, 13, 15), // 22H2 / 23H2
];

/// Internal interface and its layout, or None if this Windows version is not recognized.
unsafe fn vdmi() -> Option<(*mut c_void, usize, usize)> {
    use windows::Win32::System::Com::IServiceProvider;
    let sp: IServiceProvider = CoCreateInstance(&CLSID_IMMERSIVE_SHELL, None, CLSCTX_LOCAL_SERVER).ok()?;
    for (iid, find, setname) in VDMI {
        let mut p: *mut c_void = std::ptr::null_mut();
        let qs: unsafe extern "system" fn(*mut c_void, *const windows::core::GUID, *const windows::core::GUID, *mut *mut c_void) -> windows::core::HRESULT = vcall(sp.as_raw(), 3);
        if qs(sp.as_raw(), &SID_VDM_INTERNAL, &windows::core::GUID::from_u128(iid), &mut p).is_ok() && !p.is_null() {
            return Some((p, find, setname));
        }
    }
    None
}

unsafe fn vcall<T>(p: *mut c_void, i: usize) -> T {
    let vt = *(p as *const *const usize);
    std::mem::transmute_copy(&*vt.add(i))
}

unsafe fn release(p: *mut c_void) {
    let f: unsafe extern "system" fn(*mut c_void) -> u32 = vcall(p, 2);
    f(p);
}

/// Side-effect-free diagnostic: interface found? Does GetCount (index 3) match the registry?
pub unsafe fn names_probe() -> String {
    let (ids, _) = read();
    match vdmi() {
        None => format!("internal interface not recognized ; {} desktops in the registry", ids.len()),
        Some((p, find, setname)) => {
            let get_count: unsafe extern "system" fn(*mut c_void, *mut i32) -> windows::core::HRESULT = vcall(p, 3);
            let mut n = -1;
            let hr = get_count(p, &mut n);
            release(p);
            format!("interface OK (FindDesktop {}, SetDesktopName {}) ; GetCount {:?} -> {} ; registry {}", find, setname, hr, n, ids.len())
        }
    }
}

/// Gives each Windows desktop the name of its grid cell. False if impossible.
pub unsafe fn push_names() -> bool {
    let (ids, _) = read();
    let Some((p, find, setname)) = vdmi() else { return false };
    let get_count: unsafe extern "system" fn(*mut c_void, *mut i32) -> windows::core::HRESULT = vcall(p, 3);
    let mut n = -1;
    // safeguard: the layout must match what we already know
    if get_count(p, &mut n).is_err() || n as usize != ids.len() {
        release(p);
        return false;
    }
    let find_desktop: unsafe extern "system" fn(*mut c_void, *const windows::core::GUID, *mut *mut c_void) -> windows::core::HRESULT = vcall(p, find);
    let set_name: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> windows::core::HRESULT = vcall(p, setname);
    let mut ok = true;
    for cell in 0..9 {
        let idx = cell_idx(cell);
        let Some(b) = ids.get(idx) else { continue };
        let mut d: *mut c_void = std::ptr::null_mut();
        if find_desktop(p, &guid_of(b), &mut d).is_err() || d.is_null() {
            ok = false;
            continue;
        }
        let h = windows::core::HSTRING::from(name(cell));
        let raw: *mut c_void = std::mem::transmute_copy(&h);
        if set_name(p, d, raw).is_err() {
            ok = false;
        }
        release(d);
    }
    release(p);
    ok
}

/// Names sent to Windows last time (per cell), to recognize a rename done in Win+Tab.
static PUSHED: Mutex<Vec<String>> = Mutex::new(Vec::new());
static SYNCING: AtomicBool = AtomicBool::new(false);

/// Sends our names to Windows (separate thread: the call goes through Explorer).
pub fn sync_names_soon() {
    if SYNCING.swap(true, Relaxed) {
        return;
    }
    std::thread::spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        std::thread::sleep(Duration::from_millis(300));
        let names: Vec<String> = (0..9).map(name).collect();
        if push_names() {
            *PUSHED.lock().unwrap() = names;
        }
        SYNCING.store(false, Relaxed);
    });
}

fn guid_str(b: &[u8; 16]) -> String {
    let g = guid_of(b);
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        g.data1, g.data2, g.data3, g.data4[0], g.data4[1], g.data4[2], g.data4[3], g.data4[4], g.data4[5], g.data4[6], g.data4[7]
    )
}

fn windows_name(b: &[u8; 16]) -> Option<String> {
    let key: Vec<u16> = format!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops\\Desktops\\{}", guid_str(b)).encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut buf = [0u16; 260];
        let mut sz = (buf.len() * 2) as u32;
        RegGetValueW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), w!("Name"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut c_void), Some(&mut sz)).ok().ok()?;
        let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
        Some(String::from_utf16_lossy(&buf[..n]))
    }
}

/// A desktop renamed in Win+Tab: the grid takes that name.
fn adopt_windows_names(ids: &[[u8; 16]]) {
    let pushed = PUSHED.lock().unwrap().clone();
    if pushed.len() < 9 || SYNCING.load(Relaxed) {
        return;
    }
    let mut changed = false;
    for cell in 0..9 {
        let Some(b) = ids.get(cell_idx(cell)) else { continue };
        let Some(wn) = windows_name(b).filter(|s| !s.trim().is_empty()) else { continue };
        if wn != name(cell) && wn != pushed[cell] {
            let mut c = CFG.lock().unwrap();
            if c.desk_names.len() < 9 {
                c.desk_names = default_names();
            }
            c.desk_names[cell] = wn.clone();
            changed = true;
        }
    }
    if changed {
        *PUSHED.lock().unwrap() = (0..9).map(name).collect();
        save_cfg();
    }
}
