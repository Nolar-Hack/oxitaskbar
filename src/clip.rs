//! Clipboard history in a bar panel (centered above the widget, like the
//! others). The history stays in memory, never on disk, and only while the widget is shown.
//! Content that apps exclude from history (password managers…) is ignored.
use crate::*;
use pop::{button, frame, PAct};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};

#[derive(Clone)]
pub enum Data {
    Text(String),
    Image { w: i32, h: i32, dib: Arc<Vec<u8>>, thumb: Option<Arc<Pixmap>> },
}
#[derive(Clone)]
pub struct Entry {
    pub data: Data,
    pub at: Instant,
}

pub struct St {
    pub items: Vec<Entry>,
    pub scroll: usize,
    prev_fg: isize,
}
pub static ST: Mutex<St> = Mutex::new(St { items: Vec::new(), scroll: 0, prev_fg: 0 });
static SKIP: AtomicBool = AtomicBool::new(false);

const MAX: usize = 30;
const MAX_IMG: usize = 4;
pub const W: i32 = 440;
const ROW: f32 = 50.0;
const ROW_IMG: f32 = 78.0;
const VISIBLE_H: f32 = 400.0;

pub unsafe fn start() {
    let _ = AddClipboardFormatListener(hbar());
}

fn fmt(name: &str) -> u32 {
    unsafe { RegisterClipboardFormatW(&windows::core::HSTRING::from(name)) }
}

unsafe fn global_bytes(h: HANDLE) -> Option<Vec<u8>> {
    let hg = HGLOBAL(h.0);
    let n = GlobalSize(hg);
    let p = GlobalLock(hg) as *const u8;
    if p.is_null() || n == 0 {
        return None;
    }
    let v = std::slice::from_raw_parts(p, n).to_vec();
    let _ = GlobalUnlock(hg);
    Some(v)
}

