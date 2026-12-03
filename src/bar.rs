//! Floating-island bar (Matter / TaskbarXII style): layout, drawing, customize mode
//! (drag and drop of blocks, separators, spaces) in the way of KDE Plasma.
use crate::*;
use crate::gfx::Rgb;

pub const BAR_H: i32 = 52;
pub const ISL_Y: f32 = 4.0;
pub const ISL_H: f32 = 44.0;
pub const PAD: f32 = 8.0;
pub const ITEM_GAP: f32 = 6.0;
pub const TILE_W: f32 = 46.0; // step between two icon tiles
pub const SEP_W: f32 = 13.0;
/// Cell of a plain icon (notification area, sound, network, mini-widgets): all identical.
pub const ICON_W: f32 = 34.0;
/// Common size of the icons drawn in the bar.
pub const ICON_PX: f32 = 20.0;
/// Segoe Fluent glyph size giving icons of ICON_PX.
pub const GLYPH_PX: f32 = 16.0;

/// Item family, for spacing: app tiles, icons, text blocks, thin items.
#[derive(PartialEq, Clone, Copy)]
pub enum Kind {
    Tile,
    Icon,
    Text,
    Thin,
}
pub fn kind_of(id: &str) -> Kind {
    match id {
        "start" | "tasks" => Kind::Tile,
        "net.icon" | "vol.icon" | "wifi.icon" | "eth.icon" | "tray" | "caffeine" | "keyboard" | "recycle" | "notif" | "desktops" | "power" => Kind::Icon,
        "timer" => {
            if mods::width("timer") <= ICON_W {
                Kind::Icon
            } else {
                Kind::Text
            }
        }
        "sep" | "gap" | "showdesk" => Kind::Thin,
        id if widgets::is_widget(id) && widgets::is_icon(id) => Kind::Icon,
        _ => Kind::Text,
    }
}
/// Space between two neighbouring items: none in a row of icons or tiles (their cell
/// already holds the needed air), wider between two text blocks.
pub fn gap_between(a: &str, b: &str) -> f32 {
    // a composite widget behaves like its last element on the left, its first on the right
    let a = if parts::is_composite(a) { parts::parts(a).last().copied().unwrap_or(a) } else { a };
    let b = if parts::is_composite(b) { parts::parts(b).first().copied().unwrap_or(b) } else { b };
    match (kind_of(a), kind_of(b)) {
        (Kind::Tile, Kind::Tile) | (Kind::Icon, Kind::Icon) => 0.0,
        (Kind::Thin, _) | (_, Kind::Thin) => 2.0,
        (Kind::Text, Kind::Text) => 14.0,
        _ => 8.0,
    }
}

// =====================================================================
//  Visual feedback: hover fade, press, click ripple, item whose panel is open,
//  item lifted during a drag, app being launched.
// =====================================================================
struct Fx {
    hover: Option<Act>,
    prev: Option<Act>,
    t0: Option<Instant>,
    pressed: Option<Act>,
    panel: Option<Act>,
    ripple: Option<(f32, f32, Instant)>,
    launching: Option<(String, Instant)>,
}
static FX: Mutex<Fx> = Mutex::new(Fx { hover: None, prev: None, t0: None, pressed: None, panel: None, ripple: None, launching: None });
static CUR_K: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
const FADE: f32 = 0.14;

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Hover intensity of `a` (0 to 1, animated; 1.7 when pressed). Stored for hover_icon/hover_text.
pub fn hover_k(a: Act) -> f32 {
    let f = FX.lock().unwrap();
    let t = f.t0.map(|t| t.elapsed().as_secs_f32() / FADE).unwrap_or(1.0);
    let mut k = if f.hover == Some(a) { ease(t) } else if f.prev == Some(a) { 1.0 - ease(t) } else { 0.0 };
    if f.panel == Some(a) {
        k = k.max(1.0);
    }
    if f.pressed == Some(a) {
        k = 1.7;
    }
    CUR_K.store(k.to_bits(), Relaxed);
    k
}
fn cur_k() -> f32 {
    f32::from_bits(CUR_K.load(Relaxed))
}

pub unsafe fn fx_hover(a: Option<Act>) {
    {
        let mut f = FX.lock().unwrap();
        if f.hover == a {
            return;
        }
        f.prev = f.hover;
        f.hover = a;
        f.t0 = Some(Instant::now());
        if f.pressed.is_some() && f.pressed != a {
            f.pressed = None;
        }
    }
    start_anim();
}
pub fn fx_press(a: Option<Act>) {
    FX.lock().unwrap().pressed = a;
}
pub unsafe fn fx_release(bx: f32, by: f32) {
    let had = FX.lock().unwrap().pressed.take();
    if had.is_some() {
        FX.lock().unwrap().ripple = Some((bx, by, Instant::now()));
        start_anim();
    }
}
pub unsafe fn fx_panel(a: Option<Act>) {
    let ch = {
        let mut f = FX.lock().unwrap();
        let ch = f.panel != a;
        f.panel = a;
        ch
    };
    if ch {
        redraw();
    }
}
pub unsafe fn fx_launch(key: &str) {
    FX.lock().unwrap().launching = Some((key.to_string(), Instant::now()));
    start_anim();
}
fn launch_pulse(key: &str) -> Option<f32> {
    let f = FX.lock().unwrap();
    let (k, t) = f.launching.as_ref()?;
    let e = t.elapsed().as_secs_f32();
    (k == key && e < 8.0).then(|| 0.5 - 0.5 * (e * 7.0).cos())
}
pub fn anim_active() -> bool {
    let f = FX.lock().unwrap();
    f.t0.map(|t| t.elapsed().as_secs_f32() < FADE + 0.03).unwrap_or(false)
        || f.ripple.map(|r| r.2.elapsed().as_secs_f32() < 0.42).unwrap_or(false)
        || f.launching.as_ref().map(|l| l.1.elapsed().as_secs_f32() < 8.0).unwrap_or(false)
}
/// Fade or ripple running (needs 60 frames/s); otherwise a slow pulse is enough (25/s).
pub fn anim_fast() -> bool {
    let f = FX.lock().unwrap();
    f.t0.map(|t| t.elapsed().as_secs_f32() < FADE + 0.03).unwrap_or(false) || f.ripple.map(|r| r.2.elapsed().as_secs_f32() < 0.42).unwrap_or(false)
}
pub unsafe fn start_anim() {
    let _ = SetTimer(Some(hbar()), T_ANIM, 15, None);
}
/// A launched app has just opened its window: end of the pulse.
pub fn fx_launched(key: &str) {
    let mut f = FX.lock().unwrap();
    if f.launching.as_ref().map(|l| l.0 == key).unwrap_or(false) {
        f.launching = None;
    }
}

/// Hover background of a plain icon (same shape everywhere).
pub fn hover_icon(c: &mut Canvas, x: f32, w: f32, tint: Option<Rgb>) {
    let k = cur_k();
    let bw = (w - 2.0).min(32.0);
    let bx = x + (w - bw) / 2.0;
    let r = 7.0f32.min(rad() + 1.0);
    c.fill_rrect(bx, ISL_Y + 7.0, bw, ISL_H - 14.0, r, hex(ov()), 0.09 * k);
    if let Some(t) = tint {
        c.fill_rrect(bx, ISL_Y + 7.0, bw, ISL_H - 14.0, r, t, 0.22 * k);
    }
}

