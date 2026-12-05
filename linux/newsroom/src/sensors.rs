//! Live usage (Sensors.cs, `shared/spec/models.md` section 4.3), read the Linux way:
//! processor load from `/proc/stat` deltas, memory from `/proc/meminfo` (used = total −
//! available), AMD cards from sysfs (`gpu_busy_percent`, `mem_info_vram_used`,
//! `mem_info_gtt_used`) and NVIDIA cards through NVML (`libnvidia-ml.so.1`). Readings are keyed
//! by the adapter ids [`crate::devices`] gives. A missing reading is `None` (shown as `—`).

use crate::dotnet_json;
use std::collections::BTreeMap;
use std::ffi::{CStr, c_char, c_int, c_uint};
use std::sync::{Mutex, OnceLock};

/// One adapter's reading (C# record `AdapterReading`). Load is a percentage.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct AdapterReading {
    pub load: Option<f64>,
    pub dedicated: Option<i64>,
    pub shared: Option<i64>,
    pub temperature: Option<f64>,
    pub watts: Option<f64>,
    pub watt_limit: Option<f64>,
}

/// .NET's record text: `AdapterReading { Load = 12, Dedicated = 345, Shared = , … }`.
impl std::fmt::Display for AdapterReading {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let d = |v: Option<f64>| v.map(dotnet_json::double).unwrap_or_default();
        let l = |v: Option<i64>| v.map(|x| x.to_string()).unwrap_or_default();
        write!(
            f,
            "AdapterReading {{ Load = {}, Dedicated = {}, Shared = {}, Temperature = {}, Watts = {}, WattLimit = {} }}",
            d(self.load),
            l(self.dedicated),
            l(self.shared),
            d(self.temperature),
            d(self.watts),
            d(self.watt_limit)
        )
    }
}

/// A sample of the whole machine (C# record `Reading`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Reading {
    pub cpu: Option<f64>,
    pub ram_used: i64,
    pub ram_total: i64,
    /// By adapter id ([`crate::devices::Adapter::luid`]).
    pub adapters: BTreeMap<i64, AdapterReading>,
    /// NVML readings by card name, in NVIDIA's order for cards that share a name.
    pub nvidia: Vec<(String, Vec<AdapterReading>)>,
}

/// Samples usage. Create it when the hardware strip appears and read it once a second.
pub struct Sensors {
    last: Mutex<Option<(u64, u64)>>,
}

impl Default for Sensors {
    fn default() -> Self {
        Sensors::new()
    }
}

/// (busy, total) jiffies from the first line of `/proc/stat`.
fn cpu_times() -> Option<(u64, u64)> {
    let stat = std::fs::read_to_string("/proc/stat").ok()?;
    let line = stat.lines().next()?;
    let v: Vec<u64> = line.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
    if v.len() < 4 {
        return None;
    }
    // user nice system idle iowait irq softirq steal (guest time is already in user).
    let total: u64 = v.iter().take(8).sum();
    let idle = v[3] + v.get(4).copied().unwrap_or(0);
    Some((total - idle, total))
}

impl Sensors {
    /// Starts sampling; the first reading compares with this moment.
    pub fn new() -> Sensors {
        Sensors { last: Mutex::new(cpu_times()) }
    }

    pub fn read(&self) -> Reading {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let now = cpu_times();
        let cpu = match (*last, now) {
            (Some((b0, t0)), Some((b1, t1))) if t1 > t0 => Some((100.0 * (b1.saturating_sub(b0)) as f64 / (t1 - t0) as f64).clamp(0.0, 100.0)),
            _ => None,
        };
        *last = now;
        let total = crate::machine::meminfo("MemTotal").unwrap_or(0);
        let available = crate::machine::meminfo("MemAvailable").unwrap_or(0);
        Reading { cpu, ram_used: total - available, ram_total: total, adapters: drm(), nvidia: nvml::read() }
    }
}

fn number(path: std::path::PathBuf) -> Option<i64> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// Readings the kernel gives for DRM cards (AMD reports load and memory; others mostly nothing).
fn drm() -> BTreeMap<i64, AdapterReading> {
    let mut out = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir("/sys/class/drm") else { return out };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !name.strip_prefix("card").is_some_and(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit())) {
            continue;
        }
        let Ok(dir) = std::fs::canonicalize(e.path().join("device")) else { continue };
        let id = crate::devices::pci_id(&dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        let r = AdapterReading {
            load: number(dir.join("gpu_busy_percent")).map(|v| (v as f64).clamp(0.0, 100.0)),
            dedicated: number(dir.join("mem_info_vram_used")),
            shared: number(dir.join("mem_info_gtt_used")),
            ..AdapterReading::default()
        };
        if id != 0 && (r.load.is_some() || r.dedicated.is_some() || r.shared.is_some()) {
            out.insert(id, r);
        }
    }
    out
}

