// File encryption for the newsroom's own data (windows/Newsroom/Protection.cs, data.md 16):
// the memory, pictures and kept copies. Changes happen at start, before the database opens,
// with the same markers, covered paths, order and messages as Windows.
//
// macOS design (shared/spec/decisions.md, "macOS"): each covered file and folder gets the
// data-protection class `completeUntilFirstUserAuthentication` (`FileProtectionType`), so its
// contents are encrypted with a per-file key wrapped by a class key that the system keeps for
// this Mac account and unlocks at its first login after start-up. Like EFS it is transparent
// to the app, per file, and a folder's class is inherited by files made in it. Turning it off
// sets the class back to `none`. `Encrypted` reads the class of `desk.sqlite3`.
import Foundation

public enum Protection {
    static let encrypt = "encrypt.pending", decrypt = "decrypt.pending"
    static let folders = ["media", "snapshots"]

    static func path(_ root: String, _ name: String) -> String { (root as NSString).appendingPathComponent(name) }

    /// `desk.sqlite3` exists and is encrypted.
    public static func encrypted(_ root: String) -> Bool {
        let db = path(root, "desk.sqlite3")
        guard FileManager.default.fileExists(atPath: db) else { return false }
        #if os(macOS)
        let attributes = (try? FileManager.default.attributesOfItem(atPath: db)) ?? [:]
        if let p = attributes[.protectionKey] as? FileProtectionType { return p != .none }
        if let raw = attributes[.protectionKey] as? String { return raw != FileProtectionType.none.rawValue }
        return false
        #else
        return false
        #endif
    }

    /// `encrypt`, `decrypt` or "".
    public static func pending(_ root: String) -> String {
        let fm = FileManager.default
        if fm.fileExists(atPath: path(root, encrypt)) { return "encrypt" }
        if fm.fileExists(atPath: path(root, decrypt)) { return "decrypt" }
        return ""
    }

    /// Asks for encryption to be turned on or off at the next start.
    public static func request(_ root: String, _ on: Bool) throws {
        try? FileManager.default.removeItem(atPath: path(root, on ? decrypt : encrypt))
        try Clock.isoNow().write(toFile: path(root, on ? encrypt : decrypt), atomically: false, encoding: .utf8)
    }

    public static func cancel(_ root: String) {
        try? FileManager.default.removeItem(atPath: path(root, encrypt))
        try? FileManager.default.removeItem(atPath: path(root, decrypt))
    }

    /// The covered paths in the order they are changed (data.md 16.3): the root; the database
    /// files; root `*.json`, then root `*.txt`; then each of `media`, `snapshots` and every
    /// `before-restore-*` folder: the folder, all its subfolders, all its files.
    public static func covered(_ root: String) -> [String] {
        let fm = FileManager.default
        var out = [root]
        let names = ((try? fm.contentsOfDirectory(atPath: root)) ?? []).sorted { DotnetText.ordinalLess($0, $1) }
        func isFile(_ p: String) -> Bool {
            var d: ObjCBool = false
            return fm.fileExists(atPath: p, isDirectory: &d) && !d.boolValue
        }
        func isFolder(_ p: String) -> Bool {
            var d: ObjCBool = false
            return fm.fileExists(atPath: p, isDirectory: &d) && d.boolValue
        }
        out += names.filter { $0.hasPrefix("desk.sqlite3") }.map { path(root, $0) }.filter(isFile)
        out += names.filter { DotnetText.endsWithOrdinal(DotnetText.lowerInvariant($0), ".json") }.map { path(root, $0) }.filter(isFile)
        out += names.filter { DotnetText.endsWithOrdinal(DotnetText.lowerInvariant($0), ".txt") }.map { path(root, $0) }.filter(isFile)
        let restores = names.filter { $0.hasPrefix("before-restore-") }.map { path(root, $0) }.filter(isFolder)
        for d in folders.map({ path(root, $0) }) + restores where isFolder(d) {
            out.append(d)
            var subfolders: [String] = []
            var files: [String] = []
            if let walker = fm.enumerator(atPath: d) {
                while let rel = walker.nextObject() as? String {
                    let full = (d as NSString).appendingPathComponent(rel)
                    if isFolder(full) { subfolders.append(full) } else { files.append(full) }
                }
            }
            out += subfolders + files
        }
        return out
    }

    /// Applies a pending change. Returns a sentence for the editor, or "" when nothing was
    /// pending. The startup notice is a warning when the text contains `could not`.
    @discardableResult
    public static func applyPending(_ root: String) -> String {
        let mode = pending(root)
        if mode.isEmpty { return "" }
        cancel(root)
        let on = mode == "encrypt"
        var done = 0
        do {
            for p in covered(root) {
                try apply(p, on)
                done += 1
            }
            return on
                ? "The newsroom's files are encrypted for this \(accountName) account (\(done) files and folders)."
                : "Encryption is off for the newsroom's files (\(done) files and folders)."
        } catch {
            return on
                ? "\(systemName) could not encrypt the newsroom's files: \(errorMessage(error)) \(requirement)"
                : "\(systemName) could not turn encryption off: \(errorMessage(error))"
        }
    }

    static var systemName: String {
        #if os(macOS)
        return "macOS"
        #else
        return "This system"
        #endif
    }

    static var accountName: String {
        #if os(macOS)
        return "Mac"
        #else
        return "computer"
        #endif
    }

    static var requirement: String {
        #if os(macOS)
        return "File encryption needs a Mac with Apple silicon or the Apple T2 chip. FileVault protects the whole drive instead."
        #else
        return "File encryption is not available in this build."
        #endif
    }

    static func apply(_ path: String, _ on: Bool) throws {
        #if os(macOS)
        try FileManager.default.setAttributes([.protectionKey: on ? FileProtectionType.completeUntilFirstUserAuthentication : FileProtectionType.none], ofItemAtPath: path)
        #else
        throw NewsroomError.notSupported("Data protection is only available on macOS.")
        #endif
    }
}
