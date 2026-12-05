// JSON text exactly as Windows writes it with System.Text.Json's default encoder
// (shared/spec/json-encoding.md, data.md 0.7), and a reader that accepts any valid JSON with
// case-sensitive property names, as System.Text.Json reads it.
import Foundation

/// A JSON member: a property name and its value, in written order.
public struct JSONMember: Sendable, Equatable {
    public var key: String
    public var value: JSONValue
    public init(_ key: String, _ value: JSONValue) {
        self.key = key
        self.value = value
    }
}

/// A JSON value. Objects keep their property order, which decides the bytes written.
public indirect enum JSONValue: Sendable, Equatable {
    case null
    case bool(Bool)
    case int(Int64)
    case double(Double)
    case string(String)
    case array([JSONValue])
    case object([JSONMember])

    /// A property of an object (case-sensitive; the last of duplicates wins), or nil.
    public subscript(key: String) -> JSONValue? {
        guard case .object(let members) = self else { return nil }
        return members.last { DotnetText.ordinalEquals($0.key, key) }?.value
    }

    /// An element of an array, or nil.
    public subscript(index: Int) -> JSONValue? {
        guard case .array(let items) = self, index >= 0, index < items.count else { return nil }
        return items[index]
    }

    public var isNull: Bool { if case .null = self { return true } else { return false } }

    /// The string, or nil for anything else.
    public var string: String? { if case .string(let s) = self { return s } else { return nil } }

    /// The number as an integer, or nil.
    public var int: Int64? {
        switch self {
        case .int(let i): return i
        case .double(let d) where d.rounded() == d && abs(d) < 9.2e18: return Int64(d)
        default: return nil
        }
    }

    /// The number as a double, or nil.
    public var double: Double? {
        switch self {
        case .int(let i): return Double(i)
        case .double(let d): return d
        default: return nil
        }
    }

    public var bool: Bool? { if case .bool(let b) = self { return b } else { return nil } }

    public var array: [JSONValue]? { if case .array(let a) = self { return a } else { return nil } }

    public var members: [JSONMember]? { if case .object(let m) = self { return m } else { return nil } }

    /// `JsonNode.ToString()` for a value: a string's text, otherwise its compact JSON.
    public var text: String {
        if case .string(let s) = self { return s }
        return DotnetJSON.encode(self)
    }
}

public enum DotnetJSON {
    // ---- Writing ----------------------------------------------------------------------

    /// A string literal with `JavaScriptEncoder.Default` escaping, quotes included.
    public static func quote(_ s: String) -> String {
        var out = [UInt8]()
        out.reserveCapacity(s.utf8.count + 2)
        out.append(0x22)
        let hex = Array("0123456789ABCDEF".utf8)
        func u(_ c: UInt16) {
            out += [0x5C, 0x75, hex[Int(c >> 12)], hex[Int((c >> 8) & 15)], hex[Int((c >> 4) & 15)], hex[Int(c & 15)]]
        }
        for c in s.utf16 {
            switch c {
            case 0x0A: out += [0x5C, 0x6E]
            case 0x0D: out += [0x5C, 0x72]
            case 0x09: out += [0x5C, 0x74]
            case 0x08: out += [0x5C, 0x62]
            case 0x0C: out += [0x5C, 0x66]
            case 0x5C: out += [0x5C, 0x5C]
            case 0x22, 0x3C, 0x3E, 0x26, 0x27, 0x2B, 0x60: u(c)
            case 0x00..<0x20, 0x7F...: u(c)
            default: out.append(UInt8(c))
            }
        }
        out.append(0x22)
        return String(decoding: out, as: UTF8.self)
    }

    /// A double as System.Text.Json writes it: the shortest text that reads back to the same
    /// value, in .NET's layout (`12.5`, `40`, `1E+20`, `1E-05`).
    public static func number(_ d: Double) -> String {
        if d.isNaN { return "NaN" }
        if d.isInfinite { return d < 0 ? "-Infinity" : "Infinity" }
        if d == 0 { return d.sign == .minus ? "-0" : "0" }
        let negative = d < 0
        let s = "\(abs(d))"
        var mantissa = Substring(s)
        var exp = 0
        if let e = s.firstIndex(where: { $0 == "e" || $0 == "E" }) {
            mantissa = s[..<e]
            exp = Int(s[s.index(after: e)...]) ?? 0
        }
        let parts = mantissa.split(separator: ".", omittingEmptySubsequences: false)
        let whole = String(parts[0])
        let frac = parts.count > 1 ? String(parts[1]) : ""
        var digits = Array(whole + frac)
        var point = whole.count + exp
        while digits.count > 1 && digits.first == "0" {
            digits.removeFirst()
            point -= 1
        }
        while digits.count > 1 && digits.last == "0" { digits.removeLast() }
        let e10 = point - 1
        var out: String
        if e10 >= 15 || e10 < -5 {
            out = String(digits[0])
            if digits.count > 1 { out += "." + String(digits[1...]) }
            out += "E" + (e10 < 0 ? "-" : "+") + DotnetText.pad(abs(e10), 2)
        } else if point <= 0 {
            out = "0." + String(repeating: "0", count: -point) + String(digits)
        } else if point >= digits.count {
            out = String(digits) + String(repeating: "0", count: point - digits.count)
        } else {
            out = String(digits[..<point]) + "." + String(digits[point...])
        }
        return negative ? "-" + out : out
    }

