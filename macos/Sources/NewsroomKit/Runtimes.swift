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

    /// Folder for this machine's runtime. Older CUDA toolkits get their own.
    public static func folder(_ m: Machine) -> String {
        "\(build)-\(m.backend)" + (m.toolkit == "" || m.toolkit == "13.5" ? "" : "-" + m.toolkit)
    }
}
