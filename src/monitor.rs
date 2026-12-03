//! System monitor: processor (per core, actual frequency, queues, context switches), detailed memory,
//! GPU (engines, VRAM through PDH; temperature, fan, power, clocks through D3DKMT like
//! Task Manager), disks (speeds, activity, volumes), network per interface (Wi-Fi / Ethernet),
//! ICMP latency and heaviest processes.
//!
//! A single thread, one measurement per second. Costly counters (GPU, disks, processes, ping) are
//! only queried if a widget or panel showing them is present (see `WANT`).
use crate::*;
use std::collections::HashMap;
use std::sync::atomic::AtomicU32;
use windows::Win32::System::Performance::*;

pub const HIST: usize = 60;
pub const W_GPU: u32 = 1;
pub const W_DISK: u32 = 2;
pub const W_PING: u32 = 4;
pub const W_TOP: u32 = 8;
pub const W_IP: u32 = 16;
/// processor (per core, frequency, detailed memory)
pub const W_CPU: u32 = 32;
/// speeds per interface
pub const W_NET: u32 = 64;
/// a monitoring panel is open: measure every second, detailed counters
pub const W_FAST: u32 = 128;
/// What the shown widgets and open panels ask for.
pub static WANT: AtomicU32 = AtomicU32::new(0);

fn push(v: &mut Vec<f32>, x: f32) {
    v.push(x);
    if v.len() > HIST {
        v.remove(0);
    }
}

#[derive(Clone, Default)]
pub struct Iface {
    #[allow(dead_code)]
    pub alias: String,
    pub desc: String,
    pub up: bool,
    pub speed: u64, // bit/s
    pub down: f64,  // bytes/s
    pub upl: f64,
    pub rx: u64, // total since startup
    pub tx: u64,
    pub hd: Vec<f32>, // histories in bytes/s
    pub hu: Vec<f32>,
    pub mac: String,
    pub luid: u64,
    pub ipv4: String,
    pub ipv6: String,
    pub gateway: String,
    pub dns: String,
}

#[derive(Clone, Default)]
pub struct Drive {
    pub root: String,
    pub label: String,
    pub total: u64,
    pub free: u64,
    pub kind: u32, // 2 removable, 3 fixed, 4 network, 5 cd
}

#[derive(Clone, Default)]
pub struct Mon {
    // processor
    pub cpu_name: String,
    pub phys: u32,
    pub cores: Vec<f32>,
    pub cpu: f32,
    pub kernel: f32,
    pub mhz: f32,
    pub base_mhz: f32,
    pub mhz_hist: Vec<f32>,
    pub procs: u32,
    pub threads: u32,
    pub handles: u32,
    pub ctx: f32,
    pub syscalls: f32,
    pub queue: f32,
    pub interrupts: f32,
    pub thermal: Option<f32>,
    pub top_cpu: Vec<(String, f32)>,
    /// usage of the bar itself (% of the machine, private memory)
    pub self_cpu: f32,
    pub self_mem: u64,
    // memory (bytes)
    pub ram_total: u64,
    pub ram_used: u64,
    pub commit: u64,
    pub commit_limit: u64,
    pub cache: u64,
    pub paged: u64,
    pub nonpaged: u64,
    pub page_faults: f32,
    pub ram_hist: Vec<f32>,
    // GPU
    pub gpu_name: String,
    pub gpu: f32,
    pub gpu_hist: Vec<f32>,
    pub engines: Vec<(String, f32)>,
    pub vram_total: u64,
    pub vram_used: u64,
    pub shared_used: u64,
    pub gpu_temp: Option<f32>,
    pub temp_hist: Vec<f32>,
    pub gpu_fan: Option<u32>,
    pub gpu_power: Option<f32>,
    pub gpu_mhz: Option<f32>,
    pub gpu_mhz_max: Option<f32>,
    pub vram_mhz: Option<f32>,
    // disks
    pub disk_r: f64,
    pub disk_w: f64,
    pub disk_active: f32,
    pub disk_hr: Vec<f32>,
    pub disk_hw: Vec<f32>,
    pub disk_act: Vec<(String, f32)>,
    pub disk_queue: f32,
    pub drives: Vec<Drive>,
    // network
    pub wifi: Option<Iface>,
    pub eth: Option<Iface>,
    pub ping: Option<f32>,
    pub ping_hist: Vec<f32>,
    pub wsig: Option<crate::wlan::Sig>,
    pub rssi_hist: Vec<f32>,
    pub ping_lost: u32,
    pub ping_sent: u32,
    pub public_ip: String,
}