    /// Compact JSON (no whitespace), as `JsonSerializer.Serialize` writes it.
    public static func encode(_ v: JSONValue) -> String {
        var out = ""
        write(v, &out, indent: nil)
        return out
    }

    /// Indented JSON (`WriteIndented = true`): two spaces, CRLF line breaks (data.md 0.5).
    public static func encodeIndented(_ v: JSONValue) -> String {
        var out = ""
        write(v, &out, indent: 0)
        return out
    }

    private static func write(_ v: JSONValue, _ out: inout String, indent: Int?) {
        switch v {
        case .null: out += "null"
        case .bool(let b): out += b ? "true" : "false"
        case .int(let i): out += String(i)
        case .double(let d): out += number(d)
        case .string(let s): out += quote(s)
        case .array(let items):
            if items.isEmpty {
                out += "[]"
                return
            }
            out += "["
            for (i, item) in items.enumerated() {
                if i > 0 { out += "," }
                if let indent {
                    out += DotnetText.newLine + String(repeating: " ", count: (indent + 1) * 2)
                    write(item, &out, indent: indent + 1)
                } else {
                    write(item, &out, indent: nil)
                }
            }
            if let indent { out += DotnetText.newLine + String(repeating: " ", count: indent * 2) }
            out += "]"
        case .object(let members):
            if members.isEmpty {
                out += "{}"
                return
            }
            out += "{"
            for (i, m) in members.enumerated() {
                if i > 0 { out += "," }
                if let indent {
                    out += DotnetText.newLine + String(repeating: " ", count: (indent + 1) * 2)
                    out += quote(m.key) + ": "
                    write(m.value, &out, indent: indent + 1)
                } else {
                    out += quote(m.key) + ":"
                    write(m.value, &out, indent: nil)
                }
            }
            if let indent { out += DotnetText.newLine + String(repeating: " ", count: indent * 2) }
            out += "}"
        }
    }

    // ---- Reading ----------------------------------------------------------------------

    /// Parses JSON text. Throws `NewsroomError.invalidData` on malformed input (`JsonException`).
    public static func parse(_ text: String) throws -> JSONValue {
        var p = Parser(Array(text.utf8))
        p.skip()
        let v = try p.value(depth: 0)
        p.skip()
        if p.at != p.b.count { throw NewsroomError.invalidData("The JSON value has trailing text.") }
        return v
    }

    /// Parses JSON bytes (UTF-8, a BOM allowed).
    public static func parse(bytes: [UInt8]) throws -> JSONValue {
        var b = bytes
        if b.count >= 3 && b[0] == 0xEF && b[1] == 0xBB && b[2] == 0xBF { b.removeFirst(3) }
        return try parse(String(decoding: b, as: UTF8.self))
    }

    private struct Parser {
        let b: [UInt8]
        var at = 0
        init(_ b: [UInt8]) { self.b = b }

        func fail() -> NewsroomError { NewsroomError.invalidData("The JSON is not valid.") }

        mutating func skip() {
            while at < b.count && (b[at] == 0x20 || b[at] == 0x09 || b[at] == 0x0A || b[at] == 0x0D) { at += 1 }
        }

