// .NET string behaviour the data layer depends on (shared/spec/data.md section 0).
//
// Every length, limit and slice counts UTF-16 code units, as .NET `string` does. Casing is
// the invariant, one-unit-to-one-unit ("simple") mapping that `ToLowerInvariant`,
// `ToUpperInvariant` and `StringComparison.OrdinalIgnoreCase` use, so a case-insensitive
// match never changes a length.
//
// Where a cut falls inside a surrogate pair, .NET keeps a lone surrogate; converting back to
// a Swift String turns that unit into U+FFFD. This is the only place the result can differ
// from Windows, and only for characters outside the Basic Multilingual Plane.
import Foundation

public enum DotnetText {
    // ---- UTF-16 units -------------------------------------------------------------------

    /// The UTF-16 code units of a string.
    @inlinable public static func units(_ s: String) -> [UInt16] { Array(s.utf16) }

    /// A string from UTF-16 code units. A lone surrogate becomes U+FFFD.
    @inlinable public static func string<C: Collection>(_ units: C) -> String where C.Element == UInt16 {
        String(decoding: units, as: UTF16.self)
    }

    /// `s.Length`.
    @inlinable public static func length(_ s: String) -> Int { s.utf16.count }

    /// `s[..n]` (clamped to the length).
    public static func prefix(_ s: String, _ n: Int) -> String {
        let u = s.utf16
        if u.count <= n { return s }
        return string(u.prefix(max(0, n)))
    }

    /// `s.Substring(start, length)` (clamped).
    public static func substring(_ s: String, _ start: Int, _ length: Int) -> String {
        let u = Array(s.utf16)
        let a = min(max(0, start), u.count)
        let b = min(u.count, a + max(0, length))
        return string(u[a..<b])
    }

    /// `s.Substring(start)`.
    public static func substring(_ s: String, from start: Int) -> String {
        let u = Array(s.utf16)
        let a = min(max(0, start), u.count)
        return string(u[a...])
    }

    // ---- Whitespace and trimming ---------------------------------------------------------

    /// `char.IsWhiteSpace` for one UTF-16 unit.
    @inlinable public static func isWhiteSpace(_ c: UInt16) -> Bool {
        switch c {
        case 0x09...0x0D, 0x20, 0x85, 0xA0, 0x1680, 0x2000...0x200A, 0x2028, 0x2029, 0x202F, 0x205F, 0x3000:
            return true
        default:
            return false
        }
    }

    /// `s.Trim()`.
    public static func trim(_ s: String) -> String {
        let u = Array(s.utf16)
        var a = 0, b = u.count
        while a < b && isWhiteSpace(u[a]) { a += 1 }
        while b > a && isWhiteSpace(u[b - 1]) { b -= 1 }
        if a == 0 && b == u.count { return s }
        return string(u[a..<b])
    }

    /// `s.TrimStart()`.
    public static func trimStart(_ s: String) -> String {
        let u = Array(s.utf16)
        var a = 0
        while a < u.count && isWhiteSpace(u[a]) { a += 1 }
        return a == 0 ? s : string(u[a...])
    }

    /// `s.TrimEnd()`.
    public static func trimEnd(_ s: String) -> String {
        let u = Array(s.utf16)
        var b = u.count
        while b > 0 && isWhiteSpace(u[b - 1]) { b -= 1 }
        return b == u.count ? s : string(u[..<b])
    }

    /// `s.Trim(chars)`.
    public static func trim(_ s: String, _ chars: String) -> String {
        let set = Set(chars.utf16)
        let u = Array(s.utf16)
        var a = 0, b = u.count
        while a < b && set.contains(u[a]) { a += 1 }
        while b > a && set.contains(u[b - 1]) { b -= 1 }
        return string(u[a..<b])
    }

    /// `s.TrimStart(chars)`.
    public static func trimStart(_ s: String, _ chars: String) -> String {
        let set = Set(chars.utf16)
        let u = Array(s.utf16)
        var a = 0
        while a < u.count && set.contains(u[a]) { a += 1 }
        return string(u[a...])
    }

    /// `s.TrimEnd(chars)`.
    public static func trimEnd(_ s: String, _ chars: String) -> String {
        let set = Set(chars.utf16)
        let u = Array(s.utf16)
        var b = u.count
        while b > 0 && set.contains(u[b - 1]) { b -= 1 }
        return string(u[..<b])
    }

    /// `string.IsNullOrWhiteSpace`.
    public static func isBlank(_ s: String?) -> Bool {
        guard let s else { return true }
        return s.utf16.allSatisfy(isWhiteSpace)
    }

    // ---- Invariant casing ----------------------------------------------------------------

