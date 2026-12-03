//! Bars of the other screens: three islands (left, center, right) per secondary screen; by default,
//! only the apps open on that screen, in the center. The main bar then only shows the windows of its screen (and the pins).
use crate::*;
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, MonitorFromWindow, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST};

#[derive(Clone, PartialEq)]
pub struct SItem {
    pub key: String,
    pub label: String,
    pub windows: Vec<isize>,
    pub icon: Option<Arc<Pixmap>>,
    pub active: bool,
}

/// An island (window) of a screen bar.
#[derive(Default)]
struct Isl {
    hwnd: isize,
    buf: (i32, i32, Vec<u8>),
    rects: Vec<(Rect4, Act)>,
    tasks_x: f32,
    lay: Vec<(String, f32, f32)>,
    rect: RECT, // position on screen (if visible)
}

struct SBar {
    hmon: isize,
    rc: RECT,
    isl: [Isl; 3],
    items: Vec<SItem>,
    hover: Option<usize>,
    hidden_fs: bool,
}
/// Drag in progress: (bar, source island, element, screen x at press, moved?)
static DRAG: Mutex<Option<(usize, usize, String, i32, bool)>> = Mutex::new(None);
static BARS: Mutex<Vec<SBar>> = Mutex::new(Vec::new());
/// window -> screen, to see that a window changed screen
static WHERE: Mutex<Vec<(isize, isize)>> = Mutex::new(Vec::new());
/// Island targeted by the gallery and the menu checkboxes (0 left, 1 center, 2 right)
static TARGET: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);

/// “each screen its own apps” mode (active with several screens).
pub fn enabled() -> bool {
    CFG.lock().unwrap().per_mon
}

pub unsafe fn primary() -> isize {
    use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
    MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY).0 as isize
}

pub unsafe fn mon_of(h: isize) -> isize {
    MonitorFromWindow(HWND(h as *mut c_void), MONITOR_DEFAULTTONEAREST).0 as isize
}

/// True if this window must be shown in the main bar.
pub unsafe fn on_main(h: isize) -> bool {
    !active() || mon_of(h) == primary()
}

/// Several screens and the mode is on.
pub fn active() -> bool {
    enabled() && BARS.lock().unwrap().len() > 0
}

unsafe fn monitors() -> Vec<(isize, RECT)> {
    unsafe extern "system" fn cb(h: HMONITOR, _dc: HDC, rc: *mut RECT, lp: LPARAM) -> BOOL {
        let v = &mut *(lp.0 as *mut Vec<(isize, RECT)>);
        v.push((h.0 as isize, *rc));
        TRUE
    }
    let mut v: Vec<(isize, RECT)> = Vec::new();
    let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut v as *mut _ as isize));
    v
}

fn dbg(line: String) {
    if std::env::var("OXITASKBAR_SDBG").is_ok() {
        let _ = std::fs::OpenOptions::new().create(true).append(true).open(std::env::current_exe().unwrap_or_default().with_file_name("sdbg.txt")).and_then(|mut f| std::io::Write::write_all(&mut f, (line + "\n").as_bytes()));
    }
}

/// (Re)creates the bars of the secondary screens (startup, screen change, option).
pub unsafe fn sync() {
    let want: Vec<(isize, RECT)> = if enabled() { monitors().into_iter().filter(|m| m.0 != primary()).collect() } else { Vec::new() };
    dbg(format!("sync enabled={} want={}", enabled(), want.len()));
    let mut g = BARS.lock().unwrap();
    g.retain(|b| {
        let keep = want.iter().any(|w| w.0 == b.hmon);
        if !keep {
            unsafe {
                unreserve(HWND(b.isl[1].hwnd as *mut c_void));
                for i in &b.isl {
                    let _ = DestroyWindow(HWND(i.hwnd as *mut c_void));
                }
            }
        }
        keep
    });
    for (h, rc) in want {
        if let Some(b) = g.iter_mut().find(|b| b.hmon == h) {
            b.rc = rc;
            reserve(HWND(b.isl[1].hwnd as *mut c_void), rc);
            continue;
        }
        let mut isl: [Isl; 3] = Default::default();
        for i in isl.iter_mut() {
            i.hwnd = create_window().0 as isize;
        }
        reserve(HWND(isl[1].hwnd as *mut c_void), rc);
        g.push(SBar { hmon: h, rc, isl, items: Vec::new(), hover: None, hidden_fs: false });
    }
    drop(g);
    secondary_taskbars(enabled() && CFG.lock().unwrap().replace);
}

