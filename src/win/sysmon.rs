//! System values for live icons: `system.cpu`,
//! `system.ram`, `system.gpu`, `system.gpu_memory` and `system.disk`, each
//! a percent. Windows
//! gives these only on request, so a worker reads them every two seconds,
//! and only once a live icon uses one. The GPU's figure comes from
//! Windows' performance counters (the 3D engine's use, as Task Manager
//! shows it), through pdh.dll loaded by hand only then; GPU memory is the
//! "GPU Adapter Memory" counter over the size DXGI gives.

use super::util::{post_box, wide, WM_APP_SYSVALS};
use std::collections::HashMap;
use windows::core::PCWSTR;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

/// How often the values are read.
const EVERY: std::time::Duration = std::time::Duration::from_secs(2);

fn ft(f: FILETIME) -> u64 {
    (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64
}

fn times() -> Option<(u64, u64)> {
    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
    // Kernel time includes idle time.
    Some((ft(idle), ft(kernel) + ft(user)))
}

fn ram() -> Option<f64> {
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m) }.ok()?;
    Some(m.dwMemoryLoad as f64)
}

fn disk() -> Option<f64> {
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()) + "\\";
    let w = wide(&drive);
    let (mut free, mut total) = (0u64, 0u64);
    unsafe { GetDiskFreeSpaceExW(PCWSTR(w.as_ptr()), None, Some(&mut total), Some(&mut free)) }.ok()?;
    (total > 0).then(|| (total - free) as f64 * 100.0 / total as f64)
}

type OpenQuery = unsafe extern "system" fn(*const u16, usize, *mut isize) -> u32;
type AddCounter = unsafe extern "system" fn(isize, *const u16, usize, *mut isize) -> u32;
type Collect = unsafe extern "system" fn(isize) -> u32;
type GetArray = unsafe extern "system" fn(isize, u32, *mut u32, *mut u32, *mut u8) -> u32;

/// A performance counter with an instance per GPU engine or adapter,
/// through PDH.
struct Pdh {
    query: isize,
    counter: isize,
    collect: Collect,
    get: GetArray,
}

impl Pdh {
    fn open(path: &str) -> Option<Pdh> {
        unsafe {
            let pdh = LoadLibraryW(windows::core::w!("pdh.dll")).ok()?;
            // SAFETY: documented exports of pdh.dll, and the types above repeat their
            // signatures.
            let open: OpenQuery = std::mem::transmute(GetProcAddress(pdh, windows::core::s!("PdhOpenQueryW"))?);
            let add: AddCounter = std::mem::transmute(GetProcAddress(pdh, windows::core::s!("PdhAddEnglishCounterW"))?);
            let collect: Collect = std::mem::transmute(GetProcAddress(pdh, windows::core::s!("PdhCollectQueryData"))?);
            let get: GetArray =
                std::mem::transmute(GetProcAddress(pdh, windows::core::s!("PdhGetFormattedCounterArrayW"))?);
            let mut query = 0isize;
            if open(std::ptr::null(), 0, &mut query) != 0 {
                return None;
            }
            let path = wide(path);
            let mut counter = 0isize;
            if add(query, path.as_ptr(), 0, &mut counter) != 0 {
                return None;
            }
            collect(query);
            Some(Pdh { query, counter, collect, get })
        }
    }