/// Hover background of a text block.
pub fn hover_text(c: &mut Canvas, x: f32, w: f32) {
    c.fill_rrect(x - 5.0, ISL_Y + 3.0, w + 10.0, ISL_H - 6.0, 9.0f32.min(rad() + 1.0), hex(ov()), 0.08 * cur_k());
}
pub const SPACE_W: f32 = 16.0;

pub static EDIT: AtomicBool = AtomicBool::new(false);
pub static ISLW: [AtomicIsize; NZ] = [AtomicIsize::new(0), AtomicIsize::new(0), AtomicIsize::new(0), AtomicIsize::new(0), AtomicIsize::new(0)];
/// optional islands turned on (bit 0: between left and center, bit 1: between center and right)
pub static MIDS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub static GHOST: AtomicIsize = AtomicIsize::new(0);
/// image (premultiplied BGRA) of each surface window, painted on WM_PAINT
pub static ISLBUF: Mutex<[(i32, i32, Vec<u8>); NZ]> = Mutex::new([(0, 0, Vec::new()), (0, 0, Vec::new()), (0, 0, Vec::new()), (0, 0, Vec::new()), (0, 0, Vec::new())]);
pub type Surf = [Option<(f32, f32, f32, f32)>; NZ];

/// Corner radius (matching the Windows 11 DWM rounding).
pub fn rad() -> f32 {
    match CFG.lock().unwrap().corners {
        0 => 8.0,
        1 => 4.0,
        _ => 0.0,
    }
}

/// Translucent background + acrylic blur + rounded corners handled by DWM.
pub unsafe fn dwm_style(hw: HWND, round: bool) {
    use windows::Win32::UI::Controls::MARGINS;
    let (blur, corners) = {
        let c = CFG.lock().unwrap();
        (c.blur, c.corners)
    };
    let m = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
    let _ = DwmExtendFrameIntoClientArea(hw, &m);
    let dark: i32 = if th().light { 0 } else { 1 };
    let _ = DwmSetWindowAttribute(hw, DWMWINDOWATTRIBUTE(20), &dark as *const i32 as *const c_void, 4);
    let bd: i32 = if blur { 3 } else { 1 };
    let _ = DwmSetWindowAttribute(hw, DWMWINDOWATTRIBUTE(38), &bd as *const i32 as *const c_void, 4);
    let cp: i32 = if !round { 1 } else { match corners { 0 => 2, 1 => 3, _ => 1 } };
    let _ = DwmSetWindowAttribute(hw, DWMWINDOWATTRIBUTE(33), &cp as *const i32 as *const c_void, 4);
}

/// Re-applies the DWM style to all our windows (after a theme or effect change).
pub unsafe fn restyle_all() {
    let solid = CFG.lock().unwrap().style == 2;
    for i in ISLW.iter() {
        let hw = HWND(i.load(Relaxed) as *mut c_void);
        if !hw.0.is_null() {
            dwm_style(hw, !solid);
        }
    }
    let hs: Vec<isize> = POPS.lock().unwrap().iter().map(|p| p.hwnd).collect();
    for h in hs {
        if h != 0 {
            dwm_style(HWND(h as *mut c_void), true);
        }
    }
}

/// Background opacity from the setting (more opaque without blur).
pub fn bg_alpha() -> f32 {
    let c = CFG.lock().unwrap();
    // light themes need a more opaque background to stay readable
    let o = c.opacity + if th().light { 0.22 } else { 0.0 };
    if c.blur { o.clamp(0.15, 1.0) } else { (o + 0.25).clamp(0.4, 1.0) }
}
static GHOST_LABEL: Mutex<String> = Mutex::new(String::new());

#[derive(Clone)]
pub struct Slot {
    pub zone: u8,
    pub idx: usize,
    pub id: String,
    pub x: f32,
    pub w: f32,
}
#[derive(Clone, Copy)]
pub struct ZBox {
    pub x: f32,
    pub w: f32,
    pub vis: bool,
}
#[derive(Clone)]
pub struct Layout {
    pub slots: Vec<Slot>,
    pub zones: [ZBox; NZ],
}
impl Layout {
    pub const EMPTY: Layout = Layout { slots: Vec::new(), zones: [ZBox { x: 0.0, w: 0.0, vis: false }; NZ] };
}
#[derive(Clone)]
pub struct Drag {
    pub id: String,
    pub from: Option<(u8, usize)>,
    pub sx: i32,
    pub sy: i32,
    pub cx: i32,
    pub cy: i32,
    pub moved: bool,
}

pub fn label_of(id: &str) -> &'static str {
    match id {
        "weather" => "Weather",
        "claude" => "Claude quotas",
        "start" => "Start",
        "tasks" => "Applications",
        "network" => "Network",
        "volume" => "Volume",
        "sys" => "System",
        "battery" => "Battery",
        "clock" => "Clock",
        "tray" => "Notification area",
        "sep" => "Separator",
        "gap" => "Space",
        id => mods::label(id).unwrap_or("?"),
    }
}

pub fn default_zone(id: &str) -> usize {
    match id {
        "weather" | "claude" | "media" => 0,
        "start" | "tasks" | "search" => 1,
        _ => 2,
    }
}


/// Width of an app tile (wider with window titles).
pub fn task_w() -> f32 {
    if CFG.lock().unwrap().labels { 176.0 } else { TILE_W }
}

pub fn item_w(id: &str, n_tasks: usize, edit: bool, has_bat: bool) -> f32 {
    match id {
        "weather" => weather_w(),
        "claude" => claude_w(),
        "start" => TILE_W,
        "tasks" => n_tasks as f32 * task_w(),
        id if parts::is_composite(id) => {
            let p = parts::parts(id);
            let mut w = 0.0;
            for (k, part) in p.iter().enumerate() {
                w += item_w(part, n_tasks, edit, has_bat);
                if k + 1 < p.len() {
                    w += gap_between(part, p[k + 1]);
                }
            }
            w
        }
        p if parts::is_elem(p) => parts::elem_w(p),
        "net.icon" | "vol.icon" => ICON_W,
        "sys.cpuram" => 72.0,
        "battery" => {
            if has_bat || edit {
                64.0
            } else {
                0.0
            }
        }
        "clock" => {
            if CFG.lock().unwrap().seconds {
                84.0
            } else {
                72.0
            }
        }
        "tray" => tray::width(edit),
        "sep" => SEP_W,
        "gap" => SPACE_W,
        id if mods::is_mod(id) => mods::width(id),
        _ => 0.0,
    }
}

