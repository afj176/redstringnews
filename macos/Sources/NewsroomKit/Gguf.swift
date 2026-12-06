// GGUF header facts and local model entries (windows/Newsroom/Gguf.cs, models.md 3).
// Only the key/value header is read; tensor data is never touched.
import Foundation

/// Header facts read from a GGUF file.
public struct Gguf: Sendable, Equatable {
    public let architecture: String
    public let name: String
    public let sizeLabel: String
    public let contextLength: Int64
    public let layers: Int64
    public let embedding: Int64
    public let heads: Int64
    public let kvHeads: Int64
    public let hasPooling: Bool
    public let hasChatTemplate: Bool
    /// `audiocpp.model_spec.family` ("" when missing).
    public let family: String
    /// `tokenizer.ggml.model` ("" when missing, updates.md 2.2).
    public let tokenizer: String
    /// `tokenizer.ggml.pre` ("" when missing).
    public let pretokenizer: String

    public init(architecture: String, name: String, sizeLabel: String, contextLength: Int64, layers: Int64, embedding: Int64,
                heads: Int64, kvHeads: Int64, hasPooling: Bool, hasChatTemplate: Bool, family: String = "",
                tokenizer: String = "", pretokenizer: String = "") {
        self.architecture = architecture
        self.name = name
        self.sizeLabel = sizeLabel
        self.contextLength = contextLength
        self.layers = layers
        self.embedding = embedding
        self.heads = heads
        self.kvHeads = kvHeads
        self.hasPooling = hasPooling
        self.hasChatTemplate = hasChatTemplate
        self.family = family
        self.tokenizer = tokenizer
        self.pretokenizer = pretokenizer
    }

    public var isEmbedding: Bool { hasPooling || DotnetText.containsIgnoreCase(architecture, "bert") }

    /// An audio.cpp package (any task: speech, voices, music).
    public var isAudio: Bool { architecture == "audiocpp" }

    /// An audio.cpp package that turns speech into text.
    public var isSpeech: Bool { isAudio && Speech.families.contains(family) }

    /// Approximate bytes used by a 16-bit KV cache at the given context.
    public func kvBytes(_ context: Int64) -> Int64 {
        if layers <= 0 || embedding <= 0 || heads <= 0 { return 0 }
        let kv = kvHeads > 0 ? kvHeads : heads
        return 2 &* 2 &* layers &* context &* (embedding / heads) &* kv
    }

    static let quantRx = Rx(#"(?<![A-Za-z0-9])(UD-)?(I?Q\d[A-Z0-9_]*|BF16|F16|F32|MXFP4[A-Z0-9_]*)(?=[-.]|$)"#, ignoreCase: true)

    /// The quantization named in a file name (`Qwen3-8B-Q5_K_M` → `Q5_K_M`), or "".
    public static func quant(_ file: String) -> String {
        guard let m = quantRx.firstMatch(file) else { return "" }
        return DotnetText.upperInvariant(m.value)
    }

    private static let cache = GgufCache()

    /// The header of a GGUF file, or nil when it cannot be read. Cached per path and
    /// modification time (nil results too).
    public static func read(_ path: String) -> Gguf? {
        let attributes = try? FileManager.default.attributesOfItem(atPath: path)
        let stamp = (attributes?[.modificationDate] as? Date)?.timeIntervalSince1970 ?? 0
        let key = path + "|" + String(stamp)
        return cache.get(key) { parse(path) }
    }

    static func parse(_ path: String) -> Gguf? {
        guard let reader = GgufReader(path) else { return nil }
        defer { reader.close() }
        do {
            if try reader.u32() != 0x4655_4747 || (try reader.u32()) < 2 { return nil }
            _ = try reader.u64()
            let count = try reader.u64()
            if count > 100_000 { return nil }
            var text: [String: String] = [:]
            var number: [String: Int64] = [:]
            var i: UInt64 = 0
            while i < count {
                let key = try reader.string()
                let type = try reader.u32()
                switch type {
                case 8: text[key] = try reader.string()
                case 9: try reader.skipArray()
                default: number[key] = try reader.number(type)
                }
                i += 1
            }
            let arch = text["general.architecture"] ?? ""
            func n(_ k: String) -> Int64 { number[arch + "." + k] ?? 0 }
            return Gguf(architecture: arch, name: text["general.name"] ?? "", sizeLabel: text["general.size_label"] ?? "",
                        contextLength: n("context_length"), layers: n("block_count"), embedding: n("embedding_length"),
                        heads: n("attention.head_count"), kvHeads: n("attention.head_count_kv"),
                        hasPooling: number[arch + ".pooling_type"] != nil, hasChatTemplate: text["tokenizer.chat_template"] != nil,
                        family: text["audiocpp.model_spec.family"] ?? "",
                        tokenizer: text["tokenizer.ggml.model"] ?? "", pretokenizer: text["tokenizer.ggml.pre"] ?? "")
        } catch {
            return nil
        }
    }
}

/// `ConcurrentDictionary<string, Gguf?>.GetOrAdd`.
final class GgufCache: @unchecked Sendable {
    private let lock = NSLock()
    private var values: [String: Gguf?] = [:]

