// Speech models for audio.cpp, how recordings are routed, the pinned audio.cpp builds and the
// speech server (windows/Newsroom/Speech.cs, models.md 1.11 and 2.7). The server is a child
// process on a loopback port, leashed like llama-server (LlamaProcess) so it never outlives the app.
import Foundation
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

/// A speech model the app offers to download (models.md 2.7).
public struct SpeechPick: Sendable, Equatable, Hashable {
    public let name: String
    public let file: String
    public let bytes: Int64
    public let sha: String
    public let family: String
    public let languages: String
    public let licence: String

    public init(_ name: String, _ file: String, _ bytes: Int64, _ sha: String, _ family: String, _ languages: String, _ licence: String) {
        self.name = name
        self.file = file
        self.bytes = bytes
        self.sha = sha
        self.family = family
        self.languages = languages
        self.licence = licence
    }

    public var weight: Weight { Weight(name: file, revision: Speech.revision, parts: [Part(name: file, bytes: bytes, hash: sha)]) }
}

/// Speech models for audio.cpp and how recordings are routed (models.md 1.11, 2.7).
public enum Speech {
    public static let repo = "audio-cpp/audio.cpp-gguf"
    public static let revision = "680397a54fcb7164b8bbcbb6c124b15f225f0806"

    /// GPU memory at which Best results pairs the larger speech model.
    public static let roomyGpu: Int64 = 12 << 30

    /// audio.cpp families that turn speech into text.
    public static let families: Set<String> = [
        "audio8_asr", "audio_flamingo", "canary_asr", "citrinet_asr", "cohere_asr",
        "confucius4_r2t2", "crisperwhisper", "edda_asr", "firered_audio", "fluid_speech",
        "fun_asr_nano", "gigaam_asr", "granite5asr", "granite_speech5", "haas_asr",
        "higgs_audio_stt", "hviske_asr", "hviske_asr_v6", "index_echo", "kroko_asr",
        "lfm2_audio", "lfm3_audio", "ming3_audio", "moonshine_asr", "moss_transcribe_diarize",
        "nemo_conformer_ctc", "nemotron_asr", "nemotron_transcribe", "niagara_asr", "owsm",
        "owsm_ctc", "parakeet_tdt", "phonon2_asr", "qwen3_asr", "sense_asr",
        "underdog_bark3", "vibeasr", "vibevoice_asr", "vibevoice_asr_streaming",
        "voxtral_realtime", "whistle_asr",
    ]

    public static let parakeet = SpeechPick(
        "Parakeet TDT 0.6B v3",
        "Parakeet-TDT-0.6B-v3-GGUF/parakeet-tdt-0.6b-v3-q8_0.gguf",
        915_735_472,
        "50d4acd0c99b71cd16a8521c3ffc14aa95fc7363b85df8e7cb5dae0c6c5c1b06",
        "parakeet_tdt",
        "25 European languages",
        "CC-BY-4.0")

    public static let qwen3Asr = SpeechPick(
        "Qwen3-ASR 1.7B",
        "Qwen3-ASR-1.7B-GGUF/qwen3-asr-1.7b-q8_0.gguf",
        2_473_017_600,
        "3bc2462eca3a3a8f56abcd860d0943ffdc0546547dde55a9d08589607d6f3936",
        "qwen3_asr",
        "52 languages",
        "Apache-2.0")

    public static let moonshine = SpeechPick(
        "Moonshine Tiny",
        "Moonshine-Streaming-GGUF/moonshine-streaming-tiny-q8_0.gguf",
        60_409_088,
        "0f795f14924dbfe40d2ee0e220382c9b23cd9e89064c6ffb97e236d81f1d7020",
        "moonshine_asr",
        "English",
        "MIT")

    public static let picks: [SpeechPick] = [parakeet, qwen3Asr, moonshine]

    /// The pick a file is, by its file name.
    public static func pickFor(_ path: String) -> SpeechPick? {
        picks.first { PathOrder.equal(ModelPaths.fileName($0.file), ModelPaths.fileName(path)) }
    }

    /// A speech model's name for people: the pick's name, else the store's.
    public static func name(_ path: String) -> String { pickFor(path)?.name ?? Models.name(path) }

