//! Audio devices: list of outputs (speakers, headsets, screens) and inputs (microphones),
//! default device choice (IPolicyConfig interface, the one Windows uses), microphone mute.
#![allow(non_snake_case)] // COM method names imposed by Windows
use crate::*;
use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;

#[derive(Clone)]
pub struct Dev {
    pub id: String,
    pub name: String,
    pub default: bool,
}

#[derive(Clone, Default)]
pub struct Devs {
    pub outs: Vec<Dev>,
    pub ins: Vec<Dev>,
    pub mic_mute: bool,
    pub mic_level: f32,
    pub has_mic: bool,
}
pub static DEVS: Mutex<Devs> = Mutex::new(Devs { outs: Vec::new(), ins: Vec::new(), mic_mute: false, mic_level: 0.0, has_mic: false });

#[windows::core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn GetMixFormat(&self, id: PCWSTR, f: *mut *mut c_void) -> HRESULT;
    fn GetDeviceFormat(&self, id: PCWSTR, d: i32, f: *mut *mut c_void) -> HRESULT;
    fn ResetDeviceFormat(&self, id: PCWSTR) -> HRESULT;
    fn SetDeviceFormat(&self, id: PCWSTR, a: *mut c_void, b: *mut c_void) -> HRESULT;
    fn GetProcessingPeriod(&self, id: PCWSTR, d: i32, a: *mut i64, b: *mut i64) -> HRESULT;
    fn SetProcessingPeriod(&self, id: PCWSTR, a: *mut i64) -> HRESULT;
    fn GetShareMode(&self, id: PCWSTR, m: *mut c_void) -> HRESULT;
    fn SetShareMode(&self, id: PCWSTR, m: *mut c_void) -> HRESULT;
    fn GetPropertyValue(&self, id: PCWSTR, k: *const c_void, v: *mut c_void) -> HRESULT;
    fn SetPropertyValue(&self, id: PCWSTR, k: *const c_void, v: *mut c_void) -> HRESULT;
    fn SetDefaultEndpoint(&self, id: PCWSTR, role: u32) -> HRESULT;
    fn SetEndpointVisibility(&self, id: PCWSTR, vis: i32) -> HRESULT;
}
const CLSID_POLICY: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
const PKEY_FRIENDLY: windows::Win32::Foundation::PROPERTYKEY = windows::Win32::Foundation::PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };

unsafe fn list(en: &IMMDeviceEnumerator, flow: EDataFlow) -> Vec<Dev> {
    let def = en.GetDefaultAudioEndpoint(flow, eConsole).ok().and_then(|d| d.GetId().ok()).and_then(|p| {
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const c_void));
        s
    });
    let mut v = Vec::new();
    let Ok(col) = en.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else { return v };
    let n = col.GetCount().unwrap_or(0);
    for i in 0..n {
        let Ok(d) = col.Item(i) else { continue };
        let Ok(idp) = d.GetId() else { continue };
        let id = idp.to_string().unwrap_or_default();
        CoTaskMemFree(Some(idp.0 as *const c_void));
        let name = d
            .OpenPropertyStore(windows::Win32::System::Com::STGM_READ)
            .ok()
            .and_then(|ps| ps.GetValue(&PKEY_FRIENDLY).ok())
            .and_then(|pv| {
                let p = PropVariantToStringAlloc(&pv).ok()?;
                let s = p.to_string().ok();
                CoTaskMemFree(Some(p.0 as *const c_void));
                s
            })
            .unwrap_or_else(|| "Device".into());
        v.push(Dev { default: def.as_deref() == Some(id.as_str()), id, name });
    }
    v.sort_by(|a, b| b.default.cmp(&a.default).then(a.name.cmp(&b.name)));
    v
}

