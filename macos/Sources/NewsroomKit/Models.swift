// The local model engine (windows/Newsroom/Models.cs, models.md 1-2): the llama.cpp runtime
// (downloaded, verified and unpacked into `{root}/runtime`), llama-server launched with the
// Windows flags, chat / stream / embeddings / describe requests, Hugging Face search, file
// listing and resumable verified downloads, and the scan of local weights.
import Foundation
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif
#if canImport(Darwin)
import Darwin
#elseif canImport(Glibc)
import Glibc
#endif

public struct Part: Sendable, Equatable, Hashable {
    public let name: String
    public let bytes: Int64
    public let hash: String

    public init(name: String, bytes: Int64, hash: String) {
        self.name = name
        self.bytes = bytes
        self.hash = hash
    }
}

public struct Weight: Sendable, Equatable, Hashable {
    public let name: String
    public let revision: String
    public let parts: [Part]

    public init(name: String, revision: String, parts: [Part]) {
        self.name = name
        self.revision = revision
        self.parts = parts
    }

    public var bytes: Int64 { parts.reduce(0) { $0 + $1.bytes } }
    public var quant: String { Gguf.quant(name) }
}

public struct HubRepo: Sendable, Equatable, Hashable {
    public let id: String
    public let downloads: Int64
    public let likes: Int64
    public let updated: String
    public let task: String

    public init(id: String, downloads: Int64, likes: Int64, updated: String, task: String) {
        self.id = id
        self.downloads = downloads
        self.likes = likes
        self.updated = updated
        self.task = task
    }
}

public struct HubFiles: Sendable, Equatable {
    public let weights: [Weight]
    public let projectors: [Weight]
}

/// Download progress (`Progress` in C#; renamed so it does not clash with Foundation's).
public struct TransferProgress: Sendable, Equatable {
    public let file: String
    public let done: Int64
    public let total: Int64
}

public struct Reply: Sendable, Equatable {
    public let text: String
    public let tokensPerSecond: Double
    public let tokens: Int
}

public enum EngineState: String, Sendable, Equatable {
    case idle = "Idle"
    case loading = "Loading"
    case ready = "Ready"
}

/// Shared mutable state behind a lock.
final class ModelLocked<T>: @unchecked Sendable {
    private let lock = NSLock()
    private var value: T

    init(_ value: T) { self.value = value }

    func get() -> T {
        lock.lock()
        defer { lock.unlock() }
        return value
    }

    func set(_ v: T) {
        lock.lock()
        value = v
        lock.unlock()
    }
}

public final class Models: ChatModel, @unchecked Sendable {
    public static let runtimeBuild = Runtimes.build

    let root: String
    private let lock = NSLock()
    private var consoleLines: [String] = []
    private var server: LlamaProcess?
    private var loaded = ""
    private var endpoint = ""
    private var key = ""
    private var projectorValue = ""
    private var contextValue = 8192
    private var gpuLayersValue: Int? = nil
    private var stateValue = EngineState.idle
    private var loadedModelValue = ""
    private var changedValue: (@Sendable () -> Void)?

    private static let gpuProblemValue = ModelLocked("")

    public init(_ root: String) {
        self.root = root
    }

    private func locked<T>(_ work: () -> T) -> T {
        lock.lock()
        defer { lock.unlock() }
        return work()
    }

    /// The multimodal projector passed to llama-server ("" = none).
    public var projector: String {
        get { locked { projectorValue } }
        set { locked { projectorValue = newValue } }
    }

    /// Why the GPU is not in use, when the runtime turned out not to support it.
    public static var gpuProblem: String { gpuProblemValue.get() }

    public var backend: String { Models.gpuProblem.isEmpty ? Machine.current.backend : "cpu" }

    public var context: Int {
        get { locked { contextValue } }
        set { locked { contextValue = newValue } }
    }

    /// Layers to offload to the GPU. Nil lets llama.cpp decide.
    public var gpuLayers: Int? {
        get { locked { gpuLayersValue } }
        set { locked { gpuLayersValue = newValue } }
    }

    public var state: EngineState { locked { stateValue } }
    public var loadedModel: String { locked { loadedModelValue } }

    /// Called from any thread when the engine state or console changes.
    public var changed: (@Sendable () -> Void)? {
        get { locked { changedValue } }
        set { locked { changedValue = newValue } }
    }

    public var library: String { ModelPaths.join(root, "models") }

    /// The runtime's recent output, at most 400 lines.
    public func console() -> [String] { locked { consoleLines } }

    private func consoleLine(_ line: String) {
        let c: (@Sendable () -> Void)? = locked {
            consoleLines.append(line)
            if consoleLines.count > 400 { consoleLines.removeFirst(consoleLines.count - 400) }
            return changedValue
        }
        c?()
    }

    private func enter(_ state: EngineState, _ model: String = "") {
        let c: (@Sendable () -> Void)? = locked {
            stateValue = state
            loadedModelValue = model
            return changedValue
        }
        c?()
    }

    // ---- Runtime ------------------------------------------------------------------------

    /// A runtime shipped inside the app (`Contents/Resources/runtime/llama-server`). None
    /// does today; it is a hook, as on Windows.
    static var bundled: String {
        let base = Bundle.main.resourcePath ?? ModelPaths.directory(Bundle.main.executablePath ?? "")
        return ModelPaths.join(base, "runtime", Runtimes.server)
    }

