//! What this computer can run models on, read from its drivers (Machine.cs,
//! `shared/spec/models.md` section 4.1).
//!
//! Linux reads the same driver APIs as Windows: the CUDA driver API from `libcuda.so.1` and the
//! Vulkan loader `libvulkan.so.1`, both opened at run time so the app starts without them.
//! The CUDA 12 runtime on Linux is 12.8 (driver 12080 or later), because llama.cpp b12716 ships
//! no CUDA 12.4 build for Linux (`decisions.md`).

use crate::models::runtimes;
use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
use std::sync::OnceLock;

/// A graphics card or chip (C# record `Gpu`).
#[derive(Clone, Debug, PartialEq)]
pub struct Gpu {
    pub name: String,
    pub memory: i64,
    pub integrated: bool,
}

impl Gpu {
    pub fn new(name: &str, memory: i64, integrated: bool) -> Gpu {
        Gpu { name: name.to_string(), memory, integrated }
    }
}

/// The backend models run on, and the cards behind it (C# record `Machine`).
#[derive(Clone, Debug, PartialEq)]
pub struct Machine {
    /// `cuda`, `vulkan` or `cpu`.
    pub backend: String,
    /// Driver or API version text.
    pub api: String,
    /// `13.5`, `12.8` or "".
    pub toolkit: String,
    /// The cards models run on.
    pub gpus: Vec<Gpu>,
    /// Other cards seen.
    pub unused: Vec<Gpu>,
    /// Physical memory available to the process (`GC.GetGCMemoryInfo().TotalAvailableMemoryBytes`).
    pub ram: i64,
}

impl Machine {
    pub fn new(backend: &str, api: &str, toolkit: &str, gpus: Vec<Gpu>, unused: Vec<Gpu>) -> Machine {
        Machine { backend: backend.into(), api: api.into(), toolkit: toolkit.into(), gpus, unused, ram: available_memory() }
    }

    /// This computer, detected once per process.
    pub fn current() -> &'static Machine {
        static CURRENT: OnceLock<Machine> = OnceLock::new();
        CURRENT.get_or_init(detect)
    }

    pub fn gpu_memory(&self) -> i64 {
        self.gpus.iter().map(|g| g.memory).sum()
    }

    /// True when every card models run on is integrated (they share system memory).
    pub fn shared_memory(&self) -> bool {
        !self.gpus.is_empty() && self.gpus.iter().all(|g| g.integrated)
    }

    /// Cards by name, in order: `2 × NVIDIA GeForce RTX 3090, …`.
    pub fn gpu_names(&self) -> String {
        let mut groups: Vec<(&str, usize)> = Vec::new();
        for g in &self.gpus {
            match groups.iter_mut().find(|(n, _)| *n == g.name) {
                Some(e) => e.1 += 1,
                None => groups.push((&g.name, 1)),
            }
        }
        groups.iter().map(|(n, c)| if *c > 1 { format!("{c} × {n}") } else { n.to_string() }).collect::<Vec<_>>().join(", ")
    }
}

/// `arm64` on 64-bit Arm, otherwise `x64`.
pub fn arch() -> &'static str {
    if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" }
}

/// Physical memory available to this process: `MemTotal` from `/proc/meminfo`, capped by the
/// cgroup memory limit when that is lower (as .NET does in containers).
pub fn available_memory() -> i64 {
    let total = meminfo("MemTotal").unwrap_or(0);
    match cgroup_limit() {
        Some(limit) if limit > 0 && (total == 0 || limit < total) => limit,
        _ => total,
    }
}

/// A `/proc/meminfo` value in bytes.
pub fn meminfo(key: &str) -> Option<i64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = text.lines().find(|l| l.split(':').next() == Some(key))?;
    let kb: i64 = line.split(':').nth(1)?.trim().trim_end_matches("kB").trim().parse().ok()?;
    Some(kb * 1024)
}

fn cgroup_limit() -> Option<i64> {
    let read = |p: &str| std::fs::read_to_string(p).ok().and_then(|s| s.trim().parse::<i64>().ok());
    if let Ok(groups) = std::fs::read_to_string("/proc/self/cgroup") {
        for line in groups.lines() {
            if let Some(path) = line.strip_prefix("0::") {
                if let Some(v) = read(&format!("/sys/fs/cgroup{}/memory.max", path.trim_end_matches('/'))) {
                    return Some(v);
                }
            }
        }
    }
    read("/sys/fs/cgroup/memory.max").or_else(|| read("/sys/fs/cgroup/memory/memory.limit_in_bytes").filter(|v| *v < (1i64 << 60)))
}

