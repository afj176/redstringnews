// Layout maths shared by the SwiftUI views (spec/ui.md §1.3, §4.1, §8.3, §11). Kept free of
// SwiftUI so it compiles and is checked on Linux.
import Foundation

public struct LSize: Equatable, Sendable {
    public var width: Double, height: Double
    public init(_ w: Double, _ h: Double) { width = w; height = h }
}

public struct LRect: Equatable, Sendable {
    public var x: Double, y: Double, width: Double, height: Double
    public init(_ x: Double, _ y: Double, _ w: Double, _ h: Double) { self.x = x; self.y = y; width = w; height = h }
}

public enum Layouts {
    /// Flow(gap): children left to right at natural size; wrap when the next would overflow; each
    /// line as tall as its tallest child; children centred vertically in their line.
    public static func flow(_ sizes: [LSize], width: Double, gap: Double) -> (frames: [LRect], size: LSize) {
        var frames = [LRect](repeating: LRect(0, 0, 0, 0), count: sizes.count)
        var x = 0.0, y = 0.0, line = 0.0, widest = 0.0
        var row: [(Int, Double)] = []
        func place() {
            for (i, left) in row {
                frames[i] = LRect(left, y + (line - sizes[i].height) / 2, sizes[i].width, sizes[i].height)
            }
            row.removeAll()
        }
        for (i, s) in sizes.enumerated() {
            if x > 0 && x + s.width > width {
                place()
                x = 0
                y += line + gap
                line = 0
            }
            row.append((i, x))
            x += s.width + gap
            widest = max(widest, x - gap)
            line = max(line, s.height)
        }
        place()
        return (frames, LSize(widest, sizes.isEmpty ? 0 : y + line))
    }

    /// MainSide: one column when the grid is narrower than sideWidth + 440.
    public static func mainSideCompact(width: Double, sideWidth: Double) -> Bool { width < sideWidth + 440 }

    /// Default window size: min(1400, 0.95 × visible width), min(920, 0.95 × visible height).
    public static func windowSize(visibleWidth: Double, visibleHeight: Double) -> LSize {
        LSize(min(1400, visibleWidth * 0.95), min(920, visibleHeight * 0.95))
    }

    public static let windowMinimum = LSize(760, 560)
    public static func railCompact(windowWidth: Double) -> Bool { windowWidth < 1020 }
    public static func railWidth(windowWidth: Double) -> Double { railCompact(windowWidth: windowWidth) ? 66 : 212 }
    public static func statusTextMaxWidth(windowWidth: Double) -> Double { max(200, windowWidth - 160) }

    /// Hardware strip: clamp(floor((width + 10) / 210), 1, tiles).
    public static func hardwareColumns(width: Double, tiles: Int) -> Int {
        max(1, min(max(1, tiles), Int(((width + 10) / 210).rounded(.down))))
    }

    /// Case view list hidden under 940; collections nav hidden under 900; safekeeping one column under 820;
    /// tier cards stacked under 860.
    public static func caseListHidden(width: Double) -> Bool { width < 940 }
    public static func collectionsNavHidden(width: Double) -> Bool { width < 900 }
    public static func safekeepingOneColumn(width: Double) -> Bool { width < 820 }
    public static func tiersStacked(width: Double) -> Bool { width < 860 }

    /// Archive grid cells: 330 × 268 wrapping left to right.
    public static func archiveColumns(width: Double) -> Int { max(1, Int((width / 330).rounded(.down))) }
}

// MARK: year chart (§8.3)

public struct YearBar: Equatable, Sendable {
    public var year: Int, count: Int, height: Double
}

