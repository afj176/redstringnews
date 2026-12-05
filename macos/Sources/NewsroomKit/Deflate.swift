// Raw DEFLATE (RFC 1951) in plain Swift, for the zip files the app reads and writes (backups,
// evidence packs, Office documents). Foundation has no zip API on Linux and this keeps one
// code path on both platforms.
//
// Inflate handles every block type. Deflate uses LZ77 with hash chains and fixed Huffman
// codes, falling back to stored blocks when that is smaller (pictures, already-compressed
// media). The compressed bytes differ from .NET's zlib output, as they would between any two
// zlib versions; what the zip holds when unpacked is identical, and that is what checksums,
// backups and evidence packs compare.
import Foundation

// ---- Inflate ------------------------------------------------------------------------------

/// Decompresses a raw DEFLATE stream read in pieces, handing the output on in pieces.
final class Inflater {
    private let source: () throws -> [UInt8]
    private let sink: (ArraySlice<UInt8>) throws -> Void
    private var input: [UInt8] = []
    private var at = 0
    private var ended = false
    private var bits: UInt64 = 0
    private var count = 0
    private var out: [UInt8] = []

    /// - Parameters:
    ///   - source: returns the next piece of compressed input, or an empty array at the end.
    ///   - sink: receives decompressed output in order.
    init(source: @escaping () throws -> [UInt8], sink: @escaping (ArraySlice<UInt8>) throws -> Void) {
        self.source = source
        self.sink = sink
        out.reserveCapacity(1 << 20)
    }

    private func fill(_ need: Int) throws {
        while count < need {
            if at >= input.count {
                if ended {
                    // Past the end: pad with zeros; a well-formed stream never uses them.
                    count += 8
                    continue
                }
                input = try source()
                at = 0
                if input.isEmpty {
                    ended = true
                    continue
                }
            }
            bits |= UInt64(input[at]) << UInt64(count)
            at += 1
            count += 8
        }
    }

    private func take(_ n: Int) throws -> Int {
        if n == 0 { return 0 }
        try fill(n)
        let v = Int(bits & ((1 << UInt64(n)) - 1))
        bits >>= UInt64(n)
        count -= n
        return v
    }

    private struct Table {
        var entries: [UInt32]  // symbol << 4 | length; 0 = invalid
        var maxLen: Int
    }

    private static func build(_ lengths: [Int]) throws -> Table {
        var maxLen = 0
        for l in lengths where l > maxLen { maxLen = l }
        if maxLen == 0 { return Table(entries: [], maxLen: 0) }
        var blCount = [Int](repeating: 0, count: 16)
        for l in lengths where l > 0 { blCount[l] += 1 }
        var next = [Int](repeating: 0, count: 16)
        var code = 0
        for b in 1...15 {
            code = (code + blCount[b - 1]) << 1
            next[b] = code
        }
        var entries = [UInt32](repeating: 0, count: 1 << maxLen)
        for (sym, len) in lengths.enumerated() where len > 0 {
            let c = next[len]
            next[len] += 1
            var rev = 0
            for i in 0..<len where c & (1 << i) != 0 { rev |= 1 << (len - 1 - i) }
            var idx = rev
            while idx < entries.count {
                entries[idx] = UInt32(sym) << 4 | UInt32(len)
                idx += 1 << len
            }
        }
        return Table(entries: entries, maxLen: maxLen)
    }

    private func decode(_ t: Table) throws -> Int {
        if t.maxLen == 0 { throw NewsroomError.invalidData("The compressed data is damaged.") }
        try fill(t.maxLen)
        let e = t.entries[Int(bits & ((1 << UInt64(t.maxLen)) - 1))]
        let len = Int(e & 15)
        if len == 0 { throw NewsroomError.invalidData("The compressed data is damaged.") }
        bits >>= UInt64(len)
        count -= len
        return Int(e >> 4)
    }

