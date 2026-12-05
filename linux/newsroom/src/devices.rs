//! Every processor, graphics card and neural processor this computer reports (Devices.cs,
//! `shared/spec/models.md` section 4.2), read the Linux way:
//!
//! * CPU: `/proc/cpuinfo` for the name, `/sys/devices/system/cpu` for cores (performance and
//!   efficient cores from Intel's `cpu_core`/`cpu_atom` lists or Arm's `cpu_capacity`) and L3
//!   caches (de-duplicated by `shared_cpu_list`), and the processor's own feature flags.
//! * GPUs: the Vulkan devices (names, memory, integrated or not), joined to the DRM cards in
//!   `/sys/class/drm` by PCI vendor and device id. DRM cards Vulkan does not list are added with
//!   a name from the PCI id database when one is installed. AMD cards report their own and
//!   shared memory in sysfs.
//! * NPUs: `/sys/class/accel/accel*` (intel_vpu, amdxdna).
//!
//! Linux has no adapter LUIDs. An adapter's `luid` here is its PCI address packed as
//! `1 << 32 | domain << 16 | bus << 8 | device << 3 | function`, so [`crate::sensors`] can key
//! readings the same way; 0 means no readings.

use crate::machine::{self, Machine};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DeviceKind {
    Gpu,
    Npu,
}

impl std::fmt::Display for DeviceKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            DeviceKind::Gpu => "Gpu",
            DeviceKind::Npu => "Npu",
        })
    }
}

/// The processor (C# record `Processor`).
#[derive(Clone, Debug, PartialEq)]
pub struct Processor {
    pub name: String,
    pub performance: i32,
    pub efficient: i32,
    pub threads: i32,
    /// Total L3 cache in bytes.
    pub cache: i64,
    pub features: Vec<String>,
}

impl Processor {
    pub fn cores(&self) -> i32 {
        self.performance + self.efficient
    }
}

/// A GPU or NPU (C# record `Adapter`).
#[derive(Clone, Debug, PartialEq)]
pub struct Adapter {
    pub name: String,
    pub kind: DeviceKind,
    pub luid: i64,
    pub dedicated: i64,
    pub shared: i64,
    pub integrated: bool,
    pub driver: String,
}

/// Installed memory: the online memory blocks the kernel manages (closest to the installed
/// modules without root), else [`Machine::ram`].
pub fn installed_ram() -> i64 {
    let base = Path::new("/sys/devices/system/memory");
    let block = std::fs::read_to_string(base.join("block_size_bytes")).ok().and_then(|s| i64::from_str_radix(s.trim(), 16).ok());
    if let (Some(block), Ok(entries)) = (block, std::fs::read_dir(base)) {
        let online = entries
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("memory"))
            .filter(|e| std::fs::read_to_string(e.path().join("online")).map(|s| s.trim() == "1").unwrap_or(false))
            .count() as i64;
        if online > 0 {
            return online * block;
        }
    }
    Machine::current().ram
}

fn read(path: impl AsRef<Path>) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

/// A CPU list such as `0-3,8,10-11`.
fn cpu_list(s: &str) -> Vec<usize> {
    let mut out = Vec::new();
    for part in s.trim().split(',').filter(|p| !p.is_empty()) {
        match part.split_once('-') {
            Some((a, b)) => {
                if let (Ok(a), Ok(b)) = (a.trim().parse::<usize>(), b.trim().parse::<usize>()) {
                    out.extend(a..=b);
                }
            }
            None => {
                if let Ok(n) = part.trim().parse() {
                    out.push(n);
                }
            }
        }
    }
    out
}

/// A cache size such as `32768K` in bytes.
fn size(s: &str) -> i64 {
    let s = s.trim();
    let (n, unit) = s.split_at(s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len()));
    let n: i64 = n.parse().unwrap_or(0);
    match unit.trim() {
        "K" | "KB" => n << 10,
        "M" | "MB" => n << 20,
        "G" | "GB" => n << 30,
        _ => n,
    }
}

/// The CPU features in the fixed order Windows lists them.
pub fn features() -> Vec<String> {
    let mut found: Vec<(&str, bool)> = Vec::new();
    #[cfg(target_arch = "x86_64")]
    {
        found.push(("SSE4.2", std::arch::is_x86_feature_detected!("sse4.2")));
        found.push(("AVX", std::arch::is_x86_feature_detected!("avx")));
        found.push(("AVX2", std::arch::is_x86_feature_detected!("avx2")));
        found.push(("FMA", std::arch::is_x86_feature_detected!("fma")));
        found.push(("AVX-VNNI", std::arch::is_x86_feature_detected!("avxvnni")));
        found.push(("AVX-512", std::arch::is_x86_feature_detected!("avx512f")));
    }
    #[cfg(target_arch = "aarch64")]
    {
        found.push(("NEON", std::arch::is_aarch64_feature_detected!("neon")));
        found.push(("Dot product", std::arch::is_aarch64_feature_detected!("dotprod")));
    }
    found.into_iter().filter(|f| f.1).map(|f| f.0.to_string()).collect()
}

