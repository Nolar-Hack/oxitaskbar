//! KRunner-style launcher (Alt+Space / Alt+F2): apps (Store ones included), open windows,
//! calculator, dollar/euro conversion, commands, system actions, bar themes, web search.
use crate::*;
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

#[derive(Clone)]
struct App {
    name: String,
    low: String,
    target: String,
}
static APPS: Mutex<Vec<App>> = Mutex::new(Vec::new());
static APPS_STATE: AtomicI32 = AtomicI32::new(0); // 0 nothing, 1 running, 2 ready
static ICONS: Mutex<Vec<(String, Option<Arc<Pixmap>>)>> = Mutex::new(Vec::new());

#[derive(Clone)]
enum Kind {
    App(String),
    Win(isize),
    Calc(String),
    Cmd(String),
    Web(String),
    Sys(&'static str),
    Theme(usize),
    Url(String),
}
#[derive(Clone)]
struct Res {
    title: String,
    sub: String,
    kind: Kind,
    icon: Option<Arc<Pixmap>>,
    glyph: &'static str,
}
struct LState {
    q: String,
    sel: usize,
    res: Vec<Res>,
    pos: (i32, i32),
}
static LS: Mutex<LState> = Mutex::new(LState { q: String::new(), sel: 0, res: Vec::new(), pos: (0, 0) });

const W: f32 = 700.0;
const ROW: f32 = 52.0;
const TOP: f32 = 76.0;
const MAXR: usize = 8;

// ---------- apps (Windows “Applications” virtual folder) ----------
unsafe fn enum_apps() -> Vec<App> {
    let mut out = Vec::new();
    let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(w!("shell:AppsFolder"), None) else { return out };
    let Ok(en) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return out };
    loop {
        let mut items: [Option<IShellItem>; 1] = [None];
        let mut got = 0u32;
        if en.Next(&mut items, Some(&mut got)).is_err() || got == 0 {
            break;
        }
        let Some(it) = items[0].take() else { break };
        let name = it.GetDisplayName(SIGDN_NORMALDISPLAY).ok().map(|p| {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const c_void));
            s
        });
        let target = it.GetDisplayName(SIGDN_PARENTRELATIVEPARSING).ok().map(|p| {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const c_void));
            s
        });
        if let (Some(n), Some(t)) = (name, target) {
            let low = n.to_lowercase();
            if low.contains("uninstall") || low.contains("uninstall") || low.contains("desinstall") || low.ends_with(".txt") || low.ends_with(".url") {
                continue;
            }
            if !out.iter().any(|a: &App| a.low == low) {
                out.push(App { name: n, low, target: t });
            }
        }
    }
    out
}

pub fn preload() {
    if APPS_STATE.compare_exchange(0, 1, Relaxed, Relaxed).is_err() {
        return;
    }
    std::thread::spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let apps = enum_apps();
        *APPS.lock().unwrap() = apps;
        APPS_STATE.store(2, Relaxed);
        let h = POPS.lock().unwrap()[0].hwnd;
        if POPS.lock().unwrap()[0].panel == Some(Panel::Launcher) && h != 0 {
            let _ = PostMessageW(Some(HWND(h as *mut c_void)), WM_APP + 6, WPARAM(0), LPARAM(0));
        }
    });
}

unsafe fn hbitmap_to_pixmap(hb: HBITMAP) -> Option<Pixmap> {
    let mut bm = BITMAP::default();
    GetObjectW(hb.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut c_void));
    let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
    if w <= 0 || h <= 0 {
        return None;
    }
    let hdc = GetDC(None);
    let mut bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
    let mut px = vec![0u8; (w * h * 4) as usize];
    GetDIBits(hdc, hb, 0, h as u32, Some(px.as_mut_ptr() as *mut c_void), &mut bi, DIB_RGB_COLORS);
    ReleaseDC(None, hdc);
    let premul = !px.chunks_exact(4).any(|p| p[0] > p[3] || p[1] > p[3] || p[2] > p[3]);
    for p in px.chunks_exact_mut(4) {
        let a = p[3] as u32;
        let (b, g, r) = (p[0] as u32, p[1] as u32, p[2] as u32);
        if premul {
            p[0] = r as u8;
            p[1] = g as u8;
            p[2] = b as u8;
        } else {
            p[0] = (r * a / 255) as u8;
            p[1] = (g * a / 255) as u8;
            p[2] = (b * a / 255) as u8;
        }
    }
    Pixmap::from_vec(px, IntSize::from_wh(w as u32, h as u32)?)
}