    /// Speech models in the order Automatic tries them: picks first, then by file name.
    public static func rank(_ paths: [String]) -> [String] {
        func order(_ p: String) -> Int { pickFor(p).flatMap { pick in picks.firstIndex(of: pick) } ?? picks.count }
        return paths.enumerated().sorted { a, b in
            let x = order(a.element), y = order(b.element)
            if x != y { return x < y }
            let fx = PathOrder.key(ModelPaths.fileName(a.element)), fy = PathOrder.key(ModelPaths.fileName(b.element))
            if !fx.utf16.elementsEqual(fy.utf16) { return fx.utf16.lexicographicallyPrecedes(fy.utf16) }
            if !DotnetText.ordinalEquals(a.element, b.element) { return DotnetText.ordinalLess(a.element, b.element) }
            return a.offset < b.offset
        }.map(\.element)
    }

    /// How recordings are read (data.md 14.5). The setting is "" for Automatic, "model" for the
    /// investigation model's own audio projector, "off", or the path of a speech model. Route is
    /// "audio.cpp", "model" or "none"; path is the speech model for audio.cpp.
    public static func choose(_ setting: String, _ speechModels: [String], runtimeAvailable: Bool, hearing: Bool) -> (route: String, path: String) {
        let fallback = hearing ? ("model", "") : ("none", "")
        switch setting {
        case "off": return ("none", "")
        case "model": return fallback
        case "": return runtimeAvailable && !speechModels.isEmpty ? ("audio.cpp", rank(speechModels)[0]) : fallback
        default: return runtimeAvailable ? ("audio.cpp", setting) : fallback
        }
    }

    /// The speech model a Recommended tier downloads beside its chat model (ui.md 11.8).
    public static func pair(_ tier: String, _ gpuMemory: Int64) -> SpeechPick {
        tier == "best" && gpuMemory >= roomyGpu ? qwen3Asr : parakeet
    }

    /// Memory the speech model takes while transcribing: its file plus a quarter for work buffers.
    public static func memory(_ fileBytes: Int64) -> Int64 { fileBytes + fileBytes / 4 }
}

/// A pinned audio.cpp build for one system, processor and backend.
public struct AudioBuild: Sendable, Equatable, Hashable {
    public let asset: String
    public let bytes: Int64
    public let sha: String
    public let kind: String
    public let backend: String
    /// The release tag: the pinned one, or an update the user installed.
    public let tag: String

    public init(_ asset: String, _ bytes: Int64, _ sha: String, _ kind: String, _ backend: String, tag: String = AudioRuntimes.version) {
        self.asset = asset
        self.bytes = bytes
        self.sha = sha
        self.kind = kind
        self.backend = backend
        self.tag = tag
    }

    /// The same build for another release (`with { Tag = … }` in C#).
    public func with(tag: String, asset: String? = nil, bytes: Int64? = nil, sha: String? = nil) -> AudioBuild {
        AudioBuild(asset ?? self.asset, bytes ?? self.bytes, sha ?? self.sha, kind, backend, tag: tag)
    }

    public var url: String { "https://github.com/0xShug0/audio.cpp/releases/download/\(tag)/\(asset)" }

    /// Folder under `{root}/runtime/`.
    public var folder: String { "audio-\(tag)-\(kind)" }
}

/// Pinned audio.cpp builds (models.md 1.11). The whole table is kept in every port.
public enum AudioRuntimes {
    public static let version = "v0.9.7"

