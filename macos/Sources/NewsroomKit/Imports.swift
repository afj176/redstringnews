// Bringing a reporter's own files into the memory (windows/Newsroom/Imports.cs, data.md 11):
// documents, spreadsheets, email, web pages, pictures and recordings. Nothing is sent
// anywhere; reading happens on this computer.
import Foundation
#if canImport(PDFKit)
import PDFKit
#endif

/// Ways of reading what has no text layer, supplied by the app: text recognition for
/// pictures and scanned pages, and the local model for speech. Any of them may be nil.
public struct Readers: Sendable {
    /// Text recognized in a picture file.
    public var picture: (@Sendable (String) async throws -> String)?
    /// Text recognized on one page (from 0) of a PDF.
    public var pdfPage: (@Sendable (String, Int) async throws -> String)?
    /// A transcript of the speech in an audio or video file.
    public var speech: (@Sendable (String, @escaping @Sendable (String) -> Void) async throws -> String)?

    public init(picture: (@Sendable (String) async throws -> String)? = nil,
                pdfPage: (@Sendable (String, Int) async throws -> String)? = nil,
                speech: (@Sendable (String, @escaping @Sendable (String) -> Void) async throws -> String)? = nil) {
        self.picture = picture
        self.pdfPage = pdfPage
        self.speech = speech
    }

    /// No text recognition and no speech.
    public static let none = Readers()
}

/// What became of one file brought in.
public struct Brought: Sendable, Equatable {
    public let path: String
    public let source: Int64
    public let note: String
    public let added: Bool
}

public enum Imports {
    public static let text = [".txt", ".md", ".markdown", ".log", ".json", ".xml", ".csv", ".tsv", ".rtf", ".srt", ".vtt"]
    public static let pages = [".html", ".htm", ".xhtml", ".mht"]
    public static let office = [".pdf", ".docx", ".xlsx", ".pptx", ".odt"]
    public static let mail = [".eml"]
    public static let pictures = [".png", ".jpg", ".jpeg", ".tif", ".tiff", ".bmp", ".gif", ".webp", ".heic"]
    public static let sound = [".wav", ".mp3", ".m4a", ".wma", ".aac", ".flac", ".ogg", ".mp4", ".mov", ".m4v", ".wmv", ".avi", ".mkv"]

    public static var supported: [String] { text + pages + office + mail + pictures + sound }

    static let maxText = 3_000_000
    static let maxFile: Int64 = 2 << 30

    /// The note for a picture read by this system's text recognition.
    public static var ocrNote: String {
        #if os(macOS)
        return "Text read by macOS text recognition; check it against the picture."
        #else
        return "Text read by Tesseract text recognition; check it against the picture."
        #endif
    }

    /// `Path.GetExtension`: from the last `.` of the file name, or "".
    static func extensionOf(_ path: String) -> String {
        let name = (path as NSString).lastPathComponent
        guard let dot = name.lastIndex(of: "."), dot != name.startIndex || name.count > 1 else { return "" }
        let ext = String(name[dot...])
        return ext == "." ? "" : ext
    }

    static func stem(_ path: String) -> String {
        let name = (path as NSString).lastPathComponent
        let ext = extensionOf(path)
        return ext.isEmpty ? name : String(name.dropLast(ext.count))
    }

    /// Hidden on this system: a dot-file, or (macOS) the hidden flag (decisions.md).
    static func isHidden(_ url: URL) -> Bool {
        if url.lastPathComponent.hasPrefix(".") { return true }
        #if os(macOS)
        if let v = try? url.resourceValues(forKeys: [.isHiddenKey]), v.isHidden == true { return true }
        #endif
        return false
    }