pub unsafe fn app_icon(target: &str) -> Option<Arc<Pixmap>> {
    if let Some(c) = ICONS.lock().unwrap().iter().find(|(k, _)| k == target) {
        return c.1.clone();
    }
    let p = wide(&format!("shell:AppsFolder\\{}", target));
    let ic = (|| {
        let it: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(p.as_ptr()), None).ok()?;
        let hb = it.GetImage(SIZE { cx: 32, cy: 32 }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK).ok()?;
        let pm = hbitmap_to_pixmap(hb);
        let _ = DeleteObject(hb.into());
        pm.map(Arc::new)
    })();
    let mut c = ICONS.lock().unwrap();
    if c.len() > 300 {
        c.clear();
    }
    c.push((target.to_string(), ic.clone()));
    ic
}

// ---------- calculator ----------
struct Calc<'a> {
    s: &'a [u8],
    i: usize,
}
impl<'a> Calc<'a> {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i] == b' ' {
            self.i += 1;
        }
    }
    fn peek(&mut self) -> u8 {
        self.ws();
        *self.s.get(self.i).unwrap_or(&0)
    }
    fn expr(&mut self) -> Option<f64> {
        let mut v = self.term()?;
        loop {
            match self.peek() {
                b'+' => {
                    self.i += 1;
                    v += self.term()?;
                }
                b'-' => {
                    self.i += 1;
                    v -= self.term()?;
                }
                _ => return Some(v),
            }
        }
    }
    fn term(&mut self) -> Option<f64> {
        let mut v = self.pow()?;
        loop {
            match self.peek() {
                b'*' | b'x' => {
                    self.i += 1;
                    v *= self.pow()?;
                }
                b'/' => {
                    self.i += 1;
                    v /= self.pow()?;
                }
                b'%' => {
                    self.i += 1;
                    v %= self.pow()?;
                }
                _ => return Some(v),
            }
        }
    }
    fn pow(&mut self) -> Option<f64> {
        let b = self.unary()?;
        if self.peek() == b'^' {
            self.i += 1;
            let e = self.pow()?;
            return Some(b.powf(e));
        }
        Some(b)
    }
    fn unary(&mut self) -> Option<f64> {
        match self.peek() {
            b'-' => {
                self.i += 1;
                Some(-self.unary()?)
            }
            b'+' => {
                self.i += 1;
                self.unary()
            }
            _ => self.atom(),
        }
    }
    fn atom(&mut self) -> Option<f64> {
        let c = self.peek();
        if c == b'(' {
            self.i += 1;
            let v = self.expr()?;
            if self.peek() != b')' {
                return None;
            }
            self.i += 1;
            return Some(v);
        }
        if c.is_ascii_digit() || c == b'.' || c == b',' {
            let st = self.i;
            while self.i < self.s.len() && (self.s[self.i].is_ascii_digit() || self.s[self.i] == b'.' || self.s[self.i] == b',') {
                self.i += 1;
            }
            let t = std::str::from_utf8(&self.s[st..self.i]).ok()?.replace(',', ".");
            return t.parse().ok();
        }
        if c.is_ascii_alphabetic() {
            let st = self.i;
            while self.i < self.s.len() && self.s[self.i].is_ascii_alphabetic() {
                self.i += 1;
            }
            let name = std::str::from_utf8(&self.s[st..self.i]).ok()?.to_string();
            match name.as_str() {
                "pi" => return Some(std::f64::consts::PI),
                "e" => return Some(std::f64::consts::E),
                _ => {}
            }
            let arg = self.atom()?;
            return Some(match name.as_str() {
                "sqrt" | "racine" => arg.sqrt(),
                "sin" => arg.to_radians().sin(),
                "cos" => arg.to_radians().cos(),
                "tan" => arg.to_radians().tan(),
                "ln" => arg.ln(),
                "log" => arg.log10(),
                "abs" => arg.abs(),
                "round" => arg.round(),
                "exp" => arg.exp(),
                _ => return None,
            });
        }
        None
    }
}