pub static MON: Mutex<Mon> = Mutex::new(Mon {
    cpu_name: String::new(), phys: 0, cores: Vec::new(), cpu: 0.0, kernel: 0.0, mhz: 0.0, base_mhz: 0.0, mhz_hist: Vec::new(), procs: 0, threads: 0, handles: 0, ctx: 0.0, syscalls: 0.0, queue: 0.0, interrupts: 0.0, thermal: None, top_cpu: Vec::new(), self_cpu: 0.0, self_mem: 0,
    ram_total: 0, ram_used: 0, commit: 0, commit_limit: 0, cache: 0, paged: 0, nonpaged: 0, page_faults: 0.0, ram_hist: Vec::new(),
    gpu_name: String::new(), gpu: 0.0, gpu_hist: Vec::new(), engines: Vec::new(), vram_total: 0, vram_used: 0, shared_used: 0, gpu_temp: None, temp_hist: Vec::new(), gpu_fan: None, gpu_power: None, gpu_mhz: None, gpu_mhz_max: None, vram_mhz: None,
    disk_r: 0.0, disk_w: 0.0, disk_active: 0.0, disk_hr: Vec::new(), disk_hw: Vec::new(), disk_act: Vec::new(), disk_queue: 0.0, drives: Vec::new(),
    wifi: None, eth: None, ping: None, ping_hist: Vec::new(), ping_lost: 0, ping_sent: 0, public_ip: String::new(), wsig: None, rssi_hist: Vec::new(),
});

// =====================================================================
//  Tools
// =====================================================================
pub(crate) fn wstr(b: &[u16]) -> String {
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf16_lossy(&b[..n])
}

pub fn bytes(b: u64) -> String {
    let f = b as f64;
    let s = if f >= 1099511627776.0 {
        format!("{:.1} TB", f / 1099511627776.0)
    } else if f >= 1073741824.0 {
        format!("{:.1} GB", f / 1073741824.0)
    } else if f >= 1048576.0 {
        format!("{:.0} MB", f / 1048576.0)
    } else {
        format!("{:.0} KB", f / 1024.0)
    };
    s
}

pub fn bits(bps: u64) -> String {
    if bps >= 1_000_000_000 {
        format!("{:.1} Gbit/s", bps as f64 / 1e9).replace(".0 ", " ")
    } else if bps >= 1_000_000 {
        format!("{} Mbit/s", bps / 1_000_000)
    } else if bps > 0 {
        format!("{} kbit/s", bps / 1000)
    } else {
        "—".into()
    }
}

pub fn count(v: f32) -> String {
    if v >= 1_000_000.0 {
        format!("{:.1} M", v / 1e6)
    } else if v >= 10_000.0 {
        format!("{:.0} k", v / 1e3)
    } else {
        format!("{:.0}", v)
    }
}

pub(crate) unsafe fn reg_str(key: PCWSTR, val: PCWSTR) -> Option<String> {
    use windows::Win32::System::Registry::*;
    let mut buf = [0u16; 256];
    let mut sz = (buf.len() * 2) as u32;
    RegGetValueW(HKEY_LOCAL_MACHINE, key, val, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut c_void), Some(&mut sz)).ok().ok()?;
    Some(wstr(&buf).trim().to_string())
}
pub(crate) unsafe fn reg_dword(key: PCWSTR, val: PCWSTR) -> Option<u32> {
    use windows::Win32::System::Registry::*;
    let mut v = 0u32;
    let mut sz = 4u32;
    RegGetValueW(HKEY_LOCAL_MACHINE, key, val, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut c_void), Some(&mut sz)).ok().ok()?;
    Some(v)
}

pub(crate) unsafe fn proc_addr(dll: PCWSTR, name: windows::core::PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    let h = LoadLibraryW(dll).ok()?;
    GetProcAddress(h, name)
}

// =====================================================================
//  Processor per core (NtQuerySystemInformation, class 8)
// =====================================================================
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcPerf {
    idle: i64,
    kernel: i64,
    user: i64,
    dpc: i64,
    intr: i64,
    count: u32,
}
pub(crate) type NtQsi = unsafe extern "system" fn(u32, *mut c_void, u32, *mut u32) -> i32;

unsafe fn per_core(ncpu: usize) -> Vec<ProcPerf> {
    static F: OnceLock<Option<NtQsi>> = OnceLock::new();
    let f = F.get_or_init(|| proc_addr(w!("ntdll.dll"), windows::core::s!("NtQuerySystemInformation")).map(|p| std::mem::transmute::<_, NtQsi>(p)));
    let Some(f) = f else { return Vec::new() };
    let mut v = vec![ProcPerf::default(); ncpu];
    let mut ret = 0u32;
    if f(8, v.as_mut_ptr() as *mut c_void, (std::mem::size_of::<ProcPerf>() * ncpu) as u32, &mut ret) != 0 {
        return Vec::new();
    }
    v
}

unsafe fn physical_cores() -> u32 {
    use windows::Win32::System::SystemInformation::*;
    let mut len = 0u32;
    let _ = GetLogicalProcessorInformation(None, &mut len);
    let n = len as usize / std::mem::size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION>();
    if n == 0 {
        return 0;
    }
    let mut v = vec![SYSTEM_LOGICAL_PROCESSOR_INFORMATION::default(); n];
    if GetLogicalProcessorInformation(Some(v.as_mut_ptr()), &mut len).is_err() {
        return 0;
    }
    v.iter().filter(|e| e.Relationship == RelationProcessorCore).count() as u32
}

// =====================================================================
//  GPU: DXGI (name, VRAM, LUID) + D3DKMT (sensors)
// =====================================================================
#[derive(Clone, Copy, Default)]
struct GpuId {
    luid_lo: u32,
    luid_hi: i32,
}