    static let lengthBase = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258]
    static let lengthExtra = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0]
    static let distBase = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577]
    static let distExtra = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13]

    private static let fixedLit: Table = {
        var l = [Int](repeating: 8, count: 288)
        for i in 144..<256 { l[i] = 9 }
        for i in 256..<280 { l[i] = 7 }
        return try! build(l)
    }()
    private static let fixedDist: Table = try! build([Int](repeating: 5, count: 30))

    private func flushIfLarge() throws {
        if out.count > (4 << 20) {
            let keep = 32768
            try sink(out[0..<(out.count - keep)])
            out.removeFirst(out.count - keep)
        }
    }

    /// Decompresses the whole stream.
    func run() throws {
        var final = false
        while !final {
            final = try take(1) == 1
            let type = try take(2)
            switch type {
            case 0:
                // Stored: skip to a byte boundary.
                let drop = count % 8
                bits >>= UInt64(drop)
                count -= drop
                let len = try take(16)
                let nlen = try take(16)
                if len != (~nlen & 0xFFFF) { throw NewsroomError.invalidData("The compressed data is damaged.") }
                var left = len
                // Bytes still in the bit buffer come first.
                while left > 0 && count >= 8 {
                    out.append(UInt8(bits & 0xFF))
                    bits >>= 8
                    count -= 8
                    left -= 1
                }
                while left > 0 {
                    if at >= input.count {
                        input = try source()
                        at = 0
                        if input.isEmpty { throw NewsroomError.invalidData("The compressed data ends too soon.") }
                    }
                    let n = min(left, input.count - at)
                    out.append(contentsOf: input[at..<(at + n)])
                    at += n
                    left -= n
                }
            case 1:
                try codes(Self.fixedLit, Self.fixedDist)
            case 2:
                let hlit = try take(5) + 257
                let hdist = try take(5) + 1
                let hclen = try take(4) + 4
                let order = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15]
                var cl = [Int](repeating: 0, count: 19)
                for i in 0..<hclen { cl[order[i]] = try take(3) }
                let clTable = try Self.build(cl)
                var lengths: [Int] = []
                while lengths.count < hlit + hdist {
                    let sym = try decode(clTable)
                    if sym < 16 {
                        lengths.append(sym)
                    } else if sym == 16 {
                        guard let last = lengths.last else { throw NewsroomError.invalidData("The compressed data is damaged.") }
                        lengths += [Int](repeating: last, count: 3 + (try take(2)))
                    } else if sym == 17 {
                        lengths += [Int](repeating: 0, count: 3 + (try take(3)))
                    } else {
                        lengths += [Int](repeating: 0, count: 11 + (try take(7)))
                    }
                }
                if lengths.count > hlit + hdist { throw NewsroomError.invalidData("The compressed data is damaged.") }
                try codes(try Self.build(Array(lengths[0..<hlit])), try Self.build(Array(lengths[hlit...])))
            default:
                throw NewsroomError.invalidData("The compressed data is damaged.")
            }
            try flushIfLarge()
        }
        if !out.isEmpty { try sink(out[...]) }
        out.removeAll()
    }

    private func codes(_ lit: Table, _ dist: Table) throws {
        while true {
            let sym = try decode(lit)
            if sym < 256 {
                out.append(UInt8(sym))
            } else if sym == 256 {
                return
            } else {
                let li = sym - 257
                if li >= 29 { throw NewsroomError.invalidData("The compressed data is damaged.") }
                let length = Self.lengthBase[li] + (try take(Self.lengthExtra[li]))
                let di = try decode(dist)
                if di >= 30 { throw NewsroomError.invalidData("The compressed data is damaged.") }
                let distance = Self.distBase[di] + (try take(Self.distExtra[di]))
                if distance > out.count { throw NewsroomError.invalidData("The compressed data is damaged.") }
                let start = out.count - distance
                if distance >= length {
                    out.append(contentsOf: out[start..<(start + length)])
                } else {
                    for i in 0..<length { out.append(out[start + i]) }
                }
                if out.count > (8 << 20) { try flushIfLarge() }
            }
        }
    }

    /// Inflates bytes held in memory.
    static func inflate(_ data: [UInt8]) throws -> [UInt8] {
        var given = false
        var result: [UInt8] = []
        let inflater = Inflater(source: {
            if given { return [] }
            given = true
            return data
        }, sink: { result.append(contentsOf: $0) })
        try inflater.run()
        return result
    }
}

