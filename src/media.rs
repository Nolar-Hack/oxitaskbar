//! Player: Windows media session (Spotify, browsers, Netflix, YouTube…) through the
//! GlobalSystemMediaTransportControls API: title, artist, cover, progress, controls.
use crate::*;
use std::time::Instant;
use windows::Media::Control::*;
use windows::Storage::Streams::DataReader;
use windows::Win32::Graphics::Imaging::*;

#[derive(Clone, Default)]
pub struct MState {
    pub active: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub app: String,
    pub playing: bool,
    pub pos: f64,
    pub dur: f64,
    pub at: Option<Instant>,
    pub art: Option<Arc<Pixmap>>,
}
pub static MS: Mutex<MState> = Mutex::new(MState { active: false, title: String::new(), artist: String::new(), album: String::new(), app: String::new(), playing: false, pos: 0.0, dur: 0.0, at: None, art: None });
static CHANGED: AtomicBool = AtomicBool::new(false);
static TX: Mutex<Option<mpsc::Sender<u8>>> = Mutex::new(None);

unsafe fn decode(bytes: &[u8]) -> Option<Pixmap> {
    let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
    let st = f.CreateStream().ok()?;
    st.InitializeFromMemory(bytes).ok()?;
    let dec = f.CreateDecoderFromStream(&st, std::ptr::null(), WICDecodeMetadataCacheOnLoad).ok()?;
    let fr = dec.GetFrame(0).ok()?;
    let conv = f.CreateFormatConverter().ok()?;
    conv.Initialize(&fr, &GUID_WICPixelFormat32bppPRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
    let (mut w, mut h) = (0u32, 0u32);
    conv.GetSize(&mut w, &mut h).ok()?;
    if w == 0 || h == 0 || w > 4096 || h > 4096 {
        return None;
    }
    let mut buf = vec![0u8; (w * h * 4) as usize];
    conv.CopyPixels(std::ptr::null(), w * 4, &mut buf).ok()?;
    let src = Pixmap::from_vec(buf, IntSize::from_wh(w, h)?)?;
    // scaled down to 128 px (memory)
    let s = 128.0 / w.max(h) as f32;
    if s >= 1.0 {
        return Some(src);
    }
    let (nw, nh) = (((w as f32) * s).round().max(1.0) as u32, ((h as f32) * s).round().max(1.0) as u32);
    let mut dst = Pixmap::new(nw, nh)?;
    let paint = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() };
    dst.draw_pixmap(0, 0, src.as_ref(), &paint, tiny_skia::Transform::from_scale(s, s), None);
    Some(dst)
}

fn art_of(props: &GlobalSystemMediaTransportControlsSessionMediaProperties) -> Option<Pixmap> {
    let r = props.Thumbnail().ok()?;
    let stream = r.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()? as u32;
    if size == 0 || size > 8_000_000 {
        return None;
    }
    let rd = DataReader::CreateDataReader(&stream).ok()?;
    rd.LoadAsync(size).ok()?.join().ok()?;
    let mut buf = vec![0u8; size as usize];
    rd.ReadBytes(&mut buf).ok()?;
    unsafe { decode(&buf) }
}

fn app_name(id: &str) -> String {
    let l = id.to_lowercase();
    for (k, n) in [("spotify", "Spotify"), ("msedge", "Microsoft Edge"), ("chrome", "Chrome"), ("brave", "Brave"), ("firefox", "Firefox"), ("vlc", "VLC"), ("zunemusic", "Media player"), ("netflix", "Netflix"), ("deezer", "Deezer"), ("music", "Music")] {
        if l.contains(k) {
            return n.to_string();
        }
    }
    id.split(['!', '\\', '.']).find(|s| !s.is_empty()).unwrap_or(id).to_string()
}