unsafe fn gpu_adapter() -> Option<(String, u64, GpuId)> {
    use windows::Win32::Graphics::Dxgi::*;
    let f: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
    let mut best: Option<(String, u64, GpuId)> = None;
    let mut i = 0;
    while let Ok(a) = f.EnumAdapters1(i) {
        i += 1;
        let Ok(d) = a.GetDesc1() else { continue };
        if d.Flags & 2 != 0 {
            continue; // software adapter
        }
        let vram = d.DedicatedVideoMemory as u64;
        if best.as_ref().map(|b| vram > b.1).unwrap_or(true) {
            best = Some((wstr(&d.Description), vram, GpuId { luid_lo: d.AdapterLuid.LowPart, luid_hi: d.AdapterLuid.HighPart }));
        }
    }
    best
}

#[repr(C)]
struct OpenLuid {
    lo: u32,
    hi: i32,
    h: u32,
}
#[repr(C)]
struct QueryInfo {
    h: u32,
    ty: u32,
    data: *mut c_void,
    size: u32,
}
type KmtOpen = unsafe extern "system" fn(*mut OpenLuid) -> i32;
type KmtQuery = unsafe extern "system" fn(*const QueryInfo) -> i32;

struct Kmt {
    h: u32,
    query: KmtQuery,
}

unsafe fn kmt_open(id: GpuId) -> Option<Kmt> {
    let open: KmtOpen = std::mem::transmute(proc_addr(w!("gdi32.dll"), windows::core::s!("D3DKMTOpenAdapterFromLuid"))?);
    let query: KmtQuery = std::mem::transmute(proc_addr(w!("gdi32.dll"), windows::core::s!("D3DKMTQueryAdapterInfo"))?);
    let mut o = OpenLuid { lo: id.luid_lo, hi: id.luid_hi, h: 0 };
    if open(&mut o) != 0 {
        return None;
    }
    Some(Kmt { h: o.h, query })
}

/// (temperature °C, fan RPM, power %, memory clock MHz)
unsafe fn kmt_adapter(k: &Kmt) -> Option<(f32, u32, f32, f32)> {
    let mut b = [0u8; 64];
    let q = QueryInfo { h: k.h, ty: 62, data: b.as_mut_ptr() as *mut c_void, size: 64 };
    if (k.query)(&q) != 0 {
        return None;
    }
    let u32_at = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let u64_at = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
    Some((u32_at(56) as f32 / 10.0, u32_at(48), u32_at(52) as f32 / 10.0, u64_at(8) as f32 / 1e6))
}

/// (3D engine clock MHz, maximum MHz)
unsafe fn kmt_node(k: &Kmt) -> Option<(f32, f32)> {
    let mut b = [0u8; 56];
    let q = QueryInfo { h: k.h, ty: 61, data: b.as_mut_ptr() as *mut c_void, size: 56 };
    if (k.query)(&q) != 0 {
        return None;
    }
    let u64_at = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
    Some((u64_at(8) as f32 / 1e6, u64_at(16) as f32 / 1e6))
}

// =====================================================================
//  PDH
// =====================================================================
pub(crate) struct Pdh {
    q: PDH_HQUERY,
}
impl Pdh {
    pub(crate) unsafe fn new() -> Option<Pdh> {
        let mut q = PDH_HQUERY::default();
        if PdhOpenQueryW(PCWSTR::null(), 0, &mut q) != 0 {
            return None;
        }
        Some(Pdh { q })
    }
    pub(crate) unsafe fn add(&self, path: &str) -> Option<PDH_HCOUNTER> {
        let p: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let mut c = PDH_HCOUNTER::default();
        if PdhAddEnglishCounterW(self.q, PCWSTR(p.as_ptr()), 0, &mut c) != 0 {
            return None;
        }
        Some(c)
    }
    pub(crate) unsafe fn collect(&self) {
        let _ = PdhCollectQueryData(self.q);
    }
}
unsafe fn pdh_val(c: Option<PDH_HCOUNTER>) -> Option<f64> {
    let c = c?;
    let mut v = PDH_FMT_COUNTERVALUE::default();
    if PdhGetFormattedCounterValue(c, PDH_FMT(PDH_FMT_DOUBLE.0 | 0x8000), None, &mut v) != 0 || (v.CStatus != 0 && v.CStatus != 1) {
        return None;
    }
    Some(v.Anonymous.doubleValue)
}
pub(crate) unsafe fn pdh_array(c: Option<PDH_HCOUNTER>) -> Vec<(String, f64)> {
    let Some(c) = c else { return Vec::new() };
    let (mut size, mut n) = (0u32, 0u32);
    let _ = PdhGetFormattedCounterArrayW(c, PDH_FMT(PDH_FMT_DOUBLE.0 | 0x8000), &mut size, &mut n, None);
    if size == 0 {
        return Vec::new();
    }
    let mut buf = vec![0u8; size as usize + 64];
    let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
    if PdhGetFormattedCounterArrayW(c, PDH_FMT(PDH_FMT_DOUBLE.0 | 0x8000), &mut size, &mut n, Some(items)) != 0 {
        return Vec::new();
    }
    let s = std::slice::from_raw_parts(items, n as usize);
    s.iter().filter(|i| i.FmtValue.CStatus == 0 || i.FmtValue.CStatus == 1).map(|i| (i.szName.to_string().unwrap_or_default(), i.FmtValue.Anonymous.doubleValue)).collect()
}

