// Every processor, graphics chip and neural processor (windows/Newsroom/Devices.cs,
// models.md 4.2). Windows asks the registry and DXCore; a Mac answers through sysctl and
// Metal. Apple silicon also has the Neural Engine, which has no public API: it is shown as
// an "Apple Neural Engine" NPU. Off a Mac (Linux builds of the checks) /proc is read.
import Foundation
#if os(macOS) && canImport(Metal)
import Metal
#endif

public enum DeviceKind: String, Sendable, Equatable {
    case gpu = "Gpu"
    case npu = "Npu"
}

public struct Processor: Sendable, Equatable {
    public let name: String
    public let performance: Int
    public let efficient: Int
    public let threads: Int
    public let cache: Int64
    public let features: [String]

    public init(name: String, performance: Int, efficient: Int, threads: Int, cache: Int64, features: [String]) {
        self.name = name
        self.performance = performance
        self.efficient = efficient
        self.threads = threads
        self.cache = cache
        self.features = features
    }

    public var cores: Int { performance + efficient }
}

/// A GPU or NPU. `luid` links it to the live readings (the IOKit registry ID on a Mac);
/// 0 means no readings.
public struct Adapter: Sendable, Equatable {
    public let name: String
    public let kind: DeviceKind
    public let luid: Int64
    public let dedicated: Int64
    public let shared: Int64
    public let integrated: Bool
    public let driver: String

    public init(name: String, kind: DeviceKind, luid: Int64, dedicated: Int64, shared: Int64, integrated: Bool, driver: String) {
        self.name = name
        self.kind = kind
        self.luid = luid
        self.dedicated = dedicated
        self.shared = shared
        self.integrated = integrated
        self.driver = driver
    }
}

public enum Devices {
    /// Installed memory (`hw.memsize`).
    public static var installedRam: Int64 { SystemInfo.ram }

    public static func cpu() -> Processor {
        let threads = ProcessInfo.processInfo.activeProcessorCount
        #if os(macOS)
        let name = DotnetText.trim(SystemInfo.string("machdep.cpu.brand_string") ?? "")
        var performance = Int(SystemInfo.int("hw.perflevel0.physicalcpu") ?? 0)
        var efficient = Int(SystemInfo.int("hw.perflevel1.physicalcpu") ?? 0)
        if performance == 0 {
            performance = Int(SystemInfo.int("hw.physicalcpu") ?? 0)
            efficient = 0
        }
        let cache = SystemInfo.int("hw.l3cachesize") ?? 0
        var features: [String] = []
        if Machine.arch == "arm64" {
            features.append("NEON")
            if SystemInfo.int("hw.optional.arm.FEAT_DotProd") == 1 { features.append("Dot product") }
        } else {
            let flags: [(String, String)] = [
                ("SSE4.2", "hw.optional.sse4_2"), ("AVX", "hw.optional.avx1_0"), ("AVX2", "hw.optional.avx2_0"),
                ("FMA", "hw.optional.fma"), ("AVX-VNNI", "hw.optional.avx_vnni"), ("AVX-512", "hw.optional.avx512f"),
            ]
            features = flags.filter { SystemInfo.int($0.1) == 1 }.map(\.0)
        }
        return Processor(name: name.isEmpty ? "Unknown processor" : name, performance: performance, efficient: efficient,
                         threads: threads, cache: max(0, cache), features: features)
        #else
        let info = (try? String(contentsOfFile: "/proc/cpuinfo", encoding: .utf8)) ?? ""
        var name = ""
        var flags: Set<String> = []
        var cores = Set<String>()
        var physical = "", core = ""
        for line in info.split(separator: "\n") {
            let parts = line.split(separator: ":", maxSplits: 1).map { DotnetText.trim(String($0)) }
            guard parts.count == 2 else { continue }
            switch parts[0] {
            case "model name" where name.isEmpty: name = parts[1]
            case "flags" where flags.isEmpty, "Features" where flags.isEmpty: flags = Set(parts[1].split(separator: " ").map(String.init))
            case "physical id": physical = parts[1]
            case "core id":
                core = parts[1]
                cores.insert(physical + "/" + core)
            default: break
            }
        }
        let table: [(String, String)] = [("SSE4.2", "sse4_2"), ("AVX", "avx"), ("AVX2", "avx2"), ("FMA", "fma"), ("AVX-VNNI", "avx_vnni"),
                                         ("AVX-512", "avx512f"), ("NEON", "asimd"), ("Dot product", "asimddp")]
        return Processor(name: name.isEmpty ? "Unknown processor" : name, performance: cores.isEmpty ? threads : cores.count,
                         efficient: 0, threads: threads, cache: 0, features: table.filter { flags.contains($0.1) }.map(\.0))
        #endif
    }

    /// GPUs first, then NPUs; built-in after separate; most dedicated memory first.
    public static func adapters() -> [Adapter] {
        var found: [Adapter] = []
        #if os(macOS) && canImport(Metal)
        for d in MTLCopyAllDevices() {
            let id = Int64(bitPattern: d.registryID)
            if found.contains(where: { $0.luid == id }) { continue }
            let memory = Int64(clamping: d.recommendedMaxWorkingSetSize)
            let unified = d.hasUnifiedMemory
            found.append(Adapter(name: d.name, kind: .gpu, luid: id, dedicated: unified ? 0 : memory, shared: unified ? memory : 0,
                                 integrated: unified || d.isLowPower, driver: ""))
        }
        if Machine.arch == "arm64" {
            found.append(Adapter(name: "Apple Neural Engine", kind: .npu, luid: 0, dedicated: 0, shared: 0, integrated: true, driver: ""))
        }
        #endif
        func rank(_ a: Adapter) -> (Int, Int) { (a.kind == .gpu ? 0 : 1, a.integrated ? 1 : 0) }
        return found.enumerated().sorted { x, y in
            let a = rank(x.element), b = rank(y.element)
            if a != b { return a < b }
            if x.element.dedicated != y.element.dedicated { return x.element.dedicated > y.element.dedicated }
            return x.offset < y.offset
        }.map(\.element)
    }
}
