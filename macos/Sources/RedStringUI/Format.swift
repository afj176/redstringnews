// Formatting helpers (spec/ui.md §1.6). English month and day names and en-US grouping on
// every OS; .NET rounding ("0", "0.0", "0.#" round half away from zero).
import Foundation

public enum Fmt {
    // MARK: numbers

    /// en-US grouping: 1234567 -> "1,234,567".
    public static func n0(_ n: Int) -> String {
        let neg = n < 0
        var digits = String(n.magnitude)
        var out = ""
        while digits.count > 3 {
            out = "," + digits.suffix(3) + out
            digits.removeLast(3)
        }
        return (neg ? "-" : "") + digits + out
    }

    public static func n0(_ n: Double) -> String { n0(Int(round(n, 0))) }

    /// .NET MidpointRounding.AwayFromZero at a number of decimals.
    public static func round(_ x: Double, _ decimals: Int) -> Double {
        let f = pow(10.0, Double(decimals))
        return (x * f).rounded(.toNearestOrAwayFromZero) / f
    }

    /// Format "0", "0.0", "0.00": fixed decimals, rounded half away from zero.
    public static func fixed(_ x: Double, _ decimals: Int) -> String {
        let r = round(x, decimals)
        if decimals == 0 { return String(Int(r)) }
        let f = pow(10.0, Double(decimals))
        let scaled = Int((abs(r) * f).rounded())
        let whole = scaled / Int(f)
        var frac = String(scaled % Int(f))
        while frac.count < decimals { frac = "0" + frac }
        return (r < 0 && scaled != 0 ? "-" : "") + "\(whole).\(frac)"
    }

    /// Format "0.#": at most one decimal, no trailing zero.
    public static func oneOptional(_ x: Double) -> String {
        let s = fixed(x, 1)
        return s.hasSuffix(".0") ? String(s.dropLast(2)) : s
    }

    /// Format "00": at least two digits.
    public static func two(_ n: Int) -> String { n >= 0 && n < 10 ? "0\(n)" : "\(n)" }

    /// Format "000": at least three digits.
    public static func three(_ n: Int) -> String {
        let s = String(n.magnitude)
        return (n < 0 ? "-" : "") + String(repeating: "0", count: max(0, 3 - s.count)) + s
    }

    public static func rsn(_ id: Int64) -> String { str("common.rsnId", ["id000": three(Int(id))]) }

    /// Bytes(n), binary units: GB with one decimal, MB and KB whole.
    public static func bytes(_ n: Double) -> String {
        let gib = Double(1 << 30), mib = Double(1 << 20)
        if n >= gib { return str("bytes.gb", ["n": fixed(n / gib, 1)]) }
        if n >= mib { return str("bytes.mb", ["n": fixed(n / mib, 0)]) }
        return str("bytes.kb", ["n": fixed(n / 1024, 0)])
    }

    public static func bytes(_ n: Int64) -> String { bytes(Double(n)) }

    /// Short(n): 1.2M, 3.4K, or the number.
    public static func short(_ n: Int64) -> String {
        if n >= 1_000_000 { return str("number.million", ["n": oneOptional(Double(n) / 1e6)]) }
        if n >= 1000 { return str("number.thousand", ["n": oneOptional(Double(n) / 1e3)]) }
        return String(n)
    }

    // MARK: text

    /// Length in UTF-16 code units (Windows string length).
    public static func len(_ s: String) -> Int { s.utf16.count }

    /// The first n UTF-16 code units.
    public static func prefix16(_ s: String, _ n: Int) -> String {
        if s.utf16.count <= n { return s }
        let units = Array(s.utf16.prefix(n))
        return String(decoding: units, as: UTF16.self)
    }

    /// Clip(s, n): longer than n -> first n−1 characters + "…".
    public static func clip(_ s: String, _ n: Int) -> String {
        s.utf16.count > n ? prefix16(s, n - 1) + "…" : s
    }

    /// ToUpperInvariant: simple one-to-one upper-casing (ß stays ß, unlike String.uppercased()).
    public static func upper(_ s: String) -> String {
        var out = String.UnicodeScalarView()
        for u in s.unicodeScalars {
            let m = u.properties.uppercaseMapping.unicodeScalars
            if m.count == 1, let first = m.first { out.append(first) } else { out.append(u) }
        }
        return String(out)
    }

    /// Whitespace runs collapsed to single spaces, trimmed.
    public static func collapse(_ s: String) -> String {
        s.split(whereSeparator: { $0.isWhitespace }).joined(separator: " ")
    }

    // MARK: dates

    static let english = Locale(identifier: "en_US_POSIX")

    static func formatter(_ format: String, utc: Bool) -> DateFormatter {
        let f = DateFormatter()
        f.locale = english
        f.calendar = Calendar(identifier: .gregorian)
        f.timeZone = utc ? TimeZone(identifier: "UTC") : TimeZone.current
        f.dateFormat = format
        return f
    }

    /// Lenient invariant parse, assuming UTC when no zone is given (DateTime.TryParse with
    /// AssumeUniversal). Accepts ISO 8601 with or without fraction / zone, a space instead of T,
    /// and a bare date.
    public static func parseDate(_ s: String) -> Date? {
        let t = s.trimmingCharacters(in: .whitespaces)
        if t.isEmpty { return nil }
        let iso = ISO8601DateFormatter()
        iso.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let d = iso.date(from: t) { return d }
        iso.formatOptions = [.withInternetDateTime]
        if let d = iso.date(from: t) { return d }
        let formats = [
            "yyyy-MM-dd'T'HH:mm:ss.SSSSSSSXXXXX", "yyyy-MM-dd'T'HH:mm:ss.SSSSSSS", "yyyy-MM-dd'T'HH:mm:ss.SSS",
            "yyyy-MM-dd'T'HH:mm:ss", "yyyy-MM-dd HH:mm:ss", "yyyy-MM-dd'T'HH:mm", "yyyy-MM-dd HH:mm",
            "yyyy-MM-dd", "yyyy/MM/dd", "EEE, dd MMM yyyy HH:mm:ss Z", "dd MMM yyyy",
        ]
        for f in formats {
            if let d = formatter(f, utc: true).date(from: t) { return d }
        }
        return nil
    }