pub fn compute_layout(sw: f32, zones: &[Vec<String>; NZ], n_tasks: usize, edit: bool, has_bat: bool) -> Layout {
    let mut lay = Layout { slots: Vec::new(), zones: [ZBox { x: 0.0, w: 0.0, vis: false }; NZ] };
    let mut widths = [0f32; NZ];
    let mut first_slot = [0usize; NZ];
    let mids = MIDS.load(Relaxed);
    for z in 0..NZ {
        first_slot[z] = lay.slots.len();
        let mut x = PAD;
        let mut any = false;
        let mut prev: Option<&str> = None;
        for (i, id) in zones[z].iter().enumerate() {
            let w = item_w(id, n_tasks, edit, has_bat);
            if w <= 0.0 {
                continue;
            }
            if let Some(p) = prev {
                x += if edit { ITEM_GAP.max(gap_between(p, id)) } else { gap_between(p, id) };
            }
            prev = Some(id);
            any = true;
            lay.slots.push(Slot { zone: z as u8, idx: i, id: id.clone(), x, w });
            x += w;
        }
        let enabled = z < 3 || mids & (1 << (z - 3)) != 0;
        widths[z] = if any { x + PAD } else if edit && enabled { 150.0 } else { 0.0 };
    }
    let m = 12.0;
    let x_left = m;
    let x_right = sw - m - widths[2];
    let mut x_center = (sw - widths[1]) / 2.0;
    if widths[0] > 0.0 {
        x_center = x_center.max(x_left + widths[0] + m);
    }
    if widths[2] > 0.0 {
        x_center = x_center.min(x_right - widths[1] - m);
    }
    // optional islands: centered in the free space between their neighbours
    let l_end = if widths[0] > 0.0 { x_left + widths[0] } else { 0.0 };
    let c_start = if widths[1] > 0.0 { x_center } else { sw / 2.0 };
    let c_end = if widths[1] > 0.0 { x_center + widths[1] } else { sw / 2.0 };
    let r_start = if widths[2] > 0.0 { x_right } else { sw };
    let mid = |a: f32, b: f32, w: f32| ((a + b) / 2.0 - w / 2.0).min(b - m - w).max(a + m);
    // a middle island too full for its space: its last items are hidden (no overlap)
    for (z, a, bnd) in [(3usize, l_end, c_start), (4, c_end, r_start)] {
        let avail = bnd - a - 2.0 * m;
        if widths[z] > avail {
            loop {
                let last = lay.slots.iter().rposition(|s| s.zone as usize == z);
                let Some(li) = last else { break };
                let end = lay.slots[li].x + lay.slots[li].w + PAD;
                if end <= avail || lay.slots.iter().filter(|s| s.zone as usize == z).count() == 1 && end <= avail {
                    break;
                }
                lay.slots.remove(li);
                widths[z] = lay.slots.iter().filter(|s| s.zone as usize == z).map(|s| s.x + s.w + PAD).fold(0.0, f32::max);
                if widths[z] <= avail {
                    break;
                }
            }
            if widths[z] > avail || widths[z] <= 0.0 {
                widths[z] = if edit && avail >= 60.0 { avail.min(150.0) } else { 0.0 };
                if !edit || avail < 60.0 {
                    lay.slots.retain(|s| s.zone as usize != z);
                }
            }
        }
    }
    let xs = [x_left, x_center, x_right, mid(l_end, c_start, widths[3]), mid(c_end, r_start, widths[4])];
    for z in 0..NZ {
        lay.zones[z] = ZBox { x: xs[z], w: widths[z], vis: widths[z] > 0.0 };
    }
    for s in lay.slots.iter_mut() {
        s.x += xs[s.zone as usize];
    }
    lay
}

/// Closest zone and insertion position to the cursor (bar coordinates).
pub fn drop_target(lay: &Layout, bx: f32, by: f32) -> Option<(usize, usize, f32)> {
    if by < -90.0 || by > BAR_H as f32 + 90.0 {
        return None;
    }
    let mut best: Option<(usize, f32)> = None;
    for z in 0..NZ {
        let zb = lay.zones[z];
        if !zb.vis {
            continue;
        }
        let d = if bx < zb.x { zb.x - bx } else if bx > zb.x + zb.w { bx - zb.x - zb.w } else { 0.0 };
        if best.map(|b| d < b.1).unwrap_or(true) {
            best = Some((z, d));
        }
    }
    let (z, _) = best?;
    let in_zone: Vec<&Slot> = lay.slots.iter().filter(|s| s.zone as usize == z).collect();
    let before: Vec<&&Slot> = in_zone.iter().filter(|s| s.x + s.w / 2.0 < bx).collect();
    Some(match before.last() {
        Some(s) => (z, s.idx + 1, s.x + s.w + ITEM_GAP / 2.0),
        None => match in_zone.first() {
            Some(f) => (z, f.idx, f.x - ITEM_GAP / 2.0),
            None => (z, 0, lay.zones[z].x + lay.zones[z].w / 2.0),
        },
    })
}

// ---------- screen geometry ----------
pub unsafe fn bar_origin() -> (i32, i32) {
    let m = monitor();
    (m.left, if at_top() { m.top } else { m.bottom - BAR_H })
}

fn to_bar(ox: i32, oy: i32, x: i32, y: i32) -> (f32, f32) {
    ((x - ox) as f32, (y - oy) as f32)
}

// ---------- drawing ----------
struct Ctx<'a> {
    weather: Option<&'a Weather>,
    quota: Option<&'a Quota>,
    city: &'a str,
    net: (u8, u8),
    vol: (f32, bool),
    sys: SysSnap,
    items: &'a [Item],
    hover: Option<Act>,
}

static TINTS: Mutex<Vec<(usize, Rgb)>> = Mutex::new(Vec::new());

/// Dominant (most saturated) colour of an icon, lightened to stay visible.
pub fn tint(pm: &Arc<Pixmap>) -> Rgb {
    let key = Arc::as_ptr(pm) as usize;
    if let Some(t) = TINTS.lock().unwrap().iter().find(|(k, _)| *k == key) {
        return t.1;
    }
    let (mut r, mut g, mut b, mut wsum) = (0f32, 0f32, 0f32, 0f32);
    for px in pm.data().chunks_exact(4) {
        let a = px[3] as f32;
        if a < 200.0 {
            continue;
        }
        let (pr, pg, pb) = (px[0] as f32 * 255.0 / a, px[1] as f32 * 255.0 / a, px[2] as f32 * 255.0 / a);
        let mx = pr.max(pg).max(pb);
        let mn = pr.min(pg).min(pb);
        let sat = if mx > 0.0 { (mx - mn) / mx } else { 0.0 };
        let wgt = sat * sat * (mx / 255.0) + 0.002;
        r += pr * wgt;
        g += pg * wgt;
        b += pb * wgt;
        wsum += wgt;
    }
    let mut c = if wsum > 0.0 { (r / wsum, g / wsum, b / wsum) } else { (160.0, 160.0, 170.0) };
    // minimum lightness for dark themes, maximum for the light theme
    let lum = 0.2126 * c.0 + 0.7152 * c.1 + 0.0722 * c.2;
    let target = if th().light { lum.min(110.0) } else { lum.max(150.0) };
    if lum > 1.0 {
        let k = target / lum;
        c = ((c.0 * k).min(255.0), (c.1 * k).min(255.0), (c.2 * k).min(255.0));
    }
    let t = (c.0 as u8, c.1 as u8, c.2 as u8);
    let mut v = TINTS.lock().unwrap();
    if v.len() > 200 {
        v.clear();
    }
    v.push((key, t));
    t
}

fn tile(c: &mut Canvas, x: f32, a: f32, active: bool) {
    c.fill_rrect(x + 3.0, ISL_Y + 2.0, 40.0, 40.0, 10.0, hex(ov()), a);
    if active {
        c.stroke_rrect(x + 3.0, ISL_Y + 2.0, 40.0, 40.0, 10.0, hex(accent()), 0.9, 1.4);
    }
}

/// Draws an item outside the main bar (bars of other screens).
pub fn draw_one(c: &mut Canvas, id: &str, x: f32, w: f32, rects: &mut Vec<(Rect4, Act)>) {
    let city = CFG.lock().unwrap().city.clone();
    let (net, vol, sys) = (*NET.lock().unwrap(), *VOL.lock().unwrap(), *SYS.lock().unwrap());
    let shared = SHARED.lock().unwrap();
    let cx = Ctx { weather: shared.weather.as_ref(), quota: shared.quota.as_ref(), city: &city, net, vol, sys, items: &[], hover: None };
    draw_item(c, id, x, w, &cx, rects);
}

