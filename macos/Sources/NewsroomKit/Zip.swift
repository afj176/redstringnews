// A small, complete zip reader and writer (stored and deflate entries, zip64 for large
// files) for backups, evidence packs and Office documents. Entry names are UTF-8.
import Foundation

/// One entry in a zip file.
public struct ZipEntry: Sendable {
    /// The full name inside the archive, with `/` separators (`ZipArchiveEntry.FullName`).
    public let name: String
    public let method: UInt16
    public let crc: UInt32
    public let compressedSize: UInt64
    public let size: UInt64
    let localOffset: UInt64
}

/// Reads a zip archive from a file.
public final class ZipReader {
    public let path: String
    public private(set) var entries: [ZipEntry] = []
    private let handle: FileHandle
    private let fileSize: UInt64

    public init(path: String) throws {
        self.path = path
        guard let h = FileHandle(forReadingAtPath: path) else { throw NewsroomError.io("Could not open \(path).") }
        handle = h
        fileSize = try h.seekToEnd()
        do {
            try readDirectory()
        } catch {
            try? h.close()
            throw error
        }
    }

    deinit { try? handle.close() }

    /// Closes the file.
    public func close() { try? handle.close() }

    private func bytes(at offset: UInt64, _ count: Int) throws -> [UInt8] {
        try handle.seek(toOffset: offset)
        var result: [UInt8] = []
        while result.count < count {
            guard let d = try handle.read(upToCount: count - result.count), !d.isEmpty else { break }
            result.append(contentsOf: d)
        }
        return result
    }

    private static func u16(_ b: [UInt8], _ i: Int) -> UInt16 { UInt16(b[i]) | UInt16(b[i + 1]) << 8 }
    private static func u32(_ b: [UInt8], _ i: Int) -> UInt32 {
        UInt32(b[i]) | UInt32(b[i + 1]) << 8 | UInt32(b[i + 2]) << 16 | UInt32(b[i + 3]) << 24
    }
    private static func u64(_ b: [UInt8], _ i: Int) -> UInt64 { UInt64(u32(b, i)) | UInt64(u32(b, i + 4)) << 32 }

    private func readDirectory() throws {
        let bad = NewsroomError.invalidData("Central Directory corrupt.")
        let tail = Int(min(fileSize, 65557))
        let end = try bytes(at: fileSize - UInt64(tail), tail)
        var eocd = -1
        var i = end.count - 22
        while i >= 0 {
            if end[i] == 0x50 && end[i + 1] == 0x4B && end[i + 2] == 0x05 && end[i + 3] == 0x06 { eocd = i; break }
            i -= 1
        }
        if eocd < 0 { throw NewsroomError.invalidData("End of Central Directory record could not be found.") }
        var total = UInt64(Self.u16(end, eocd + 10))
        var cdSize = UInt64(Self.u32(end, eocd + 12))
        var cdOffset = UInt64(Self.u32(end, eocd + 16))
        let eocdAt = fileSize - UInt64(tail) + UInt64(eocd)
        if eocdAt >= 20 {
            let loc = try bytes(at: eocdAt - 20, 20)
            if Self.u32(loc, 0) == 0x07064b50 {
                let z = try bytes(at: Self.u64(loc, 8), 56)
                if z.count == 56 && Self.u32(z, 0) == 0x06064b50 {
                    total = Self.u64(z, 32)
                    cdSize = Self.u64(z, 40)
                    cdOffset = Self.u64(z, 48)
                }
            }
        }
        let cd = try bytes(at: cdOffset, Int(cdSize))
        if cd.count != Int(cdSize) { throw bad }
        var p = 0
        for _ in 0..<total {
            guard p + 46 <= cd.count, Self.u32(cd, p) == 0x02014b50 else { throw bad }
            let method = Self.u16(cd, p + 10)
            let crc = Self.u32(cd, p + 16)
            var compressed = UInt64(Self.u32(cd, p + 20))
            var size = UInt64(Self.u32(cd, p + 24))
            let nameLen = Int(Self.u16(cd, p + 28))
            let extraLen = Int(Self.u16(cd, p + 30))
            let commentLen = Int(Self.u16(cd, p + 32))
            var offset = UInt64(Self.u32(cd, p + 42))
            guard p + 46 + nameLen + extraLen + commentLen <= cd.count else { throw bad }
            let name = String(decoding: cd[(p + 46)..<(p + 46 + nameLen)], as: UTF8.self)
            var x = p + 46 + nameLen
            let xEnd = x + extraLen
            while x + 4 <= xEnd {
                let id = Self.u16(cd, x)
                let len = Int(Self.u16(cd, x + 2))
                if id == 1 {
                    var q = x + 4
                    if size == 0xFFFFFFFF && q + 8 <= x + 4 + len { size = Self.u64(cd, q); q += 8 }
                    if compressed == 0xFFFFFFFF && q + 8 <= x + 4 + len { compressed = Self.u64(cd, q); q += 8 }
                    if offset == 0xFFFFFFFF && q + 8 <= x + 4 + len { offset = Self.u64(cd, q); q += 8 }
                }
                x += 4 + len
            }
            entries.append(ZipEntry(name: name, method: method, crc: crc, compressedSize: compressed, size: size, localOffset: offset))
            p += 46 + nameLen + extraLen + commentLen
        }
    }

