// What a llama.cpp build can read, from its own source (windows/Newsroom/Support.cs, updates.md 2).
import Foundation

/// Why a llama.cpp build can't read a model: an unknown architecture, tokenizer or pre-tokenizer.
public struct Need: Sendable, Equatable, Hashable, CustomStringConvertible {
    public let kind: String
    public let name: String

    public init(_ kind: String, _ name: String) {
        self.kind = kind
        self.name = name
    }

    public var description: String { kind + " " + name }
}

/// The header facts that decide whether llama.cpp can read a model.
public struct Header: Sendable, Equatable, Hashable, CustomStringConvertible {
    public let architecture: String
    public let tokenizer: String
    public let pretokenizer: String

    public init(_ architecture: String, _ tokenizer: String, _ pretokenizer: String) {
        self.architecture = architecture
        self.tokenizer = tokenizer
        self.pretokenizer = pretokenizer
    }

    public static func of(_ g: Gguf) -> Header { Header(g.architecture, g.tokenizer, g.pretokenizer) }

    public var description: String { "\(architecture)/\(tokenizer)/\(pretokenizer)" }
}

/// What a llama.cpp build can read: three sorted lists (updates.md 2.1).
public struct Support: Sendable, Equatable {
    public let architectures: [String]
    public let tokenizers: [String]
    public let pretokenizers: [String]

    public init(_ architectures: [String], _ tokenizers: [String], _ pretokenizers: [String]) {
        self.architectures = architectures
        self.tokenizers = tokenizers
        self.pretokenizers = pretokenizers
    }

    static let archRx = Rx(#"\{\s*LLM_ARCH_[A-Z0-9_]+\s*,\s*"([^"]+)"\s*\}"#)
    static let modelRx = Rx(#"tokenizer_model\s*==\s*"([^"]+)""#)
    static let preRx = Rx(#"tokenizer_pre\s*==\s*"([^"]+)""#)
    static let unknownRx = Rx(#"unknown (model architecture|tokenizer|pre-tokenizer type): '([^']*)'"#)

    /// Group 1 of every match, deduplicated, sorted ordinal.
    static func all(_ pattern: Rx, _ text: String) -> [String] {
        Array(Set(pattern.matches(text).map { $0.group(1) })).sorted { DotnetText.ordinalLess($0, $1) }
    }

    /// The three lists, or nil when any is empty (the files changed shape).
    public static func parse(_ archSource: String, _ vocabSource: String) -> Support? {
        let s = Support(all(archRx, archSource), all(modelRx, vocabSource), all(preRx, vocabSource))
        return s.architectures.isEmpty || s.tokenizers.isEmpty || s.pretokenizers.isEmpty ? nil : s
    }

    /// What the build is missing for this header, or nil when it can read it (or nobody knows).
    public static func check(_ header: Header?, _ support: Support?) -> Need? {
        guard let header, let support, header.architecture != "audiocpp" else { return nil }
        if !header.architecture.isEmpty && !support.architectures.contains(header.architecture) {
            return Need("architecture", header.architecture)
        }
        if !header.tokenizer.isEmpty && !support.tokenizers.contains(header.tokenizer) {
            return Need("tokenizer", header.tokenizer)
        }
        if header.tokenizer == "gpt2" && header.pretokenizer != "" && header.pretokenizer != "default"
            && !support.pretokenizers.contains(header.pretokenizer) {
            return Need("pre-tokenizer", header.pretokenizer)
        }
        return nil
    }

    /// The Need llama.cpp printed while it refused a model (updates.md 2.3).
    public static func fromConsole(_ lines: [String]) -> Need? {
        for line in lines {
            if let m = unknownRx.firstMatch(line) {
                let kind: String
                switch m.group(1) {
                case "model architecture": kind = "architecture"
                case "tokenizer": kind = "tokenizer"
                default: kind = "pre-tokenizer"
                }
                return Need(kind, m.group(2))
            }
        }
        return nil
    }

    /// The console line worth showing when a load fails (updates.md 2.3).
    public static func reason(_ lines: [String]) -> String? {
        func generic(_ l: String) -> Bool {
            l.contains("exiting due to model loading error") || l.contains("failed to load model")
        }
        let errors = lines.filter { $0.contains(" E ") || DotnetText.containsIgnoreCase($0, "error") }
        return errors.first { !generic($0) } ?? errors.last
    }

    private static let lookups = SupportLookups()

    /// A build's support: the cache in runtime/support, else read from GitHub. Nil when unknown.
    /// Lookups for the same tag share one task; a failed one is forgotten so the next tries again.
    public static func lookup(_ root: String, _ tag: String) async -> Support? {
        let task = lookups.task(tag) { Task { await Support.load(root, tag) } }
        let result = await task.value
        if result == nil { lookups.forget(tag, task) }
        return result
    }

    static func load(_ root: String, _ tag: String) async -> Support? {
        let cache = ModelPaths.join(root, "runtime", "support", tag + ".json")
        if let data = FileManager.default.contents(atPath: cache), let stored = try? DotnetJSON.parse(bytes: [UInt8](data)) {
            func list(_ k: String) -> [String] { (stored[k]?.array ?? []).compactMap(\.string) }
            let s = Support(list("architectures"), list("tokenizers"), list("pretokenizers"))
            if !s.architectures.isEmpty && !s.tokenizers.isEmpty && !s.pretokenizers.isEmpty { return s }
        }
        do {
            func raw(_ path: String) -> String { "https://raw.githubusercontent.com/ggml-org/llama.cpp/\(tag)/\(path)" }
            let arch = try await Updates.text(raw("src/llama-arch.cpp"))
            let vocab = try await Updates.text(raw("src/llama-vocab.cpp"))
            guard let parsed = parse(arch, vocab) else { return nil }
            try FileManager.default.createDirectory(atPath: ModelPaths.directory(cache), withIntermediateDirectories: true)
            let json = JSONValue.obj(("architectures", .strings(parsed.architectures)), ("tokenizers", .strings(parsed.tokenizers)),
                                     ("pretokenizers", .strings(parsed.pretokenizers)))
            try Data(DotnetJSON.encode(json).utf8).write(to: URL(fileURLWithPath: cache), options: .atomic)
            return parsed
        } catch {
            return nil
        }
    }
}

/// Support lookups in flight or done, by tag.
final class SupportLookups: @unchecked Sendable {
    private let lock = NSLock()
    private var tasks: [String: Task<Support?, Never>] = [:]

    func task(_ tag: String, _ make: () -> Task<Support?, Never>) -> Task<Support?, Never> {
        lock.lock()
        defer { lock.unlock() }
        if let t = tasks[tag] { return t }
        let t = make()
        tasks[tag] = t
        return t
    }

    func forget(_ tag: String, _ task: Task<Support?, Never>) {
        lock.lock()
        if tasks[tag] == task { tasks[tag] = nil }
        lock.unlock()
    }
}