    /// Each instance's name and value now.
    fn items(&self) -> Option<Vec<(String, f64)>> {
        const PDH_FMT_DOUBLE: u32 = 0x200;
        const PDH_MORE_DATA: u32 = 0x8000_07D2;
        // Each item: the instance's name (a pointer), then the value: a
        // status, padding, and the double.
        const ITEM: usize = 24;
        unsafe {
            if (self.collect)(self.query) != 0 {
                return None;
            }
            let (mut size, mut count) = (0u32, 0u32);
            let r = (self.get)(self.counter, PDH_FMT_DOUBLE, &mut size, &mut count, std::ptr::null_mut());
            if r != PDH_MORE_DATA || size == 0 {
                return Some(Vec::new());
            }
            let mut buf = vec![0u64; (size as usize).div_ceil(8)];
            if (self.get)(self.counter, PDH_FMT_DOUBLE, &mut size, &mut count, buf.as_mut_ptr() as *mut u8) != 0 {
                return None;
            }
            // SAFETY: the call filled `buf` with `count` items of `ITEM` bytes, then the
            // names they point to, inside `buf`. The `u64`s keep it aligned for the
            // pointers and doubles.
            let base = buf.as_ptr() as *const u8;
            let mut out = Vec::new();
            for i in 0..count as usize {
                let status = *(base.add(i * ITEM + 8) as *const u32);
                if status != 0 {
                    continue;
                }
                let name = *(base.add(i * ITEM) as *const *const u16);
                let name = if name.is_null() { String::new() } else { PCWSTR(name).to_string().unwrap_or_default() };
                out.push((name, *(base.add(i * ITEM + 16) as *const f64)));
            }
            Some(out)
        }
    }
}

/// Each hardware GPU's own memory, by its adapter id as the performance
/// counters name it (`luid_0x..._0x...`), from DXGI.
fn gpu_memory_sizes() -> Vec<(String, f64)> {
    use windows::Win32::Graphics::Dxgi::*;
    let Ok(f) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else { return Vec::new() };
    let mut out = Vec::new();
    for i in 0..16 {
        let Ok(a) = (unsafe { f.EnumAdapters1(i) }) else { break };
        let Ok(d) = (unsafe { a.GetDesc1() }) else { continue };
        if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 || d.DedicatedVideoMemory == 0 {
            continue;
        }
        out.push((
            format!("luid_0x{:08x}_0x{:08x}", d.AdapterLuid.HighPart as u32, d.AdapterLuid.LowPart),
            d.DedicatedVideoMemory as f64,
        ));
    }
    out
}

/// The busiest GPU's own memory in use, as a percent of its size: the
/// "Dedicated Usage" counter per adapter, over DXGI's dedicated memory.
fn gpu_memory(used: &Pdh, sizes: &[(String, f64)]) -> Option<f64> {
    let items = used.items()?;
    sizes
        .iter()
        .map(|(luid, total)| {
            let u: f64 = items.iter().filter(|(n, _)| n.to_ascii_lowercase().starts_with(luid)).map(|(_, v)| *v).sum();
            (u * 100.0 / total).min(100.0)
        })
        .max_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
}

pub fn start() {
    let _ = std::thread::Builder::new().name("sysmon".into()).stack_size(128 * 1024).spawn(|| {
        let gpu = Pdh::open("\\GPU Engine(*engtype_3D)\\Utilization Percentage");
        let vram = Pdh::open("\\GPU Adapter Memory(*)\\Dedicated Usage");
        let sizes = gpu_memory_sizes();
        let mut last = times();
        loop {
            std::thread::sleep(EVERY);
            let mut v: HashMap<String, String> = HashMap::new();
            let now = times();
            if let (Some((i0, t0)), Some((i1, t1))) = (last, now) {
                let (di, dt) = (i1.saturating_sub(i0), t1.saturating_sub(t0));
                if dt > 0 {
                    v.insert("cpu".into(), format!("{:.1}", 100.0 * (dt.saturating_sub(di)) as f64 / dt as f64));
                }
            }
            last = now;
            if let Some(r) = ram() {
                v.insert("ram".into(), format!("{r:.1}"));
            }
            if let Some(d) = disk() {
                v.insert("disk".into(), format!("{d:.1}"));
            }
            if let Some(g) = gpu.as_ref().and_then(Pdh::items) {
                v.insert("gpu".into(), format!("{:.1}", g.iter().map(|(_, x)| x).sum::<f64>().min(100.0)));
            }
            if let Some(m) = vram.as_ref().and_then(|p| gpu_memory(p, &sizes)) {
                v.insert("gpu_memory".into(), format!("{m:.1}"));
            }
            post_box(WM_APP_SYSVALS, v);
        }
    });
}
