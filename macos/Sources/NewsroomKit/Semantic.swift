// Search by meaning (windows/Newsroom/Semantic.cs). The vector bookkeeping (model stamp,
// catching up, the query prefix) lives here; running the embedding model is the models
// code's job, behind the `Embedder` protocol.
import Foundation

/// A local embedding model, supplied by the models code (llama.cpp in its own process on
/// Windows). Set an instance as `Desk.embedder`.
///
/// The C# `Embedder` class is split in two: the model process (this protocol) and the
/// bookkeeping (`VectorIndex`). The sequence for every use is the C# one:
/// `modelPath` → `ready` → (on a new model) `embed(["probe"])` → `Desk.prepareVectors`.
public protocol Embedder: AnyObject, Sendable {
    /// Installs the default embedding model (`ggml-org/bge-small-en-v1.5-Q8_0-GGUF`, about
    /// 36 MB) and returns its file path. Called only when the `embedding` setting does not
    /// name an existing file. Progress lines: "Installing the search model (about 36 MB,
    /// once)", then "Installing the search model: {percent}%" (see Semantic.cs).
    func installDefault(progress: @escaping @Sendable (String) -> Void) async throws -> String

    /// Loads the model at `path` (with a 2048-token context) if it is not loaded already.
    func ready(_ path: String, progress: @escaping @Sendable (String) -> Void) async throws

    /// Embeds texts in one request, in order, with the loaded model.
    func embed(_ texts: [String]) async throws -> [[Float]]
}

/// A first-in, first-out async lock (`SemaphoreSlim(1, 1)`).
actor AsyncGate {
    private var busy = false
    private var waiting: [CheckedContinuation<Void, Never>] = []

    func enter() async {
        if !busy {
            busy = true
            return
        }
        await withCheckedContinuation { waiting.append($0) }
    }

    func leave() {
        if waiting.isEmpty {
            busy = false
        } else {
            waiting.removeFirst().resume()
        }
    }

    func run<T: Sendable>(_ work: @Sendable () async throws -> T) async throws -> T {
        await enter()
        do {
            let result = try await work()
            leave()
            return result
        } catch {
            leave()
            throw error
        }
    }
}

/// Embeds everything the newsroom stores, passages and facts alike, into sqlite-vec so it
/// can be searched by meaning (`Desk.Vectors` in the C#). Get it from `Desk.vectors`.
public final class VectorIndex: @unchecked Sendable {
    public static let defaultRepo = "ggml-org/bge-small-en-v1.5-Q8_0-GGUF"
    public static let queryPrefix = "Represent this sentence for searching relevant passages: "

    unowned let desk: Desk
    let gate = AsyncGate()
    private let lock = NSLock()
    private var stampValue = ""
    private var pathValue = ""

    init(desk: Desk) { self.desk = desk }

    private var stamp: String {
        get { lock.lock(); defer { lock.unlock() }; return stampValue }
        set { lock.lock(); defer { lock.unlock() }; stampValue = newValue }
    }

    private var path: String {
        get { lock.lock(); defer { lock.unlock() }; return pathValue }
        set { lock.lock(); defer { lock.unlock() }; pathValue = newValue }
    }

    private func embedder() throws -> any Embedder {
        guard let e = desk.embedder else {
            throw NewsroomError.invalidOperation("No embedding model is available on this Mac.")
        }
        return e
    }

    private func model(_ e: any Embedder, _ progress: @escaping @Sendable (String) -> Void) async throws -> String {
        let chosen = try desk.setting("embedding")
        if !chosen.isEmpty && FileManager.default.fileExists(atPath: chosen) { return chosen }
        let installed = try await e.installDefault(progress: progress)
        try desk.set("embedding", installed)
        return installed
    }

    /// "v3|{file name}|{size in bytes}": vectors from another model are not comparable.
    public static func stamp(_ path: String) -> String {
        let size = ((try? FileManager.default.attributesOfItem(atPath: path))?[.size] as? NSNumber)?.int64Value ?? 0
        return "v3|" + (path as NSString).lastPathComponent + "|" + String(size)
    }