fn draw_item(c: &mut Canvas, id: &str, x: f32, w: f32, cx: &Ctx, rects: &mut Vec<(Rect4, Act)>) {
    let full = |act: Act, rx: f32, rw: f32, rects: &mut Vec<(Rect4, Act)>| rects.push((Rect4 { x: rx, y: 0.0, w: rw, h: BAR_H as f32 }, act));
    let hov = |a: Act| hover_k(a) > 0.001;
    match id {
        "weather" => {
            if hov(Act::Weather) {
                hover_text(c, x, w);
            }
            c.ox = x;
            c.oy = ISL_Y + 2.0;
            draw_weather(c, w, ISL_H - 4.0, cx.weather, cx.city);
            c.ox = 0.0;
            c.oy = 0.0;
            full(Act::Weather, x, w, rects);
        }
        "claude" => {
            if hov(Act::Claude) {
                hover_text(c, x, w);
            }
            c.ox = x;
            c.oy = ISL_Y + 2.0;
            draw_claude(c, w, ISL_H - 4.0, cx.quota);
            c.ox = 0.0;
            c.oy = 0.0;
            full(Act::Claude, x, w, rects);
        }
        "start" => {
            tile(c, x, if hov(Act::Start) { 0.14 } else { 0.05 }, false);
            let (s, g) = (8.5, 2.0);
            let sx = x + (TILE_W - 2.0 * s - g) / 2.0;
            let sy = ISL_Y + (ISL_H - 2.0 * s - g) / 2.0;
            for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                c.fill_rrect(sx + dx * (s + g), sy + dy * (s + g), s, s, 1.5, hex("#4CC2FF"), 1.0);
            }
            full(Act::Start, x, w, rects);
        }
        "tasks" => {
            let tw = task_w();
            let labels = tw > TILE_W;
            for (i, it) in cx.items.iter().enumerate() {
                let bx = x + i as f32 * tw;
                let running = !it.windows.is_empty();
                // dominant colour of the icon: hover and indicators take the app's tint
                let tc = it.icon.as_ref().map(|p| tint(p)).unwrap_or_else(|| hex(accent()));
                let k = hover_k(Act::Item(i));
                let rr = 10.0f32.min(rad() + 2.0);
                let base: f32 = if it.active { 0.08 } else if running { 0.06 } else { 0.035 };
                c.fill_rrect(bx + 3.0, ISL_Y + 2.0, tw - 6.0, 40.0, rr, hex(ov()), base + (0.10 - base).max(0.0) * k.min(1.0));
                let ta = (if it.active { 0.13 } else { 0.0f32 }).max(0.22 * k);
                if ta > 0.0 {
                    c.fill_rrect(bx + 3.0, ISL_Y + 2.0, tw - 6.0, 40.0, rr, tc, ta.min(0.38));
                }
                if let Some(p) = launch_pulse(&it.key) {
                    if running {
                        fx_launched(&it.key);
                    } else {
                        c.fill_rrect(bx + 3.0, ISL_Y + 2.0, tw - 6.0, 40.0, rr, tc, 0.08 + 0.22 * p);
                        c.stroke_rrect(bx + 3.0, ISL_Y + 2.0, tw - 6.0, 40.0, rr, tc, 0.3 + 0.5 * p, 1.4);
                    }
                }
                if it.active {
                    c.stroke_rrect(bx + 3.0, ISL_Y + 2.0, tw - 6.0, 40.0, rr, tc, 0.85, 1.4);
                }
                let ix = if labels { bx + 12.0 } else { bx + (TILE_W - 26.0) / 2.0 };
                if let Some(ic) = &it.icon {
                    c.icon(ic, ix, ISL_Y + 2.0 + 6.0, 26.0);
                } else {
                    c.text_box(&it.label.chars().next().unwrap_or('?').to_string(), 15.0, true, hex(text()), ix - 4.0, ISL_Y + 2.0, 34.0, 34.0, Align::Center);
                }
                if labels {
                    let t = if running { it.label.clone() } else { it.label.clone() };
                    c.text_box(&t, 11.5, it.active, hex(if running { text() } else { muted() }), bx + 46.0, ISL_Y + 2.0, tw - 58.0, 38.0, Align::Left);
                    if it.windows.len() > 1 {
                        let n = format!("{}", it.windows.len());
                        c.circle(bx + 36.0, ISL_Y + 11.0, 7.0, hex(accent()), 1.0);
                        c.text_box(&n, 9.0, true, hex(on_accent()), bx + 29.0, ISL_Y + 4.0, 14.0, 14.0, Align::Center);
                    }
                }
                if running {
                    let ux = if labels { bx + 25.0 } else { bx + TILE_W / 2.0 };
                    if it.active {
                        c.fill_rrect(ux - 8.0, ISL_Y + ISL_H - 8.0, 16.0, 3.0, 1.5, tc, 1.0);
                    } else {
                        // one dot per open window (up to 3)
                        let n = it.windows.len().min(3) as f32;
                        for k in 0..n as usize {
                            c.fill_rrect(ux - (n * 7.0 - 1.0) / 2.0 + k as f32 * 7.0, ISL_Y + ISL_H - 8.0, 5.0, 3.0, 1.5, tc, 0.8);
                        }
                    }
                }
                full(Act::Item(i), bx, tw, rects);
            }
        }
        id if parts::is_composite(id) => {
            let comp = parts::composite_of(parts::parts(id)[0]).unwrap_or("");
            let p = parts::parts(id);
            let mut px = x;
            for (k, part) in p.iter().enumerate() {
                let pw = item_w(part, 0, false, cx.sys.bat.is_some());
                if parts::is_elem(part) {
                    parts::draw_elem(c, comp, part, px, pw, rects);
                } else {
                    draw_item(c, part, px, pw, cx, rects);
                }
                px += pw;
                if k + 1 < p.len() {
                    px += gap_between(part, p[k + 1]);
                }
            }
        }
        "net.icon" => {
            if hov(Act::Network) {
                hover_icon(c, x, w, None);
            }
            let (px, py) = (x + w / 2.0, ISL_Y + ISL_H / 2.0 - 1.0);
            match cx.net.0 {
                2 => icon_wifi(c, px, py, cx.net.1, true),
                1 => icon_ethernet(c, px, py),
                _ => icon_wifi(c, px, py, 0, false),
            }
            full(Act::Network, x, w, rects);
        }
        "vol.icon" => {
            if hov(Act::Volume) {
                hover_icon(c, x, w, None);
            }
            icon_volume(c, x + w / 2.0, ISL_Y + ISL_H / 2.0, cx.vol.0, cx.vol.1);
            full(Act::Volume, x, w, rects);
        }
        "sys.cpuram" => {
            if hov(Act::Sys) {
                hover_text(c, x, w);
            }
            let (cpu, ram) = (cx.sys.cpu as f64, cx.sys.ram as f64);
            for (i, (lab, v)) in [("CPU", cpu), ("RAM", ram)].iter().enumerate() {
                let ry = ISL_Y + 2.0 + if i == 0 { ROW1 } else { ROW2 };
                c.text_box(lab, 10.5, false, hex(muted()), x, ry, 30.0, ROW_H, Align::Left);
                c.text_box(&format!("{}%", rd(*v)), 11.5, true, hex(pct_color(*v)), x + 28.0, ry, w - 28.0, ROW_H, Align::Right);
            }
            full(Act::Sys, x, w, rects);
        }
        "battery" => {
            if let Some((pct, chg)) = cx.sys.bat {
                if hov(Act::Battery) {
                    hover_text(c, x, w);
                }
                let col = if pct <= 15 && !chg { "#E5484D" } else if chg { "#3DBE7A" } else { text() };
                let (bx, by) = (x + 9.0, ISL_Y + ISL_H / 2.0 - 5.5);
                c.stroke_rrect(bx, by, 22.0, 11.0, 2.8, hex(col), 0.95, 1.5);
                c.fill_rrect(bx + 23.0, by + 3.5, 2.2, 4.0, 1.0, hex(col), 0.95);
                c.fill_rrect(bx + 2.2, by + 2.2, 17.6 * (pct as f32 / 100.0).clamp(0.05, 1.0), 6.6, 1.5, hex(col), 0.95);
                c.text_box(&format!("{}", pct), 11.5, true, hex(text()), bx + 28.0, ISL_Y + 2.0, 24.0, 40.0, Align::Left);
                full(Act::Battery, x, w, rects);
            } else {
                c.text_box("no battery", 10.0, false, hex(muted()), x, ISL_Y, w, ISL_H, Align::Center);
            }
        }
        "clock" => {
            if hov(Act::Clock) {
                hover_text(c, x, w);
            }
            let (tm, date) = clock_text();
            c.text_box(&tm, 14.0, true, hex(text()), x, ISL_Y + 4.0, w, 20.0, Align::Center);
            c.text_box(&date, 10.7, false, hex(muted()), x, ISL_Y + 23.0, w, 17.0, Align::Center);
            full(Act::Clock, x, w, rects);
        }
        "tray" => tray::draw(c, x, cx.hover, EDIT.load(Relaxed), rects),
        id if mods::is_mod(id) => mods::draw(c, id, x, w, cx.hover, rects),
        "sep" => {
            c.line(x + w / 2.0, ISL_Y + 12.0, x + w / 2.0, ISL_Y + ISL_H - 12.0, hex(ov()), 0.22, 1.2);
        }
        _ => {}
    }
}