/// Dedicated thread (MTA): queries the media session and runs the commands.
pub fn start() {
    let (tx, rx) = mpsc::channel::<u8>();
    *TX.lock().unwrap() = Some(tx);
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mgr = loop {
            if let Ok(m) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().and_then(|a| a.join()) {
                break m;
            }
            std::thread::sleep(Duration::from_secs(10));
        };
        let mut last_key = String::new();
        loop {
            let cmd = rx.recv_timeout(Duration::from_millis(1500)).ok();
            let sess = mgr.GetCurrentSession().ok();
            if let (Some(c), Some(s)) = (cmd, sess.as_ref()) {
                let _ = match c {
                    0 => s.TryTogglePlayPauseAsync().and_then(|a| a.join()),
                    1 => s.TrySkipNextAsync().and_then(|a| a.join()),
                    2 => s.TrySkipPreviousAsync().and_then(|a| a.join()),
                    3 => s.TryPauseAsync().and_then(|a| a.join()),
                    _ => Ok(false),
                };
                std::thread::sleep(Duration::from_millis(250));
            }
            let mut st = MState::default();
            if let Some(s) = sess.as_ref() {
                st.active = true;
                st.app = s.SourceAppUserModelId().map(|h| app_name(&h.to_string())).unwrap_or_default();
                if let Ok(p) = s.GetPlaybackInfo() {
                    st.playing = p.PlaybackStatus().map(|x| x == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing).unwrap_or(false);
                }
                if let Ok(t) = s.GetTimelineProperties() {
                    st.pos = t.Position().map(|d| d.Duration as f64 / 1e7).unwrap_or(0.0);
                    st.dur = t.EndTime().map(|d| d.Duration as f64 / 1e7).unwrap_or(0.0);
                }
                st.at = Some(Instant::now());
                if let Ok(props) = s.TryGetMediaPropertiesAsync().and_then(|a| a.join()) {
                    st.title = props.Title().map(|h| h.to_string()).unwrap_or_default();
                    st.artist = props.Artist().map(|h| h.to_string()).unwrap_or_default();
                    st.album = props.AlbumTitle().map(|h| h.to_string()).unwrap_or_default();
                    let key = format!("{}|{}|{}", st.app, st.title, st.artist);
                    if key != last_key {
                        last_key = key;
                        st.art = art_of(&props).map(Arc::new);
                    } else {
                        st.art = MS.lock().unwrap().art.clone();
                    }
                }
                if st.title.is_empty() {
                    st.title = st.app.clone();
                }
            }
            let ch = {
                let g = MS.lock().unwrap();
                g.active != st.active || g.title != st.title || g.artist != st.artist || g.playing != st.playing || (g.pos - st.pos).abs() > 3.0 || g.art.is_some() != st.art.is_some()
            };
            *MS.lock().unwrap() = st;
            if ch {
                CHANGED.store(true, Relaxed);
                notify();
            }
        }
    });
}

pub fn action(c: u8) {
    if let Some(t) = TX.lock().unwrap().as_ref() {
        let _ = t.send(c);
    }
    // immediate visual feedback for play/pause
    if c == 0 {
        let mut g = MS.lock().unwrap();
        g.playing = !g.playing;
        g.at = Some(Instant::now());
    }
    CHANGED.store(true, Relaxed);
}

pub fn tick() -> bool {
    let playing = MS.lock().unwrap().playing;
    CHANGED.swap(false, Relaxed) || playing
}

pub fn cur_pos(s: &MState) -> f64 {
    let extra = if s.playing { s.at.map(|a| a.elapsed().as_secs_f64()).unwrap_or(0.0) } else { 0.0 };
    (s.pos + extra).min(if s.dur > 0.0 { s.dur } else { f64::MAX })
}