    var installation: String {
        ModelPaths.join(root, "runtime", Runtimes.folder(Machine.current), Runtimes.server)
    }

    public var runtimeInstalled: Bool {
        FileManager.default.fileExists(atPath: Models.bundled) || FileManager.default.fileExists(atPath: installation)
    }

    /// Bytes to download for this machine's runtime.
    public static var runtimeBytes: Int64 {
        get throws { try Runtimes.forMachine(Machine.current).reduce(0) { $0 + $1.bytes } }
    }

    public static func label(_ backend: String) -> String {
        switch backend {
        case "cuda": return "CUDA"
        case "vulkan": return "Vulkan"
        case "metal": return "Metal"
        default: return "CPU"
        }
    }

    func runtime(_ progress: @escaping @Sendable (String) -> Void) async throws -> String {
        let fm = FileManager.default
        if fm.fileExists(atPath: Models.bundled) { return Models.bundled }
        let exe = installation
        if fm.fileExists(atPath: exe) { return exe }
        let dir = ModelPaths.directory(exe)
        let machine = Machine.current
        let packages = try Runtimes.forMachine(machine)
        let total = packages.reduce(0) { $0 + $1.bytes }
        // Archives sit at a stable path so an interrupted download resumes.
        let archives = packages.map { ModelPaths.join(root, "runtime", "downloads", $0.name) }
        var finished: Int64 = 0
        let label = Models.label(machine.backend)
        for (i, p) in packages.enumerated() {
            let before = finished
            if !fm.fileExists(atPath: archives[i]) {
                try await Models.download("https://github.com/ggml-org/llama.cpp/releases/download/\(Models.runtimeBuild)/\(p.name)",
                                          archives[i], p.sha, p.bytes, { done in
                                              progress("Downloading the \(label) runtime · \((before + done) * 100 / total)% of \(ModelFormat.n0(total / 1_000_000)) MB")
                                          })
            }
            finished += p.bytes
        }
        progress("Unpacking the \(label) runtime")
        let stage = dir + "-" + DotnetText.guidD()
        try fm.createDirectory(atPath: stage, withIntermediateDirectories: true)
        do {
            defer { try? fm.removeItem(atPath: stage) }
            let first = ModelPaths.join(stage, "package")
            try await Models.unpack(archives[0], first)
            let servers = Models.files(under: first).filter { ModelPaths.fileName($0) == Runtimes.server }
            if servers.isEmpty { throw NewsroomError.invalidOperation("Sequence contains no elements") }
            if servers.count > 1 { throw NewsroomError.invalidOperation("Sequence contains more than one matching element") }
            let home = ModelPaths.directory(servers[0])
            // Libraries that ship in a second archive must sit beside the executable.
            for archive in archives.dropFirst() {
                let extra = ModelPaths.join(stage, "extra")
                try await Models.unpack(archive, extra)
                for library in Models.files(under: extra) where library.hasSuffix(".dylib") || library.contains(".so") {
                    let target = ModelPaths.join(home, ModelPaths.fileName(library))
                    try? fm.removeItem(atPath: target)
                    try fm.moveItem(atPath: library, toPath: target)
                }
            }
            if !fm.fileExists(atPath: dir) { try fm.moveItem(atPath: home, toPath: dir) }
        } catch let e as NewsroomError {
            if case .invalidData = e {
                for a in archives { try? fm.removeItem(atPath: a) }
            }
            throw e
        }
        for a in archives { try? fm.removeItem(atPath: a) }
        return exe
    }