unsafe fn create_window() -> HWND {
    let hinst = HINSTANCE(GetModuleHandleW(None).map(|h| h.0).unwrap_or(std::ptr::null_mut()));
    let class = w!("OxiTaskBarScreen");
    let wc = WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: hinst, lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
    RegisterClassW(&wc);
    let hw = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST, class, w!("OxiTaskBar"), WS_POPUP, 0, 0, 10, 10, None, None, Some(hinst), None).unwrap_or_default();
    let round = CFG.lock().unwrap().style != 2; // lock released before dwm_style (which takes it again)
    bar::dwm_style(hw, round);
    hw
}

/// Hides (or gives back) the Windows taskbars on the secondary screens.
pub unsafe fn secondary_taskbars(hide: bool) {
    let mut after: Option<HWND> = None;
    while let Ok(h) = FindWindowExW(None, after, w!("Shell_SecondaryTrayWnd"), PCWSTR::null()) {
        if h.0.is_null() {
            break;
        }
        if IsWindowVisible(h).as_bool() == hide {
            let _ = ShowWindow(h, if hide { SW_HIDE } else { SW_SHOWNA });
        }
        after = Some(h);
    }
}

/// Reserves the bar height on the screen (maximized windows stop above it).
unsafe fn reserve(hw: HWND, rc: RECT) {
    let mut abd = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: hw, uCallbackMessage: WM_APP + 50, ..Default::default() };
    SHAppBarMessage(ABM_NEW, &mut abd);
    let top = at_top();
    abd.uEdge = if top { ABE_TOP } else { ABE_BOTTOM };
    abd.rc = if top { RECT { left: rc.left, top: rc.top, right: rc.right, bottom: rc.top + BAR_H } } else { RECT { left: rc.left, top: rc.bottom - BAR_H, right: rc.right, bottom: rc.bottom } };
    SHAppBarMessage(ABM_QUERYPOS, &mut abd);
    if top {
        abd.rc.bottom = abd.rc.top + BAR_H;
    } else {
        abd.rc.top = abd.rc.bottom - BAR_H;
    }
    SHAppBarMessage(ABM_SETPOS, &mut abd);
}

unsafe fn unreserve(hw: HWND) {
    let mut abd = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: hw, ..Default::default() };
    SHAppBarMessage(ABM_REMOVE, &mut abd);
}

pub unsafe fn shutdown() {
    secondary_taskbars(false);
    for b in BARS.lock().unwrap().drain(..) {
        unreserve(HWND(b.isl[1].hwnd as *mut c_void));
        for i in &b.isl {
            let _ = DestroyWindow(HWND(i.hwnd as *mut c_void));
        }
    }
}

/// Shares the apps (all windows, icons included) between the secondary screens.
pub unsafe fn update(all: &[Item]) {
    if !active() {
        return;
    }
    let fg = GetForegroundWindow().0 as isize;
    let mut wh: Vec<(isize, isize)> = Vec::new();
    for it in all {
        for w in &it.windows {
            wh.push((*w, mon_of(*w)));
        }
    }
    let mut dirty: Vec<usize> = Vec::new();
    {
        let mut g = BARS.lock().unwrap();
        for (bi, b) in g.iter_mut().enumerate() {
            let items: Vec<SItem> = all
                .iter()
                .filter_map(|it| {
                    let wins: Vec<isize> = it.windows.iter().copied().filter(|w| wh.iter().any(|(x, m)| x == w && *m == b.hmon)).collect();
                    if wins.is_empty() {
                        return None;
                    }
                    Some(SItem { key: it.key.clone(), label: it.label.clone(), active: wins.contains(&fg), windows: wins, icon: it.icon.clone() })
                })
                .collect();
            if items != b.items {
                b.items = items;
                dirty.push(bi);
            }
        }
    }
    *WHERE.lock().unwrap() = wh;
    for bi in dirty {
        render(bi);
    }
}

