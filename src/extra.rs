//! Custom context menus, live window previews (DWM thumbnails), tooltips,
//! settings panel (themes, accent, style, effects) and advanced window actions.
use crate::*;
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};

// =====================================================================
//  Menus
// =====================================================================
#[derive(Clone)]
pub struct MItem {
    pub label: String,
    pub id: u32,
    pub kind: u8, // 0 entry, 1 separator, 2 header
    pub check: Option<bool>,
    pub danger: bool,
    pub icon: Option<Arc<Pixmap>>,
    pub glyph: &'static str,
    pub hint: String,
}
impl MItem {
    pub fn new(label: &str, id: u32) -> Self {
        MItem { label: label.to_string(), id, kind: 0, check: None, danger: false, icon: None, glyph: "", hint: String::new() }
    }
    pub fn g(mut self, g: &'static str) -> Self {
        self.glyph = g;
        self
    }
    pub fn chk(mut self, b: bool) -> Self {
        self.check = Some(b);
        self
    }
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    pub fn hint(mut self, h: &str) -> Self {
        self.hint = h.to_string();
        self
    }
    pub fn icon(mut self, i: Option<Arc<Pixmap>>) -> Self {
        self.icon = i;
        self
    }
    pub fn sep() -> Self {
        let mut m = MItem::new("", 0);
        m.kind = 1;
        m
    }
    pub fn header(label: &str) -> Self {
        let mut m = MItem::new(label, 0);
        m.kind = 2;
        m
    }
}

