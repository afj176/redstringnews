// checks.md 3f: finding the models already on a computer, and the speech route, offline.
// windows/Checks/Program.cs `StoreChecks()` and `GgufBytes`.
import Foundation
import NewsroomKit

/// A GGUF v3 header with these keys and no tensors (checks.md 3f).
func ggufBytes(_ kv: [JSONValue]) -> [UInt8] {
    var out: [UInt8] = []
    func u32(_ v: UInt32) { for i in 0..<4 { out.append(UInt8((v >> (8 * UInt32(i))) & 0xFF)) } }
    func u64(_ v: UInt64) { for i in 0..<8 { out.append(UInt8((v >> (8 * UInt64(i))) & 0xFF)) } }
    func str(_ s: String) {
        let b = Array(s.utf8)
        u64(UInt64(b.count))
        out += b
    }
    out += Array("GGUF".utf8)
    u32(3)
    u64(0)
    u64(UInt64(kv.count))
    for pair in kv {
        str(pair[0]?.string ?? "")
        if let s = pair[1]?.string {
            u32(8)
            str(s)
        } else {
            u32(4)
            u32(UInt32(truncatingIfNeeded: pair[1]?.int ?? 0))
        }
    }
    return out
}

func storeChecks() throws {
    let fixture = try Shared.json("fixtures/checks/stores.json")
    let fm = FileManager.default
    let tmp = Stores.norm(tempPath("rsn-stores-" + DotnetText.guidN()))
    let slash = tmp.replacingOccurrences(of: "\\", with: "/")
    func at(_ rel: String) -> String { tmp + "/" + rel }
    func rel(_ path: String) -> String {
        let p = path.replacingOccurrences(of: "\\", with: "/")
        return p.hasPrefix(slash + "/") ? String(p.dropFirst(slash.count + 1)) : p
    }
    func fill(_ text: String) -> String { text.replacingOccurrences(of: "{tmp}", with: slash) }
    defer { try? fm.removeItem(atPath: tmp) }

    guard let stampParsed = Clock.parse(fixture["stamp"]?.string ?? ""), let stamp = stampParsed.date(assume: TimeZone(identifier: "UTC")!) else {
        throw CheckFailed(name: "Setup: the stores fixture has no stamp")
    }
    try fm.createDirectory(atPath: tmp, withIntermediateDirectories: true)
    let items = fixture["files"]?.array ?? []
    for item in items {
        if let dir = item["dir"]?.string {
            try fm.createDirectory(atPath: at(dir), withIntermediateDirectories: true)
            continue
        }
        let path = at(item["path"]?.string ?? "")
        try fm.createDirectory(atPath: (path as NSString).deletingLastPathComponent, withIntermediateDirectories: true)
        if let kv = item["gguf"]?.array {
            try Data(ggufBytes(kv)).write(to: URL(fileURLWithPath: path))
        } else {
            try Data(fill(item["text"]?.string ?? "").utf8).write(to: URL(fileURLWithPath: path))
        }
    }
    // Every file, then every folder (deepest first), then the folder itself get the fixture's stamp.
    var files: [String] = [], folders: [String] = []
    if let walk = fm.enumerator(atPath: tmp) {
        while let relative = walk.nextObject() as? String {
            let path = tmp + "/" + relative
            var directory: ObjCBool = false
            if fm.fileExists(atPath: path, isDirectory: &directory), directory.boolValue { folders.append(path) } else { files.append(path) }
        }
    }
    for f in files { try fm.setAttributes([.modificationDate: stamp], ofItemAtPath: f) }
    for d in folders.sorted(by: { $0.count > $1.count }) + [tmp] { try fm.setAttributes([.modificationDate: stamp], ofItemAtPath: d) }
    var env: [String: String] = [:]
    for m in fixture["env"]?.members ?? [] { env[m.key] = fill(m.value.string ?? "") }
    let home = at(fixture["home"]?.string ?? "")

    // 61.1
    let known = Stores.known(env: { env[$0] }, home: home, system: [])
    let library = at("rsn/models")
    let plan = Stores.plan(library, known, [], [at("added"), "  ", slash + "/hf/hub"], [])
    let hidden = Stores.plan(library, known, [], [], [slash + "/lmdl/"])
    func places(_ ps: [Place]) -> String {
        ps.map { "\($0.kind.rawValue) \(rel($0.path))" + ($0.why.hasPrefix("found in ") ? "" : " (\($0.why))") }.joined(separator: " | ")
    }
    try check(places(plan) == "Ollama home/.ollama/models (default) | LMStudio lmdl (LM Studio settings) | HuggingFace hf/hub (HF_HOME) | Unsloth home/.unsloth/studio/exports (Unsloth Studio) | Library rsn/models (Red String downloads) | Folder added (added)"
              && places(hidden) == "Ollama home/.ollama/models (default) | HuggingFace hf/hub (HF_HOME) | Unsloth home/.unsloth/studio/exports (Unsloth Studio) | Library rsn/models (Red String downloads)"
              && plan.map(\.name).joined(separator: ",").hasPrefix("Ollama,LM Studio,Hugging Face,Unsloth,Red String,")
              && plan.map(\.auto) == [true, true, true, true, true, false],
              "Model stores are read where each app keeps them")

    // 61.2
    var dirs: [String: Int64] = [:]
    let ollama = Stores.ollama(at("home/.ollama/models"), &dirs)
    func blob(_ c: Character) -> String { "home/.ollama/models/blobs/sha256-" + String(repeating: c, count: 64) }
    try check(ollama.map { DotnetText.trimEnd("\($0.title) \(rel($0.path)) [\($0.publisher)] \($0.projectors.map(rel).joined(separator: ","))") }
                .joined(separator: " | ")
                == "gemma:4b \(blob("0")) [] | llava:7b \(blob("a")) [] \(blob("b")) | localhost:11434/team/qwen:8b \(blob("e")) [team]"
              && dirs.count == 14
              && ollama.allSatisfy { $0.kind == .ollama },
              "Ollama names come from its manifests and point at the weights")

    // 61.3
    let speech = Gguf.read(at("hf/hub/models--audio-cpp--audio.cpp-gguf/snapshots/680/Parakeet-TDT-0.6B-v3-GGUF/parakeet-tdt-0.6b-v3-q8_0.gguf"))
    let voice = Gguf.read(at("hf/hub/models--audio-cpp--audio.cpp-gguf/snapshots/680/Kokoro-GGUF/kokoro-82m-q8_0.gguf"))
    let chat = Gguf.read(at("single/picked-Q5_K_M.gguf"))
    try check(speech.map { $0.isAudio && $0.isSpeech && $0.family == "parakeet_tdt" && !$0.isEmbedding } == true
              && voice.map { $0.isAudio && !$0.isSpeech && $0.family == "kokoro_tts" } == true
              && chat.map { !$0.isAudio && !$0.isSpeech && $0.family == "" && $0.hasChatTemplate && $0.contextLength == 4096 } == true
              && Speech.families.count == 41
              && Speech.rank(["x/zeta.gguf", "y/moonshine-streaming-tiny-q8_0.gguf", "w/Alpha.gguf", "z/parakeet-tdt-0.6b-v3-q8_0.gguf"]).joined(separator: " ")
                == "z/parakeet-tdt-0.6b-v3-q8_0.gguf y/moonshine-streaming-tiny-q8_0.gguf w/Alpha.gguf x/zeta.gguf"
              && Speech.name("/m/QWEN3-ASR-1.7B-Q8_0.gguf") == "Qwen3-ASR 1.7B",
              "Speech models are told apart by their header")

    // 61.4
    let cache = at("rsn/models-found.json")
    let finder = ModelFinder(cache)
    finder.load()
    let imports = [at("single/picked-Q5_K_M.gguf"), at("nothing.gguf"), slash + "/lmdl/lmstudio-community/gemma-3-4b-it-GGUF/gemma-3-4b-it-Q4_K_M.gguf"]
    let first = try finder.look(plan, imports, patient: [])
    func rows(_ ms: [LocalModel]) -> String {
        ms.map { "\($0.origin): \($0.title) [\($0.publisher)] \($0.quant) \($0.bytes) \($0.projectors.count)\($0.isSpeech ? " speech" : "")" }
            .joined(separator: " | ")
    }
    let firstRead = (finder.placesRead, finder.headersRead, finder.new.count)
    let reports = finder.reports.map { "\($0.state)/\($0.models)/\($0.new)" }.joined(separator: " ")
    let again = ModelFinder(cache)
    again.load()
    let remembered = again.remembered(plan, imports)
    let second = try again.look(plan, imports, patient: [])
    let secondRead = (again.placesRead, again.headersRead, again.new.count)
    let pickedKeys = items.first { $0["path"]?.string == "single/picked-Q5_K_M.gguf" }?["gguf"]?.array ?? []
    try Data(ggufBytes(pickedKeys)).write(to: URL(fileURLWithPath: at("added/notes/new-model-Q6_K.gguf")))
    let third = try again.look(plan, imports, patient: [])
    try check(rows(first) == "Ollama: gemma:4b []  164 0 | Ollama: llava:7b []  199 1 | Ollama: localhost:11434/team/qwen:8b [team]  162 0 | LM Studio: gemma-3-4b-it-Q4_K_M [lmstudio-community] Q4_K_M 164 1 | Hugging Face cache: parakeet-tdt-0.6b-v3-q8_0 [audio-cpp] Q8_0 130 0 speech | Hugging Face cache: Phi-4-Q4_K_M [bartowski] Q4_K_M 171 0 | Unsloth: Qwen3-4B-Q4_K_M [unsloth] Q4_K_M 162 0 | Unsloth: my_model.Q8_0 [] Q8_0 162 0 | Added folder: old-model-Q4_0 [] Q4_0 105 0 | Imported: picked-Q5_K_M [] Q5_K_M 166 0"
              && firstRead == (6, 12, 0)
              && reports == "ok/3/0 ok/1/0 ok/3/0 ok/1/0 ok/0/0 ok/1/0"
              && rows(remembered) == rows(first)
              && rows(second) == rows(first)
              && secondRead == (0, 0, 0)
              && (again.placesRead, again.headersRead) == (1, 1)
              && again.new.map(rel).joined(separator: ",") == "added/notes/new-model-Q6_K.gguf"
              && third.count == 11
              && third[8].title == "new-model-Q6_K"
              && Models.name(ollama[0].path) == "gemma:4b"
              && Models.projectorsFor(ollama[1].path).map(rel) == [blob("b")]
              && Models.speechModels().map(rel) == ["hf/hub/models--audio-cpp--audio.cpp-gguf/snapshots/680/Parakeet-TDT-0.6B-v3-GGUF/parakeet-tdt-0.6b-v3-q8_0.gguf"],
              "A second look only rereads what changed")

    // 61.5
    let swept = try Stores.sweep(at("drive"), Stores.sweepDepth)
    try check(swept.complete
              && swept.folders == 13
              && places(swept.places) == "LMStudio drive/backup/.lmstudio/models | HuggingFace drive/stuff/hub | Ollama drive/tools/store"
              && swept.suggestions.map { "\(rel($0.path)) \($0.files) \($0.bytes)" }.joined(separator: " | ") == "drive/a/b/c/d 1 162 | drive/Work/models 1 166"
              && places(Stores.plan(library, known, swept.places, [], []))
                == "Ollama home/.ollama/models (default) | Ollama drive/tools/store | LMStudio lmdl (LM Studio settings) | LMStudio drive/backup/.lmstudio/models | HuggingFace hf/hub (HF_HOME) | HuggingFace drive/stuff/hub | Unsloth home/.unsloth/studio/exports (Unsloth Studio) | Library rsn/models (Red String downloads)",
              "Drive sweeps find stores and skip system folders")

    // 61.6
    func route(_ r: (route: String, path: String)) -> String { r.path.isEmpty ? r.route : "\(r.route) \(r.path)" }
    let found = ["/m/moonshine-streaming-tiny-q8_0.gguf", "/m/parakeet-tdt-0.6b-v3-q8_0.gguf"]
    func build(_ os: String, _ arch: String, _ backend: String) -> String {
        guard let b = AudioRuntimes.pick(os, arch, backend) else { return "none" }
        return "\(b.asset) \(b.bytes) \(b.sha.prefix(8)) \(b.folder) \(b.backend)"
    }
    let routes = [
        route(Speech.choose("", found, runtimeAvailable: true, hearing: true)),
        route(Speech.choose("", found, runtimeAvailable: false, hearing: true)),
        route(Speech.choose("", [], runtimeAvailable: true, hearing: false)),
        route(Speech.choose("model", found, runtimeAvailable: true, hearing: true)),
        route(Speech.choose("model", found, runtimeAvailable: true, hearing: false)),
        route(Speech.choose("off", found, runtimeAvailable: true, hearing: true)),
        route(Speech.choose("/x/mine.gguf", found, runtimeAvailable: true, hearing: false)),
        route(Speech.choose("/x/mine.gguf", found, runtimeAvailable: false, hearing: true)),
    ].joined(separator: " | ")
    let pairs = [("best", Int64(12) << 30), ("best", (Int64(12) << 30) - 1), ("balanced", Int64(24) << 30), ("quick", Int64(0))]
        .map { Speech.pair($0.0, $0.1).name }.joined(separator: ", ")
    let parakeetParts = Speech.parakeet.weight.parts
    try check(routes == "audio.cpp /m/parakeet-tdt-0.6b-v3-q8_0.gguf | model | none | model | none | none | audio.cpp /x/mine.gguf | model"
              && pairs == "Qwen3-ASR 1.7B, Parakeet TDT 0.6B v3, Parakeet TDT 0.6B v3, Parakeet TDT 0.6B v3"
              && build("windows", "x64", "cpu") == "audio-v0.9.7-bin-windows-x64-cpu-portable.zip 38205663 d6eb194a audio-v0.9.7-cpu cpu"
              && build("windows", "x64", "cuda") == "audio-v0.9.7-bin-windows-x64-vulkan-portable.zip 55515226 8adbafdc audio-v0.9.7-vulkan vulkan"
              && build("windows", "x64", "vulkan") == build("windows", "x64", "cuda")
              && build("windows", "arm64", "cpu") == "none"
              && build("linux", "x64", "cpu") == "audio-v0.9.7-bin-ubuntu-x64-cpu-portable.tar.gz 73750946 32b0e038 audio-v0.9.7-cpu cpu"
              && build("linux", "x64", "cuda") == "audio-v0.9.7-bin-ubuntu-x64-vulkan-portable.tar.gz 87567326 31b238ae audio-v0.9.7-vulkan vulkan"
              && build("linux", "arm64", "vulkan") == "none"
              && build("macos", "arm64", "metal") == "audio-v0.9.7-bin-macos-arm64-metal.tar.gz 42090031 10a56675 audio-v0.9.7-metal metal"
              && build("macos", "x64", "cpu") == "audio-v0.9.7-bin-macos-x64-metal.tar.gz 44567786 0f9a802e audio-v0.9.7-metal cpu"
              && AudioRuntimes.pick("linux", "x64", "vulkan").map { AudioRuntimes.args($0, 8123, "/m/p.gguf", "parakeet_tdt").joined(separator: " ") }
                == "--host 127.0.0.1 --port 8123 --backend vulkan --no-ui --model /m/p.gguf --family parakeet_tdt --model-id speech --task asr --mode offline --max-loaded-models 1"
              && AudioRuntimes.pick("macos", "arm64", "metal")?.url == "https://github.com/0xShug0/audio.cpp/releases/download/v0.9.7/audio-v0.9.7-bin-macos-arm64-metal.tar.gz"
              && Speech.memory(915_735_472) == 1_144_669_340
              && parakeetParts.count == 1
              && parakeetParts[0].bytes == 915_735_472
              && parakeetParts[0].hash == "50d4acd0c99b71cd16a8521c3ffc14aa95fc7363b85df8e7cb5dae0c6c5c1b06"
              && Speech.parakeet.weight.revision == "680397a54fcb7164b8bbcbb6c124b15f225f0806",
              "Recordings go to audio.cpp when a speech model is there")
}
