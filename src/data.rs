//! Data models (weather, Claude quotas) and JSON parsing.
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Default)]
pub struct Hour {
    pub h: i32,
    pub t: f64,
    pub code: i32,
    pub day: bool,
    pub pop: i32,
}
#[derive(Clone, Default)]
pub struct DayF {
    pub name: String,
    pub code: i32,
    pub max: f64,
    pub min: f64,
    pub pop: i32,
}
#[derive(Clone, Default)]
pub struct Air {
    pub eaqi: f64,
    pub usaqi: f64,
    pub pm25: f64,
    pub pm10: f64,
    pub no2: f64,
    pub o3: f64,
    pub so2: f64,
}
#[derive(Clone, Default)]
pub struct Weather {
    pub t: f64,
    pub code: i32,
    pub day: bool,
    pub min: f64,
    pub max: f64,
    pub pop: i32,
    pub aqi: Option<f64>,
    pub feels: f64,
    pub hum: i32,
    pub wind: f64,
    pub wdir: f64,
    pub rain: f64,
    pub uv: f64,
    pub sunrise: String,
    pub sunset: String,
    pub hours: Vec<Hour>,
    pub days: Vec<DayF>,
    pub air: Option<Air>,
}

#[derive(Clone, Default)]
pub struct Prof {
    pub session: Option<(f64, i64)>, // percentage, reset time (epoch s)
    pub week: Option<(f64, i64)>,
    pub error: String,
}

#[derive(Clone, Default)]
pub struct Quota {
    pub active: String,
    pub perso: Prof,
    pub backup: Prof,
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// "2026-12-02T22:40:00.963854+00:00" -> seconds since 1970 (UTC)
pub fn parse_iso(s: &str) -> Option<i64> {
    let n = |a: usize, l: usize| -> Option<i64> { s.get(a..a + l)?.parse().ok() };
    let (y, mo, d, h, mi, se) = (n(0, 4)?, n(5, 2)?, n(8, 2)?, n(11, 2)?, n(14, 2)?, n(17, 2)?);
    let mut off = 0i64;
    if let Some(rest) = s.get(19..) {
        if let Some(p) = rest.rfind(|c| c == '+' || c == '-') {
            let sign = if &rest[p..p + 1] == "-" { -1 } else { 1 };
            let hh: i64 = rest.get(p + 1..p + 3).and_then(|x| x.parse().ok()).unwrap_or(0);
            let mm: i64 = rest.get(p + 4..p + 6).and_then(|x| x.parse().ok()).unwrap_or(0);
            off = sign * (hh * 3600 + mm * 60);
        }
    }
    Some(days_from_civil(y, mo, d) * 86400 + h * 3600 + mi * 60 + se - off)
}

fn limit(v: &Value) -> Option<(f64, i64)> {
    let pct = v.get("pct")?.as_f64()?;
    let reset = v.get("resets").and_then(|r| r.as_str()).and_then(parse_iso).unwrap_or(0);
    Some((pct, reset))
}

fn prof(v: Option<&Value>) -> Prof {
    let Some(v) = v else { return Prof::default() };
    Prof {
        session: v.get("session").and_then(limit),
        week: v.get("week").and_then(limit),
        error: v.get("error").and_then(|e| e.as_str()).unwrap_or("").to_string(),
    }
}

pub fn parse_quota(body: &str) -> Option<Quota> {
    let v: Value = serde_json::from_str(body).ok()?;
    let p = v.get("profiles")?;
    Some(Quota {
        active: v.get("active").and_then(|a| a.as_str()).unwrap_or("").to_string(),
        perso: prof(p.get("perso")),
        backup: prof(p.get("backup")),
    })
}

pub fn weekday_fr(days: i64) -> &'static str {
    // 1970-01-01 was a Thursday
    ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][((days + 4).rem_euclid(7)) as usize]
}

fn ymd(s: &str) -> Option<i64> {
    let n = |a: usize, l: usize| -> Option<i64> { s.get(a..a + l)?.parse().ok() };
    Some(days_from_civil(n(0, 4)?, n(5, 2)?, n(8, 2)?))
}