public enum YearChart {
    /// Years kept in (1800, current + 1]; range from max(min, max − 29) to max; bar heights.
    public static func bars(counts: [Int: Int], currentYear: Int) -> [YearBar] {
        let kept = counts.filter { $0.key > 1800 && $0.key <= currentYear + 1 }
        guard kept.count >= 2, let hi = kept.keys.max(), let lo = kept.keys.min() else { return [] }
        let from = max(lo, hi - 29)
        let peak = (from...hi).map { kept[$0] ?? 0 }.max() ?? 0
        return (from...hi).map { y in
            let n = kept[y] ?? 0
            let h = n == 0 ? 2.0 : max(4.0, 54.0 * Double(n) / Double(max(1, peak)))
            return YearBar(year: y, count: n, height: h)
        }
    }
}

// MARK: model memory (§11.2)

public enum Verdict: String, Sendable { case gpu, shared, cpu, tooLarge }

public enum ModelFit {
    static let mib: Double = 1_048_576

    /// Needed = size + KV cache for the context (or size/12 if unknown) + 700 MiB.
    public static func needed(size: Int64, kvBytesPerToken: Double, context: Int) -> Double {
        let kv = kvBytesPerToken > 0 ? kvBytesPerToken * Double(context) : Double(size) / 12
        return Double(size) + kv + 700 * mib
    }

    /// Hardware.Judge.
    public static func judge(needed: Double, machine: MachineInfo) -> Verdict {
        let gpuMem = Double(machine.gpuMemory)
        let limit = 0.8 * Double(machine.ram) + (machine.gpuBackend && !machine.sharedMemory ? 0.9 * gpuMem : 0)
        if needed > limit { return .tooLarge }
        if !machine.gpuBackend { return .cpu }
        if needed < 0.94 * gpuMem { return .gpu }
        return .shared
    }

    public static func verdictText(_ v: Verdict) -> String {
        switch v {
        case .gpu: return str("models.verdict.gpu")
        case .shared: return str("models.verdict.shared")
        case .cpu: return str("models.verdict.cpu")
        case .tooLarge: return str("models.verdict.tooLarge")
        }
    }

    /// The meter's segments: weights, working and picture-reader shares of total (ui.md 11.2).
    /// `reader` is the size of the active projector file, or 0.
    public static func segments(size: Int64, needed: Double, total: Double, reader: Int64 = 0)
        -> (weights: Double, working: Double, pictures: Double) {
        guard total > 0 else { return (0, 0, 0) }
        let w = min(1, Double(size) / total)
        let k = max(0, min(1 - w, (needed - Double(size) - Double(reader)) / total))
        let p = max(0, min(1 - w - k, Double(reader) / total))
        return (w, k, p)
    }

    public static let contexts = [4096, 8192, 16384, 32768, 65536, 131072]
    public static let offloads: [(key: String, value: Int?)] = [
        ("inference.offload.auto", nil), ("inference.offload.all", 999), ("inference.offload.32", 32),
        ("inference.offload.16", 16), ("inference.offload.none", 0),
    ]
}

// MARK: transfers (§11.7)

/// Download speed: re-measured every > 800 ms and smoothed 0.6 old + 0.4 new.
public struct SpeedMeter: Sendable {
    public private(set) var speed: Double = 0
    var lastBytes: Int64 = -1
    var lastTime: Double = 0
    public init() {}

    public mutating func sample(done: Int64, at seconds: Double) {
        if lastBytes < 0 { lastBytes = done; lastTime = seconds; return }
        let dt = seconds - lastTime
        guard dt > 0.8 else { return }
        let now = Double(done - lastBytes) / dt
        speed = speed == 0 ? now : 0.6 * speed + 0.4 * now
        lastBytes = done
        lastTime = seconds
    }

    public func note(done: Int64, total: Int64) -> String {
        if speed > 0 {
            return str("transfer.progressSpeed", [
                "done": Fmt.bytes(done), "total": Fmt.bytes(total), "speed": Fmt.bytes(speed),
                "eta": Fmt.eta(Double(total - done) / speed),
            ])
        }
        return str("transfer.progress", ["done": Fmt.bytes(done), "total": Fmt.bytes(total)])
    }
}