fn detect() -> Machine {
    let vulkan = vulkan_devices();
    let seen: Vec<Gpu> = vulkan.iter().map(|v| v.gpu.clone()).collect();
    if let Some(cuda) = from_cuda(&seen) {
        return cuda;
    }
    // One vendor at a time: a driver cannot pool memory with another vendor's card.
    let mut groups: Vec<(u32, Vec<&VulkanDevice>)> = Vec::new();
    for v in vulkan.iter().filter(|v| !v.gpu.integrated) {
        match groups.iter_mut().find(|(vendor, _)| *vendor == v.vendor) {
            Some(g) => g.1.push(v),
            None => groups.push((v.vendor, vec![v])),
        }
    }
    let mut chosen: Vec<&VulkanDevice> = Vec::new();
    let mut best = i64::MIN;
    for (_, g) in &groups {
        let sum: i64 = g.iter().map(|v| v.gpu.memory).sum();
        if chosen.is_empty() || sum > best {
            best = sum;
            chosen = g.clone();
        }
    }
    if groups.is_empty() {
        let mut all: Vec<&VulkanDevice> = vulkan.iter().collect();
        all.sort_by(|a, b| b.gpu.memory.cmp(&a.gpu.memory));
        chosen = all.into_iter().take(1).collect();
    }
    if chosen.is_empty() || !runtimes::exists("vulkan", "") {
        return Machine::new("cpu", "", "", Vec::new(), seen);
    }
    let gpus: Vec<Gpu> = chosen.iter().map(|v| v.gpu.clone()).collect();
    let api = chosen.iter().map(|v| v.api).min().unwrap_or(0);
    let mut unused: Vec<Gpu> = Vec::new();
    for g in seen {
        if !gpus.contains(&g) && !unused.contains(&g) {
            unused.push(g);
        }
    }
    Machine::new("vulkan", &format!("{}.{}", api >> 22, (api >> 12) & 0x3ff), "", gpus, unused)
}

/// Opens a system library and keeps it loaded for the life of the process (as .NET does).
fn load(name: &str) -> Option<&'static libloading::Library> {
    // SAFETY: loading a driver library runs its initialisers, as on every OS.
    let lib = unsafe { libloading::Library::new(name) }.ok()?;
    Some(Box::leak(Box::new(lib)))
}

fn symbol<T: Copy>(lib: &libloading::Library, name: &[u8]) -> Option<T> {
    // SAFETY: the caller names the C signature of the export.
    unsafe { lib.get::<T>(name).ok().map(|s| *s) }
}

// ---- CUDA ----------------------------------------------------------------------------------

/// CUDA toolkits tried in order: (toolkit, minimum driver, minimum compute capability × 10).
pub const CUDA_TOOLKITS: [(&str, i32, i32); 2] = [("13.5", 13000, 75), ("12.8", 12080, 50)];

