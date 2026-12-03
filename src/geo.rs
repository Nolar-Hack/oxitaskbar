//! Weather location: city search (Open-Meteo geocoding, also by postcode),
//! precise Windows position (location service), or approximate position from the IP address.
use crate::*;
use pop::{button, frame, PAct};

#[derive(Clone)]
pub struct Place {
    pub name: String,
    pub detail: String,
    pub lat: f64,
    pub lon: f64,
}

pub struct St {
    pub query: String,
    pub results: Vec<Place>,
    pub loading: bool,
    pub status: String,
    gen: u32,
}
pub static ST: Mutex<St> = Mutex::new(St { query: String::new(), results: Vec::new(), loading: false, status: String::new(), gen: 0 });

pub const SIZE: (i32, i32) = (440, 430);

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{:02X}", b),
        })
        .collect()
}

fn search(q: String, gen: u32) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(350));
        if ST.lock().unwrap().gen != gen {
            return; // the user is still typing
        }
        let url = format!("https://geocoding-api.open-meteo.com/v1/search?name={}&count=7&language=en&format=json", enc(q.trim()));
        let res = net::get(&url, 8000).and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok());
        let mut out = Vec::new();
        if let Some(arr) = res.as_ref().and_then(|v| v["results"].as_array()) {
            for r in arr {
                let (Some(lat), Some(lon)) = (r["latitude"].as_f64(), r["longitude"].as_f64()) else { continue };
                let mut d: Vec<String> = Vec::new();
                // most telling postcode: the one typed, otherwise the first without CEDEX
                let pcs: Vec<&str> = r["postcodes"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
                let qd = q.trim();
                let pc = pcs.iter().find(|p| !qd.is_empty() && qd.chars().all(|c| c.is_ascii_digit()) && p.starts_with(qd)).or_else(|| pcs.iter().find(|p| !p.contains("CEDEX")));
                if let Some(pc) = pc {
                    d.push(pc.to_string());
                }
                for k in ["admin2", "admin1", "country"] {
                    if let Some(x) = r[k].as_str() {
                        if !d.iter().any(|e| e == x) {
                            d.push(x.to_string());
                        }
                    }
                }
                out.push(Place { name: r["name"].as_str().unwrap_or("").to_string(), detail: d.join(" · "), lat, lon });
            }
        }
        let mut s = ST.lock().unwrap();
        if s.gen == gen {
            s.status = if res.is_none() { "Search failed (no connection?)".into() } else if out.is_empty() { "No place found".into() } else { String::new() };
            s.results = out;
            s.loading = false;
        }
        drop(s);
        unsafe { pop::refresh_open() };
    });
}

pub fn chr(ch: u32) {
    let mut s = ST.lock().unwrap();
    match ch {
        8 => {
            s.query.pop();
        }
        13 | 27 => return,
        c if c >= 32 => {
            if let Some(c) = char::from_u32(c) {
                if s.query.chars().count() < 40 {
                    s.query.push(c);
                }
            }
        }
        _ => return,
    }
    s.gen += 1;
    let (q, gen) = (s.query.clone(), s.gen);
    if q.trim().chars().count() >= 2 {
        s.loading = true;
        drop(s);
        search(q, gen);
    } else {
        s.results.clear();
        s.loading = false;
        s.status.clear();
    }
}

/// Enter: first result.
pub unsafe fn enter() {
    let first = ST.lock().unwrap().results.first().cloned();
    if let Some(p) = first {
        choose(p);
    }
}

unsafe fn choose(p: Place) {
    {
        let mut c = CFG.lock().unwrap();
        c.lat = Some(p.lat);
        c.lon = Some(p.lon);
        c.city = p.name.clone();
    }
    save_cfg();
    pop::close(0);
    trigger_refresh();
    extra::toast(&format!("Weather: {}", p.name), None);
}

pub unsafe fn open() {
    {
        let mut s = ST.lock().unwrap();
        s.query.clear();
        s.results.clear();
        s.status.clear();
        s.loading = false;
    }
    pop::toggle_panel(Panel::City, Act::Weather);
}

/// Town name for coordinates (keyless service).
fn reverse(lat: f64, lon: f64) -> Option<String> {
    let b = net::get(&format!("https://api.bigdatacloud.net/data/reverse-geocode-client?latitude={lat}&longitude={lon}&localityLanguage=en"), 8000)?;
    let v: serde_json::Value = serde_json::from_str(&b).ok()?;
    ["city", "locality"].iter().find_map(|k| v[*k].as_str().filter(|s| !s.is_empty()).map(|s| s.to_string()))
}