// =====================================================================
//  Network per interface
// =====================================================================
struct NetPrev {
    t: Instant,
    io: HashMap<u64, (u64, u64)>,
}

unsafe fn sample_ifaces(prev: &mut Option<NetPrev>, m: &mut Mon) {
    use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
    let mut t: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    if GetIfTable2(&mut t).is_err() || t.is_null() {
        return;
    }
    let rows = std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize);
    let now = Instant::now();
    let dt = prev.as_ref().map(|p| now.duration_since(p.t).as_secs_f64().max(0.2));
    let mut io = HashMap::new();
    let (mut wifi, mut eth): (Option<Iface>, Option<Iface>) = (None, None);
    for r in rows {
        let hw = r.InterfaceAndOperStatusFlags._bitfield & 1 != 0;
        if !hw || (r.Type != 71 && r.Type != 6) {
            continue;
        }
        let desc = wstr(&r.Description);
        let dl = desc.to_lowercase();
        if dl.contains("virtual") || dl.contains("hyper-v") || dl.contains("bluetooth") || dl.contains("vpn") || dl.contains("tap-") {
            continue;
        }
        let luid = r.InterfaceLuid.Value;
        io.insert(luid, (r.InOctets, r.OutOctets));
        let (mut d, mut u) = (0.0, 0.0);
        if let (Some(dt), Some(p)) = (dt, prev.as_ref().and_then(|p| p.io.get(&luid))) {
            d = r.InOctets.saturating_sub(p.0) as f64 / dt;
            u = r.OutOctets.saturating_sub(p.1) as f64 / dt;
        }
        let up = r.OperStatus == windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
        let n = r.PhysicalAddressLength as usize;
        let mac = r.PhysicalAddress[..n.min(8)].iter().map(|b| format!("{:02X}", b)).collect::<Vec<_>>().join(":");
        let slot = if r.Type == 71 { &mut wifi } else { &mut eth };
        // keep the first connected interface of each type (otherwise simply the first one)
        if slot.as_ref().map(|s| s.up || !up).unwrap_or(false) {
            continue;
        }
        let old = if r.Type == 71 { m.wifi.as_ref() } else { m.eth.as_ref() }.filter(|o| o.luid == luid);
        let (mut hd, mut hu) = old.map(|o| (o.hd.clone(), o.hu.clone())).unwrap_or_default();
        if dt.is_some() {
            push(&mut hd, d as f32);
            push(&mut hu, u as f32);
        }
        *slot = Some(Iface {
            alias: wstr(&r.Alias),
            desc,
            up,
            speed: r.ReceiveLinkSpeed.min(r.TransmitLinkSpeed.max(r.ReceiveLinkSpeed)),
            down: d,
            upl: u,
            rx: r.InOctets,
            tx: r.OutOctets,
            hd,
            hu,
            mac,
            luid,
            ipv4: old.map(|o| o.ipv4.clone()).unwrap_or_default(),
            ipv6: old.map(|o| o.ipv6.clone()).unwrap_or_default(),
            gateway: old.map(|o| o.gateway.clone()).unwrap_or_default(),
            dns: old.map(|o| o.dns.clone()).unwrap_or_default(),
        });
    }
    FreeMibTable(t as *const c_void);
    *prev = Some(NetPrev { t: now, io });
    m.wifi = wifi;
    m.eth = eth;
}

/// IP addresses, gateway and DNS of each interface (every 10 s while shown).
unsafe fn fill_addresses(m: &mut Mon) {
    use windows::Win32::Networking::WinSock::*;
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_INCLUDE_GATEWAYS;
    let mut size = 32000u32;
    let mut buf = vec![0u8; size as usize];
    let mut r = GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH), &mut size);
    if r == ERROR_BUFFER_OVERFLOW.0 {
        buf = vec![0u8; size as usize];
        r = GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH), &mut size);
    }
    if r != 0 {
        return;
    }
    let addr = |sa: &SOCKET_ADDRESS| -> String {
        if sa.lpSockaddr.is_null() {
            return String::new();
        }
        let fam = (*sa.lpSockaddr).sa_family;
        if fam == AF_INET {
            let a = &*(sa.lpSockaddr as *const SOCKADDR_IN);
            let b = a.sin_addr.S_un.S_un_b;
            format!("{}.{}.{}.{}", b.s_b1, b.s_b2, b.s_b3, b.s_b4)
        } else if fam == AF_INET6 {
            let a = &*(sa.lpSockaddr as *const SOCKADDR_IN6);
            let w = a.sin6_addr.u.Word;
            let parts: Vec<String> = w.iter().map(|x| format!("{:x}", u16::from_be(*x))).collect();
            let s = parts.join(":");
            s.replace(":0:0:0:", "::").replace(":0:0:", "::")
        } else {
            String::new()
        }
    };
    let mut p = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while !p.is_null() {
        let a = &*p;
        let luid = a.Luid.Value;
        for slot in [&mut m.wifi, &mut m.eth] {
            let Some(i) = slot.as_mut().filter(|i| i.luid == luid) else { continue };
            let (mut v4, mut v6) = (String::new(), String::new());
            let mut u = a.FirstUnicastAddress;
            while !u.is_null() {
                let s = addr(&(*u).Address);
                if s.contains('.') && v4.is_empty() {
                    v4 = s;
                } else if s.contains(':') && v6.is_empty() && !s.starts_with("fe80") {
                    v6 = s;
                }
                u = (*u).Next;
            }
            let mut gw = String::new();
            let mut g = a.FirstGatewayAddress;
            while !g.is_null() {
                let s = addr(&(*g).Address);
                if s.contains('.') {
                    gw = s;
                    break;
                }
                g = (*g).Next;
            }
            let mut dns: Vec<String> = Vec::new();
            let mut d = a.FirstDnsServerAddress;
            while !d.is_null() {
                let s = addr(&(*d).Address);
                if s.contains('.') && dns.len() < 2 {
                    dns.push(s);
                }
                d = (*d).Next;
            }
            i.ipv4 = v4;
            i.ipv6 = v6;
            i.gateway = gw;
            i.dns = dns.join(", ");
        }
        p = a.Next;
    }
}