#[derive(Clone)]
pub enum MenuCtx {
    None,
    Bar,
    Item { idx: usize, recent: Vec<String>, wins: Vec<isize>, exe: String, launch: String, pinned: bool, key: String },
    #[allow(dead_code)]
    Tray(usize),
    Win(isize),
    /// another screen's bar (targeted widget, if any)
    Screen(Option<&'static str>),
}
pub static MENU: Mutex<(Vec<MItem>, MenuCtx)> = Mutex::new((Vec::new(), MenuCtx::None));
const MI_H: f32 = 32.0;

pub fn menu_size() -> (i32, i32) {
    let c = Canvas::new(1, 1, FONTS.get().expect("fonts"));
    let m = MENU.lock().unwrap();
    let (mut w, mut h) = (230f32, 12f32);
    for it in m.0.iter() {
        match it.kind {
            1 => h += 9.0,
            2 => {
                h += 28.0;
                w = w.max(c.measure(&it.label, 11.0, true) + 64.0);
            }
            _ => {
                h += MI_H;
                let hw = if it.hint.is_empty() { 0.0 } else { c.measure(&it.hint, 11.0, false) + 24.0 };
                w = w.max(c.measure(&it.label, 12.5, false) + hw + 76.0);
            }
        }
    }
    (w.min(480.0).ceil() as i32, h.ceil() as i32)
}

pub fn draw_menu(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    let m = MENU.lock().unwrap();
    let mut y = 6.0;
    for (i, it) in m.0.iter().enumerate() {
        match it.kind {
            1 => {
                c.line(14.0, y + 4.5, w - 14.0, y + 4.5, hex(ov()), 0.10, 1.0);
                y += 9.0;
            }
            2 => {
                let mut lx = 16.0;
                if let Some(ic) = &it.icon {
                    c.icon(ic, 16.0, y + 7.0, 16.0);
                    lx = 40.0;
                }
                c.text_box(&it.label, 11.0, true, hex(muted()), lx, y + 4.0, w - lx - 14.0, 22.0, Align::Left);
                y += 28.0;
            }
            _ => {
                let hv = hover == Some(PAct::Menu(i));
                if hv {
                    let (col, a) = if it.danger { ("#E5484D", 0.20) } else { (ov(), 0.10) };
                    c.fill_rrect(6.0, y + 1.0, w - 12.0, MI_H - 2.0, 6.0, hex(col), a);
                }
                if it.check == Some(true) {
                    c.text_box("\u{E73E}", 12.0, false, hex(accent()), 12.0, y, 24.0, MI_H, Align::Center);
                } else if let Some(ic) = &it.icon {
                    c.icon(ic, 16.0, y + 8.0, 16.0);
                } else if !it.glyph.is_empty() {
                    c.text_box(it.glyph, 13.0, false, hex(if it.danger { "#E5484D" } else { muted() }), 12.0, y, 24.0, MI_H, Align::Center);
                }
                let hw = if it.hint.is_empty() { 0.0 } else { c.measure(&it.hint, 11.0, false) + 18.0 };
                c.text_box(&it.label, 12.5, false, hex(if it.danger { "#E5484D" } else { text() }), 42.0, y, w - 56.0 - hw, MI_H, Align::Left);
                if hw > 0.0 {
                    c.text_box(&it.hint, 11.0, false, hex(muted()), w - 14.0 - hw, y, hw, MI_H, Align::Right);
                }
                rects.push((Rect4 { x: 6.0, y, w: w - 12.0, h: MI_H }, PAct::Menu(i)));
                y += MI_H;
            }
        }
    }
}

/// Shows a custom menu near the cursor, stuck to the bar.
pub unsafe fn show_menu(items: Vec<MItem>, ctx: MenuCtx) {
    close(2);
    *MENU.lock().unwrap() = (items, ctx);
    let mut p = POINT::default();
    let _ = GetCursorPos(&mut p);
    open_xy(0, Panel::Menu, p.x - 18, None);
}

pub unsafe fn menu_key(slot: usize, vk: u16) {
    let ids: Vec<usize> = MENU.lock().unwrap().0.iter().enumerate().filter(|(_, m)| m.kind == 0).map(|(i, _)| i).collect();
    if ids.is_empty() {
        return;
    }
    let cur = match POPS.lock().unwrap()[slot].hover {
        Some(PAct::Menu(i)) => ids.iter().position(|x| *x == i),
        _ => None,
    };
    let next = if vk == VK_DOWN.0 {
        Some(cur.map(|c| (c + 1) % ids.len()).unwrap_or(0))
    } else if vk == VK_UP.0 {
        Some(cur.map(|c| (c + ids.len() - 1) % ids.len()).unwrap_or(ids.len() - 1))
    } else {
        if vk == VK_RETURN.0 {
            if let Some(c) = cur {
                menu_click(ids[c]);
            }
        }
        None
    };
    if let Some(n) = next {
        POPS.lock().unwrap()[slot].hover = Some(PAct::Menu(ids[n]));
        refresh_open();
    }
}

pub unsafe fn menu_click(i: usize) {
    let (id, ctx) = {
        let m = MENU.lock().unwrap();
        let Some(it) = m.0.get(i) else { return };
        (it.id, m.1.clone())
    };
    // option checkboxes: the menu stays open, updated in place
    if let MenuCtx::Screen(m) = ctx {
        if (700..740).contains(&id) {
            close(0);
            if sbar::menu_action(id, m) {
                // checked box: the menu reopens updated, at the same place
                *pop::PLACE.lock().unwrap() = sbar::last_place();
                show_menu(sbar::menu_items(m), MenuCtx::Screen(m));
            }
            return;
        }
        if parts::action(id).is_some() {
            MENU.lock().unwrap().0 = sbar::menu_items(m);
            pop::refresh_open();
            sbar::render_all();
            return;
        }
    }
    if matches!(ctx, MenuCtx::Bar) {
        if parts::action(id).is_some() {
            let m = *LAST_MODULE.lock().unwrap();
            MENU.lock().unwrap().0 = bar_menu_items(m);
            pop::refresh_open();
            return;
        }
    }
    close(0);
    match ctx {
        MenuCtx::Bar => bar_action(id),
        MenuCtx::Item { idx, recent, wins, exe, launch, pinned, key } => item_action(id, idx, &recent, &wins, &exe, &launch, pinned, &key),
        MenuCtx::Tray(i) => tray::menu_action(i, id),
        MenuCtx::Win(h) => win_action(id, h),
        MenuCtx::Screen(_) => {
            bar_action(id);
            sbar::render_all();
        }
        MenuCtx::None => {}
    }
}

// ---------- bar menu ----------
pub unsafe fn bar_menu_items(module: Option<&'static str>) -> Vec<MItem> {
    let (replace, edit, seconds) = {
        let c = CFG.lock().unwrap();
        (c.replace, EDIT.load(Relaxed), c.seconds)
    };
    let mut v: Vec<MItem> = Vec::new();
    if edit {
        v.push(MItem::header("CUSTOMIZATION"));
        v.push(MItem::new("Finish customizing", 7).g("\u{E73E}"));
        v.push(MItem::new("Add widgets…", 9).g("\u{E710}"));
        let mids = bar::MIDS.load(Relaxed);
        v.push(MItem::new("Bar between left and center", 42).chk(mids & 1 != 0));
        v.push(MItem::new("Bar between center and right", 43).chk(mids & 2 != 0));
        v.push(MItem::new("Reset the layout", 5).g("\u{E72C}"));
        v.push(MItem::sep());
        v.push(MItem::new("Bar settings…", 6).g("\u{E713}"));
        return v;
    }
    if module == Some("power") {
        return mods::menu("power");
    }
    // an element of a composite widget opens its widget's menu; “SHOW” boxes first
    let module = module.map(|m| parts::composite_of(m).filter(|_| !parts::is_composite(m)).unwrap_or(m));
    if let Some(m) = module {
        v.extend(parts::menu_items(m));
        if m == "tray" {
            v.push(MItem::new("Notification area settings", 39).g("\u{E713}"));
            return v;
        }
    }
    if let Some(m) = module.filter(|m| mods::is_mod(m) || *m == "mediapp") {
        if m == "audioout" || m == "mic" {
            v.extend(mods::menu(m));
            return v;
        }
        v.extend(mods::menu(if m == "mediapp" { "media" } else { m }));
    }
    match module {
        Some("weather") => {
            v.push(MItem::header("WEATHER"));
            v.push(MItem::new("Detailed forecast", 21).g("\u{E753}"));
            v.push(MItem::new("Choose the city…", 40).g("\u{E707}"));
            v.push(MItem::new("My location (Windows)", 41).g("\u{E81D}"));
            v.push(MItem::new("Refresh", 1).g("\u{E72C}"));
            v.push(MItem::sep());
        }
        Some("claude") => {
            v.push(MItem::header("CLAUDE"));
            v.push(MItem::new("Quota and cost details", 22).g("\u{E9D2}"));
            v.push(MItem::new("Dashboard", 3).g("\u{E80F}"));
            v.push(MItem::new("Usage on claude.ai", 23).g("\u{E774}"));
            v.push(MItem::new("Refresh", 1).g("\u{E72C}"));
            v.push(MItem::sep());
        }
        Some("volume") => {
            v.extend(mods::menu("audioout"));
            let mute = VOL.lock().unwrap().1;
            v.push(MItem::header("SOUND"));
            v.push(MItem::new("Mute", 24).chk(mute));
            v.push(MItem::new("Volume mixer", 25).g("\u{E767}"));
            v.push(MItem::new("Sound settings", 26).g("\u{E713}"));
            v.push(MItem::new("Audio output (Win+Ctrl+V)", 27).g("\u{E7F5}"));
            v.push(MItem::sep());
        }
        Some("network" | "wifi" | "ethernet" | "traffic") => {
            v.push(MItem::header("NETWORK"));
            v.push(MItem::new("Available networks", 28).g("\u{E701}"));
            v.push(MItem::new("Network & internet settings", 29).g("\u{E713}"));
            v.push(MItem::new("Quick settings (Win+A)", 30).g("\u{E9E9}"));
            v.push(MItem::sep());
        }
        Some("clock") => {
            v.push(MItem::header("CLOCK"));
            v.push(MItem::new("Show seconds", 31).chk(seconds));
            v.push(MItem::new("Calendar", 32).g("\u{E787}"));
            v.push(MItem::new("Notifications (Win+N)", 33).g("\u{E7E7}"));
            v.push(MItem::new("Date and time settings", 34).g("\u{E713}"));
            v.push(MItem::sep());
        }
        Some("sys" | "cpu" | "ram" | "gpu" | "disk") => {
            v.push(MItem::header("SYSTEM"));
            v.push(MItem::new("System monitor", 35).g("\u{E9D9}"));
            v.push(MItem::new("Task Manager", 36).g("\u{E7EF}").hint("Ctrl+Shift+Esc"));
            v.push(MItem::sep());
        }
        _ => {}
    }
    v.push(MItem::new("App launcher", 8).g("\u{E721}").hint("Alt+Space"));
    v.push(MItem::new("Customize widgets…", 7).g("\u{E70F}"));
    v.push(MItem::new("One bar per screen (each screen's apps)", 44).chk(CFG.lock().unwrap().per_mon));
    {
        let mids = bar::MIDS.load(Relaxed);
        v.push(MItem::new("Bar between left and center", 42).chk(mids & 1 != 0));
        v.push(MItem::new("Bar between center and right", 43).chk(mids & 2 != 0));
    }
    v.push(MItem::new("Bar settings…", 6).g("\u{E713}"));
    v.push(MItem::sep());
    v.push(MItem::new("Replace the Windows taskbar", 2).chk(replace));
    v.push(MItem::new("Show desktop", 37).g("\u{E8FC}").hint("Win+D"));
    v.push(MItem::new("Task Manager", 36).g("\u{E7EF}"));
    v.push(MItem::sep());
    v.push(MItem::new("Restart OxiTaskBar", 38).g("\u{E72C}"));
    v.push(MItem::new("Quit OxiTaskBar", 4).g("\u{E8BB}").danger());
    v
}

pub unsafe fn bar_menu(module: Option<&'static str>) {
    *LAST_MODULE.lock().unwrap() = module;
    show_menu(bar_menu_items(module), MenuCtx::Bar);
}
static LAST_MODULE: Mutex<Option<&'static str>> = Mutex::new(None);

unsafe fn panel_for(id: &str) -> Option<(Panel, Act)> {
    Some(match id {
        "weather" => (Panel::Weather, Act::Weather),
        "claude" => (Panel::Claude, Act::Claude),
        "volume" => (Panel::Volume, Act::Volume),
        "network" => (Panel::Network, Act::Network),
        "clock" => (Panel::Calendar, Act::Clock),
        "sys" => (Panel::Sys, Act::Sys),
        _ => return None,
    })
}

unsafe fn bar_action(id: u32) {
    match id {
        40 => geo::open(),
        42 | 43 => toggle_mid(if id == 42 { 1 } else { 2 }),
        44 => {
            let on = !CFG.lock().unwrap().per_mon;
            CFG.lock().unwrap().per_mon = on;
            save_cfg();
            sbar::sync();
            refresh_tasks();
            redraw();
            sbar::render_all();
            toast(if on { "Each screen has its own bar, with its own apps" } else { "A single bar, with all the apps" }, None);
        }
        41 => geo::locate_windows(),
        1 => trigger_refresh(),
        2 => {
            let r = !CFG.lock().unwrap().replace;
            CFG.lock().unwrap().replace = r;
            save_cfg();
            apply_mode();
        }
        3 => open_url(DASH_URL),
        4 => {
            shutdown();
            PostQuitMessage(0);
        }
        5 => reset_layout(),
        6 => open_settings(),
        7 => set_edit(!EDIT.load(Relaxed)),
        8 => launcher::open(),
        9 => {
            set_edit(true);
            pop::do_action_pub(PAct::Gallery);
        }
        21 | 22 | 25 | 28 | 32 | 35 => {
            let m = match id {
                21 => "weather",
                22 => "claude",
                25 => "volume",
                28 => "network",
                32 => "clock",
                _ => "sys",
            };
            if let Some((p, a)) = panel_for(m) {
                pop::toggle_panel(p, a);
            }
        }
        23 => open_url("https://claude.ai/settings/usage"),
        24 => toggle_mute(),
        26 => open_url("ms-settings:sound"),
        27 => key_combo(&[VK_LWIN, VK_CONTROL, VIRTUAL_KEY(b'V' as u16)]),
        29 => open_url("ms-settings:network"),
        30 => key_combo(&[VK_LWIN, VIRTUAL_KEY(b'A' as u16)]),
        31 => {
            let s = !CFG.lock().unwrap().seconds;
            CFG.lock().unwrap().seconds = s;
            save_cfg();
            redraw();
        }
        33 => key_combo(&[VK_LWIN, VIRTUAL_KEY(b'N' as u16)]),
        34 => open_url("ms-settings:dateandtime"),
        36 => key_combo(&[VK_CONTROL, VK_SHIFT, VK_ESCAPE]),
        37 => key_combo(&[VK_LWIN, VIRTUAL_KEY(b'D' as u16)]),
        200..=299 => mods::menu_action(id),
        600..=699 => more::menu_action(id),
        39 => open_url("ms-settings:taskbar"),
        38 => {
            if let Ok(exe) = std::env::current_exe() {
                shutdown();
                let _ = std::process::Command::new("cmd").args(["/c", "timeout", "/t", "1", "&&", "start", "", &exe.to_string_lossy(), "--replace"]).creation_flags(0x0800_0000).spawn();
                PostQuitMessage(0);
            }
        }
        _ => {}
    }
}

// ---------- menu of a bar app ----------
const PKEY_APPID: windows::Win32::Foundation::PROPERTYKEY = windows::Win32::Foundation::PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3), pid: 5 };