/// Precise position through the Windows location service.
pub fn locate_windows() {
    ST.lock().unwrap().status = "Locating…".into();
    unsafe { pop::refresh_open() };
    std::thread::spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let pos = (|| -> Option<(f64, f64)> {
            use windows::Devices::Geolocation::Geolocator;
            let g = Geolocator::new().ok()?;
            let p = g.GetGeopositionAsync().ok()?.join().ok()?;
            let b = p.Coordinate().ok()?.Point().ok()?.Position().ok()?;
            Some((b.Latitude, b.Longitude))
        })();
        match pos {
            Some((lat, lon)) => {
                let city = reverse(lat, lon).unwrap_or_else(|| "My location".into());
                {
                    let mut c = CFG.lock().unwrap();
                    c.lat = Some(lat);
                    c.lon = Some(lon);
                    c.city = city.clone();
                }
                save_cfg();
                ST.lock().unwrap().status.clear();
                if POPS.lock().unwrap()[0].panel == Some(Panel::City) {
                    pop::close(0);
                }
                trigger_refresh();
                extra::toast(&format!("Weather: {} (Windows location)", city), None);
            }
            None => {
                ST.lock().unwrap().status = "Windows location unavailable: turn on location (Settings › Privacy)".into();
                pop::refresh_open();
            }
        }
    });
}

/// Back to the approximate position from the IP address.
pub unsafe fn use_ip() {
    {
        let mut c = CFG.lock().unwrap();
        c.lat = None;
        c.lon = None;
    }
    save_cfg();
    pop::close(0);
    trigger_refresh();
}

pub fn draw_panel(c: &mut Canvas, w: f32, h: f32, hover: Option<PAct>, rects: &mut Vec<(Rect4, PAct)>) {
    frame(c, w, h);
    let city = CFG.lock().unwrap().city.clone();
    c.text_box("Weather location", 16.0, true, hex(text()), 20.0, 12.0, w - 40.0, 24.0, Align::Left);
    c.text_box(&format!("Currently: {}", if city.is_empty() { "unknown" } else { &city }), 11.0, false, hex(muted()), 20.0, 36.0, w - 40.0, 16.0, Align::Left);
    let s = ST.lock().unwrap();
    // input field
    let (fx, fy, fw, fh) = (20.0, 62.0, w - 40.0, 38.0);
    c.fill_rrect(fx, fy, fw, fh, 10.0, hex(ov()), 0.08);
    c.stroke_rrect(fx + 0.5, fy + 0.5, fw - 1.0, fh - 1.0, 10.0, hex(accent()), 0.8, 1.2);
    c.text_box("\u{E721}", 13.0, false, hex(accent()), fx + 6.0, fy, 26.0, fh, Align::Center);
    if s.query.is_empty() {
        c.text_box("City or postcode (e.g. London, SW1A)", 12.5, false, hex(muted()), fx + 34.0, fy, fw - 40.0, fh, Align::Left);
    } else {
        c.text_box(&s.query, 13.0, false, hex(text()), fx + 34.0, fy, fw - 40.0, fh, Align::Left);
        let tw = c.measure(&s.query, 13.0, false);
        c.fill_rrect(fx + 35.0 + tw, fy + 10.0, 1.5, fh - 20.0, 0.5, hex(accent()), 1.0);
    }
    let mut y = fy + fh + 10.0;
    if s.loading && s.results.is_empty() {
        c.text_box("Searching…", 11.5, false, hex(muted()), 24.0, y, w - 48.0, 20.0, Align::Left);
    }
    for (i, p) in s.results.iter().enumerate().take(7) {
        let hv = hover == Some(PAct::CityPick(i));
        if hv || i == 0 {
            c.fill_rrect(14.0, y, w - 28.0, 34.0, 8.0, hex(if hv { accent() } else { ov() }), if hv { 0.16 } else { 0.05 });
        }
        c.text_box(&c.fit(&p.name, 12.5, true, 170.0), 12.5, true, hex(text()), 26.0, y, 170.0, 34.0, Align::Left);
        c.text_box(&c.fit(&p.detail, 10.5, false, w - 230.0), 10.5, false, hex(muted()), 200.0, y, w - 220.0, 34.0, Align::Left);
        rects.push((Rect4 { x: 14.0, y, w: w - 28.0, h: 34.0 }, PAct::CityPick(i)));
        y += 36.0;
    }
    if !s.status.is_empty() {
        c.text_box(&c.fit(&s.status, 11.0, false, w - 40.0), 11.0, false, hex("#F5A524"), 20.0, h - 82.0, w - 40.0, 18.0, Align::Left);
    }
    drop(s);
    let by = h - 52.0;
    let bw = button(c, rects, 20.0, by, "My location (Windows)", PAct::CityLocate, hover, true);
    button(c, rects, 20.0 + bw + 10.0, by, "Location from IP", PAct::CityIp, hover, false);
}

pub unsafe fn action(a: PAct) {
    match a {
        PAct::CityPick(i) => {
            let p = ST.lock().unwrap().results.get(i).cloned();
            if let Some(p) = p {
                choose(p);
            }
        }
        PAct::CityLocate => locate_windows(),
        PAct::CityIp => use_ip(),
        _ => {}
    }
}