pub fn calc(q: &str) -> Option<f64> {
    let t = q.trim().trim_start_matches('=').trim().to_lowercase();
    if t.is_empty() || !t.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let explicit = q.trim().starts_with('=');
    if !explicit && !t.chars().any(|c| "+-*/^%()x".contains(c)) && !t.starts_with("sqrt") {
        return None;
    }
    let mut c = Calc { s: t.as_bytes(), i: 0 };
    let v = c.expr()?;
    c.ws();
    if c.i != t.len() || !v.is_finite() {
        return None;
    }
    Some(v)
}

fn fmt_num(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 && v.abs() < 1e15 {
        return format!("{}", v.round() as i64);
    }
    let s = format!("{:.10}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}

fn currency(q: &str) -> Option<(String, String)> {
    let t = q.trim().to_lowercase().replace(',', ".");
    let rate = SHARED.lock().unwrap().rate;
    if rate <= 0.0 {
        return None;
    }
    let num: String = t.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ' ').collect();
    let v: f64 = num.trim().replace(' ', "").parse().ok()?;
    let rest = t[num.len()..].trim();
    if ["$", "usd", "dollar", "dollars"].iter().any(|u| rest.starts_with(u)) {
        Some((format!("{} €", fmt_num((v * rate * 100.0).round() / 100.0)), format!("{} $ in euros", fmt_num(v))))
    } else if ["€", "eur", "euro", "euros"].iter().any(|u| rest.starts_with(u)) {
        Some((format!("{} $", fmt_num((v / rate * 100.0).round() / 100.0)), format!("{} € in dollars", fmt_num(v))))
    } else {
        None
    }
}

// ---------- search ----------
fn score(name: &str, q: &str) -> i32 {
    if q.is_empty() {
        return 0;
    }
    if name == q {
        return 1000;
    }
    if name.starts_with(q) {
        return 800 - name.len() as i32;
    }
    if name.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(q)) {
        return 600 - name.len() as i32;
    }
    if name.contains(q) {
        return 400 - name.len() as i32;
    }
    // subsequence (e.g. “vsc” -> Visual Studio Code)
    let mut it = name.chars();
    let mut first_hits = 0;
    for qc in q.chars() {
        match it.position(|c| c == qc) {
            Some(p) => {
                if p == 0 {
                    first_hits += 1;
                }
            }
            None => return -1,
        }
    }
    100 + first_hits * 10 - name.len() as i32
}

const SYS: [(&str, &str, &str, &str); 16] = [
    ("lock", "Lock the session", "System", "\u{E72E}"),
    ("sleep suspend", "Sleep", "System", "\u{E708}"),
    ("restart reboot", "Restart the computer", "System", "\u{E777}"),
    ("shutdown shut down power off", "Shut down the computer", "System", "\u{E7E8}"),
    ("logout sign out logoff", "Sign out", "System", "\u{F3B1}"),
    ("settings parameters preferences", "Windows Settings", "System", "\u{E713}"),
    ("task manager taskmgr", "Task Manager", "System", "\u{E7EF}"),
    ("recycle bin trash", "Open the Recycle Bin", "System", "\u{E74D}"),
    ("empty recycle bin", "Empty the Recycle Bin", "System", "\u{E74D}"),
    ("terminal console shell cmd", "Terminal", "System", "\u{E756}"),
    ("explorer files file explorer", "File Explorer", "System", "\u{E8B7}"),
    ("desktop bureau", "Show desktop", "System", "\u{E8FC}"),
    ("screenshot screen capture", "Screenshot", "System", "\u{E722}"),
    ("bar customize widgets personnaliser", "Customize the bar", "OxiTaskBar", "\u{E70F}"),
    ("bar settings theme oxitaskbar", "Bar settings", "OxiTaskBar", "\u{E771}"),
    ("claude quota dashboard", "Claude dashboard", "OxiTaskBar", "\u{E9D2}"),
];

