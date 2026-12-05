// The embedding model behind search by meaning (the model half of the C# `Embedder` in
// windows/Newsroom/Semantic.cs, models.md 7): its own llama-server with a 2048-token
// context, and the default BGE small model installed on first use.
import Foundation

/// The `Embedder` for `Desk.embedder`: a separate `Models` engine whose runtime and model
/// library live under `root` (the data folder).
public final class LlamaEmbedder: Embedder, @unchecked Sendable {
    let root: String
    private let lock = NSLock()
    private var engine: Models?

    public init(root: String) {
        self.root = root
    }

    public func installDefault(progress: @escaping @Sendable (String) -> Void) async throws -> String {
        progress("Installing the search model (about 36 MB, once)")
        let library = Models(root)
        guard let weight = try await Models.files(VectorIndex.defaultRepo).weights.first else {
            throw NewsroomError.invalidOperation("Sequence contains no elements")
        }
        return try await library.install(VectorIndex.defaultRepo, weight) { p in
            progress(p.total > 0 ? "Installing the search model: \(100 * p.done / p.total)%" : "Installing the search model")
        }
    }

    private func model() -> Models {
        lock.withLock {
            if let engine { return engine }
            let made = Models(root)
            made.context = 2048
            engine = made
            return made
        }
    }

    public func ready(_ path: String, progress: @escaping @Sendable (String) -> Void) async throws {
        try await model().ready(path, progress: progress, embeddings: true)
    }

    public func embed(_ texts: [String]) async throws -> [[Float]] {
        try await model().embed(texts)
    }

    /// Stops the embedding model's runtime.
    public func dispose() {
        let e: Models? = lock.withLock {
            let e = engine
            engine = nil
            return e
        }
        e?.dispose()
    }
}