fn from_cuda(seen: &[Gpu]) -> Option<Machine> {
    type Init = unsafe extern "C" fn(c_uint) -> c_int;
    type IntOut = unsafe extern "C" fn(*mut c_int) -> c_int;
    type Get = unsafe extern "C" fn(*mut c_int, c_int) -> c_int;
    type Name = unsafe extern "C" fn(*mut c_char, c_int, c_int) -> c_int;
    type Memory = unsafe extern "C" fn(*mut usize, c_int) -> c_int;
    type Attribute = unsafe extern "C" fn(*mut c_int, c_int, c_int) -> c_int;
    let lib = load("libcuda.so.1")?;
    let init: Init = symbol(lib, b"cuInit\0")?;
    let get_version: IntOut = symbol(lib, b"cuDriverGetVersion\0")?;
    let get_count: IntOut = symbol(lib, b"cuDeviceGetCount\0")?;
    let get: Get = symbol(lib, b"cuDeviceGet\0")?;
    let get_name: Name = symbol(lib, b"cuDeviceGetName\0")?;
    let get_memory: Memory = symbol(lib, b"cuDeviceTotalMem_v2\0")?;
    let get_attribute: Attribute = symbol(lib, b"cuDeviceGetAttribute\0")?;
    let mut version: c_int = 0;
    let mut count: c_int = 0;
    // SAFETY: CUDA driver API calls with valid out-pointers.
    unsafe {
        if init(0) != 0 || get_version(&mut version) != 0 || get_count(&mut count) != 0 {
            return None;
        }
    }
    let mut cards: Vec<(Gpu, i32)> = Vec::new();
    for i in 0..count {
        let mut device: c_int = 0;
        let mut name = [0 as c_char; 256];
        let mut memory: usize = 0;
        let (mut major, mut minor, mut integrated): (c_int, c_int, c_int) = (0, 0, 0);
        const CAPABILITY_MAJOR: c_int = 75;
        const CAPABILITY_MINOR: c_int = 76;
        const IS_INTEGRATED: c_int = 18;
        // SAFETY: as above; the name buffer is 256 bytes.
        let ok = unsafe {
            get(&mut device, i) == 0
                && get_name(name.as_mut_ptr(), 256, device) == 0
                && get_memory(&mut memory, device) == 0
                && get_attribute(&mut major, CAPABILITY_MAJOR, device) == 0
                && get_attribute(&mut minor, CAPABILITY_MINOR, device) == 0
                && get_attribute(&mut integrated, IS_INTEGRATED, device) == 0
        };
        if !ok {
            continue;
        }
        // SAFETY: the driver writes a NUL-terminated name; the last byte is forced to NUL.
        name[255] = 0;
        let text = unsafe { CStr::from_ptr(name.as_ptr()) }.to_string_lossy().into_owned();
        cards.push((Gpu::new(&text, memory as i64, integrated != 0), major * 10 + minor));
    }
    // CUDA 13 dropped cards before compute capability 7.5; CUDA 12 still covers back to 5.0.
    for (toolkit, driver, level) in CUDA_TOOLKITS {
        if version < driver || !runtimes::exists("cuda", toolkit) {
            continue;
        }
        let usable: Vec<Gpu> = cards.iter().filter(|c| c.1 >= level).map(|c| c.0.clone()).collect();
        if usable.is_empty() {
            continue;
        }
        let unused = seen.iter().filter(|g| !usable.iter().any(|u| u.name == g.name)).cloned().collect();
        return Some(Machine::new("cuda", &format!("{}.{}", version / 1000, version % 1000 / 10), toolkit, usable, unused));
    }
    None
}

// ---- Vulkan --------------------------------------------------------------------------------

#[repr(C)]
struct ApplicationInfo {
    kind: c_int,
    next: *const c_void,
    name: *const c_char,
    version: c_uint,
    engine: *const c_char,
    engine_version: c_uint,
    api: c_uint,
}

#[repr(C)]
struct InstanceInfo {
    kind: c_int,
    next: *const c_void,
    flags: c_uint,
    application: *const ApplicationInfo,
    layer_count: c_uint,
    layers: *const c_void,
    extension_count: c_uint,
    extensions: *const c_void,
}

const VULKAN_12: u32 = (1 << 22) | (2 << 12);

/// A Vulkan device as the hardware query sees it.
#[derive(Clone, Debug)]
pub struct VulkanDevice {
    pub gpu: Gpu,
    pub vendor: u32,
    pub device: u32,
    pub api: u32,
    /// The largest heap that is not device-local (host memory the card can use), in bytes.
    pub host_heap: i64,
}

/// Every hardware Vulkan device (integrated, discrete or virtual) that supports Vulkan 1.2, with
/// a second integrated device of the same vendor dropped. Empty without a Vulkan loader.
pub fn vulkan_devices() -> Vec<VulkanDevice> {
    static DEVICES: OnceLock<Vec<VulkanDevice>> = OnceLock::new();
    DEVICES
        .get_or_init(|| {
            // Overlays and capture tools hook in as implicit layers. A hardware query does not want them.
            const LAYERS: &str = "VK_LOADER_LAYERS_DISABLE";
            let previous = std::env::var_os(LAYERS);
            // SAFETY: as on Windows, the variable is set only around the query.
            unsafe { std::env::set_var(LAYERS, "~implicit~") };
            let found = query_vulkan();
            // SAFETY: restoring the previous value.
            unsafe {
                match previous {
                    Some(v) => std::env::set_var(LAYERS, v),
                    None => std::env::remove_var(LAYERS),
                }
            }
            found
        })
        .clone()
}