/// ICMP round trip to 1.1.1.1 (ms), None if lost.
unsafe fn ping_once() -> Option<f32> {
    use windows::Win32::NetworkManagement::IpHelper::*;
    let h = IcmpCreateFile().ok()?;
    let data = *b"oxitaskbarping";
    let mut reply = [0u8; 128];
    let dest = u32::from_ne_bytes([1, 1, 1, 1]);
    let n = IcmpSendEcho(h, dest, data.as_ptr() as *const c_void, data.len() as u16, None, reply.as_mut_ptr() as *mut c_void, reply.len() as u32, 1000);
    let _ = IcmpCloseHandle(h);
    if n == 0 {
        return None;
    }
    let status = u32::from_le_bytes(reply[4..8].try_into().unwrap());
    let rtt = u32::from_le_bytes(reply[8..12].try_into().unwrap());
    (status == 0).then_some(rtt as f32)
}

// =====================================================================
//  Volumes
// =====================================================================
unsafe fn drives() -> Vec<Drive> {
    use windows::Win32::Storage::FileSystem::*;
    let mask = GetLogicalDrives();
    let mut v = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let root = format!("{}:\\", (b'A' + i as u8) as char);
        let wr: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
        let kind = GetDriveTypeW(PCWSTR(wr.as_ptr()));
        if kind != 2 && kind != 3 && kind != 4 {
            continue;
        }
        let mut name = [0u16; 128];
        let _ = GetVolumeInformationW(PCWSTR(wr.as_ptr()), Some(&mut name), None, None, None, None);
        let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
        if GetDiskFreeSpaceExW(PCWSTR(wr.as_ptr()), Some(&mut avail), Some(&mut total), Some(&mut free)).is_err() || total == 0 {
            continue;
        }
        v.push(Drive { root, label: wstr(&name), total, free: avail, kind });
    }
    v
}

// =====================================================================
//  Heaviest processes on CPU
// =====================================================================
unsafe fn top_cpu(prev: &mut HashMap<u32, (String, u64)>, last: &mut Option<Instant>, ncpu: usize) -> Vec<(String, f32)> {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let now = Instant::now();
    let dt = last.map(|l| now.duration_since(l).as_secs_f64()).unwrap_or(0.0);
    *last = Some(now);
    let mut cur: HashMap<u32, (String, u64)> = HashMap::new();
    let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return Vec::new() };
    let mut pe = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    if Process32FirstW(snap, &mut pe).is_ok() {
        loop {
            let pid = pe.th32ProcessID;
            if pid != 0 {
                if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                    let (mut a, mut b, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
                    if GetProcessTimes(h, &mut a, &mut b, &mut k, &mut u).is_ok() {
                        let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
                        let name = wstr(&pe.szExeFile).trim_end_matches(".exe").trim_end_matches(".EXE").to_string();
                        cur.insert(pid, (name, ft(k) + ft(u)));
                    }
                    let _ = CloseHandle(h);
                }
            }
            if Process32NextW(snap, &mut pe).is_err() {
                break;
            }
        }
    }
    let _ = CloseHandle(snap);
    let mut agg: HashMap<String, f32> = HashMap::new();
    if dt > 0.2 {
        for (pid, (name, t)) in &cur {
            if let Some((pn, pt)) = prev.get(pid) {
                if pn == name && *t >= *pt {
                    let pct = (*t - *pt) as f64 / 1e7 / dt / ncpu as f64 * 100.0;
                    *agg.entry(name.clone()).or_default() += pct as f32;
                }
            }
        }
    }
    *prev = cur;
    let mut v: Vec<(String, f32)> = agg.into_iter().filter(|(n, _)| n != "System Idle Process" && n != "Idle").collect();
    v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    v.truncate(8);
    v
}

/// Public IP address (on demand, every 10 min at most).
fn fetch_public_ip() {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    {
        let mut l = LAST.lock().unwrap();
        if l.map(|t| t.elapsed().as_secs() < 600).unwrap_or(false) {
            return;
        }
        *l = Some(Instant::now());
    }
    std::thread::spawn(|| {
        if let Some(ip) = net::get("https://api.ipify.org", 5000) {
            let ip = ip.trim().to_string();
            if ip.len() < 46 && ip.chars().all(|c| c.is_ascii_hexdigit() || c == '.' || c == ':') {
                MON.lock().unwrap().public_ip = ip;
            }
        }
    });
}