/// Short name: “Headphones (WH-1000XM3)” → “WH-1000XM3”, “1 - VG27AQM5A (AMD…)” → “VG27AQM5A”.
pub fn short(name: &str) -> String {
    let n = name.trim();
    let n = n.split_once(" - ").map(|x| x.1).unwrap_or(n);
    if let (Some(a), Some(b)) = (n.find('('), n.rfind(')')) {
        let inner = &n[a + 1..b];
        let outer = n[..a].trim();
        let generic = ["speakers", "headphones", "headset", "haut-parleurs", "casque", "microphone", "micro", "écouteurs"];
        if generic.iter().any(|g| outer.to_lowercase().starts_with(g)) && !inner.to_lowercase().contains("high definition") && !inner.to_lowercase().contains("realtek") {
            return inner.to_string();
        }
        return outer.to_string();
    }
    n.to_string()
}

/// Glyph for the device type.
pub fn glyph(name: &str, input: bool) -> &'static str {
    let l = name.to_lowercase();
    if input {
        return "\u{E720}";
    }
    if l.contains("headphone") || l.contains("headset") || l.contains("casque") || l.contains("wh-") || l.contains("airpods") || l.contains("buds") {
        "\u{E7F6}"
    } else if l.contains("spdif") || l.contains("optical") {
        "\u{E8D6}"
    } else if l.contains("amd high definition") || l.contains("nvidia high definition") || l.contains("intel(r) display") || l.contains("hdmi") || l.contains("displayport") {
        "\u{E7F4}"
    } else {
        "\u{E7F5}"
    }
}

pub unsafe fn refresh() {
    let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return };
    let outs = list(&en, eRender);
    let ins = list(&en, eCapture);
    let (mute, level, has) = match mic_volume(&en) {
        Some(v) => (v.GetMute().map(|b| b.as_bool()).unwrap_or(false), v.GetMasterVolumeLevelScalar().unwrap_or(0.0), true),
        None => (false, 0.0, false),
    };
    *DEVS.lock().unwrap() = Devs { outs, ins, mic_mute: mute, mic_level: level, has_mic: has };
}

unsafe fn mic_volume(en: &IMMDeviceEnumerator) -> Option<IAudioEndpointVolume> {
    let d = en.GetDefaultAudioEndpoint(eCapture, eCommunications).or_else(|_| en.GetDefaultAudioEndpoint(eCapture, eConsole)).ok()?;
    d.Activate(CLSCTX_ALL, None).ok()
}

/// Makes `id` the default device for all three roles (console, multimedia, communications).
pub unsafe fn set_default(id: &str) -> bool {
    let Ok(pc) = CoCreateInstance::<_, IPolicyConfig>(&CLSID_POLICY, None, CLSCTX_ALL) else { return false };
    let w: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
    let mut ok = true;
    for role in 0..3u32 {
        ok &= pc.SetDefaultEndpoint(PCWSTR(w.as_ptr()), role).is_ok();
    }
    refresh();
    poll_volume();
    ok
}

pub unsafe fn toggle_mic() -> Option<bool> {
    let en = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
    let v = mic_volume(&en)?;
    let m = !v.GetMute().ok()?.as_bool();
    let _ = v.SetMute(m, std::ptr::null());
    refresh();
    Some(m)
}

pub unsafe fn set_mic_level(f: f32) {
    let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return };
    if let Some(v) = mic_volume(&en) {
        let _ = v.SetMasterVolumeLevelScalar(f, std::ptr::null());
        if f > 0.0 {
            let _ = v.SetMute(false, std::ptr::null());
        }
    }
    let mut d = DEVS.lock().unwrap();
    d.mic_level = f;
    if f > 0.0 {
        d.mic_mute = false;
    }
}

/// Switches to the next output; returns its name.
pub unsafe fn cycle_output() -> Option<String> {
    refresh();
    let outs = DEVS.lock().unwrap().outs.clone();
    if outs.len() < 2 {
        return None;
    }
    let cur = outs.iter().position(|d| d.default).unwrap_or(0);
    // the list is sorted with the default first: use alphabetical order for a stable cycle
    let mut sorted = outs.clone();
    sorted.sort_by(|a, b| a.name.cmp(&b.name));
    let ci = sorted.iter().position(|d| d.id == outs[cur].id).unwrap_or(0);
    let next = &sorted[(ci + 1) % sorted.len()];
    set_default(&next.id).then(|| next.name.clone())
}