    /// Every supported file in the given files and folders, folders searched throughout
    /// (hidden files and folders skipped, at most 5000 per folder).
    public static func expand(_ paths: [String]) -> [String] {
        let fm = FileManager.default
        let supportedSet = Set(supported.map { DotnetText.lowerInvariant($0) })
        var files: [String] = []
        for p in paths {
            var isDir: ObjCBool = false
            guard fm.fileExists(atPath: p, isDirectory: &isDir) else { continue }
            if !isDir.boolValue {
                files.append(p)
                continue
            }
            var found: [String] = []
            var queue = [p]
            while !queue.isEmpty && found.count < 5000 {
                let dir = queue.removeFirst()
                guard let names = try? fm.contentsOfDirectory(atPath: dir) else { continue }
                var subfolders: [String] = []
                for name in names.sorted(by: { DotnetText.ordinalLess($0, $1) }) {
                    let full = (dir as NSString).appendingPathComponent(name)
                    if isHidden(URL(fileURLWithPath: full)) { continue }
                    var sub: ObjCBool = false
                    guard fm.fileExists(atPath: full, isDirectory: &sub) else { continue }
                    if sub.boolValue {
                        subfolders.append(full)
                    } else if supportedSet.contains(DotnetText.lowerInvariant(extensionOf(full))) && found.count < 5000 {
                        found.append(full)
                    }
                }
                queue += subfolders
            }
            files += found
        }
        var seen = Set<String>()
        return files.filter { seen.insert(DotnetText.upperInvariant($0)).inserted }
    }

    /// Brings files and folders in. Each file is recognised by its SHA-256 fingerprint, so a
    /// file brought in twice is stored once.
    public static func bring(_ desk: Desk, _ paths: [String], confidential: Bool, readers: Readers,
                             progress: @escaping @Sendable (String) -> Void) async throws -> [Brought] {
        let files = expand(paths)
        var results: [Brought] = []
        for (i, path) in files.enumerated() {
            try Task.checkCancellation()
            let name = (path as NSString).lastPathComponent
            progress("Bringing in \(i + 1) of \(files.count): \(name)")
            do {
                let attributes = try FileManager.default.attributesOfItem(atPath: path)
                let length = (attributes[.size] as? NSNumber)?.int64Value ?? 0
                if length > maxFile {
                    results.append(Brought(path: path, source: 0, note: "Larger than 2 GB; left out.", added: false))
                    continue
                }
                let sha = DotnetText.hexLower(try SHA256Hasher.hash(file: path))
                let known = try desk.sourceWithFingerprint(sha)
                if known > 0 {
                    results.append(Brought(path: path, source: known, note: "Already in the newsroom.", added: false))
                    continue
                }
                var (title, body, date, note) = try await read(path, readers, progress)
                if DotnetText.length(body) > maxText { body = DotnetText.prefix(body, maxText) }
                if DotnetText.length(DotnetText.trim(body)) < 20 {
                    results.append(Brought(path: path, source: 0, note: note.isEmpty ? "No readable text found." : note, added: false))
                    continue
                }
                let modified = attributes[.modificationDate] as? Date ?? Date()
                let date0 = date.isEmpty ? Clock.iso(modified) : date
                let t = DotnetText.trim(title)
                let kept = try desk.keepFile(t.isEmpty ? stem(path) : t, path, body, date0)
                try desk.setOrigin(kept.id, path, sha, confidential)
                results.append(Brought(path: path, source: kept.id, note: note, added: true))
            } catch is CancellationError {
                throw CancellationError()
            } catch {
                results.append(Brought(path: path, source: 0, note: errorMessage(error), added: false))
            }
        }
        return results
    }