// ---- Deflate ------------------------------------------------------------------------------

/// How hard to look for repeats: `CompressionLevel.Fastest` or `CompressionLevel.Optimal`.
public enum DeflateLevel: Sendable {
    case fastest, optimal
}

/// Compresses a stream given in pieces into raw DEFLATE.
struct Deflater {
    private let chain: Int
    private let lazy: Bool
    private var outBits: UInt64 = 0
    private var outCount = 0
    private(set) var output: [UInt8] = []

    init(level: DeflateLevel) {
        chain = level == .fastest ? 6 : 96
        lazy = level == .optimal
    }

    private mutating func put(_ value: Int, _ n: Int) {
        outBits |= UInt64(value) << UInt64(outCount)
        outCount += n
        while outCount >= 8 {
            output.append(UInt8(outBits & 0xFF))
            outBits >>= 8
            outCount -= 8
        }
    }

    private mutating func align() {
        if outCount > 0 {
            output.append(UInt8(outBits & 0xFF))
            outBits = 0
            outCount = 0
        }
    }

    private static func reverse(_ code: Int, _ len: Int) -> Int {
        var r = 0
        for i in 0..<len where code & (1 << i) != 0 { r |= 1 << (len - 1 - i) }
        return r
    }

    // Fixed Huffman codes, already bit-reversed for LSB-first writing.
    private static let litCodes: [(Int, Int)] = (0..<288).map { s -> (Int, Int) in
        switch s {
        case 0..<144: return (reverse(0x30 + s, 8), 8)
        case 144..<256: return (reverse(0x190 + s - 144, 9), 9)
        case 256..<280: return (reverse(s - 256, 7), 7)
        default: return (reverse(0xC0 + s - 280, 8), 8)
        }
    }
    private static let distCodes: [Int] = (0..<30).map { reverse($0, 5) }
    private static let lengthCode: [Int] = {
        var t = [Int](repeating: 0, count: 259)
        for i in 0..<29 {
            let base = Inflater.lengthBase[i]
            let span = 1 << Inflater.lengthExtra[i]
            for l in base..<min(259, base + span) { t[l] = i }
        }
        t[258] = 28
        return t
    }()

    private static func distCode(_ d: Int) -> Int {
        var i = 29
        while Inflater.distBase[i] > d { i -= 1 }
        return i
    }

    private enum Token {
        case literal(UInt8)
        case match(length: Int, distance: Int)
    }

    /// Finds repeats in one piece of input (no references to earlier pieces).
    private func tokens(_ data: UnsafeBufferPointer<UInt8>) -> [Token] {
        let n = data.count
        var result: [Token] = []
        result.reserveCapacity(n / 2)
        if n < 3 {
            for b in data { result.append(.literal(b)) }
            return result
        }
        let windowMask = 32767
        var head = [Int32](repeating: -1, count: 1 << 15)
        var prev = [Int32](repeating: -1, count: 1 << 15)
        @inline(__always) func hash(_ i: Int) -> Int {
            (Int(data[i]) << 10 ^ Int(data[i + 1]) << 5 ^ Int(data[i + 2])) & 0x7FFF
        }
        @inline(__always) func insert(_ i: Int) {
            if i + 2 < n {
                let h = hash(i)
                prev[i & windowMask] = head[h]
                head[h] = Int32(i)
            }
        }
        func longest(_ i: Int) -> (Int, Int) {
            if i + 2 >= n { return (0, 0) }
            var best = 0, bestDist = 0
            var cand = Int(head[hash(i)])
            var steps = chain
            let maxLen = min(258, n - i)
            while cand >= 0 && steps > 0 && i - cand <= 32768 {
                if data[cand + best] == data[i + best] {
                    var l = 0
                    while l < maxLen && data[cand + l] == data[i + l] { l += 1 }
                    if l > best {
                        best = l
                        bestDist = i - cand
                        if l == maxLen { break }
                    }
                }
                let p = Int(prev[cand & windowMask])
                if p >= cand { break }
                cand = p
                steps -= 1
            }
            return best >= 3 ? (best, bestDist) : (0, 0)
        }
        var i = 0
        while i < n {
            var (len, dist) = longest(i)
            if len > 0 && lazy && len < 32 && i + 1 < n {
                insert(i)
                let (len2, dist2) = longest(i + 1)
                if len2 > len {
                    result.append(.literal(data[i]))
                    i += 1
                    len = len2
                    dist = dist2
                } else {
                    // Already inserted position i.
                    result.append(.match(length: len, distance: dist))
                    for k in 1..<len { insert(i + k) }
                    i += len
                    continue
                }
            }
            if len > 0 {
                result.append(.match(length: len, distance: dist))
                for k in 0..<len { insert(i + k) }
                i += len
            } else {
                result.append(.literal(data[i]))
                insert(i)
                i += 1
            }
        }
        return result
    }

