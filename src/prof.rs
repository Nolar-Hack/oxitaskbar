//! Light profiling (OXITASKBAR_PROF=1): CPU time per section, written to prof.txt every 30 s.
use crate::*;
use windows::Win32::System::Threading::{GetCurrentThread, GetThreadTimes};

static ON: OnceLock<bool> = OnceLock::new();
static ACC: Mutex<Vec<(&'static str, f64, u32)>> = Mutex::new(Vec::new());
static LAST: Mutex<Option<Instant>> = Mutex::new(None);

pub fn on() -> bool {
    *ON.get_or_init(|| std::env::var("OXITASKBAR_PROF").is_ok())
}

/// CPU time of the current thread, in ms.
pub fn cpu_ms() -> f64 {
    if !on() {
        return 0.0;
    }
    unsafe {
        let (mut a, mut b, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        let _ = GetThreadTimes(GetCurrentThread(), &mut a, &mut b, &mut k, &mut u);
        let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) as f64 / 10000.0;
        ft(k) + ft(u)
    }
}

pub fn add(name: &'static str, since: f64) {
    if !on() {
        return;
    }
    let d = cpu_ms() - since;
    {
        let mut a = ACC.lock().unwrap();
        match a.iter_mut().find(|e| e.0 == name) {
            Some(e) => {
                e.1 += d;
                e.2 += 1;
            }
            None => a.push((name, d, 1)),
        }
    }
    let mut l = LAST.lock().unwrap();
    let now = Instant::now();
    let t0 = *l.get_or_insert(now);
    let el = now.duration_since(t0).as_secs_f64();
    if el >= 30.0 {
        *l = Some(now);
        let mut a = ACC.lock().unwrap();
        let mut line = format!("--- {:.0} s, CPU time per section (total ms / calls):\n", el);
        a.sort_by(|x, y| y.1.partial_cmp(&x.1).unwrap_or(std::cmp::Ordering::Equal));
        for (n, ms, c) in a.iter() {
            line += &format!("  {:<22} {:>8.1} ms  {:>5}  ({:.2} % of one core)\n", n, ms, c, ms / el / 10.0);
        }
        a.clear();
        let _ = std::fs::OpenOptions::new().create(true).append(true).open(std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("prof.txt"))).unwrap_or_default()).and_then(|mut f| std::io::Write::write_all(&mut f, line.as_bytes()));
    }
}