    static let windowsCpu = AudioBuild("audio-v0.9.7-bin-windows-x64-cpu-portable.zip", 38_205_663, "d6eb194ad9e009d962ac0274825bb042e12d9db82976ca992d6c27cbc6bd078f", "cpu", "cpu")
    static let windowsVulkan = AudioBuild("audio-v0.9.7-bin-windows-x64-vulkan-portable.zip", 55_515_226, "8adbafdc9156f6ed5b5e2d15c9e4ece773f5b21a532ff3e28f106b5e5222ae36", "vulkan", "vulkan")
    static let linuxCpu = AudioBuild("audio-v0.9.7-bin-ubuntu-x64-cpu-portable.tar.gz", 73_750_946, "32b0e038296de3ebc4aff83d8b24d8cea4f620c9a7420cfacf1914895d7027f5", "cpu", "cpu")
    static let linuxVulkan = AudioBuild("audio-v0.9.7-bin-ubuntu-x64-vulkan-portable.tar.gz", 87_567_326, "31b238ae41289fd72829fd0bf83c0813eef9e4ba99dcb407baf64161875eb91a", "vulkan", "vulkan")
    static let macArm = AudioBuild("audio-v0.9.7-bin-macos-arm64-metal.tar.gz", 42_090_031, "10a56675e169c68a3c61fbf87d9243e3cb549352e74babc919cdf93ab86f215f", "metal", "metal")
    static let macIntel = AudioBuild("audio-v0.9.7-bin-macos-x64-metal.tar.gz", 44_567_786, "0f9a802e43ac100f62704e50858c2d1373b4e7d4803c0f1f7cbdc3485ae3779c", "metal", "cpu")

    /// The build for a system (`windows`, `linux`, `macos`), processor (`x64`, `arm64`) and the
    /// llama.cpp backend in use. CUDA machines take the Vulkan build. Nil where audio.cpp has no
    /// build: recordings then go to the investigation model.
    public static func pick(_ os: String, _ arch: String, _ llamaBackend: String) -> AudioBuild? {
        let gpu = llamaBackend == "cuda" || llamaBackend == "vulkan"
        switch (os, arch) {
        case ("windows", "x64"): return gpu ? windowsVulkan : windowsCpu
        case ("linux", "x64"): return gpu ? linuxVulkan : linuxCpu
        case ("macos", "arm64"): return macArm
        case ("macos", "x64"): return macIntel
        default: return nil
        }
    }

    /// The pinned build for this Mac.
    public static var pinned: AudioBuild? {
        pick("macos", Machine.arch, Models.gpuProblem.isEmpty ? Machine.current.backend : "cpu")
    }

    private static let activeValue = ModelLocked(version)

    /// The build in use: the pinned tag, or an update the user installed (updates.md 5.1).
    public static var active: String {
        get { activeValue.get() }
        set { activeValue.set(newValue) }
    }

    /// The build in use for this Mac. An installed update keeps the pinned build's kind.
    public static var current: AudioBuild? {
        guard let b = pinned else { return nil }
        let a = active
        return a != version ? b.with(tag: a, asset: b.asset.replacingOccurrences(of: version, with: a)) : b
    }

    /// Downloads and unpacks a build into runtime/{folder}. Progress is (done, total); done is -1
    /// while unpacking. Returns the server's path.
    public static func install(_ root: String, _ build: AudioBuild, _ url: String,
                               _ progress: @escaping @Sendable (Int64, Int64) -> Void) async throws -> String {
        let fm = FileManager.default
        let exe = ModelPaths.join(root, "runtime", build.folder, server)
        if fm.fileExists(atPath: exe) { return exe }
        let dir = ModelPaths.directory(exe)
        let archive = ModelPaths.join(root, "runtime", "downloads", build.asset)
        if !fm.fileExists(atPath: archive) {
            let bytes = build.bytes
            try await Models.download(url, archive, build.sha, bytes) { done in progress(done, bytes) }
        }
        progress(-1, build.bytes)
        let stage = dir + "-" + DotnetText.guidD()
        try fm.createDirectory(atPath: stage, withIntermediateDirectories: true)
        do {
            defer { try? fm.removeItem(atPath: stage) }
            try await Models.unpack(archive, stage)
            let servers = Models.files(under: stage).filter { ModelPaths.fileName($0) == server }
            if servers.isEmpty { throw NewsroomError.invalidOperation("Sequence contains no elements") }
            if servers.count > 1 { throw NewsroomError.invalidOperation("Sequence contains more than one matching element") }
            let home = ModelPaths.directory(servers[0])
            if !fm.fileExists(atPath: dir) { try fm.moveItem(atPath: home, toPath: dir) }
        } catch let e as NewsroomError {
            if case .invalidData = e { try? fm.removeItem(atPath: archive) }
            throw e
        }
        try? fm.removeItem(atPath: archive)
        return exe
    }