pub fn draw_bar(sw: f32) -> (Pixmap, Layout, Surf) {
    let fonts = FONTS.get().expect("fonts");
    let mut c = Canvas::new(sw as u32, BAR_H as u32, fonts);
    let edit = EDIT.load(Relaxed);
    let (city, zones, style) = {
        let cf = CFG.lock().unwrap();
        (cf.city.clone(), cf.zones(), cf.style)
    };
    let (alpha, r) = (bg_alpha(), rad());
    let (net, vol, sys) = (*NET.lock().unwrap(), *VOL.lock().unwrap(), *SYS.lock().unwrap());
    let shared = SHARED.lock().unwrap();
    let mut ui = UI.lock().unwrap();
    let items = ui.items.clone();
    let hover = ui.hover;
    let hover_slot = ui.hover_slot;
    let drag = ui.drag.clone();
    ui.rects.clear();
    ui.badges.clear();

    // while dragging from the bar, the lifted item leaves the layout
    let mut vz = zones.clone();
    if let Some(d) = &drag {
        if d.moved {
            if let Some((z, i)) = d.from {
                if (z as usize) < NZ && i < vz[z as usize].len() {
                    vz[z as usize].remove(i);
                }
            }
        }
    }
    let lay = compute_layout(sw, &vz, items.len(), edit, sys.bat.is_some());
    let cx = Ctx { weather: shared.weather.as_ref(), quota: shared.quota.as_ref(), city: &city, net, vol, sys, items: &items, hover };

    let target = match &drag {
        Some(d) if d.moved => {
            let (ox, oy) = unsafe { bar_origin() };
            let (bx, by) = to_bar(ox, oy, d.cx, d.cy);
            drop_target(&lay, bx, by)
        }
        _ => None,
    };

    // surfaces: islands, floating bar or full band
    let mut surf: Surf = [None; NZ];
    match style {
        1 => surf[0] = Some((12.0, ISL_Y, sw - 24.0, ISL_H)),
        2 => surf[0] = Some((0.0, 0.0, sw, BAR_H as f32)),
        _ => {
            for z in 0..NZ {
                let zb = lay.zones[z];
                if zb.vis {
                    surf[z] = Some((zb.x, ISL_Y, zb.w, ISL_H));
                }
            }
        }
    }
    for s in surf.iter().flatten() {
        c.fill_rrect(s.0, s.1, s.2, s.3, if style == 2 { 0.0 } else { r }, hex(island()), alpha);
        if style == 2 {
            c.line(0.0, if at_top() { BAR_H as f32 - 0.5 } else { 0.5 }, sw, if at_top() { BAR_H as f32 - 0.5 } else { 0.5 }, hex(ov()), 0.10, 1.0);
        }
    }
    for z in 0..NZ {
        let zb = lay.zones[z];
        if !zb.vis {
            continue;
        }
        if edit {
            let hot = target.map(|t| t.0 == z).unwrap_or(false);
            c.stroke_rrect(zb.x + 1.5, ISL_Y + 1.5, zb.w - 3.0, ISL_H - 3.0, r.max(3.0), hex(accent()), if hot { 0.95 } else { 0.35 }, if hot { 2.0 } else { 1.2 });
        }
        if edit && !lay.slots.iter().any(|s| s.zone as usize == z) {
            c.text_box("Drop here", 11.0, false, hex(muted()), zb.x, ISL_Y, zb.w, ISL_H, Align::Center);
        }
    }
    // blocks
    for s in lay.slots.iter() {
        draw_item(&mut c, &s.id, s.x, s.w, &cx, &mut ui.rects);
    }
    // customization overlay
    if edit {
        for s in lay.slots.iter() {
            let hov = hover_slot == Some((s.zone, s.idx)) && drag.is_none();
            let (rx, ry, rw, rh) = (s.x - 1.0, ISL_Y + 2.0, s.w + 2.0, ISL_H - 4.0);
            if s.id == "sep" || s.id == "gap" {
                c.fill_rrect(rx, ry, rw, rh, 7.0, hex(ov()), 0.07);
            }
            c.stroke_rrect(rx, ry, rw, rh, 8.0, hex(accent()), if hov { 0.95 } else { 0.40 }, 1.2);
            let (bx, by) = (s.x + s.w - 2.0, ISL_Y + 5.0);
            c.circle(bx, by, 7.5, hex("#E5484D"), 1.0);
            c.text_box("\u{00D7}", 12.0, true, hex("#FFFFFF"), bx - 8.0, by - 8.5, 16.0, 16.0, Align::Center);
            ui.badges.push((Rect4 { x: bx - 8.0, y: by - 8.0, w: 16.0, h: 16.0 }, s.zone, s.idx));
        }
    }
    if let Some((_, _, mx)) = target {
        c.fill_rrect(mx - 1.5, ISL_Y + 6.0, 3.0, ISL_H - 12.0, 1.5, hex(accent()), 1.0);
    }
    {
        let f = FX.lock().unwrap();
        // click ripple
        if let Some((rx, ry, t)) = f.ripple {
            let e = t.elapsed().as_secs_f32() / 0.40;
            if e < 1.0 {
                c.circle(rx, ry, 6.0 + 20.0 * ease(e), hex(ov()), 0.20 * (1.0 - e));
            }
        }
        // item whose panel is open: small accent bar underneath
        if let Some(pa) = f.panel {
            if let Some((r, _)) = ui.rects.iter().find(|(_, a)| *a == pa) {
                let cxm = r.x + r.w / 2.0;
                c.fill_rrect(cxm - 8.0, ISL_Y + ISL_H - 5.0, 16.0, 3.0, 1.5, hex(accent()), 1.0);
            }
        }
    }
    // item lifted during a drag outside customize mode
    if let Some(da) = dragged_act(&ui.items) {
        if let Some((r, _)) = ui.rects.iter().find(|(_, a)| *a == da) {
            let (x0, w0) = if r.w > ICON_W + 4.0 { (r.x + 3.0, r.w - 6.0) } else { (r.x + 1.0, r.w - 2.0) };
            c.fill_rrect(x0, ISL_Y + 4.0, w0, ISL_H - 8.0, 8.0, hex(accent()), 0.16);
            c.stroke_rrect(x0, ISL_Y + 4.0, w0, ISL_H - 8.0, 8.0, hex(accent()), 0.95, 1.6);
        }
    }
    ui.lay = lay.clone();
    (c.pm, lay, surf)
}