unsafe fn prop_string(ps: &IPropertyStore) -> Option<String> {
    let v = ps.GetValue(&PKEY_APPID).ok()?;
    let p = PropVariantToStringAlloc(&v).ok()?;
    let s = p.to_string().ok();
    CoTaskMemFree(Some(p.0 as *const c_void));
    s.filter(|s| !s.is_empty())
}

/// App id (AppUserModelID): explicit if the window/shortcut declares one,
/// otherwise the implicit id Windows derives from the executable path.
unsafe fn app_id(wins: &[isize], lnk: &str, exe: &str) -> Option<String> {
    for h in wins {
        if let Ok(ps) = SHGetPropertyStoreForWindow::<IPropertyStore>(HWND(*h as *mut c_void)) {
            if let Some(s) = prop_string(&ps) {
                return Some(s);
            }
        }
    }
    if lnk.to_lowercase().ends_with(".lnk") {
        if let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) {
            if let Ok(pf) = link.cast::<IPersistFile>() {
                let p = wide(lnk);
                if pf.Load(PCWSTR(p.as_ptr()), STGM_READ).is_ok() {
                    if let Ok(ps) = link.cast::<IPropertyStore>() {
                        if let Some(s) = prop_string(&ps) {
                            return Some(s);
                        }
                    }
                }
            }
        }
    }
    if exe.is_empty() {
        return None;
    }
    let low = exe.to_lowercase();
    let env = |k: &str| std::env::var(k).unwrap_or_default().to_lowercase();
    let known = [
        (env("SystemRoot") + "\\system32", "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}"),
        (env("ProgramFiles(x86)"), "{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}"),
        (env("ProgramFiles"), "{6D809377-6AF0-444B-8957-A3773F02200E}"),
        (env("SystemRoot"), "{F38BF404-1D43-42F2-9305-67DE0B28FC23}"),
    ];
    for (dir, g) in known.iter() {
        if !dir.is_empty() && low.starts_with(&(dir.clone() + "\\")) {
            return Some(format!("{}{}", g, &exe[dir.len()..]));
        }
    }
    Some(exe.to_string())
}

/// Recent files of an app (Windows jump lists).
unsafe fn recent_docs(appid: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Ok(adl) = CoCreateInstance::<_, IApplicationDocumentLists>(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER) else { return out };
    let a = wide(appid);
    if adl.SetAppID(PCWSTR(a.as_ptr())).is_err() {
        return out;
    }
    for kind in [ADLT_RECENT, ADLT_FREQUENT] {
        if let Ok(arr) = adl.GetList::<IObjectArray>(kind, 8) {
            let n = arr.GetCount().unwrap_or(0);
            for i in 0..n {
                let Ok(si) = arr.GetAt::<IShellItem>(i) else { continue };
                let name = si.GetDisplayName(SIGDN_NORMALDISPLAY).ok().map(|p| {
                    let s = p.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(p.0 as *const c_void));
                    s
                });
                let path = si.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).ok().map(|p| {
                    let s = p.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(p.0 as *const c_void));
                    s
                });
                if let (Some(n), Some(p)) = (name, path) {
                    if !out.iter().any(|(_, q): &(String, String)| *q == p) {
                        out.push((n, p));
                    }
                }
            }
        }
        if !out.is_empty() {
            break;
        }
    }
    out.truncate(7);
    out
}

fn exstyle(h: isize) -> u32 {
    unsafe { GetWindowLongPtrW(HWND(h as *mut c_void), GWL_EXSTYLE) as u32 }
}

fn win_alpha(h: isize) -> u8 {
    unsafe {
        if exstyle(h) & WS_EX_LAYERED.0 == 0 {
            return 255;
        }
        let mut a = 255u8;
        let mut fl = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
        let _ = GetLayeredWindowAttributes(HWND(h as *mut c_void), None, Some(&mut a), Some(&mut fl));
        if fl.0 & LWA_ALPHA.0 != 0 { a } else { 255 }
    }
}