unsafe fn search(q: &str) -> Vec<Res> {
    let ql = q.trim().to_lowercase();
    let mut out: Vec<(i32, Res)> = Vec::new();
    // command
    if let Some(cmd) = q.trim().strip_prefix('>') {
        let cmd = cmd.trim();
        if !cmd.is_empty() {
            out.push((5000, Res { title: format!("Run: {}", cmd), sub: "Command (command prompt)".into(), kind: Kind::Cmd(cmd.to_string()), icon: None, glyph: "\u{E756}" }));
        }
    }
    // maths / currencies
    if let Some(v) = calc(q) {
        let r = fmt_num(v);
        out.push((4000, Res { title: format!("= {}", r), sub: "Maths · Enter to copy the result".into(), kind: Kind::Calc(r), icon: None, glyph: "\u{E8EF}" }));
    }
    if let Some((r, s)) = currency(q) {
        out.push((3900, Res { title: format!("= {}", r), sub: format!("{} · today's rate", s), kind: Kind::Calc(r), icon: None, glyph: "\u{E8EF}" }));
    }
    // open windows
    let items = UI.lock().unwrap().items.clone();
    for it in items.iter() {
        for h in it.windows.iter() {
            let mut t = [0u16; 256];
            let n = GetWindowTextW(HWND(*h as *mut c_void), &mut t) as usize;
            let title = String::from_utf16_lossy(&t[..n]);
            let s = if ql.is_empty() { 300 } else { score(&title.to_lowercase(), &ql) };
            if s > 0 {
                out.push((s + 150, Res { title: title.clone(), sub: "Open window · switch".into(), kind: Kind::Win(*h), icon: it.icon.clone(), glyph: "\u{E737}" }));
            }
        }
    }
    if !ql.is_empty() {
        // apps
        let apps = APPS.lock().unwrap().clone();
        let mut sc: Vec<(i32, &App)> = apps.iter().map(|a| (score(&a.low, &ql), a)).filter(|(s, _)| *s > 0).collect();
        sc.sort_by(|a, b| b.0.cmp(&a.0));
        for (s, a) in sc.into_iter().take(6) {
            out.push((s + 200, Res { title: a.name.clone(), sub: "Application".into(), kind: Kind::App(a.target.clone()), icon: None, glyph: "\u{E71D}" }));
        }
        // system and bar actions
        for (keys, title, sub, g) in SYS.iter() {
            let s = keys.split(' ').map(|k| score(k, &ql)).chain(std::iter::once(score(&title.to_lowercase(), &ql))).max().unwrap_or(-1);
            if s > 300 && !out.iter().any(|(_, r)| r.title == *title) {
                out.push((s, Res { title: title.to_string(), sub: sub.to_string(), kind: Kind::Sys(title), icon: None, glyph: g }));
            }
        }
        // themes
        if ql.starts_with("th") || THEMES.iter().any(|t| t.name.to_lowercase().starts_with(&ql)) {
            for (i, t) in THEMES.iter().enumerate() {
                let n = t.name.to_lowercase();
                let rest = ql.trim_start_matches("thème").trim_start_matches("theme").trim();
                if rest.is_empty() || n.starts_with(rest) || n.starts_with(&ql) {
                    out.push((350 + if n.starts_with(&ql) { 300 } else { 0 }, Res { title: format!("Theme {}", t.name), sub: "Apply to the bar".into(), kind: Kind::Theme(i), icon: None, glyph: "\u{E790}" }));
                }
            }
        }
        // web address
        if !ql.contains(' ') && ql.contains('.') && ql.len() > 3 && calc(q).is_none() && ql.chars().any(|c| c.is_alphabetic()) {
            let u = if ql.starts_with("http") { q.trim().to_string() } else { format!("https://{}", q.trim()) };
            out.push((450, Res { title: format!("Open {}", q.trim()), sub: "Web address".into(), kind: Kind::Url(u), icon: None, glyph: "\u{E774}" }));
        }
        out.push((1, Res { title: format!("Search the web for “{}”", q.trim()), sub: "Default browser".into(), kind: Kind::Web(q.trim().to_string()), icon: None, glyph: "\u{E721}" }));
    }
    out.sort_by(|a, b| b.0.cmp(&a.0));
    let mut res: Vec<Res> = out.into_iter().map(|x| x.1).take(MAXR).collect();
    for r in res.iter_mut() {
        if let Kind::App(t) = &r.kind {
            r.icon = app_icon(t);
        }
    }
    res
}

