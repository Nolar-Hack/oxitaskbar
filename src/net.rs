//! HTTP(S) requests through WinINet (shipped with Windows: no TLS library to bundle).
use std::ffi::c_void;
use windows::core::PCWSTR;
use windows::Win32::Networking::WinInet::*;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn get(url: &str, timeout_ms: u32) -> Option<String> {
    unsafe {
        let agent = wide("OxiTaskBar/0.1");
        let h = InternetOpenW(PCWSTR(agent.as_ptr()), INTERNET_OPEN_TYPE_PRECONFIG.0, PCWSTR::null(), PCWSTR::null(), 0);
        if h.is_null() {
            return None;
        }
        let t = timeout_ms;
        for opt in [INTERNET_OPTION_CONNECT_TIMEOUT, INTERNET_OPTION_RECEIVE_TIMEOUT, INTERNET_OPTION_SEND_TIMEOUT] {
            let _ = InternetSetOptionW(Some(h as *const c_void), opt, Some(&t as *const u32 as *const c_void), 4);
        }
        let u = wide(url);
        let r = InternetOpenUrlW(h, PCWSTR(u.as_ptr()), None, INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_CACHE_WRITE | INTERNET_FLAG_NO_UI, None);
        if r.is_null() {
            let _ = InternetCloseHandle(h);
            return None;
        }
        let mut out: Vec<u8> = Vec::new();
        let mut buf = [0u8; 16384];
        loop {
            let mut n: u32 = 0;
            if InternetReadFile(r as *const c_void, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, &mut n).is_err() || n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n as usize]);
            if out.len() > 8_000_000 {
                break;
            }
        }
        let _ = InternetCloseHandle(r);
        let _ = InternetCloseHandle(h);
        String::from_utf8(out).ok()
    }
}
