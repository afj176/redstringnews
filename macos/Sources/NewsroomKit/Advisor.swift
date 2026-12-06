// Model suggestions for this computer (windows/Newsroom/Advisor.cs, models.md 6): a short
// list of general-purpose families known to read sources well, sized to the memory a model
// can use, with files from publishers that convert models faithfully.
import Foundation

public enum Advisor {
    /// A model family: its search term, a readable name, its size in billions of parameters, and a note.
    public struct Family: Sendable, Equatable, Hashable {
        public let search: String
        public let name: String
        public let billions: Double
        public let strength: String

        public init(_ search: String, _ name: String, _ billions: Double, _ strength: String) {
            self.search = search
            self.name = name
            self.billions = billions
            self.strength = strength
        }
    }

    public static let families: [Family] = [
        Family("Qwen3-4B", "Qwen3 4B", 4, "Quick replies; fine for short sources"),
        Family("Qwen3-8B", "Qwen3 8B", 8.2, "Quick and dependable on everyday sources"),
        Family("gemma-3-12b-it", "Gemma 3 12B", 12, "Careful reader of long articles"),
        Family("Qwen3-14B", "Qwen3 14B", 14.8, "Good quotes and tool use at moderate size"),
        Family("Mistral-Small-3.2-24B-Instruct", "Mistral Small 3.2 24B", 24, "Handles long records and filings well"),
        Family("gemma-3-27b-it", "Gemma 3 27B", 27, "Strong on long documents and drafting"),
        Family("Qwen3-32B", "Qwen3 32B", 32.8, "Most careful facts and drafts at this size"),
        Family("Llama-3.3-70B-Instruct", "Llama 3.3 70B", 70.6, "Best results; needs a lot of memory"),
    ]

    /// Publishers whose GGUF conversions are widely used and kept current, most preferred first.
    public static let publishers = ["bartowski", "unsloth", "lmstudio-community", "ggml-org", "Qwen", "google", "mistralai"]

    public struct Tier: Sendable, Equatable {
        public let key: String
        public let label: String
        public let why: String
    }

    public static let tiers: [Tier] = [
        Tier(key: "quick", label: "Quick", why: "Fast replies for grading the wire and short follow-ups"),
        Tier(key: "balanced", label: "Balanced", why: "The best fit for this PC: accurate and still quick"),
        Tier(key: "best", label: "Best results", why: "Slower and most careful; worth it for long investigations"),
    ]

    public static func quantFor(_ billions: Double) -> String { billions <= 9 ? "Q5_K_M" : "Q4_K_M" }

    static func bits(_ quant: String) -> Double { quant == "Q5_K_M" ? 5.7 : 4.85 }

    /// Estimated memory to run a family: weights, a 16k context and working buffers.
    public static func estimate(_ f: Family) -> Int64 {
        GgufReader.truncate(f.billions * 1e9 * bits(quantFor(f.billions)) / 8) + GgufReader.truncate(f.billions * 0.09e9) + (900 << 20)
    }

    /// Whether picks are sized from graphics memory. Windows: a GPU backend whose cards are not
    /// all integrated. On a Mac the Metal backend counts too: its memory is the graphics
    /// chip's working set (decisions.md "Model advice on Apple Silicon").
    public static func usesGpu(_ machine: Machine, backend: String) -> Bool {
        backend != "cpu" && machine.gpuMemory > 0 && (!machine.sharedMemory || backend == "metal")
    }

    /// A family for each tier (`quick`, `balanced`, `best`) from the memory a model can use.
    /// On a graphics chip that is its memory; without one, system memory, with smaller picks
    /// because the CPU is slow.
    public static func pick(_ gpuMemory: Int64, _ ram: Int64, gpu: Bool) -> [String: Family] {
        func largest(_ share: Double, _ budget: Int64, _ cap: Double = .greatestFiniteMagnitude) -> Family {
            var best: Family? = nil
            for f in families where f.billions <= cap && Double(estimate(f)) <= Double(budget) * share {
                if best == nil || f.billions > best!.billions { best = f }
            }
            return best ?? families[0]
        }
        var picks: [String: Family] = [:]
        if gpu && gpuMemory > (3 << 30) {
            picks["best"] = largest(0.94, gpuMemory)
            picks["balanced"] = largest(0.72, gpuMemory)
            picks["quick"] = largest(0.42, gpuMemory, 9)
        } else {
            let budget = GgufReader.truncate(Double(ram) * 0.5)
            picks["best"] = largest(1, budget, 15)
            picks["balanced"] = largest(1, budget, 9)
            picks["quick"] = families[0]
        }
        // Tiers should differ; when memory is tight they collapse, and the smaller ones step down.
        if picks["balanced"] == picks["best"] {
            picks["balanced"] = families.last { $0.billions < picks["best"]!.billions } ?? picks["best"]!
        }
        if picks["quick"]!.billions >= picks["balanced"]!.billions {
            picks["quick"] = families.last { $0.billions < picks["balanced"]!.billions } ?? families[0]
        }
        return picks
    }