unsafe fn update() {
    let q = LS.lock().unwrap().q.clone();
    let res = search(&q);
    {
        let mut s = LS.lock().unwrap();
        s.res = res;
        s.sel = 0;
    }
    relayout();
}

pub unsafe fn refresh_results() {
    if POPS.lock().unwrap()[0].panel == Some(Panel::Launcher) {
        update();
    }
}

unsafe fn relayout() {
    let (x, y) = LS.lock().unwrap().pos;
    if POPS.lock().unwrap()[0].panel == Some(Panel::Launcher) {
        let (w, h) = size();
        let hw = POPS.lock().unwrap()[0].hwnd;
        {
            let mut p = POPS.lock().unwrap();
            p[0].w = w;
            p[0].h = h;
        }
        refresh_open();
        let _ = SetWindowPos(HWND(hw as *mut c_void), Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
    }
}

pub unsafe fn open() {
    preload();
    extra::hide_hover();
    if POPS.lock().unwrap()[0].panel == Some(Panel::Launcher) {
        close(0);
        return;
    }
    let m = monitor();
    let (x, y) = ((m.left + m.right) / 2 - W as i32 / 2, m.top + (m.bottom - m.top) / 5);
    {
        let mut s = LS.lock().unwrap();
        s.q.clear();
        s.sel = 0;
        s.pos = (x, y);
    }
    let res = search("");
    LS.lock().unwrap().res = res;
    open_xy(0, Panel::Launcher, x, Some(y));
    let hw = POPS.lock().unwrap()[0].hwnd;
    let _ = SetForegroundWindow(HWND(hw as *mut c_void));
    let _ = SetFocus(Some(HWND(hw as *mut c_void)));
}

pub unsafe fn register_hotkeys() {
    let h = hbar();
    let _ = UnregisterHotKey(Some(h), 1);
    let _ = UnregisterHotKey(Some(h), 2);
    if CFG.lock().unwrap().hotkey {
        let _ = RegisterHotKey(Some(h), 1, MOD_ALT | MOD_NOREPEAT, VK_SPACE.0 as u32);
        let _ = RegisterHotKey(Some(h), 2, MOD_ALT | MOD_NOREPEAT, VK_F2.0 as u32);
    }
    // desktop grid: Ctrl+Alt+arrows
    let mut failed = Vec::new();
    for (id, vk, n) in [(10, VK_LEFT, "←"), (11, VK_RIGHT, "→"), (12, VK_UP, "↑"), (13, VK_DOWN, "↓")] {
        let _ = UnregisterHotKey(Some(h), id);
        if RegisterHotKey(Some(h), id, MOD_CONTROL | MOD_ALT, vk.0 as u32).is_err() {
            failed.push(n);
        }
    }
    let _ = std::fs::write(std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("hotkeys.txt"))).unwrap_or_default(), format!("ctrl+alt arrows refused: {:?}\n", failed));
    if !failed.is_empty() {
        extra::toast(&format!("Ctrl+Alt+{} is already taken by another app", failed.join(" ")), None);
    }
}