// ---------- layered windows ----------
unsafe fn blit(hw: HWND, pm: &Pixmap, x0: i32, w: i32, dx: i32, dy: i32) {
    let h = pm.height() as i32;
    let screen = GetDC(None);
    let mem = CreateCompatibleDC(Some(screen));
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
        ..Default::default()
    };
    let mut bits: *mut c_void = std::ptr::null_mut();
    if let Ok(dib) = CreateDIBSection(Some(mem), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
        let old = SelectObject(mem, dib.into());
        let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
        let full_w = pm.width() as usize;
        let src = pm.data();
        for row in 0..h as usize {
            let s0 = (row * full_w + x0 as usize) * 4;
            let d0 = row * w as usize * 4;
            for k in 0..w as usize {
                let (s, d) = (s0 + k * 4, d0 + k * 4);
                dst[d] = src[s + 2];
                dst[d + 1] = src[s + 1];
                dst[d + 2] = src[s];
                dst[d + 3] = src[s + 3];
            }
        }
        let size = SIZE { cx: w, cy: h };
        let pt = POINT { x: dx, y: dy };
        let from = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let _ = UpdateLayeredWindow(hw, Some(screen), Some(&pt), Some(&size), Some(mem), Some(&from), COLORREF(0), Some(&blend), ULW_ALPHA);
        SelectObject(mem, old);
        let _ = DeleteObject(dib.into());
    }
    let _ = DeleteDC(mem);
    ReleaseDC(None, screen);
}

unsafe fn present_all(pm: &Pixmap, surf: &Surf) {
    let (ox, oy) = bar_origin();
    let hidden = HIDDEN.load(Relaxed);
    let (pw, ph) = (pm.width() as i32, pm.height() as i32);
    for z in 0..NZ {
        let hw = HWND(ISLW[z].load(Relaxed) as *mut c_void);
        if hw.0.is_null() {
            continue;
        }
        let Some((sx, sy, sw_, sh)) = surf[z].filter(|_| !hidden) else {
            if IsWindowVisible(hw).as_bool() {
                let _ = ShowWindow(hw, SW_HIDE);
            }
            continue;
        };
        let x0 = (sx.floor() as i32).clamp(0, pw - 1);
        let y0 = (sy.floor() as i32).clamp(0, ph - 1);
        let w = ((sx + sw_).ceil() as i32).min(pw) - x0;
        let h = ((sy + sh).ceil() as i32).min(ph) - y0;
        if w <= 0 || h <= 0 {
            continue;
        }
        let src = pm.data();
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        for row in 0..h as usize {
            let s0 = ((row + y0 as usize) * pw as usize + x0 as usize) * 4;
            let d0 = row * w as usize * 4;
            for k in 0..w as usize {
                let (s, d) = (s0 + k * 4, d0 + k * 4);
                bgra[d] = src[s + 2];
                bgra[d + 1] = src[s + 1];
                bgra[d + 2] = src[s];
                bgra[d + 3] = src[s + 3];
            }
        }
        ISLBUF.lock().unwrap()[z] = (w, h, bgra);
        let mut rc = RECT::default();
        let _ = GetWindowRect(hw, &mut rc);
        if rc.left != ox + x0 || rc.top != oy + y0 || rc.right - rc.left != w || rc.bottom - rc.top != h {
            let _ = SetWindowPos(hw, None, ox + x0, oy + y0, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
        }
        let _ = InvalidateRect(Some(hw), None, false);
        if !IsWindowVisible(hw).as_bool() {
            let _ = ShowWindow(hw, SW_SHOWNOACTIVATE);
        }
        let _ = UpdateWindow(hw);
    }
}

/// WM_PAINT of a surface window: copies the precomputed image (alpha included).
pub unsafe fn paint_island(hwnd: HWND, z: usize) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = BeginPaint(hwnd, &mut ps);
    {
        let b = ISLBUF.lock().unwrap();
        let (w, h, ref px) = b[z.min(NZ - 1)];
        if !px.is_empty() {
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
                ..Default::default()
            };
            SetDIBitsToDevice(hdc, 0, 0, w as u32, h as u32, 0, 0, 0, h as u32, px.as_ptr() as *const c_void, &bmi, DIB_RGB_COLORS);
        }
    }
    let _ = EndPaint(hwnd, &ps);
}

pub unsafe fn redraw() {
    if hbar().0.is_null() {
        return;
    }
    let t0 = Instant::now();
    let pc = prof::cpu_ms();
    let (pm, _lay, surf) = draw_bar(screen_w());
    prof::add("bar: draw", pc);
    let t1 = Instant::now();
    let pc = prof::cpu_ms();
    present_all(&pm, &surf);
    prof::add("bar: present", pc);
    static PROF: Mutex<(u32, f64, f64)> = Mutex::new((0, 0.0, 0.0));
    if std::env::var("OXITASKBAR_PROF").is_ok() {
        let mut p = PROF.lock().unwrap();
        p.0 += 1;
        p.1 += (t1 - t0).as_secs_f64() * 1000.0;
        p.2 += t1.elapsed().as_secs_f64() * 1000.0;
        if p.0 % 30 == 0 {
            let line = format!("bar: {} draws · draw {:.2} ms · present {:.2} ms (averages)\n", p.0, p.1 / 30.0, p.2 / 30.0);
            let _ = std::fs::OpenOptions::new().create(true).append(true).open("prof.txt").and_then(|mut f| std::io::Write::write_all(&mut f, line.as_bytes()));
            p.1 = 0.0;
            p.2 = 0.0;
        }
    }
}

// ---------- drag ghost ----------
unsafe extern "system" fn ghost_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    DefWindowProcW(h, m, w, l)
}