    func get(_ key: String, _ make: () -> Gguf?) -> Gguf? {
        lock.lock()
        if let found = values[key] {
            lock.unlock()
            return found
        }
        lock.unlock()
        let made = make()
        lock.lock()
        defer { lock.unlock() }
        if let found = values[key] { return found }
        values[key] = made
        return made
    }
}

/// A little-endian reader over a file, buffered in 64 KiB blocks.
final class GgufReader {
    struct Invalid: Error {}

    private let handle: FileHandle
    private var buffer: [UInt8] = []
    private var at = 0

    init?(_ path: String) {
        guard let h = FileHandle(forReadingAtPath: path) else { return nil }
        handle = h
    }

    func close() { try? handle.close() }

    private func fill(_ n: Int) throws {
        if buffer.count - at >= n { return }
        var rest = Array(buffer[at...])
        while rest.count < n {
            guard let data = try handle.read(upToCount: max(1 << 16, n - rest.count)), !data.isEmpty else { throw Invalid() }
            rest += data
        }
        buffer = rest
        at = 0
    }

    func bytes(_ n: Int) throws -> ArraySlice<UInt8> {
        try fill(n)
        defer { at += n }
        return buffer[at..<(at + n)]
    }

    private func little(_ n: Int) throws -> UInt64 {
        let b = try bytes(n)
        var v: UInt64 = 0
        for (i, x) in b.enumerated() { v |= UInt64(x) << (8 * UInt64(i)) }
        return v
    }

    func u8() throws -> UInt8 { UInt8(try little(1)) }
    func u16() throws -> UInt16 { UInt16(try little(2)) }
    func u32() throws -> UInt32 { UInt32(try little(4)) }
    func u64() throws -> UInt64 { try little(8) }

    /// Skips bytes; a skip past the end is found by the next read.
    func skip(_ n: UInt64) throws {
        let buffered = UInt64(buffer.count - at)
        if n <= buffered {
            at += Int(n)
            return
        }
        let current = try handle.offset()
        let (target, overflow) = current.addingReportingOverflow(n - buffered)
        if overflow || target > UInt64(Int64.max) { throw Invalid() }
        buffer = []
        at = 0
        try handle.seek(toOffset: target)
    }

    func string() throws -> String {
        let length = try u64()
        if length > 16 * 1024 * 1024 { throw Invalid() }
        return String(decoding: try bytes(Int(length)), as: UTF8.self)
    }

    /// A float or double cast to a 64-bit integer as .NET does (toward zero, saturating, NaN → 0).
    static func truncate(_ d: Double) -> Int64 {
        if d.isNaN { return 0 }
        if d >= 9_223_372_036_854_775_807.0 { return Int64.max }
        if d <= -9_223_372_036_854_775_808.0 { return Int64.min }
        return Int64(d)
    }