    /// Ago(date): just now / {m}m ago / {h}h ago / {d}d ago / local "d MMM yyyy". Truncated.
    public static func ago(_ s: String, now: Date = Date()) -> String {
        guard let d = parseDate(s) else { return s }
        let span = now.timeIntervalSince(d)
        if span < 60 { return str("time.justNow") }
        if span < 3600 { return str("time.minutesAgo", ["n": Int(span / 60)]) }
        if span < 86400 { return str("time.hoursAgo", ["n": Int(span / 3600)]) }
        if span < 30 * 86400 { return str("time.daysAgo", ["n": Int(span / 86400)]) }
        return formatter("d MMM yyyy", utc: false).string(from: d)
    }

    /// Title bar date `ddd d MMM yyyy` in English, upper-cased by the Label style.
    public static func titleDate(_ d: Date = Date()) -> String {
        formatter("EEE d MMM yyyy", utc: false).string(from: d)
    }

    /// `yyyy-MM-dd` in local time.
    public static func day(_ d: Date = Date()) -> String { formatter("yyyy-MM-dd", utc: false).string(from: d) }

    /// ISO 8601 UTC "o"-like round-trip timestamp.
    public static func isoNow(_ d: Date = Date()) -> String {
        formatter("yyyy-MM-dd'T'HH:mm:ss.SSSSSSS'Z'", utc: true).string(from: d)
    }

    /// Local ISO 8601 to seconds, for crash.log.
    public static func isoLocalSeconds(_ d: Date = Date()) -> String {
        formatter("yyyy-MM-dd'T'HH:mm:ssXXXXX", utc: false).string(from: d)
    }

    /// Memory sort dates: ISO, else a leading 4-digit year means 1 January of that year.
    public static func sortDate(_ s: String) -> Date? {
        if let d = parseDate(s) { return d }
        let digits = s.prefix(4)
        if digits.count == 4, digits.allSatisfy({ $0.isASCII && $0.isNumber }), let y = Int(digits) {
            var c = DateComponents(); c.year = y; c.month = 1; c.day = 1
            var cal = Calendar(identifier: .gregorian); cal.timeZone = TimeZone(identifier: "UTC")!
            return cal.date(from: c)
        }
        return nil
    }

    public static func year(_ s: String) -> Int? {
        if let d = parseDate(s) {
            var cal = Calendar(identifier: .gregorian); cal.timeZone = TimeZone(identifier: "UTC")!
            return cal.component(.year, from: d)
        }
        let digits = s.prefix(4)
        if digits.count == 4, digits.allSatisfy({ $0.isASCII && $0.isNumber }) { return Int(digits) }
        return nil
    }

    // MARK: transfers

    /// ETA `{h}h {m}m` / `{m}m {s}s` / `{s}s`.
    public static func eta(_ seconds: Double) -> String {
        let total = max(0, Int(seconds))
        let h = total / 3600, m = (total % 3600) / 60, s = total % 60
        if h > 0 { return str("transfer.eta.hours", ["h": h, "m": m]) }
        if m > 0 { return str("transfer.eta.minutes", ["m": m, "s": s]) }
        return str("transfer.eta.seconds", ["s": s])
    }

    /// SafeName for a suggested file name: invalid characters to spaces, trimmed, fallback, ≤ 60.
    public static func safeName(_ title: String) -> String {
        let invalid = Set("<>:\"/\\|?*".unicodeScalars).union((0..<32).compactMap { Unicode.Scalar($0) })
        var s = String(String.UnicodeScalarView(title.unicodeScalars.map { invalid.contains($0) ? " " : $0 }))
        s = s.trimmingCharacters(in: .whitespaces)
        if s.isEmpty { return str("export.fallbackName") }
        if s.utf16.count > 60 { s = prefix16(s, 60).trimmingCharacters(in: .whitespaces) }
        return s
    }

    /// Clean model name: file name without extension, without a trailing -00001-of-00003 suffix.
    public static func cleanModelName(_ path: String) -> String {
        var name = (path as NSString).lastPathComponent
        if let dot = name.range(of: ".", options: .backwards) { name = String(name[..<dot.lowerBound]) }
        if let r = name.range(of: #"-\d{5}-of-\d{5}$"#, options: .regularExpression) { name.removeSubrange(r) }
        return name
    }

    /// Host for a feed: URL host without "www." and "feeds.".
    public static func feedHost(_ url: String) -> String {
        let host = URL(string: url)?.host ?? url
        return host.replacingOccurrences(of: "www.", with: "").replacingOccurrences(of: "feeds.", with: "")
    }

    /// Tray tooltip / notification cut: at most `max` characters, cut to max−1 + "…".
    public static func cut(_ s: String, _ max: Int) -> String {
        s.utf16.count > max ? prefix16(s, max - 1) + "…" : s
    }
}

/// FNV-1a over UTF-16 code units (board tilt and lane jitter, ui.md §9.3).
public func fnv1a(_ s: String) -> UInt32 {
    var h: UInt32 = 2166136261
    for c in s.utf16 {
        h ^= UInt32(c)
        h = h &* 16777619
    }
    return h
}