    /// The order Windows lists the picks in (its dictionary's insertion order).
    public static let pickOrder = ["best", "balanced", "quick"]

    /// The context windows a model can be given, in tokens.
    public static let contexts = [4096, 8192, 16384, 32768, 65536, 131072]

    /// Memory a model needs (models.md 6.9): its weights, a 16-bit KV cache for the context (a
    /// twelfth of the weights when the header does not say), 700 MiB of working buffers, and the
    /// picture reader (projector) when one is on.
    public static func needed(weights: Int64, info: Gguf?, context: Int, projector: Int64 = 0) -> Int64 {
        weights + (info.map { $0.kvBytes(Int64(context)) } ?? weights / 12) + (700 << 20) + projector
    }

    /// The settings recommended for a model on this computer: context, GPU layers (nil: automatic)
    /// and whether its picture reader is on.
    public struct Setup: Sendable, Equatable {
        public let context: Int
        public let gpuLayers: Int?
        public let pictures: Bool

        public init(_ context: Int, _ gpuLayers: Int?, _ pictures: Bool) {
            self.context = context
            self.gpuLayers = gpuLayers
            self.pictures = pictures
        }
    }

    /// Recommends settings for a model (models.md 6.9). `gpu` is true when it runs on a graphics
    /// chip whose memory is the budget. The budget is 90% of that memory, or half the system
    /// memory without one. Pictures are on when the model has a picture reader and both fit at
    /// 8,192 tokens; the context is the longest that fits the budget, up to the model's limit and
    /// 65,536 tokens (16,384 on the processor, which reads long prompts slowly); all layers go to
    /// the graphics chip when the whole model fits there, else llama.cpp decides.
    public static func tune(weights: Int64, info: Gguf?, projector: Int64, gpu: Bool, gpuMemory: Int64, ram: Int64) -> Setup {
        let budget = gpu ? GgufReader.truncate(Double(gpuMemory) * 0.9) : GgufReader.truncate(Double(ram) * 0.5)
        var cap: Int64 = gpu ? 65536 : 16384
        if let info, info.contextLength > 0 { cap = min(cap, info.contextLength) }
        let pictures = projector > 0 && needed(weights: weights, info: info, context: 8192, projector: projector) <= budget
        let extra = pictures ? projector : 0
        let fits = contexts.filter { Int64($0) <= cap && needed(weights: weights, info: info, context: $0, projector: extra) <= budget }
        let context = fits.max() ?? contexts[0]
        let layers: Int? = gpu && !fits.isEmpty ? 999 : nil
        return Setup(context, layers, pictures)
    }

    static let unsuitable = Rx(#"coder|code|vl\b|vision|embed|abliterat|uncensor|merge|distill|-math|reward|guard|base\b|qat|imatrix-test"#, ignoreCase: true)

    /// Finds a trusted repository for a family and the right file in it, or nil.
    public static func resolve(_ f: Family) async throws -> (repo: String, weight: Weight)? {
        let repos = try await Models.search(f.search)
        let name = DotnetText.lowerInvariant(f.search)
        func publisher(_ id: String) -> Int {
            let owner = DotnetText.split(id, "/")[0]
            return publishers.firstIndex { DotnetText.upperInvariant($0) == DotnetText.upperInvariant(owner) } ?? -1
        }
        let candidates = repos.enumerated().filter { r in
            let parts = DotnetText.split(r.element.id, "/")
            let model = DotnetText.lowerInvariant(parts[parts.count - 1])
            return parts.count == 2 && publisher(r.element.id) >= 0 && DotnetText.containsOrdinal(model, name)
                && !unsuitable.isMatch(DotnetText.replace(model, name, ""))
        }.sorted { a, b in
            let x = publisher(a.element.id), y = publisher(b.element.id)
            if x != y { return x < y }
            if a.element.downloads != b.element.downloads { return a.element.downloads > b.element.downloads }
            return a.offset < b.offset
        }.prefix(3).map(\.element)
        let quant = quantFor(f.billions)
        for repo in candidates {
            let files = try await Models.files(repo.id)
            if let weight = files.weights.first(where: { DotnetText.containsIgnoreCase($0.name, quant) })
                ?? files.weights.first(where: { DotnetText.containsIgnoreCase($0.name, "Q4_K_M") }) {
                return (repo.id, weight)
            }
        }
        return nil
    }

    static let codeRx = Rx(#"coder|code-|starcoder|codestral|deepseek-coder"#)
    static let picturesRx = Rx(#"vl|vision|llava"#)

    /// A plain note about a model in use, when it is not suited to the newsroom's work.
    public static func caution(_ file: String, _ info: Gguf?) -> String {
        let name = DotnetText.lowerInvariant(ModelPaths.fileName(file))
        if codeRx.isMatch(name) {
            return "is tuned for writing code rather than reading reporting. Run the test story to see how it does, and compare a general model before relying on it."
        }
        if picturesRx.isMatch(name) { return "is built mainly for pictures. Run the test story to see how it handles reporting." }
        if let info, !info.hasChatTemplate { return "has no chat template, so it may answer in the wrong form. An instruct model works better." }
        return ""
    }
}