    private func engine(_ progress: @escaping @Sendable (String) -> Void) async throws -> any Embedder {
        let e = try embedder()
        let p = try await model(e, progress)
        path = p
        try await e.ready(p, progress: progress)
        let current = VectorIndex.stamp(p)
        if current != stamp {
            let probe = try await e.embed(["probe"])
            try desk.prepareVectors(current, probe.first?.count ?? 0)
            stamp = current
        }
        return e
    }

    /// BGE models retrieve better when a search is introduced as one.
    func asQuery(_ text: String) -> String {
        DotnetText.containsIgnoreCase((path as NSString).lastPathComponent, "bge") ? VectorIndex.queryPrefix + text : text
    }

    /// The vector for a search, or nil when vector search cannot run on this computer.
    public func query(_ text: String, progress: @escaping @Sendable (String) -> Void) async throws -> [Float]? {
        if !desk.canSearchVectors { return nil }
        return try await gate.run {
            let e = try await self.engine(progress)
            return try await e.embed([self.asQuery(text)])[0]
        }
    }

    /// Embeds texts as documents (not searches), for comparing them with each other.
    public func documents(_ texts: [String], progress: @escaping @Sendable (String) -> Void) async throws -> [[Float]] {
        try await gate.run {
            let e = try await self.engine(progress)
            return try await e.embed(texts)
        }
    }

    /// Embeds every passage and fact that has no vector yet, newest first. Returns how many
    /// were embedded. Safe to call often: it does nothing when everything is indexed.
    @discardableResult
    public func catchUp(progress: @escaping @Sendable (String) -> Void, limit: Int = Int(Int32.max)) async throws -> Int {
        if !desk.canSearchVectors { return 0 }
        return try await gate.run {
            var done = 0
            let h = try self.desk.holdings()
            let total = h.passages - h.embedded
            for facts in [false, true] {
                while done < limit {
                    try Task.checkCancellation()
                    let rows = try self.desk.unembedded(facts, 32)
                    if rows.isEmpty { break }
                    let e = try await self.engine(progress)
                    let vectors = try await e.embed(rows.map { DotnetText.prefix($0.text, 1600) })
                    try self.desk.putVectors(facts, rows.enumerated().map { (id: $0.element.id, vector: vectors[$0.offset]) })
                    done += rows.count
                    if !facts { progress("Indexing for search: \(min(done, total)) of \(total) passages") }
                }
            }
            return done
        }
    }
}

public enum Semantic {
    /// Stored sources ranked by words and meaning together, best first. Sources marked
    /// confidential are left out unless asked for: this feeds web research.
    public static func search(_ desk: Desk, _ query: String, progress: @escaping @Sendable (String) -> Void, confidential: Bool = false) async throws -> [Article] {
        let secret: Set<Int64> = confidential ? [] : try desk.confidential()
        var vector: [Float]? = nil
        do {
            try await desk.vectors.catchUp(progress: progress, limit: 4000)
            vector = try await desk.vectors.query(query, progress: progress)
        } catch let e as NewsroomError where !Task.isCancelled && e.fallsBackToWords {
            progress("Search by meaning is unavailable, so this search uses words only: " + e.message)
        } catch let e as URLError where !Task.isCancelled {
            progress("Search by meaning is unavailable, so this search uses words only: " + e.localizedDescription)
        } catch let e as CocoaError where !Task.isCancelled {
            progress("Search by meaning is unavailable, so this search uses words only: " + e.localizedDescription)
        }
        var order: [Int64] = []
        var seen = Set<Int64>()
        for p in try desk.find(query, vector, 40) where !secret.contains(p.passage.article) {
            if seen.insert(p.passage.article).inserted { order.append(p.passage.article) }
        }
        var out: [Article] = []
        for id in order {
            if let a = try desk.articleById(id) { out.append(a) }
            if out.count == 10 { break }
        }
        return out
    }
}

extension NewsroomError {
    /// The failures Semantic.Search catches in C#: `HttpRequestException`, `IOException`,
    /// `InvalidOperationException`. A timeout (`TaskCanceledException`) is not among them.
    var fallsBackToWords: Bool {
        switch self {
        case .http, .io, .invalidOperation: return true
        default: return false
        }
    }
}