    private func cost(_ tokens: ArraySlice<Token>) -> Int {
        var bits = 7  // end of block
        for t in tokens {
            switch t {
            case .literal(let b): bits += Self.litCodes[Int(b)].1
            case .match(let l, let d):
                let li = Self.lengthCode[l]
                bits += Self.litCodes[257 + li].1 + Inflater.lengthExtra[li] + 5 + Inflater.distExtra[Self.distCode(d)]
            }
        }
        return bits
    }

    /// Compresses one piece. `last` marks the final piece of the stream.
    mutating func compress(_ piece: [UInt8], last: Bool) {
        if piece.isEmpty {
            if last {
                // An empty final fixed block.
                put(1, 1)
                put(1, 2)
                put(Self.litCodes[256].0, 7)
                align()
            }
            return
        }
        let all = piece.withUnsafeBufferPointer { tokens($0) }
        let blockTokens = 16384
        var start = 0
        var byteAt = 0
        while start < all.count {
            let end = min(all.count, start + blockTokens)
            let slice = all[start..<end]
            var bytes = 0
            for t in slice {
                if case .match(let l, _) = t { bytes += l } else { bytes += 1 }
            }
            let isLast = last && end == all.count
            let fixedBits = 3 + cost(slice)
            let storedBits = 3 + 7 + (bytes + 65534) / 65535 * 32 + bytes * 8
            if storedBits < fixedBits {
                var off = 0
                repeat {
                    let n = min(65535, bytes - off)
                    let finalHere = isLast && off + n == bytes
                    put(finalHere ? 1 : 0, 1)
                    put(0, 2)
                    align()
                    output.append(UInt8(n & 0xFF)); output.append(UInt8(n >> 8))
                    output.append(UInt8(~n & 0xFF)); output.append(UInt8((~n >> 8) & 0xFF))
                    output.append(contentsOf: piece[(byteAt + off)..<(byteAt + off + n)])
                    off += n
                } while off < bytes
            } else {
                put(isLast ? 1 : 0, 1)
                put(1, 2)
                for t in slice {
                    switch t {
                    case .literal(let b):
                        let c = Self.litCodes[Int(b)]
                        put(c.0, c.1)
                    case .match(let l, let d):
                        let li = Self.lengthCode[l]
                        let c = Self.litCodes[257 + li]
                        put(c.0, c.1)
                        put(l - Inflater.lengthBase[li], Inflater.lengthExtra[li])
                        let di = Self.distCode(d)
                        put(Self.distCodes[di], 5)
                        put(d - Inflater.distBase[di], Inflater.distExtra[di])
                    }
                }
                put(Self.litCodes[256].0, 7)
            }
            byteAt += bytes
            start = end
        }
        if last { align() }
    }

    /// Takes the compressed bytes produced so far.
    mutating func drain() -> [UInt8] {
        let o = output
        output.removeAll(keepingCapacity: true)
        return o
    }

    /// Deflates bytes held in memory.
    static func deflate(_ data: [UInt8], level: DeflateLevel) -> [UInt8] {
        var d = Deflater(level: level)
        let piece = 1 << 20
        var at = 0
        if data.isEmpty {
            d.compress([], last: true)
            return d.drain()
        }
        while at < data.count {
            let end = min(data.count, at + piece)
            d.compress(Array(data[at..<end]), last: end == data.count)
            at = end
        }
        return d.drain()
    }
}