    static let srtRx = Rx(#"^(\d+|WEBVTT.*|[\d:.,]+ --> [\d:.,]+.*)\r?$"#, multiline: true)
    static let titleRx = Rx(#"<title[^>]*>(.*?)</title>"#, ignoreCase: true, singleline: true)
    static let scriptRx = Rx(#"<(script|style)\b[^>]*>.*?</\1>"#, ignoreCase: true, singleline: true)

    /// The title, text, date and any note for one file.
    public static func read(_ path: String, _ readers: Readers, _ progress: @escaping @Sendable (String) -> Void) async throws -> (title: String, body: String, date: String, note: String) {
        let ext = DotnetText.lowerInvariant(extensionOf(path))
        let name = stem(path)
        if text.contains(ext) {
            var t = try Backup.readText(path)
            if ext == ".rtf" { t = rtf(t) }
            if ext == ".srt" || ext == ".vtt" { t = srtRx.replace(t, "") }
            return (name, t, "", "")
        }
        if pages.contains(ext) {
            let html = try Backup.readText(path)
            let title = titleRx.firstMatch(html)
            var body = Wire.readable(html)
            if DotnetText.length(body) < 200 { body = Wire.plain(scriptRx.replace(html, " ")) }
            return (title.map { DotnetText.trim(HTML.decode($0.group(1))) } ?? name, body, "", "")
        }
        switch ext {
        case ".pdf": return try await pdf(path, readers, progress)
        case ".docx": return try docx(path)
        case ".odt": return try odt(path)
        case ".xlsx": return (name, try xlsx(path), "", "")
        case ".pptx": return (name, try pptx(path), "", "")
        case ".eml":
            let bytes = [UInt8](try Data(contentsOf: URL(fileURLWithPath: path)))
            return email(latin1(bytes), name)
        default: break
        }
        if pictures.contains(ext) {
            guard let picture = readers.picture else { return (name, "", "", "Text recognition is not available.") }
            let t = try await picture(path)
            return (name, t, "", DotnetText.length(DotnetText.trim(t)) < 20 ? "No legible text in this picture." : ocrNote)
        }
        if sound.contains(ext) {
            guard let speech = readers.speech else {
                return (name, "", "", "Transcribing needs a model that hears audio. Choose one on the Models page.")
            }
            let t = try await speech(path, progress)
            return (name, t, "", "Transcript made by the local model; check quotes against the recording.")
        }
        return (name, "", "", "This kind of file is not supported.")
    }

    // ---- PDF ------------------------------------------------------------------------------

    static func pdf(_ path: String, _ readers: Readers, _ progress: @escaping @Sendable (String) -> Void) async throws -> (title: String, body: String, date: String, note: String) {
        let name = stem(path)
        #if canImport(PDFKit)
        guard let document = PDFDocument(url: URL(fileURLWithPath: path)) else {
            throw NewsroomError.invalidData("This PDF file cannot be read.")
        }
        var title = name
        var date = ""
        let info = document.documentAttributes ?? [:]
        if let t = info[PDFDocumentAttribute.titleAttribute] as? String, DotnetText.length(t) > 3, !DotnetText.containsIgnoreCase(t, "Microsoft Word") {
            title = DotnetText.trim(t)
        }
        if let created = info[PDFDocumentAttribute.creationDateAttribute] as? Date { date = Clock.iso(created) }
        let count = document.pageCount
        var pageTexts: [String] = []
        for i in 0..<count {
            try Task.checkCancellation()
            pageTexts.append(document.page(at: i)?.string ?? "")
        }
        // Pages with no text layer are scans: read them with text recognition.
        var scanned = 0
        for i in pageTexts.indices where DotnetText.length(DotnetText.trim(pageTexts[i])) < 25 {
            guard let reader = readers.pdfPage else { continue }
            progress("Reading scanned page \(i + 1) of \(count) of \(name)")
            pageTexts[i] = try await reader(path, i)
            scanned += 1
        }
        let body = pageTexts.enumerated().map { "[Page \($0.offset + 1)]\n\(DotnetText.trim($0.element))" }.joined(separator: "\n\n")
        let note = scanned == 0 ? "" : "\(scanned) scanned page\(scanned == 1 ? "" : "s") read by text recognition; check quotes against the original."
        return (title, body, date, note)
        #else
        return (name, "", "", "This kind of file is not supported.")
        #endif
    }

    // ---- Office files ---------------------------------------------------------------------

    static func part(_ zip: ZipReader, _ name: String) throws -> XElement? {
        guard let e = zip.entry(name) else { return nil }
        return try XML.load(try zip.read(e))
    }

    static func words(_ e: XElement, _ ns: String) -> String {
        e.descendants.filter { $0.localName == "t" && $0.namespace == ns }.map(\.value).joined()
    }

    static let wordNS = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
    static let sheetNS = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
    static let drawingNS = "http://schemas.openxmlformats.org/drawingml/2006/main"

    static func docx(_ path: String) throws -> (title: String, body: String, date: String, note: String) {
        let zip = try ZipReader(path: path)
        defer { zip.close() }
        guard let doc = try part(zip, "word/document.xml") else { throw NewsroomError.invalidData("This Word file has no document.") }
        // XDocument.Descendants includes the root when it matches.
        let paragraphs = ([doc] + doc.descendants).filter { $0.localName == "p" && $0.namespace == wordNS }
            .map { words($0, wordNS) }.filter { !DotnetText.trim($0).isEmpty }
        let core = try part(zip, "docProps/core.xml")
        let all = core.map { [$0] + $0.descendants } ?? []
        let title = all.first { $0.localName == "title" }?.value ?? ""
        let created = all.first { $0.localName == "created" }?.value ?? ""
        return (DotnetText.length(title) > 3 ? title : stem(path), paragraphs.joined(separator: "\n"), created, "")
    }

    static func odt(_ path: String) throws -> (title: String, body: String, date: String, note: String) {
        let zip = try ZipReader(path: path)
        defer { zip.close() }
        guard let doc = try part(zip, "content.xml") else { throw NewsroomError.invalidData("This document has no content.") }
        let paragraphs = ([doc] + doc.descendants).filter { $0.localName == "p" || $0.localName == "h" }
            .map(\.value).filter { !DotnetText.trim($0).isEmpty }
        return (stem(path), paragraphs.joined(separator: "\n"), "", "")
    }

    static let sheetRx = Rx(#"^xl/worksheets/sheet\d+\.xml$"#)
    static let slideRx = Rx(#"^ppt/slides/slide\d+\.xml$"#)
    static let digitsRx = Rx(#"\d+"#)

    static func numbered(_ zip: ZipReader, _ rx: Rx) -> [ZipEntry] {
        let list = zip.entries.filter { rx.isMatch($0.name) }
        return Desk.stableAscending(list) { Int(digitsRx.firstMatch($0.name)?.value ?? "") ?? 0 }
    }

    static func xlsx(_ path: String) throws -> String {
        let zip = try ZipReader(path: path)
        defer { zip.close() }
        let shared = try part(zip, "xl/sharedStrings.xml")?.elements("si", sheetNS).map { words($0, sheetNS) } ?? []
        let workbook = try part(zip, "xl/workbook.xml")
        let names = workbook.map { ([$0] + $0.descendants).filter { $0.localName == "sheet" && $0.namespace == sheetNS }.map { $0.attribute("name") ?? "Sheet" } } ?? []
        var output = TextBuilder()
        let sheets = numbered(zip, sheetRx)
        var rows = 0
        var n = 0
        while n < sheets.count && rows < 50_000 {
            output.appendLine("[Sheet: \(n < names.count ? names[n] : "Sheet \(n + 1)")]")
            let sheet = try part(zip, sheets[n].name)
            for row in sheet.map({ ([$0] + $0.descendants).filter { $0.localName == "row" && $0.namespace == sheetNS } }) ?? [] {
                let cells = row.elements("c", sheetNS).map { c -> String in
                    let type = c.attribute("t")
                    let v = c.element("v", sheetNS)?.value ?? ""
                    if type == "s", let i = Int(DotnetText.trim(v)), i >= 0, i < shared.count { return shared[i] }
                    if type == "inlineStr" { return words(c, sheetNS) }
                    return v
                }
                let line = cells.joined(separator: "\t")
                if !DotnetText.trim(line).isEmpty {
                    output.appendLine(line)
                    rows += 1
                }
            }
            n += 1
        }
        return output.text
    }

    static func pptx(_ path: String) throws -> String {
        let zip = try ZipReader(path: path)
        defer { zip.close() }
        var output = TextBuilder()
        var n = 1
        for slide in numbered(zip, slideRx) {
            let doc = try part(zip, slide.name)
            let paragraphs = doc.map { ([$0] + $0.descendants).filter { $0.localName == "p" && $0.namespace == drawingNS }.map { words($0, drawingNS) }.filter { !DotnetText.trim($0).isEmpty } } ?? []
            output.appendLine("[Slide \(n)]")
            n += 1
            for p in paragraphs { output.appendLine(p) }
        }
        return output.text
    }

    static let parRx = Rx(#"\\par[d]?"#)
    static let hexEscapeRx = Rx(#"\\'([0-9a-f]{2})"#)
    static let rtfControlRx = Rx(#"\{\\\*[^{}]*\}|\\[a-z]+-?\d* ?|[{}]"#)

    static func rtf(_ rtf: String) -> String {
        var text = parRx.replace(rtf, "\n")
        text = hexEscapeRx.replace(text) { m in DotnetText.string([UInt16(m.group(1), radix: 16) ?? 0x3F]) }
        text = rtfControlRx.replace(text, "")
        return text
    }

    // ---- Email ----------------------------------------------------------------------------

    /// `Encoding.Latin1.GetString`: each byte is one character.
    static func latin1(_ bytes: [UInt8]) -> String {
        DotnetText.string(bytes.map { UInt16($0) })
    }

    /// `Encoding.Latin1.GetBytes`: characters above U+00FF become `?`.
    static func latin1Bytes(_ s: String) -> [UInt8] {
        s.utf16.map { $0 > 0xFF ? 0x3F : UInt8($0) }
    }

    static let commentRx = Rx(#"\s*\(.*\)\s*$"#)

    /// Reads a saved email: who wrote to whom and when, then the readable body.
    public static func email(_ raw: String, _ fallback: String) -> (title: String, body: String, date: String, note: String) {
        let (headers, body) = splitHeaders(raw)
        func h(_ name: String) -> String { words(headers.value(DotnetText.lowerInvariant(name)) ?? "") }
        let text = bodyText(headers, body)
        var date = ""
        let dateHeader = commentRx.replace(h("Date"), "")
        if let iso = Clock.offsetToIso(dateHeader) { date = iso }
        let head = "From: \(h("From"))\nTo: \(h("To"))\n" + (h("Cc").isEmpty ? "" : "Cc: \(h("Cc"))\n") + "Date: \(h("Date"))\nSubject: \(h("Subject"))\n\n"
        let subject = h("Subject")
        return (subject.isEmpty ? fallback : subject, head + DotnetText.trim(text), date, "")
    }

    /// Headers in the order first seen (a `Dictionary<string,string>`; a repeated header
    /// replaces the value).
    struct HeaderMap {
        var keys: [String] = []
        var values: [String: String] = [:]
        func value(_ k: String) -> String? { values[k] }
        func has(_ k: String) -> Bool { values[k] != nil }
        mutating func set(_ k: String, _ v: String) {
            if values[k] == nil { keys.append(k) }
            values[k] = v
        }
    }

    static func splitHeaders(_ raw: String) -> (HeaderMap, String) {
        let text = DotnetText.replace(raw, "\r\n", "\n")
        let u = Array(text.utf16)
        let split = DotnetText.indexOfOrdinal(u, Array("\n\n".utf16))
        let head = split < 0 ? text : DotnetText.string(u[..<split])
        let body = split < 0 ? "" : DotnetText.string(u[(split + 2)...])
        var headers = HeaderMap()
        var last: String? = nil
        for line in DotnetText.split(head, "\n") {
            let lu = Array(line.utf16)
            if !lu.isEmpty && DotnetText.isWhiteSpace(lu[0]), let l = last {
                headers.set(l, (headers.value(l) ?? "") + " " + DotnetText.trim(line))
            } else if let colon = lu.firstIndex(of: 0x3A), colon > 0 {
                let key = DotnetText.lowerInvariant(DotnetText.trim(DotnetText.string(lu[..<colon])))
                last = key
                headers.set(key, DotnetText.trim(DotnetText.string(lu[(colon + 1)...])))
            }
        }
        return (headers, body)
    }

    static let boundaryRx = Rx(#"boundary="?([^";]+)"?"#, ignoreCase: true)
    static let attachmentRx = Rx(#"(?:file)?name\*?="?([^";]+)"?"#, ignoreCase: true)
    static let charsetRx = Rx(#"charset="?([\w-]+)"#, ignoreCase: true)
    static let breakRx = Rx(#"<(br|p|div|tr)\b[^>]*>"#, ignoreCase: true)
    static let anySpaceRx = Rx(#"\s"#)

    static func bodyText(_ headers: HeaderMap, _ body: String) -> String {
        let type = headers.value("content-type") ?? "text/plain"
        let boundary = boundaryRx.firstMatch(type)
        if DotnetText.startsWithIgnoreCase(type, "multipart/"), let boundary {
            let separator = "--" + boundary.group(1)
            let parts = splitOn(body, separator)
                .map { DotnetText.trimStart($0, "\n") }
                .filter { !$0.isEmpty && !$0.hasPrefix("--") }
                .map { splitHeaders($0) }
            let plain = parts.first { DotnetText.startsWithIgnoreCase($0.0.value("content-type") ?? "text/plain", "text/plain") && !$0.0.has("content-disposition") }
            let html = parts.first { DotnetText.startsWithIgnoreCase($0.0.value("content-type") ?? "", "text/html") }
            let nested = parts.first { DotnetText.startsWithIgnoreCase($0.0.value("content-type") ?? "", "multipart/") }
            let attachments = parts.compactMap { p -> String? in
                let m = attachmentRx.firstMatch((p.0.value("content-disposition") ?? "") + " " + (p.0.value("content-type") ?? ""))
                return m.map { words($0.group(1)) }
            }
            let main = plain.map { bodyText($0.0, $0.1) } ?? nested.map { bodyText($0.0, $0.1) } ?? html.map { bodyText($0.0, $0.1) } ?? ""
            return main + (attachments.isEmpty ? "" : "\n\nAttachments: " + attachments.joined(separator: ", "))
        }
        let encoding = DotnetText.lowerInvariant(headers.value("content-transfer-encoding") ?? "")
        let charset = charsetRx.firstMatch(type)
        let bytes: [UInt8]
        switch encoding {
        case "base64": bytes = tryBase64(body)
        case "quoted-printable": bytes = quotedPrintable(body)
        default: bytes = latin1Bytes(body)
        }
        let text = decode(bytes, charset?.group(1) ?? "utf-8")
        return DotnetText.startsWithIgnoreCase(type, "text/html") ? Wire.plain(breakRx.replace(text, "\n")) : text
    }

    /// `string.Split(string)`: every occurrence, empty pieces kept.
    static func splitOn(_ s: String, _ sep: String) -> [String] {
        let a = Array(s.utf16), p = Array(sep.utf16)
        if p.isEmpty { return [s] }
        var parts: [String] = []
        var start = 0
        var at = DotnetText.indexOfOrdinal(a, p, from: 0)
        while at >= 0 {
            parts.append(DotnetText.string(a[start..<at]))
            start = at + p.count
            at = DotnetText.indexOfOrdinal(a, p, from: start)
        }
        parts.append(DotnetText.string(a[start...]))
        return parts
    }

    static func tryBase64(_ s: String) -> [UInt8] {
        let clean = anySpaceRx.replace(s, "")
        if let d = Data(base64Encoded: clean) { return [UInt8](d) }
        return latin1Bytes(s)
    }

    static let softBreakRx = Rx("=\r?\n")

    static func isHex(_ c: UInt16) -> Bool {
        (0x30...0x39).contains(c) || (0x41...0x46).contains(c) || (0x61...0x66).contains(c)
    }

    static func quotedPrintable(_ input: String) -> [UInt8] {
        let s = Array(softBreakRx.replace(input, "").utf16)
        var bytes: [UInt8] = []
        bytes.reserveCapacity(s.count)
        var i = 0
        while i < s.count {
            if s[i] == 0x3D && i + 2 < s.count && isHex(s[i + 1]) && isHex(s[i + 2]) {
                bytes.append(UInt8(DotnetText.string([s[i + 1], s[i + 2]]), radix: 16)!)
                i += 3
            } else {
                bytes.append(UInt8(truncatingIfNeeded: s[i]))
                i += 1
            }
        }
        return bytes
    }

    /// `Encoding.GetEncoding(charset).GetString(bytes)`, falling back to UTF-8 for a charset
    /// .NET does not know.
    static func decode(_ bytes: [UInt8], _ charset: String) -> String {
        let name = DotnetText.lowerInvariant(charset)
        let data = Data(bytes)
        func utf8() -> String { String(decoding: bytes, as: UTF8.self) }
        switch name {
        case "utf-8", "utf8": return utf8()
        case "us-ascii", "ascii", "ansi_x3.4-1968":
            return DotnetText.string(bytes.map { $0 < 0x80 ? UInt16($0) : 0x3F })
        case "iso-8859-1", "latin1", "iso_8859-1", "l1", "cp819", "ibm819":
            return latin1(bytes)
        case "utf-16", "utf-16le", "unicode":
            return String(decoding: stride(from: 0, to: bytes.count - 1, by: 2).map { UInt16(bytes[$0]) | UInt16(bytes[$0 + 1]) << 8 }, as: UTF16.self)
        case "utf-16be", "unicodefffe":
            return String(decoding: stride(from: 0, to: bytes.count - 1, by: 2).map { UInt16(bytes[$0]) << 8 | UInt16(bytes[$0 + 1]) }, as: UTF16.self)
        default:
            let table: [String: String.Encoding] = [
                "windows-1252": .windowsCP1252, "cp1252": .windowsCP1252, "x-cp1252": .windowsCP1252,
                "windows-1250": .windowsCP1250, "windows-1251": .windowsCP1251, "windows-1253": .windowsCP1253,
                "windows-1254": .windowsCP1254, "iso-8859-2": .isoLatin2, "shift_jis": .shiftJIS, "sjis": .shiftJIS,
                "euc-jp": .japaneseEUC, "iso-2022-jp": .iso2022JP, "macintosh": .macOSRoman,
            ]
            if let enc = table[name], let s = String(data: data, encoding: enc) { return s }
            if name == "windows-1252" || name == "cp1252" || name == "x-cp1252" {
                // Code page 1252 maps every byte; Foundation refuses the five unassigned ones.
                return DotnetText.string(bytes.map { cp1252[Int($0)] })
            }
            return utf8()
        }
    }

    static let cp1252: [UInt16] = {
        var t = (0..<256).map { UInt16($0) }
        let high: [UInt16] = [0x20AC, 0x81, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0x8D, 0x017D, 0x8F,
                              0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x9D, 0x017E, 0x0178]
        for (i, v) in high.enumerated() { t[0x80 + i] = v }
        return t
    }()

    static let encodedWordRx = Rx(#"=\?([\w-]+)\?([BbQq])\?([^?]*)\?=\s*"#)

    /// Decodes header words like `=?utf-8?B?...?=` and `=?iso-8859-1?Q?...?=`.
    static func words(_ header: String) -> String {
        encodedWordRx.replace(header) { m in
            let data = DotnetText.upperInvariant(m.group(2)) == "B"
                ? tryBase64(m.group(3))
                : quotedPrintable(m.group(3).replacingOccurrences(of: "_", with: " "))
            return decode(data, m.group(1))
        }
    }
}

// ---- Transcription helpers (windows/RedString/Readers.cs) --------------------------------

/// The parts of transcribing a recording that do not depend on the system: 16 kHz mono
/// 16-bit PCM is cut into half-minute pieces, near-silent pieces are skipped, and each piece
/// is sent to the model as a small WAV file. The models code supplies `describe`.
public enum Transcription {
    public static let second = 16000 * 2
    public static let piece = 30 * second

    /// The sound data of a WAV file.
    public static func samples(_ wav: [UInt8]) throws -> [UInt8] {
        var at = 12
        while at + 8 <= wav.count {
            let id = String(decoding: wav[at..<(at + 4)], as: UTF8.self)
            let size = Int(Int32(bitPattern: UInt32(wav[at + 4]) | UInt32(wav[at + 5]) << 8 | UInt32(wav[at + 6]) << 16 | UInt32(wav[at + 7]) << 24))
            if id == "data" {
                let n = max(0, min(size, wav.count - at - 8))
                return Array(wav[(at + 8)..<(at + 8 + n)])
            }
            if size < 0 { break }
            at += 8 + size + (size & 1)
        }
        throw NewsroomError.invalidData("The converted recording has no sound data.")
    }

    /// Root-mean-square of every 32nd sample.
    public static func loudness(_ pcm: ArraySlice<UInt8>) -> Double {
        var sum = 0.0
        var n = 0
        var i = pcm.startIndex
        while i + 1 < pcm.endIndex {
            let s = Int16(bitPattern: UInt16(pcm[i]) | UInt16(pcm[i + 1]) << 8)
            sum += Double(s) * Double(s)
            n += 1
            i += 64
        }
        return n == 0 ? 0 : (sum / Double(n)).squareRoot()
    }

    /// A 16 kHz mono 16-bit WAV file around PCM bytes.
    public static func wave(_ pcm: ArraySlice<UInt8>) -> [UInt8] {
        func le32(_ v: Int) -> [UInt8] { let u = UInt32(truncatingIfNeeded: v); return [UInt8(u & 0xFF), UInt8((u >> 8) & 0xFF), UInt8((u >> 16) & 0xFF), UInt8(u >> 24)] }
        func le16(_ v: Int) -> [UInt8] { [UInt8(v & 0xFF), UInt8((v >> 8) & 0xFF)] }
        var w: [UInt8] = Array("RIFF".utf8) + le32(36 + pcm.count) + Array("WAVEfmt ".utf8)
        w += le32(16) + le16(1) + le16(1) + le32(16000) + le32(32000) + le16(2) + le16(16)
        w += Array("data".utf8) + le32(pcm.count)
        w += pcm
        return w
    }

    /// Transcribes PCM piece by piece: `[mm:ss] text` lines (CRLF), silence skipped.
    public static func transcribe(_ pcm: [UInt8], progress: @escaping @Sendable (String) -> Void,
                                  describe: (String, [UInt8]) async throws -> String) async throws -> String {
        var text = TextBuilder()
        let pieces = (pcm.count + piece - 1) / piece
        for i in 0..<pieces {
            try Task.checkCancellation()
            progress("Transcribing \(i + 1) of \(pieces)")
            let start = i * piece
            let chunk = pcm[start..<min(pcm.count, start + piece)]
            // Skip near-silence rather than asking the model to imagine words.
            if loudness(chunk) < 120 { continue }
            let said = try await describe("audio/wav", wave(chunk))
            let seconds = i * 30
            text.appendLine("[\(DotnetText.pad(seconds / 60, 2)):\(DotnetText.pad(seconds % 60, 2))] \(DotnetText.trim(said))")
        }
        return text.text
    }
}