// =====================================================================
//  Measuring thread
// =====================================================================
pub fn start() {
    std::thread::spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let ncpu = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        let cpu_key = w!("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0");
        {
            let mut m = MON.lock().unwrap();
            m.cpu_name = reg_str(cpu_key, w!("ProcessorNameString")).unwrap_or_default().replace("(R)", "").replace("(TM)", "").replace("  ", " ");
            m.base_mhz = reg_dword(cpu_key, w!("~MHz")).unwrap_or(0) as f32;
            m.phys = physical_cores();
        }
        let gpu = gpu_adapter();
        let kmt = gpu.as_ref().and_then(|g| kmt_open(g.2));
        let luid_tag = gpu.as_ref().map(|g| format!("luid_0x{:08x}_0x{:08x}", g.2.luid_hi as u32, g.2.luid_lo)).unwrap_or_default();
        if let Some(g) = &gpu {
            let mut m = MON.lock().unwrap();
            m.gpu_name = g.0.replace("(R)", "").replace("(TM)", "");
            m.vram_total = g.1;
        }
        let pdh = Pdh::new();
        let p = pdh.as_ref();
        let c_perf = p.and_then(|p| p.add("\\Processor Information(_Total)\\% Processor Performance"));
        let pdh4 = Pdh::new();
        let p4 = pdh4.as_ref();
        let c_ctx = p4.and_then(|p| p.add("\\System\\Context Switches/sec"));
        let c_sys = p4.and_then(|p| p.add("\\System\\System Calls/sec"));
        let c_queue = p4.and_then(|p| p.add("\\System\\Processor Queue Length"));
        let c_intr = p4.and_then(|p| p.add("\\Processor(_Total)\\Interrupts/sec"));
        let c_pf = p4.and_then(|p| p.add("\\Memory\\Page Faults/sec"));
        let c_therm = p4.and_then(|p| p.add("\\Thermal Zone Information(*)\\High Precision Temperature"));
        // costly counters: in a second query, only queried on demand
        let pdh2 = Pdh::new();
        let p2 = pdh2.as_ref();
        let c_eng = p2.and_then(|p| p.add("\\GPU Engine(*)\\Utilization Percentage"));
        let c_ded = p2.and_then(|p| p.add("\\GPU Adapter Memory(*)\\Dedicated Usage"));
        let c_sha = p2.and_then(|p| p.add("\\GPU Adapter Memory(*)\\Shared Usage"));
        let pdh3 = Pdh::new();
        let p3 = pdh3.as_ref();
        let c_dr = p3.and_then(|p| p.add("\\PhysicalDisk(_Total)\\Disk Read Bytes/sec"));
        let c_dw = p3.and_then(|p| p.add("\\PhysicalDisk(_Total)\\Disk Write Bytes/sec"));
        let c_didle = p3.and_then(|p| p.add("\\PhysicalDisk(*)\\% Idle Time"));
        let c_dq = p3.and_then(|p| p.add("\\PhysicalDisk(_Total)\\Current Disk Queue Length"));
        let mut prev_core: Vec<ProcPerf> = Vec::new();
        let mut nprev: Option<NetPrev> = None;
        let mut tprev: HashMap<u32, (String, u64)> = HashMap::new();
        let mut tlast: Option<Instant> = None;
        let mut selfp: Option<(u64, Instant)> = None;
        let mut n: u64 = 0;
        let prof = std::env::var("OXITASKBAR_PROF").is_ok();
        let mut acc = [0f64; 4];
        loop {
            let t0 = Instant::now();
            let pc0 = prof::cpu_ms();
            let want = WANT.load(Relaxed);
            let fast = want & W_FAST != 0;
            if want & W_CPU != 0 {
                if let Some(p) = p {
                    p.collect();
                }
            }
            if fast {
                if let Some(p) = p4 {
                    p.collect();
                }
            }
            let t1 = Instant::now();
            if want & W_GPU != 0 {
                if let Some(p) = p2 {
                    p.collect();
                }
            }
            let t2 = Instant::now();
            if want & W_DISK != 0 {
                if let Some(p) = p3 {
                    p.collect();
                }
            }
            // --- processor ---
            let cur = if want & W_CPU != 0 { per_core(ncpu) } else { Vec::new() };
            let mut cores = Vec::new();
            let (mut ti, mut tt, mut tk) = (0i64, 0i64, 0i64);
            if !cur.is_empty() && cur.len() == prev_core.len() {
                for (a, b) in cur.iter().zip(prev_core.iter()) {
                    let idle = a.idle - b.idle;
                    let tot = (a.kernel - b.kernel) + (a.user - b.user); // kernel time includes idle time
                    ti += idle;
                    tt += tot;
                    tk += (a.kernel - b.kernel) - idle;
                    cores.push(if tot > 0 { (100.0 * (1.0 - idle as f64 / tot as f64)).clamp(0.0, 100.0) as f32 } else { 0.0 });
                }
            }
            prev_core = cur;
            let mut pi = windows::Win32::System::ProcessStatus::PERFORMANCE_INFORMATION::default();
            let have_pi = want & W_CPU != 0 && windows::Win32::System::ProcessStatus::GetPerformanceInfo(&mut pi, std::mem::size_of_val(&pi) as u32).is_ok();
            let pg = pi.PageSize as u64;
            let top = if want & W_TOP != 0 && n % 2 == 0 { Some(top_cpu(&mut tprev, &mut tlast, ncpu)) } else { None };
            if want & W_TOP == 0 {
                tlast = None;
            }
            let ping = if want & W_PING != 0 && n % 2 == 0 { Some(ping_once()) } else { None };
            let drv = if want & W_DISK != 0 && n % 10 == 0 { Some(drives()) } else { None };
            if want & W_IP != 0 && n % 60 == 0 {
                fetch_public_ip();
            }
            // own usage (open panel only)
            let mut selfm: Option<(f32, u64)> = None;
            if fast {
                let me = GetCurrentProcess();
                let (mut a, mut b, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
                if GetProcessTimes(me, &mut a, &mut b, &mut k, &mut u).is_ok() {
                    let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
                    let t = ft(k) + ft(u);
                    let now = Instant::now();
                    let mut pc = windows::Win32::System::ProcessStatus::PROCESS_MEMORY_COUNTERS_EX::default();
                    let _ = windows::Win32::System::ProcessStatus::K32GetProcessMemoryInfo(me, &mut pc as *mut _ as *mut _, std::mem::size_of_val(&pc) as u32);
                    if let Some((pt, pn)) = selfp {
                        let dt = now.duration_since(pn).as_secs_f64();
                        if dt > 0.2 {
                            selfm = Some(((t.saturating_sub(pt) as f64 / 1e7 / dt / ncpu as f64 * 100.0) as f32, pc.PrivateUsage as u64));
                        }
                    }
                    selfp = Some((t, now));
                }
            } else {
                selfp = None;
            }
            let gsens = if want & W_GPU != 0 { kmt.as_ref().map(|k| (kmt_adapter(k), kmt_node(k))) } else { None };
            {
                let mut m = MON.lock().unwrap();
                if !cores.is_empty() {
                    m.cpu = if tt > 0 { (100.0 * (1.0 - ti as f64 / tt as f64)).clamp(0.0, 100.0) as f32 } else { 0.0 };
                    m.kernel = if tt > 0 { (100.0 * tk as f64 / tt as f64).clamp(0.0, 100.0) as f32 } else { 0.0 };
                    m.cores = cores;
                }
                if let Some(v) = if want & W_CPU != 0 { pdh_val(c_perf) } else { None } {
                    m.mhz = (v as f32 / 100.0 * m.base_mhz).max(0.0);
                    let x = m.mhz;
                    push(&mut m.mhz_hist, x);
                }
                if fast {
                m.ctx = pdh_val(c_ctx).unwrap_or(0.0) as f32;
                m.syscalls = pdh_val(c_sys).unwrap_or(0.0) as f32;
                m.queue = pdh_val(c_queue).unwrap_or(0.0) as f32;
                m.interrupts = pdh_val(c_intr).unwrap_or(0.0) as f32;
                m.page_faults = pdh_val(c_pf).unwrap_or(0.0) as f32;
                m.thermal = pdh_array(c_therm).iter().map(|(_, k)| *k / 10.0 - 273.15).filter(|c| *c > 5.0 && *c < 120.0).fold(None, |a: Option<f64>, c| Some(a.map_or(c, |a| a.max(c)))).map(|c| c as f32);
                }
                if have_pi {
                m.procs = pi.ProcessCount;
                m.threads = pi.ThreadCount;
                m.handles = pi.HandleCount;
                m.ram_total = pi.PhysicalTotal as u64 * pg;
                m.ram_used = (pi.PhysicalTotal - pi.PhysicalAvailable) as u64 * pg;
                m.commit = pi.CommitTotal as u64 * pg;
                m.commit_limit = pi.CommitLimit as u64 * pg;
                m.cache = pi.SystemCache as u64 * pg;
                m.paged = pi.KernelPaged as u64 * pg;
                m.nonpaged = pi.KernelNonpaged as u64 * pg;
                let rp = if m.ram_total > 0 { m.ram_used as f32 / m.ram_total as f32 * 100.0 } else { 0.0 };
                push(&mut m.ram_hist, rp);
                }
                if let Some((c, mem)) = selfm {
                    m.self_cpu = c;
                    m.self_mem = mem;
                }
                if let Some(t) = top {
                    if !t.is_empty() {
                        m.top_cpu = t;
                    }
                }
                // --- GPU ---
                if want & W_GPU != 0 {
                    let mut per_eng: HashMap<String, (String, f64)> = HashMap::new();
                    for (name, v) in pdh_array(c_eng) {
                        let low = name.to_lowercase();
                        if !luid_tag.is_empty() && !low.contains(&luid_tag) {
                            continue;
                        }
                        let ty = low.rsplit("engtype_").next().unwrap_or("").to_string();
                        let key = low.split_once("luid_").map(|x| x.1.to_string()).unwrap_or(low.clone());
                        let e = per_eng.entry(key).or_insert((ty, 0.0));
                        e.1 += v;
                    }
                    let mut by_type: Vec<(String, f32)> = Vec::new();
                    for (ty, v) in per_eng.values() {
                        let label = match ty.as_str() {
                            "3d" => "3D",
                            "copy" => "Copy",
                            "videodecode" => "Video decode",
                            "videoencode" => "Video encode",
                            "compute" => "Maths",
                            "videoprocessing" => "Video processing",
                            "highpriority3d" => "3D high priority",
                            "highprioritycompute" => "Compute high priority",
                            _ => continue,
                        };
                        match by_type.iter_mut().find(|x| x.0 == label) {
                            Some(x) => x.1 = x.1.max(*v as f32),
                            None => by_type.push((label.to_string(), *v as f32)),
                        }
                    }
                    let order = ["3D", "Maths", "Copy", "Video decode", "Video encode", "Video processing", "3D high priority", "Compute high priority"];
                    by_type.sort_by_key(|x| order.iter().position(|o| *o == x.0).unwrap_or(99));
                    m.gpu = by_type.iter().map(|x| x.1).fold(0.0, f32::max).min(100.0);
                    m.engines = by_type;
                    let g = m.gpu;
                    push(&mut m.gpu_hist, g);
                    let pick = |arr: Vec<(String, f64)>| arr.iter().filter(|(n, _)| luid_tag.is_empty() || n.to_lowercase().contains(&luid_tag)).map(|x| x.1).sum::<f64>() as u64;
                    m.vram_used = pick(pdh_array(c_ded));
                    m.shared_used = pick(pdh_array(c_sha));
                    if let Some((a, nd)) = gsens {
                        if let Some((t, fan, pw, mm)) = a {
                            m.gpu_temp = (t > 1.0 && t < 130.0).then_some(t);
                            m.gpu_fan = (fan > 0 || m.gpu_fan.is_some()).then_some(fan);
                            m.gpu_power = (pw > 0.0).then_some(pw);
                            m.vram_mhz = (mm > 1.0).then_some(mm);
                            if let Some(t) = m.gpu_temp {
                                push(&mut m.temp_hist, t);
                            }
                        }
                        if let Some((f, fm)) = nd {
                            m.gpu_mhz = (f > 1.0).then_some(f);
                            m.gpu_mhz_max = (fm > 1.0).then_some(fm);
                        }
                    }
                }
                // --- disks ---
                if want & W_DISK != 0 {
                    m.disk_r = pdh_val(c_dr).unwrap_or(0.0);
                    m.disk_w = pdh_val(c_dw).unwrap_or(0.0);
                    m.disk_queue = pdh_val(c_dq).unwrap_or(0.0) as f32;
                    let mut act: Vec<(String, f32)> = pdh_array(c_didle).into_iter().filter(|(n, _)| n != "_Total").map(|(n, v)| (n, (100.0 - v as f32).clamp(0.0, 100.0))).collect();
                    act.sort_by(|a, b| a.0.cmp(&b.0));
                    m.disk_active = act.iter().map(|x| x.1).fold(0.0, f32::max);
                    m.disk_act = act;
                    let (r, w) = (m.disk_r as f32, m.disk_w as f32);
                    push(&mut m.disk_hr, r);
                    push(&mut m.disk_hw, w);
                    if let Some(d) = drv {
                        m.drives = d;
                    }
                }
                // --- network ---
                if want & W_NET != 0 {
                    sample_ifaces(&mut nprev, &mut m);
                    m.wsig = if m.wifi.as_ref().map(|i| i.up).unwrap_or(false) { crate::wlan::sample() } else { None };
                    if let Some(r) = m.wsig.as_ref().and_then(|s| s.rssi) {
                        push(&mut m.rssi_hist, (r + 100) as f32);
                    }
                } else {
                    nprev = None;
                }
                if (want & W_IP != 0 && n % 10 == 0) || (n < 3) {
                    fill_addresses(&mut m);
                }
                if let Some(pg) = ping {
                    m.ping_sent += 1;
                    match pg {
                        Some(ms) => {
                            m.ping = Some(ms);
                            push(&mut m.ping_hist, ms);
                        }
                        None => {
                            m.ping_lost += 1;
                            m.ping = None;
                            push(&mut m.ping_hist, -1.0);
                        }
                    }
                }
            }
            prof::add("monitor: loop", pc0);
            n += 1;
            if prof {
                let t3 = Instant::now();
                acc[0] += (t1 - t0).as_secs_f64() * 1000.0;
                acc[1] += (t2 - t1).as_secs_f64() * 1000.0;
                acc[2] += (t3 - t2).as_secs_f64() * 1000.0;
                acc[3] += (t3 - t0).as_secs_f64() * 1000.0;
                if n % 20 == 0 {
                    let line = format!("monitor/loop ms: pdh base {:.2} · pdh gpu {:.2} · rest {:.2} · total {:.2}\n", acc[0] / 20.0, acc[1] / 20.0, acc[2] / 20.0, acc[3] / 20.0);
                    let _ = std::fs::OpenOptions::new().create(true).append(true).open("prof.txt").and_then(|mut f| std::io::Write::write_all(&mut f, line.as_bytes()));
                    acc = [0.0; 4];
                }
            }
            // open panel: every second; widgets only: every 2 s
            std::thread::sleep(Duration::from_millis(if fast { 1000 } else { 2000 }));
        }
    });
}
