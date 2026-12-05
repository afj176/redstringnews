// Live modes of the check runner that use the models code (shared/spec/checks.md section 4:
// `--machine`, `--embedding`, `--trial`, `--advisor`, `--media`), with Windows' arguments and
// output lines (windows/Checks/Program.cs).
import Foundation
import NewsroomKit

/// The live flags handled here.
let modelFlags: Set<String> = ["--machine", "--embedding", "--trial", "--advisor", "--media"]

func say(_ line: String) {
    FileHandle.standardOutput.write(Data((line + "\n").utf8))
}

/// The value after a flag (`args[Array.IndexOf(args, name) + 1]`).
func argument(_ name: String) throws -> String {
    let args = CommandLine.arguments
    guard let at = args.firstIndex(of: name), at + 1 < args.count else {
        throw NewsroomError.argument("Index was outside the bounds of the array.")
    }
    return args[at + 1]
}

func asked(_ flag: String) -> Bool { CommandLine.arguments.contains(flag) }

/// `{x:0.0}` with a `.` decimal separator.
func oneDecimal(_ x: Double) -> String {
    let quarter = x * 4
    if quarter == quarter.rounded() && abs(quarter.truncatingRemainder(dividingBy: 2)) == 1 {
        return String(format: "%.1f", (x * 10).rounded(.toNearestOrAwayFromZero) / 10)
    }
    return String(format: "%.1f", x)
}

func trialLine(_ r: Trial.Result) -> String {
    "TRIAL \(r.model): \(r.found)/\(r.total) found, \(r.invented) invented of \(r.facts), \(r.exactPercent)% exact, \(oneDecimal(r.seconds))s"
}

enum ModelsLive {
    /// `--machine`: what the hardware detection found.
    static func machine() async throws {
        let m = Machine.current
        say("\(Machine.arch) \(m.backend) \(m.api) \(m.toolkit) · \(m.ram >> 20) MB RAM")
        for g in m.gpus { say("use \(g.name) · \(g.memory >> 20) MB · integrated \(g.integrated ? "True" : "False")") }
        for g in m.unused { say("skip \(g.name) · \(g.memory >> 20) MB · integrated \(g.integrated ? "True" : "False")") }
        say(try Runtimes.forMachine(m).map(\.name).joined(separator: ", "))
        let cpu = Devices.cpu()
        say("cpu \(cpu.name) | \(cpu.performance)P+\(cpu.efficient)E \(cpu.threads)T | L3 \(cpu.cache >> 20) MB | \(cpu.features.joined(separator: " ")) | RAM \(Devices.installedRam >> 30) GB")
        let sensors = Sensors()
        try await Task.sleep(nanoseconds: 1_500_000_000)
        let reading = sensors.read()
        say("cpu \(reading.cpu.map(oneDecimal) ?? "")% ram \(reading.ramUsed >> 20)/\(reading.ramTotal >> 20) MB")
        for a in Devices.adapters() {
            let live = reading.adapters[a.luid].map { $0.description } ?? ""
            say("\(a.kind.rawValue) \(a.name) | luid \(String(UInt64(bitPattern: a.luid), radix: 16)) | \(a.dedicated >> 20) MB own \(a.shared >> 20) MB shared | integrated \(a.integrated ? "True" : "False") | driver \(a.driver) | \(live)")
        }
        for (name, cards) in reading.nvidia { say("nvml \(name) \(cards.map(\.description).joined(separator: " "))") }
        sensors.dispose()
    }

    /// `--embedding`: a verified Hub download and a search by meaning.
    static func embedding(_ desk: Desk, _ root: String) async throws -> Bool {
        let repo = "ggml-org/bge-small-en-v1.5-Q8_0-GGUF"
        let library = Models(root)
        guard let weight = try await Models.files(repo).weights.first else {
            throw NewsroomError.invalidOperation("Sequence contains no elements")
        }
        let path = try await library.install(repo, weight, progress: { _ in })
        try desk.set("embedding", path)
        let matches = try await Semantic.search(desk, "bridge inspection", progress: { say($0) })
        (desk.embedder as? LlamaEmbedder)?.dispose()
        return matches.contains { $0.title.contains("Rivergate") }
    }

    /// `--trial <model.gguf> --runtime-root <dir>`.
    static func trial() async throws {
        let models = Models(try argument("--runtime-root"))
        defer { models.dispose() }
        models.context = 8192
        let model = try argument("--trial")
        try await models.ready(model, progress: { say($0) })
        say(trialLine(try await Trial.run(models, model)))
    }

    /// `--advisor [--install <quick|balanced|best> --runtime-root <dir>]`.
    static func advisor() async throws {
        let pc = Machine.current
        let picks = Advisor.pick(pc.gpuMemory, pc.ram, gpu: pc.backend != "cpu" && (!pc.sharedMemory || pc.backend == "metal"))
        for tier in Advisor.pickOrder {
            guard let family = picks[tier] else { continue }
            let found = try await Advisor.resolve(family)
            say("\(tier): \(family.name) -> " + (found.map { "\($0.repo) / \($0.weight.name) \($0.weight.bytes >> 20) MB" } ?? "none"))
            guard asked("--install"), try argument("--install") == tier, let pick = found else { continue }
            let models = Models(try argument("--runtime-root"))
            defer { models.dispose() }
            models.context = 8192
            let shown = ShownAt()
            let file = try await models.install(pick.repo, pick.weight) { p in
                if shown.due(15) { say("  \(p.done >> 20) / \(p.total >> 20) MB") }
            }
            say("installed " + file)
            try await models.ready(file, progress: { say($0) })
            say(trialLine(try await Trial.run(models, file)))
        }
    }

    /// `--media <model.gguf> <mmproj.gguf> <file> [<file> …]`.
    static func media(_ root: String, _ check: (Bool, String) throws -> Void) async throws {
        let args = CommandLine.arguments
        guard let at = args.firstIndex(of: "--media"), at + 2 < args.count else {
            throw NewsroomError.argument("Index was outside the bounds of the array.")
        }
        let models = Models(root)
        defer { models.dispose() }
        models.projector = args[at + 2]
        try await models.ready(args[at + 1], progress: { _ in })
        for file in args[(at + 3)...] {
            let bytes = [UInt8](try Data(contentsOf: URL(fileURLWithPath: file)))
            let result = try await models.describe(file.hasSuffix(".wav") ? "audio/wav" : "image/png", bytes)
            try check(!DotnetText.isBlank(result), "Local media inference · " + (file as NSString).lastPathComponent)
            say(result)
        }
    }
}

/// "At most once every n seconds" (`Environment.TickCount64 - shown < 15000`).
final class ShownAt: @unchecked Sendable {
    private let lock = NSLock()
    private var last: UInt64 = 0

    func due(_ seconds: UInt64) -> Bool {
        let now = DispatchTime.now().uptimeNanoseconds / 1_000_000
        lock.lock()
        defer { lock.unlock() }
        if now - last < seconds * 1000 { return false }
        last = now
        return true
    }
}