pub unsafe fn item_menu(i: usize) {
    let (it, pin) = {
        let ui = UI.lock().unwrap();
        let Some(it) = ui.items.get(i).cloned() else { return };
        let pin = it.pin.and_then(|p| ui.pins.get(p)).map(|p| (p.path.clone(), p.exe.clone(), p.name.clone()));
        (it, pin)
    };
    let exe = match &pin {
        Some((_, e, _)) if !e.is_empty() => e.clone(),
        _ => it.windows.first().map(|h| exe_of(HWND(*h as *mut c_void))).unwrap_or_else(|| it.key.split('#').next().unwrap_or("").to_string()),
    };
    let launch = pin.as_ref().map(|p| p.0.clone()).unwrap_or_else(|| exe.clone());
    let name = pin.as_ref().map(|p| p.2.clone()).or_else(|| friendly_name(&exe)).unwrap_or_else(|| {
        std::path::Path::new(&exe).file_stem().map(|s| {
            let s = s.to_string_lossy().to_string();
            let mut c = s.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }).unwrap_or_else(|| it.label.clone())
    });
    let appid = app_id(&it.windows, &launch, &exe);
    let recent = appid.map(|a| recent_docs(&a)).unwrap_or_default();
    let mut v: Vec<MItem> = vec![MItem::header(&name.to_uppercase()).icon(it.icon.clone())];
    if !recent.is_empty() {
        for (k, (n, _)) in recent.iter().enumerate() {
            v.push(MItem::new(n, 100 + k as u32).g("\u{E8A5}"));
        }
        v.push(MItem::sep());
    }
    v.push(MItem::new("New window", 1).g("\u{E8A7}").hint("Middle click"));
    v.push(MItem::new("Run as administrator", 2).g("\u{E7EF}"));
    v.push(MItem::new("Open file location", 3).g("\u{E838}"));
    if let Some(&h) = it.windows.first() {
        let hw = HWND(h as *mut c_void);
        v.push(MItem::header("WINDOW"));
        if IsIconic(hw).as_bool() || IsZoomed(hw).as_bool() {
            v.push(MItem::new("Restore", 10).g("\u{E923}"));
        } else {
            v.push(MItem::new("Minimize", 11).g("\u{E921}"));
        }
        if !IsZoomed(hw).as_bool() {
            v.push(MItem::new("Maximize", 12).g("\u{E922}"));
        }
        v.push(MItem::new("Always on top", 13).chk(exstyle(h) & WS_EX_TOPMOST.0 != 0));
        v.push(MItem::new("Translucent window", 14).chk(win_alpha(h) < 255));
        v.push(MItem::new("Center on screen", 15).g("\u{E8A9}"));
    }
    v.push(MItem::sep());
    if pin.is_some() {
        v.push(MItem::new("Unpin from the bar", 20).g("\u{E77A}"));
        v.push(MItem::new("Move left", 21).g("\u{E72B}"));
        v.push(MItem::new("Move right", 22).g("\u{E72A}"));
    } else {
        v.push(MItem::new("Pin to the bar", 20).g("\u{E840}"));
    }
    if !it.windows.is_empty() {
        v.push(MItem::sep());
        let n = it.windows.len();
        v.push(MItem::new(&if n > 1 { format!("Close the {} windows", n) } else { "Close window".to_string() }, 30).g("\u{E8BB}"));
        v.push(MItem::new("Force the program to quit", 31).g("\u{E7BA}").danger());
    }
    let ctx = MenuCtx::Item { idx: i, recent: recent.into_iter().map(|r| r.1).collect(), wins: it.windows.clone(), exe, launch, pinned: pin.is_some(), key: it.key.clone() };
    show_menu(v, ctx);
}

/// Menu of a given window (right click on a preview).
pub unsafe fn win_menu(h: isize) {
    let hw = HWND(h as *mut c_void);
    let mut v = vec![];
    if IsIconic(hw).as_bool() || IsZoomed(hw).as_bool() {
        v.push(MItem::new("Restore", 10).g("\u{E923}"));
    } else {
        v.push(MItem::new("Minimize", 11).g("\u{E921}"));
    }
    if !IsZoomed(hw).as_bool() {
        v.push(MItem::new("Maximize", 12).g("\u{E922}"));
    }
    v.push(MItem::new("Always on top", 13).chk(exstyle(h) & WS_EX_TOPMOST.0 != 0));
    v.push(MItem::new("Translucent window", 14).chk(win_alpha(h) < 255));
    v.push(MItem::new("Center on screen", 15).g("\u{E8A9}"));
    v.push(MItem::sep());
    v.push(MItem::new("Close window", 30).g("\u{E8BB}"));
    v.push(MItem::new("Force the program to quit", 31).g("\u{E7BA}").danger());
    show_menu(v, MenuCtx::Win(h));
}

