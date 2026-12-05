// Web addresses as .NET `Uri` normalises them (data.md 0.8). Stored URLs are UNIQUE keys,
// so a backup restored on another OS must find the same text.
import Foundation

/// An absolute http(s) address, parsed and normalised like .NET `Uri.AbsoluteUri`:
/// scheme and host lower case, default port removed, an empty path becomes `/`, dot-segments
/// resolved, unsafe characters percent-encoded (upper-case hex), existing escapes kept,
/// internationalised host names in punycode.
public struct WebAddress: Sendable, Equatable {
    public var scheme: String
    public var userInfo: String
    /// The host as stored: lower case, IDN labels in punycode (`Uri.Host` / `IdnHost`).
    public var host: String
    public var port: Int?
    public var path: String
    /// The query including its leading `?`, or "".
    public var query: String
    /// The fragment including its leading `#`, or "".
    public var fragment: String

    /// `Uri.AbsoluteUri`.
    public var absoluteUri: String {
        var s = scheme + "://"
        if !userInfo.isEmpty { s += userInfo + "@" }
        s += host
        if let port { s += ":\(port)" }
        return s + path + query + fragment
    }

    /// `Uri.IdnHost`.
    public var idnHost: String { host }

    /// The same address without its fragment (`new UriBuilder(uri) { Fragment = "" }.Uri`).
    public var withoutFragment: WebAddress {
        var c = self
        c.fragment = ""
        return c
    }

    /// Parses any absolute address of the forms `scheme://authority/path?query#fragment`.
    /// Returns nil when the text is not an absolute address.
    public static func parse(_ value: String) -> WebAddress? {
        let text = DotnetText.trim(value)
        guard let colon = text.firstIndex(of: ":") else { return nil }
        let scheme = String(text[..<colon]).lowercased()
        guard let first = scheme.unicodeScalars.first, first.isASCII, CharacterSet.letters.contains(first),
              scheme.unicodeScalars.allSatisfy({ $0.isASCII && (CharacterSet.alphanumerics.contains($0) || "+-.".unicodeScalars.contains($0)) })
        else { return nil }
        var rest = String(text[text.index(after: colon)...])
        let special = scheme == "http" || scheme == "https"
        if special { rest = rest.replacingOccurrences(of: "\\", with: "/") }
        guard rest.hasPrefix("//") else { return nil }
        rest.removeFirst(2)
        // Authority ends at the first of / ? #.
        let authorityEnd = rest.firstIndex(where: { $0 == "/" || $0 == "?" || $0 == "#" }) ?? rest.endIndex
        let authority = String(rest[..<authorityEnd])
        var tail = String(rest[authorityEnd...])
        var userInfo = ""
        var hostPort = authority
        if let at = authority.lastIndex(of: "@") {
            userInfo = String(authority[..<at])
            hostPort = String(authority[authority.index(after: at)...])
        }
        var hostText = hostPort
        var port: Int? = nil
        if hostPort.hasPrefix("[") {
            guard let close = hostPort.firstIndex(of: "]") else { return nil }
            hostText = String(hostPort[...close])
            let after = hostPort[hostPort.index(after: close)...]
            if after.hasPrefix(":") {
                let digits = after.dropFirst()
                if !digits.isEmpty {
                    guard let p = Int(digits), p <= 65535 else { return nil }
                    port = p
                }
            } else if !after.isEmpty {
                return nil
            }
        } else if let c = hostPort.lastIndex(of: ":") {
            hostText = String(hostPort[..<c])
            let digits = hostPort[hostPort.index(after: c)...]
            if !digits.isEmpty {
                guard digits.allSatisfy({ $0.isASCII && $0.isNumber }), let p = Int(digits), p <= 65535 else { return nil }
                port = p
            }
        }
        guard !hostText.isEmpty, let host = normaliseHost(hostText) else { return nil }
        if scheme == "http" && port == 80 { port = nil }
        if scheme == "https" && port == 443 { port = nil }
        if scheme == "ftp" && port == 21 { port = nil }
        var fragment = ""
        if let hash = tail.firstIndex(of: "#") {
            fragment = "#" + escape(String(tail[tail.index(after: hash)...]), keepHash: true)
            tail = String(tail[..<hash])
        }
        var query = ""
        if let q = tail.firstIndex(of: "?") {
            query = "?" + escape(String(tail[tail.index(after: q)...]), keepHash: false)
            tail = String(tail[..<q])
        }
        var path = removeDotSegments(escape(tail, keepHash: false))
        if path.isEmpty { path = "/" }
        return WebAddress(scheme: scheme, userInfo: escape(userInfo, keepHash: false), host: host, port: port, path: path, query: query, fragment: fragment)
    }

    static func normaliseHost(_ h: String) -> String? {
        if h.hasPrefix("[") { return h.lowercased() }
        let decoded = h.removingPercentEncoding ?? h
        var labels: [String] = []
        for label in decoded.split(separator: ".", omittingEmptySubsequences: false) {
            let l = String(label).lowercased()
            if l.unicodeScalars.allSatisfy({ $0.isASCII }) {
                if l.unicodeScalars.contains(where: { " \"<>\\^`{|}%".unicodeScalars.contains($0) || $0.value < 0x21 }) { return nil }
                labels.append(l)
            } else {
                guard let p = Punycode.encode(l) else { return nil }
                labels.append("xn--" + p)
            }
        }
        return labels.joined(separator: ".")
    }

    static let hexDigits = Array("0123456789ABCDEF")

    static func isHex(_ c: UInt8) -> Bool {
        (0x30...0x39).contains(c) || (0x41...0x46).contains(c) || (0x61...0x66).contains(c)
    }

