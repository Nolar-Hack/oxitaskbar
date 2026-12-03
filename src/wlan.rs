//! Precise Wi-Fi signal (WLAN API): quality 0-100 %, RSSI in dBm, negotiated rates, band, channel,
//! standard (Wi-Fi 4/5/6/6E/7) and access point. Finer than the Windows “bars” (20 % steps).
use crate::*;
use windows::Win32::NetworkManagement::WiFi::*;

#[derive(Clone, Default, PartialEq)]
pub struct Sig {
    pub ssid: String,
    pub quality: u8,  // 0-100
    pub rssi: Option<i32>, // dBm
    pub rx_mbps: u32,
    pub tx_mbps: u32,
    pub channel: Option<u32>,
    pub freq_mhz: Option<u32>,
    pub phy: &'static str,
    pub bssid: String,
}

static H: AtomicIsize = AtomicIsize::new(0);

unsafe fn handle() -> Option<HANDLE> {
    let v = H.load(Relaxed);
    if v != 0 {
        return Some(HANDLE(v as *mut c_void));
    }
    let mut ver = 0u32;
    let mut h = HANDLE::default();
    if WlanOpenHandle(2, None, &mut ver, &mut h) != 0 {
        return None;
    }
    H.store(h.0 as isize, Relaxed);
    Some(h)
}

fn phy_name(p: i32, freq: Option<u32>) -> &'static str {
    match p {
        11 => "Wi-Fi 7",
        10 if freq.map(|f| f >= 5925).unwrap_or(false) => "Wi-Fi 6E",
        10 => "Wi-Fi 6",
        8 => "Wi-Fi 5",
        7 => "Wi-Fi 4",
        6 => "802.11g",
        5 => "802.11b",
        4 => "802.11a",
        _ => "",
    }
}

pub fn band(f: u32) -> &'static str {
    if f >= 5925 {
        "6 GHz"
    } else if f >= 4900 {
        "5 GHz"
    } else {
        "2.4 GHz"
    }
}

/// Signal quality in words, from the RSSI (or the quality if the RSSI is missing).
pub fn verdict(s: &Sig) -> (&'static str, &'static str) {
    let r = s.rssi.unwrap_or(s.quality as i32 / 2 - 100);
    if r >= -55 {
        ("Excellent", "#3DBE7A")
    } else if r >= -67 {
        ("Good", "#3DBE7A")
    } else if r >= -75 {
        ("Moderate", "#F5A524")
    } else {
        ("Weak", "#E5484D")
    }
}

pub fn sample() -> Option<Sig> {
    unsafe {
        let h = handle()?;
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        if WlanEnumInterfaces(h, None, &mut list) != 0 || list.is_null() {
            return None;
        }
        let n = (*list).dwNumberOfItems as usize;
        let infos = std::slice::from_raw_parts((*list).InterfaceInfo.as_ptr(), n);
        let mut out = None;
        for inf in infos {
            if inf.isState != wlan_interface_state_connected {
                continue;
            }
            let g = inf.InterfaceGuid;
            let mut sz = 0u32;
            let mut p: *mut c_void = std::ptr::null_mut();
            if WlanQueryInterface(h, &g, wlan_intf_opcode_current_connection, None, &mut sz, &mut p, None) != 0 || p.is_null() {
                continue;
            }
            let ca = &*(p as *const WLAN_CONNECTION_ATTRIBUTES);
            let a = ca.wlanAssociationAttributes;
            let ssid = String::from_utf8_lossy(&a.dot11Ssid.ucSSID[..(a.dot11Ssid.uSSIDLength as usize).min(32)]).to_string();
            let bssid_b = a.dot11Bssid;
            let mut s = Sig {
                ssid,
                quality: a.wlanSignalQuality.min(100) as u8,
                rx_mbps: a.ulRxRate / 1000,
                tx_mbps: a.ulTxRate / 1000,
                bssid: bssid_b.iter().map(|b| format!("{:02X}", b)).collect::<Vec<_>>().join(":"),
                ..Default::default()
            };
            let phy = a.dot11PhyType.0;
            WlanFreeMemory(p);
            // RSSI
            let mut p: *mut c_void = std::ptr::null_mut();
            if WlanQueryInterface(h, &g, wlan_intf_opcode_rssi, None, &mut sz, &mut p, None) == 0 && !p.is_null() {
                let r = *(p as *const i32);
                if (-120..0).contains(&r) {
                    s.rssi = Some(r);
                }
                WlanFreeMemory(p);
            }
            // channel
            let mut p: *mut c_void = std::ptr::null_mut();
            if WlanQueryInterface(h, &g, wlan_intf_opcode_channel_number, None, &mut sz, &mut p, None) == 0 && !p.is_null() {
                s.channel = Some(*(p as *const u32));
                WlanFreeMemory(p);
            }
            // exact frequency: the access point's entry in the list (no new scan)
            let mut bl: *mut WLAN_BSS_LIST = std::ptr::null_mut();
            if WlanGetNetworkBssList(h, &g, Some(&a.dot11Ssid), a.dot11BssType, ca.wlanSecurityAttributes.bSecurityEnabled.as_bool(), None, &mut bl) == 0 && !bl.is_null() {
                let ents = std::slice::from_raw_parts((*bl).wlanBssEntries.as_ptr(), (*bl).dwNumberOfItems as usize);
                if let Some(e) = ents.iter().find(|e| e.dot11Bssid == bssid_b) {
                    s.freq_mhz = Some(e.ulChCenterFrequency / 1000);
                    if s.rssi.is_none() && e.lRssi < 0 {
                        s.rssi = Some(e.lRssi);
                    }
                }
                WlanFreeMemory(bl as *const c_void);
            }
            s.phy = phy_name(phy, s.freq_mhz);
            out = Some(s);
            break;
        }
        WlanFreeMemory(list as *const c_void);
        out
    }
}