pub unsafe fn launch(path: &str, admin: bool) {
    let p = wide(path);
    let verb = if admin { w!("runas") } else { w!("open") };
    ShellExecuteW(None, verb, PCWSTR(p.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
}

unsafe fn kill_pid_of(h: isize) {
    let mut pid = 0u32;
    GetWindowThreadProcessId(HWND(h as *mut c_void), Some(&mut pid));
    if let Ok(ph) = OpenProcess(PROCESS_TERMINATE, false, pid) {
        let _ = TerminateProcess(ph, 1);
        let _ = CloseHandle(ph);
    }
}

pub unsafe fn win_action(id: u32, h: isize) {
    let hw = HWND(h as *mut c_void);
    match id {
        10 => {
            let _ = ShowWindow(hw, SW_RESTORE);
            let _ = SetForegroundWindow(hw);
        }
        11 => {
            let _ = ShowWindow(hw, SW_MINIMIZE);
        }
        12 => {
            let _ = ShowWindow(hw, SW_MAXIMIZE);
            let _ = SetForegroundWindow(hw);
        }
        13 => {
            let top = exstyle(h) & WS_EX_TOPMOST.0 != 0;
            let _ = SetWindowPos(hw, Some(if top { HWND_NOTOPMOST } else { HWND_TOPMOST }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        14 => {
            if win_alpha(h) < 255 {
                let _ = SetLayeredWindowAttributes(hw, COLORREF(0), 255, LWA_ALPHA);
                SetWindowLongPtrW(hw, GWL_EXSTYLE, (exstyle(h) & !WS_EX_LAYERED.0) as isize);
            } else {
                SetWindowLongPtrW(hw, GWL_EXSTYLE, (exstyle(h) | WS_EX_LAYERED.0) as isize);
                let _ = SetLayeredWindowAttributes(hw, COLORREF(0), 205, LWA_ALPHA);
            }
        }
        15 => {
            let mut rc = RECT::default();
            let _ = GetWindowRect(hw, &mut rc);
            let m = monitor();
            let (w, hh) = (rc.right - rc.left, rc.bottom - rc.top);
            if IsZoomed(hw).as_bool() {
                let _ = ShowWindow(hw, SW_RESTORE);
            }
            let _ = SetWindowPos(hw, None, m.left + (m.right - m.left - w) / 2, m.top + (m.bottom - m.top - BAR_H - hh) / 2, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
        }
        30 => {
            let _ = PostMessageW(Some(hw), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        31 => kill_pid_of(h),
        _ => {}
    }
}

unsafe fn item_action(id: u32, idx: usize, recent: &[String], wins: &[isize], exe: &str, launch_path: &str, pinned: bool, key: &str) {
    match id {
        100..=120 => {
            if let Some(p) = recent.get((id - 100) as usize) {
                open_url(p);
            }
        }
        1 => launch(launch_path, false),
        2 => launch(if exe.is_empty() { launch_path } else { exe }, true),
        3 => {
            let target = if exe.is_empty() { launch_path } else { exe };
            let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", target)).spawn();
        }
        10..=15 => {
            for h in wins.iter().take(if id == 13 || id == 14 { usize::MAX } else { 1 }) {
                win_action(id, *h);
            }
        }
        20 => {
            {
                let mut c = CFG.lock().unwrap();
                let pins = c.pins.get_or_insert_with(Vec::new);
                if pinned {
                    let path = key.trim_start_matches("pin:").to_string();
                    pins.retain(|x| *x != path);
                } else if !exe.is_empty() && !pins.iter().any(|p| p.eq_ignore_ascii_case(exe)) {
                    pins.push(exe.to_string());
                }
            }
            save_cfg();
            rebuild_pins();
            refresh_tasks();
            redraw();
        }
        21 | 22 => {
            {
                let mut c = CFG.lock().unwrap();
                let pins = c.pins.get_or_insert_with(Vec::new);
                let path = key.trim_start_matches("pin:").to_string();
                if let Some(p) = pins.iter().position(|x| *x == path) {
                    let q = if id == 21 { p.saturating_sub(1) } else { (p + 1).min(pins.len() - 1) };
                    pins.swap(p, q);
                }
            }
            save_cfg();
            rebuild_pins();
            refresh_tasks();
            redraw();
        }
        30 => {
            for h in wins {
                let _ = PostMessageW(Some(HWND(*h as *mut c_void)), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        31 => {
            if let Some(h) = wins.first() {
                kill_pid_of(*h);
            }
        }
        _ => {}
    }
    let _ = idx;
}

// =====================================================================
//  Window previews and tooltips (floating window #2)
// =====================================================================
pub struct PrevState {
    pub item: Option<usize>,
    pub wins: Vec<isize>,
    pub thumbs: Vec<isize>,
    pub tip: String,
    pub pending: Option<Act>,
    pub shown: Option<Act>,
}
pub static PV: Mutex<PrevState> = Mutex::new(PrevState { item: None, wins: Vec::new(), thumbs: Vec::new(), tip: String::new(), pending: None, shown: None });
const CARD_W: f32 = 248.0;
const CARD_H: f32 = 186.0;

pub fn preview_size() -> (i32, i32) {
    let n = PV.lock().unwrap().wins.len().clamp(1, 7) as f32;
    ((n * (CARD_W + 8.0) + 8.0) as i32, (CARD_H + 16.0) as i32)
}

pub fn tip_size() -> (i32, i32) {
    let c = Canvas::new(1, 1, FONTS.get().expect("fonts"));
    let t = PV.lock().unwrap().tip.clone();
    let lines: Vec<&str> = t.lines().collect();
    let w = lines.iter().enumerate().map(|(i, l)| c.measure(l, if i == 0 { 12.0 } else { 11.0 }, i == 0)).fold(60.0, f32::max);
    ((w + 32.0).min(520.0).ceil() as i32, (14 + lines.len().max(1) as i32 * 18) as i32)
}

pub fn draw_tip(c: &mut Canvas, w: f32, h: f32) {
    frame(c, w, h);
    let t = PV.lock().unwrap().tip.clone();
    for (i, l) in t.lines().enumerate() {
        c.text_box(l, if i == 0 { 12.0 } else { 11.0 }, i == 0, hex(if i == 0 { text() } else { muted() }), 13.0, 7.0 + i as f32 * 18.0, w - 26.0, 18.0, Align::Left);
    }
    let _ = h;
}

fn card_rect(k: usize) -> (f32, f32, f32, f32) {
    (8.0 + k as f32 * (CARD_W + 8.0), 8.0, CARD_W, CARD_H)
}

pub fn draw_preview(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    let (wins, item) = {
        let p = PV.lock().unwrap();
        (p.wins.clone(), p.item)
    };
    let icon = item.and_then(|i| UI.lock().unwrap().items.get(i).and_then(|it| it.icon.clone()));
    let fg = unsafe { GetForegroundWindow().0 as isize };
    for (k, h0) in wins.iter().take(7).enumerate() {
        let (x, y, cw, ch) = card_rect(k);
        let hv = hover == Some(PAct::PrevWin(k)) || hover == Some(PAct::PrevClose(k));
        let tc = icon.as_ref().map(|p| bar::tint(p)).unwrap_or_else(|| hex(accent()));
        c.fill_rrect(x, y, cw, ch, 8.0, hex(ov()), if hv { 0.08 } else { 0.05 });
        if hv {
            c.fill_rrect(x, y, cw, ch, 8.0, tc, 0.16);
        }
        if *h0 == fg || hv {
            c.stroke_rrect(x, y, cw, ch, 8.0, tc, if *h0 == fg { 0.9 } else { 0.5 }, 1.5);
        }
        if let Some(ic) = &icon {
            c.icon(ic, x + 10.0, y + 9.0, 16.0);
        }
        let mut t = [0u16; 256];
        let n = unsafe { GetWindowTextW(HWND(*h0 as *mut c_void), &mut t) } as usize;
        let title = String::from_utf16_lossy(&t[..n]);
        c.text_box(&title, 11.5, true, hex(text()), x + 32.0, y + 5.0, cw - 66.0, 24.0, Align::Left);
        let chv = hover == Some(PAct::PrevClose(k));
        if chv {
            c.fill_rrect(x + cw - 30.0, y + 5.0, 24.0, 24.0, 6.0, hex("#E5484D"), 0.9);
        }
        c.text_box("\u{E8BB}", 10.0, false, hex(if chv { "#FFFFFF" } else { muted() }), x + cw - 30.0, y + 5.0, 24.0, 24.0, Align::Center);
        rects.push((Rect4 { x, y, w: cw, h: ch }, PAct::PrevWin(k)));
        rects.push((Rect4 { x: x + cw - 30.0, y: y + 5.0, w: 24.0, h: 24.0 }, PAct::PrevClose(k)));
        if unsafe { IsIconic(HWND(*h0 as *mut c_void)).as_bool() } {
            if let Some(ic) = &icon {
                c.icon(ic, x + cw / 2.0 - 24.0, y + 66.0, 48.0);
            }
            c.text_box("Minimized window", 10.7, false, hex(muted()), x, y + 122.0, cw, 18.0, Align::Center);
        }
    }
    let _ = h;
}

/// Thumbnail area in a card (preview window coordinates).
fn thumb_box(k: usize) -> RECT {
    let (x, y, w, h) = card_rect(k);
    RECT { left: (x + 8.0) as i32, top: (y + 34.0) as i32, right: (x + w - 8.0) as i32, bottom: (y + h - 8.0) as i32 }
}

pub unsafe fn register_thumbs() {
    clear_thumbs();
    let hp = POPS.lock().unwrap()[2].hwnd;
    if hp == 0 {
        return;
    }
    let wins = PV.lock().unwrap().wins.clone();
    let mut ids = Vec::new();
    for (k, h) in wins.iter().take(7).enumerate() {
        let hw = HWND(*h as *mut c_void);
        if IsIconic(hw).as_bool() {
            continue;
        }
        let Ok(id) = DwmRegisterThumbnail(HWND(hp as *mut c_void), hw) else { continue };
        let b = thumb_box(k);
        let (bw, bh) = ((b.right - b.left) as f32, (b.bottom - b.top) as f32);
        let src = DwmQueryThumbnailSourceSize(id).unwrap_or(SIZE { cx: 16, cy: 9 });
        let s = (bw / src.cx.max(1) as f32).min(bh / src.cy.max(1) as f32);
        let (dw, dh) = (src.cx as f32 * s, src.cy as f32 * s);
        let dx = b.left + ((bw - dw) / 2.0) as i32;
        let dy = b.top + ((bh - dh) / 2.0) as i32;
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: RECT { left: dx, top: dy, right: dx + dw as i32, bottom: dy + dh as i32 },
            rcSource: RECT::default(),
            opacity: 255,
            fVisible: TRUE,
            fSourceClientAreaOnly: FALSE,
        };
        let _ = DwmUpdateThumbnailProperties(id, &props);
        ids.push(id);
    }
    PV.lock().unwrap().thumbs = ids;
}

pub unsafe fn clear_thumbs() {
    let ids = std::mem::take(&mut PV.lock().unwrap().thumbs);
    for id in ids {
        let _ = DwmUnregisterThumbnail(id);
    }
}

fn act_center(a: Act) -> Option<i32> {
    let ox = unsafe { bar_origin().0 };
    UI.lock().unwrap().rects.iter().find(|(_, x)| *x == a).map(|(r, _)| ox + (r.x + r.w / 2.0) as i32)
}

fn module_tip(a: Act) -> Option<String> {
    let s = match a {
        Act::Start => "Start\nRight click: advanced menu (Win+X)".to_string(),
        Act::Weather => {
            let w = SHARED.lock().unwrap().weather.clone();
            match w {
                Some(w) => format!("{} · {}°\nClick for the detailed forecast", wx_desc(w.code), rd(w.t)),
                None => "Weather\nClick for the forecast".to_string(),
            }
        }
        Act::Claude => "Claude quotas\nClick for costs, models and sessions".to_string(),
        Act::Network => {
            let n = NETNAME.lock().unwrap().clone();
            let (k, s) = *NET.lock().unwrap();
            match k {
                2 => format!("Wi-Fi · {}\nSignal {} % · click for networks", n, s),
                1 => "Ethernet connected\nClick for details".to_string(),
                _ => "No connection".to_string(),
            }
        }
        Act::Volume => {
            let (v, m) = *VOL.lock().unwrap();
            format!("Volume {} %{}\nWheel to adjust · middle click: mute", rd((v * 100.0) as f64), if m { " (muted)" } else { "" })
        }
        Act::Sys => {
            let s = *SYS.lock().unwrap();
            format!("Processor {} % · Memory {} %\nClick for the system monitor", rd(s.cpu as f64), rd(s.ram as f64))
        }
        Act::Battery => "Battery\nClick for battery saver".to_string(),
        Act::Clock => {
            let t = unsafe { GetLocalTime() };
            format!("{}, {} {}, {}\nClick for the calendar", ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"][t.wDayOfWeek as usize % 7], month_name(t.wMonth as i64), t.wDay, t.wYear)
        }
        Act::Tray(i) => return tray::tip(i),
        Act::Mod(id) => return mods::tip(id),
        Act::Item(_) => return None,
    };
    Some(s)
}

/// Shows the preview (apps) or the tooltip (other modules) of a hovered item.
pub unsafe fn show_hover(a: Act) {
    if EDIT.load(Relaxed) || POPS.lock().unwrap()[0].panel.is_some_and(|p| p != Panel::Toolbar) {
        return;
    }
    let Some(cx) = act_center(a) else { return };
    let previews = CFG.lock().unwrap().previews;
    if let Act::Item(i) = a {
        let (wins, label) = {
            let ui = UI.lock().unwrap();
            let Some(it) = ui.items.get(i) else { return };
            let name = it.pin.and_then(|p| ui.pins.get(p)).map(|p| p.name.clone()).unwrap_or_else(|| it.label.clone());
            (it.windows.clone(), name)
        };
        if !wins.is_empty() && previews {
            {
                let mut p = PV.lock().unwrap();
                p.item = Some(i);
                p.wins = wins;
                p.shown = Some(a);
            }
            open(2, Panel::Preview, cx, None);
            return;
        }
        PV.lock().unwrap().tip = if wins.is_empty() { format!("{}\nClick to launch · right click: options", label) } else { label };
    } else {
        let Some(t) = module_tip(a) else { return };
        PV.lock().unwrap().tip = t;
    }
    PV.lock().unwrap().shown = Some(a);
    clear_thumbs();
    open(2, Panel::Tip, cx, None);
}

/// Small visual confirmation (1.8 s) near an item or the cursor.
pub unsafe fn toast(t: &str, a: Option<Act>) {
    let cx = a.and_then(act_center).unwrap_or_else(|| {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        p.x
    });
    {
        let mut p = PV.lock().unwrap();
        p.tip = t.to_string();
        p.pending = None;
        p.shown = a;
    }
    let _ = KillTimer(Some(hbar()), T_HOVER);
    if POPS.lock().unwrap()[2].panel.is_some() {
        close(2);
    }
    open(2, Panel::Tip, cx, None);
    let _ = SetTimer(Some(hbar()), T_TOAST, 1800, None);
}

pub unsafe fn hide_hover() {
    {
        let mut p = PV.lock().unwrap();
        p.shown = None;
        p.pending = None;
    }
    let _ = KillTimer(Some(hbar()), T_HOVER);
    if POPS.lock().unwrap()[2].panel.is_some() {
        close(2);
    }
}

/// The bar hover changed.
pub unsafe fn hover_changed(a: Option<Act>) {
    let shown = PV.lock().unwrap().shown;
    match a {
        None => {
            SetTimer(Some(hbar()), T_UNHOVER, 300, None);
        }
        Some(a) => {
            let _ = KillTimer(Some(hbar()), T_UNHOVER);
            if shown.is_some() {
                if shown != Some(a) {
                    show_hover(a);
                }
            } else {
                PV.lock().unwrap().pending = Some(a);
                let delay = if matches!(a, Act::Item(_)) { 380 } else { 650 };
                SetTimer(Some(hbar()), T_HOVER, delay, None);
            }
        }
    }
}

pub unsafe fn hover_fire() {
    let _ = KillTimer(Some(hbar()), T_HOVER);
    let pend = PV.lock().unwrap().pending.take();
    let cur = UI.lock().unwrap().hover;
    if let Some(p) = pend {
        if Some(p) == cur && !is_dragging() {
            show_hover(p);
        }
    }
}

pub unsafe fn unhover_fire() {
    let _ = KillTimer(Some(hbar()), T_UNHOVER);
    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let under = WindowFromPoint(pt).0 as isize;
    let prev = POPS.lock().unwrap()[2].hwnd;
    if under != 0 && under == prev && POPS.lock().unwrap()[2].panel == Some(Panel::Preview) {
        return;
    }
    let (cur, shown) = (UI.lock().unwrap().hover, PV.lock().unwrap().shown);
    if cur.is_some() && cur == shown {
        return;
    }
    hide_hover();
}

pub unsafe fn prev_activate(k: usize) {
    let h = PV.lock().unwrap().wins.get(k).copied();
    hide_hover();
    if let Some(h) = h {
        activate(h);
    }
}

pub unsafe fn prev_close(k: usize) {
    let h = PV.lock().unwrap().wins.get(k).copied();
    if let Some(h) = h {
        let _ = PostMessageW(Some(HWND(h as *mut c_void)), WM_CLOSE, WPARAM(0), LPARAM(0));
        let left: Vec<isize> = PV.lock().unwrap().wins.iter().copied().filter(|x| *x != h).collect();
        if left.is_empty() {
            hide_hover();
        } else {
            let a = PV.lock().unwrap().shown;
            PV.lock().unwrap().wins = left;
            if let Some(cx) = a.and_then(act_center) {
                open(2, Panel::Preview, cx, None);
            }
        }
    }
}

// =====================================================================
//  Settings
// =====================================================================
pub const SETTINGS_SIZE: (i32, i32) = (620, 760);

fn seg(c: &mut Canvas, rects: &mut Vec<(Rect4, PAct)>, x: f32, y: f32, w: f32, labels: &[&str], sel: usize, act: impl Fn(usize) -> PAct, hover: Option<PAct>) {
    let n = labels.len();
    let sw = w / n as f32;
    c.fill_rrect(x, y, w, 34.0, 9.0, hex(ov()), 0.06);
    for (i, l) in labels.iter().enumerate() {
        let sx = x + i as f32 * sw;
        let a = act(i);
        if i == sel {
            c.fill_rrect(sx + 3.0, y + 3.0, sw - 6.0, 28.0, 7.0, hex(accent()), 0.92);
        } else if hover == Some(a) {
            c.fill_rrect(sx + 3.0, y + 3.0, sw - 6.0, 28.0, 7.0, hex(ov()), 0.08);
        }
        c.text_box(l, 12.0, true, hex(if i == sel { on_accent() } else { muted() }), sx, y, sw, 34.0, Align::Center);
        rects.push((Rect4 { x: sx, y, w: sw, h: 34.0 }, a));
    }
}

fn switch(c: &mut Canvas, rects: &mut Vec<(Rect4, PAct)>, x: f32, y: f32, w: f32, label: &str, on: bool, key: &'static str, hover: Option<PAct>) {
    let a = PAct::Toggle(key);
    if hover == Some(a) {
        c.fill_rrect(x - 8.0, y, w + 16.0, 34.0, 8.0, hex(ov()), 0.06);
    }
    c.text_box(label, 12.5, false, hex(text()), x, y, w - 56.0, 34.0, Align::Left);
    let (sx, sy) = (x + w - 42.0, y + 7.0);
    if on {
        c.fill_rrect(sx, sy, 40.0, 20.0, 10.0, hex(accent()), 1.0);
        c.circle(sx + 30.0, sy + 10.0, 6.5, hex(on_accent()), 1.0);
    } else {
        c.stroke_rrect(sx, sy, 40.0, 20.0, 10.0, hex(muted()), 0.9, 1.3);
        c.circle(sx + 10.0, sy + 10.0, 5.0, hex(muted()), 1.0);
    }
    rects.push((Rect4 { x: x - 8.0, y, w: w + 16.0, h: 34.0 }, a));
}

pub fn draw_settings(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    let (theme, acc, style, corners, opacity, blur, replace, top, seconds, labels, previews, hotkey) = {
        let k = CFG.lock().unwrap();
        (k.theme, k.accent, k.style, k.corners, k.opacity, k.blur, k.replace, k.top, k.seconds, k.labels, k.previews, k.hotkey)
    };
    c.text_box("\u{E771}", 18.0, false, hex(accent()), 20.0, 14.0, 26.0, 30.0, Align::Center);
    c.text_box("Bar settings", 17.0, true, hex(text()), 52.0, 14.0, 300.0, 30.0, Align::Left);
    c.text_box("Everything applies immediately", 11.0, false, hex(muted()), w - 260.0, 18.0, 240.0, 24.0, Align::Right);
    // themes
    title(c, "THEME", 22.0, 56.0);
    let (gx, gy, cw, ch) = (20.0, 76.0, (w - 40.0 - 20.0) / 3.0, 62.0);
    for (i, t) in THEMES.iter().enumerate() {
        let (x, y) = (gx + (i % 3) as f32 * (cw + 10.0), gy + (i / 3) as f32 * (ch + 10.0));
        let a = PAct::Theme(i);
        c.fill_rrect(x, y, cw, ch, 9.0, hex(t.panel), 1.0);
        c.fill_rrect(x + 10.0, y + 10.0, cw - 20.0, 18.0, 6.0, hex(t.island), 1.0);
        c.circle(x + 20.0, y + 19.0, 4.5, hex(t.accent), 1.0);
        c.fill_rrect(x + 30.0, y + 16.5, 34.0, 5.0, 2.5, hex(t.text), 0.9);
        c.fill_rrect(x + 70.0, y + 16.5, 22.0, 5.0, 2.5, hex(t.muted), 0.8);
        c.text_box(t.name, 12.0, true, hex(t.text), x + 12.0, y + 32.0, cw - 24.0, 24.0, Align::Left);
        if i == theme {
            c.stroke_rrect(x, y, cw, ch, 9.0, hex(accent()), 1.0, 2.2);
        } else {
            c.stroke_rrect(x, y, cw, ch, 9.0, hex(ov()), if hover == Some(a) { 0.45 } else { 0.12 }, 1.0);
        }
        rects.push((Rect4 { x, y, w: cw, h: ch }, a));
    }
    // accent
    let ay = gy + 3.0 * (ch + 10.0) + 6.0;
    title(c, "ACCENT COLOR", 22.0, ay);
    let mut x = 34.0;
    let cols: Vec<(usize, &str)> = std::iter::once((usize::MAX, THEMES[theme.min(THEMES.len() - 1)].accent)).chain(ACCENTS.iter().enumerate().map(|(i, a)| (i, *a))).collect();
    for (i, col) in cols {
        let sel = acc.unwrap_or(usize::MAX) == i;
        let a = PAct::Accent(i);
        let cy = ay + 34.0;
        if sel || hover == Some(a) {
            c.circle(x, cy, 14.5, hex(if sel { text() } else { muted() }), 1.0);
            c.circle(x, cy, 12.5, hex(panel()), 1.0);
        }
        c.circle(x, cy, 10.5, hex(col), 1.0);
        if i == usize::MAX {
            c.text_box("A", 10.0, true, hex("#FFFFFF"), x - 10.0, cy - 10.0, 20.0, 20.0, Align::Center);
        }
        rects.push((Rect4 { x: x - 15.0, y: cy - 15.0, w: 30.0, h: 30.0 }, a));
        x += 38.0;
    }
    // style / corners
    let sy = ay + 62.0;
    title(c, "BAR STYLE", 22.0, sy);
    seg(c, rects, 20.0, sy + 20.0, w - 40.0, &["Floating islands", "Floating bar", "Filled band"], style as usize, |i| PAct::Style(i as u8), hover);
    let ky = sy + 66.0;
    title(c, "CORNERS", 22.0, ky);
    seg(c, rects, 20.0, ky + 20.0, (w - 50.0) / 2.0, &["Rounded", "Small", "Square"], corners as usize, |i| PAct::Corners(i as u8), hover);
    title(c, "BACKGROUND OPACITY", w / 2.0 + 8.0, ky);
    let ow = (w - 50.0) / 2.0 - 50.0;
    slider(c, rects, w / 2.0 + 10.0, ky + 37.0, ow, ((opacity - 0.15) / 0.85).clamp(0.0, 1.0), PAct::Opacity, hover);
    c.text_box(&format!("{} %", rd((opacity * 100.0) as f64)), 12.0, true, hex(text()), w - 64.0, ky + 22.0, 44.0, 30.0, Align::Right);
    // switches
    let ty = ky + 70.0;
    title(c, "BEHAVIOR", 22.0, ty);
    let colw = (w - 40.0 - 24.0) / 2.0;
    let auto = autostart_on();
    let left: [(&str, bool, &'static str); 4] = [("Acrylic blur (Windows 11)", blur, "blur"), ("Replace the Windows taskbar", replace, "replace"), ("Bar at the top of the screen", top, "top"), ("Start with Windows", auto, "autostart")];
    let right: [(&str, bool, &'static str); 4] = [("Show seconds", seconds, "seconds"), ("Window titles (KDE style)", labels, "labels"), ("Window previews on hover", previews, "previews"), ("Launcher Alt+Space / Alt+F2", hotkey, "hotkey")];
    for (k, (l, on, key)) in left.iter().enumerate() {
        switch(c, rects, 28.0, ty + 20.0 + k as f32 * 38.0, colw - 8.0, l, *on, key, hover);
    }
    for (k, (l, on, key)) in right.iter().enumerate() {
        switch(c, rects, 28.0 + colw + 24.0, ty + 20.0 + k as f32 * 38.0, colw - 8.0, l, *on, key, hover);
    }
    // footer
    let by = h - 52.0;
    c.line(20.0, by - 12.0, w - 20.0, by - 12.0, hex(ov()), 0.08, 1.0);
    let bw = button(c, rects, 20.0, by, "Customize widgets…", PAct::OpenEdit, hover, true);
    let _ = bw;
    let cw2 = c.measure("Close", 12.0, true) + 28.0;
    button(c, rects, w - cw2 - 20.0, by, "Close", PAct::Close, hover, false);
    c.text_box("Right-click the bar for more options", 10.7, false, hex(muted()), 20.0 + bw + 14.0, by, w - bw - cw2 - 70.0, 32.0, Align::Left);
}

pub unsafe fn open_settings() {
    hide_hover();
    let m = monitor();
    open(0, Panel::Settings, (m.left + m.right) / 2, None);
}

pub unsafe fn apply_setting(a: PAct) {
    let (mut restyle, mut remode, mut reopen) = (false, false, false);
    {
        let mut c = CFG.lock().unwrap();
        match a {
            PAct::Theme(i) => {
                c.theme = i;
                restyle = true;
            }
            PAct::Accent(i) => c.accent = if i == usize::MAX { None } else { Some(i) },
            PAct::Style(s) => {
                c.style = s;
                restyle = true;
            }
            PAct::Corners(k) => {
                c.corners = k;
                restyle = true;
            }
            PAct::Toggle(k) => match k {
                "blur" => {
                    c.blur = !c.blur;
                    restyle = true;
                }
                "replace" => {
                    c.replace = !c.replace;
                    remode = true;
                    reopen = true;
                }
                "top" => {
                    c.top = !c.top;
                    remode = true;
                    reopen = true;
                }
                "seconds" => c.seconds = !c.seconds,
                "labels" => c.labels = !c.labels,
                "previews" => c.previews = !c.previews,
                "hotkey" => c.hotkey = !c.hotkey,
                _ => {}
            },
            _ => {}
        }
        set_theme(c.theme, c.accent);
    }
    match a {
        PAct::Toggle("autostart") => set_autostart(!autostart_on()),
        PAct::Toggle("hotkey") => launcher::register_hotkeys(),
        _ => {}
    }
    save_cfg();
    if restyle {
        restyle_all();
    }
    if remode {
        apply_mode();
    }
    redraw();
    if reopen {
        open_settings();
    } else {
        refresh_open();
    }
}

// ---------- start with Windows (shortcut in the Startup folder) ----------
fn startup_lnk() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join("Microsoft\\Windows\\Start Menu\\Programs\\Startup\\OxiTaskBar.lnk")
}

pub fn autostart_on() -> bool {
    startup_lnk().exists()
}

pub unsafe fn set_autostart(on: bool) {
    let p = startup_lnk();
    if !on {
        let _ = std::fs::remove_file(&p);
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else { return };
    let e = wide(&exe.to_string_lossy());
    let _ = link.SetPath(PCWSTR(e.as_ptr()));
    let args = wide("--replace");
    let _ = link.SetArguments(PCWSTR(args.as_ptr()));
    if let Some(d) = exe.parent() {
        let dw = wide(&d.to_string_lossy());
        let _ = link.SetWorkingDirectory(PCWSTR(dw.as_ptr()));
    }
    if let Ok(pf) = link.cast::<IPersistFile>() {
        let pw = wide(&p.to_string_lossy());
        let _ = pf.Save(PCWSTR(pw.as_ptr()), true);
    }
}

static FRIENDLY: Mutex<Vec<(String, Option<String>)>> = Mutex::new(Vec::new());

/// Readable program name (the exe's “Description” field, e.g. “Windows Terminal”).
pub fn friendly_name(exe: &str) -> Option<String> {
    use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    if exe.is_empty() {
        return None;
    }
    if let Some(c) = FRIENDLY.lock().unwrap().iter().find(|(k, _)| k == exe) {
        return c.1.clone();
    }
    let r = unsafe {
        (|| {
            let p = wide(exe);
            let n = GetFileVersionInfoSizeW(PCWSTR(p.as_ptr()), None);
            if n == 0 {
                return None;
            }
            let mut buf = vec![0u8; n as usize];
            GetFileVersionInfoW(PCWSTR(p.as_ptr()), None, n, buf.as_mut_ptr() as *mut c_void).ok()?;
            // language/code page of the first translation
            let mut tr: *mut c_void = std::ptr::null_mut();
            let mut tl = 0u32;
            let mut lang = "040904B0".to_string();
            if VerQueryValueW(buf.as_ptr() as *const c_void, w!("\\VarFileInfo\\Translation"), &mut tr, &mut tl).as_bool() && tl >= 4 {
                let t = std::slice::from_raw_parts(tr as *const u16, 2);
                lang = format!("{:04X}{:04X}", t[0], t[1]);
            }
            for key in ["FileDescription", "ProductName"] {
                let q = wide(&format!("\\StringFileInfo\\{}\\{}", lang, key));
                let mut v: *mut c_void = std::ptr::null_mut();
                let mut vl = 0u32;
                if VerQueryValueW(buf.as_ptr() as *const c_void, PCWSTR(q.as_ptr()), &mut v, &mut vl).as_bool() && vl > 1 {
                    let s = String::from_utf16_lossy(std::slice::from_raw_parts(v as *const u16, vl as usize)).trim_end_matches('\0').trim().to_string();
                    let s = s.trim_end_matches(" Host").trim_end_matches(" Application").to_string();
                    if !s.is_empty() && s.len() < 60 {
                        return Some(s);
                    }
                }
            }
            None
        })()
    };
    FRIENDLY.lock().unwrap().push((exe.to_string(), r.clone()));
    r
}

/// Turns an optional island on or off. When turned on, customize mode opens so widgets can
/// be dropped into it; when removed, its widgets move to the neighbouring island.
pub unsafe fn toggle_mid(bit: u8) {
    let on = bar::MIDS.load(Relaxed) & bit == 0;
    if on {
        bar::MIDS.fetch_or(bit, Relaxed);
        save_cfg();
        bar::set_edit(true);
        toast("New bar: drag widgets into it", None);
    } else {
        bar::MIDS.fetch_and(!bit, Relaxed);
        {
            let mut c = CFG.lock().unwrap();
            if bit == 1 {
                let v = std::mem::take(&mut c.midl);
                c.left.extend(v);
            } else {
                let v = std::mem::take(&mut c.midr);
                let mut r = v;
                r.extend(c.right.drain(..));
                c.right = r;
            }
        }
        save_cfg();
    }
    redraw();
}
