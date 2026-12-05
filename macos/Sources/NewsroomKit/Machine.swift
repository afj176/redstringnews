// What this computer can run models on (windows/Newsroom/Machine.cs, models.md 4.1).
// Windows reads CUDA and Vulkan drivers; a Mac has neither. On Apple silicon models run on
// the graphics chip through Metal (backend `metal`, decisions.md "macOS runtime"); the GPU's
// memory is `MTLDevice.recommendedMaxWorkingSetSize`. Intel Macs run models on the CPU.
import Foundation
#if canImport(Darwin)
import Darwin
#elseif canImport(Glibc)
import Glibc
#endif
#if os(macOS) && canImport(Metal)
import Metal
#endif

public struct Gpu: Sendable, Equatable, Hashable {
    public let name: String
    public let memory: Int64
    public let integrated: Bool

    public init(_ name: String, _ memory: Int64, _ integrated: Bool) {
        self.name = name
        self.memory = memory
        self.integrated = integrated
    }
}

/// What this computer can run models on.
public struct Machine: Sendable, Equatable {
    public let backend: String
    public let api: String
    public let toolkit: String
    public let gpus: [Gpu]
    public let unused: [Gpu]
    /// Physical memory (`GC.GetGCMemoryInfo().TotalAvailableMemoryBytes`; `hw.memsize` on a Mac).
    public let ram: Int64

    public init(_ backend: String, _ api: String, _ toolkit: String, _ gpus: [Gpu], _ unused: [Gpu], ram: Int64 = SystemInfo.ram) {
        self.backend = backend
        self.api = api
        self.toolkit = toolkit
        self.gpus = gpus
        self.unused = unused
        self.ram = ram
    }

    /// Detected once per process.
    public static let current: Machine = detect()

    public var gpuMemory: Int64 { gpus.reduce(0) { $0 + $1.memory } }
    public var sharedMemory: Bool { !gpus.isEmpty && gpus.allSatisfy(\.integrated) }

    public var gpuNames: String {
        var order: [String] = []
        var count: [String: Int] = [:]
        for g in gpus {
            if count[g.name] == nil { order.append(g.name) }
            count[g.name, default: 0] += 1
        }
        return order.map { (count[$0]! > 1 ? "\(count[$0]!) × " : "") + $0 }.joined(separator: ", ")
    }

    /// `arm64` on Apple silicon (also when this app runs translated), otherwise `x64`.
    public static let arch: String = {
        #if arch(arm64)
        return "arm64"
        #else
        return SystemInfo.int("hw.optional.arm64") == 1 ? "arm64" : "x64"
        #endif
    }()

    static func detect() -> Machine {
        #if os(macOS) && canImport(Metal)
        let all = MTLCopyAllDevices().map { d in
            Gpu(d.name, Int64(clamping: d.recommendedMaxWorkingSetSize), d.hasUnifiedMemory)
        }
        guard arch == "arm64", Runtimes.exists("metal", ""), let device = MTLCreateSystemDefaultDevice() else {
            return Machine("cpu", "", "", [], all)
        }
        let chosen = Gpu(device.name, Int64(clamping: device.recommendedMaxWorkingSetSize), device.hasUnifiedMemory)
        var unused = all
        if let i = unused.firstIndex(of: chosen) { unused.remove(at: i) }
        return Machine("metal", metalFamily(device), "", [chosen], unused)
        #else
        return Machine("cpu", "", "", [], [])
        #endif
    }

    #if os(macOS) && canImport(Metal)
    /// The Metal feature family the graphics chip supports, as text (`Metal 3`).
    static func metalFamily(_ device: MTLDevice) -> String {
        if device.supportsFamily(.metal3) { return "Metal 3" }
        return "Metal"
    }
    #endif
}

/// System facts read with sysctl on a Mac and from /proc off one.
public enum SystemInfo {
    /// Physical memory in bytes.
    public static var ram: Int64 { Int64(clamping: ProcessInfo.processInfo.physicalMemory) }

    /// A sysctl number (4 or 8 bytes), or nil when the name does not exist. Always nil off a Mac.
    public static func int(_ name: String) -> Int64? {
        #if canImport(Darwin)
        var size = 0
        guard sysctlbyname(name, nil, &size, nil, 0) == 0, size > 0, size <= 8 else { return nil }
        var buffer = [UInt8](repeating: 0, count: size)
        guard sysctlbyname(name, &buffer, &size, nil, 0) == 0 else { return nil }
        var v: UInt64 = 0
        for i in 0..<size { v |= UInt64(buffer[i]) << (8 * UInt64(i)) }
        return size == 4 ? Int64(Int32(bitPattern: UInt32(truncatingIfNeeded: v))) : Int64(bitPattern: v)
        #else
        return nil
        #endif
    }

    /// A sysctl string, or nil. Always nil off a Mac.
    public static func string(_ name: String) -> String? {
        #if canImport(Darwin)
        var size = 0
        guard sysctlbyname(name, nil, &size, nil, 0) == 0, size > 0 else { return nil }
        var buffer = [UInt8](repeating: 0, count: size)
        guard sysctlbyname(name, &buffer, &size, nil, 0) == 0 else { return nil }
        let end = buffer.firstIndex(of: 0) ?? size
        return String(decoding: buffer[0..<end], as: UTF8.self)
        #else
        return nil
        #endif
    }

    /// The fields of a /proc file line that starts with `key` (Linux builds only).
    static func proc(_ file: String, _ key: String) -> [String]? {
        guard let text = try? String(contentsOfFile: file, encoding: .utf8) else { return nil }
        for line in text.split(separator: "\n") where line.hasPrefix(key) {
            return line.split(whereSeparator: { $0 == " " || $0 == "\t" || $0 == ":" }).map(String.init)
        }
        return nil
    }

    /// The signed-in user's real home folder (not a sandbox container).
    static var home: String {
        #if canImport(Darwin) || canImport(Glibc)
        if let pw = getpwuid(getuid()), let dir = pw.pointee.pw_dir {
            return String(cString: dir)
        }
        #endif
        return NSHomeDirectory()
    }
}