pub fn parse_weather(forecast: &str, air: Option<&str>) -> Option<Weather> {
    let v: Value = serde_json::from_str(forecast).ok()?;
    let c = v.get("current")?;
    let d = v.get("daily")?;
    let hr = v.get("hourly");
    let f = |o: &Value, k: &str| o.get(k).and_then(|x| x.as_f64());
    let first = |k: &str| d.get(k).and_then(|a| a.get(0)).and_then(|x| x.as_f64());
    let airv = air.and_then(|a| serde_json::from_str::<Value>(a).ok()).and_then(|a| a.get("current").cloned());
    let air = airv.as_ref().and_then(|a| {
        Some(Air { eaqi: f(a, "european_aqi")?, usaqi: f(a, "us_aqi").unwrap_or(0.0), pm25: f(a, "pm2_5").unwrap_or(0.0), pm10: f(a, "pm10").unwrap_or(0.0), no2: f(a, "nitrogen_dioxide").unwrap_or(0.0), o3: f(a, "ozone").unwrap_or(0.0), so2: f(a, "sulphur_dioxide").unwrap_or(0.0) })
    });
    // next 24 hours
    let mut hours = Vec::new();
    if let Some(h) = hr {
        let times = h.get("time").and_then(|t| t.as_array());
        let now_h = c.get("time").and_then(|t| t.as_str()).map(|t| t.get(0..13).unwrap_or("").to_string()).unwrap_or_default();
        if let Some(times) = times {
            let i0 = times.iter().position(|t| t.as_str().map(|s| s.starts_with(&now_h)).unwrap_or(false)).unwrap_or(0);
            for i in i0..(i0 + 24).min(times.len()) {
                let g = |k: &str| h.get(k).and_then(|a| a.get(i)).and_then(|x| x.as_f64());
                let hh = times[i].as_str().and_then(|s| s.get(11..13)).and_then(|x| x.parse().ok()).unwrap_or(0);
                hours.push(Hour { h: hh, t: g("temperature_2m").unwrap_or(0.0), code: g("weather_code").unwrap_or(0.0) as i32, day: g("is_day").unwrap_or(1.0) > 0.5, pop: g("precipitation_probability").unwrap_or(0.0) as i32 });
            }
        }
    }
    // 7 days
    let mut days = Vec::new();
    if let Some(times) = d.get("time").and_then(|t| t.as_array()) {
        for (i, t) in times.iter().enumerate() {
            let g = |k: &str| d.get(k).and_then(|a| a.get(i)).and_then(|x| x.as_f64());
            let name = if i == 0 { "Today".to_string() } else { t.as_str().and_then(ymd).map(|dd| weekday_fr(dd).to_string()).unwrap_or_default() };
            days.push(DayF { name, code: g("weather_code").unwrap_or(0.0) as i32, max: g("temperature_2m_max").unwrap_or(0.0), min: g("temperature_2m_min").unwrap_or(0.0), pop: g("precipitation_probability_max").unwrap_or(0.0) as i32 });
        }
    }
    let hm = |k: &str| d.get(k).and_then(|a| a.get(0)).and_then(|x| x.as_str()).and_then(|s| s.get(11..16)).unwrap_or("--:--").to_string();
    Some(Weather {
        t: c.get("temperature_2m")?.as_f64()?,
        code: c.get("weather_code")?.as_i64()? as i32,
        day: c.get("is_day").and_then(|x| x.as_i64()).unwrap_or(1) == 1,
        min: first("temperature_2m_min")?,
        max: first("temperature_2m_max")?,
        pop: first("precipitation_probability_max").unwrap_or(0.0) as i32,
        aqi: air.as_ref().map(|a| a.eaqi),
        feels: f(c, "apparent_temperature").unwrap_or(0.0),
        hum: f(c, "relative_humidity_2m").unwrap_or(0.0) as i32,
        wind: f(c, "wind_speed_10m").unwrap_or(0.0),
        wdir: f(c, "wind_direction_10m").unwrap_or(0.0),
        rain: first("precipitation_sum").unwrap_or(0.0),
        uv: first("uv_index_max").unwrap_or(0.0),
        sunrise: hm("sunrise"),
        sunset: hm("sunset"),
        hours,
        days,
        air,
    })
}