/// WM_CLIPBOARDUPDATE: new entry at the top of the history.
pub unsafe fn on_update() {
    if SKIP.swap(false, Relaxed) || !live_items().iter().any(|x| x == "clipboard") {
        return;
    }
    // content excluded from history by the app that copied it
    if IsClipboardFormatAvailable(fmt("ExcludeClipboardContentFromMonitorProcessing")).is_ok() || IsClipboardFormatAvailable(fmt("Clipboard Viewer Ignore")).is_ok() {
        return;
    }
    let mut opened = false;
    for _ in 0..5 {
        if OpenClipboard(Some(hbar())).is_ok() {
            opened = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    if !opened {
        return;
    }
    let can = fmt("CanIncludeInClipboardHistory");
    let excluded = IsClipboardFormatAvailable(can).is_ok() && GetClipboardData(can).ok().and_then(|h| global_bytes(h)).map(|b| b.len() >= 4 && u32::from_le_bytes([b[0], b[1], b[2], b[3]]) == 0).unwrap_or(false);
    let mut data = None;
    if !excluded {
        if IsClipboardFormatAvailable(13).is_ok() {
            if let Some(b) = GetClipboardData(13).ok().and_then(|h| global_bytes(h)) {
                let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).take(200_000).collect();
                let t = String::from_utf16_lossy(&w);
                if !t.trim().is_empty() {
                    data = Some(Data::Text(t));
                }
            }
        } else if IsClipboardFormatAvailable(8).is_ok() {
            // images of 24 MB at most (a 4K screenshot is ~33 MB): the history stays light in memory
            if let Some(b) = GetClipboardData(8).ok().and_then(|h| global_bytes(h)).filter(|b| b.len() <= 24 << 20) {
                if let Some((w, h, thumb)) = dib_thumb(&b) {
                    data = Some(Data::Image { w, h, dib: Arc::new(b), thumb: thumb.map(Arc::new) });
                }
            }
        }
    }
    let _ = CloseClipboard();
    let Some(d) = data else { return };
    let mut s = ST.lock().unwrap();
    if let Data::Text(t) = &d {
        s.items.retain(|e| !matches!(&e.data, Data::Text(x) if x == t));
    }
    s.items.insert(0, Entry { data: d, at: Instant::now() });
    let mut imgs = 0;
    s.items.retain(|e| {
        if matches!(e.data, Data::Image { .. }) {
            imgs += 1;
            imgs <= MAX_IMG
        } else {
            true
        }
    });
    s.items.truncate(MAX);
    drop(s);
    if POPS.lock().unwrap()[0].panel == Some(Panel::Clip) {
        pop::render(0);
    }
}

/// Thumbnail of a 24 or 32-bit DIB image (160 px wide at most).
fn dib_thumb(b: &[u8]) -> Option<(i32, i32, Option<Pixmap>)> {
    if b.len() < 40 {
        return None;
    }
    let rd32 = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let hsz = rd32(0) as usize;
    let w = rd32(4) as i32;
    let h = rd32(8) as i32;
    let bpp = u16::from_le_bytes([b[14], b[15]]) as usize;
    let comp = rd32(16);
    let clr = rd32(32) as usize;
    if w <= 0 || h == 0 {
        return None;
    }
    let (aw, ah) = (w as usize, h.unsigned_abs() as usize);
    if aw > 32768 || ah > 32768 {
        return None; // inconsistent header
    }
    if !(bpp == 24 || bpp == 32) || !(comp == 0 || comp == 3) {
        return Some((w, ah as i32, None));
    }
    let off = hsz.checked_add(if comp == 3 && hsz == 40 { 12 } else { 0 })?.checked_add(clr.checked_mul(4)?)?;
    let stride = (aw * bpp + 31) / 32 * 4;
    if off.checked_add(stride.checked_mul(ah)?).map(|end| b.len() < end).unwrap_or(true) {
        return Some((w, ah as i32, None));
    }
    let s = (160.0 / aw as f32).min(64.0 / ah as f32).min(1.0);
    let (tw, th) = (((aw as f32 * s) as u32).max(1), ((ah as f32 * s) as u32).max(1));
    let mut pm = Pixmap::new(tw, th)?;
    let px = pm.data_mut();
    for y in 0..th as usize {
        let sy = ((y as f32 / s) as usize).min(ah - 1);
        let row = if h > 0 { ah - 1 - sy } else { sy };
        for x in 0..tw as usize {
            let sx = ((x as f32 / s) as usize).min(aw - 1);
            let o = off + row * stride + sx * bpp / 8;
            let d = (y * tw as usize + x) * 4;
            px[d] = b[o + 2];
            px[d + 1] = b[o + 1];
            px[d + 2] = b[o];
            px[d + 3] = 255;
        }
    }
    Some((w, ah as i32, Some(pm)))
}

pub unsafe fn open() {
    let fg = GetForegroundWindow();
    {
        let mut s = ST.lock().unwrap();
        s.scroll = 0;
        s.prev_fg = if fg.0.is_null() || is_ours(fg) { 0 } else { fg.0 as isize };
    }
    pop::toggle_panel(Panel::Clip, Act::Mod("clipboard"));
}

fn row_h(e: &Entry) -> f32 {
    if matches!(e.data, Data::Image { .. }) { ROW_IMG } else { ROW }
}

pub fn panel_size() -> (i32, i32) {
    let s = ST.lock().unwrap();
    let list: f32 = s.items.iter().map(|e| row_h(e) + 4.0).sum::<f32>().min(VISIBLE_H).max(60.0);
    (W, (62.0 + list + 64.0) as i32)
}

fn ago(t: Instant) -> String {
    let s = t.elapsed().as_secs();
    match s {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", s / 60),
        _ => format!("{} h ago", s / 3600),
    }
}

pub fn draw_panel(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    let s = ST.lock().unwrap();
    c.text_box("Clipboard", 16.0, true, hex(text()), 20.0, 12.0, w - 40.0, 24.0, Align::Left);
    let sub = if s.items.is_empty() { "Copy some text or an image: the history shows up here".to_string() } else { format!("{} item{} · click to paste", s.items.len(), if s.items.len() != 1 { "s" } else { "" }) };
    c.text_box(&sub, 11.0, false, hex(muted()), 20.0, 36.0, w - 40.0, 16.0, Align::Left);
    let (top, bottom) = (62.0, h - 64.0);
    let mut y = top;
    for (i, e) in s.items.iter().enumerate().skip(s.scroll) {
        let rh = row_h(e);
        if y + rh > bottom + 0.5 {
            break;
        }
        let hv = matches!(hover, Some(PAct::ClipPick(k)) | Some(PAct::ClipDel(k)) if k == i);
        c.fill_rrect(12.0, y, w - 24.0, rh, 10.0, hex(if hv { accent() } else { ov() }), if hv { 0.14 } else { 0.05 });
        let tx = 24.0;
        let tw = w - 24.0 - tx - 34.0;
        match &e.data {
            Data::Text(t) => {
                let mut lines = t.lines().map(|l| l.trim()).filter(|l| !l.is_empty());
                let l1 = lines.next().unwrap_or("");
                let l2 = lines.next().map(|l| l.to_string()).unwrap_or_else(|| {
                    let n = t.chars().count();
                    format!("{} character{}", n, if n != 1 { "s" } else { "" })
                });
                c.text_box(&c.fit(l1, 12.5, false, tw - 80.0), 12.5, false, hex(text()), tx, y + 6.0, tw - 80.0, 18.0, Align::Left);
                c.text_box(&c.fit(&l2, 10.5, false, tw), 10.5, false, hex(muted()), tx, y + 26.0, tw, 16.0, Align::Left);
            }
            Data::Image { w: iw, h: ih, thumb, .. } => {
                match thumb {
                    Some(p) => {
                        let (pw, ph) = (p.width() as f32, p.height() as f32);
                        c.image_rrect(p, tx, y + (rh - ph) / 2.0, pw, ph, 6.0);
                        c.text_box(&format!("Image {} × {}", iw, ih), 11.0, false, hex(muted()), tx + pw + 12.0, y, tw - pw - 92.0, rh, Align::Left);
                    }
                    None => c.text_box(&format!("Image {} × {}", iw, ih), 12.0, false, hex(text()), tx, y, tw, rh, Align::Left),
                }
            }
        }
        c.text_box(&ago(e.at), 10.0, false, hex(dim()), tx, y + 6.0, tw, 16.0, Align::Right);
        rects.push((Rect4 { x: 12.0, y, w: w - 60.0, h: rh }, PAct::ClipPick(i)));
        // delete
        let (bx, by) = (w - 44.0, y + rh / 2.0 - 12.0);
        let hd = hover == Some(PAct::ClipDel(i));
        if hv {
            c.fill_rrect(bx, by, 24.0, 24.0, 7.0, hex(if hd { "#E5484D" } else { ov() }), if hd { 0.85 } else { 0.10 });
            c.text_box("\u{2715}", 11.0, true, hex(if hd { "#FFFFFF" } else { muted() }), bx, by, 24.0, 24.0, Align::Center);
        }
        rects.push((Rect4 { x: bx, y: by, w: 24.0, h: 24.0 }, PAct::ClipDel(i)));
        y += rh + 4.0;
    }
    drop(s);
    let by = h - 50.0;
    let bw = button(c, rects, 20.0, by, "Windows history", PAct::ClipWin, hover, false);
    button(c, rects, 20.0 + bw + 10.0, by, "Clear all", PAct::ClipClear, hover, false);
}

unsafe fn put(d: &Data) -> bool {
    if OpenClipboard(Some(hbar())).is_err() {
        return false;
    }
    let _ = EmptyClipboard();
    let (fmt_id, bytes): (u32, Vec<u8>) = match d {
        Data::Text(t) => (13, wide(t).iter().flat_map(|c| c.to_le_bytes()).collect()),
        Data::Image { dib, .. } => (8, dib.as_ref().clone()),
    };
    let mut ok = false;
    if let Ok(hg) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) {
        let p = GlobalLock(hg) as *mut u8;
        if !p.is_null() {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            let _ = GlobalUnlock(hg);
            SKIP.store(true, Relaxed);
            ok = SetClipboardData(fmt_id, Some(HANDLE(hg.0))).is_ok();
            if !ok {
                SKIP.store(false, Relaxed); // no notification to ignore
            }
        }
    }
    let _ = CloseClipboard();
    ok
}

