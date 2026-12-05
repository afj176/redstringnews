// The files copied from ../shared by sync-shared.sh: design tokens, strings, prompts, ontology, patterns, breakers,
// fixtures and the schema, bundled as the `Shared` resource folder of NewsroomKit.
import Foundation

public enum Shared {
    /// The bundled `Shared` folder.
    public static var folder: URL? {
        Bundle.module.resourceURL?.appendingPathComponent("Shared", isDirectory: true)
    }

    /// The URL of a shared file, e.g. `strings/en.json` or `fixtures/checks/wire.json`.
    public static func url(_ path: String) -> URL? {
        guard let f = folder else { return nil }
        let u = f.appendingPathComponent(path)
        return FileManager.default.fileExists(atPath: u.path) ? u : nil
    }

    /// The bytes of a shared file. Throws `io` when it is missing.
    public static func data(_ path: String) throws -> [UInt8] {
        guard let u = url(path) else { throw NewsroomError.io("The shared file \(path) is missing from the app.") }
        return [UInt8](try Data(contentsOf: u))
    }

    /// A shared text file (UTF-8, BOM removed).
    public static func text(_ path: String) throws -> String {
        Backup.decodeText(try data(path))
    }

    /// A shared JSON file.
    public static func json(_ path: String) throws -> JSONValue {
        try DotnetJSON.parse(try text(path))
    }

    /// The UI strings (`strings/en.json`), flat key → text.
    public static func strings() throws -> [String: String] {
        var out: [String: String] = [:]
        for m in try json("strings/en.json").members ?? [] {
            if let s = m.value.string { out[m.key] = s }
        }
        return out
    }

    /// A string for this platform: `key.macos` (or `key.linux` off a Mac) when it exists,
    /// otherwise `key`.
    public static func string(_ strings: [String: String], _ key: String) -> String? {
        #if os(macOS)
        let platform = key + ".macos"
        #else
        let platform = key + ".linux"
        #endif
        return strings[platform] ?? strings[key]
    }

    /// A prompt from `prompts/`.
    public static func prompt(_ name: String) throws -> String { try text("prompts/" + name) }

    /// The schema text (`schema/desk.sql`).
    public static func schema() throws -> String { try text("schema/desk.sql") }
}