fn query_vulkan() -> Vec<VulkanDevice> {
    type Create = unsafe extern "C" fn(*const InstanceInfo, *const c_void, *mut *mut c_void) -> c_int;
    type Destroy = unsafe extern "C" fn(*mut c_void, *const c_void);
    type Enumerate = unsafe extern "C" fn(*mut c_void, *mut c_uint, *mut *mut c_void) -> c_int;
    type Properties = unsafe extern "C" fn(*mut c_void, *mut u8);
    let Some(lib) = load("libvulkan.so.1") else { return Vec::new() };
    let (Some(create), Some(destroy), Some(enumerate), Some(properties), Some(memory)) = (
        symbol::<Create>(lib, b"vkCreateInstance\0"),
        symbol::<Destroy>(lib, b"vkDestroyInstance\0"),
        symbol::<Enumerate>(lib, b"vkEnumeratePhysicalDevices\0"),
        symbol::<Properties>(lib, b"vkGetPhysicalDeviceProperties\0"),
        symbol::<Properties>(lib, b"vkGetPhysicalDeviceMemoryProperties\0"),
    ) else {
        return Vec::new();
    };
    let app = ApplicationInfo {
        kind: 0,
        next: std::ptr::null(),
        name: std::ptr::null(),
        version: 0,
        engine: std::ptr::null(),
        engine_version: 0,
        api: VULKAN_12,
    };
    let info = InstanceInfo {
        kind: 1,
        next: std::ptr::null(),
        flags: 0,
        application: &app,
        layer_count: 0,
        layers: std::ptr::null(),
        extension_count: 0,
        extensions: std::ptr::null(),
    };
    let mut instance: *mut c_void = std::ptr::null_mut();
    // SAFETY: Vulkan calls with valid structures; buffers exceed the 824/520-byte structures.
    unsafe {
        if create(&info, std::ptr::null(), &mut instance) != 0 {
            return Vec::new();
        }
        let mut found: Vec<VulkanDevice> = Vec::new();
        let mut count: c_uint = 0;
        if enumerate(instance, &mut count, std::ptr::null_mut()) == 0 && count > 0 {
            let mut handles = vec![std::ptr::null_mut::<c_void>(); count as usize];
            if enumerate(instance, &mut count, handles.as_mut_ptr()) == 0 {
                let mut d = vec![0u8; 2048];
                let mut m = vec![0u8; 2048];
                for &handle in handles.iter().take(count as usize) {
                    properties(handle, d.as_mut_ptr());
                    let u = |b: &[u8], at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
                    let api = u(&d, 0);
                    let vendor = u(&d, 8);
                    let device = u(&d, 12);
                    let kind = u(&d, 16);
                    // 1 integrated, 2 discrete, 3 virtual. The rest are software renderers.
                    if !(1..=3).contains(&kind) || api < VULKAN_12 {
                        continue;
                    }
                    let end = d[20..276].iter().position(|&b| b == 0).unwrap_or(256);
                    let name = String::from_utf8_lossy(&d[20..20 + end]).into_owned();
                    memory(handle, m.as_mut_ptr());
                    let heaps = u(&m, 260).min(16) as usize;
                    let (mut local, mut host) = (0i64, 0i64);
                    for i in 0..heaps {
                        let at = 264 + i * 16;
                        let size = i64::from_le_bytes(m[at..at + 8].try_into().unwrap());
                        const DEVICE_LOCAL: u32 = 1;
                        if u(&m, at + 8) & DEVICE_LOCAL != 0 {
                            local = local.max(size);
                        } else {
                            host = host.max(size);
                        }
                    }
                    let gpu = Gpu::new(&name, local, kind == 1);
                    // Two drivers can expose the same integrated chip.
                    if !gpu.integrated || !found.iter().any(|f| f.gpu.integrated && f.vendor == vendor) {
                        found.push(VulkanDevice { gpu, vendor, device, api, host_heap: host });
                    }
                }
            }
        }
        destroy(instance, std::ptr::null());
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        let m = Machine::new("cuda", "13.0", "13.5", vec![Gpu::new("A", 1, false), Gpu::new("A", 1, false), Gpu::new("B", 2, false)], vec![]);
        assert_eq!(m.gpu_names(), "2 × A, B");
        assert_eq!(m.gpu_memory(), 4);
        assert!(!m.shared_memory());
    }
}