    private static func table(upper: Bool) -> [UInt16] {
        var t = [UInt16](repeating: 0, count: 65536)
        for i in 0..<65536 {
            t[i] = UInt16(i)
            guard i < 0xD800 || i > 0xDFFF, let scalar = Unicode.Scalar(UInt32(i)) else { continue }
            if !upper && i == 0x0130 {
                t[i] = 0x0069  // İ has no one-unit full mapping; its simple mapping is i.
                continue
            }
            let mapped = upper ? scalar.properties.uppercaseMapping : scalar.properties.lowercaseMapping
            let mu = Array(mapped.utf16)
            if mu.count == 1 { t[i] = mu[0] }
        }
        return t
    }

    /// Simple invariant upper case of every BMP code unit.
    public static let upperTable: [UInt16] = table(upper: true)
    /// Simple invariant lower case of every BMP code unit.
    public static let lowerTable: [UInt16] = table(upper: false)

    /// `s.ToLowerInvariant()`.
    public static func lowerInvariant(_ s: String) -> String {
        let t = lowerTable
        var changed = false
        let u = s.utf16.map { c -> UInt16 in
            let m = t[Int(c)]
            if m != c { changed = true }
            return m
        }
        return changed ? string(u) : s
    }

    /// `s.ToUpperInvariant()`.
    public static func upperInvariant(_ s: String) -> String {
        let t = upperTable
        var changed = false
        let u = s.utf16.map { c -> UInt16 in
            let m = t[Int(c)]
            if m != c { changed = true }
            return m
        }
        return changed ? string(u) : s
    }

    /// `CultureInfo.InvariantCulture.TextInfo.ToTitleCase`: the first letter of each word
    /// upper case, the rest lower case. Words are separated by anything that is not a letter,
    /// digit or apostrophe.
    public static func titleCase(_ s: String) -> String {
        let up = upperTable, low = lowerTable
        var out = [UInt16]()
        out.reserveCapacity(s.utf16.count)
        var inWord = false
        for c in s.utf16 {
            let isLetter = Unicode.Scalar(UInt32(c)).map { $0.properties.isAlphabetic || $0.properties.numericType != nil } ?? false
            let joins = isLetter || c == 0x27 || c == 0x2019
            if joins {
                out.append(inWord ? low[Int(c)] : up[Int(c)])
                inWord = true
            } else {
                out.append(c)
                inWord = false
            }
        }
        return string(out)
    }

    // ---- Ordinal comparison --------------------------------------------------------------

    /// `a == b` compared unit by unit (no Unicode canonical equivalence, as in .NET).
    public static func ordinalEquals(_ a: String, _ b: String) -> Bool {
        a.utf16.elementsEqual(b.utf16)
    }

    /// `string.CompareOrdinal(a, b) < 0`.
    public static func ordinalLess(_ a: String, _ b: String) -> Bool {
        a.utf16.lexicographicallyPrecedes(b.utf16)
    }

    /// `hay.IndexOf(needle, StringComparison.OrdinalIgnoreCase)` on UTF-16 units, or -1.
    public static func indexOfIgnoreCase(_ hay: [UInt16], _ needle: [UInt16], from start: Int = 0) -> Int {
        if needle.isEmpty { return start <= hay.count ? start : -1 }
        if needle.count > hay.count { return -1 }
        let t = upperTable
        let n = needle.map { t[Int($0)] }
        let first = n[0]
        var i = start
        let last = hay.count - n.count
        while i <= last {
            if t[Int(hay[i])] == first {
                var j = 1
                while j < n.count && t[Int(hay[i + j])] == n[j] { j += 1 }
                if j == n.count { return i }
            }
            i += 1
        }
        return -1
    }

    /// `hay.IndexOf(needle, StringComparison.OrdinalIgnoreCase)`, or -1.
    public static func indexOfIgnoreCase(_ hay: String, _ needle: String) -> Int {
        indexOfIgnoreCase(Array(hay.utf16), Array(needle.utf16))
    }

    /// `hay.Contains(needle, StringComparison.OrdinalIgnoreCase)`.
    public static func containsIgnoreCase(_ hay: String, _ needle: String) -> Bool {
        indexOfIgnoreCase(hay, needle) >= 0
    }

    /// `hay.IndexOf(needle, StringComparison.Ordinal)` on UTF-16 units, or -1.
    public static func indexOfOrdinal(_ hay: [UInt16], _ needle: [UInt16], from start: Int = 0) -> Int {
        if needle.isEmpty { return start <= hay.count ? start : -1 }
        if needle.count > hay.count { return -1 }
        var i = start
        let last = hay.count - needle.count
        let first = needle[0]
        while i <= last {
            if hay[i] == first {
                var j = 1
                while j < needle.count && hay[i + j] == needle[j] { j += 1 }
                if j == needle.count { return i }
            }
            i += 1
        }
        return -1
    }