// ---- calendar ----
pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}
pub fn days_of(y: i64, m: i64, d: i64) -> i64 {
    days_from_civil(y, m, d)
}
/// ISO week number of a day (days since 1970).
pub fn iso_week(days: i64) -> i64 {
    let wd = (days + 3).rem_euclid(7); // Monday = 0
    let thursday = days - wd + 3;
    let (y, _, _) = civil_from_days(thursday);
    (thursday - days_from_civil(y, 1, 1)) / 7 + 1
}
pub fn month_name(m: i64) -> &'static str {
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"][(m - 1).clamp(0, 11) as usize]
}
/// French public holidays of a year: (days since 1970, name).
pub fn holidays_fr(y: i64) -> Vec<(i64, &'static str)> {
    // Easter (Meeus/Jones/Butcher algorithm)
    let a = y % 19;
    let b = y / 100;
    let c = y % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = (h + l - 7 * m + 114) % 31 + 1;
    let easter = days_from_civil(y, month, day);
    vec![
        (days_from_civil(y, 1, 1), "New Year's Day"),
        (easter + 1, "Easter Monday"),
        (days_from_civil(y, 5, 1), "Labour Day"),
        (days_from_civil(y, 5, 8), "Victory in Europe Day"),
        (easter + 39, "Ascension"),
        (easter + 50, "Whit Monday"),
        (days_from_civil(y, 7, 14), "Bastille Day"),
        (days_from_civil(y, 8, 15), "Assumption Day"),
        (days_from_civil(y, 11, 1), "All Saints' Day"),
        (days_from_civil(y, 11, 11), "Armistice Day 1918"),
        (days_from_civil(y, 12, 25), "Christmas"),
    ]
}

// ---- Claude usage (API-equivalent estimate) ----
#[derive(Clone, Default)]
pub struct ModelCost {
    pub name: String,
    pub cost: f64,
}
#[derive(Clone, Default)]
pub struct DayCost {
    pub label: String,
    pub cost: f64,
    pub today: bool,
}
#[derive(Clone, Default)]
pub struct SessionCost {
    pub topic: String,
    pub project: String,
    pub last: String,
    pub model: String,
    pub cost: f64,
}
#[derive(Clone, Default)]
pub struct PeriodUsage {
    pub cost: f64,
    pub out: f64,
    pub turns: i64,
    pub models: Vec<ModelCost>,
    pub days: Vec<DayCost>,
    pub sessions: Vec<SessionCost>,
}
#[derive(Clone, Default)]
pub struct Usage {
    pub p: [PeriodUsage; 3], // 1 day, 7 days, 30 days
}

/// API prices in $ per million tokens: input, output, cache write, cache read.
fn price(m: &str) -> [f64; 4] {
    const T: [(&str, [f64; 4]); 18] = [
        ("claude-fable-5-1", [10.0, 50.0, 12.5, 0.25]),
        ("claude-mythos-5-1", [10.0, 50.0, 12.5, 0.25]),
        ("claude-opus-5-5", [4.0, 20.0, 5.0, 0.2]),
        ("claude-opus-5", [5.0, 25.0, 6.25, 0.5]),
        ("claude-sonnet-5-5", [2.0, 10.0, 2.5, 0.2]),
        ("claude-sonnet-5", [2.0, 10.0, 2.5, 0.2]),
        ("claude-haiku-5-5", [0.1, 0.5, 0.125, 0.01]),
        ("claude-fable-5", [10.0, 50.0, 12.5, 1.0]),
        ("claude-mythos-5", [10.0, 50.0, 12.5, 1.0]),
        ("claude-opus-4", [5.0, 25.0, 6.25, 0.5]),
        ("claude-sonnet-4", [3.0, 15.0, 3.75, 0.3]),
        ("claude-haiku-4", [1.0, 5.0, 1.25, 0.1]),
        ("fable", [10.0, 50.0, 12.5, 1.0]),
        ("mythos", [10.0, 50.0, 12.5, 1.0]),
        ("opus", [5.0, 25.0, 6.25, 0.5]),
        ("sonnet", [3.0, 15.0, 3.75, 0.3]),
        ("haiku", [1.0, 5.0, 1.25, 0.1]),
        ("", [3.0, 15.0, 3.75, 0.3]),
    ];
    let l = m.to_lowercase();
    for (k, p) in T.iter() {
        if !k.is_empty() && (l == *k || l.starts_with(k)) {
            return *p;
        }
    }
    for (k, p) in T.iter().skip(12) {
        if l.contains(k) {
            return *p;
        }
    }
    T[17].1
}

