// Every visible word comes from shared/strings/en.json. macOS wording wins where a key has a
// `.macos` (or `.mac`) variant; otherwise the plain key; otherwise the `.windows` text (spec/ui.md §14.14);
// otherwise the wording in PendingStrings.swift, kept until en.json carries those keys.
import Foundation

public final class Strings: @unchecked Sendable {
    public static let shared = Strings()

    public private(set) var table: [String: String] = [:]

    public init(table: [String: String]? = nil) {
        if let table {
            self.table = table
        } else if let data = SharedFiles.data("strings/en.json") {
            self.table = Strings.parse(data)
        }
    }

    public static func parse(_ data: Data) -> [String: String] {
        guard let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return [:] }
        var out: [String: String] = [:]
        for (k, v) in obj {
            if let s = v as? String { out[k] = s }
        }
        return out
    }

    /// The raw text for a key on macOS, or nil when the key is missing.
    public func raw(_ key: String) -> String? {
        table[key + ".macos"] ?? table[key + ".mac"] ?? table[key] ?? table[key + ".windows"] ?? Strings.pending[key]
    }

    public func has(_ key: String) -> Bool { raw(key) != nil }

    /// Text with `{name}` placeholders filled. A missing key shows as the key itself.
    public func text(_ key: String, _ args: [String: Any] = [:]) -> String {
        Strings.fill(raw(key) ?? key, args)
    }

    public static func fill(_ template: String, _ args: [String: Any]) -> String {
        if args.isEmpty || !template.contains("{") { return template }
        var out = ""
        var i = template.startIndex
        while i < template.endIndex {
            let c = template[i]
            if c == "{", let close = template[i...].firstIndex(of: "}") {
                let name = String(template[template.index(after: i)..<close])
                if let v = args[name] {
                    out += "\(v)"
                    i = template.index(after: close)
                    continue
                }
            }
            out.append(c)
            i = template.index(after: i)
        }
        return out
    }
}

/// Shorthand used everywhere in the interface: `str("desk.banner.title")`.
public func str(_ key: String, _ args: [String: Any] = [:]) -> String {
    Strings.shared.text(key, args)
}

/// `.one` when n is exactly 1, otherwise `.other`; `{n}` is filled with N0 grouping.
public func plural(_ key: String, _ n: Int, _ args: [String: Any] = [:]) -> String {
    var a = args
    if a["n"] == nil { a["n"] = Fmt.n0(n) }
    return str(key + (n == 1 ? ".one" : ".other"), a)
}