    /// The first entry with exactly this name (`ZipArchive.GetEntry`).
    public func entry(_ name: String) -> ZipEntry? {
        entries.first { DotnetText.ordinalEquals($0.name, name) }
    }

    /// Streams an entry's uncompressed bytes to `sink`.
    public func stream(_ e: ZipEntry, _ sink: @escaping (ArraySlice<UInt8>) throws -> Void) throws {
        let local = try bytes(at: e.localOffset, 30)
        guard local.count == 30, Self.u32(local, 0) == 0x04034b50 else { throw NewsroomError.invalidData("A local file header is corrupt.") }
        let start = e.localOffset + 30 + UInt64(Self.u16(local, 26)) + UInt64(Self.u16(local, 28))
        try handle.seek(toOffset: start)
        var left = e.compressedSize
        let h = handle
        let read: () throws -> [UInt8] = {
            if left == 0 { return [] }
            let n = Int(min(left, 1 << 20))
            guard let d = try h.read(upToCount: n), !d.isEmpty else { return [] }
            left -= UInt64(d.count)
            return [UInt8](d)
        }
        switch e.method {
        case 0:
            while true {
                let piece = try read()
                if piece.isEmpty { break }
                try sink(piece[...])
            }
        case 8:
            try Inflater(source: read, sink: sink).run()
        default:
            throw NewsroomError.invalidData("The archive entry was compressed using an unsupported compression method.")
        }
    }

    /// An entry's uncompressed bytes.
    public func read(_ e: ZipEntry) throws -> [UInt8] {
        var out: [UInt8] = []
        out.reserveCapacity(Int(min(e.size, 1 << 28)))
        try stream(e) { out.append(contentsOf: $0) }
        return out
    }

    /// An entry as text (UTF-8, with a BOM removed, as StreamReader reads it).
    public func text(_ e: ZipEntry) throws -> String {
        var b = try read(e)
        if b.count >= 3 && b[0] == 0xEF && b[1] == 0xBB && b[2] == 0xBF { b.removeFirst(3) }
        return String(decoding: b, as: UTF8.self)
    }

    /// SHA-256 of an entry's uncompressed bytes.
    public func sha256(_ e: ZipEntry) throws -> [UInt8] {
        var hasher = SHA256Hasher()
        try stream(e) { hasher.update($0) }
        return hasher.finish()
    }

    /// Writes an entry to a file, replacing it (`ExtractToFile(path, true)`).
    public func extract(_ e: ZipEntry, to path: String) throws {
        _ = FileManager.default.createFile(atPath: path, contents: nil)
        guard let out = FileHandle(forWritingAtPath: path) else { throw NewsroomError.io("Could not write \(path).") }
        defer { try? out.close() }
        try out.truncate(atOffset: 0)
        try stream(e) { try out.write(contentsOf: Data($0)) }
    }
}

/// Writes a new zip archive to a file.
public final class ZipWriter {
    private struct Written {
        let name: [UInt8]
        let method: UInt16
        let crc: UInt32
        let compressed: UInt64
        let size: UInt64
        let offset: UInt64
        let time: UInt16
        let date: UInt16
    }

    private let handle: FileHandle
    private var written: [Written] = []
    private var offset: UInt64 = 0
    private var closed = false

    /// Creates (or replaces) the archive file.
    public init(path: String) throws {
        guard FileManager.default.createFile(atPath: path, contents: nil),
              let h = FileHandle(forWritingAtPath: path) else { throw NewsroomError.io("Could not create \(path).") }
        handle = h
    }