    func number(_ type: UInt32) throws -> Int64 {
        switch type {
        case 0, 7: return Int64(try u8())
        case 1: return Int64(Int8(bitPattern: try u8()))
        case 2: return Int64(try u16())
        case 3: return Int64(Int16(bitPattern: try u16()))
        case 4: return Int64(try u32())
        case 5: return Int64(Int32(bitPattern: try u32()))
        case 6: return GgufReader.truncate(Double(Float(bitPattern: try u32())))
        case 10: return Int64(bitPattern: try u64())
        case 11: return Int64(bitPattern: try u64())
        case 12: return GgufReader.truncate(Double(bitPattern: try u64()))
        default: throw Invalid()
        }
    }

    func skipArray() throws {
        let type = try u32()
        let count = try u64()
        let width: UInt64
        switch type {
        case 0, 1, 7: width = 1
        case 2, 3: width = 2
        case 4, 5, 6: width = 4
        case 10, 11, 12: width = 8
        default: width = 0
        }
        if width > 0 {
            let (total, overflow) = count.multipliedReportingOverflow(by: width)
            if overflow || total > UInt64(Int64.max) { throw Invalid() }
            try skip(total)
            return
        }
        var i: UInt64 = 0
        while i < count {
            if type != 8 { throw Invalid() }
            // Tokenizer tables hold 100k+ short strings; read through the buffer, don't seek.
            let length = try u64()
            if length > 16 * 1024 * 1024 { throw Invalid() }
            _ = try bytes(Int(length))
            i += 1
        }
    }
}

/// A GGUF on disk, with split shards folded into one entry.
public struct LocalModel: Sendable, Equatable {
    public let path: String
    public let title: String
    public let publisher: String
    public let origin: String
    public let quant: String
    public let bytes: Int64
    public let managed: Bool
    public let info: Gguf?
    public let projectors: [String]
    /// The path of the place it was found in (models.md 2.6.7), "" when unknown.
    public let place: String

    public init(path: String, title: String, publisher: String, origin: String, quant: String, bytes: Int64, managed: Bool, info: Gguf?,
                projectors: [String], place: String = "") {
        self.path = path
        self.title = title
        self.publisher = publisher
        self.origin = origin
        self.quant = quant
        self.bytes = bytes
        self.managed = managed
        self.info = info
        self.projectors = projectors
        self.place = place
    }

    public var isEmbedding: Bool { info?.isEmbedding == true }
    public var isSpeech: Bool { info?.isSpeech == true }

    static let shardSuffix = Rx(#"-\d{5}-of-\d{5}$"#)

    /// The file name without extension and without a trailing `-00001-of-00003`.
    public static func clean(_ path: String) -> String {
        shardSuffix.replace(ModelPaths.nameWithoutExtension(path), "")
    }
}

/// Path pieces as .NET `Path` gives them.
enum ModelPaths {
    /// `Path.GetFileName`.
    static func fileName(_ path: String) -> String {
        guard let slash = path.lastIndex(of: "/") else { return path }
        return String(path[path.index(after: slash)...])
    }

    /// `Path.GetFileNameWithoutExtension`.
    static func nameWithoutExtension(_ path: String) -> String {
        let name = fileName(path)
        guard let dot = name.lastIndex(of: ".") else { return name }
        return String(name[..<dot])
    }

    /// `Path.GetDirectoryName`.
    static func directory(_ path: String) -> String {
        guard let slash = path.lastIndex(of: "/") else { return "" }
        if slash == path.startIndex { return "/" }
        return String(path[..<slash])
    }

    static func join(_ parts: String...) -> String {
        var out = ""
        for p in parts where !p.isEmpty {
            if p.hasPrefix("/") || out.isEmpty { out = p } else { out += (out.hasSuffix("/") ? "" : "/") + p }
        }
        return out
    }

    /// `Path.GetFullPath`.
    static func full(_ path: String) -> String {
        let absolute = path.hasPrefix("/") ? path : join(FileManager.default.currentDirectoryPath, path)
        return URL(fileURLWithPath: absolute).standardizedFileURL.path
    }
}

// ---- Peeking at weights that are not downloaded yet (updates.md 2.4) --------------------

extension Gguf {
    static let peekBytes = 8 * 1024 * 1024