/// Did a window change screen? (keyboard move, Win+Shift+arrow…)
pub unsafe fn moved() -> bool {
    if !active() {
        return false;
    }
    WHERE.lock().unwrap().iter().any(|(w, m)| IsWindow(Some(HWND(*w as *mut c_void))).as_bool() && mon_of(*w) != *m)
}

/// Full screen on a secondary screen (video, game): its bar hides.
pub unsafe fn fs_check() {
    let fg = GetForegroundWindow();
    let mut frc = RECT::default();
    // full screen = no title bar and not maximized (a maximized window is not full screen)
    let style = GetWindowLongW(fg, GWL_STYLE) as u32;
    let candidate = !fg.0.is_null() && !is_ours(fg) && !IsZoomed(fg).as_bool() && style & WS_CAPTION.0 != WS_CAPTION.0;
    let full_mon = if candidate && GetWindowRect(fg, &mut frc).is_ok() { Some((mon_of(fg.0 as isize), frc)) } else { None };
    let n = BARS.lock().unwrap().len();
    for bi in 0..n {
        let ch = {
            let mut g = BARS.lock().unwrap();
            let b = &mut g[bi];
            let fs = full_mon.map(|(m, r)| m == b.hmon && r.left <= b.rc.left && r.top <= b.rc.top && r.right >= b.rc.right && r.bottom >= b.rc.bottom).unwrap_or(false);
            let ch = fs != b.hidden_fs;
            b.hidden_fs = fs;
            ch
        };
        if ch {
            render(bi);
        }
    }
}

const SLOT: f32 = TILE_W;

/// What can go in another screen's bar (in this order).
pub const CHOICES: &[(&str, &str)] = &[
    ("start", "Start"),
    ("search", "Search"),
    ("tasks", "This screen's apps"),
    ("desktops", "Virtual desktops"),
    ("media", "Player"),
    ("weather", "Weather"),
    ("cpu", "Processor"),
    ("ram", "Memory"),
    ("gpu", "Graphics card"),
    ("traffic", "Network traffic"),
    ("wifi", "Wi-Fi"),
    ("volume", "Volume"),
    ("bluetooth", "Bluetooth"),
    ("chrono", "Stopwatch"),
    ("notes", "Notes"),
    ("clock", "Clock"),
    ("showdesk", "Show desktop"),
];
const MENU_BASE: u32 = 700;

/// Content of a screen-bar island (0 left, 1 center, 2 right).
fn zone(z: usize) -> Vec<String> {
    let c = CFG.lock().unwrap();
    match z {
        0 => c.screen_l.clone(),
        2 => c.screen_r.clone(),
        _ => c.screen.clone(),
    }
}
fn zone_mut(c: &mut Cfg, z: usize) -> &mut Vec<String> {
    match z {
        0 => &mut c.screen_l,
        2 => &mut c.screen_r,
        _ => &mut c.screen,
    }
}
/// Everything in the screen bars (gallery: “already in the bar”).
pub fn all_items() -> Vec<String> {
    (0..3).flat_map(zone).collect()
}

/// (element, x, width) in the island, and total width.
fn layout(z: usize, n_tasks: usize) -> (Vec<(String, f32, f32)>, f32) {
    let has_bat = SYS.lock().unwrap().bat.is_some();
    let mut out: Vec<(String, f32, f32)> = Vec::new();
    let mut x = PAD;
    for id in zone(z) {
        let w = if id == "tasks" { n_tasks as f32 * SLOT } else { bar::item_w(&id, 0, false, has_bat) };
        if w <= 0.0 {
            continue;
        }
        if let Some(p) = out.last() {
            x += bar::gap_between(&p.0, &id).max(ITEM_GAP);
        }
        out.push((id, x, w));
        x += w;
    }
    let total = if out.is_empty() { 0.0 } else { x + PAD };
    (out, total)
}