/// NVIDIA's management library, which ships with the driver.
pub mod nvml {
    use super::*;

    struct Api {
        count: unsafe extern "C" fn(*mut c_uint) -> c_int,
        handle: unsafe extern "C" fn(c_uint, *mut *mut std::ffi::c_void) -> c_int,
        name: unsafe extern "C" fn(*mut std::ffi::c_void, *mut c_char, c_uint) -> c_int,
        utilization: Option<unsafe extern "C" fn(*mut std::ffi::c_void, *mut [c_uint; 2]) -> c_int>,
        memory: Option<unsafe extern "C" fn(*mut std::ffi::c_void, *mut [u64; 3]) -> c_int>,
        temperature: Option<unsafe extern "C" fn(*mut std::ffi::c_void, c_int, *mut c_uint) -> c_int>,
        power: Option<unsafe extern "C" fn(*mut std::ffi::c_void, *mut c_uint) -> c_int>,
        limit: Option<unsafe extern "C" fn(*mut std::ffi::c_void, *mut c_uint) -> c_int>,
    }

    fn api() -> Option<&'static Api> {
        static API: OnceLock<Option<Api>> = OnceLock::new();
        API.get_or_init(|| {
            // SAFETY: loading NVIDIA's library and naming its C signatures.
            unsafe {
                let lib = libloading::Library::new("libnvidia-ml.so.1").ok()?;
                let lib: &'static libloading::Library = Box::leak(Box::new(lib));
                let init = lib.get::<unsafe extern "C" fn() -> c_int>(b"nvmlInit_v2\0").ok()?;
                if init() != 0 {
                    return None;
                }
                macro_rules! get {
                    ($n:expr) => {
                        lib.get($n).ok().map(|s| *s)
                    };
                }
                Some(Api {
                    count: get!(b"nvmlDeviceGetCount_v2\0")?,
                    handle: get!(b"nvmlDeviceGetHandleByIndex_v2\0")?,
                    name: get!(b"nvmlDeviceGetName\0")?,
                    utilization: get!(b"nvmlDeviceGetUtilizationRates\0"),
                    memory: get!(b"nvmlDeviceGetMemoryInfo\0"),
                    temperature: get!(b"nvmlDeviceGetTemperature\0"),
                    power: get!(b"nvmlDeviceGetPowerUsage\0"),
                    limit: get!(b"nvmlDeviceGetEnforcedPowerLimit\0"),
                })
            }
        })
        .as_ref()
    }

    /// Whether NVML reads this card: the library loaded and the name starts with `NVIDIA`.
    pub fn supported(card: &str) -> bool {
        api().is_some() && crate::text::upper(card).starts_with("NVIDIA")
    }

    /// Readings by card name, in NVIDIA's order for cards that share a name.
    pub fn read() -> Vec<(String, Vec<AdapterReading>)> {
        let mut out: Vec<(String, Vec<AdapterReading>)> = Vec::new();
        let Some(a) = api() else { return out };
        let mut n: c_uint = 0;
        // SAFETY: NVML calls with valid out-pointers and buffer sizes.
        unsafe {
            if (a.count)(&mut n) != 0 {
                return out;
            }
            for i in 0..n {
                let mut device = std::ptr::null_mut();
                let mut text = [0 as c_char; 96];
                if (a.handle)(i, &mut device) != 0 || (a.name)(device, text.as_mut_ptr(), 96) != 0 {
                    continue;
                }
                text[95] = 0;
                let name = CStr::from_ptr(text.as_ptr()).to_string_lossy().into_owned();
                let mut rates = [0 as c_uint; 2];
                let mut bytes = [0u64; 3];
                let (mut heat, mut milliwatts, mut cap): (c_uint, c_uint, c_uint) = (0, 0, 0);
                let r = AdapterReading {
                    load: a.utilization.filter(|f| f(device, &mut rates) == 0).map(|_| rates[0] as f64),
                    dedicated: a.memory.filter(|f| f(device, &mut bytes) == 0).map(|_| bytes[2] as i64),
                    shared: None,
                    temperature: a.temperature.filter(|f| f(device, 0, &mut heat) == 0).map(|_| heat as f64),
                    watts: a.power.filter(|f| f(device, &mut milliwatts) == 0).map(|_| milliwatts as f64 / 1000.0),
                    watt_limit: a.limit.filter(|f| f(device, &mut cap) == 0).map(|_| cap as f64 / 1000.0),
                };
                match out.iter_mut().find(|e| e.0 == name) {
                    Some(e) => e.1.push(r),
                    None => out.push((name, vec![r])),
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_text() {
        let r = AdapterReading { load: Some(12.5), dedicated: Some(345), ..AdapterReading::default() };
        assert_eq!(r.to_string(), "AdapterReading { Load = 12.5, Dedicated = 345, Shared = , Temperature = , Watts = , WattLimit =  }");
    }
}
