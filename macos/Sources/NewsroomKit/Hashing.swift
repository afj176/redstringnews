// SHA-256 and CRC-32 in plain Swift, so the same code runs on macOS and on Linux (where
// CryptoKit is not available) and fingerprints match the Windows app byte for byte.
import Foundation

/// Streaming SHA-256 (FIPS 180-4).
public struct SHA256Hasher: Sendable {
    private var h: [UInt32] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ]
    private var buffer: [UInt8] = []
    private var total: UInt64 = 0

    private static let k: [UInt32] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ]

    public init() {}

    @inline(__always) private static func rotr(_ x: UInt32, _ n: UInt32) -> UInt32 { (x >> n) | (x << (32 - n)) }

    private mutating func block(_ p: UnsafeBufferPointer<UInt8>, _ at: Int) {
        withUnsafeTemporaryAllocation(of: UInt32.self, capacity: 64) { w in
            for i in 0..<16 {
                let o = at + i * 4
                w[i] = UInt32(p[o]) << 24 | UInt32(p[o + 1]) << 16 | UInt32(p[o + 2]) << 8 | UInt32(p[o + 3])
            }
            for i in 16..<64 {
                let s0 = Self.rotr(w[i - 15], 7) ^ Self.rotr(w[i - 15], 18) ^ (w[i - 15] >> 3)
                let s1 = Self.rotr(w[i - 2], 17) ^ Self.rotr(w[i - 2], 19) ^ (w[i - 2] >> 10)
                w[i] = w[i - 16] &+ s0 &+ w[i - 7] &+ s1
            }
            var a = h[0], b = h[1], c = h[2], d = h[3], e = h[4], f = h[5], g = h[6], hh = h[7]
            Self.k.withUnsafeBufferPointer { k in
                for i in 0..<64 {
                    let s1 = Self.rotr(e, 6) ^ Self.rotr(e, 11) ^ Self.rotr(e, 25)
                    let ch = (e & f) ^ (~e & g)
                    let t1 = hh &+ s1 &+ ch &+ k[i] &+ w[i]
                    let s0 = Self.rotr(a, 2) ^ Self.rotr(a, 13) ^ Self.rotr(a, 22)
                    let maj = (a & b) ^ (a & c) ^ (b & c)
                    let t2 = s0 &+ maj
                    hh = g; g = f; f = e; e = d &+ t1; d = c; c = b; b = a; a = t1 &+ t2
                }
            }
            h[0] = h[0] &+ a; h[1] = h[1] &+ b; h[2] = h[2] &+ c; h[3] = h[3] &+ d
            h[4] = h[4] &+ e; h[5] = h[5] &+ f; h[6] = h[6] &+ g; h[7] = h[7] &+ hh
        }
    }

    public mutating func update<C: Collection>(_ data: C) where C.Element == UInt8 {
        total &+= UInt64(data.count)
        if buffer.isEmpty, let done = data.withContiguousStorageIfAvailable({ p -> Int in
            let whole = p.count / 64 * 64
            var at = 0
            while at < whole { block(p, at); at += 64 }
            return whole
        }) {
            buffer.append(contentsOf: data.dropFirst(done))
            return
        }
        buffer.append(contentsOf: data)
        if buffer.count >= 64 {
            let whole = buffer.count / 64 * 64
            let copy = buffer
            copy.withUnsafeBufferPointer { p in
                var at = 0
                while at < whole { block(p, at); at += 64 }
            }
            buffer.removeFirst(whole)
        }
    }

    public mutating func finish() -> [UInt8] {
        let bits = total &* 8
        var pad: [UInt8] = [0x80]
        let rem = Int((total + 1) % 64)
        pad.append(contentsOf: [UInt8](repeating: 0, count: rem <= 56 ? 56 - rem : 120 - rem))
        for i in (0..<8).reversed() { pad.append(UInt8(truncatingIfNeeded: bits >> (UInt64(i) * 8))) }
        let saved = total
        update(pad)
        total = saved
        var out = [UInt8]()
        for v in h { out += [UInt8(v >> 24), UInt8(truncatingIfNeeded: v >> 16), UInt8(truncatingIfNeeded: v >> 8), UInt8(truncatingIfNeeded: v)] }
        return out
    }

    /// SHA-256 of bytes.
    public static func hash<C: Collection>(_ data: C) -> [UInt8] where C.Element == UInt8 {
        var s = SHA256Hasher()
        s.update(data)
        return s.finish()
    }

    /// SHA-256 of a file, read in pieces.
    public static func hash(file path: String) throws -> [UInt8] {
        guard let handle = FileHandle(forReadingAtPath: path) else { throw NewsroomError.io("Could not open \(path).") }
        defer { try? handle.close() }
        var s = SHA256Hasher()
        while true {
            let piece = handle.readData(ofLength: 1 << 20)
            if piece.isEmpty { break }
            s.update(piece)
        }
        return s.finish()
    }
}

/// CRC-32 (ISO-HDLC), as zip uses.
public enum CRC32 {
    static let table: [UInt32] = (0..<256).map { n -> UInt32 in
        var c = UInt32(n)
        for _ in 0..<8 { c = c & 1 != 0 ? 0xEDB88320 ^ (c >> 1) : c >> 1 }
        return c
    }

    public static func update<C: Collection>(_ crc: UInt32, _ data: C) -> UInt32 where C.Element == UInt8 {
        var c = ~crc
        let t = table
        if let r = data.withContiguousStorageIfAvailable({ p -> UInt32 in
            var c2 = c
            for b in p { c2 = t[Int((c2 ^ UInt32(b)) & 0xFF)] ^ (c2 >> 8) }
            return c2
        }) {
            c = r
        } else {
            for b in data { c = t[Int((c ^ UInt32(b)) & 0xFF)] ^ (c >> 8) }
        }
        return ~c
    }
}