        mutating func value(depth: Int) throws -> JSONValue {
            if depth > 64 { throw fail() }
            guard at < b.count else { throw fail() }
            switch b[at] {
            case UInt8(ascii: "{"):
                at += 1
                var members: [JSONMember] = []
                skip()
                if at < b.count && b[at] == UInt8(ascii: "}") { at += 1; return .object([]) }
                while true {
                    skip()
                    guard at < b.count, b[at] == UInt8(ascii: "\"") else { throw fail() }
                    let key = try string()
                    skip()
                    guard at < b.count, b[at] == UInt8(ascii: ":") else { throw fail() }
                    at += 1
                    skip()
                    members.append(JSONMember(key, try value(depth: depth + 1)))
                    skip()
                    guard at < b.count else { throw fail() }
                    if b[at] == UInt8(ascii: ",") { at += 1; continue }
                    if b[at] == UInt8(ascii: "}") { at += 1; return .object(members) }
                    throw fail()
                }
            case UInt8(ascii: "["):
                at += 1
                var items: [JSONValue] = []
                skip()
                if at < b.count && b[at] == UInt8(ascii: "]") { at += 1; return .array([]) }
                while true {
                    skip()
                    items.append(try value(depth: depth + 1))
                    skip()
                    guard at < b.count else { throw fail() }
                    if b[at] == UInt8(ascii: ",") { at += 1; continue }
                    if b[at] == UInt8(ascii: "]") { at += 1; return .array(items) }
                    throw fail()
                }
            case UInt8(ascii: "\""):
                return .string(try string())
            case UInt8(ascii: "t"):
                try literal("true"); return .bool(true)
            case UInt8(ascii: "f"):
                try literal("false"); return .bool(false)
            case UInt8(ascii: "n"):
                try literal("null"); return .null
            default:
                return try number()
            }
        }

        mutating func literal(_ word: String) throws {
            let w = Array(word.utf8)
            guard at + w.count <= b.count, Array(b[at..<(at + w.count)]) == w else { throw fail() }
            at += w.count
        }

        mutating func number() throws -> JSONValue {
            let start = at
            var isFloat = false
            if at < b.count && b[at] == UInt8(ascii: "-") { at += 1 }
            guard at < b.count, (0x30...0x39).contains(b[at]) else { throw fail() }
            while at < b.count {
                let c = b[at]
                if (0x30...0x39).contains(c) { at += 1; continue }
                if c == UInt8(ascii: ".") || c == UInt8(ascii: "e") || c == UInt8(ascii: "E") || c == UInt8(ascii: "+") || c == UInt8(ascii: "-") {
                    isFloat = true
                    at += 1
                    continue
                }
                break
            }
            let text = String(decoding: b[start..<at], as: UTF8.self)
            if !isFloat, let i = Int64(text) { return .int(i) }
            guard let d = Double(text) else { throw fail() }
            return .double(d)
        }

        mutating func hex4() throws -> UInt16 {
            guard at + 4 <= b.count else { throw fail() }
            var v: UInt16 = 0
            for _ in 0..<4 {
                let c = b[at]
                at += 1
                let d: UInt16
                switch c {
                case 0x30...0x39: d = UInt16(c - 0x30)
                case 0x41...0x46: d = UInt16(c - 0x41 + 10)
                case 0x61...0x66: d = UInt16(c - 0x61 + 10)
                default: throw fail()
                }
                v = v << 4 | d
            }
            return v
        }

        mutating func string() throws -> String {
            at += 1  // opening quote
            var units: [UInt16] = []
            var raw: [UInt8] = []
            func flush() {
                if !raw.isEmpty {
                    units.append(contentsOf: String(decoding: raw, as: UTF8.self).utf16)
                    raw.removeAll()
                }
            }
            while true {
                guard at < b.count else { throw fail() }
                let c = b[at]
                if c == UInt8(ascii: "\"") { at += 1; break }
                if c == UInt8(ascii: "\\") {
                    flush()
                    at += 1
                    guard at < b.count else { throw fail() }
                    let e = b[at]
                    at += 1
                    switch e {
                    case UInt8(ascii: "\""): units.append(0x22)
                    case UInt8(ascii: "\\"): units.append(0x5C)
                    case UInt8(ascii: "/"): units.append(0x2F)
                    case UInt8(ascii: "b"): units.append(0x08)
                    case UInt8(ascii: "f"): units.append(0x0C)
                    case UInt8(ascii: "n"): units.append(0x0A)
                    case UInt8(ascii: "r"): units.append(0x0D)
                    case UInt8(ascii: "t"): units.append(0x09)
                    case UInt8(ascii: "u"): units.append(try hex4())
                    default: throw fail()
                    }
                    continue
                }
                if c < 0x20 { throw fail() }
                raw.append(c)
                at += 1
            }
            flush()
            return DotnetText.string(units)
        }
    }
}

// ---- Building values ----------------------------------------------------------------------

extension JSONValue {
    /// An object from ordered key/value pairs.
    public static func obj(_ pairs: (String, JSONValue)...) -> JSONValue {
        .object(pairs.map { JSONMember($0.0, $0.1) })
    }

    public static func str(_ s: String) -> JSONValue { .string(s) }

    public static func strings(_ a: [String]) -> JSONValue { .array(a.map { .string($0) }) }

    public static func ints(_ a: [Int64]) -> JSONValue { .array(a.map { .int($0) }) }
}
