// Regular expressions with .NET semantics for the patterns the spec quotes (data.md 0.3).
// NSRegularExpression (ICU) works on UTF-16 units, like .NET, so offsets and lengths match.
import Foundation

/// One regular-expression match: the whole match and its groups, with UTF-16 ranges.
public struct RxMatch: Sendable {
    public let value: String
    public let location: Int
    public let length: Int
    /// Group texts; a group that did not take part is "" (as .NET's `Group.Value`).
    public let groups: [String]
    /// Whether each group took part in the match.
    public let matched: [Bool]

    public func group(_ i: Int) -> String { i < groups.count ? groups[i] : "" }
}

/// A compiled pattern. `Rx("…", ignoreCase: true, singleline: true)` mirrors
/// `new Regex("…", RegexOptions.IgnoreCase | RegexOptions.Singleline)`.
public final class Rx: @unchecked Sendable {
    public let regex: NSRegularExpression

    public init(_ pattern: String, ignoreCase: Bool = false, singleline: Bool = false, multiline: Bool = false) {
        // Only LF ends a line in .NET: `.` matches CR, and `$` stands before LF.
        var options: NSRegularExpression.Options = [.useUnixLineSeparators]
        if ignoreCase { options.insert(.caseInsensitive) }
        if singleline { options.insert(.dotMatchesLineSeparators) }
        if multiline { options.insert(.anchorsMatchLines) }
        // The patterns are fixed in the code; a bad one is a programming error.
        regex = try! NSRegularExpression(pattern: pattern, options: options)
    }

    private static func ns(_ s: String) -> NSString { NSString(string: s) }

    private func make(_ r: NSTextCheckingResult, _ text: NSString) -> RxMatch {
        var groups: [String] = []
        var matched: [Bool] = []
        for i in 0..<r.numberOfRanges {
            let range = r.range(at: i)
            if range.location == NSNotFound {
                groups.append("")
                matched.append(false)
            } else {
                groups.append(text.substring(with: range))
                matched.append(true)
            }
        }
        return RxMatch(value: groups[0], location: r.range.location, length: r.range.length, groups: groups, matched: matched)
    }

    public func isMatch(_ s: String) -> Bool {
        let t = Rx.ns(s)
        return regex.firstMatch(in: s, options: [], range: NSRange(location: 0, length: t.length)) != nil
    }

    public func firstMatch(_ s: String) -> RxMatch? {
        let t = Rx.ns(s)
        guard let r = regex.firstMatch(in: s, options: [], range: NSRange(location: 0, length: t.length)) else { return nil }
        return make(r, t)
    }

    public func matches(_ s: String) -> [RxMatch] {
        let t = Rx.ns(s)
        return regex.matches(in: s, options: [], range: NSRange(location: 0, length: t.length)).map { make($0, t) }
    }

    /// `Regex.Replace(s, pattern, literal)`. The replacement is taken literally.
    public func replace(_ s: String, _ with: String) -> String {
        let t = Rx.ns(s)
        return regex.stringByReplacingMatches(
            in: s, options: [], range: NSRange(location: 0, length: t.length),
            withTemplate: NSRegularExpression.escapedTemplate(for: with))
    }

    /// `Regex.Replace(s, pattern, evaluator)`.
    public func replace(_ s: String, _ evaluator: (RxMatch) -> String) -> String {
        let t = Rx.ns(s)
        let found = regex.matches(in: s, options: [], range: NSRange(location: 0, length: t.length))
        if found.isEmpty { return s }
        var out = ""
        var at = 0
        for r in found {
            out += t.substring(with: NSRange(location: at, length: r.range.location - at))
            out += evaluator(make(r, t))
            at = r.range.location + r.range.length
        }
        out += t.substring(from: at)
        return out
    }

    /// `Regex.Split(s, pattern)` for patterns without capturing groups.
    public func split(_ s: String) -> [String] {
        let t = Rx.ns(s)
        let found = regex.matches(in: s, options: [], range: NSRange(location: 0, length: t.length))
        if found.isEmpty { return [s] }
        var parts: [String] = []
        var at = 0
        for r in found {
            parts.append(t.substring(with: NSRange(location: at, length: r.range.location - at)))
            at = r.range.location + r.range.length
        }
        parts.append(t.substring(from: at))
        return parts
    }

    /// `Regex.Escape` for literal text inside a pattern.
    public static func escape(_ s: String) -> String {
        NSRegularExpression.escapedPattern(for: s)
    }
}

/// Patterns used in several places.
enum Patterns {
    static let whitespace = Rx(#"\s+"#)
}
