//! Floating windows (customization toolbar, widget gallery, then detailed panels)
//! drawn with the same engine as the bar.
use crate::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Panel {
    Toolbar,
    Gallery,
    Calendar,
    Weather,
    Claude,
    Volume,
    Network,
    Sys,
    Settings,
    Menu,
    Preview,
    Tip,
    Launcher,
    TrayMore,
    Media,
    Mem,
    Gpu,
    Disk,
    Desks,
    DeskOsd,
    Bluetooth,
    Apps,
    City,
    Clip,
    Devices,
    Notes,
    Fetch,
}

#[derive(Clone, Copy, PartialEq)]
pub enum PAct {
    Gallery,
    AddSep,
    AddGap,
    Reset,
    Done,
    Add(&'static str),
    CalPrev,
    CalNext,
    CalToday,
    Period(usize),
    OpenDash,
    OpenWeb,
    Refresh,
    VolMute,
    VolSlider,
    MixSlider(usize),
    #[allow(dead_code)]
    MixMute(usize),
    NetConnect(usize),
    NetSettings,
    NetLocation,
    TaskMgr,
    Theme(usize),
    Accent(usize),
    Style(u8),
    Corners(u8),
    Toggle(&'static str),
    Opacity,
    OpenEdit,
    OpenSettings,
    Close,
    Menu(usize),
    PrevWin(usize),
    PrevClose(usize),
    TrayIcon(usize),
    MediaCtl(u8),
    LRow(usize),
    AudioOut(usize),
    AudioIn(usize),
    MicMute,
    MicSlider,
    NetProfile(usize),
    Url(&'static str),
    Goto(Panel),
    Drive(usize),
    CopyPubIp,
    DeskCell(usize),
    DeskRename(usize),
    DeskCreate,
    DeskView,
    BtDev(usize),
    AppSort(u8),
    AppFilter(bool),
    AppRow(usize),
    AppKill(usize),
    ClipPick(usize),
    ClipDel(usize),
    ClipClear,
    ClipWin,
    DevOpen(usize),
    DevEject(usize),
    NoteCopy,
    NoteFile,
    FetchCopy,
    CityPick(usize),
    CityLocate,
    CityIp,
    CityOpen,
}

#[derive(Clone)]
pub struct MixRow {
    pub name: String,
    pub vol: f32,
    pub mute: bool,
}
#[derive(Clone)]
pub struct NetRow {
    pub ssid: String,
    pub sig: u8,
    pub secured: bool,
    pub current: bool,
}
pub struct PState {
    pub cal_off: i32,
    pub period: usize,
    pub mixer: Vec<MixRow>,
    pub nets: Vec<NetRow>,
    pub conn: Option<(String, u8, String)>,
    pub net_loading: bool,
    pub loc_denied: bool,
    pub procs: Vec<(String, u64)>,
    pub slider: Option<PAct>,
    pub profiles: Vec<String>,
}
pub static PS: Mutex<PState> = Mutex::new(PState { cal_off: 0, period: 1, mixer: Vec::new(), nets: Vec::new(), conn: None, net_loading: false, loc_denied: false, procs: Vec::new(), slider: None, profiles: Vec::new() });
thread_local! {
    static MIX: std::cell::RefCell<Vec<ISimpleAudioVolume>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub struct Pop {
    pub panel: Option<Panel>,
    pub hwnd: isize,
    pub rects: Vec<(Rect4, PAct)>,
    pub hover: Option<PAct>,
    pub w: i32,
    pub h: i32,
    pub bgra: Vec<u8>,
}
impl Pop {
    pub const NEW: Pop = Pop { panel: None, hwnd: 0, rects: Vec::new(), hover: None, w: 0, h: 0, bgra: Vec::new() };
}
pub static POPS: Mutex<[Pop; 3]> = Mutex::new([Pop::NEW, Pop::NEW, Pop::NEW]);

const GALLERY: [(&str, &str); 12] = [
    ("tray", "Background app icons"),
    ("weather", "Temperature, air, forecast"),
    ("claude", "Session and weekly quotas"),
    ("start", "Start menu button"),
    ("tasks", "Pinned and open apps"),
    ("network", "Wi-Fi or cable, signal"),
    ("volume", "Sound — wheel to adjust"),
    ("sys", "Processor and memory"),
    ("battery", "Level and charging"),
    ("clock", "Time and date"),
    ("sep", "Thin separator line"),
    ("gap", "Adjustable empty space"),
];
fn gallery() -> Vec<(&'static str, &'static str)> {
    let mut v: Vec<(&'static str, &'static str)> = Vec::new();
    for g in GALLERY.iter().copied().chain(mods::all().map(|m| (m.0, m.2))) {
        if !parts::gallery_hidden(g.0) && !v.iter().any(|x| x.0 == g.0) {
            v.push(g);
        }
    }
    v
}

/// Gallery layout: (widget, description, x, y), category titles (title, y), height.
fn gallery_layout() -> (Vec<(&'static str, &'static str, f32, f32)>, Vec<(&'static str, f32)>, f32) {
    let all = gallery();
    let mut cards = Vec::new();
    let mut heads = Vec::new();
    let mut y = 52.0;
    for (ci, cat) in parts::CATS.iter().enumerate() {
        let items: Vec<_> = all.iter().filter(|g| parts::category(g.0) == ci).collect();
        if items.is_empty() {
            continue;
        }
        heads.push((*cat, y));
        y += 22.0;
        for (k, (id, desc)) in items.iter().enumerate() {
            let (col, row) = (k % cols(), k / cols());
            cards.push((*id, *desc, CARD_GAP + col as f32 * (CARD_W + CARD_GAP), y + row as f32 * (CARD_H + CARD_GAP)));
        }
        y += ((items.len() + cols() - 1) / cols()) as f32 * (CARD_H + CARD_GAP) + 6.0;
    }
    (cards, heads, y + 4.0)
}
/// Gallery opened for another screen's bar (adds go to that bar, fewer columns).
pub static GAL_SCREEN: AtomicBool = AtomicBool::new(false);
fn cols() -> usize {
    if GAL_SCREEN.load(Relaxed) { 7 } else { 8 }
}

pub unsafe fn open_gallery_screen() {
    let place = sbar::last_place();
    GAL_SCREEN.store(true, Relaxed);
    *PLACE.lock().unwrap() = place;
    let cx = place.map(|p| (p.0.left + p.0.right) / 2).unwrap_or(1280);
    open(0, Panel::Gallery, cx, None);
}
const CARD_W: f32 = 130.0;
const CARD_H: f32 = 96.0;
const CARD_GAP: f32 = 10.0;

fn size(p: Panel) -> (i32, i32) {
    match p {
        Panel::Toolbar => (1010, 58),
        Panel::Calendar => (376, 440),
        Panel::Weather => (460, 836),
        Panel::Claude => (480, 790),
        Panel::Volume => (panels::W_VOL, panels::h_vol()),
        Panel::Network => (panels::W_NET, panels::h_net()),
        Panel::Sys => (panels::W_SYS, panels::h_sys()),
        Panel::Mem => (panels::W_MEM, panels::h_mem()),
        Panel::Gpu => (panels::W_GPU, panels::h_gpu()),
        Panel::Disk => (panels::W_DISK, panels::h_disk()),
        Panel::Desks => desks::panel_size(),
        Panel::DeskOsd => desks::OSD_SIZE,
        Panel::Bluetooth => bt::panel_size(),
        Panel::Apps => (apps::W, apps::panel_h()),
        Panel::City => geo::SIZE,
        Panel::Clip => clip::panel_size(),
        Panel::Devices => more::dev_size(),
        Panel::Notes => more::NOTE_SIZE,
        Panel::Fetch => more::fetch_size(),
        Panel::Settings => extra::SETTINGS_SIZE,
        Panel::Menu => extra::menu_size(),
        Panel::Preview => extra::preview_size(),
        Panel::Tip => extra::tip_size(),
        Panel::Launcher => launcher::size(),
        Panel::TrayMore => tray::more_size(),
        Panel::Media => media::PANEL,
        Panel::Gallery => ((cols() as f32 * (CARD_W + CARD_GAP) + CARD_GAP) as i32, gallery_layout().2 as i32),
    }
}

// ---------- windows ----------
unsafe fn ensure_window(slot: usize) -> HWND {
    let cur = POPS.lock().unwrap()[slot].hwnd;
    if cur != 0 {
        return HWND(cur as *mut c_void);
    }
    let hinst = HINSTANCE(GetModuleHandleW(None).map(|h| h.0).unwrap_or(std::ptr::null_mut()));
    let class = w!("OxiTaskBarPop");
    let wc = WNDCLASSW { style: CS_DROPSHADOW, lpfnWndProc: Some(pop_proc), hInstance: hinst, lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
    RegisterClassW(&wc);
    let mut ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
    if slot >= 1 {
        ex |= WS_EX_NOACTIVATE;
    }
    let hw = CreateWindowExW(ex, class, w!("OxiTaskBarPop"), WS_POPUP, 0, 0, 10, 10, None, None, Some(hinst), None).unwrap_or_default();
    SetWindowLongPtrW(hw, GWLP_USERDATA, slot as isize + 1);
    dwm_style(hw, true);
    POPS.lock().unwrap()[slot].hwnd = hw.0 as isize;
    hw
}

pub unsafe fn open(slot: usize, panel: Panel, anchor_cx: i32, y_override: Option<i32>) {
    let (w, _h) = size(panel);
    open_xy(slot, panel, anchor_cx - w / 2, y_override);
}

/// Opens a panel at abscissa `x0` (left edge), above (or below) the bar.
/// Screen (and click abscissa) of a secondary bar: its panels and menus open on its screen.
pub static PLACE: Mutex<Option<(RECT, i32)>> = Mutex::new(None);

pub unsafe fn open_xy(slot: usize, panel: Panel, x0: i32, y_override: Option<i32>) {
    let (w, h) = size(panel);
    let hw = ensure_window(slot);
    let place = *PLACE.lock().unwrap();
    let (m, oy) = match place {
        Some((rc, _)) => (rc, if at_top() { rc.top } else { rc.bottom - BAR_H }),
        None => (monitor(), bar_origin().1),
    };
    let replace = !at_top();
    let gap = if slot == 2 { 8 } else { 10 };
    let x = x0.clamp(m.left + 8, (m.right - w - 8).max(m.left + 8));
    let y = y_override.unwrap_or(if replace { oy - h - gap } else { oy + BAR_H + gap });
    {
        let mut p = POPS.lock().unwrap();
        p[slot].panel = Some(panel);
        p[slot].w = w;
        p[slot].h = h;
        p[slot].hover = None;
    }
    render(slot);
    let _ = SetWindowPos(hw, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    if slot == 0 {
        let _ = SetForegroundWindow(hw);
    }
    if panel == Panel::Preview {
        extra::register_thumbs();
    }
}

pub unsafe fn open_toolbar() {
    let m = monitor();
    open(1, Panel::Toolbar, (m.left + m.right) / 2, None);
}

pub unsafe fn close(slot: usize) {
    if slot == 2 {
        extra::clear_thumbs();
    }
    if slot == 0 {
        *PLACE.lock().unwrap() = None;
        GAL_SCREEN.store(false, Relaxed);
    }
    if slot == 0 {
        bar::fx_panel(None);
    }
    let hw = {
        let mut p = POPS.lock().unwrap();
        p[slot].panel = None;
        p[slot].hover = None;
        p[slot].hwnd
    };
    if hw != 0 {
        let _ = ShowWindow(HWND(hw as *mut c_void), SW_HIDE);
    }
}

fn toolbar_y() -> i32 {
    unsafe {
        let (_ox, oy) = bar_origin();
        let replace = !at_top();
        let (_, h) = size(Panel::Toolbar);
        if replace {
            oy - h - 10
        } else {
            oy + BAR_H + 10
        }
    }
}

unsafe fn toggle_gallery() {
    let open_now = POPS.lock().unwrap()[0].panel == Some(Panel::Gallery);
    if open_now {
        close(0);
        return;
    }
    let m = monitor();
    let (_, gh) = size(Panel::Gallery);
    let replace = !at_top();
    let (_, th) = size(Panel::Toolbar);
    let y = if replace { toolbar_y() - gh - 8 } else { toolbar_y() + th + 8 };
    open(0, Panel::Gallery, (m.left + m.right) / 2, Some(y));
}

// ---------- drawing ----------
pub(crate) fn button(c: &mut Canvas, rects: &mut Vec<(Rect4, PAct)>, x: f32, y: f32, label: &str, act: PAct, hover: Option<PAct>, primary: bool) -> f32 {
    let w = c.measure(label, 12.0, true) + 28.0;
    let h = 32.0;
    let hov = hover == Some(act);
    if primary {
        c.fill_rrect(x, y, w, h, 9.0, hex(accent()), if hov { 1.0 } else { 0.88 });
        c.text_box(label, 12.0, true, hex(on_accent()), x, y, w, h, Align::Center);
    } else {
        c.fill_rrect(x, y, w, h, 9.0, hex(ov()), if hov { 0.16 } else { 0.07 });
        c.stroke_rrect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, 9.0, hex(ov()), 0.10, 1.0);
        c.text_box(label, 12.0, true, hex(text()), x, y, w, h, Align::Center);
    }
    rects.push((Rect4 { x, y, w, h }, act));
    w
}

pub(crate) fn frame(c: &mut Canvas, w: f32, h: f32) {
    let a = if CFG.lock().unwrap().blur { (bg_alpha() + 0.22).min(0.97) } else { 1.0 };
    c.fill_rrect(0.0, 0.0, w, h, rad(), hex(panel()), a);
}

fn draw_toolbar(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    c.text_box("Bar customization", 13.0, true, hex(text()), 18.0, 9.0, 320.0, 20.0, Align::Left);
    c.text_box("Drag blocks to move them · × to remove", 10.7, false, hex(muted()), 18.0, 29.0, 330.0, 18.0, Align::Left);
    let y = (h - 32.0) / 2.0;
    let mut x = 372.0;
    x += button(c, rects, x, y, "+ Widgets", PAct::Gallery, hover, true) + 8.0;
    x += button(c, rects, x, y, "Separator", PAct::AddSep, hover, false) + 8.0;
    x += button(c, rects, x, y, "Space", PAct::AddGap, hover, false) + 8.0;
    x += button(c, rects, x, y, "Reset", PAct::Reset, hover, false) + 8.0;
    x += button(c, rects, x, y, "Settings", PAct::OpenSettings, hover, false) + 8.0;
    let _ = x;
    let dw = c.measure("Done", 12.0, true) + 28.0;
    button(c, rects, w - dw - 14.0, y, "Done", PAct::Done, hover, false);
}

fn preview(c: &mut Canvas, id: &str, cx: f32, cy: f32) {
    let col = hex(text());
    match id {
        "weather" => {
            c.text_box("\u{26C5}", 20.0, false, hex("#F2B84B"), cx - 34.0, cy - 14.0, 30.0, 28.0, Align::Center);
            c.text_box("9°", 15.0, true, col, cx - 2.0, cy - 14.0, 36.0, 28.0, Align::Left);
        }
        "claude" => {
            c.fill_rrect(cx - 26.0, cy - 9.0, 52.0, 5.0, 2.5, hex(ov()), 0.15);
            c.fill_rrect(cx - 26.0, cy - 9.0, 30.0, 5.0, 2.5, hex("#3DBE7A"), 1.0);
            c.fill_rrect(cx - 26.0, cy + 4.0, 52.0, 5.0, 2.5, hex(ov()), 0.15);
            c.fill_rrect(cx - 26.0, cy + 4.0, 16.0, 5.0, 2.5, hex(accent()), 1.0);
        }
        "start" => {
            for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                c.fill_rrect(cx - 10.0 + dx * 11.0, cy - 10.0 + dy * 11.0, 9.0, 9.0, 1.5, hex("#4CC2FF"), 1.0);
            }
        }
        "tasks" => {
            for i in 0..3 {
                c.fill_rrect(cx - 34.0 + i as f32 * 24.0, cy - 10.0, 20.0, 20.0, 6.0, hex(ov()), 0.12);
                c.fill_rrect(cx - 28.0 + i as f32 * 24.0, cy - 4.0, 8.0, 8.0, 2.0, hex(["#4CC2FF", "#F2B84B", accent()][i]), 1.0);
            }
        }
        "network" => icon_wifi(c, cx, cy - 6.0, 90, true),
        "volume" => icon_volume(c, cx, cy, 0.7, false),
        "sys" => {
            c.text_box("CPU 12%", 11.0, true, hex("#3DBE7A"), cx - 36.0, cy - 14.0, 72.0, 14.0, Align::Center);
            c.text_box("RAM 48%", 11.0, true, hex("#3DBE7A"), cx - 36.0, cy + 1.0, 72.0, 14.0, Align::Center);
        }
        "battery" => {
            c.stroke_rrect(cx - 14.0, cy - 7.0, 26.0, 14.0, 3.0, col, 0.95, 1.6);
            c.fill_rrect(cx + 13.0, cy - 2.5, 2.5, 5.0, 1.0, col, 0.95);
            c.fill_rrect(cx - 11.5, cy - 4.5, 17.0, 9.0, 1.5, hex("#3DBE7A"), 1.0);
        }
        "clock" => {
            c.text_box("23:45", 16.0, true, col, cx - 40.0, cy - 14.0, 80.0, 18.0, Align::Center);
            c.text_box("02/12/2026", 10.0, false, hex(muted()), cx - 40.0, cy + 3.0, 80.0, 14.0, Align::Center);
        }
        "sep" => c.line(cx, cy - 14.0, cx, cy + 14.0, hex(ov()), 0.4, 1.6),
        "tray" => {
            c.text_box("\u{E70E}", 10.0, false, hex(muted()), cx - 40.0, cy - 10.0, 20.0, 20.0, Align::Center);
            for (k, col) in ["#4CC2FF", "#3DBE7A", "#F2B84B"].iter().enumerate() {
                c.fill_rrect(cx - 16.0 + k as f32 * 20.0, cy - 7.0, 14.0, 14.0, 3.5, hex(col), 1.0);
            }
        }
        id if mods::is_mod(id) => mods::preview(c, id, cx, cy),
        _ => {
            for k in 0..3 {
                c.circle(cx - 12.0 + k as f32 * 12.0, cy, 1.8, hex(ov()), 0.35);
            }
        }
    }
}

fn draw_gallery(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    let scr = GAL_SCREEN.load(Relaxed);
    c.text_box(if scr { "Add to this screen's bar" } else { "Add widgets" }, 14.0, true, hex(text()), 18.0, 10.0, 400.0, 22.0, Align::Left);
    c.text_box("Click or drag onto the bar · right-click a widget: choose what it shows", 10.7, false, hex(muted()), 18.0, 30.0, 500.0, 16.0, Align::Left);
    let present: Vec<String> = {
        let cf = CFG.lock().unwrap();
        if scr { Vec::new() } else { cf.all_items().cloned().collect() }
    };
    let present = if scr { sbar::all_items() } else { present };
    let (cards, heads, _) = gallery_layout();
    for (t, y) in heads {
        c.text_box(t, 9.5, true, hex(muted()), CARD_GAP + 4.0, y + 2.0, 400.0, 16.0, Align::Left);
    }
    for (id, desc, x, y) in cards.iter().map(|(a, b, x, y)| (a, b, *x, *y)) {
        let single = *id != "sep" && *id != "gap";
        let used = single && present.iter().any(|p| p == id);
        let hov = hover == Some(PAct::Add(id)) && !used;
        c.fill_rrect(x, y, CARD_W, CARD_H, 10.0, hex(ov()), if hov { 0.13 } else { 0.05 });
        c.stroke_rrect(x + 0.5, y + 0.5, CARD_W - 1.0, CARD_H - 1.0, 10.0, hex(if hov { accent() } else { ov() }), if hov { 0.9 } else { 0.08 }, 1.0);
        let dim = if used { 0.35 } else { 1.0 };
        let _ = dim;
        preview(c, id, x + CARD_W / 2.0, y + 28.0);
        c.text_box(label_of(id), 12.0, true, hex(if used { muted() } else { text() }), x, y + 50.0, CARD_W, 16.0, Align::Center);
        let d = if used { "Already in the bar" } else { desc };
        c.text_box(d, 9.6, false, hex(muted()), x + 6.0, y + 67.0, CARD_W - 12.0, 24.0, Align::Center);
        if !used {
            rects.push((Rect4 { x, y, w: CARD_W, h: CARD_H }, PAct::Add(id)));
        }
    }
}

pub(crate) unsafe fn render(slot: usize) {
    let (panel, w, h, hover, hwnd) = {
        let p = POPS.lock().unwrap();
        (p[slot].panel, p[slot].w, p[slot].h, p[slot].hover, p[slot].hwnd)
    };
    let Some(panel) = panel else { return };
    // panels whose height follows their content (Wi-Fi list loaded, devices…): resize
    let (mut w, mut h) = (w, h);
    if matches!(panel, Panel::Volume | Panel::Network | Panel::Gpu | Panel::Disk | Panel::Clip | Panel::Devices) && hwnd != 0 {
        let (nw, nh) = size(panel);
        if (nw, nh) != (w, h) {
            let hw = HWND(hwnd as *mut c_void);
            let mut r = RECT::default();
            let _ = GetWindowRect(hw, &mut r);
            let top = if at_top() { r.top } else { r.bottom - nh };
            let _ = SetWindowPos(hw, None, r.left, top, nw, nh, SWP_NOACTIVATE | SWP_NOZORDER);
            {
                let mut p = POPS.lock().unwrap();
                p[slot].w = nw;
                p[slot].h = nh;
            }
            w = nw;
            h = nh;
        }
    }
    let fonts = FONTS.get().expect("fonts");
    let mut c = Canvas::new(w as u32, h as u32, fonts);
    let mut rects: Vec<(Rect4, PAct)> = Vec::new();
    match panel {
        Panel::Toolbar => draw_toolbar(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::Gallery => draw_gallery(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::Calendar => draw_calendar(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::Weather => draw_weather_panel(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::Claude => draw_claude_panel(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::Volume => panels::draw_volume(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::Network => panels::draw_network(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::Sys => panels::draw_sys(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::Mem => panels::draw_mem(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::Gpu => panels::draw_gpu(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::Disk => panels::draw_disk(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::Desks => desks::draw_panel(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::DeskOsd => desks::draw_osd(&mut c, w as f32, h as f32),
        Panel::Bluetooth => bt::draw_panel(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::Apps => apps::draw_panel(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::City => geo::draw_panel(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::Clip => clip::draw_panel(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::Devices => more::dev_panel(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::Notes => more::note_panel(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::Fetch => more::fetch_panel(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::Settings => extra::draw_settings(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::Menu => extra::draw_menu(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::Preview => extra::draw_preview(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::Tip => extra::draw_tip(&mut c, w as f32, h as f32),
        Panel::Launcher => launcher::draw(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::TrayMore => tray::draw_more(&mut c, w as f32, h as f32, hover, &mut rects),
        Panel::Media => media::draw_panel(&mut c, w as f32, h as f32, hover, &mut rects),
    }
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    for (s, d) in c.pm.data().chunks_exact(4).zip(bgra.chunks_exact_mut(4)) {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = s[3];
    }
    {
        let mut p = POPS.lock().unwrap();
        p[slot].rects = rects;
        p[slot].bgra = bgra;
    }
    if hwnd != 0 {
        let _ = InvalidateRect(Some(HWND(hwnd as *mut c_void)), None, false);
    }
}

pub unsafe fn refresh_open() {
    for s in 0..3 {
        if POPS.lock().unwrap()[s].panel.is_some() {
            render(s);
        }
    }
}

fn pop_hit(slot: usize, x: f32, y: f32) -> Option<PAct> {
    let p = POPS.lock().unwrap();
    p[slot].rects.iter().rev().find(|(r, _)| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h).map(|(_, a)| *a)
}

unsafe fn paint(hwnd: HWND, slot: usize) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = BeginPaint(hwnd, &mut ps);
    {
        let p = POPS.lock().unwrap();
        let (w, h) = (p[slot].w, p[slot].h);
        if !p[slot].bgra.is_empty() {
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
                ..Default::default()
            };
            SetDIBitsToDevice(hdc, 0, 0, w as u32, h as u32, 0, 0, 0, h as u32, p[slot].bgra.as_ptr() as *const c_void, &bmi, DIB_RGB_COLORS);
        }
    }
    let _ = EndPaint(hwnd, &ps);
}

pub unsafe fn do_action_pub(a: PAct) {
    do_action(a)
}

unsafe fn do_action(a: PAct) {
    match a {
        PAct::Gallery => toggle_gallery(),
        PAct::AddSep => add_item("sep"),
        PAct::AddGap => add_item("gap"),
        PAct::Reset => reset_layout(),
        PAct::Done => set_edit(false),
        PAct::Add(id) => add_item(id),
        PAct::CalPrev => PS.lock().unwrap().cal_off -= 1,
        PAct::CalNext => PS.lock().unwrap().cal_off += 1,
        PAct::CalToday => PS.lock().unwrap().cal_off = 0,
        PAct::Period(i) => PS.lock().unwrap().period = i,
        PAct::OpenDash => open_url(DASH_URL),
        PAct::OpenWeb => open_url("https://claude.ai/settings/usage"),
        PAct::Refresh => {
            trigger_refresh();
            if POPS.lock().unwrap()[0].panel == Some(Panel::Network) {
                load_net_async();
            }
        }
        PAct::VolMute => toggle_mute(),
        PAct::NetSettings => open_url("ms-settings:network"),
        PAct::NetLocation => open_url("ms-settings:privacy-location"),
        PAct::TaskMgr => key_combo(&[VK_CONTROL, VK_SHIFT, VK_ESCAPE]),
        PAct::NetConnect(i) => {
            let ssid = PS.lock().unwrap().nets.get(i).map(|n| n.ssid.clone());
            if let Some(ssid) = ssid {
                let _ = std::process::Command::new("netsh").args(["wlan", "connect", &format!("name={}", ssid)]).creation_flags(0x0800_0000).spawn();
                std::thread::spawn(|| {
                    std::thread::sleep(Duration::from_millis(2500));
                    load_net_blocking();
                    post_refresh();
                });
            }
        }
        PAct::MixMute(i) => {
            MIX.with(|m| {
                if let Some(sv) = m.borrow().get(i) {
                    let cur = sv.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                    let _ = sv.SetMute(!cur, std::ptr::null());
                }
            });
            PS.lock().unwrap().mixer = load_mixer();
        }
        PAct::VolSlider | PAct::MixSlider(_) | PAct::Opacity | PAct::MicSlider => {}
        PAct::AudioOut(i) => {
            let d = audio::DEVS.lock().unwrap().outs.get(i).cloned();
            if let Some(o) = d {
                audio::set_default(&o.id);
                PS.lock().unwrap().mixer = load_mixer();
                redraw();
            }
        }
        PAct::AudioIn(i) => {
            let d = audio::DEVS.lock().unwrap().ins.get(i).cloned();
            if let Some(o) = d {
                audio::set_default(&o.id);
                redraw();
            }
        }
        PAct::MicMute => {
            audio::toggle_mic();
            redraw();
        }
        PAct::NetProfile(i) => {
            let name = PS.lock().unwrap().profiles.get(i).cloned();
            if let Some(n) = name {
                let _ = std::process::Command::new("netsh").args(["wlan", "connect", &format!("name={}", n)]).creation_flags(0x0800_0000).spawn();
                extra::toast(&format!("Connecting to {}…", n), None);
                std::thread::spawn(|| {
                    std::thread::sleep(Duration::from_millis(3000));
                    load_net_blocking();
                    post_refresh();
                });
            }
        }
        PAct::Url(u) => {
            close(0);
            open_url(u);
            return;
        }
        PAct::Goto(p) => {
            let act = UI.lock().unwrap().rects.iter().find(|(_, a)| matches!(a, Act::Sys | Act::Mod(_))).map(|(_, a)| *a).unwrap_or(Act::Sys);
            close(0);
            if p == Panel::Mem {
                PS.lock().unwrap().procs = load_procs();
            }
            toggle_panel(p, act);
            return;
        }
        PAct::Drive(i) => {
            let root = monitor::MON.lock().unwrap().drives.get(i).map(|d| d.root.clone());
            if let Some(r) = root {
                close(0);
                open_url(&r);
                return;
            }
        }
        PAct::DeskCell(cell) => {
            if desks::DS.lock().unwrap().edit.is_some() {
                desks::commit_edit();
            } else {
                close(0);
                desks::go(cell);
                return;
            }
        }
        PAct::DeskRename(cell) => desks::start_edit(cell),
        PAct::DeskCreate => {
            close(0);
            desks::create_all();
            return;
        }
        PAct::AppSort(_) | PAct::AppFilter(_) | PAct::AppKill(_) => apps::action(a),
        PAct::CityPick(_) | PAct::CityLocate | PAct::CityIp => {
            geo::action(a);
            return;
        }
        PAct::CityOpen => {
            close(0);
            geo::open();
            return;
        }
        PAct::DevOpen(_) | PAct::DevEject(_) | PAct::NoteCopy | PAct::NoteFile | PAct::FetchCopy => {
            more::action(a);
            return;
        }
        PAct::ClipPick(_) | PAct::ClipDel(_) | PAct::ClipClear | PAct::ClipWin => {
            clip::action(a);
            return;
        }
        PAct::AppRow(_) => {
            apps::action(a);
            return;
        }
        PAct::BtDev(_) => {
            close(0);
            open_url("ms-settings:bluetooth");
            return;
        }
        PAct::DeskView => {
            close(0);
            key_combo(&[VK_LWIN, VK_TAB]);
            return;
        }
        PAct::CopyPubIp => {
            let ip = monitor::MON.lock().unwrap().public_ip.clone();
            if !ip.is_empty() {
                launcher::copy_text(&ip);
                extra::toast(&format!("Copied: {}", ip), None);
            }
        }
        PAct::Theme(_) | PAct::Accent(_) | PAct::Style(_) | PAct::Corners(_) | PAct::Toggle(_) => extra::apply_setting(a),
        PAct::OpenEdit => {
            close(0);
            set_edit(true);
        }
        PAct::OpenSettings => extra::open_settings(),
        PAct::Close => close(0),
        PAct::Menu(i) => {
            extra::menu_click(i);
            return;
        }
        PAct::PrevWin(k) => {
            extra::prev_activate(k);
            return;
        }
        PAct::PrevClose(k) => {
            extra::prev_close(k);
            return;
        }
        PAct::TrayIcon(i) => {
            tray::click(i, false);
            return;
        }
        PAct::MediaCtl(c) => media::action(c),
        PAct::LRow(i) => {
            launcher::run(i);
            return;
        }
    }
    refresh_open();
}

pub unsafe extern "system" fn pop_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let slot = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) - 1).max(0) as usize;
    let (mx, my) = ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32);
    match msg {
        WM_PAINT => {
            paint(hwnd, slot);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEACTIVATE => {
            if slot == 1 {
                LRESULT(MA_NOACTIVATE as isize)
            } else {
                DefWindowProcW(hwnd, msg, wp, lp)
            }
        }
        WM_MOUSEMOVE => {
            let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut tme);
            let sl = PS.lock().unwrap().slider;
            if let Some(a) = sl {
                apply_slider(slot, a, mx);
                render(slot);
                return LRESULT(0);
            }
            if is_dragging() {
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                drag_move(p.x, p.y);
                return LRESULT(0);
            }
            let a = pop_hit(slot, mx, my);
            let ch = {
                let mut p = POPS.lock().unwrap();
                let ch = p[slot].hover != a;
                p[slot].hover = a;
                ch
            };
            if ch {
                render(slot);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            if !is_dragging() {
                POPS.lock().unwrap()[slot].hover = None;
                render(slot);
            }
            if slot == 2 {
                SetTimer(Some(hbar()), T_UNHOVER, 300, None);
            }
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            match pop_hit(slot, mx, my) {
                Some(PAct::PrevWin(k)) => extra::prev_close(k),
                Some(PAct::TrayIcon(i)) => tray::middle(i),
                _ => {}
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            match pop_hit(slot, mx, my) {
                Some(PAct::TrayIcon(i)) => tray::click(i, true),
                Some(PAct::PrevWin(k)) => {
                    let h = extra::PV.lock().unwrap().wins.get(k).copied();
                    if let Some(h) = h {
                        extra::hide_hover();
                        extra::win_menu(h);
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            match pop_hit(slot, mx, my) {
                Some(PAct::Add(id)) => {
                    drag_begin(id, None);
                    let _ = SetCapture(hwnd);
                }
                Some(a @ (PAct::VolSlider | PAct::MixSlider(_) | PAct::Opacity | PAct::MicSlider)) => {
                    PS.lock().unwrap().slider = Some(a);
                    let _ = SetCapture(hwnd);
                    apply_slider(slot, a, mx);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            if POPS.lock().unwrap()[slot].panel == Some(Panel::Volume) {
                let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
                adjust_volume(delta * 0.03);
                render(slot);
            } else if POPS.lock().unwrap()[slot].panel == Some(Panel::Clip) {
                let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32;
                clip::wheel(delta);
                render(slot);
            } else if POPS.lock().unwrap()[slot].panel == Some(Panel::Apps) {
                let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32;
                apps::wheel(delta);
                render(slot);
            } else if POPS.lock().unwrap()[slot].panel == Some(Panel::Calendar) {
                let delta = ((wp.0 >> 16) & 0xFFFF) as i16;
                PS.lock().unwrap().cal_off += if delta > 0 { -1 } else { 1 };
                render(slot);
            }
            LRESULT(0)
        }
        WM_APP_REFRESH => {
            render(slot);
            LRESULT(0)
        }
        x if x == WM_APP + 6 => {
            launcher::refresh_results();
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let sl = PS.lock().unwrap().slider.take();
            if sl.is_some() {
                let _ = ReleaseCapture();
                if sl == Some(PAct::Opacity) {
                    save_cfg();
                }
                MIX_REFRESH.store(true, Relaxed);
                render(slot);
                return LRESULT(0);
            }
            if is_dragging() {
                let _ = ReleaseCapture();
                drag_end();
                refresh_open();
            } else if let Some(a) = pop_hit(slot, mx, my) {
                do_action(a);
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if slot == 0 && (wp.0 & 0xFFFF) == 0 && !is_dragging() {
                // closed by losing focus: often a click on the widget that opened it,
                // that click must not reopen it right away
                let p = POPS.lock().unwrap()[0].panel;
                if let Some(p) = p {
                    *CLOSED_AT.lock().unwrap() = Some((p, Instant::now()));
                }
                close(0);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wp.0 as u16;
            if POPS.lock().unwrap()[slot].panel == Some(Panel::Desks) && desks::key(vk) {
                render(slot);
            } else if POPS.lock().unwrap()[slot].panel == Some(Panel::City) && vk == VK_RETURN.0 {
                geo::enter();
            } else if vk == VK_ESCAPE.0 {
                close(slot);
            } else if POPS.lock().unwrap()[slot].panel == Some(Panel::Menu) {
                extra::menu_key(slot, vk);
            } else if POPS.lock().unwrap()[slot].panel == Some(Panel::Launcher) {
                launcher::key(vk);
            }
            LRESULT(0)
        }
        WM_CHAR => {
            if POPS.lock().unwrap()[slot].panel == Some(Panel::Launcher) {
                launcher::chr(wp.0 as u32);
            } else if POPS.lock().unwrap()[slot].panel == Some(Panel::Desks) {
                desks::chr(wp.0 as u32);
                render(slot);
            } else if POPS.lock().unwrap()[slot].panel == Some(Panel::City) {
                geo::chr(wp.0 as u32);
                render(slot);
            } else if POPS.lock().unwrap()[slot].panel == Some(Panel::Notes) {
                more::note_chr(wp.0 as u32);
                render(slot);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

// =====================================================================
//  Detailed panels
// =====================================================================
const WM_APP_REFRESH: u32 = WM_APP + 5;
static MIX_REFRESH: AtomicBool = AtomicBool::new(false);

const DAYS_FULL: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

pub(crate) fn card(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32) {
    c.fill_rrect(x, y, w, h, 12.0, hex(ov()), 0.045);
    c.stroke_rrect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, 12.0, hex(ov()), 0.07, 1.0);
}

pub(crate) fn title(c: &mut Canvas, s: &str, x: f32, y: f32) {
    c.text_box(s, 10.7, true, hex(muted()), x, y, 300.0, 16.0, Align::Left);
}

pub(crate) fn wrap(c: &Canvas, s: &str, px: f32, maxw: f32) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for w in s.split_whitespace() {
        let t = if cur.is_empty() { w.to_string() } else { format!("{} {}", cur, w) };
        if c.measure(&t, px, false) > maxw && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
            cur = w.to_string();
        } else {
            cur = t;
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub(crate) fn arc_n(cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Vec<(f32, f32)> {
    let n = (((a1 - a0).abs() / 4.0) as usize).max(6);
    (0..=n).map(|i| { let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians(); (cx + r * a.cos(), cy + r * a.sin()) }).collect()
}

pub(crate) fn donut(c: &mut Canvas, cx: f32, cy: f32, r: f32, th: f32, pct: f64, col: &str) {
    c.polyline(&arc_n(cx, cy, r - th / 2.0, 0.0, 360.0), hex(ov()), 0.10, th);
    if pct > 0.4 {
        let sweep = (360.0 * pct / 100.0).min(359.5) as f32;
        c.polyline(&arc_n(cx, cy, r - th / 2.0, -90.0, -90.0 + sweep), hex(col), 1.0, th);
    }
}

pub(crate) fn pbar(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, frac: f32, col: &str) {
    c.fill_rrect(x, y, w, h, h / 2.0, hex(ov()), 0.10);
    if frac > 0.0 {
        c.fill_rrect(x, y, (w * frac.clamp(0.0, 1.0)).max(h), h, h / 2.0, hex(col), 1.0);
    }
}

pub(crate) fn slider(c: &mut Canvas, rects: &mut Vec<(Rect4, PAct)>, x: f32, y: f32, w: f32, frac: f32, act: PAct, hover: Option<PAct>) {
    let hov = hover == Some(act);
    c.fill_rrect(x, y - 3.0, w, 6.0, 3.0, hex(ov()), 0.12);
    c.fill_rrect(x, y - 3.0, (w * frac).max(6.0), 6.0, 3.0, hex(accent()), 1.0);
    c.circle(x + w * frac, y, if hov { 8.5 } else { 7.0 }, hex("#FFFFFF"), 1.0);
    rects.push((Rect4 { x: x - 8.0, y: y - 12.0, w: w + 16.0, h: 24.0 }, act));
}

pub(crate) fn glyph(c: &mut Canvas, code: i32, day: bool, cx: f32, cy: f32, px: f32) {
    wx_icon(c, cx, cy, px * 1.35, code, day);
}

fn cloud(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: &str, a: f32) {
    c.circle(cx + 0.02 * s, cy - 0.06 * s, 0.25 * s, hex(col), a);
    c.circle(cx - 0.22 * s, cy + 0.06 * s, 0.17 * s, hex(col), a);
    c.circle(cx + 0.25 * s, cy + 0.07 * s, 0.16 * s, hex(col), a);
    c.fill_rrect(cx - 0.39 * s, cy + 0.04 * s, 0.80 * s, 0.19 * s, 0.095 * s, hex(col), a);
}

fn sun(c: &mut Canvas, cx: f32, cy: f32, s: f32) {
    let col = "#F5B942";
    c.circle(cx, cy, 0.21 * s, hex(col), 1.0);
    for k in 0..8 {
        let a = (k as f32 * 45.0).to_radians();
        let (r0, r1) = (0.30 * s, 0.42 * s);
        c.line(cx + r0 * a.cos(), cy + r0 * a.sin(), cx + r1 * a.cos(), cy + r1 * a.sin(), hex(col), 1.0, (0.07 * s).max(1.4));
    }
}

fn moon(c: &mut Canvas, cx: f32, cy: f32, s: f32) {
    // crescent: outer arc + inner arc
    let r = 0.32 * s;
    let mut pts = arc_n(cx, cy, r, 60.0, 300.0);
    let inner = arc_n(cx + 0.16 * s, cy - 0.05 * s, r * 0.80, 285.0, 75.0);
    pts.extend(inner);
    c.fill_poly(&pts, hex("#C9C6F5"), 1.0);
}

/// Vector weather icon (sun, moon, clouds, rain, snow, storm, fog).
pub(crate) fn wx_icon(c: &mut Canvas, cx: f32, cy: f32, s: f32, code: i32, day: bool) {
    let grey = if th().light { "#8A93A3" } else { "#C3CAD6" };
    let drops = |c: &mut Canvas, col: &str| {
        for k in 0..3 {
            let x = cx - 0.2 * s + k as f32 * 0.2 * s;
            c.line(x, cy + 0.3 * s, x - 0.06 * s, cy + 0.44 * s, hex(col), 1.0, (0.065 * s).max(1.3));
        }
    };
    match code {
        0 => {
            if day {
                sun(c, cx, cy, s)
            } else {
                moon(c, cx, cy, s)
            }
        }
        1 | 2 => {
            if day {
                sun(c, cx - 0.16 * s, cy - 0.14 * s, s * 0.8);
            } else {
                moon(c, cx - 0.12 * s, cy - 0.14 * s, s * 0.75);
            }
            cloud(c, cx + 0.06 * s, cy + 0.08 * s, s * 0.85, grey, 1.0);
        }
        3 => {
            cloud(c, cx + 0.12 * s, cy - 0.12 * s, s * 0.6, grey, 0.55);
            cloud(c, cx - 0.02 * s, cy + 0.04 * s, s, grey, 1.0);
        }
        45 | 48 => {
            for k in 0..3 {
                let y = cy - 0.18 * s + k as f32 * 0.18 * s;
                let o = if k == 1 { 0.08 * s } else { 0.0 };
                c.line(cx - 0.36 * s + o, y, cx + 0.36 * s + o, y, hex(grey), 0.9, (0.07 * s).max(1.4));
            }
        }
        51..=67 | 80..=82 => {
            cloud(c, cx, cy - 0.08 * s, s, grey, 1.0);
            drops(c, "#5AA9E6");
        }
        71..=77 | 85 | 86 => {
            cloud(c, cx, cy - 0.08 * s, s, grey, 1.0);
            for k in 0..3 {
                c.circle(cx - 0.2 * s + k as f32 * 0.2 * s, cy + 0.36 * s + if k == 1 { 0.05 * s } else { 0.0 }, 0.045 * s + 0.4, hex("#BFE3FF"), 1.0);
            }
        }
        95..=99 => {
            cloud(c, cx, cy - 0.1 * s, s, grey, 1.0);
            c.fill_poly(&[(cx + 0.02 * s, cy + 0.12 * s), (cx - 0.12 * s, cy + 0.32 * s), (cx, cy + 0.32 * s), (cx - 0.06 * s, cy + 0.48 * s), (cx + 0.14 * s, cy + 0.25 * s), (cx + 0.02 * s, cy + 0.25 * s)], hex("#F5B942"), 1.0);
        }
        _ => cloud(c, cx, cy, s, grey, 1.0),
    }
}

// ---------- Calendar ----------
fn draw_calendar(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    let t = unsafe { GetLocalTime() };
    let (ty, tm, td) = (t.wYear as i64, t.wMonth as i64, t.wDay as i64);
    let today = days_of(ty, tm, td);
    let hm = format!("{:02}:{:02}", t.wHour, t.wMinute);
    let tw = c.measure(&hm, 36.0, true);
    c.text_box(&hm, 36.0, true, hex(text()), 20.0, 12.0, tw + 4.0, 46.0, Align::Left);
    c.text_box(&format!(":{:02}", t.wSecond), 17.0, false, hex(muted()), 22.0 + tw, 22.0, 40.0, 30.0, Align::Left);
    c.text_box(&format!("{}, {} {}, {}", DAYS_FULL[t.wDayOfWeek as usize % 7], month_name(tm), td, ty), 13.0, false, hex(muted()), 20.0, 58.0, w - 40.0, 20.0, Align::Left);
    c.text_box(&format!("Week {}", iso_week(today)), 11.0, true, hex(accent()), w - 120.0, 20.0, 100.0, 18.0, Align::Right);
    // shown month
    let off = PS.lock().unwrap().cal_off as i64;
    let total = ty * 12 + (tm - 1) + off;
    let (sy, sm) = (total.div_euclid(12), total.rem_euclid(12) + 1);
    let hy = 90.0;
    let bw = 30.0;
    let mut hr = |c: &mut Canvas, x: f32, lab: &str, a: PAct| {
        let hv = hover == Some(a);
        c.fill_rrect(x, hy, bw, 30.0, 8.0, hex(ov()), if hv { 0.16 } else { 0.06 });
        c.text_box(lab, 15.0, true, hex(text()), x, hy, bw, 30.0, Align::Center);
        rects.push((Rect4 { x, y: hy, w: bw, h: 30.0 }, a));
    };
    hr(c, 18.0, "\u{2039}", PAct::CalPrev);
    hr(c, 54.0, "\u{203A}", PAct::CalNext);
    let name = format!("{} {}", month_name(sm), sy);
    c.text_box(&name, 15.0, true, hex(text()), 96.0, hy, 170.0, 30.0, Align::Left);
    if off != 0 {
        let bwid = c.measure("Today", 11.5, true) + 22.0;
        let hv = hover == Some(PAct::CalToday);
        c.fill_rrect(w - bwid - 18.0, hy + 2.0, bwid, 26.0, 8.0, hex(accent()), if hv { 1.0 } else { 0.85 });
        c.text_box("Today", 11.5, true, hex(on_accent()), w - bwid - 18.0, hy + 2.0, bwid, 26.0, Align::Center);
        rects.push((Rect4 { x: w - bwid - 18.0, y: hy + 2.0, w: bwid, h: 26.0 }, PAct::CalToday));
    }
    // grid
    let (gx, gy, cw, ch) = (18.0, 158.0, 44.0, 34.0);
    for (i, l) in ["M", "T", "W", "T", "F", "S", "S"].iter().enumerate() {
        c.text_box(l, 10.7, true, hex(if i >= 5 { "#7A7F85" } else { muted() }), gx + 28.0 + i as f32 * cw, gy - 22.0, cw, 16.0, Align::Center);
    }
    let mut hol: Vec<(i64, &str)> = Vec::new();
    for y in [sy - 1, sy, sy + 1] {
        hol.extend(holidays_fr(y));
    }
    let first = days_of(sy, sm, 1);
    let lead = (first + 3).rem_euclid(7);
    for row in 0..6 {
        let rd0 = first - lead + row * 7;
        c.text_box(&format!("{}", iso_week(rd0)), 9.6, false, hex(dim()), gx, gy + row as f32 * ch, 24.0, ch, Align::Center);
        for col in 0..7 {
            let d = rd0 + col;
            let (cy_, cm, cd) = civil_from_days(d);
            let (x, y) = (gx + 28.0 + col as f32 * cw, gy + row as f32 * ch);
            let in_m = cm == sm && cy_ == sy;
            let is_today = d == today;
            let is_hol = hol.iter().any(|h| h.0 == d);
            if is_today {
                c.circle(x + cw / 2.0, y + ch / 2.0, 15.5, hex(accent()), 1.0);
            }
            let colr = if is_today { on_accent() } else if !in_m { dim() } else if col >= 5 { muted() } else { text() };
            c.text_box(&format!("{}", cd), 12.5, is_today || is_hol, hex(colr), x, y, cw, ch - 2.0, Align::Center);
            if is_hol && in_m {
                c.circle(x + cw / 2.0, y + ch - 3.5, 2.0, hex(if is_today { on_accent() } else { "#4CC2FF" }), 1.0);
            }
        }
    }
    // public holidays of the month + next one
    let mut y = gy + 6.0 * ch + 10.0;
    c.line(18.0, y - 4.0, w - 18.0, y - 4.0, hex(ov()), 0.08, 1.0);
    let mut shown = 0;
    for (d, n) in hol.iter().filter(|h| { let (yy, mm, _) = civil_from_days(h.0); yy == sy && mm == sm }) {
        let (_, _, dd) = civil_from_days(*d);
        c.text_box(&format!("{} {}", &month_name(sm)[..month_name(sm).chars().take(3).map(|c| c.len_utf8()).sum::<usize>()], dd), 11.0, true, hex("#4CC2FF"), 20.0, y, 60.0, 17.0, Align::Left);
        c.text_box(n, 11.0, false, hex(text()), 84.0, y, w - 100.0, 17.0, Align::Left);
        y += 18.0;
        shown += 1;
        if shown >= 3 {
            break;
        }
    }
    if let Some((d, n)) = hol.iter().filter(|h| h.0 >= today).min_by_key(|h| h.0) {
        let dn = d - today;
        let txt = if dn == 0 { format!("Today: {}", n) } else { format!("Next holiday: {} · in {} d", n, dn) };
        c.text_box(&txt, 10.7, false, hex(muted()), 20.0, h - 26.0, w - 40.0, 18.0, Align::Left);
    }
}

// ---------- Weather ----------
fn draw_weather_panel(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    let (wx, city) = {
        let sh = SHARED.lock().unwrap();
        (sh.weather.clone(), CFG.lock().unwrap().city.clone())
    };
    let Some(x) = wx else {
        c.text_box("Loading the weather…", 13.0, false, hex(muted()), 0.0, 0.0, w, h, Align::Center);
        return;
    };
    // header
    glyph(c, x.code, x.day, 52.0, 52.0, 38.0);
    c.text_box(&format!("{}°", rd(x.t)), 46.0, true, hex(text()), 98.0, 16.0, 130.0, 56.0, Align::Left);
    c.text_box(&format!("{} · feels like {}°", wx_desc(x.code), rd(x.feels)), 12.5, false, hex(muted()), 100.0, 72.0, 250.0, 18.0, Align::Left);
    {
        let label = format!("\u{E707}  {}", city);
        let cw = c.measure(&label, 13.0, true) + 16.0;
        let hv = hover == Some(PAct::CityOpen);
        if hv {
            c.fill_rrect(w - 18.0 - cw, 15.0, cw + 8.0, 26.0, 8.0, hex(ov()), 0.12);
        }
        c.text_box(&label, 13.0, true, hex(if hv { accent() } else { text() }), w - 200.0, 18.0, 182.0, 20.0, Align::Right);
        rects.push((Rect4 { x: w - 18.0 - cw, y: 15.0, w: cw + 8.0, h: 26.0 }, PAct::CityOpen));
    }
    c.text_box(&format!("\u{2191} {}°   \u{2193} {}°", rd(x.max), rd(x.min)), 13.0, true, hex("#E8A07A"), w - 200.0, 42.0, 182.0, 20.0, Align::Right);
    let bw = c.measure("Refresh", 11.0, true) + 22.0;
    let hv = hover == Some(PAct::Refresh);
    c.fill_rrect(w - bw - 18.0, 68.0, bw, 24.0, 8.0, hex(ov()), if hv { 0.16 } else { 0.07 });
    c.text_box("Refresh", 11.0, true, hex(text()), w - bw - 18.0, 68.0, bw, 24.0, Align::Center);
    rects.push((Rect4 { x: w - bw - 18.0, y: 68.0, w: bw, h: 24.0 }, PAct::Refresh));
    // stats
    let cy = 104.0;
    card(c, 12.0, cy, w - 24.0, 84.0);
    let dirs = ["N", "NE", "E", "SE", "S", "SO", "O", "NO"];
    let wd = dirs[(((x.wdir + 22.5) / 45.0) as usize) % 8];
    let stats = [
        ("Humidity", format!("{} %", x.hum)),
        ("Wind", format!("{} km/h {}", rd(x.wind), wd)),
        ("Precipitation", format!("{:.1} mm", x.rain)),
        ("UV index", format!("{}", rd(x.uv))),
        ("Sunrise", x.sunrise.clone()),
        ("Sunset", x.sunset.clone()),
    ];
    let cw = (w - 24.0) / 3.0;
    for (i, (l, v)) in stats.iter().enumerate() {
        let (col, row) = (i % 3, i / 3);
        let (sx, sy) = (12.0 + col as f32 * cw, cy + 6.0 + row as f32 * 38.0);
        c.text_box(l, 10.0, false, hex(muted()), sx + 14.0, sy, cw - 14.0, 15.0, Align::Left);
        c.text_box(v, 14.0, true, hex(text()), sx + 14.0, sy + 14.0, cw - 14.0, 20.0, Align::Left);
    }
    // air quality
    let ay = 196.0;
    card(c, 12.0, ay, w - 24.0, 150.0);
    title(c, "AIR QUALITY", 28.0, ay + 10.0);
    if let Some(a) = &x.air {
        let col = aqi_color(a.eaqi);
        let (lab, advice) = aqi_label(a.eaqi);
        c.text_box(&format!("{}", rd(a.eaqi)), 30.0, true, hex(col), 28.0, ay + 26.0, 80.0, 38.0, Align::Left);
        c.text_box(lab, 14.0, true, hex(col), 92.0, ay + 28.0, 220.0, 20.0, Align::Left);
        c.text_box(&format!("European index · US {}", rd(a.usaqi)), 10.7, false, hex(muted()), 92.0, ay + 47.0, 250.0, 16.0, Align::Left);
        // 6-segment gauge
        let (gx, gw, gy) = (28.0, w - 56.0, ay + 72.0);
        let cols = ["#50F0E6", "#50CCAA", "#F0E641", "#FF5050", "#C0306A", "#A855B5"];
        for (i, cc) in cols.iter().enumerate() {
            c.fill_rrect(gx + i as f32 * (gw / 6.0) + 1.0, gy, gw / 6.0 - 2.0, 7.0, 3.5, hex(cc), 0.85);
        }
        let mx = gx + (a.eaqi.min(120.0) / 120.0) as f32 * gw;
        c.circle(mx, gy + 3.5, 6.5, hex("#FFFFFF"), 1.0);
        c.circle(mx, gy + 3.5, 4.0, hex(col), 1.0);
        let pol = [("PM2.5", a.pm25), ("PM10", a.pm10), ("NO₂", a.no2), ("O₃", a.o3), ("SO₂", a.so2)];
        let pw = (w - 56.0) / 5.0;
        for (i, (n, v)) in pol.iter().enumerate() {
            c.text_box(n, 9.6, false, hex(muted()), 28.0 + i as f32 * pw, gy + 14.0, pw, 14.0, Align::Left);
            c.text_box(&format!("{}", rd(*v)), 12.5, true, hex(text()), 28.0 + i as f32 * pw, gy + 27.0, pw, 18.0, Align::Left);
        }
        for (i, l) in wrap(c, advice, 11.0, w - 60.0).iter().take(2).enumerate() {
            c.text_box(l, 11.0, false, hex(text()), 28.0, ay + 118.0 + i as f32 * 15.0, w - 56.0, 16.0, Align::Left);
        }
    } else {
        c.text_box("Air quality data unavailable", 12.0, false, hex(muted()), 28.0, ay + 60.0, w - 56.0, 20.0, Align::Left);
    }
    // 24 hours
    let hy = 354.0;
    card(c, 12.0, hy, w - 24.0, 216.0);
    title(c, "NEXT 24 HOURS", 28.0, hy + 10.0);
    if x.hours.len() > 2 {
        let n = x.hours.len();
        let (px0, pw) = (34.0, w - 68.0);
        let step = pw / (n - 1) as f32;
        let tmin = x.hours.iter().map(|h| h.t).fold(f64::MAX, f64::min);
        let tmax = x.hours.iter().map(|h| h.t).fold(f64::MIN, f64::max);
        let span = (tmax - tmin).max(2.0);
        let (cy0, chh) = (hy + 56.0, 56.0);
        let ypt = |t: f64| cy0 + chh - ((t - tmin) / span) as f32 * chh;
        let pts: Vec<(f32, f32)> = x.hours.iter().enumerate().map(|(i, hh)| (px0 + i as f32 * step, ypt(hh.t))).collect();
        let mut poly = pts.clone();
        poly.push((pts[n - 1].0, cy0 + chh + 8.0));
        poly.push((pts[0].0, cy0 + chh + 8.0));
        c.fill_poly(&poly, hex("#E8A07A"), 0.10);
        c.polyline(&pts, hex("#E8A07A"), 1.0, 2.2);
        for (i, hh) in x.hours.iter().enumerate() {
            if i % 3 == 0 {
                c.circle(pts[i].0, pts[i].1, 3.2, hex("#E8A07A"), 1.0);
                c.text_box(&format!("{}°", rd(hh.t)), 11.0, true, hex(text()), pts[i].0 - 18.0, pts[i].1 - 22.0, 36.0, 16.0, Align::Center);
                let lab = if i == 0 { "Now".to_string() } else { format!("{:02}h", hh.h) };
                c.text_box(&lab, 10.0, false, hex(muted()), pts[i].0 - 22.0, cy0 + chh + 12.0, 44.0, 14.0, Align::Center);
                glyph(c, hh.code, hh.day, pts[i].0, cy0 + chh + 40.0, 11.0);
            }
            // rain: bars
            let bh = (hh.pop as f32 / 100.0 * 22.0).max(0.0);
            if hh.pop > 0 {
                c.fill_rrect(pts[i].0 - 3.0, hy + 192.0 - bh, 6.0, bh.max(2.0), 2.0, hex("#5AA9E6"), 0.65);
            }
        }
        c.text_box("rain", 9.0, false, hex("#5AA9E6"), 28.0, hy + 192.0, 40.0, 12.0, Align::Left);
    }
    // 7 days
    let dy = 578.0;
    card(c, 12.0, dy, w - 24.0, 7.0 * 29.0 + 36.0);
    title(c, "NEXT 7 DAYS", 28.0, dy + 10.0);
    let gmin = x.days.iter().map(|d| d.min).fold(f64::MAX, f64::min);
    let gmax = x.days.iter().map(|d| d.max).fold(f64::MIN, f64::max);
    let gs = (gmax - gmin).max(1.0);
    for (i, d) in x.days.iter().take(7).enumerate() {
        let ry = dy + 30.0 + i as f32 * 29.0;
        c.text_box(&d.name, 12.5, i == 0, hex(text()), 28.0, ry, 48.0, 26.0, Align::Left);
        glyph(c, d.code, true, 96.0, ry + 13.0, 11.0);
        if d.pop > 0 {
            c.text_box(&format!("{}%", d.pop), 10.7, true, hex("#5AA9E6"), 114.0, ry, 38.0, 26.0, Align::Left);
        }
        c.text_box(&format!("{}°", rd(d.min)), 12.0, false, hex(muted()), 150.0, ry, 34.0, 26.0, Align::Right);
        let (bx, bwid) = (194.0, w - 194.0 - 70.0);
        c.fill_rrect(bx, ry + 10.0, bwid, 6.0, 3.0, hex(ov()), 0.10);
        let (s0, s1) = (((d.min - gmin) / gs) as f32, ((d.max - gmin) / gs) as f32);
        c.fill_rrect(bx + bwid * s0, ry + 10.0, (bwid * (s1 - s0)).max(6.0), 6.0, 3.0, hex("#E8A07A"), 0.95);
        c.text_box(&format!("{}°", rd(d.max)), 12.0, true, hex(text()), w - 64.0, ry, 38.0, 26.0, Align::Right);
    }
}

// ---------- Claude ----------
fn big_tokens(v: f64) -> String {
    if v >= 1e6 {
        format!("{:.1} M", v / 1e6)
    } else if v >= 1e3 {
        format!("{:.0} k", v / 1e3)
    } else {
        format!("{:.0}", v)
    }
}

fn draw_claude_panel(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    let (quota, usage, rate) = {
        let sh = SHARED.lock().unwrap();
        (sh.quota.clone(), sh.usage.clone(), sh.rate)
    };
    let period = PS.lock().unwrap().period;
    c.text_box("Claude", 17.0, true, hex(text()), 20.0, 12.0, 200.0, 26.0, Align::Left);
    if let Some(q) = &quota {
        if !q.active.is_empty() {
            let lab = format!("Active: {}", q.active);
            let lw = c.measure(&lab, 11.0, true) + 20.0;
            c.fill_rrect(w - lw - 20.0, 16.0, lw, 22.0, 11.0, hex(accent()), 0.20);
            c.text_box(&lab, 11.0, true, hex(accent()), w - lw - 20.0, 16.0, lw, 22.0, Align::Center);
        }
    }
    // profile cards
    let cw = (w - 40.0 - 10.0) / 2.0;
    for (i, name) in ["Perso", "Backup"].iter().enumerate() {
        let x = 20.0 + i as f32 * (cw + 10.0);
        let y = 50.0;
        card(c, x, y, cw, 176.0);
        let p = quota.as_ref().map(|q| if i == 0 { &q.perso } else { &q.backup });
        let active = quota.as_ref().map(|q| q.active.eq_ignore_ascii_case(name)).unwrap_or(false);
        c.text_box(name, 13.0, true, hex(if active { accent() } else { text() }), x + 14.0, y + 8.0, 100.0, 22.0, Align::Left);
        match p {
            Some(p) if p.error.is_empty() && (p.session.is_some() || p.week.is_some()) => {
                for (k, (lab, v)) in [("5 h session", p.session), ("Week", p.week)].iter().enumerate() {
                    let cx = x + cw * if k == 0 { 0.27 } else { 0.73 };
                    let cy = y + 76.0;
                    let pct = v.map(|v| v.0).unwrap_or(0.0);
                    let col = pct_color(pct);
                    donut(c, cx, cy, 33.0, 8.0, pct, col);
                    c.text_box(&format!("{}%", rd(pct)), 14.5, true, hex(col), cx - 30.0, cy - 12.0, 60.0, 24.0, Align::Center);
                    c.text_box(lab, 10.7, true, hex(text()), cx - 46.0, cy + 38.0, 92.0, 15.0, Align::Center);
                    if let Some(v) = v {
                        c.text_box(&reset_short(v.1), 10.7, false, hex(muted()), cx - 46.0, cy + 54.0, 92.0, 15.0, Align::Center);
                    }
                }
            }
            _ => c.text_box(if quota.is_some() { "not connected" } else { "loading…" }, 12.0, false, hex(muted()), x, y + 50.0, cw, 60.0, Align::Center),
        }
    }
    // period
    let sy = 238.0;
    let segw = (w - 40.0) / 3.0;
    c.fill_rrect(20.0, sy, w - 40.0, 32.0, 10.0, hex(ov()), 0.06);
    for (i, lab) in ["Today", "7 days", "1 month"].iter().enumerate() {
        let x = 20.0 + i as f32 * segw;
        let sel = period == i;
        let hv = hover == Some(PAct::Period(i));
        if sel {
            c.fill_rrect(x + 3.0, sy + 3.0, segw - 6.0, 26.0, 8.0, hex(accent()), 0.92);
        } else if hv {
            c.fill_rrect(x + 3.0, sy + 3.0, segw - 6.0, 26.0, 8.0, hex(ov()), 0.08);
        }
        c.text_box(lab, 12.0, true, hex(if sel { on_accent() } else { muted() }), x, sy, segw, 32.0, Align::Center);
        rects.push((Rect4 { x, y: sy, w: segw, h: 32.0 }, PAct::Period(i)));
    }
    // cost
    let Some(u) = &usage else {
        c.text_box("Loading usage…", 12.5, false, hex(muted()), 20.0, 300.0, w - 40.0, 24.0, Align::Left);
        draw_claude_buttons(c, w, h, hover, rects);
        return;
    };
    let pu = &u.p[period.min(2)];
    c.text_box(&money(pu.cost, rate), 32.0, true, hex(text()), 20.0, 280.0, 260.0, 42.0, Align::Left);
    c.text_box(&format!("{} output tokens", big_tokens(pu.out)), 11.5, true, hex(text()), w - 200.0, 286.0, 180.0, 16.0, Align::Right);
    c.text_box(&format!("{} turns", pu.turns), 11.0, false, hex(muted()), w - 200.0, 303.0, 180.0, 16.0, Align::Right);
    c.text_box("Estimate at API prices (not billed with the subscription)", 10.0, false, hex(muted()), 20.0, 322.0, w - 40.0, 14.0, Align::Left);
    // histogram
    let (cy, chh) = (344.0, 78.0);
    let maxc = pu.days.iter().map(|d| d.cost).fold(0.0, f64::max).max(0.01);
    let n = pu.days.len().max(1);
    let slot = (w - 40.0) / n as f32;
    let bwid = (slot * 0.62).min(34.0);
    for (i, d) in pu.days.iter().enumerate() {
        let bh = ((d.cost / maxc) as f32 * chh).max(if d.cost > 0.0 { 2.5 } else { 1.0 });
        let x = 20.0 + i as f32 * slot + (slot - bwid) / 2.0;
        c.fill_rrect(x, cy + chh - bh, bwid, bh, (bwid / 2.0).min(3.0), hex(if d.today { accent() } else { muted() }), if d.today { 1.0 } else { 0.55 });
        if !d.label.is_empty() {
            c.text_box(&d.label, 9.6, d.today, hex(if d.today { text() } else { muted() }), 20.0 + i as f32 * slot - 6.0, cy + chh + 3.0, slot + 12.0, 13.0, Align::Center);
        }
    }
    // models
    let my = 446.0;
    title(c, "BY MODEL", 20.0, my);
    let mmax = pu.models.first().map(|m| m.cost).unwrap_or(1.0).max(0.001);
    for (i, m) in pu.models.iter().take(4).enumerate() {
        let y = my + 20.0 + i as f32 * 24.0;
        c.text_box(&m.name, 12.0, false, hex(text()), 20.0, y, 110.0, 20.0, Align::Left);
        pbar(c, 134.0, y + 7.0, w - 134.0 - 96.0, 6.0, (m.cost / mmax) as f32, accent());
        c.text_box(&money(m.cost, rate), 12.0, true, hex(text()), w - 92.0, y, 72.0, 20.0, Align::Right);
    }
    // sessions
    let sy2 = 570.0;
    title(c, "MOST EXPENSIVE SESSIONS", 20.0, sy2);
    for (i, s) in pu.sessions.iter().take(3).enumerate() {
        let y = sy2 + 20.0 + i as f32 * 38.0;
        let tt = c.fit(&s.topic, 12.5, true, w - 150.0);
        c.text_box(&tt, 12.5, true, hex(text()), 20.0, y, w - 140.0, 18.0, Align::Left);
        let sub = c.fit(&format!("{} · {} · {}", s.project, s.model, s.last), 10.2, false, w - 150.0);
        c.text_box(&sub, 10.2, false, hex(muted()), 20.0, y + 17.0, w - 140.0, 16.0, Align::Left);
        c.text_box(&money(s.cost, rate), 12.5, true, hex(accent()), w - 112.0, y, 92.0, 24.0, Align::Right);
    }
    draw_claude_buttons(c, w, h, hover, rects);
}

fn draw_claude_buttons(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    let y = h - 50.0;
    let mut x = 20.0;
    x += button(c, rects, x, y, "Dashboard", PAct::OpenDash, hover, true) + 8.0;
    x += button(c, rects, x, y, "claude.ai", PAct::OpenWeb, hover, false) + 8.0;
    let _ = x;
    let bw = c.measure("Refresh", 12.0, true) + 28.0;
    button(c, rects, w - bw - 20.0, y, "Refresh", PAct::Refresh, hover, false);
}

// ---------- Volume ----------



// =====================================================================
//  Loading panel data
// =====================================================================
pub unsafe fn load_mixer() -> Vec<MixRow> {
    let mut rows: Vec<MixRow> = Vec::new();
    let mut vols: Vec<ISimpleAudioVolume> = Vec::new();
    let r: Option<()> = (|| {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let mgr: IAudioSessionManager2 = dev.Activate(CLSCTX_ALL, None).ok()?;
        let e = mgr.GetSessionEnumerator().ok()?;
        let n = e.GetCount().ok()?;
        for i in 0..n {
            let Ok(ctl) = e.GetSession(i) else { continue };
            let Ok(c2) = ctl.cast::<IAudioSessionControl2>() else { continue };
            let Ok(sv) = ctl.cast::<ISimpleAudioVolume>() else { continue };
            let pid = c2.GetProcessId().unwrap_or(0);
            let system = c2.IsSystemSoundsSession() == S_OK;
            let name = if system || pid == 0 {
                "System sounds".to_string()
            } else {
                let exe = exe_of_pid(pid);
                let stem = std::path::Path::new(&exe).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                let mut ch = stem.chars();
                match ch.next() {
                    Some(f) => f.to_uppercase().collect::<String>() + ch.as_str(),
                    None => "Application".to_string(),
                }
            };
            if rows.iter().any(|r| r.name == name) {
                continue;
            }
            let (v, m) = (sv.GetMasterVolume().unwrap_or(1.0), sv.GetMute().map(|b| b.as_bool()).unwrap_or(false));
            rows.push(MixRow { name, vol: v, mute: m });
            vols.push(sv);
        }
        Some(())
    })();
    let _ = r;
    MIX.with(|m| *m.borrow_mut() = vols);
    rows
}

unsafe fn exe_of_pid(pid: u32) -> String {
    let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
    let mut buf = [0u16; 520];
    let mut n = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
    let _ = CloseHandle(h);
    if ok { String::from_utf16_lossy(&buf[..n as usize]) } else { String::new() }
}

unsafe fn apply_slider(slot: usize, a: PAct, mx: f32) {
    let r = POPS.lock().unwrap()[slot].rects.iter().find(|(_, x)| *x == a).map(|(r, _)| *r);
    let Some(r) = r else { return };
    let f = ((mx - r.x - 8.0) / (r.w - 16.0)).clamp(0.0, 1.0);
    match a {
        PAct::VolSlider => {
            if let Some(au) = audio() {
                let _ = au.SetMasterVolumeLevelScalar(f, std::ptr::null());
                if f > 0.0 {
                    let _ = au.SetMute(false, std::ptr::null());
                }
            }
            poll_volume();
        }
        PAct::Opacity => {
            CFG.lock().unwrap().opacity = 0.15 + f * 0.85;
            redraw();
        }
        PAct::MicSlider => audio::set_mic_level(f),
        PAct::MixSlider(i) => {
            MIX.with(|m| {
                if let Some(sv) = m.borrow().get(i) {
                    let _ = sv.SetMasterVolume(f, std::ptr::null());
                    if f > 0.0 {
                        let _ = sv.SetMute(false, std::ptr::null());
                    }
                }
            });
            let mut p = PS.lock().unwrap();
            if let Some(m) = p.mixer.get_mut(i) {
                m.vol = f;
                m.mute = false;
            }
        }
        _ => {}
    }
}

pub fn load_procs() -> Vec<(String, u64)> {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    use windows::Win32::System::ProcessStatus::*;
    let mut map: Vec<(String, u64)> = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return map };
        let mut pe = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut pe).is_ok() {
            loop {
                let n = pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
                let name = String::from_utf16_lossy(&pe.szExeFile[..n]);
                if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pe.th32ProcessID) {
                    let mut pmc = PROCESS_MEMORY_COUNTERS::default();
                    if K32GetProcessMemoryInfo(h, &mut pmc, std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32).as_bool() {
                        let key = name.trim_end_matches(".exe").to_string();
                        if let Some(e) = map.iter_mut().find(|e| e.0 == key) {
                            e.1 += pmc.WorkingSetSize as u64;
                        } else {
                            map.push((key, pmc.WorkingSetSize as u64));
                        }
                    }
                    let _ = CloseHandle(h);
                }
                if Process32NextW(snap, &mut pe).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    map.sort_by(|a, b| b.1.cmp(&a.1));
    map.truncate(8);
    map
}

pub fn load_net_blocking() {
    let run = |args: &[&str]| -> String {
        std::process::Command::new("netsh").args(args).creation_flags(0x0800_0000).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default()
    };
    let ifc = run(&["wlan", "show", "interfaces"]);
    let (mut ssid, mut sig, mut rate) = (String::new(), 0u8, String::new());
    for l in ifc.lines() {
        let t = l.trim();
        let low = t.to_lowercase();
        let val = t.split_once(':').map(|x| x.1.trim().to_string()).unwrap_or_default();
        if low.starts_with("ssid") && !low.starts_with("bssid") {
            ssid = val;
        } else if low.starts_with("signal") {
            sig = val.trim_end_matches('%').trim().parse().unwrap_or(0);
        } else if (low.starts_with("receive rate") || low.starts_with("débit de réception") || low.starts_with("debit de reception")) && rate.is_empty() {
            rate = val.split('.').next().unwrap_or("").to_string();
        }
    }
    let denied = ifc.to_lowercase().contains("location permission");
    let list = if denied { String::new() } else { run(&["wlan", "show", "networks", "mode=bssid"]) };
    let mut nets: Vec<NetRow> = Vec::new();
    let mut cur: Option<usize> = None;
    for l in list.lines() {
        let t = l.trim();
        let low = t.to_lowercase();
        let val = t.split_once(':').map(|x| x.1.trim().to_string()).unwrap_or_default();
        if low.starts_with("ssid ") || (low.starts_with("ssid") && low.contains(':') && !low.starts_with("ssids")) {
            if val.is_empty() {
                cur = None;
                continue;
            }
            nets.push(NetRow { ssid: val.clone(), sig: 0, secured: true, current: !ssid.is_empty() && val == ssid });
            cur = Some(nets.len() - 1);
        } else if let Some(i) = cur {
            if low.starts_with("authentication") || low.starts_with("authentification") {
                nets[i].secured = !(low.contains("open") || low.contains("ouvert"));
            } else if low.starts_with("signal") {
                let v: u8 = val.trim_end_matches('%').trim().parse().unwrap_or(0);
                nets[i].sig = nets[i].sig.max(v);
            }
        }
    }
    nets.sort_by(|a, b| b.current.cmp(&a.current).then(b.sig.cmp(&a.sig)));
    nets.dedup_by(|a, b| a.ssid == b.ssid);
    let mut profiles: Vec<String> = Vec::new();
    for l in run(&["wlan", "show", "profiles"]).lines() {
        if let Some((k, v)) = l.split_once(':') {
            let kl = k.trim().to_lowercase();
            let v = v.trim();
            if l.starts_with("    ") && (kl.contains("profile") || kl.contains("profil")) && !v.is_empty() && !profiles.iter().any(|p| p == v) {
                profiles.push(v.to_string());
            }
        }
    }
    let mut p = PS.lock().unwrap();
    p.profiles = profiles;
    p.conn = if ssid.is_empty() { None } else { Some((ssid, sig, rate)) };
    p.nets = nets;
    p.net_loading = false;
    p.loc_denied = denied;
}

fn post_refresh() {
    let h = POPS.lock().unwrap()[0].hwnd;
    if h != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(h as *mut c_void)), WM_APP_REFRESH, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn load_net_async() {
    PS.lock().unwrap().net_loading = true;
    std::thread::spawn(|| {
        load_net_blocking();
        post_refresh();
    });
}

/// Opens or closes a panel anchored on a bar module.
static CLOSED_AT: Mutex<Option<(Panel, Instant)>> = Mutex::new(None);

pub unsafe fn toggle_panel(panel: Panel, act: Act) {
    if EDIT.load(Relaxed) {
        return;
    }
    if let Some((p, t)) = CLOSED_AT.lock().unwrap().take() {
        if p == panel && t.elapsed().as_millis() < 450 {
            return;
        }
    }
    if POPS.lock().unwrap()[0].panel == Some(panel) {
        close(0);
        return;
    }
    match panel {
        Panel::Calendar => PS.lock().unwrap().cal_off = 0,
        Panel::Volume => {
            let m = load_mixer();
            PS.lock().unwrap().mixer = m;
        }
        Panel::Network => {
            monitor::WANT.fetch_or(monitor::W_PING | monitor::W_IP | monitor::W_NET | monitor::W_FAST, Relaxed);
            load_net_async();
        }
        Panel::Sys => {
            monitor::WANT.fetch_or(monitor::W_TOP | monitor::W_CPU | monitor::W_FAST, Relaxed);
        }
        Panel::Mem => {
            monitor::WANT.fetch_or(monitor::W_CPU | monitor::W_FAST, Relaxed);
            let p = load_procs();
            PS.lock().unwrap().procs = p;
        }
        Panel::Gpu => {
            monitor::WANT.fetch_or(monitor::W_GPU | monitor::W_FAST, Relaxed);
        }
        Panel::Disk => {
            monitor::WANT.fetch_or(monitor::W_DISK | monitor::W_FAST, Relaxed);
        }
        _ => {}
    }
    if panel == Panel::Volume {
        audio::refresh();
    }
    if panel == Panel::Desks {
        desks::load_full();
    }
    if panel == Panel::Apps {
        apps::WANT.fetch_or(2, Relaxed);
        apps::ST.lock().unwrap().confirm = None;
    }
    let (ox, _) = bar_origin();
    let place = *PLACE.lock().unwrap();
    let cx = match place {
        Some((_, x)) => x as f32,
        None => UI.lock().unwrap().rects.iter().find(|(_, a)| *a == act).map(|(r, _)| ox as f32 + r.x + r.w / 2.0).unwrap_or(1280.0),
    };
    open(0, panel, cx as i32, None);
    bar::fx_panel(Some(act));
}

/// Off-window render (test screenshots): `--shot <panel> <file.png>`.
pub fn shot(panel: Panel, path: &str) {
    unsafe {
        match panel {
            Panel::Volume => PS.lock().unwrap().mixer = load_mixer(),
            Panel::Network => load_net_blocking(),
            Panel::Mem => PS.lock().unwrap().procs = load_procs(),
            Panel::Bluetooth => bt::refresh_now(),
            Panel::Clip => clip::demo(),
            Panel::Devices | Panel::Notes => more::demo(),
            Panel::Fetch => {
                monitor::start();
                std::thread::sleep(Duration::from_millis(2500));
            }
            Panel::Apps => {
                apps::WANT.store(2, Relaxed);
                apps::start();
                std::thread::sleep(Duration::from_millis(3500));
            }
            Panel::Desks | Panel::DeskOsd => {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                desks::load_full();
                let _ = desks::tick(0);
            }
            _ => {}
        }
    }
    let (w, h) = size(panel);
    let fonts = FONTS.get().expect("fonts");
    let mut c = Canvas::new(w as u32, h as u32, fonts);
    let mut rects = Vec::new();
    match panel {
        Panel::Calendar => draw_calendar(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::Weather => draw_weather_panel(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::Claude => draw_claude_panel(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::Volume => panels::draw_volume(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::Network => panels::draw_network(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::Sys => panels::draw_sys(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::Mem => panels::draw_mem(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::Gpu => panels::draw_gpu(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::Disk => panels::draw_disk(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::Desks => desks::draw_panel(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::DeskOsd => desks::draw_osd(&mut c, w as f32, h as f32),
        Panel::Bluetooth => bt::draw_panel(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::Apps => apps::draw_panel(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::City => geo::draw_panel(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::Clip => clip::draw_panel(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::Devices => more::dev_panel(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::Notes => more::note_panel(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::Fetch => more::fetch_panel(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::Gallery => draw_gallery(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::Toolbar => draw_toolbar(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::Settings => extra::draw_settings(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::Menu => extra::draw_menu(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::Preview => extra::draw_preview(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::Tip => extra::draw_tip(&mut c, w as f32, h as f32),
        Panel::Launcher => launcher::draw(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::TrayMore => tray::draw_more(&mut c, w as f32, h as f32, None, &mut rects),
        Panel::Media => media::draw_panel(&mut c, w as f32, h as f32, None, &mut rects),
    }
    let _ = c.pm.save_png(path);
}