/// The processor (`Devices.Cpu`).
pub fn cpu() -> Processor {
    let name = std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|info| {
            info.lines()
                .find(|l| l.split(':').next().map(str::trim) == Some("model name"))
                .and_then(|l| l.split_once(':').map(|(_, v)| v.trim().to_string()))
        })
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "Unknown processor".into());
    let base = PathBuf::from("/sys/devices/system/cpu");
    let online = read(base.join("online")).map(|s| cpu_list(&s)).unwrap_or_default();
    let atoms = read("/sys/devices/cpu_atom/cpus").map(|s| cpu_list(&s)).unwrap_or_default();
    // One class per physical core: Intel hybrid (core 1, atom 0), else Arm capacity, else 0.
    let mut cores: Vec<(String, i64)> = Vec::new();
    for n in &online {
        let topo = base.join(format!("cpu{n}/topology"));
        let package = read(topo.join("physical_package_id")).unwrap_or_default();
        let core = read(topo.join("core_cpus_list")).or_else(|| read(topo.join("thread_siblings_list"))).or_else(|| read(topo.join("core_id"))).unwrap_or_else(|| n.to_string());
        let key = format!("{package}|{core}");
        if cores.iter().any(|c| c.0 == key) {
            continue;
        }
        let class = if !atoms.is_empty() {
            if atoms.contains(n) { 0 } else { 1 }
        } else {
            read(base.join(format!("cpu{n}/cpu_capacity"))).and_then(|s| s.parse().ok()).unwrap_or(0)
        };
        cores.push((key, class));
    }
    let top = cores.iter().map(|c| c.1).max().unwrap_or(0);
    let performance = cores.iter().filter(|c| c.1 == top).count() as i32;
    let efficient = cores.len() as i32 - performance;
    let mut caches: Vec<String> = Vec::new();
    let mut cache = 0i64;
    for n in &online {
        let Ok(entries) = std::fs::read_dir(base.join(format!("cpu{n}/cache"))) else { continue };
        for e in entries.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("index")) {
            if read(e.path().join("level")).as_deref() != Some("3") {
                continue;
            }
            let shared = read(e.path().join("shared_cpu_list")).unwrap_or_else(|| n.to_string());
            if caches.contains(&shared) {
                continue;
            }
            cache += read(e.path().join("size")).map(|s| size(&s)).unwrap_or(0);
            caches.push(shared);
        }
    }
    let threads = std::thread::available_parallelism().map(|n| n.get() as i32).unwrap_or(1);
    Processor { name, performance, efficient, threads, cache, features: features() }
}

/// A PCI address `0000:01:00.0` packed into an adapter id.
pub fn pci_id(address: &str) -> i64 {
    let parts: Vec<&str> = address.split([':', '.']).collect();
    if parts.len() != 4 {
        return 0;
    }
    let h = |s: &str| i64::from_str_radix(s, 16).unwrap_or(0);
    (1i64 << 32) | (h(parts[0]) << 16) | (h(parts[1]) << 8) | (h(parts[2]) << 3) | h(parts[3])
}

/// A DRM card or accelerator's PCI device.
struct PciDevice {
    address: String,
    vendor: u32,
    device: u32,
    driver: String,
    dir: PathBuf,
}

fn pci_device(dir: &Path) -> Option<PciDevice> {
    let real = std::fs::canonicalize(dir).ok()?;
    let address = real.file_name()?.to_string_lossy().into_owned();
    let hex = |name: &str| read(real.join(name)).and_then(|s| u32::from_str_radix(s.trim_start_matches("0x"), 16).ok());
    let driver = std::fs::read_link(real.join("driver")).ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
    Some(PciDevice { address, vendor: hex("vendor")?, device: hex("device")?, driver, dir: real })
}

/// The driver's version: the kernel module's own version, else the driver name.
fn driver_version(driver: &str) -> String {
    if driver.is_empty() {
        return String::new();
    }
    read(format!("/sys/module/{driver}/version")).unwrap_or_else(|| driver.to_string())
}

