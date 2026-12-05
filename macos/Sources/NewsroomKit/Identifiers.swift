// Reads identifiers out of text without a model (shared/spec/research.md 6.6;
// windows/Newsroom/Identifiers.cs): emails, phone numbers, web domains, LEIs, IBANs, IMO
// numbers, EINs, company numbers and crypto wallets. Exact matches of these join parties that go
// by different names. Patterns use no look-around and only ASCII classes, so every platform's
// regex engine reads them the same way.
import Foundation

public enum Identifiers {
    public struct Mention: Sendable, Hashable {
        public let kind: String
        public let value: String

        public init(kind: String, value: String) {
            self.kind = kind
            self.value = value
        }
    }

    static let tlds = "com|org|net|gov|edu|io|info|biz|co|us|uk|ca|au|nz|in|eu|de|fr|ch|ru|cn|hk|sg|ae|ky|vg|pa|cy|lu|li|me|tv|ly|ai"

    static let patterns: [(kind: String, pattern: Rx)] = [
        ("email", Rx(#"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}"#)),
        ("phone", Rx(#"\+[1-9][0-9 ().-]{6,18}[0-9]"#)),
        ("phone", Rx(#"\([0-9]{3}\) ?[0-9]{3}[-.][0-9]{4}\b"#)),
        ("phone", Rx(#"\b[0-9]{3}[-.][0-9]{3}[-.][0-9]{4}\b"#)),
        ("web domain", Rx(#"https?://([A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+)"#)),
        ("web domain", Rx(#"\b([A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.(?:"# + tlds + #"))\b"#)),
        ("lei", Rx(#"\b[A-Z0-9]{18}[0-9]{2}\b"#)),
        ("iban", Rx(#"\b[A-Z]{2}[0-9]{2}(?: ?[A-Z0-9]{4}){2,7}(?: ?[A-Z0-9]{1,3})?\b"#)),
        ("vessel imo", Rx(#"\bIMO(?: [Nn]umber| [Nn]o\.?)?[: ]*([0-9]{7})\b"#)),
        ("tax number", Rx(#"\b(?:EIN|Employer Identification Number)\b[^0-9\n]{0,12}([0-9]{2}-?[0-9]{7})\b"#)),
        ("company number", Rx(#"\b[Cc]ompany (?:[Nn]umber|[Nn]o\.?|[Rr]egistration [Nn]umber)[: ]*([A-Z]{2}[0-9]{6}|[0-9]{8})\b"#)),
        ("crypto wallet", Rx(#"\b0x[0-9a-fA-F]{40}\b"#)),
        ("crypto wallet", Rx(#"\bbc1[02-9ac-hj-np-z]{11,71}\b"#)),
    ]

    /// Every identifier in the text, each once, ordered by kind then value (ordinal).
    public static func read(_ text: String?) -> [Mention] {
        var found = Set<Mention>()
        for (kind, pattern) in patterns {
            for m in pattern.matches(text ?? "") {
                let raw = m.matched.count > 1 && m.matched[1] ? m.groups[1] : m.value
                let value = clean(kind, raw)
                if !value.isEmpty { found.insert(Mention(kind: kind, value: value)) }
            }
        }
        return found.sorted { a, b in
            if !DotnetText.ordinalEquals(a.kind, b.kind) { return DotnetText.ordinalLess(a.kind, b.kind) }
            return DotnetText.ordinalLess(a.value, b.value)
        }
    }

    static func isDigit(_ c: UInt16) -> Bool { c >= 0x30 && c <= 0x39 }

    /// The identifier in one written form, or "" when it does not check out.
    static func clean(_ kind: String, _ raw: String) -> String {
        switch kind {
        case "email", "crypto wallet":
            return DotnetText.lowerInvariant(raw)
        case "phone":
            var digits = DotnetText.string(raw.utf16.filter(isDigit))
            if !DotnetText.startsWithOrdinal(raw, "+") { digits = "1" + digits }
            let n = DotnetText.length(digits)
            return n >= 8 && n <= 15 ? "+" + digits : ""
        case "web domain":
            let host = DotnetText.lowerInvariant(raw)
            return DotnetText.startsWithOrdinal(host, "www.") ? DotnetText.substring(host, from: 4) : host
        case "lei":
            return mod97(raw) == 1 ? raw : ""
        case "iban":
            let iban = DotnetText.replace(raw, " ", "")
            let n = DotnetText.length(iban)
            return n >= 15 && n <= 34 && mod97(DotnetText.substring(iban, from: 4) + DotnetText.prefix(iban, 4)) == 1 ? iban : ""
        case "vessel imo":
            let u = Array(raw.utf16)
            if u.count < 7 { return "" }
            var sum = 0
            for i in 0..<6 { sum += (Int(u[i]) - 0x30) * (7 - i) }
            return sum % 10 == Int(u[6]) - 0x30 ? raw : ""
        case "tax number":
            let ein = DotnetText.replace(raw, "-", "")
            return DotnetText.prefix(ein, 2) + "-" + DotnetText.substring(ein, from: 2)
        default:
            return raw
        }
    }

    /// ISO 7064 MOD 97-10 over digits and letters (A = 10 … Z = 35).
    static func mod97(_ s: String) -> Int {
        var r = 0
        for c in s.utf16 {
            let v: Int
            if c >= 0x30 && c <= 0x39 {
                v = Int(c) - 0x30
            } else if c >= 0x41 && c <= 0x5A {
                v = Int(c) - 0x41 + 10
            } else {
                return -1
            }
            r = v >= 10 ? (r * 100 + v) % 97 : (r * 10 + v) % 97
        }
        return r
    }
}