fn tfmt(s: f64) -> String {
    let s = s.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Play (triangle) or pause (two bars) symbol, drawn as vectors.
pub fn play_glyph(c: &mut Canvas, cx: f32, cy: f32, size: f32, playing: bool, colr: &str) {
    if playing {
        let (bw, bh) = (size * 0.26, size * 0.9);
        c.fill_rrect(cx - size * 0.36, cy - bh / 2.0, bw, bh, bw / 3.0, hex(colr), 1.0);
        c.fill_rrect(cx + size * 0.36 - bw, cy - bh / 2.0, bw, bh, bw / 3.0, hex(colr), 1.0);
    } else {
        let h = size * 0.95;
        let x0 = cx - h * 0.32;
        c.fill_poly(&[(x0, cy - h / 2.0), (x0 + h * 0.86, cy), (x0, cy + h / 2.0)], hex(colr), 1.0);
    }
}

// ---------- bar module ----------
pub fn width() -> f32 {
    let a = MS.lock().unwrap().active;
    if a { 232.0 } else if EDIT.load(Relaxed) { 140.0 } else { 0.0 }
}

pub fn draw(c: &mut Canvas, x: f32, w: f32, _hover: Option<Act>, rects: &mut Vec<(Rect4, Act)>) {
    let s = MS.lock().unwrap().clone();
    if !s.active {
        c.text_box("\u{E768}  No media", 11.0, false, hex(muted()), x, ISL_Y, w, ISL_H, Align::Center);
        rects.push((Rect4 { x, y: 0.0, w, h: BAR_H as f32 }, Act::Mod("media")));
        return;
    }
    let hv = hover_k(Act::Mod("media")) > 0.001;
    if hv {
        hover_text(c, x + 4.0, w - 46.0);
    }
    let ax = x + 6.0;
    match &s.art {
        Some(a) => c.image_rrect(a, ax, ISL_Y + 7.0, 30.0, 30.0, 6.0),
        None => {
            c.fill_rrect(ax, ISL_Y + 7.0, 30.0, 30.0, 6.0, hex(accent()), 0.25);
            c.text_box("\u{E8D6}", 13.0, false, hex(accent()), ax, ISL_Y + 7.0, 30.0, 30.0, Align::Center);
        }
    }
    let tx = ax + 38.0;
    let tw = w - (tx - x) - 42.0;
    c.text_box(&s.title, 11.5, true, hex(text()), tx, ISL_Y + 5.0, tw, 17.0, Align::Left);
    let sub = if s.artist.is_empty() { s.app.clone() } else { s.artist.clone() };
    c.text_box(&sub, 10.5, false, hex(muted()), tx, ISL_Y + 21.0, tw, 15.0, Align::Left);
    if s.dur > 0.0 {
        let f = (cur_pos(&s) / s.dur) as f32;
        c.fill_rrect(tx, ISL_Y + 37.0, tw, 2.0, 1.0, hex(ov()), 0.15);
        c.fill_rrect(tx, ISL_Y + 37.0, tw * f.clamp(0.0, 1.0), 2.0, 1.0, hex(accent()), 0.9);
    }
    rects.push((Rect4 { x, y: 0.0, w: w - 38.0, h: BAR_H as f32 }, Act::Mod("media")));
    // play/pause button
    let bx = x + w - 36.0;
    let bh = hover_k(Act::Mod("mediapp")) > 0.001;
    c.circle(bx + 16.0, ISL_Y + ISL_H / 2.0, 14.0, hex(accent()), if bh { 1.0 } else { 0.85 });
    play_glyph(c, bx + 16.0, ISL_Y + ISL_H / 2.0, 10.0, s.playing, on_accent());
    rects.push((Rect4 { x: bx, y: 0.0, w: 36.0, h: BAR_H as f32 }, Act::Mod("mediapp")));
}

pub fn tip() -> Option<String> {
    let s = MS.lock().unwrap().clone();
    if !s.active {
        return Some("Player\nNothing playing".into());
    }
    let who = if s.artist.is_empty() { String::new() } else { format!(" — {}", s.artist) };
    Some(format!("{}{}\n{} · click: details · middle click: previous", s.title, who, s.app))
}

pub unsafe fn click() {
    pop::toggle_panel(Panel::Media, Act::Mod("media"));
}

pub unsafe fn wheel(d: f32) {
    adjust_volume(d * 0.02);
    redraw();
}

pub unsafe fn menu() -> Vec<extra::MItem> {
    use extra::MItem;
    let s = MS.lock().unwrap().clone();
    if !s.active {
        return vec![];
    }
    vec![
        MItem::header(&format!("PLAYER · {}", s.app.to_uppercase())),
        MItem::new(if s.playing { "Pause" } else { "Read" }, 260).g(if s.playing { "\u{E769}" } else { "\u{E768}" }),
        MItem::new("Next track", 261).g("\u{E893}"),
        MItem::new("Previous track", 262).g("\u{E892}"),
        MItem::new("Show the player", 263).g("\u{E8A7}"),
        MItem::sep(),
    ]
}

pub unsafe fn menu_action(id: u32) {
    match id {
        260 => action(0),
        261 => action(1),
        262 => action(2),
        263 => click(),
        _ => {}
    }
}

// ---------- panel ----------
pub const PANEL: (i32, i32) = (420, 214);

pub fn draw_panel(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    let s = MS.lock().unwrap().clone();
    if !s.active {
        c.text_box("Nothing playing", 13.0, false, hex(muted()), 0.0, 0.0, w, h, Align::Center);
        return;
    }
    let (ax, ay, asz) = (18.0, 18.0, 128.0);
    match &s.art {
        Some(a) => c.image_rrect(a, ax, ay, asz, asz, 10.0),
        None => {
            c.fill_rrect(ax, ay, asz, asz, 10.0, hex(accent()), 0.2);
            c.text_box("\u{E8D6}", 40.0, false, hex(accent()), ax, ay, asz, asz, Align::Center);
        }
    }
    let tx = ax + asz + 18.0;
    let tw = w - tx - 18.0;
    c.text_box(&s.app.to_uppercase(), 10.0, true, hex(accent()), tx, 20.0, tw, 16.0, Align::Left);
    let lines = wrap(c, &s.title, 15.0, tw);
    for (i, l) in lines.iter().take(2).enumerate() {
        c.text_box(l, 15.0, true, hex(text()), tx, 38.0 + i as f32 * 20.0, tw, 20.0, Align::Left);
    }
    let ny = 38.0 + lines.len().min(2) as f32 * 20.0 + 2.0;
    c.text_box(&s.artist, 12.0, false, hex(muted()), tx, ny, tw, 18.0, Align::Left);
    if !s.album.is_empty() {
        c.text_box(&s.album, 11.0, false, hex(dim()), tx, ny + 18.0, tw, 16.0, Align::Left);
    }
    // controls
    let cy = ay + asz - 22.0;
    let cx = tx + tw / 2.0;
    for (k, (g, act, big)) in [("\u{E892}", PAct::MediaCtl(2), false), (if s.playing { "\u{E769}" } else { "\u{E768}" }, PAct::MediaCtl(0), true), ("\u{E893}", PAct::MediaCtl(1), false)].iter().enumerate() {
        let bx = cx + (k as f32 - 1.0) * 56.0;
        let r = if *big { 22.0 } else { 17.0 };
        let hv = hover == Some(*act);
        if *big {
            c.circle(bx, cy, r, hex(accent()), if hv { 1.0 } else { 0.9 });
        } else if hv {
            c.circle(bx, cy, r, hex(ov()), 0.12);
        }
        if *big {
            play_glyph(c, bx, cy, 15.0, s.playing, on_accent());
        } else {
            c.text_box(g, 13.0, false, hex(text()), bx - r, cy - r, 2.0 * r, 2.0 * r, Align::Center);
        }
        rects.push((Rect4 { x: bx - r, y: cy - r, w: 2.0 * r, h: 2.0 * r }, *act));
    }
    // progress
    let py = h - 40.0;
    if s.dur > 0.0 {
        let p = cur_pos(&s);
        pbar(c, 18.0, py, w - 36.0, 5.0, (p / s.dur) as f32, accent());
        c.text_box(&tfmt(p), 10.5, false, hex(muted()), 18.0, py + 8.0, 80.0, 16.0, Align::Left);
        c.text_box(&tfmt(s.dur), 10.5, false, hex(muted()), w - 98.0, py + 8.0, 80.0, 16.0, Align::Right);
    } else {
        c.text_box(if s.playing { "Now playing" } else { "Paused" }, 10.5, false, hex(muted()), 18.0, py, w - 36.0, 20.0, Align::Left);
    }
}
