// Pinned llama.cpp builds (windows/Newsroom/Runtimes.cs, models.md 1.2-1.3). macOS uses the
// b12716 macOS builds: arm64 with Metal (folder b12716-metal) and x64 on the CPU for Intel
// Macs. Sizes and digests were read from the GitHub release and the asset URLs checked.
import Foundation

public struct Package: Sendable, Equatable {
    public let name: String
    public let bytes: Int64
    public let sha: String

    public init(_ name: String, _ bytes: Int64, _ sha: String) {
        self.name = name
        self.bytes = bytes
        self.sha = sha
    }
}

/// Pinned llama.cpp builds by processor, backend and toolkit.
public enum Runtimes {
    public static let build = "b12716"
    public static let server = "llama-server"

    static let all: [String: [Package]] = [
        "arm64|metal|": [
            Package("llama-b12716-bin-macos-arm64.tar.gz", 16_821_800, "c25f6ade0246a9e11c7b888ac7dab79b8b1e6732e44993473342003a648a96f4"),
        ],
        "x64|cpu|": [
            Package("llama-b12716-bin-macos-x64.tar.gz", 12_550_156, "289fcb7520696b82821dd031bf5bdfe171b26375a1f9dba2bd97cdb803137a74"),
        ],
    ]

    static func key(_ backend: String, _ toolkit: String) -> String { Machine.arch + "|" + backend + "|" + toolkit }

    public static func exists(_ backend: String, _ toolkit: String) -> Bool { all[key(backend, toolkit)] != nil }

    /// The packages for this machine, in install order.
    public static func forMachine(_ m: Machine) throws -> [Package] {
        guard let found = all[key(m.backend, m.toolkit)] else {
            throw NewsroomError.notSupported("llama.cpp has no build for macOS \(Machine.arch).")
        }
        return found
    }

    private static let activeValue = ModelLocked(build)

    /// The build in use: the pinned one, or an update the user installed (updates.md 5.1).
    public static var active: String {
        get { activeValue.get() }
        set { activeValue.set(newValue) }
    }

    /// Folder for this machine's runtime of the active build. Older CUDA toolkits get their own.
    public static func folder(_ m: Machine) -> String { folder(m, active) }

    public static func folder(_ m: Machine, _ build: String) -> String {
        "\(build)-\(m.backend)" + (m.toolkit == "" || m.toolkit == "13.5" ? "" : "-" + m.toolkit)
    }

    /// The pinned packages for this machine, as downloads.
    public static func pinned(_ m: Machine) throws -> [Asset] {
        try forMachine(m).map {
            Asset($0.name, "https://github.com/ggml-org/llama.cpp/releases/download/\(build)/\($0.name)", $0.bytes, $0.sha)
        }
    }

    /// Downloads a build's packages and unpacks them into runtime/{folder(build)} (models.md 1.4).
    /// Archives sit at a stable path so an interrupted download resumes. Progress is (done, total);
    /// done is -1 while unpacking. Returns the server's path.
    public static func install(_ root: String, _ build: String, _ packages: [Asset],
                               _ progress: @escaping @Sendable (Int64, Int64) -> Void) async throws -> String {
        let fm = FileManager.default
        let machine = Machine.current
        let dir = ModelPaths.join(root, "runtime", folder(machine, build))
        let exe = ModelPaths.join(dir, server)
        if fm.fileExists(atPath: exe) { return exe }
        let total = packages.reduce(0) { $0 + $1.bytes }
        let archives = packages.map { ModelPaths.join(root, "runtime", "downloads", $0.name) }
        var finished: Int64 = 0
        for (i, p) in packages.enumerated() {
            let before = finished
            if !fm.fileExists(atPath: archives[i]) {
                try await Models.download(p.url, archives[i], p.sha, p.bytes, { done in progress(before + done, total) })
            }
            finished += p.bytes
        }
        progress(-1, total)
        let stage = dir + "-" + DotnetText.guidD()
        try fm.createDirectory(atPath: stage, withIntermediateDirectories: true)
        do {
            defer { try? fm.removeItem(atPath: stage) }
            let first = ModelPaths.join(stage, "package")
            try await Models.unpack(archives[0], first)
            let servers = Models.files(under: first).filter { ModelPaths.fileName($0) == server }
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
}