    deinit { if !closed { try? handle.close() } }

    private func write(_ b: [UInt8]) throws {
        try handle.write(contentsOf: Data(b))
        offset += UInt64(b.count)
    }

    private static func le16(_ v: UInt16) -> [UInt8] { [UInt8(v & 0xFF), UInt8(v >> 8)] }
    private static func le32(_ v: UInt32) -> [UInt8] { [UInt8(v & 0xFF), UInt8((v >> 8) & 0xFF), UInt8((v >> 16) & 0xFF), UInt8(v >> 24)] }
    private static func le64(_ v: UInt64) -> [UInt8] { le32(UInt32(v & 0xFFFFFFFF)) + le32(UInt32(v >> 32)) }

    /// MS-DOS time and date in local time, as zip stores them.
    private static func dos(_ date: Date) -> (UInt16, UInt16) {
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = .current
        let c = cal.dateComponents([.year, .month, .day, .hour, .minute, .second], from: date)
        let year = max(1980, min(2107, c.year ?? 1980))
        let hour: Int = c.hour ?? 0, minute: Int = c.minute ?? 0, second: Int = c.second ?? 0
        let month: Int = c.month ?? 1, dayOfMonth: Int = c.day ?? 1
        let time = UInt16((hour << 11) | (minute << 5) | (second / 2))
        let day = UInt16(((year - 1980) << 9) | (month << 5) | dayOfMonth)
        return (time, day)
    }

    private func localHeader(_ name: [UInt8], method: UInt16, crc: UInt32, compressed: UInt64, size: UInt64, time: UInt16, date: UInt16, zip64: Bool) -> [UInt8] {
        var h: [UInt8] = Self.le32(0x04034b50)
        h += Self.le16(zip64 ? 45 : 20)
        h += Self.le16(Self.flags(name))
        h += Self.le16(method)
        h += Self.le16(time) + Self.le16(date)
        h += Self.le32(crc)
        h += Self.le32(zip64 ? 0xFFFFFFFF : UInt32(compressed))
        h += Self.le32(zip64 ? 0xFFFFFFFF : UInt32(size))
        h += Self.le16(UInt16(name.count))
        h += Self.le16(zip64 ? 20 : 0)
        h += name
        if zip64 { h += Self.le16(1) + Self.le16(16) + Self.le64(size) + Self.le64(compressed) }
        return h
    }

    private static func flags(_ name: [UInt8]) -> UInt16 { name.contains { $0 >= 0x80 } ? 0x0800 : 0 }

    /// Adds an entry from bytes in memory. `level` nil stores it uncompressed.
    public func add(_ name: String, _ data: [UInt8], level: DeflateLevel?, modified: Date = Date()) throws {
        let n = Array(name.utf8)
        let crc = CRC32.update(0, data)
        let body = level == nil ? data : Deflater.deflate(data, level: level!)
        let method: UInt16 = level == nil ? 0 : 8
        let (t, d) = Self.dos(modified)
        let zip64 = data.count >= 0xFFFFFFFF || body.count >= 0xFFFFFFFF
        let start = offset
        try write(localHeader(n, method: method, crc: crc, compressed: UInt64(body.count), size: UInt64(data.count), time: t, date: d, zip64: zip64))
        try write(body)
        written.append(Written(name: n, method: method, crc: crc, compressed: UInt64(body.count), size: UInt64(data.count), offset: start, time: t, date: d))
    }