    /// Unpacks a .tar.gz with the system's tar, which keeps executable bits and symbolic links.
    static func unpack(_ archive: String, _ folder: String) async throws {
        try FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)
        let tar = FileManager.default.isExecutableFile(atPath: "/usr/bin/tar") ? "/usr/bin/tar" : "/bin/tar"
        let errors = ModelLines()
        let child = try LlamaProcess(tar, ["-xzf", archive, "-C", folder], directory: folder, line: { line, error in if error { errors.add(line) } })
        await child.waitForExit()
        if child.exitCode != 0 {
            let reason = DotnetText.trim(errors.text)
            throw NewsroomError.invalidData(reason.isEmpty ? "The runtime archive is damaged." : reason)
        }
    }

    /// Every file below a folder (symbolic links to files included).
    static func files(under folder: String) -> [String] {
        guard let walk = FileManager.default.enumerator(atPath: folder) else { return [] }
        var out: [String] = []
        while let relative = walk.nextObject() as? String {
            let path = ModelPaths.join(folder, relative)
            var directory: ObjCBool = false
            if FileManager.default.fileExists(atPath: path, isDirectory: &directory), !directory.boolValue { out.append(path) }
        }
        return out
    }

    // ---- Device check -------------------------------------------------------------------

    static let deviceRx = Rx(#"^\s+(\w+\d+): (.+?)\r?$"#, multiline: true)

    /// The runtime's own IDs for the detected GPUs, or none when it does not support them.
    static func deviceIds(_ exe: String) async throws -> [String] {
        let machine = Machine.current
        return try await devices(exe).filter { d in
            machine.gpus.contains { DotnetText.startsWithIgnoreCase(d.name, $0.name) }
        }.map(\.id)
    }

    static func devices(_ exe: String) async throws -> [(id: String, name: String)] {
        guard let result = try await runCaptured(exe, ["--list-devices"], directory: ModelPaths.directory(exe), seconds: 60),
              result.code == 0 else { return [] }
        return deviceRx.matches(result.output).map { (id: $0.group(1), name: $0.group(2)) }
    }

    // ---- Engine -------------------------------------------------------------------------

    /// Loads a chat model in llama-server unless it is loaded already with the same settings.
    public func ready(_ model: String, progress: @escaping @Sendable (String) -> Void) async throws {
        try await ready(model, progress: progress, embeddings: false)
    }

    /// Loads a model in llama-server unless it is loaded already with the same settings;
    /// with `embeddings` as an embedding model.
    public func ready(_ model: String, progress: @escaping @Sendable (String) -> Void, embeddings: Bool) async throws {
        let layers = gpuLayers.map { String($0) } ?? ""
        let signature = [model, embeddings ? "True" : "False", String(context), layers, projector].joined(separator: "|")
        let current: Bool = locked { server?.isRunning == true && loaded == signature }
        if current { return }
        stop()
        var directory: ObjCBool = false
        if !FileManager.default.fileExists(atPath: model, isDirectory: &directory) || directory.boolValue
            || !DotnetText.lowerInvariant(model).hasSuffix(".gguf") {
            throw NewsroomError.invalidOperation("Choose a model on the Models page first.")
        }
        enter(.loading, model)
        do {
            try await launch(model, signature, progress, embeddings)
        } catch {
            stop()
            enter(.idle)
            throw error
        }
    }

    private func launch(_ model: String, _ signature: String, _ progress: @escaping @Sendable (String) -> Void, _ embeddings: Bool) async throws {
        let exe = try await runtime(progress)
        let machine = Machine.current
        var device: String? = nil
        if machine.backend != "cpu" {
            let ids = try await Models.deviceIds(exe)
            let problem = ids.isEmpty
                ? "\(machine.gpuNames) is not usable by the \(Models.label(machine.backend)) runtime, so models run on the CPU. A graphics driver update may help."
                : ""
            Models.gpuProblemValue.set(problem)
            if !problem.isEmpty { progress(problem) }
            device = ids.isEmpty ? "none" : ids.joined(separator: ",")
        }
        let layers: Int? = backend == "cpu" ? nil : gpuLayers
        let port = try Models.freePort()
        var random = SystemRandomNumberGenerator()
        let key = DotnetText.hexUpper((0..<32).map { _ in UInt8.random(in: 0...255, using: &random) })
        var arguments = ["-m", model, "--host", "127.0.0.1", "--port", String(port), "--ctx-size", String(context),
                         "--parallel", "1", "--alias", "newsroom", "--api-key", key]
        if let device { arguments += ["--device", device] }
        if let layers { arguments += ["--n-gpu-layers", String(layers)] }
        let projector = self.projector
        if embeddings {
            arguments.append("--embedding")
            // Respect the pooling the checkpoint was trained with; mean is only a fallback.
            if Gguf.read(model)?.hasPooling != true { arguments += ["--pooling", "mean"] }
        } else if !projector.isEmpty {
            if !FileManager.default.fileExists(atPath: projector) {
                throw NewsroomError.io("The selected multimodal projector is missing.")
            }
            arguments += ["--mmproj", projector]
        }
        locked { consoleLines = [] }
        let holder = ModelLocked<LlamaProcess?>(nil)
        let process: LlamaProcess
        do {
            process = try LlamaProcess(exe, arguments, directory: ModelPaths.directory(exe),
                                       line: { [weak self] line, _ in self?.consoleLine(line) },
                                       exit: { [weak self] in
                                           guard let self else { return }
                                           let idle: Bool = self.locked { self.server != nil && self.server === holder.get() && self.stateValue == .ready }
                                           if idle { self.enter(.idle) }
                                       })
        } catch {
            throw NewsroomError.io("Could not start the model runtime.")
        }
        holder.set(process)
        let endpoint = "http://127.0.0.1:\(port)"
        locked {
            server = process
            self.key = key
            self.endpoint = endpoint
        }
        progress("Loading " + ModelPaths.fileName(model))
        let deadline = Date().addingTimeInterval(300)
        while process.isRunning {
            try Task.checkCancellation()
            if Date() >= deadline { throw NewsroomError.timeout("The model did not load within five minutes.") }
            let health: (ModelResponse, [UInt8])? = if let url = URL(string: endpoint + "/health") {
                try? await ModelTransfer.fetch(ModelTransfer.local(url, key: key))
            } else {
                nil
            }
            if let health, health.0.success {
                locked { loaded = signature }
                enter(.ready, model)
                return
            }
            try Task.checkCancellation()
            try await Task.sleep(nanoseconds: 300_000_000)
        }
        await process.waitForExit()
        let reason = console().last { DotnetText.containsIgnoreCase($0, "error") }
        throw NewsroomError.io("The runtime exited (\(process.exitCode)). " + (reason ?? "Check model compatibility and available memory."))
    }

    /// A TCP port on 127.0.0.1 that is free now (bind port 0, read it, close).
    static func freePort() throws -> Int {
        #if os(Linux)
        let fd = socket(AF_INET, Int32(SOCK_STREAM.rawValue), 0)
        #else
        let fd = socket(AF_INET, SOCK_STREAM, 0)
        #endif
        if fd < 0 { throw NewsroomError.io("Could not open a local port.") }
        defer { close(fd) }
        var address = sockaddr_in()
        #if !os(Linux)
        address.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
        #endif
        address.sin_family = sa_family_t(AF_INET)
        address.sin_port = 0
        address.sin_addr.s_addr = inet_addr("127.0.0.1")
        let bound = withUnsafePointer(to: &address) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { bind(fd, $0, socklen_t(MemoryLayout<sockaddr_in>.size)) }
        }
        if bound != 0 { throw NewsroomError.io("Could not open a local port.") }
        var length = socklen_t(MemoryLayout<sockaddr_in>.size)
        let named = withUnsafeMutablePointer(to: &address) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { getsockname(fd, $0, &length) }
        }
        if named != 0 { throw NewsroomError.io("Could not open a local port.") }
        return Int(UInt16(bigEndian: address.sin_port))
    }

    private func connection() -> (endpoint: String, key: String) { locked { (endpoint, key) } }

    private func post(_ path: String, _ body: JSONValue) async throws -> (ModelResponse, [UInt8]) {
        let (endpoint, key) = connection()
        guard let url = URL(string: endpoint + path) else { throw NewsroomError.invalidOperation("The model is not loaded.") }
        return try await ModelTransfer.fetch(ModelTransfer.local(url, method: "POST", key: key, body: Array(DotnetJSON.encode(body).utf8)))
    }

    static func content(_ body: [UInt8]) throws -> String {
        let result = try DotnetJSON.parse(bytes: body)
        guard let content = result["choices"]?[0]?["message"]?["content"], !content.isNull else {
            throw NewsroomError.invalidOperation("Object reference not set to an instance of an object.")
        }
        return content.text
    }

    /// One reply, not streamed. With a schema the reply is JSON that follows it.
    public func chat(_ system: String, _ prompt: String, schema: JSONValue? = nil, maxTokens: Int = 1400) async throws -> String {
        try await chat([JSONValue.obj(("role", .string("system")), ("content", .string(system))),
                        JSONValue.obj(("role", .string("user")), ("content", .string(prompt)))], schema: schema, maxTokens: maxTokens)
    }

    func chat(_ messages: [JSONValue], schema: JSONValue?, maxTokens: Int) async throws -> String {
        var payload: [JSONMember] = [
            JSONMember("model", .string("newsroom")),
            JSONMember("messages", .array(messages)),
            JSONMember("temperature", .double(0.15)),
            JSONMember("max_tokens", .int(Int64(maxTokens))),
            JSONMember("chat_template_kwargs", JSONValue.obj(("enable_thinking", .bool(false)))),
        ]
        if let schema {
            payload.append(JSONMember("response_format", JSONValue.obj(
                ("type", .string("json_schema")),
                ("json_schema", JSONValue.obj(("name", .string("newsroom")), ("schema", schema))))))
        }
        let (response, body) = try await post("/v1/chat/completions", .object(payload))
        if !response.success { throw NewsroomError.io("Inference failed: " + String(decoding: body, as: UTF8.self)) }
        return try Models.content(body)
    }

    /// `ChatModel`: one reply to a conversation; `schema` is JSON text sent as a JSON value.
    public func chat(_ messages: [ChatMessage], schema: String?, maxTokens: Int) async throws -> String {
        let parsed = try schema.map { try DotnetJSON.parse($0) }
        return try await chat(messages.map { JSONValue.obj(("role", .string($0.role)), ("content", .string($0.content))) },
                              schema: parsed, maxTokens: maxTokens)
    }

    /// Makes `ChatModels.make(root)` return a `Models` for that folder. Call once at start.
    public static func register() {
        ChatModels.register { root in Models(root) }
    }

    /// Streams a reply token by token (the model bench).
    public func stream(_ system: String, _ prompt: String, temperature: Double, token: @escaping @Sendable (String) -> Void) async throws -> Reply {
        var messages: [JSONValue] = []
        if !DotnetText.isBlank(system) { messages.append(JSONValue.obj(("role", .string("system")), ("content", .string(system)))) }
        messages.append(JSONValue.obj(("role", .string("user")), ("content", .string(prompt))))
        let payload = JSONValue.obj(("model", .string("newsroom")), ("messages", .array(messages)), ("temperature", .double(temperature)),
                                     ("max_tokens", .int(1024)), ("stream", .bool(true)))
        let (endpoint, key) = connection()
        guard let url = URL(string: endpoint + "/v1/chat/completions") else { throw NewsroomError.invalidOperation("The model is not loaded.") }
        let (transfer, response) = try await ModelTransfer.start(ModelTransfer.local(url, method: "POST", key: key, body: Array(DotnetJSON.encode(payload).utf8)))
        defer { transfer.cancel() }
        if !response.success {
            var body: [UInt8] = []
            while let piece = try await transfer.next() { body += piece }
            throw NewsroomError.io("Inference failed: " + String(decoding: body, as: UTF8.self))
        }
        var text = ""
        var started: UInt64? = nil
        var tokens = 0
        var speed = 0.0
        var pending: [UInt8] = []
        var ended = false
        func handle(_ line: String) throws {
            if !line.hasPrefix("data: ") || line == "data: [DONE]" { return }
            let chunk = try DotnetJSON.parse(String(line.dropFirst(6)))
            if let t = chunk["timings"], !t.isNull {
                speed = t["predicted_per_second"]?.double ?? 0
                if let n = t["predicted_n"]?.int { tokens = Int(n) }
            }
            guard let choices = chunk["choices"]?.array, !choices.isEmpty else { return }
            let delta = choices[0]["delta"]
            var piece = delta?["content"].flatMap { $0.isNull ? nil : $0.text } ?? ""
            if piece.isEmpty { piece = delta?["reasoning_content"].flatMap { $0.isNull ? nil : $0.text } ?? "" }
            if piece.isEmpty { return }
            if started == nil { started = DispatchTime.now().uptimeNanoseconds }
            tokens = speed > 0 ? tokens : tokens + 1
            text += piece
            token(piece)
        }
        while !ended {
            if let piece = try await transfer.next() { pending += piece } else { ended = true }
            // Lines end at \n, \r or \r\n (StreamReader.ReadLine).
            var start = 0
            var i = 0
            while i < pending.count {
                let b = pending[i]
                if b == 10 || b == 13 {
                    if b == 13 && i + 1 == pending.count && !ended { break }
                    try handle(String(decoding: pending[start..<i], as: UTF8.self))
                    if b == 13 && i + 1 < pending.count && pending[i + 1] == 10 { i += 1 }
                    start = i + 1
                }
                i += 1
            }
            pending = Array(pending[start...])
            if ended && !pending.isEmpty {
                try handle(String(decoding: pending, as: UTF8.self))
                pending = []
            }
        }
        if let started {
            let seconds = Double(DispatchTime.now().uptimeNanoseconds - started) / 1e9
            if speed == 0 && seconds > 0 { speed = Double(tokens) / seconds }
        }
        return Reply(text: text, tokensPerSecond: speed, tokens: tokens)
    }

    public func embed(_ input: String) async throws -> [Float] { try await embed([input])[0] }

    /// Embeds several texts in one request, in order.
    public func embed(_ inputs: [String]) async throws -> [[Float]] {
        let (response, body) = try await post("/v1/embeddings", JSONValue.obj(("model", .string("newsroom")), ("input", JSONValue.strings(inputs))))
        if !response.success { throw response.failure }
        let data = try DotnetJSON.parse(bytes: body)
        guard let rows = data["data"]?.array else { throw NewsroomError.invalidOperation("Object reference not set to an instance of an object.") }
        var keyed: [(index: Int64, order: Int, row: JSONValue)] = []
        for (order, row) in rows.enumerated() { keyed.append((row["index"]?.int ?? 0, order, row)) }
        keyed.sort { $0.index != $1.index ? $0.index < $1.index : $0.order < $1.order }
        return keyed.map { r -> [Float] in
            let numbers = r.row["embedding"]?.array ?? []
            return numbers.map { Float($0.double ?? 0) }
        }
    }

    /// Describes a picture, or transcribes a WAV recording, with the multimodal projector.
    public func describe(_ mediaType: String, _ bytes: [UInt8]) async throws -> String {
        if projector.isEmpty { throw NewsroomError.invalidOperation("Select the matching multimodal projector on the Models page.") }
        if bytes.count > 16 * 1024 * 1024 { throw NewsroomError.argument("Media input exceeds 16 MiB.") }
        let data = Data(bytes).base64EncodedString()
        let audio = mediaType == "audio/wav"
        let media = audio
            ? JSONValue.obj(("type", .string("input_audio")), ("input_audio", JSONValue.obj(("data", .string(data)), ("format", .string("wav")))))
            : JSONValue.obj(("type", .string("image_url")), ("image_url", JSONValue.obj(("url", .string("data:" + mediaType + ";base64," + data)))))
        let text = audio
            ? "Transcribe audible speech. Mark uncertain words."
            : "Describe visible evidence and transcribe legible text. Identify uncertainties."
        let parts: JSONValue = .array([JSONValue.obj(("type", .string("text")), ("text", .string(text))), media])
        let payload = JSONValue.obj(("model", .string("newsroom")),
                                     ("messages", .array([JSONValue.obj(("role", .string("user")), ("content", parts))])),
                                     ("max_tokens", .int(900)))
        let (response, body) = try await post("/v1/chat/completions", payload)
        if !response.success { throw response.failure }
        return try Models.content(body)
    }

    /// Stops llama-server (and waits up to five seconds for it to end).
    public func stop() {
        let process: LlamaProcess? = locked {
            let p = server
            server = nil
            loaded = ""
            return p
        }
        guard let process else { return }
        process.terminate(wait: 5)
        enter(.idle)
    }

    public func dispose() { stop() }

    deinit {
        server?.terminate(wait: 0)
    }

    // ---- Local weights ------------------------------------------------------------------

    static let shardRx = Rx(#"-(\d{5})-of-\d{5}\.gguf$"#, ignoreCase: true)
    static let firstShardRx = Rx(#"^(.*)-00001-of-(\d{5})\.gguf$"#, ignoreCase: true)
    static let helperRx = Rx(#"^(imatrix|mtp)[-_.]"#, ignoreCase: true)
    static let hubRx = Rx(#"models--([^\\/]+?)--([^\\/]+)"#)

    static func isProjector(_ path: String) -> Bool { DotnetText.containsIgnoreCase(ModelPaths.fileName(path), "mmproj") }

    /// Quantization matrices and draft heads ship beside weights but cannot run alone.
    static func isHelper(_ path: String) -> Bool { helperRx.isMatch(ModelPaths.fileName(path)) }

    /// Standalone weights and the first shard of split weights.
    static func isEntry(_ path: String) -> Bool {
        if isProjector(path) || isHelper(path) { return false }
        guard let shard = shardRx.firstMatch(path) else { return true }
        return shard.group(1) == "00001"
    }

    static func isGguf(_ path: String) -> Bool { DotnetText.lowerInvariant(path).hasSuffix(".gguf") }

    static func fileExists(_ path: String) -> Bool {
        var directory: ObjCBool = false
        return FileManager.default.fileExists(atPath: path, isDirectory: &directory) && !directory.boolValue
    }

    /// `*.gguf` below a folder, skipping folders that cannot be read.
    static func walk(_ folder: String) -> [String] {
        files(under: folder).filter(isGguf)
    }

    public func installed() -> [String] {
        FileManager.default.fileExists(atPath: library) ? Models.walk(library).filter(Models.isEntry) : []
    }

    /// GGUF files in the Hugging Face cache (`HF_HUB_CACHE`, else `$HF_HOME/hub`, else
    /// `~/.cache/huggingface/hub`).
    public static func cached() -> [String] {
        let env = ProcessInfo.processInfo.environment
        let hfHome = env["HF_HOME"] ?? ModelPaths.join(SystemInfo.home, ".cache", "huggingface")
        let cache = env["HF_HUB_CACHE"] ?? ModelPaths.join(hfHome, "hub")
        if !FileManager.default.fileExists(atPath: cache) { return [] }
        return walk(cache).filter { isEntry($0) && fileExists($0) }
    }

    /// Size of a file, following symbolic links to their final target.
    static func length(_ path: String) -> Int64 {
        let target = URL(fileURLWithPath: path).resolvingSymlinksInPath().path
        return ((try? FileManager.default.attributesOfItem(atPath: target))?[.size] as? NSNumber)?.int64Value ?? 0
    }

    static func shards(_ path: String) -> [String] {
        guard let m = firstShardRx.firstMatch(path), let n = Int(m.group(2)) else { return [path] }
        return (1...max(1, n)).map { "\(m.group(1))-\(DotnetText.pad($0, 5))-of-\(m.group(2)).gguf" }
    }

    /// Projector files (`*mmproj*.gguf`) in the same folder as a model, sorted.
    public static func projectorsFor(_ model: String) -> [String] {
        let dir = ModelPaths.directory(model)
        guard !dir.isEmpty, let names = try? FileManager.default.contentsOfDirectory(atPath: dir) else { return [] }
        return names.map { ModelPaths.join(dir, $0) }
            .filter { isGguf($0) && fileExists($0) && isProjector($0) }
            .sorted { a, b in
                let x = DotnetText.upperInvariant(a), y = DotnetText.upperInvariant(b)
                return x != y ? DotnetText.ordinalLess(x, y) : DotnetText.ordinalLess(a, b)
            }
    }

    /// Usable weights on disk: the library, the Hugging Face cache and imported files. Reads
    /// headers, so call it off the main thread.
    public func scan(_ imports: [String]) -> [LocalModel] {
        let library = ModelPaths.full(self.library) + "/"
        var seen = Set<String>()
        var result: [LocalModel] = []
        for path in installed() + Models.cached() + imports where Models.fileExists(path) {
            if !seen.insert(DotnetText.upperInvariant(path)).inserted { continue }
            let shards = Models.shards(path)
            if !shards.allSatisfy(Models.fileExists) { continue }
            let full = ModelPaths.full(path)
            let managed = DotnetText.startsWithIgnoreCase(full, library)
            let hub = Models.hubRx.firstMatch(path)
            var publisher = hub?.group(1) ?? ""
            if managed {
                let relative = DotnetText.substring(full, from: DotnetText.length(library))
                publisher = String(relative.split(separator: "/", omittingEmptySubsequences: false)[0].split(separator: "_", omittingEmptySubsequences: false)[0])
            }
            let title = LocalModel.clean(path)
            result.append(LocalModel(path: path, title: title, publisher: publisher,
                                     origin: managed ? "Downloaded" : hub != nil ? "Hugging Face cache" : "Imported",
                                     quant: Gguf.quant(title), bytes: shards.reduce(0) { $0 + Models.length($1) }, managed: managed,
                                     info: Gguf.read(path), projectors: Models.projectorsFor(path)))
        }
        return result
    }

    /// Deletes a weight the app downloaded. Files outside the library are refused.
    public func delete(_ model: LocalModel) throws {
        if !model.managed { throw NewsroomError.invalidOperation("Only weights downloaded by the app can be deleted.") }
        if loadedModel == model.path { stop() }
        for shard in Models.shards(model.path) {
            if FileManager.default.fileExists(atPath: shard) { try FileManager.default.removeItem(atPath: shard) }
        }
    }

    // ---- Hugging Face -------------------------------------------------------------------

    /// Percent-encoding as `Uri.EscapeDataString` (RFC 3986 unreserved characters kept).
    static func escape(_ s: String) -> String {
        var allowed = CharacterSet()
        allowed.insert(charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~")
        return s.addingPercentEncoding(withAllowedCharacters: allowed) ?? s
    }

    static func value(_ v: JSONValue?) -> JSONValue? {
        guard let v, !v.isNull else { return nil }
        return v
    }

    static func getJSON(_ address: String, seconds: Double) async throws -> JSONValue {
        guard let url = URL(string: address) else { throw NewsroomError.argument("Select a Hugging Face repository.") }
        return try await modelTimeout(seconds) {
            let (response, body) = try await ModelTransfer.fetch(ModelTransfer.web(url))
            if !response.success { throw response.failure }
            return try DotnetJSON.parse(bytes: body)
        }
    }

    /// The 40 most downloaded GGUF repositories matching a term.
    public static func search(_ term: String) async throws -> [HubRepo] {
        let rows = try await getJSON("https://huggingface.co/api/models?filter=gguf&sort=downloads&direction=-1&limit=40&search="
                                     + escape(DotnetText.trim(term)), seconds: 30)
        guard let items = rows.array else { throw NewsroomError.invalidData("The Hugging Face reply is not a list.") }
        return items.map { r in
            HubRepo(id: r["id"]?.text ?? "",
                    downloads: value(r["downloads"])?.int ?? 0,
                    likes: value(r["likes"])?.int ?? 0,
                    updated: (value(r["lastModified"]) ?? value(r["createdAt"]))?.text ?? "",
                    task: value(r["pipeline_tag"])?.text ?? "")
        }
    }

    static let repoRx = Rx(#"^[\w-][\w.-]*/[\w-][\w.-]*$"#)

    static func repo(_ repo: String) throws -> String {
        if !repoRx.isMatch(repo) { throw NewsroomError.argument("Select a Hugging Face repository.") }
        return repo
    }

    static let shardNameRx = Rx(#"-\d{5}-of-\d{5}(?=\.gguf$)"#)
    static let shardCountRx = Rx(#"-of-(\d{5})\.gguf$"#)

    /// The GGUF weights and projectors in a repository, at its current revision.
    public static func files(_ repo: String) async throws -> HubFiles {
        let info = try await getJSON("https://huggingface.co/api/models/" + Models.repo(repo) + "?blobs=true", seconds: 30)
        guard let revision = value(info["sha"])?.text, let siblings = info["siblings"]?.array else {
            throw NewsroomError.invalidOperation("Object reference not set to an instance of an object.")
        }
        let files: [Part] = siblings.compactMap { r in
            guard let name = r["rfilename"]?.text, DotnetText.lowerInvariant(name).hasSuffix(".gguf"),
                  let hash = value(r["lfs"]?["sha256"]) else { return nil }
            return Part(name: name, bytes: r["size"]?.int ?? 0, hash: hash.text)
        }
        func bySize(_ list: [Weight]) -> [Weight] {
            list.enumerated().sorted { $0.element.bytes != $1.element.bytes ? $0.element.bytes < $1.element.bytes : $0.offset < $1.offset }.map(\.element)
        }
        var keys: [String] = []
        var groups: [String: [Part]] = [:]
        for p in files where !isProjector(p.name) && !isHelper(p.name) {
            let key = shardNameRx.replace(p.name, "")
            if groups[key] == nil { keys.append(key) }
            groups[key, default: []].append(p)
        }
        let weights = keys.compactMap { key -> Weight? in
            let group = groups[key]!
            if let m = shardCountRx.firstMatch(group[0].name), Int(m.group(1)) != group.count { return nil }
            let parts = group.enumerated().sorted { $0.element.name != $1.element.name ? DotnetText.ordinalLess($0.element.name, $1.element.name) : $0.offset < $1.offset }.map(\.element)
            return Weight(name: key, revision: revision, parts: parts)
        }
        let projectors = files.filter { isProjector($0.name) }.map { Weight(name: $0.name, revision: revision, parts: [$0]) }
        return HubFiles(weights: bySize(weights), projectors: bySize(projectors))
    }

    /// Resumable download. An interrupted file keeps a `.part` that the next attempt continues.
    static func download(_ address: String, _ target: String, _ hash: String, _ length: Int64,
                         _ progress: @escaping @Sendable (Int64) -> Void) async throws {
        let fm = FileManager.default
        try fm.createDirectory(atPath: ModelPaths.directory(target), withIntermediateDirectories: true)
        let part = target + "." + String(hash.prefix(12)) + ".part"
        let fd = open(part, O_RDWR | O_CREAT, 0o644)
        if fd < 0 { throw NewsroomError.io("Could not open \(part).") }
        let file = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
        if flock(fd, LOCK_EX | LOCK_NB) != 0 {
            try? file.close()
            throw NewsroomError.io("The process cannot access the file '\(part)' because it is being used by another process.")
        }
        var verified = false
        do {
            defer { try? file.close() }
            if try file.seekToEnd() > UInt64(length) { try file.truncate(atOffset: 0) }
            try file.seek(toOffset: 0)
            var digest = SHA256Hasher()
            var total: Int64 = 0
            while let data = try file.read(upToCount: 1 << 18), !data.isEmpty {
                digest.update(data)
                total += Int64(data.count)
            }
            progress(total)
            if total < length {
                guard let url = URL(string: address) else { throw NewsroomError.argument("Select a Hugging Face repository.") }
                let headers = total > 0 ? ["Range": "bytes=\(total)-"] : [:]
                let (transfer, response) = try await ModelTransfer.start(ModelTransfer.web(url, headers: headers))
                defer { transfer.cancel() }
                if response.status == 401 || response.status == 403 {
                    throw NewsroomError.io("This repository is gated and needs a Hugging Face login.")
                }
                if !response.success { throw response.failure }
                if total > 0 && response.status != 206 {
                    try file.truncate(atOffset: 0)
                    digest = SHA256Hasher()
                    total = 0
                }
                var shown = DispatchTime.now().uptimeNanoseconds
                while true {
                    let piece: Data?
                    do {
                        piece = try await transfer.next(stall: 60)
                    } catch is ModelTransfer.Stalled {
                        throw NewsroomError.io("The download stalled. Start it again to resume.")
                    }
                    guard let piece, !piece.isEmpty else { break }
                    try file.write(contentsOf: piece)
                    digest.update(piece)
                    total += Int64(piece.count)
                    if total > length { break }
                    let now = DispatchTime.now().uptimeNanoseconds
                    if now - shown > 150_000_000 {
                        shown = now
                        progress(total)
                    }
                }
            }
            if total < length { throw NewsroomError.io("The connection closed early. Start it again to resume.") }
            verified = total == length && DotnetText.hexLower(digest.finish()) == DotnetText.lowerInvariant(hash)
        }
        if !verified {
            try? fm.removeItem(atPath: part)
            throw NewsroomError.invalidData("Download failed the integrity check.")
        }
        if rename(part, target) != 0 { throw NewsroomError.io("Could not move the download into place: \(String(cString: strerror(errno)))") }
        progress(length)
    }

    /// The mount point of the volume holding a path (`DriveInfo.Name`).
    static func volume(_ path: String) -> (name: String, free: Int64) {
        var existing = path
        while !existing.isEmpty && !FileManager.default.fileExists(atPath: existing) { existing = ModelPaths.directory(existing) }
        if existing.isEmpty { existing = "/" }
        let free = ((try? FileManager.default.attributesOfFileSystem(forPath: existing))?[.systemFreeSize] as? NSNumber)?.int64Value ?? Int64.max
        var name = "/"
        #if canImport(Darwin)
        var stats = statfs()
        if statfs(existing, &stats) == 0 {
            name = withUnsafePointer(to: &stats.f_mntonname) {
                $0.withMemoryRebound(to: CChar.self, capacity: Int(MAXPATHLEN)) { String(cString: $0) }
            }
        }
        #else
        if let mounts = try? String(contentsOfFile: "/proc/mounts", encoding: .utf8) {
            for line in mounts.split(separator: "\n") {
                let fields = line.split(separator: " ")
                guard fields.count > 1 else { continue }
                let point = String(fields[1])
                if (existing == point || existing.hasPrefix(point == "/" ? "/" : point + "/")) && point.count >= name.count { name = point }
            }
        }
        #endif
        return (name, free)
    }

    /// Downloads a weight's files into `{root}/models/{repo}/{revision}` and returns the path
    /// of its first file.
    public func install(_ repo: String, _ w: Weight, progress: @escaping @Sendable (TransferProgress) -> Void) async throws -> String {
        let checked = try Models.repo(repo)
        let folder = ModelPaths.join(library, checked.replacingOccurrences(of: "/", with: "_"), w.revision)
        func target(_ p: Part) -> String { ModelPaths.join(folder, ModelPaths.fileName(p.name)) }
        func done(_ p: Part) -> Bool { Models.fileExists(target(p)) && Models.length(target(p)) == p.bytes }
        let drive = Models.volume(ModelPaths.full(folder))
        if drive.free < w.parts.filter({ !done($0) }).reduce(0, { $0 + $1.bytes }) {
            throw NewsroomError.io("Not enough space on \(drive.name) This needs \(ModelFormat.fixed1(Double(w.bytes) / 1_073_741_824)) GiB.")
        }
        var finished: Int64 = 0
        let total = w.bytes
        for part in w.parts {
            let before = finished
            if !done(part) {
                let address = "https://huggingface.co/\(repo)/resolve/\(w.revision)/"
                    + DotnetText.split(part.name, "/").map(Models.escape).joined(separator: "/")
                try await Models.download(address, target(part), part.hash, part.bytes) { d in
                    progress(TransferProgress(file: part.name, done: before + d, total: total))
                }
            }
            finished += part.bytes
        }
        return target(w.parts[0])
    }
}

/// Number formats used by the models code (en-US, .NET rounding).
enum ModelFormat {
    /// `N0`: 1234567 → "1,234,567".
    static func n0(_ n: Int64) -> String {
        var digits = String(n.magnitude)
        var out = ""
        while digits.count > 3 {
            out = "," + digits.suffix(3) + out
            digits.removeLast(3)
        }
        return (n < 0 ? "-" : "") + digits + out
    }

    /// `0.0`: one decimal, an exact half rounded away from zero.
    static func fixed1(_ x: Double) -> String {
        let quarter = x * 4
        if quarter == quarter.rounded() && abs(quarter.truncatingRemainder(dividingBy: 2)) == 1 {
            let r = (x * 10).rounded(.toNearestOrAwayFromZero) / 10
            return String(format: "%.1f", r)
        }
        return String(format: "%.1f", x)
    }
}