/// A name from the PCI id database (`pci.ids`), when it is installed.
fn pci_name(vendor: u32, device: u32) -> Option<String> {
    let db = ["/usr/share/hwdata/pci.ids", "/usr/share/misc/pci.ids", "/usr/share/pci.ids"].iter().find_map(|p| std::fs::read_to_string(p).ok())?;
    let v = format!("{vendor:04x}  ");
    let d = format!("\t{device:04x}  ");
    let mut in_vendor = false;
    let mut vendor_name = String::new();
    for line in db.lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if !line.starts_with('\t') {
            if in_vendor {
                return None;
            }
            if let Some(rest) = line.strip_prefix(&v) {
                in_vendor = true;
                vendor_name = rest.trim().to_string();
            }
            continue;
        }
        if in_vendor {
            if let Some(rest) = line.strip_prefix(&d) {
                let short = vendor_name.split([' ', ',']).next().unwrap_or("").to_string();
                return Some(format!("{short} {}", rest.trim()).trim().to_string());
            }
        }
    }
    None
}

/// Every GPU and NPU (`Devices.Adapters`), graphics first, discrete first, largest first.
pub fn adapters() -> Vec<Adapter> {
    let vulkan = machine::vulkan_devices();
    let mut cards: Vec<PciDevice> = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
        let mut names: Vec<String> = entries.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        for n in names.iter().filter(|n| n.strip_prefix("card").is_some_and(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()))) {
            if let Some(p) = pci_device(&Path::new("/sys/class/drm").join(n).join("device")) {
                if !cards.iter().any(|c| c.address == p.address) {
                    cards.push(p);
                }
            }
        }
    }
    let mut found: Vec<Adapter> = Vec::new();
    let mut used: Vec<String> = Vec::new();
    for v in &vulkan {
        let card = cards.iter().find(|c| c.vendor == v.vendor && c.device == v.device && !used.contains(&c.address));
        let mut a = Adapter {
            name: v.gpu.name.clone(),
            kind: DeviceKind::Gpu,
            luid: 0,
            dedicated: if v.gpu.integrated { 0 } else { v.gpu.memory },
            shared: if v.gpu.integrated { v.gpu.memory } else { v.host_heap },
            integrated: v.gpu.integrated,
            driver: String::new(),
        };
        if let Some(c) = card {
            used.push(c.address.clone());
            a.luid = pci_id(&c.address);
            a.driver = driver_version(&c.driver);
            if let Some(vram) = read(c.dir.join("mem_info_vram_total")).and_then(|s| s.parse::<i64>().ok()) {
                a.dedicated = vram;
            }
            if let Some(gtt) = read(c.dir.join("mem_info_gtt_total")).and_then(|s| s.parse::<i64>().ok()) {
                a.shared = gtt;
            }
        }
        if !found.iter().any(|f| f.luid != 0 && f.luid == a.luid) {
            found.push(a);
        }
    }
    for c in cards.iter().filter(|c| !used.contains(&c.address)) {
        let vram = read(c.dir.join("mem_info_vram_total")).and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
        let gtt = read(c.dir.join("mem_info_gtt_total")).and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
        // Integrated chips sit on bus 0.
        let integrated = c.address.split(':').nth(1) == Some("00");
        found.push(Adapter {
            name: pci_name(c.vendor, c.device).unwrap_or_else(|| format!("{} graphics ({:04x}:{:04x})", c.driver, c.vendor, c.device)),
            kind: DeviceKind::Gpu,
            luid: pci_id(&c.address),
            dedicated: vram,
            shared: gtt,
            integrated,
            driver: driver_version(&c.driver),
        });
    }
    // A neural processor without a compute driver is still worth showing.
    if let Ok(entries) = std::fs::read_dir("/sys/class/accel") {
        let mut names: Vec<String> = entries.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        for n in names {
            let Some(p) = pci_device(&Path::new("/sys/class/accel").join(&n).join("device")) else { continue };
            let name = pci_name(p.vendor, p.device).unwrap_or_else(|| format!("{} neural processor", p.driver));
            match found.iter().position(|a| crate::text::upper(&a.name) == crate::text::upper(&name)) {
                None => found.push(Adapter { name, kind: DeviceKind::Npu, luid: 0, dedicated: 0, shared: 0, integrated: true, driver: driver_version(&p.driver) }),
                Some(i) if found[i].driver.is_empty() => found[i].driver = driver_version(&p.driver),
                Some(_) => {}
            }
        }
    }
    found.sort_by(|a, b| a.kind.cmp(&b.kind).then(a.integrated.cmp(&b.integrated)).then(b.dedicated.cmp(&a.dedicated)));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists() {
        assert_eq!(cpu_list("0-3,8,10-11"), vec![0, 1, 2, 3, 8, 10, 11]);
        assert_eq!(size("32768K"), 32 << 20);
        assert_eq!(pci_id("0000:01:00.0"), (1 << 32) | (1 << 8));
    }
}