    /// The architecture and tokenizer from the start of a GGUF. Keys past the end of the bytes
    /// read as "". Nil when fewer than 24 bytes or the magic is wrong.
    public static func peek(_ bytes: [UInt8]) -> Header? {
        if bytes.count < 24 { return nil }
        let r = GgufBytes(bytes)
        var text: [String: String] = [:]
        do {
            if try r.u32() != 0x4655_4747 { return nil }
            _ = try r.u32()
            _ = try r.u64()
            let count = try r.u64()
            var i: UInt64 = 0
            while i < count && i < 100_000 {
                let key = try r.string()
                let type = try r.u32()
                if type == 8 {
                    text[key] = try r.string()
                } else if type == 9 {
                    try r.skipArray()
                } else {
                    let width = try GgufBytes.width(type)
                    try r.skip(width)
                }
                if text["tokenizer.ggml.pre"] != nil { break }
                i += 1
            }
        } catch {
            // Stop quietly where the bytes run out; keep what was read.
        }
        return Header(text["general.architecture"] ?? "", text["tokenizer.ggml.model"] ?? "", text["tokenizer.ggml.pre"] ?? "")
    }

    /// Peek at weights online: the first 8 MiB of the file, by a range request (30 s).
    public static func peek(url address: String) async throws -> Header? {
        guard let url = URL(string: address) else { throw NewsroomError.argument("Select a Hugging Face repository.") }
        let bytes: [UInt8] = try await modelTimeout(30) {
            let (transfer, response) = try await ModelTransfer.start(
                ModelTransfer.web(url, headers: ["Range": "bytes=0-\(Gguf.peekBytes - 1)"]))
            defer { transfer.cancel() }
            if !response.success { throw response.failure }
            var body: [UInt8] = []
            while body.count < Gguf.peekBytes, let piece = try await transfer.next() {
                body += piece
            }
            return body.count > Gguf.peekBytes ? Array(body[0..<Gguf.peekBytes]) : body
        }
        return peek(bytes)
    }
}

/// A little-endian reader over bytes in memory; reading past the end throws.
final class GgufBytes {
    struct End: Error {}

    private let bytes: [UInt8]
    private var at = 0

    init(_ bytes: [UInt8]) { self.bytes = bytes }

    /// Bytes a number of this GGUF type takes (throws for an unknown type).
    static func width(_ type: UInt32) throws -> UInt64 {
        switch type {
        case 0, 1, 7: return 1
        case 2, 3: return 2
        case 4, 5, 6: return 4
        case 10, 11, 12: return 8
        default: throw End()
        }
    }

    private func little(_ n: Int) throws -> UInt64 {
        if bytes.count - at < n { throw End() }
        var v: UInt64 = 0
        for i in 0..<n { v |= UInt64(bytes[at + i]) << (8 * UInt64(i)) }
        at += n
        return v
    }

    func u32() throws -> UInt32 { UInt32(try little(4)) }
    func u64() throws -> UInt64 { try little(8) }

    func skip(_ n: UInt64) throws {
        if UInt64(bytes.count - at) < n { throw End() }
        at += Int(n)
    }

    /// A whole string; one cut off by the end of the bytes throws.
    func string() throws -> String {
        let length = try u64()
        if length > 16 * 1024 * 1024 || UInt64(bytes.count - at) < length { throw End() }
        let s = String(decoding: bytes[at..<(at + Int(length))], as: UTF8.self)
        at += Int(length)
        return s
    }

    func skipArray() throws {
        let type = try u32()
        let count = try u64()
        if type == 8 {
            var i: UInt64 = 0
            while i < count {
                _ = try string()
                i += 1
            }
            return
        }
        if count == 0 { return }
        let width = try GgufBytes.width(type)
        let (total, overflow) = count.multipliedReportingOverflow(by: width)
        if overflow { throw End() }
        try skip(total)
    }
}
