// Timestamps exactly as .NET writes them (data.md 0.4) and the lenient date reading the
// Windows app gets from DateTime.TryParse / DateTimeOffset.TryParse with the invariant culture.
import Foundation

public enum Clock {
    static let utc = TimeZone(identifier: "UTC")!

    static func calendar(_ zone: TimeZone) -> Calendar {
        var c = Calendar(identifier: .gregorian)
        c.timeZone = zone
        return c
    }

    /// .NET ticks (100 ns) since 1970 for a date.
    static func ticks(_ date: Date) -> Int64 {
        Int64((date.timeIntervalSince1970 * 10_000_000).rounded(.down))
    }

    /// `DateTime.UtcNow.ToString("O")`: `yyyy-MM-ddTHH:mm:ss.fffffffZ`.
    public static func isoNow() -> String { iso(Date()) }

    /// A UTC date in .NET round-trip format "O".
    public static func iso(_ date: Date) -> String {
        let t = ticks(date)
        let seconds = t >= 0 ? t / 10_000_000 : (t - 9_999_999) / 10_000_000
        let fraction = Int(t - seconds * 10_000_000)
        let whole = Date(timeIntervalSince1970: TimeInterval(seconds))
        let c = calendar(utc).dateComponents([.year, .month, .day, .hour, .minute, .second], from: whole)
        let p = DotnetText.pad
        return "\(p(c.year!, 4))-\(p(c.month!, 2))-\(p(c.day!, 2))T\(p(c.hour!, 2)):\(p(c.minute!, 2)):\(p(c.second!, 2)).\(p(fraction, 7))Z"
    }

    /// Formats a date with a small subset of .NET custom format strings (`yyyy MM dd HH mm ss`,
    /// `d`, `MMMM` with English month names), in the given time zone.
    public static func format(_ date: Date, _ pattern: String, zone: TimeZone = .current) -> String {
        let c = calendar(zone).dateComponents([.year, .month, .day, .hour, .minute, .second], from: date)
        let p = DotnetText.pad
        var out = ""
        let chars = Array(pattern)
        var i = 0
        while i < chars.count {
            var n = 1
            while i + n < chars.count && chars[i + n] == chars[i] { n += 1 }
            switch chars[i] {
            case "y": out += n >= 4 ? p(c.year!, 4) : p(c.year! % 100, 2)
            case "M": out += n >= 4 ? months[c.month! - 1] : n == 3 ? String(months[c.month! - 1].prefix(3)) : n == 2 ? p(c.month!, 2) : String(c.month!)
            case "d": out += n >= 2 ? p(c.day!, 2) : String(c.day!)
            case "H": out += n >= 2 ? p(c.hour!, 2) : String(c.hour!)
            case "m": out += n >= 2 ? p(c.minute!, 2) : String(c.minute!)
            case "s": out += n >= 2 ? p(c.second!, 2) : String(c.second!)
            default: out += String(repeating: chars[i], count: n)
            }
            i += n
        }
        return out
    }

    /// English month names: exports always use them (decisions.md "Dates in exports").
    public static let months = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"]

    // ---- Reading dates ---------------------------------------------------------------

    /// A date read from text: the wall-clock parts as written, and the UTC offset in seconds
    /// when the text gave a zone.
    public struct Parsed: Sendable {
        public var year, month, day, hour, minute, second: Int
        public var ticks: Int  // 100 ns units within the second
        public var offset: Int?

        /// The instant, with a missing zone taken as `assume`.
        public func date(assume zone: TimeZone) -> Date? {
            var c = DateComponents()
            c.year = year; c.month = month; c.day = day
            c.hour = hour; c.minute = minute; c.second = second
            if let offset {
                guard let z = TimeZone(secondsFromGMT: offset) else { return nil }
                return Clock.calendar(z).date(from: c).map { $0.addingTimeInterval(Double(ticks) / 10_000_000) }
            }
            return Clock.calendar(zone).date(from: c).map { $0.addingTimeInterval(Double(ticks) / 10_000_000) }
        }
    }

    static let monthNames: [String: Int] = {
        var m: [String: Int] = [:]
        for (i, name) in months.enumerated() {
            m[name.lowercased()] = i + 1
            m[String(name.lowercased().prefix(3))] = i + 1
        }
        m["sept"] = 9
        return m
    }()