pub unsafe fn action(a: PAct) {
    match a {
        PAct::ClipPick(i) => {
            let (e, prev) = {
                let mut s = ST.lock().unwrap();
                if i >= s.items.len() {
                    return;
                }
                let mut e = s.items.remove(i);
                e.at = Instant::now();
                s.items.insert(0, e.clone());
                (e, s.prev_fg)
            };
            if !put(&e.data) {
                return;
            }
            pop::close(0);
            // paste into the app we were in, like Win+V
            let hw = HWND(prev as *mut c_void);
            if prev != 0 && IsWindow(Some(hw)).as_bool() {
                let _ = SetForegroundWindow(hw);
                std::thread::sleep(Duration::from_millis(80));
                key_combo(&[VK_CONTROL, VIRTUAL_KEY(b'V' as u16)]);
            } else {
                extra::toast("Copied to the clipboard", None);
            }
        }
        PAct::ClipDel(i) => {
            {
                let mut s = ST.lock().unwrap();
                if i < s.items.len() {
                    s.items.remove(i);
                }
            }
            pop::render(0);
        }
        PAct::ClipClear => {
            ST.lock().unwrap().items.clear();
            pop::render(0);
        }
        PAct::ClipWin => {
            let prev = ST.lock().unwrap().prev_fg;
            pop::close(0);
            if prev != 0 {
                let _ = SetForegroundWindow(HWND(prev as *mut c_void));
                std::thread::sleep(Duration::from_millis(60));
            }
            key_combo(&[VK_LWIN, VIRTUAL_KEY(b'V' as u16)]);
        }
        _ => {}
    }
}

pub fn wheel(delta: f32) {
    let mut s = ST.lock().unwrap();
    let n = s.items.len();
    if delta < 0.0 {
        if s.scroll + 1 < n {
            s.scroll += 1;
        }
    } else if s.scroll > 0 {
        s.scroll -= 1;
    }
}

/// Samples for the test render (--shot clip).
pub fn demo() {
    let mut s = ST.lock().unwrap();
    let t = Instant::now();
    for x in ["cargo zigbuild --release --target x86_64-pc-windows-gnu", "Hello,\nHere are the minutes of this morning's meeting.", "https://open-meteo.com/en/docs", "fn main() {\n    println!(\"hello\");\n}"] {
        s.items.push(Entry { data: Data::Text(x.into()), at: t });
    }
    let mut pm = Pixmap::new(120, 64).unwrap();
    pm.fill(tiny_skia::Color::from_rgba8(76, 194, 255, 255));
    s.items.insert(2, Entry { data: Data::Image { w: 1920, h: 1024, dib: Arc::new(Vec::new()), thumb: Some(Arc::new(pm)) }, at: t });
}