    /// Percent-encodes what .NET escapes in a URI component, keeping existing escapes.
    static func escape(_ s: String, keepHash: Bool, extra: Set<UInt8> = []) -> String {
        let b = Array(s.utf8)
        var out = ""
        var i = 0
        while i < b.count {
            let c = b[i]
            if c == 0x25 {
                if i + 2 < b.count && isHex(b[i + 1]) && isHex(b[i + 2]) {
                    out += "%" + String(UnicodeScalar(b[i + 1])) + String(UnicodeScalar(b[i + 2]))
                    i += 3
                    continue
                }
                out += "%25"
                i += 1
                continue
            }
            let unsafe = c < 0x21 || c >= 0x7F || c == 0x22 || c == 0x3C || c == 0x3E || c == 0x5C || c == 0x5E
                || c == 0x60 || c == 0x7B || c == 0x7C || c == 0x7D || (c == 0x23 && !keepHash) || extra.contains(c)
            if unsafe {
                out += "%" + String(hexDigits[Int(c >> 4)]) + String(hexDigits[Int(c & 15)])
            } else {
                out += String(UnicodeScalar(c))
            }
            i += 1
        }
        return out
    }

    /// RFC 3986 section 5.2.4.
    static func removeDotSegments(_ path: String) -> String {
        if !path.contains(".") { return path }
        var input = path
        var output: [Substring] = []
        let segments = input.split(separator: "/", omittingEmptySubsequences: false)
        input = ""
        for (i, seg) in segments.enumerated() {
            if i == 0 && seg.isEmpty { continue }
            if seg == "." || seg == "%2E" || seg == "%2e" {
                if i == segments.count - 1 { output.append("") }
                continue
            }
            if seg == ".." || seg.lowercased() == "%2e%2e" {
                if !output.isEmpty { output.removeLast() }
                if i == segments.count - 1 { output.append("") }
                continue
            }
            output.append(seg)
        }
        return "/" + output.joined(separator: "/")
    }

    // ---- Files ------------------------------------------------------------------------

    /// `new Uri(Path.GetFullPath(path)).AbsoluteUri` for a local path:
    /// `file:///Users/x/My%20Docs/a.pdf`.
    public static func fileUri(_ path: String) -> String {
        let full = fullPath(path)
        let escaped = escape(full, keepHash: false, extra: [0x3F])
        return "file://" + (escaped.hasPrefix("/") ? "" : "/") + escaped
    }

    /// The local path of a `file:` URI, unescaped (`Uri.LocalPath` then `UnescapeDataString`).
    public static func localPath(_ uri: String) -> String {
        var s = uri
        if DotnetText.startsWithIgnoreCase(s, "file://") { s = String(s.dropFirst(7)) } else if DotnetText.startsWithIgnoreCase(s, "file:") { s = String(s.dropFirst(5)) }
        // A Windows path keeps its drive letter: file:///C:/x -> C:\x
        let decoded = s.removingPercentEncoding ?? s
        if decoded.count >= 3, decoded.hasPrefix("/"), Array(decoded)[2] == ":" {
            return String(decoded.dropFirst()).replacingOccurrences(of: "/", with: "\\")
        }
        return decoded
    }

    /// `Path.GetFullPath`: absolute, with `.` and `..` resolved (no symlinks followed).
    public static func fullPath(_ path: String) -> String {
        var p = path
        if !p.hasPrefix("/") {
            p = FileManager.default.currentDirectoryPath + "/" + p
        }
        var parts: [Substring] = []
        for seg in p.split(separator: "/", omittingEmptySubsequences: true) {
            if seg == "." { continue }
            if seg == ".." {
                if !parts.isEmpty { parts.removeLast() }
                continue
            }
            parts.append(seg)
        }
        let joined = "/" + parts.joined(separator: "/")
        return path.hasSuffix("/") && joined != "/" ? joined + "/" : joined
    }
}

/// Punycode (RFC 3492) for internationalised host labels.
enum Punycode {
    static func encode(_ input: String) -> String? {
        let base = 36, tMin = 1, tMax = 26, skew = 38, damp = 700
        let scalars = input.unicodeScalars.map { Int($0.value) }
        var output = scalars.filter { $0 < 0x80 }.map { Character(UnicodeScalar(UInt8($0))) }
        let basicCount = output.count
        var h = basicCount
        if basicCount > 0 { output.append("-") }
        var n = 0x80, delta = 0, bias = 72
        func digit(_ d: Int) -> Character {
            Character(UnicodeScalar(UInt8(d < 26 ? d + 97 : d + 22)))
        }
        func adapt(_ delta0: Int, _ numPoints: Int, _ first: Bool) -> Int {
            var delta = first ? delta0 / damp : delta0 / 2
            delta += delta / numPoints
            var k = 0
            while delta > ((base - tMin) * tMax) / 2 {
                delta /= base - tMin
                k += base
            }
            return k + (base - tMin + 1) * delta / (delta + skew)
        }
        while h < scalars.count {
            guard let m = scalars.filter({ $0 >= n }).min() else { return nil }
            delta += (m - n) * (h + 1)
            n = m
            for c in scalars {
                if c < n { delta += 1 }
                if c == n {
                    var q = delta
                    var k = base
                    while true {
                        let t = k <= bias ? tMin : (k >= bias + tMax ? tMax : k - bias)
                        if q < t { break }
                        output.append(digit(t + (q - t) % (base - t)))
                        q = (q - t) / (base - t)
                        k += base
                    }
                    output.append(digit(q))
                    bias = adapt(delta, h + 1, h == basicCount)
                    delta = 0
                    h += 1
                }
            }
            delta += 1
            n += 1
        }
        return String(output)
    }
}