    public static let server = "audiocpp_server"

    /// Arguments that start the server with one speech model (models.md 1.11).
    public static func args(_ build: AudioBuild, _ port: Int, _ model: String, _ family: String) -> [String] {
        [
            "--host", "127.0.0.1",
            "--port", String(port),
            "--backend", build.backend,
            "--no-ui",
            "--model", model,
            "--family", family,
            "--model-id", "speech",
            "--task", "asr",
            "--mode", "offline",
            "--max-loaded-models", "1",
        ]
    }

    public static func label(_ build: AudioBuild) -> String {
        switch build.kind {
        case "vulkan": return "Vulkan"
        case "metal": return "Metal"
        default: return "CPU"
        }
    }
}

/// The audio.cpp server, started for an import that has recordings and stopped when it ends.
/// It keeps its own console beside the llama.cpp one (ui.md 11.6).
public final class Hearing: @unchecked Sendable {
    let root: String
    private let lock = NSLock()
    private var consoleLines: [String] = []
    private var server: LlamaProcess?
    private var loaded = ""
    private var endpoint = ""
    private var stateValue = EngineState.idle
    private var loadedModelValue = ""
    private var changedValue: (@Sendable () -> Void)?

    public init(_ root: String) {
        self.root = root
    }

    private func locked<T>(_ work: () -> T) -> T {
        lock.lock()
        defer { lock.unlock() }
        return work()
    }

    public var state: EngineState { locked { stateValue } }
    public var loadedModel: String { locked { loadedModelValue } }

    /// Called from any thread when the state or console changes.
    public var changed: (@Sendable () -> Void)? {
        get { locked { changedValue } }
        set { locked { changedValue = newValue } }
    }

    /// The server's recent output, at most 400 lines.
    public func console() -> [String] { locked { consoleLines } }