    static let isoForm = Rx(#"^\s*(\d{4})-(\d{1,2})(?:-(\d{1,2}))?(?:[T ](\d{1,2}):(\d{2})(?::(\d{2})(?:[.,](\d+))?)?)?\s*(Z|[+-]\d{2}(?::?\d{2})?)?\s*$"#, ignoreCase: true)
    static let slashForm = Rx(#"^\s*(\d{1,2})/(\d{1,2})/(\d{4})(?:\s+(\d{1,2}):(\d{2})(?::(\d{2}))?)?\s*$"#)
    static let rfcForm = Rx(#"^\s*(?:[A-Za-z]{3,9},?\s+)?(\d{1,2})\s+([A-Za-z]{3,9})\.?\s+(\d{4}|\d{2})(?:\s+(\d{1,2}):(\d{2})(?::(\d{2}))?)?\s*(GMT|UTC|UT|Z|[+-]\d{2}:?\d{2})?\s*$"#, ignoreCase: true)
    static let monthFirstForm = Rx(#"^\s*(?:[A-Za-z]{3,9},?\s+)?([A-Za-z]{3,9})\.?\s+(\d{1,2}),?\s+(\d{4})(?:\s+(\d{1,2}):(\d{2})(?::(\d{2}))?)?\s*(GMT|UTC|UT|Z|[+-]\d{2}:?\d{2})?\s*$"#, ignoreCase: true)

    static func zone(_ z: String) -> Int? {
        if z.isEmpty { return nil }
        let u = z.uppercased()
        if u == "Z" || u == "GMT" || u == "UTC" || u == "UT" { return 0 }
        let sign = u.hasPrefix("-") ? -1 : 1
        let digits = u.dropFirst().replacingOccurrences(of: ":", with: "")
        guard let hh = Int(digits.prefix(2)) else { return nil }
        let mm = digits.count >= 4 ? Int(digits.dropFirst(2).prefix(2)) ?? 0 : 0
        return sign * (hh * 3600 + mm * 60)
    }

    static func valid(_ p: Parsed) -> Parsed? {
        guard (1...9999).contains(p.year), (1...12).contains(p.month), p.day >= 1, p.hour < 24, p.minute < 60, p.second < 60 else { return nil }
        let days = [31, (p.year % 4 == 0 && p.year % 100 != 0) || p.year % 400 == 0 ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
        return p.day <= days[p.month - 1] ? p : nil
    }

    /// Reads a date the way .NET's invariant `DateTime.TryParse` does for the shapes the app
    /// meets: ISO 8601 (with or without time and zone), `YYYY-MM`, RFC 1123/2822 mail and web
    /// dates, `Month d, yyyy` and `M/d/yyyy`. A bare year does not parse (as in .NET).
    public static func parse(_ text: String) -> Parsed? {
        if let m = isoForm.firstMatch(text) {
            var frac = 0
            if m.matched[7] {
                let digits = String(m.group(7).prefix(7))
                frac = Int(digits.padding(toLength: 7, withPad: "0", startingAt: 0)) ?? 0
            }
            return valid(Parsed(
                year: Int(m.group(1))!, month: Int(m.group(2))!, day: m.matched[3] ? Int(m.group(3))! : 1,
                hour: m.matched[4] ? Int(m.group(4))! : 0, minute: m.matched[5] ? Int(m.group(5))! : 0,
                second: m.matched[6] ? Int(m.group(6))! : 0, ticks: frac, offset: zone(m.group(8))))
        }
        if let m = rfcForm.firstMatch(text), let month = monthNames[m.group(2).lowercased()] {
            var year = Int(m.group(3))!
            if m.group(3).count == 2 { year += year < 50 ? 2000 : 1900 }
            return valid(Parsed(
                year: year, month: month, day: Int(m.group(1))!,
                hour: m.matched[4] ? Int(m.group(4))! : 0, minute: m.matched[5] ? Int(m.group(5))! : 0,
                second: m.matched[6] ? Int(m.group(6))! : 0, ticks: 0, offset: zone(m.group(7))))
        }
        if let m = monthFirstForm.firstMatch(text), let month = monthNames[m.group(1).lowercased()] {
            return valid(Parsed(
                year: Int(m.group(3))!, month: month, day: Int(m.group(2))!,
                hour: m.matched[4] ? Int(m.group(4))! : 0, minute: m.matched[5] ? Int(m.group(5))! : 0,
                second: m.matched[6] ? Int(m.group(6))! : 0, ticks: 0, offset: zone(m.group(7))))
        }
        if let m = slashForm.firstMatch(text) {
            return valid(Parsed(
                year: Int(m.group(3))!, month: Int(m.group(1))!, day: Int(m.group(2))!,
                hour: m.matched[4] ? Int(m.group(4))! : 0, minute: m.matched[5] ? Int(m.group(5))! : 0,
                second: m.matched[6] ? Int(m.group(6))! : 0, ticks: 0, offset: nil))
        }
        return nil
    }

    /// `DateTime.TryParse(s, InvariantCulture, AdjustToUniversal)` then `yyyy-MM-dd`; the text
    /// itself when it does not parse. A value with a zone is moved to UTC; one without is kept
    /// as written.
    public static func day(_ text: String) -> String {
        guard let p = parse(text) else { return text }
        let pad = DotnetText.pad
        if p.offset != nil, let d = p.date(assume: utc) {
            return format(d, "yyyy-MM-dd", zone: utc)
        }
        return "\(pad(p.year, 4))-\(pad(p.month, 2))-\(pad(p.day, 2))"
    }

    /// `DateTimeOffset.TryParse(s, InvariantCulture, AllowWhiteSpaces)` then `.UtcDateTime`
    /// in format "O"; a missing zone is the local zone, as in .NET. Nil when it does not parse.
    public static func offsetToIso(_ text: String) -> String? {
        guard let p = parse(text), let d = p.date(assume: .current) else { return nil }
        return iso(d)
    }
}