    /// Adds an entry from a file, compressing it as it is read
    /// (`CreateEntryFromFile`; the entry time is the file's last write time).
    public func add(_ name: String, file path: String, level: DeflateLevel) throws {
        let attributes = try FileManager.default.attributesOfItem(atPath: path)
        let size = (attributes[.size] as? NSNumber)?.uint64Value ?? 0
        let modified = attributes[.modificationDate] as? Date ?? Date()
        let n = Array(name.utf8)
        let (t, d) = Self.dos(modified)
        let zip64 = size >= 0xF000_0000
        let start = offset
        try write(localHeader(n, method: 8, crc: 0, compressed: 0, size: 0, time: t, date: d, zip64: zip64))
        guard let input = FileHandle(forReadingAtPath: path) else { throw NewsroomError.io("Could not open \(path).") }
        defer { try? input.close() }
        var crc: UInt32 = 0
        var total: UInt64 = 0
        var compressed: UInt64 = 0
        var deflater = Deflater(level: level)
        var next = try input.read(upToCount: 1 << 20) ?? Data()
        repeat {
            let piece = [UInt8](next)
            next = piece.isEmpty ? Data() : try input.read(upToCount: 1 << 20) ?? Data()
            crc = CRC32.update(crc, piece)
            total += UInt64(piece.count)
            deflater.compress(piece, last: next.isEmpty)
            let out = deflater.drain()
            compressed += UInt64(out.count)
            try write(out)
        } while !next.isEmpty
        if !zip64 && (total >= 0xFFFFFFFF || compressed >= 0xFFFFFFFF) {
            throw NewsroomError.io("\(path) grew while it was being added.")
        }
        // Fill in the sizes and checksum.
        let end = offset
        try handle.seek(toOffset: start + 14)
        try handle.write(contentsOf: Data(Self.le32(crc)))
        if zip64 {
            try handle.seek(toOffset: start + 30 + UInt64(n.count) + 4)
            try handle.write(contentsOf: Data(Self.le64(total) + Self.le64(compressed)))
        } else {
            try handle.write(contentsOf: Data(Self.le32(UInt32(compressed)) + Self.le32(UInt32(total))))
        }
        try handle.seek(toOffset: end)
        written.append(Written(name: n, method: 8, crc: crc, compressed: compressed, size: total, offset: start, time: t, date: d))
    }

    /// Writes the central directory and closes the file.
    public func close() throws {
        if closed { return }
        closed = true
        let cdStart = offset
        for w in written {
            let big = w.size >= 0xFFFFFFFF || w.compressed >= 0xFFFFFFFF || w.offset >= 0xFFFFFFFF
            var extra: [UInt8] = []
            if big {
                var fields: [UInt8] = []
                if w.size >= 0xFFFFFFFF { fields += Self.le64(w.size) }
                if w.compressed >= 0xFFFFFFFF { fields += Self.le64(w.compressed) }
                if w.offset >= 0xFFFFFFFF { fields += Self.le64(w.offset) }
                extra = Self.le16(1) + Self.le16(UInt16(fields.count)) + fields
            }
            var h: [UInt8] = Self.le32(0x02014b50)
            h += Self.le16(big ? 45 : 20) + Self.le16(big ? 45 : 20)
            h += Self.le16(Self.flags(w.name)) + Self.le16(w.method)
            h += Self.le16(w.time) + Self.le16(w.date)
            h += Self.le32(w.crc)
            h += Self.le32(w.compressed >= 0xFFFFFFFF ? 0xFFFFFFFF : UInt32(w.compressed))
            h += Self.le32(w.size >= 0xFFFFFFFF ? 0xFFFFFFFF : UInt32(w.size))
            h += Self.le16(UInt16(w.name.count)) + Self.le16(UInt16(extra.count)) + Self.le16(0)
            h += Self.le16(0) + Self.le16(0) + Self.le32(0)
            h += Self.le32(w.offset >= 0xFFFFFFFF ? 0xFFFFFFFF : UInt32(w.offset))
            h += w.name + extra
            try write(h)
        }
        let cdSize = offset - cdStart
        let count = UInt64(written.count)
        if count >= 0xFFFF || cdStart >= 0xFFFFFFFF || cdSize >= 0xFFFFFFFF {
            let z64 = offset
            var r: [UInt8] = Self.le32(0x06064b50) + Self.le64(44) + Self.le16(45) + Self.le16(45)
            r += Self.le32(0) + Self.le32(0) + Self.le64(count) + Self.le64(count) + Self.le64(cdSize) + Self.le64(cdStart)
            r += Self.le32(0x07064b50) + Self.le32(0) + Self.le64(z64) + Self.le32(1)
            try write(r)
        }
        var e: [UInt8] = Self.le32(0x06054b50) + Self.le16(0) + Self.le16(0)
        e += Self.le16(UInt16(min(count, 0xFFFF))) + Self.le16(UInt16(min(count, 0xFFFF)))
        e += Self.le32(UInt32(min(cdSize, 0xFFFFFFFF))) + Self.le32(UInt32(min(cdStart, 0xFFFFFFFF)))
        e += Self.le16(0)
        try write(e)
        try handle.close()
    }
}