    private func print(_ line: String) {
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

    func installation(_ build: AudioBuild) -> String {
        ModelPaths.join(root, "runtime", build.folder, AudioRuntimes.server)
    }

    public var runtimeInstalled: Bool {
        guard let b = AudioRuntimes.current else { return false }
        return FileManager.default.fileExists(atPath: installation(b))
    }

    func runtime(_ build: AudioBuild, _ progress: @escaping @Sendable (String) -> Void) async throws -> String {
        let exe = installation(build)
        if FileManager.default.fileExists(atPath: exe) { return exe }
        // An update whose folder went missing falls back to the pinned build (updates.md 5.1).
        AudioRuntimes.active = AudioRuntimes.version
        guard let pinned = AudioRuntimes.pinned else {
            throw NewsroomError.notSupported("audio.cpp has no build for macOS \(Machine.arch).")
        }
        return try await AudioRuntimes.install(root, pinned, pinned.url) { done, total in
            progress(done < 0
                ? "Unpacking audio.cpp"
                : "Downloading audio.cpp · \(done * 100 / max(1, total))% of \(ModelFormat.n0(total / 1_000_000)) MB")
        }
    }

    /// Starts the server with this speech model, downloading audio.cpp the first time.
    public func ready(_ model: String, progress: @escaping @Sendable (String) -> Void) async throws {
        let signature = model + "|" + AudioRuntimes.active
        let current: Bool = locked { server?.isRunning == true && loaded == signature }
        if current { return }
        stop()
        guard let build = AudioRuntimes.current else {
            throw NewsroomError.notSupported("audio.cpp has no build for macOS \(Machine.arch).")
        }
        guard let header = Gguf.read(model), header.isSpeech else {
            throw NewsroomError.invalidOperation("This file is not a speech model audio.cpp can run.")
        }
        enter(.loading, model)
        do {
            try await launch(build, model, header.family, progress)
        } catch {
            stop()
            enter(.idle)
            throw error
        }
    }

    private func launch(_ build: AudioBuild, _ model: String, _ family: String, _ progress: @escaping @Sendable (String) -> Void) async throws {
        let exe = try await runtime(build, progress)
        let port = try Models.freePort()
        locked { consoleLines = [] }
        let holder = ModelLocked<LlamaProcess?>(nil)
        let process: LlamaProcess
        do {
            process = try LlamaProcess(exe, AudioRuntimes.args(build, port, model, family), directory: ModelPaths.directory(exe),
                                       line: { [weak self] line, _ in self?.print(line) },
                                       exit: { [weak self] in
                                           guard let self else { return }
                                           let idle: Bool = self.locked { self.server != nil && self.server === holder.get() && self.stateValue == .ready }
                                           if idle { self.enter(.idle) }
                                       })
        } catch {
            throw NewsroomError.io("Could not start audio.cpp.")
        }
        holder.set(process)
        let endpoint = "http://127.0.0.1:\(port)"
        locked {
            server = process
            self.endpoint = endpoint
        }
        progress("Loading " + Speech.name(model))
        let deadline = Date().addingTimeInterval(300)
        while process.isRunning {
            try Task.checkCancellation()
            if Date() >= deadline { throw NewsroomError.timeout("The speech model did not load within five minutes.") }
            let health: (ModelResponse, [UInt8])? = if let url = URL(string: endpoint + "/health") {
                try? await ModelTransfer.fetch(Hearing.request(url))
            } else {
                nil
            }
            if let health, health.0.success {
                locked { loaded = model + "|" + AudioRuntimes.active }
                enter(.ready, model)
                return
            }
            try Task.checkCancellation()
            try await Task.sleep(nanoseconds: 300_000_000)
        }
        await process.waitForExit()
        let reason = console().last { DotnetText.containsIgnoreCase($0, "error") }
        throw NewsroomError.io("audio.cpp exited (\(process.exitCode)). " + (reason ?? "Check the speech model and available memory."))
    }

    /// A loopback request without a key (the server listens on 127.0.0.1 only).
    static func request(_ url: URL, method: String = "GET", body: [UInt8]? = nil, type: String = "") -> (URLRequest, URLSessionConfiguration, Bool) {
        var setup = ModelTransfer.local(url, method: method, key: "")
        setup.0.setValue(nil, forHTTPHeaderField: "Authorization")
        if let body {
            setup.0.httpBody = Data(body)
            setup.0.setValue(type, forHTTPHeaderField: "Content-Type")
        }
        return setup
    }

    /// Writes out one 16 kHz mono WAV piece.
    public func transcribe(_ wav: [UInt8]) async throws -> String {
        if state != .ready { throw NewsroomError.invalidOperation("The speech model is not loaded.") }
        let endpoint = locked { self.endpoint }
        guard let url = URL(string: endpoint + "/v1/audio/transcriptions") else {
            throw NewsroomError.invalidOperation("The speech model is not loaded.")
        }
        let boundary = DotnetText.guidD()
        var body: [UInt8] = []
        func add(_ s: String) { body += Array(s.utf8) }
        add("--\(boundary)\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Disposition: form-data; name=model\r\n\r\nspeech\r\n")
        add("--\(boundary)\r\nContent-Type: audio/wav\r\nContent-Disposition: form-data; name=file; filename=piece.wav; filename*=utf-8''piece.wav\r\n\r\n")
        body += wav
        add("\r\n--\(boundary)--\r\n")
        let (response, reply) = try await ModelTransfer.fetch(Hearing.request(url, method: "POST", body: body,
                                                                               type: "multipart/form-data; boundary=\"\(boundary)\""))
        let text = String(decoding: reply, as: UTF8.self)
        if !response.success { throw NewsroomError.io("Transcription failed: " + text) }
        let said = (try? DotnetJSON.parse(bytes: reply))?["text"]
        return DotnetText.trim(said.map { $0.isNull ? "" : $0.text } ?? "")
    }

    /// Stops the server (and waits up to five seconds for it to end).
    public func stop() {
        let process: LlamaProcess? = locked {
            let p = server
            server = nil
            loaded = ""
            return p
        }
        process?.terminate(wait: 5)
        if state != .idle { enter(.idle) }
    }

    public func dispose() { stop() }

    deinit {
        server?.terminate(wait: 0)
    }
}