unsafe fn ghost_update(label: &str, x: i32, y: i32) {
    let mut hw = HWND(GHOST.load(Relaxed) as *mut c_void);
    if hw.0.is_null() {
        let hinst = HINSTANCE(GetModuleHandleW(None).map(|h| h.0).unwrap_or(std::ptr::null_mut()));
        let class = w!("OxiTaskBarGhost");
        let wc = WNDCLASSW { lpfnWndProc: Some(ghost_proc), hInstance: hinst, lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        if let Ok(h) = CreateWindowExW(ex, class, w!("ghost"), WS_POPUP, 0, 0, 10, 10, None, None, Some(hinst), None) {
            hw = h;
            GHOST.store(h.0 as isize, Relaxed);
        } else {
            return;
        }
    }
    let changed = {
        let mut l = GHOST_LABEL.lock().unwrap();
        let ch = *l != label;
        *l = label.to_string();
        ch
    };
    let fonts = FONTS.get().expect("fonts");
    let tw = Canvas::new(1, 1, fonts).measure(label, 12.0, true);
    let (w, h) = ((tw + 30.0).max(80.0).ceil() as i32, 32);
    if changed || !IsWindowVisible(hw).as_bool() {
        let mut c = Canvas::new(w as u32, h as u32, fonts);
        c.fill_rrect(0.5, 0.5, w as f32 - 1.0, h as f32 - 1.0, 12.0, hex(panel()), 0.96);
        c.stroke_rrect(0.5, 0.5, w as f32 - 1.0, h as f32 - 1.0, 12.0, hex(accent()), 0.95, 1.4);
        c.text_box(label, 12.0, true, hex(text()), 0.0, 0.0, w as f32, h as f32, Align::Center);
        blit(hw, &c.pm, 0, w, x + 14, y + 14);
        let _ = ShowWindow(hw, SW_SHOWNOACTIVATE);
    } else {
        let _ = SetWindowPos(hw, Some(HWND_TOPMOST), x + 14, y + 14, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

unsafe fn ghost_hide() {
    let hw = HWND(GHOST.load(Relaxed) as *mut c_void);
    if !hw.0.is_null() {
        let _ = ShowWindow(hw, SW_HIDE);
    }
}

// ---------- customization ----------
/// Drag outside customize mode: (key, start x, moved?).
/// Keys: “pin:<link>” pinned tile, “tray:<icon>” notification icon, “mod:<zone>:<rank>” widget.
static TDRAG: Mutex<Option<(String, f32, bool)>> = Mutex::new(None);

fn dragged_act(items: &[Item]) -> Option<Act> {
    let g = TDRAG.lock().unwrap();
    let (key, _, moved) = g.as_ref()?;
    if !*moved {
        return None;
    }
    if let Some(tk) = key.strip_prefix("tray:") {
        return tray::index_of(tk).map(Act::Tray);
    }
    items.iter().position(|it| it.key == *key).map(Act::Item)
}

unsafe fn tile_drag_move(bx: f32, by: f32) {
    let (key, moved, start) = {
        let mut g = TDRAG.lock().unwrap();
        let Some(d) = g.as_mut() else { return };
        if !d.2 && (bx - d.1).abs() > 10.0 {
            d.2 = true;
            extra::hide_hover();
        }
        (d.0.clone(), d.2, d.1)
    };
    if !moved {
        return;
    }
    let _ = start;
    // a whole widget: hand over to the customization drag and drop
    if let Some(rest) = key.strip_prefix("mod:") {
        let mut it = rest.split(':');
        let (z, i) = (it.next().and_then(|v| v.parse::<u8>().ok()).unwrap_or(0), it.next().and_then(|v| v.parse::<usize>().ok()).unwrap_or(0));
        let id = {
            let cf = CFG.lock().unwrap();
            cf.zone(z as usize).get(i).cloned()
        };
        *TDRAG.lock().unwrap() = None;
        if let Some(id) = id {
            drag_begin(&id, Some((z, i)));
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            drag_move(p.x + 20, p.y);
            drag_move(p.x, p.y);
        }
        return;
    }
    if let Some(tk) = key.strip_prefix("tray:") {
        let Some(Act::Tray(j)) = hit(bx, by) else { return };
        if tray::reorder(tk, j) {
            redraw();
        }
        return;
    }
    let Some(Act::Item(j)) = hit(bx, by) else { return };
    let target = UI.lock().unwrap().items.get(j).map(|it| it.key.clone()).unwrap_or_default();
    if target == key || !target.starts_with("pin:") {
        return;
    }
    {
        let mut c = CFG.lock().unwrap();
        let pins = c.pins.get_or_insert_with(Vec::new);
        let (a, b) = (key.trim_start_matches("pin:"), target.trim_start_matches("pin:"));
        if let (Some(pa), Some(pb)) = (pins.iter().position(|x| x == a), pins.iter().position(|x| x == b)) {
            let v = pins.remove(pa);
            pins.insert(pb, v);
        }
    }
    rebuild_pins();
    refresh_tasks();
    redraw();
}

pub fn is_dragging() -> bool {
    UI.lock().unwrap().drag.is_some()
}

pub unsafe fn drag_begin(id: &str, from: Option<(u8, usize)>) {
    let mut p = POINT::default();
    let _ = GetCursorPos(&mut p);
    UI.lock().unwrap().drag = Some(Drag { id: id.to_string(), from, sx: p.x, sy: p.y, cx: p.x, cy: p.y, moved: false });
}

pub unsafe fn drag_move(x: i32, y: i32) {
    let (label, moved) = {
        let mut ui = UI.lock().unwrap();
        let Some(d) = ui.drag.as_mut() else { return };
        d.cx = x;
        d.cy = y;
        if !d.moved && ((x - d.sx).abs() > 5 || (y - d.sy).abs() > 5) {
            d.moved = true;
        }
        (label_of(&d.id), d.moved)
    };
    if moved {
        ghost_update(label, x, y);
        redraw();
    }
}

pub unsafe fn drag_end() {
    let d = UI.lock().unwrap().drag.take();
    ghost_hide();
    let Some(d) = d else { return };
    if !d.moved {
        if d.from.is_none() {
            add_item(&d.id);
        } else {
            redraw();
        }
        return;
    }
    // gallery card dropped on another screen's bar
    if d.from.is_none() {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        if sbar::drop_new(&d.id, p) {
            return;
        }
        if pop::GAL_SCREEN.load(Relaxed) {
            sbar::add(&d.id);
            return;
        }
    }
    let n = UI.lock().unwrap().items.len();
    let has_bat = SYS.lock().unwrap().bat.is_some();
    let (ox, oy) = bar_origin();
    let sw = screen_w();
    {
        let mut zs = {
            let cf = CFG.lock().unwrap();
            cf.zones()
        };
        if let Some((z, i)) = d.from {
            if (z as usize) < NZ && i < zs[z as usize].len() {
                zs[z as usize].remove(i);
            }
        }
        let lay = compute_layout(sw, &zs, n, true, has_bat);
        let (bx, by) = to_bar(ox, oy, d.cx, d.cy);
        let target = drop_target(&lay, bx, by);
        if target.is_none() && !EDIT.load(Relaxed) {
            redraw();
            return;
        }
        if let Some((z, idx, _)) = target {
            let at = idx.min(zs[z].len());
            zs[z].insert(at, d.id.clone());
            if !EDIT.load(Relaxed) {
                extra::toast(&format!("{} moved", label_of(&d.id)), None);
            }
            let mut cf = CFG.lock().unwrap();
            cf.set_zones(zs.clone());
        }
    }
    save_cfg();
    redraw();
}

pub unsafe fn add_item(id: &str) {
    if pop::GAL_SCREEN.load(Relaxed) {
        sbar::add(id);
        return;
    }
    {
        let mut cf = CFG.lock().unwrap();
        let single = id != "sep" && id != "gap";
        if single && cf.all_items().any(|x| x == id) {
            return;
        }
        match default_zone(id) {
            0 => cf.left.push(id.to_string()),
            1 => cf.center.push(id.to_string()),
            _ => cf.right.insert(0, id.to_string()),
        }
    }
    save_cfg();
    redraw();
}

pub unsafe fn remove_item(z: u8, i: usize) {
    {
        let mut cf = CFG.lock().unwrap();
        let v = zone_mut(&mut cf, z);
        if i < v.len() {
            v.remove(i);
        }
    }
    save_cfg();
    redraw();
}

pub unsafe fn reset_layout() {
    default_layout(&mut CFG.lock().unwrap());
    save_cfg();
    redraw();
}

pub unsafe fn set_edit(on: bool) {
    EDIT.store(on, Relaxed);
    {
        let mut ui = UI.lock().unwrap();
        ui.hover = None;
        ui.hover_slot = None;
        ui.drag = None;
    }
    if on {
        pop::open_toolbar();
    } else {
        pop::close(0);
        pop::close(1);
    }
    redraw();
}

fn hit_slot(bx: f32, by: f32) -> Option<(u8, usize)> {
    let ui = UI.lock().unwrap();
    if by < ISL_Y || by > ISL_Y + ISL_H {
        return None;
    }
    ui.lay.slots.iter().find(|s| bx >= s.x && bx < s.x + s.w).map(|s| (s.zone, s.idx))
}

fn hit_badge(bx: f32, by: f32) -> Option<(u8, usize)> {
    let ui = UI.lock().unwrap();
    ui.badges.iter().find(|(r, _, _)| bx >= r.x && bx < r.x + r.w && by >= r.y && by < r.y + r.h).map(|(_, z, i)| (*z, *i))
}

/// Mouse messages of the island windows.
pub unsafe fn island_msg(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    let (ox, oy) = bar_origin();
    let mut rc = RECT::default();
    let _ = GetWindowRect(hwnd, &mut rc);
    let cxp = (lp.0 & 0xFFFF) as i16 as f32;
    let cyp = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
    let (bx, by) = (cxp + (rc.left - ox) as f32, cyp + (rc.top - oy) as f32);
    let edit = EDIT.load(Relaxed);
    match msg {
        WM_PAINT => {
            paint_island(hwnd, (GetWindowLongPtrW(hwnd, GWLP_USERDATA) - 10).clamp(0, NZ as isize - 1) as usize);
            Some(LRESULT(0))
        }
        WM_ERASEBKGND => Some(LRESULT(1)),
        WM_MOUSEMOVE => {
            let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut tme);
            if is_dragging() {
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                drag_move(p.x, p.y);
                return Some(LRESULT(0));
            }
            if TDRAG.lock().unwrap().is_some() {
                tile_drag_move(bx, by);
                if TDRAG.lock().unwrap().as_ref().map(|d| d.2).unwrap_or(false) {
                    return Some(LRESULT(0));
                }
            }
            let a = hit(bx, by);
            let (changed, act_changed) = {
                let hs = if edit { hit_slot(bx, by) } else { None };
                let mut ui = UI.lock().unwrap();
                let ach = ui.hover != a;
                let ch = ach || ui.hover_slot != hs;
                ui.hover = a;
                ui.hover_slot = hs;
                (ch, ach)
            };
            if changed {
                redraw();
            }
            if act_changed {
                fx_hover(if edit { None } else { a });
            }
            if act_changed && !edit {
                extra::hover_changed(a);
                if let Some(Act::Tray(i)) = a {
                    tray::hover(i);
                }
            }
            Some(LRESULT(0))
        }
        WM_MOUSELEAVE => {
            if !is_dragging() {
                {
                    let mut ui = UI.lock().unwrap();
                    ui.hover = None;
                    ui.hover_slot = None;
                }
                fx_hover(None);
                fx_press(None);
                redraw();
                extra::hover_changed(None);
            }
            Some(LRESULT(0))
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN if { *pop::PLACE.lock().unwrap() = None; false } => Some(LRESULT(0)),
        WM_LBUTTONDOWN => {
            if edit {
                if let Some((z, i)) = hit_badge(bx, by) {
                    remove_item(z, i);
                } else if let Some((z, i)) = hit_slot(bx, by) {
                    let id = {
                        let cf = CFG.lock().unwrap();
                        let v = cf.zone(z as usize);
                        v.get(i).cloned()
                    };
                    if let Some(id) = id {
                        drag_begin(&id, Some((z, i)));
                        let _ = SetCapture(hwnd);
                    }
                }
            } else {
                fx_press(hit(bx, by));
                redraw();
                let key = match hit(bx, by) {
                    Some(Act::Item(i)) => UI.lock().unwrap().items.get(i).map(|it| it.key.clone()).filter(|k| k.starts_with("pin:")),
                    Some(Act::Tray(i)) if i != tray::MORE => tray::key_at(i).map(|k| format!("tray:{}", k)),
                    Some(_) => hit_slot(bx, by).map(|(z, i)| format!("mod:{}:{}", z, i)),
                    None => None,
                };
                if let Some(key) = key {
                    *TDRAG.lock().unwrap() = Some((key, bx, false));
                    let _ = SetCapture(hwnd);
                }
            }
            Some(LRESULT(0))
        }
        WM_LBUTTONUP => {
            let td = TDRAG.lock().unwrap().take();
            if td.is_some() {
                let _ = ReleaseCapture();
            }
            if td.as_ref().map(|d| d.2).unwrap_or(false) {
                fx_press(None);
                save_cfg();
                redraw();
                let k = &td.as_ref().unwrap().0;
                extra::toast(if k.starts_with("tray:") { "Icon order saved" } else { "App order saved" }, hit(bx, by));
            } else if is_dragging() {
                fx_press(None);
                let _ = ReleaseCapture();
                drag_end();
            } else if !edit {
                fx_release(bx, by);
                match hit(bx, by) {
                    Some(a) => {
                        let multi = matches!(a, Act::Item(i) if UI.lock().unwrap().items.get(i).map(|it| it.windows.len() > 1).unwrap_or(false));
                        if !multi {
                            extra::hide_hover();
                        }
                        act_click(a)
                    }
                    None => {}
                }
            }
            Some(LRESULT(0))
        }
        WM_RBUTTONUP => {
            extra::hide_hover();
            if edit {
                bar_menu(None);
            } else {
                match hit(bx, by) {
                    Some(Act::Item(i)) => item_menu(i),
                    Some(Act::Start) => key_combo(&[VK_LWIN, VIRTUAL_KEY(b'X' as u16)]),
                    Some(Act::Tray(i)) => tray::click(i, true),
                    Some(a) => bar_menu(Some(module_id(a))),
                    None => bar_menu(None),
                }
            }
            Some(LRESULT(0))
        }
        WM_MBUTTONUP => {
            if !edit {
                if let Some(a) = hit(bx, by) {
                    extra::hide_hover();
                    act_middle(a);
                }
            }
            Some(LRESULT(0))
        }
        WM_MOUSEWHEEL => {
            if !edit {
                let mut pt = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
                let _ = ScreenToClient(hwnd, &mut pt);
                let (bx2, by2) = (pt.x as f32 + (rc.left - ox) as f32, pt.y as f32);
                let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
                match hit(bx2, by2) {
                    Some(Act::Volume) => {
                        adjust_volume(delta * 0.02);
                        redraw();
                        if extra::PV.lock().unwrap().shown == Some(Act::Volume) {
                            extra::show_hover(Act::Volume);
                        }
                    }
                    Some(Act::Item(i)) => {
                        extra::hide_hover();
                        cycle_item(i, if delta > 0.0 { -1 } else { 1 });
                    }
                    Some(Act::Mod(id)) => mods::wheel(id, delta),
                    _ => {}
                }
            }
            Some(LRESULT(0))
        }
        _ => None,
    }
}
