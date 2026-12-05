// Finds and loads the files in shared/ (tokens, strings, art) at run time.
// Plain Swift: builds on Linux too, so it is compiled and checked off a Mac.
import Foundation

public enum SharedFiles {
    /// The shared folder: $REDSTRING_SHARED, the app bundle's Resources/shared, or a `shared`
    /// folder found walking up from the executable or the working directory (development).
    public static let root: URL? = locate()

    static func locate() -> URL? {
        let fm = FileManager.default
        func ok(_ u: URL) -> Bool { fm.fileExists(atPath: u.appendingPathComponent("strings/en.json").path) }
        if let env = ProcessInfo.processInfo.environment["REDSTRING_SHARED"], !env.isEmpty {
            let u = URL(fileURLWithPath: env)
            if ok(u) { return u }
        }
        if let res = Bundle.main.resourceURL {
            let u = res.appendingPathComponent("shared")
            if ok(u) { return u }
        }
        var starts: [URL] = [URL(fileURLWithPath: fm.currentDirectoryPath)]
        if let exe = Bundle.main.executableURL { starts.append(exe.deletingLastPathComponent()) }
        starts.append(URL(fileURLWithPath: CommandLine.arguments.first ?? ".").deletingLastPathComponent())
        for start in starts {
            var dir = start.standardizedFileURL
            for _ in 0..<10 {
                let u = dir.appendingPathComponent("shared")
                if ok(u) { return u }
                let up = dir.deletingLastPathComponent()
                if up.path == dir.path { break }
                dir = up
            }
        }
        return nil
    }

    public static func url(_ relative: String) -> URL? {
        root?.appendingPathComponent(relative)
    }

    public static func data(_ relative: String) -> Data? {
        guard let u = url(relative) else { return nil }
        return try? Data(contentsOf: u)
    }

    /// Bundled app resources (fonts, art): the bundle's Resources, else macos/Resources in the repo.
    public static func resource(_ relative: String) -> URL? {
        let fm = FileManager.default
        if let res = Bundle.main.resourceURL {
            let u = res.appendingPathComponent(relative)
            if fm.fileExists(atPath: u.path) { return u }
        }
        if let shared = root {
            let u = shared.deletingLastPathComponent().appendingPathComponent("macos/Resources").appendingPathComponent(relative)
            if fm.fileExists(atPath: u.path) { return u }
        }
        return nil
    }
}