pub unsafe fn render_all() {
    let n = BARS.lock().unwrap().len();
    for i in 0..n {
        render(i);
    }
}

unsafe fn render(bi: usize) {
    let Some(fonts) = FONTS.get() else { return };
    let (hws, rc, items, hover, hidden_fs) = {
        let g = BARS.lock().unwrap();
        let Some(b) = g.get(bi) else { return };
        ([b.isl[0].hwnd, b.isl[1].hwnd, b.isl[2].hwnd], b.rc, b.items.clone(), b.hover, b.hidden_fs)
    };
    let lays: Vec<(Vec<(String, f32, f32)>, f32)> = (0..3).map(|z| layout(z, items.len())).collect();
    let m = 12;
    let y = if at_top() { rc.top + ISL_Y as i32 } else { rc.bottom - BAR_H + ISL_Y as i32 };
    let ws: Vec<i32> = lays.iter().map(|l| l.1.ceil() as i32).collect();
    let xl = rc.left + m;
    let xr = rc.right - m - ws[2];
    let mut xc = rc.left + (rc.right - rc.left - ws[1]) / 2;
    if ws[0] > 0 {
        xc = xc.max(xl + ws[0] + m);
    }
    if ws[2] > 0 {
        xc = xc.min(xr - ws[1] - m);
    }
    let xs = [xl, xc, xr];
    let dragged = DRAG.lock().unwrap().as_ref().filter(|d| d.0 == bi && d.4).map(|d| d.2.clone());
    let style = CFG.lock().unwrap().style;
    for z in 0..3 {
        let hw = HWND(hws[z] as *mut c_void);
        let (lay, total) = &lays[z];
        if hidden_fs || *total <= 0.0 {
            let _ = ShowWindow(hw, SW_HIDE);
            if let Some(b) = BARS.lock().unwrap().get_mut(bi) {
                b.isl[z].lay.clear();
                b.isl[z].rects.clear();
                b.isl[z].tasks_x = -1.0;
                b.isl[z].rect = RECT::default();
            }
            continue;
        }
        let (w, h, x) = (ws[z], ISL_H as i32, xs[z]);
        let mut c = Canvas::new(w as u32, BAR_H as u32, fonts);
        c.fill_rrect(0.0, ISL_Y, w as f32, ISL_H, if style == 2 { 0.0 } else { bar::rad() }, hex(island()), bar::bg_alpha());
        let mut rects: Vec<(Rect4, Act)> = Vec::new();
        let mut tasks_x = -1.0;
        for (id, ex, ew) in lay {
            if dragged.as_deref() == Some(id.as_str()) {
                c.fill_rrect(*ex - 2.0, ISL_Y + 3.0, *ew + 4.0, ISL_H - 6.0, 8.0, hex(accent()), 0.18);
                c.stroke_rrect(*ex - 2.0, ISL_Y + 3.0, *ew + 4.0, ISL_H - 6.0, 8.0, hex(accent()), 0.9, 1.4);
            }
            if id == "tasks" {
                tasks_x = *ex;
                draw_tasks(&mut c, *ex, &items, hover);
            } else {
                bar::draw_one(&mut c, id, *ex, *ew, &mut rects);
            }
        }
        // BGRA of the island band, for WM_PAINT
        let src = c.pm.data();
        let y0 = ISL_Y as usize;
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        for row in 0..h as usize {
            let s0 = (row + y0) * w as usize * 4;
            let d0 = row * w as usize * 4;
            for k in 0..w as usize {
                let (s, d) = (s0 + k * 4, d0 + k * 4);
                bgra[d] = src[s + 2];
                bgra[d + 1] = src[s + 1];
                bgra[d + 2] = src[s];
                bgra[d + 3] = src[s + 3];
            }
        }
        if let Some(b) = BARS.lock().unwrap().get_mut(bi) {
            let i = &mut b.isl[z];
            i.buf = (w, h, bgra);
            i.rects = rects;
            i.tasks_x = tasks_x;
            i.lay = lay.clone();
            i.rect = RECT { left: x, top: y, right: x + w, bottom: y + h };
        }
        let mut wr = RECT::default();
        let _ = GetWindowRect(hw, &mut wr);
        if wr.left != x || wr.top != y || wr.right - wr.left != w || wr.bottom - wr.top != h {
            let _ = SetWindowPos(hw, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
        }
        let _ = InvalidateRect(Some(hw), None, false);
        if !IsWindowVisible(hw).as_bool() {
            let _ = SetWindowPos(hw, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        let _ = UpdateWindow(hw);
    }
}

fn draw_tasks(c: &mut Canvas, x0: f32, items: &[SItem], hover: Option<usize>) {
    for (i, it) in items.iter().enumerate() {
        let bx = x0 + i as f32 * SLOT;
        let tc = it.icon.as_ref().map(|p| bar::tint(p)).unwrap_or_else(|| hex(accent()));
        let rr = 10.0f32.min(bar::rad() + 2.0);
        let hv = hover == Some(i);
        let base: f32 = if it.active { 0.08 } else { 0.06 };
        let ty = ISL_Y + 2.0;
        c.fill_rrect(bx + 3.0, ty, SLOT - 6.0, 40.0, rr, hex(ov()), if hv { 0.10 } else { base });
        let ta = if it.active { 0.13 } else if hv { 0.22 } else { 0.0 };
        if ta > 0.0 {
            c.fill_rrect(bx + 3.0, ty, SLOT - 6.0, 40.0, rr, tc, ta);
        }
        if it.active {
            c.stroke_rrect(bx + 3.0, ty, SLOT - 6.0, 40.0, rr, tc, 0.85, 1.4);
        }
        let ix = bx + (SLOT - 26.0) / 2.0;
        match &it.icon {
            Some(ic) => c.icon(ic, ix, ty + 6.0, 26.0),
            None => c.text_box(&it.label.chars().next().unwrap_or('?').to_string(), 15.0, true, hex(text()), ix - 4.0, ty, 34.0, 34.0, Align::Center),
        }
        let ux = bx + SLOT / 2.0;
        if it.active {
            c.fill_rrect(ux - 8.0, ISL_Y + ISL_H - 8.0, 16.0, 3.0, 1.5, tc, 1.0);
        } else {
            let n = it.windows.len().min(3) as f32;
            for k in 0..n as usize {
                c.fill_rrect(ux - (n * 7.0 - 1.0) / 2.0 + k as f32 * 7.0, ISL_Y + ISL_H - 8.0, 5.0, 3.0, 1.5, tc, 0.8);
            }
        }
    }
}

// ---------- customizing the screen bars ----------
const M_REMOVE: u32 = MENU_BASE + 36;
const M_GALLERY: u32 = MENU_BASE + 37;
const M_LEFT: u32 = MENU_BASE + 33;
const M_RIGHT: u32 = MENU_BASE + 34;
const M_SINGLE: u32 = MENU_BASE + 39;

/// Menu: a widget's (its options, its actions) or the bar's.
pub unsafe fn menu_items(module: Option<&'static str>) -> Vec<extra::MItem> {
    use extra::MItem;
    let mut v = Vec::new();
    if let Some(m) = module {
        v.extend(parts::menu_items(m));
        if mods::is_mod(m) {
            v.extend(mods::menu(m));
        }
        v.push(MItem::new(&format!("Remove “{}” from this bar", bar::label_of(m)), M_REMOVE).g("\u{E711}"));
        v.push(MItem::sep());
    }
    let z = TARGET.load(Relaxed);
    let all = all_items();
    let here = ["LEFT BAR", "CENTER BAR", "RIGHT BAR"][z];
    v.push(MItem::header(here));
    v.push(MItem::new("Add widgets here…", M_GALLERY).g("\u{E710}"));
    v.push(MItem::new("This screen's apps", MENU_BASE + 2).chk(all.iter().any(|x| x == "tasks")));
    if module.is_none() {
        for (k, (id, label)) in CHOICES.iter().enumerate() {
            if *id != "tasks" {
                v.push(MItem::new(label, MENU_BASE + k as u32).chk(all.iter().any(|x| x == id)));
            }
        }
    }
    v.push(MItem::sep());
    v.push(MItem::header("THIS SCREEN'S ISLANDS"));
    v.push(MItem::new("Left bar", M_LEFT).chk(!zone(0).is_empty()));
    v.push(MItem::new("Right bar", M_RIGHT).chk(!zone(2).is_empty()));
    v.push(MItem::new("A single bar (on the main screen)", M_SINGLE).g("\u{E7F4}"));
    v
}

/// Menu action; true if the menu must stay open (checkbox).
pub unsafe fn menu_action(id: u32, module: Option<&'static str>) -> bool {
    match id {
        M_SINGLE => {
            CFG.lock().unwrap().per_mon = false;
            save_cfg();
            sync();
            refresh_tasks();
            redraw();
            false
        }
        M_REMOVE => {
            if let Some(m) = module {
                remove(m);
            }
            false
        }
        M_GALLERY => {
            pop::open_gallery_screen();
            false
        }
        M_LEFT | M_RIGHT => {
            let z = if id == M_LEFT { 0 } else { 2 };
            if zone(z).is_empty() {
                // new island: the gallery opens to fill it
                TARGET.store(z, Relaxed);
                pop::open_gallery_screen();
                extra::toast(if z == 0 { "Choose the widgets of the left bar" } else { "Choose the widgets of the right bar" }, None);
            } else {
                zone_mut(&mut CFG.lock().unwrap(), z).clear();
                save_cfg();
                render_all();
            }
            false
        }
        _ => {
            let Some((cid, _)) = CHOICES.get((id - MENU_BASE) as usize) else { return false };
            if all_items().iter().any(|x| x == cid) {
                remove(cid);
            } else {
                add(cid);
            }
            true
        }
    }
}

/// Adds a widget to a screen-bar island (at the end, or at the given position).
pub unsafe fn add_at(id: &str, z: usize, at: Option<usize>) {
    {
        let mut c = CFG.lock().unwrap();
        let single = id != "sep" && id != "gap";
        if single {
            for k in 0..3 {
                if zone_mut(&mut c, k).iter().any(|x| x == id) {
                    return;
                }
            }
        }
        let v = zone_mut(&mut c, z);
        let i = at.unwrap_or(v.len()).min(v.len());
        v.insert(i, id.to_string());
    }
    save_cfg();
    render_all();
    pop::refresh_open();
}
/// Add from the gallery or the menu: into the targeted island.
pub unsafe fn add(id: &str) {
    add_at(id, TARGET.load(Relaxed), None);
}

pub unsafe fn remove(id: &str) {
    {
        let mut c = CFG.lock().unwrap();
        for k in 0..3 {
            zone_mut(&mut c, k).retain(|x| x != id);
        }
    }
    save_cfg();
    render_all();
    extra::toast(&format!("{} removed from this screen's bar", bar::label_of(id)), None);
}

/// Island and element to insert before, for a screen point (drag and drop).
fn target_at(b: &SBar, p: POINT) -> (usize, Option<String>) {
    // in a visible island: that one; otherwise from the third of the screen
    let z = (0..3)
        .find(|&z| {
            let r = b.isl[z].rect;
            r.right > r.left && p.x >= r.left - 8 && p.x < r.right + 8
        })
        .unwrap_or_else(|| {
            let w = (b.rc.right - b.rc.left).max(1);
            let f = (p.x - b.rc.left) * 3 / w;
            f.clamp(0, 2) as usize
        });
    let r = b.isl[z].rect;
    let lx = (p.x - r.left) as f32;
    let before = b.isl[z].lay.iter().find(|l| l.1 + l.2 / 2.0 >= lx).map(|l| l.0.clone());
    (z, before)
}

/// Drop of a gallery widget on a screen bar.
pub unsafe fn drop_new(id: &str, p: POINT) -> bool {
    let target = {
        let g = BARS.lock().unwrap();
        g.iter().find_map(|b| {
            let y0 = if at_top() { b.rc.top } else { b.rc.bottom - BAR_H };
            let inside = p.x >= b.rc.left && p.x < b.rc.right && p.y >= y0 - 90 && p.y <= y0 + BAR_H + 40;
            inside.then(|| target_at(b, p))
        })
    };
    match target {
        Some((z, before)) => {
            let list = zone(z);
            let at = before.and_then(|id| list.iter().position(|x| *x == id)).unwrap_or(list.len());
            add_at(id, z, Some(at));
            true
        }
        None => false,
    }
}

fn index_of(hwnd: HWND) -> Option<(usize, usize)> {
    BARS.lock().unwrap().iter().enumerate().find_map(|(bi, b)| b.isl.iter().position(|i| i.hwnd == hwnd.0 as isize).map(|z| (bi, z)))
}

enum Hit {
    Task(usize),
    Act(Act),
}

fn hit_at(bi: usize, z: usize, lp: LPARAM) -> Option<Hit> {
    let x = (lp.0 & 0xFFFF) as i16 as f32;
    let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32 + ISL_Y;
    let g = BARS.lock().unwrap();
    let b = g.get(bi)?;
    let i = &b.isl[z];
    if i.tasks_x >= 0.0 && x >= i.tasks_x && x < i.tasks_x + b.items.len() as f32 * SLOT {
        return Some(Hit::Task(((x - i.tasks_x) / SLOT) as usize));
    }
    i.rects.iter().find(|(r, _)| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h).map(|(_, a)| Hit::Act(*a))
}

/// Panels and menus opened from this bar show up on its screen.
static LAST_PLACE: Mutex<Option<(RECT, i32)>> = Mutex::new(None);
pub fn last_place() -> Option<(RECT, i32)> {
    *LAST_PLACE.lock().unwrap()
}

/// Anchors panels at the clicked point of island `hwnd` (`lp` in client coordinates).
unsafe fn place(bi: usize, hwnd: HWND, lp: LPARAM) {
    let mut wr = RECT::default();
    let _ = GetWindowRect(hwnd, &mut wr);
    let x = wr.left + (lp.0 & 0xFFFF) as i16 as i32;
    let rc = BARS.lock().unwrap().get(bi).map(|b| b.rc);
    if let Some(rc) = rc {
        *pop::PLACE.lock().unwrap() = Some((rc, x));
        *LAST_PLACE.lock().unwrap() = Some((rc, x));
    }
}

unsafe fn click_task(bi: usize, i: usize) {
    let wins = BARS.lock().unwrap().get(bi).and_then(|b| b.items.get(i)).map(|it| it.windows.clone()).unwrap_or_default();
    if wins.is_empty() {
        return;
    }
    let fg = GetForegroundWindow().0 as isize;
    match wins.iter().position(|w| *w == fg) {
        Some(k) if wins.len() == 1 => {
            let hw = HWND(wins[k] as *mut c_void);
            if !IsIconic(hw).as_bool() {
                let _ = ShowWindow(hw, SW_MINIMIZE);
            }
        }
        Some(k) => activate(wins[(k + 1) % wins.len()]),
        None => activate(wins[0]),
    }
}

unsafe fn cursor() -> POINT {
    let mut p = POINT::default();
    let _ = GetCursorPos(&mut p);
    p
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if let Some((bi, z)) = index_of(hwnd) {
                let g = BARS.lock().unwrap();
                let (w, h, ref px) = g[bi].isl[z].buf;
                if !px.is_empty() {
                    let bmi = BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
                        ..Default::default()
                    };
                    SetDIBitsToDevice(hdc, 0, 0, w as u32, h as u32, 0, 0, 0, h as u32, px.as_ptr() as *const c_void, &bmi, DIB_RGB_COLORS);
                }
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if let Some((bi, z)) = index_of(hwnd) {
                let x = (lp.0 & 0xFFFF) as i16 as f32;
                let id = BARS.lock().unwrap().get(bi).and_then(|b| b.isl[z].lay.iter().find(|l| x >= l.1 - 3.0 && x < l.1 + l.2 + 3.0).map(|l| l.0.clone()));
                if let Some(id) = id {
                    *DRAG.lock().unwrap() = Some((bi, z, id, cursor().x, false));
                    let _ = SetCapture(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE if DRAG.lock().unwrap().is_some() => {
            let p = cursor();
            let st = DRAG.lock().unwrap().clone();
            if let Some((bi, _z0, id, x0, moved)) = st {
                let rc = BARS.lock().unwrap().get(bi).map(|b| b.rc).unwrap_or_default();
                let bar_top = if at_top() { rc.top } else { rc.bottom - BAR_H };
                if !moved && (p.x - x0).abs() < 6 && p.y > bar_top - 6 {
                    return LRESULT(0);
                }
                if let Some(d) = DRAG.lock().unwrap().as_mut() {
                    d.4 = true;
                }
                // live move: island and rank from the cursor (to another island too)
                let t = BARS.lock().unwrap().get(bi).map(|b| target_at(b, p));
                if let Some((z, before)) = t {
                    {
                        let mut c = CFG.lock().unwrap();
                        for k in 0..3 {
                            zone_mut(&mut c, k).retain(|s| *s != id);
                        }
                        let v = zone_mut(&mut c, z);
                        let at = before.filter(|b| *b != id).and_then(|b| v.iter().position(|s| *s == b)).unwrap_or(v.len());
                        v.insert(at, id.clone());
                    }
                    render(bi);
                }
                let out = p.y < bar_top - 70;
                let _ = SetCursor(LoadCursorW(None, if out { IDC_NO } else { IDC_SIZEWE }).ok());
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if let Some((bi, z)) = index_of(hwnd) {
                let s = match hit_at(bi, z, lp) {
                    Some(Hit::Task(i)) => Some(i),
                    _ => None,
                };
                let ch = {
                    let mut g = BARS.lock().unwrap();
                    let n = g[bi].items.len();
                    let s = s.filter(|&i| i < n);
                    let ch = g[bi].hover != s;
                    g[bi].hover = s;
                    ch
                };
                if ch {
                    let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut tme);
                    render(bi);
                }
            }
            LRESULT(0)
        }
        0x02A3 => {
            // WM_MOUSELEAVE
            if let Some((bi, _)) = index_of(hwnd) {
                BARS.lock().unwrap()[bi].hover = None;
                render(bi);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let drag = DRAG.lock().unwrap().take();
            let _ = ReleaseCapture();
            if let Some((bi, _, id, _, true)) = drag {
                let p = cursor();
                let rc = BARS.lock().unwrap().get(bi).map(|b| b.rc).unwrap_or_default();
                let bar_top = if at_top() { rc.top } else { rc.bottom - BAR_H };
                if p.y < bar_top - 70 {
                    remove(&id); // dragged off the bar: removed
                } else {
                    save_cfg();
                    render(bi);
                }
                return LRESULT(0);
            }
            if let Some((bi, z)) = index_of(hwnd) {
                place(bi, hwnd, lp);
                match hit_at(bi, z, lp) {
                    Some(Hit::Task(i)) => click_task(bi, i),
                    Some(Hit::Act(a)) => act_click(a),
                    None => {}
                }
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            if let Some((bi, z)) = index_of(hwnd) {
                *DRAG.lock().unwrap() = None;
                place(bi, hwnd, lp);
                TARGET.store(z, Relaxed);
                match hit_at(bi, z, lp) {
                    Some(Hit::Task(i)) => {
                        let w = BARS.lock().unwrap().get(bi).and_then(|b| b.items.get(i)).and_then(|it| it.windows.first().copied());
                        if let Some(w) = w {
                            extra::win_menu(w);
                        }
                    }
                    Some(Hit::Act(a)) => {
                        let m = module_id(a);
                        extra::show_menu(menu_items(Some(m)), extra::MenuCtx::Screen(Some(m)));
                    }
                    None => extra::show_menu(menu_items(None), extra::MenuCtx::Screen(None)),
                }
            }
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(3), // MA_NOACTIVATE
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