    /// `hay.Contains(needle)` (ordinal, unit by unit).
    public static func containsOrdinal(_ hay: String, _ needle: String) -> Bool {
        indexOfOrdinal(Array(hay.utf16), Array(needle.utf16)) >= 0
    }

    /// `s.StartsWith(prefix, StringComparison.OrdinalIgnoreCase)`.
    public static func startsWithIgnoreCase(_ s: String, _ prefix: String) -> Bool {
        let a = Array(s.utf16), p = Array(prefix.utf16)
        if p.count > a.count { return false }
        let t = upperTable
        for i in 0..<p.count where t[Int(a[i])] != t[Int(p[i])] { return false }
        return true
    }

    /// `s.StartsWith(prefix)` ordinal.
    public static func startsWithOrdinal(_ s: String, _ prefix: String) -> Bool {
        s.utf16.starts(with: prefix.utf16)
    }

    /// `s.EndsWith(suffix)` ordinal.
    public static func endsWithOrdinal(_ s: String, _ suffix: String) -> Bool {
        let a = Array(s.utf16), b = Array(suffix.utf16)
        return b.count <= a.count && Array(a[(a.count - b.count)...]) == b
    }

    /// `s.Replace(old, new)` ordinal.
    public static func replace(_ s: String, _ old: String, _ new: String) -> String {
        let a = Array(s.utf16), o = Array(old.utf16)
        if o.isEmpty { return s }
        var out = [UInt16]()
        out.reserveCapacity(a.count)
        let n = Array(new.utf16)
        var i = 0
        while i < a.count {
            if i + o.count <= a.count && a[i] == o[0] && Array(a[i..<(i + o.count)]) == o {
                out.append(contentsOf: n)
                i += o.count
            } else {
                out.append(a[i])
                i += 1
            }
        }
        return string(out)
    }

    /// `s.Split(sep)` on one UTF-16 unit, keeping empty entries.
    public static func split(_ s: String, _ sep: Character) -> [String] {
        let c = Array(String(sep).utf16)[0]
        var parts: [String] = []
        var current: [UInt16] = []
        for u in s.utf16 {
            if u == c {
                parts.append(string(current))
                current.removeAll(keepingCapacity: true)
            } else {
                current.append(u)
            }
        }
        parts.append(string(current))
        return parts
    }

    /// `s.Split(sep, 2)` on a string separator: the text before the first separator and the rest.
    public static func splitOnce(_ s: String, _ sep: String) -> [String] {
        let a = Array(s.utf16), p = Array(sep.utf16)
        let at = indexOfOrdinal(a, p)
        if at < 0 { return [s] }
        return [string(a[..<at]), string(a[(at + p.count)...])]
    }

    // ---- Hex and identifiers -------------------------------------------------------------

    /// `Convert.ToHexString(bytes)`: UPPERCASE.
    public static func hexUpper<C: Collection>(_ bytes: C) -> String where C.Element == UInt8 {
        let digits = Array("0123456789ABCDEF".utf8)
        var out = [UInt8]()
        out.reserveCapacity(bytes.count * 2)
        for b in bytes {
            out.append(digits[Int(b >> 4)])
            out.append(digits[Int(b & 15)])
        }
        return String(decoding: out, as: UTF8.self)
    }

    /// `Convert.ToHexString(bytes).ToLowerInvariant()`.
    public static func hexLower<C: Collection>(_ bytes: C) -> String where C.Element == UInt8 {
        let digits = Array("0123456789abcdef".utf8)
        var out = [UInt8]()
        out.reserveCapacity(bytes.count * 2)
        for b in bytes {
            out.append(digits[Int(b >> 4)])
            out.append(digits[Int(b & 15)])
        }
        return String(decoding: out, as: UTF8.self)
    }

    /// `Guid.NewGuid().ToString("N")`: 32 lowercase hex digits.
    public static func guidN() -> String {
        UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased()
    }

    /// `Guid.NewGuid().ToString()`: lowercase with hyphens.
    public static func guidD() -> String {
        UUID().uuidString.lowercased()
    }

    /// `n.ToString("000")` and similar zero padding.
    public static func pad(_ n: Int, _ width: Int) -> String {
        let s = String(n)
        return s.count >= width ? s : String(repeating: "0", count: width - s.count) + s
    }

    /// The line terminator `AppendLine` writes on Windows. Written on every OS (decisions.md).
    public static let newLine = "\r\n"
}

/// A `StringBuilder` with .NET `AppendLine` semantics (CRLF, see data.md 0.5).
public struct TextBuilder {
    public private(set) var text = ""
    public init() {}
    public mutating func append(_ s: String) { text += s }
    public mutating func appendLine(_ s: String = "") { text += s + DotnetText.newLine }
}