fn cost_of(m: &str, i: f64, o: f64, cr: f64, cc: f64) -> f64 {
    let p = price(m);
    (i * p[0] + o * p[1] + cc * p[2] + cr * p[3]) / 1e6
}

pub fn model_name(m: &str) -> String {
    // claude-opus-5-5 -> Opus 5.5
    let parts: Vec<&str> = m.split('-').collect();
    if parts.len() >= 4 && parts[0] == "claude" {
        let mut n = parts[1].to_string();
        if let Some(f) = n.get_mut(0..1) {
            f.make_ascii_uppercase();
        }
        return format!("{} {}.{}", n, parts[2], parts[3]);
    }
    m.to_string()
}

pub fn parse_usage(body: &str, today: (i64, i64, i64)) -> Option<Usage> {
    let v: Value = serde_json::from_str(body).ok()?;
    let rows = v.get("daily_by_model")?.as_array()?;
    let sess = v.get("sessions_all").and_then(|s| s.as_array());
    let t0 = days_from_civil(today.0, today.1, today.2);
    let ds = |d: i64| {
        let (y, m, dd) = civil_from_days(d);
        format!("{:04}-{:02}-{:02}", y, m, dd)
    };
    let num = |r: &Value, k: &str| r.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
    let mut out = Usage::default();
    for (pi, (nd_back, ndays)) in [(1i64, 1i64), (7, 7), (30, 30)].iter().enumerate() {
        let start = ds(t0 - (nd_back - 1));
        let mut pu = PeriodUsage::default();
        let mut bym: Vec<(String, f64)> = Vec::new();
        for r in rows {
            let day = r.get("day").and_then(|d| d.as_str()).unwrap_or("");
            if day < start.as_str() {
                continue;
            }
            let model = r.get("model").and_then(|m| m.as_str()).unwrap_or("");
            let c = cost_of(model, num(r, "input"), num(r, "output"), num(r, "cache_read"), num(r, "cache_creation"));
            pu.cost += c;
            pu.out += num(r, "output");
            pu.turns += num(r, "turns") as i64;
            let mn = model_name(model);
            if let Some(e) = bym.iter_mut().find(|e| e.0 == mn) {
                e.1 += c;
            } else {
                bym.push((mn, c));
            }
        }
        bym.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        pu.models = bym.into_iter().take(4).map(|(name, cost)| ModelCost { name, cost }).collect();
        for k in (0..*ndays).rev() {
            let d = t0 - k;
            let dstr = ds(d);
            let mut dc = 0.0;
            for r in rows {
                if r.get("day").and_then(|x| x.as_str()) == Some(dstr.as_str()) {
                    dc += cost_of(r.get("model").and_then(|m| m.as_str()).unwrap_or(""), num(r, "input"), num(r, "output"), num(r, "cache_read"), num(r, "cache_creation"));
                }
            }
            let (_, _, dd) = civil_from_days(d);
            let label = if *ndays <= 7 {
                if k == 0 { "Today".to_string() } else { weekday_fr(d).to_string() }
            } else if k == 0 || dd % 5 == 0 {
                dd.to_string()
            } else {
                String::new()
            };
            pu.days.push(DayCost { label, cost: dc, today: k == 0 });
        }
        if let Some(ss) = sess {
            let mut v: Vec<SessionCost> = ss
                .iter()
                .filter(|s| s.get("last_date").and_then(|d| d.as_str()).unwrap_or("") >= start.as_str())
                .map(|s| SessionCost {
                    topic: s.get("topic").and_then(|t| t.as_str()).filter(|t| !t.is_empty()).unwrap_or("(untitled session)").to_string(),
                    project: s.get("project").and_then(|t| t.as_str()).unwrap_or("").to_string(),
                    last: s.get("last").and_then(|t| t.as_str()).unwrap_or("").to_string(),
                    model: model_name(s.get("model").and_then(|m| m.as_str()).unwrap_or("")),
                    cost: cost_of(s.get("model").and_then(|m| m.as_str()).unwrap_or(""), num(s, "input"), num(s, "output"), num(s, "cache_read"), num(s, "cache_creation")),
                })
                .collect();
            v.sort_by(|a, b| b.cost.partial_cmp(&a.cost).unwrap_or(std::cmp::Ordering::Equal));
            v.truncate(4);
            pu.sessions = v;
        }
        out.p[pi] = pu;
    }
    Some(out)
}