pub unsafe fn key(vk: u16) {
    let n = LS.lock().unwrap().res.len();
    match vk {
        x if x == VK_DOWN.0 && n > 0 => {
            let mut s = LS.lock().unwrap();
            s.sel = (s.sel + 1) % n;
        }
        x if x == VK_UP.0 && n > 0 => {
            let mut s = LS.lock().unwrap();
            s.sel = (s.sel + n - 1) % n;
        }
        x if x == VK_RETURN.0 => {
            let sel = LS.lock().unwrap().sel;
            run(sel);
            return;
        }
        x if x == VK_BACK.0 => {
            let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
            {
                let mut s = LS.lock().unwrap();
                if ctrl {
                    s.q.clear();
                } else {
                    s.q.pop();
                }
            }
            update();
            return;
        }
        _ => return,
    }
    refresh_open();
}

pub unsafe fn chr(c: u32) {
    let Some(ch) = char::from_u32(c) else { return };
    if ch.is_control() {
        return;
    }
    LS.lock().unwrap().q.push(ch);
    update();
}

pub(crate) unsafe fn copy_text(t: &str) {
    if OpenClipboard(Some(hbar())).is_err() {
        return;
    }
    let _ = EmptyClipboard();
    let w = wide(t);
    if let Ok(hg) = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2) {
        let p = GlobalLock(hg) as *mut u16;
        if !p.is_null() {
            std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
            let _ = GlobalUnlock(hg);
            let _ = SetClipboardData(13, Some(HANDLE(hg.0)));
        }
    }
    let _ = CloseClipboard();
}

fn enc(q: &str) -> String {
    q.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else if b == b' ' { "+".into() } else { format!("%{:02X}", b) }).collect()
}

pub unsafe fn run(i: usize) {
    let r = LS.lock().unwrap().res.get(i).cloned();
    let Some(r) = r else { return };
    close(0);
    match r.kind {
        Kind::App(t) => open_url(&format!("shell:AppsFolder\\{}", t)),
        Kind::Win(h) => activate(h),
        Kind::Calc(v) => {
            copy_text(&v);
            extra::toast(&format!("Copied: {}\nPaste with Ctrl+V", v), None);
        }
        Kind::Cmd(c) => {
            let _ = std::process::Command::new("cmd.exe").raw_arg(format!("/c start \"\" cmd /k {}", c)).creation_flags(0x0800_0000).spawn();
        }
        Kind::Web(q) => open_url(&format!("https://www.google.com/search?q={}", enc(&q))),
        Kind::Url(u) => open_url(&u),
        Kind::Theme(t) => {
            extra::apply_setting(PAct::Theme(t));
            extra::toast(&format!("Theme {} applied", THEMES[t].name), None);
        }
        Kind::Sys(title) => match title {
            "Lock the session" => {
                let _ = windows::Win32::System::Shutdown::LockWorkStation();
            }
            "Sleep" => {
                let _ = std::process::Command::new("rundll32.exe").args(["powrprof.dll,SetSuspendState", "0,1,0"]).spawn();
            }
            "Restart the computer" => {
                let _ = std::process::Command::new("shutdown.exe").args(["/r", "/t", "0"]).creation_flags(0x0800_0000).spawn();
            }
            "Shut down the computer" => {
                let _ = std::process::Command::new("shutdown.exe").args(["/s", "/t", "0"]).creation_flags(0x0800_0000).spawn();
            }
            "Sign out" => {
                let _ = std::process::Command::new("shutdown.exe").args(["/l"]).creation_flags(0x0800_0000).spawn();
            }
            "Windows Settings" => open_url("ms-settings:"),
            "Task Manager" => key_combo(&[VK_CONTROL, VK_SHIFT, VK_ESCAPE]),
            "Open the Recycle Bin" => open_url("shell:RecycleBinFolder"),
            "Empty the Recycle Bin" => {
                let _ = SHEmptyRecycleBinW(None, PCWSTR::null(), 0);
            }
            "Terminal" => open_url("wt.exe"),
            "File Explorer" => open_url("explorer.exe"),
            "Show desktop" => key_combo(&[VK_LWIN, VIRTUAL_KEY(b'D' as u16)]),
            "Screenshot" => key_combo(&[VK_LWIN, VK_SHIFT, VIRTUAL_KEY(b'S' as u16)]),
            "Customize the bar" => set_edit(true),
            "Bar settings" => extra::open_settings(),
            "Claude dashboard" => open_url(DASH_URL),
            _ => {}
        },
    }
}

