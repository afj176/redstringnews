// Live usage readings (windows/Newsroom/Sensors.cs, models.md 4.3). Windows reads the
// performance counters Task Manager uses and NVIDIA's library. A Mac reads processor ticks
// (host_statistics deltas), memory (host_statistics64: app, wired and compressed memory,
// as Activity Monitor's "Memory Used") and the graphics chip's IOAccelerator
// "PerformanceStatistics" (`Device Utilization %`, `In use system memory`). There is no
// NVIDIA library on a Mac, so `nvidia` is always empty. Off a Mac /proc is read.
import Foundation
#if canImport(Darwin)
import Darwin
#endif
#if os(macOS) && canImport(IOKit)
import IOKit
#endif

/// Load is a percentage. Nil means the system gives no reading.
public struct AdapterReading: Sendable, Equatable, CustomStringConvertible {
    public let load: Double?
    public let dedicated: Int64?
    public let shared: Int64?
    public let temperature: Double?
    public let watts: Double?
    public let wattLimit: Double?

    public init(load: Double?, dedicated: Int64?, shared: Int64?, temperature: Double? = nil, watts: Double? = nil, wattLimit: Double? = nil) {
        self.load = load
        self.dedicated = dedicated
        self.shared = shared
        self.temperature = temperature
        self.watts = watts
        self.wattLimit = wattLimit
    }

    /// The C# record's `ToString()`: `AdapterReading { Load = 12.5, Dedicated = , … }`.
    public var description: String {
        func d(_ v: Double?) -> String { v.map(DotnetJSON.number) ?? "" }
        func n(_ v: Int64?) -> String { v.map { String($0) } ?? "" }
        return "AdapterReading { Load = \(d(load)), Dedicated = \(n(dedicated)), Shared = \(n(shared)), Temperature = \(d(temperature)), Watts = \(d(watts)), WattLimit = \(d(wattLimit)) }"
    }
}

public struct Reading: Sendable, Equatable {
    public let cpu: Double?
    public let ramUsed: Int64
    public let ramTotal: Int64
    public let adapters: [Int64: AdapterReading]
    public let nvidia: [String: [AdapterReading]]
}

/// Live usage. The first sample is taken when it is made, so the first reading has a delta.
public final class Sensors: @unchecked Sendable {
    private let lock = NSLock()
    private var last: (busy: UInt64, total: UInt64)?

    public init() {
        last = Sensors.ticks()
    }

    public func read() -> Reading {
        lock.lock()
        defer { lock.unlock() }
        let (used, total) = Sensors.memory()
        var cpu: Double? = nil
        if let now = Sensors.ticks() {
            if let before = last, now.total > before.total {
                let busy = Double(now.busy &- before.busy) / Double(now.total - before.total) * 100
                cpu = min(max(busy, 0), 100)
            }
            last = now
        }
        return Reading(cpu: cpu, ramUsed: used, ramTotal: total, adapters: Sensors.accelerators(), nvidia: [:])
    }

    public func dispose() {}

    /// Busy and total processor ticks since boot.
    static func ticks() -> (busy: UInt64, total: UInt64)? {
        #if os(macOS)
        var info = host_cpu_load_info()
        var count = mach_msg_type_number_t(MemoryLayout<host_cpu_load_info>.stride / MemoryLayout<integer_t>.stride)
        let result = withUnsafeMutablePointer(to: &info) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                host_statistics(mach_host_self(), HOST_CPU_LOAD_INFO, $0, &count)
            }
        }
        guard result == KERN_SUCCESS else { return nil }
        let user = UInt64(info.cpu_ticks.0), system = UInt64(info.cpu_ticks.1), idle = UInt64(info.cpu_ticks.2), nice = UInt64(info.cpu_ticks.3)
        return (user + system + nice, user + system + idle + nice)
        #else
        guard let f = SystemInfo.proc("/proc/stat", "cpu "), f.count >= 5 else { return nil }
        let v = f.dropFirst().compactMap { UInt64($0) }
        guard v.count >= 4 else { return nil }
        let total = v.reduce(0, +)
        let idle = v[3] + (v.count > 4 ? v[4] : 0)
        return (total - idle, total)
        #endif
    }

    /// Memory in use and installed.
    static func memory() -> (used: Int64, total: Int64) {
        let total = SystemInfo.ram
        #if os(macOS)
        var stats = vm_statistics64()
        var count = mach_msg_type_number_t(MemoryLayout<vm_statistics64>.stride / MemoryLayout<integer_t>.stride)
        let result = withUnsafeMutablePointer(to: &stats) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                host_statistics64(mach_host_self(), HOST_VM_INFO64, $0, &count)
            }
        }
        guard result == KERN_SUCCESS else { return (0, total) }
        let page = Int64(getpagesize())
        let app = Int64(stats.internal_page_count) - Int64(stats.purgeable_count)
        let used = (app + Int64(stats.wire_count) + Int64(stats.compressor_page_count)) * page
        return (min(max(used, 0), total), total)
        #else
        guard let t = SystemInfo.proc("/proc/meminfo", "MemTotal"), t.count >= 2, let kb = Int64(t[1]),
              let a = SystemInfo.proc("/proc/meminfo", "MemAvailable"), a.count >= 2, let free = Int64(a[1]) else { return (0, total) }
        return ((kb - free) * 1024, kb * 1024)
        #endif
    }

    /// Readings of each graphics chip, by its IOKit registry ID.
    static func accelerators() -> [Int64: AdapterReading] {
        var out: [Int64: AdapterReading] = [:]
        #if os(macOS) && canImport(IOKit)
        var iterator: io_iterator_t = 0
        guard IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("IOAccelerator"), &iterator) == KERN_SUCCESS else { return out }
        defer { IOObjectRelease(iterator) }
        var service = IOIteratorNext(iterator)
        while service != 0 {
            var id: UInt64 = 0
            IORegistryEntryGetRegistryEntryID(service, &id)
            if let property = IORegistryEntryCreateCFProperty(service, "PerformanceStatistics" as CFString, kCFAllocatorDefault, 0),
               let stats = property.takeRetainedValue() as? [String: Any] {
                func number(_ key: String) -> NSNumber? { stats[key] as? NSNumber }
                let load = number("Device Utilization %").map { min(max($0.doubleValue, 0), 100) }
                let dedicated = number("vramUsedBytes")?.int64Value
                let shared = number("In use system memory")?.int64Value
                out[Int64(bitPattern: id)] = AdapterReading(load: load, dedicated: dedicated, shared: shared)
            }
            IOObjectRelease(service)
            service = IOIteratorNext(iterator)
        }
        #endif
        return out
    }
}