pub fn money(usd: f64, rate: f64) -> String {
    if rate > 0.0 {
        let v = usd * rate;
        if v > 0.0 && v < 0.01 {
            return "< 0,01 €".into();
        }
        format!("{:.2} €", v)
    } else {
        format!("${:.2}", usd)
    }
}

pub fn aqi_label(a: f64) -> (&'static str, &'static str) {
    if a < 20.0 {
        ("Good", "Clean air: enjoy it, no restrictions.")
    } else if a < 40.0 {
        ("Fair", "Acceptable quality. Very sensitive people may feel some discomfort.")
    } else if a < 60.0 {
        ("Moderate", "Sensitive people: limit intense outdoor exercise.")
    } else if a < 80.0 {
        ("Poor", "Avoid long outdoor exercise; air rooms briefly.")
    } else if a < 100.0 {
        ("Very poor", "Stay indoors if you can, avoid outdoor sport.")
    } else {
        ("Extremely poor", "Avoid going out; keep windows shut, an air purifier helps.")
    }
}

// ---- presentation ----
pub fn pct_color(p: f64) -> &'static str {
    if p >= 90.0 {
        "#E5484D"
    } else if p >= 70.0 {
        "#E0A030"
    } else {
        "#3DBE7A"
    }
}

pub fn aqi_color(a: f64) -> &'static str {
    const C: [&str; 6] = ["#50F0E6", "#50CCAA", "#F0E641", "#FF5050", "#C0306A", "#A855B5"];
    let lv = [20.0, 40.0, 60.0, 80.0, 100.0].iter().filter(|t| a >= **t).count();
    C[lv]
}

pub fn reset_short(reset: i64) -> String {
    let s = reset - now();
    if reset == 0 {
        return String::new();
    }
    if s <= 0 {
        return "reset".into();
    }
    if s < 86400 {
        format!("{}h{:02}", s / 3600, (s % 3600) / 60)
    } else {
        format!("{}j{}h", s / 86400, (s % 86400) / 3600)
    }
}

pub fn wx_desc(code: i32) -> &'static str {
    match code {
        0 => "Clear",
        1 => "Mostly clear",
        2 => "Partly cloudy",
        3 => "Overcast",
        45 | 48 => "Fog",
        51 | 53 | 55 => "Drizzle",
        56 | 57 => "Freezing drizzle",
        61 => "Light rain",
        63 => "Rain",
        65 => "Heavy rain",
        66 | 67 => "Freezing rain",
        71 => "Light snow",
        73 => "Snow",
        75 => "Heavy snow",
        77 => "Snow grains",
        80 => "Light showers",
        81 => "Showers",
        82 => "Heavy showers",
        85 | 86 => "Snow showers",
        95 => "Thunderstorm",
        96 | 99 => "Thunderstorm with hail",
        _ => "",
    }
}