// ---------- drawing ----------
pub fn size() -> (i32, i32) {
    let n = LS.lock().unwrap().res.len();
    (W as i32, (TOP + n as f32 * ROW + if n > 0 { 46.0 } else { 40.0 }) as i32)
}

pub fn draw(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    let (q, sel, res) = {
        let s = LS.lock().unwrap();
        (s.q.clone(), s.sel, s.res.clone())
    };
    // search field
    c.fill_rrect(14.0, 14.0, w - 28.0, 48.0, 10.0, hex(ov()), 0.07);
    c.stroke_rrect(14.0, 14.0, w - 28.0, 48.0, 10.0, hex(accent()), 0.55, 1.4);
    c.text_box("\u{E721}", 16.0, false, hex(accent()), 22.0, 14.0, 32.0, 48.0, Align::Center);
    if q.is_empty() {
        c.text_box("Apps, windows, maths, commands (>), themes…", 15.0, false, hex(muted()), 60.0, 14.0, w - 90.0, 48.0, Align::Left);
        c.fill_rrect(60.0, 27.0, 2.0, 22.0, 1.0, hex(accent()), 1.0);
    } else {
        let tw = c.measure(&q, 17.0, false).min(w - 110.0);
        c.text_box(&q, 17.0, false, hex(text()), 60.0, 14.0, w - 100.0, 48.0, Align::Left);
        c.fill_rrect(61.0 + tw, 27.0, 2.0, 22.0, 1.0, hex(accent()), 1.0);
    }
    let loading = APPS_STATE.load(Relaxed) != 2;
    for (i, r) in res.iter().enumerate() {
        let y = TOP + i as f32 * ROW;
        let a = PAct::LRow(i);
        if i == sel {
            c.fill_rrect(10.0, y, w - 20.0, ROW - 4.0, 9.0, hex(accent()), 0.22);
            c.fill_rrect(10.0, y + 12.0, 3.0, ROW - 28.0, 1.5, hex(accent()), 1.0);
        } else if hover == Some(a) {
            c.fill_rrect(10.0, y, w - 20.0, ROW - 4.0, 9.0, hex(ov()), 0.07);
        }
        if let Some(ic) = &r.icon {
            c.icon(ic, 26.0, y + 10.0, 28.0);
        } else {
            c.fill_rrect(24.0, y + 8.0, 32.0, 32.0, 8.0, hex(ov()), 0.07);
            c.text_box(r.glyph, 15.0, false, hex(if i == sel { accent() } else { muted() }), 24.0, y + 8.0, 32.0, 32.0, Align::Center);
        }
        c.text_box(&r.title, 13.5, i == sel, hex(text()), 68.0, y + 4.0, w - 190.0, 22.0, Align::Left);
        c.text_box(&r.sub, 10.8, false, hex(muted()), 68.0, y + 24.0, w - 190.0, 18.0, Align::Left);
        if i == sel {
            c.text_box("Enter \u{21B5}", 10.8, true, hex(muted()), w - 130.0, y, 110.0, ROW - 4.0, Align::Right);
        }
        rects.push((Rect4 { x: 10.0, y, w: w - 20.0, h: ROW - 4.0 }, a));
    }
    let fy = h - 34.0;
    c.line(16.0, fy - 6.0, w - 16.0, fy - 6.0, hex(ov()), 0.07, 1.0);
    let hint = if loading { "Indexing apps…" } else { "↑↓ navigate · Enter open · Esc close · “>” command · “=” maths · “20 $” conversion" };
    c.text_box(hint, 10.5, false, hex(muted()), 18.0, fy, w - 36.0, 28.0, Align::Left);
}
