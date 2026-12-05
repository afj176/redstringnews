// The HTTP clients behind the wire and research (research.md 1.2 and 2): URLSession with
// redirects followed by hand, so the .NET rules hold on every OS — at most N redirects, never
// from HTTPS to HTTP, and (for research) every hop's host checked against the private-address
// guard before it is contacted. Errors become the C# exception types: `NewsroomError.http`
// (HttpRequestException), `.timeout` (TaskCanceledException from HttpClient.Timeout) and
// `CancellationError` when the caller's task is cancelled.
import Foundation
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif
#if canImport(Glibc)
import Glibc
#elseif canImport(Musl)
import Musl
#elseif canImport(Darwin)
import Darwin
#endif

/// A value behind a lock, for the process-wide state research keeps (pacing, resting, cache).
final class Locked<T>: @unchecked Sendable {
    private var value: T
    private let lock = NSLock()
    init(_ value: T) { self.value = value }
    func with<R>(_ body: (inout T) throws -> R) rethrows -> R {
        lock.lock()
        defer { lock.unlock() }
        return try body(&value)
    }
}

/// A string compared unit by unit, as .NET compares strings (ordinal), for sets and keys.
struct Units: Hashable, Sendable {
    let u: [UInt16]
    init(_ s: String) { u = Array(s.utf16) }
}

/// A key for `StringComparer.OrdinalIgnoreCase`.
struct FoldedUnits: Hashable, Sendable {
    let u: [UInt16]
    init(_ s: String) { u = Array(DotnetText.upperInvariant(s).utf16) }
}

/// One request: method, address, headers and an optional body.
struct HttpRequest: Sendable {
    var method: String
    var url: WebAddress
    var headers: [(String, String)] = []
    var body: [UInt8]? = nil

    init(_ method: String, _ url: WebAddress, headers: [(String, String)] = [], body: [UInt8]? = nil) {
        self.method = method
        self.url = url
        self.headers = headers
        self.body = body
    }

    /// `new HttpRequestMessage(method, string)`: the address must be absolute.
    init(_ method: String, _ url: String, headers: [(String, String)] = [], body: [UInt8]? = nil) throws {
        guard let u = WebAddress.parse(url) else {
            throw NewsroomError.http("Invalid URI: The format of the URI could not be determined.")
        }
        self.init(method, u, headers: headers, body: body)
    }

    /// `FormUrlEncodedContent`: `EscapeDataString` with `%20` written as `+`.
    static func form(_ fields: [(String, String)]) -> [UInt8] {
        Array(fields.map { Http.escapeData($0.0).replacingOccurrences(of: "%20", with: "+") + "=" + Http.escapeData($0.1).replacingOccurrences(of: "%20", with: "+") }
            .joined(separator: "&").utf8)
    }
}

/// An answer: status, headers (names lower case), the whole body and the final address.
struct HttpResponse: Sendable {
    let status: Int
    let headers: [String: String]
    let body: [UInt8]
    let url: WebAddress

    var success: Bool { status >= 200 && status <= 299 }

    /// `Content-Type` without parameters, as sent (`MediaType`), or "".
    var mediaType: String {
        guard let t = headers["content-type"] else { return "" }
        return DotnetText.trim(DotnetText.split(t, ";")[0])
    }

    /// The `charset` parameter of `Content-Type`, unquoted, or nil.
    var charset: String? {
        guard let t = headers["content-type"] else { return nil }
        for part in DotnetText.split(t, ";").dropFirst() {
            let kv = DotnetText.splitOnce(DotnetText.trim(part), "=")
            if kv.count == 2 && DotnetText.lowerInvariant(DotnetText.trim(kv[0])) == "charset" {
                return DotnetText.trim(DotnetText.trim(kv[1]), "\"")
            }
        }
        return nil
    }

    /// `Retry-After` as a wait: delta seconds, or an HTTP date minus now. Nil without one.
    var retryAfter: TimeInterval? {
        guard let v = headers["retry-after"].map(DotnetText.trim), !v.isEmpty else { return nil }
        if let s = Int(v) { return TimeInterval(s) }
        if let p = Clock.parse(v), let d = p.date(assume: Clock.utc) { return d.timeIntervalSinceNow }
        return nil
    }

    /// `ReadAsStringAsync`: the charset of Content-Type, else a byte-order mark, else UTF-8.
    var text: String { Http.decode(body, charset) }
}

/// Configuration of one client (`HttpClient` with its handler).
struct HttpClientOptions: Sendable {
    var userAgent: String
    var acceptLanguage: String? = nil
    var timeout: TimeInterval
    var maxBytes: Int
    var maxRedirects: Int
    /// Refuse hosts that resolve to private, loopback or link-local addresses.
    var guardAddresses: Bool
    /// Use the system proxy (the wire) or none (research).
    var systemProxy: Bool
}

final class HttpClient: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
    let options: HttpClientOptions
    private var session: URLSession!

    init(_ options: HttpClientOptions) {
        self.options = options
        super.init()
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest = options.timeout
        config.timeoutIntervalForResource = options.timeout
        config.httpShouldSetCookies = false
        config.httpCookieAcceptPolicy = .never
        config.urlCache = nil
        config.requestCachePolicy = .reloadIgnoringLocalCacheData
        if !options.systemProxy { config.connectionProxyDictionary = [:] }
        session = URLSession(configuration: config, delegate: self, delegateQueue: nil)
    }

    // Redirects are followed by `send`, so each hop is checked; URLSession hands back the 3xx.
    #if canImport(FoundationNetworking)
    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
        completionHandler(nil)
    }
    #else
    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest, completionHandler: @escaping @Sendable (URLRequest?) -> Void) {
        completionHandler(nil)
    }
    #endif

    var timeoutMessage: String {
        "The request was canceled due to the configured HttpClient.Timeout of \(Int(options.timeout)) seconds elapsing."
    }

    /// Sends a request, following redirects the way .NET's handler does, and reads the whole body.
    func send(_ request: HttpRequest) async throws -> HttpResponse {
        let deadline = Date().addingTimeInterval(options.timeout)
        var current = request
        var redirects = 0
        while true {
            try Task.checkCancellation()
            if options.guardAddresses { try await Http.guardHost(current.url) }
            let left = deadline.timeIntervalSinceNow
            if left <= 0 { throw NewsroomError.timeout(timeoutMessage) }
            let response = try await exchange(current, timeout: left)
            guard [300, 301, 302, 303, 307, 308].contains(response.status),
                  let location = response.headers["location"], redirects < options.maxRedirects,
                  let next = Http.resolve(current.url, location), next.scheme == "http" || next.scheme == "https",
                  !(current.url.scheme == "https" && next.scheme == "http")
            else { return response }
            redirects += 1
            var follow = current
            follow.url = next.withoutFragment
            if response.status == 303 && current.method != "HEAD" || (response.status <= 302 && current.method == "POST") {
                follow.method = "GET"
                follow.body = nil
                follow.headers = current.headers.filter { DotnetText.lowerInvariant($0.0) != "content-type" }
            }
            current = follow
        }
    }

    private func exchange(_ request: HttpRequest, timeout: TimeInterval) async throws -> HttpResponse {
        guard let url = URL(string: request.url.absoluteUri) else {
            throw NewsroomError.http("Invalid URI: The format of the URI could not be determined.")
        }
        var r = URLRequest(url: url)
        r.httpMethod = request.method
        r.timeoutInterval = timeout
        r.setValue(options.userAgent, forHTTPHeaderField: "User-Agent")
        if let language = options.acceptLanguage { r.setValue(language, forHTTPHeaderField: "Accept-Language") }
        for (name, value) in request.headers { r.setValue(value, forHTTPHeaderField: name) }
        if let body = request.body { r.httpBody = Data(body) }
        let box = Locked<URLSessionDataTask?>(nil)
        let (data, response): (Data, URLResponse) = try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (k: CheckedContinuation<(Data, URLResponse), Error>) in
                let task = session.dataTask(with: r) { data, response, error in
                    if let error {
                        k.resume(throwing: error)
                    } else if let response {
                        k.resume(returning: (data ?? Data(), response))
                    } else {
                        k.resume(throwing: URLError(.badServerResponse))
                    }
                }
                box.with { $0 = task }
                task.resume()
            }
        } onCancel: {
            box.with { $0?.cancel() }
        }
        guard let http = response as? HTTPURLResponse else { throw NewsroomError.http("The server did not answer with HTTP.") }
        var headers: [String: String] = [:]
        for (k, v) in http.allHeaderFields {
            if let k = k as? String { headers[DotnetText.lowerInvariant(k)] = "\(v)" }
        }
        if data.count > options.maxBytes {
            throw NewsroomError.http("Cannot write more bytes to the buffer than the configured maximum buffer size: \(options.maxBytes).")
        }
        return HttpResponse(status: http.statusCode, headers: headers, body: [UInt8](data), url: request.url)
    }

    /// Sends, turning transport failures into the .NET exception types.
    func fetch(_ request: HttpRequest) async throws -> HttpResponse {
        do {
            return try await send(request)
        } catch let e as URLError {
            if Task.isCancelled || e.code == .cancelled { throw CancellationError() }
            if e.code == .timedOut { throw NewsroomError.timeout(timeoutMessage) }
            throw NewsroomError.http(e.localizedDescription)
        }
    }
}

enum Http {
    // ---- Escaping ---------------------------------------------------------------------

    /// `Uri.EscapeDataString`: UTF-8, everything but `A–Z a–z 0–9 - _ . ~` percent-encoded.
    static func escapeData(_ s: String) -> String {
        let hex = Array("0123456789ABCDEF".utf8)
        var out: [UInt8] = []
        for b in s.utf8 {
            switch b {
            case 0x41...0x5A, 0x61...0x7A, 0x30...0x39, 0x2D, 0x5F, 0x2E, 0x7E: out.append(b)
            default: out += [0x25, hex[Int(b >> 4)], hex[Int(b & 15)]]
            }
        }
        return String(decoding: out, as: UTF8.self)
    }

    /// `Uri.UnescapeDataString`: percent-escapes decoded as UTF-8; text that does not decode
    /// is left as it was.
    static func unescapeData(_ s: String) -> String {
        if !s.contains("%") { return s }
        return s.removingPercentEncoding ?? s
    }

    // ---- Addresses --------------------------------------------------------------------

    /// `new Uri(base, relative)`: an absolute address, or a reference resolved against `base`
    /// (RFC 3986). Nil when it cannot be read.
    static func resolve(_ base: WebAddress, _ reference: String) -> WebAddress? {
        let ref = DotnetText.trim(reference)
        if let colon = ref.firstIndex(of: ":") {
            let delimiter = ref.firstIndex(where: { $0 == "/" || $0 == "?" || $0 == "#" }) ?? ref.endIndex
            let scheme = ref[..<colon]
            if colon < delimiter, let first = scheme.unicodeScalars.first, first.isASCII, CharacterSet.letters.contains(first),
               scheme.unicodeScalars.allSatisfy({ $0.isASCII && (CharacterSet.alphanumerics.contains($0) || "+-.".unicodeScalars.contains($0)) }) {
                if let absolute = WebAddress.parse(ref) { return absolute }
                // "http:path" relative to an http base, or another scheme we cannot read.
                if scheme.lowercased() != base.scheme { return nil }
                return resolve(base, String(ref[ref.index(after: colon)...]))
            }
        }
        let origin = base.scheme + "://" + (base.userInfo.isEmpty ? "" : base.userInfo + "@") + base.host + (base.port.map { ":\($0)" } ?? "")
        if ref.hasPrefix("//") || ref.hasPrefix("\\\\") { return WebAddress.parse(base.scheme + ":" + ref) }
        if ref.isEmpty { return WebAddress.parse(origin + base.path + base.query) }
        if ref.hasPrefix("#") { return WebAddress.parse(origin + base.path + base.query + ref) }
        if ref.hasPrefix("?") { return WebAddress.parse(origin + base.path + ref) }
        if ref.hasPrefix("/") || ref.hasPrefix("\\") { return WebAddress.parse(origin + ref) }
        let dir = base.path.lastIndex(of: "/").map { String(base.path[...$0]) } ?? "/"
        return WebAddress.parse(origin + dir + ref)
    }

    /// The addresses a host name resolves to (textual), or the address itself.
    static func lookup(_ host: String) async throws -> [String] {
        let name = host.hasPrefix("[") && host.hasSuffix("]") ? String(host.dropFirst().dropLast()) : host
        return try await withCheckedThrowingContinuation { k in
            DispatchQueue.global().async {
                var hints = addrinfo()
                hints.ai_family = AF_UNSPEC
                #if canImport(Glibc) || canImport(Musl)
                hints.ai_socktype = Int32(SOCK_STREAM.rawValue)
                #else
                hints.ai_socktype = SOCK_STREAM
                #endif
                var list: UnsafeMutablePointer<addrinfo>? = nil
                let rc = getaddrinfo(name, nil, &hints, &list)
                if rc != 0 {
                    let reason = String(cString: gai_strerror(rc))
                    k.resume(throwing: NewsroomError.http(reason))
                    return
                }
                var out: [String] = []
                var node = list
                while let n = node {
                    var buffer = [CChar](repeating: 0, count: Int(INET6_ADDRSTRLEN) + 1)
                    if n.pointee.ai_family == AF_INET, let sa = n.pointee.ai_addr {
                        sa.withMemoryRebound(to: sockaddr_in.self, capacity: 1) { p in
                            var a = p.pointee.sin_addr
                            _ = inet_ntop(AF_INET, &a, &buffer, socklen_t(buffer.count))
                        }
                        out.append(String(decoding: buffer.prefix(while: { $0 != 0 }).map { UInt8(bitPattern: $0) }, as: UTF8.self))
                    } else if n.pointee.ai_family == AF_INET6, let sa = n.pointee.ai_addr {
                        sa.withMemoryRebound(to: sockaddr_in6.self, capacity: 1) { p in
                            var a = p.pointee.sin6_addr
                            _ = inet_ntop(AF_INET6, &a, &buffer, socklen_t(buffer.count))
                        }
                        out.append(String(decoding: buffer.prefix(while: { $0 != 0 }).map { UInt8(bitPattern: $0) }, as: UTF8.self))
                    }
                    node = n.pointee.ai_next
                }
                freeaddrinfo(list)
                k.resume(returning: out)
            }
        }
    }

    /// The research guard (research.md 2.2): every address of the host must be public.
    static func guardHost(_ url: WebAddress) async throws {
        let port = url.port ?? (url.scheme == "https" ? 443 : 80)
        let addresses: [String]
        do {
            addresses = try await lookup(url.host)
        } catch let e as NewsroomError {
            throw NewsroomError.http("\(e.message) (\(url.host):\(port))")
        }
        if addresses.isEmpty || addresses.contains(where: { !Research.isPublic($0) }) {
            throw NewsroomError.http("\(url.host) is on a private or local network, which research may not reach. (\(url.host):\(port))")
        }
    }

    /// The bytes of a textual IPv4 or IPv6 address, or nil.
    static func addressBytes(_ text: String) -> [UInt8]? {
        var v4 = in_addr()
        if inet_pton(AF_INET, text, &v4) == 1 {
            return withUnsafeBytes(of: &v4) { Array($0) }
        }
        var v6 = in6_addr()
        if inet_pton(AF_INET6, text, &v6) == 1 {
            return withUnsafeBytes(of: &v6) { Array($0) }
        }
        return nil
    }

    // ---- Text -------------------------------------------------------------------------

    /// `HttpContent.ReadAsStringAsync`: a charset from the header (its own byte-order mark
    /// skipped), else a byte-order mark, else UTF-8.
    static func decode(_ b: [UInt8], _ charset: String?) -> String {
        if let charset, !charset.isEmpty {
            let name = DotnetText.lowerInvariant(charset)
            var body = ArraySlice(b)
            switch name {
            case "utf-8", "utf8":
                if b.starts(with: [0xEF, 0xBB, 0xBF]) { body = body.dropFirst(3) }
            case "utf-16", "utf-16le", "unicode":
                if b.starts(with: [0xFF, 0xFE]) { body = body.dropFirst(2) }
            case "utf-16be", "unicodefffe":
                if b.starts(with: [0xFE, 0xFF]) { body = body.dropFirst(2) }
            default: break
            }
            return Imports.decode(Array(body), name)
        }
        if b.starts(with: [0xEF, 0xBB, 0xBF]) { return String(decoding: b.dropFirst(3), as: UTF8.self) }
        if b.starts(with: [0xFF, 0xFE, 0x00, 0x00]) {
            var scalars = String.UnicodeScalarView()
            for i in stride(from: 4, to: b.count - 3, by: 4) {
                if let c = Unicode.Scalar(UInt32(b[i]) | UInt32(b[i + 1]) << 8 | UInt32(b[i + 2]) << 16 | UInt32(b[i + 3]) << 24) { scalars.append(c) }
            }
            return String(scalars)
        }
        if b.starts(with: [0xFF, 0xFE]) { return Imports.decode(Array(b.dropFirst(2)), "utf-16le") }
        if b.starts(with: [0xFE, 0xFF]) { return Imports.decode(Array(b.dropFirst(2)), "utf-16be") }
        return String(decoding: b, as: UTF8.self)
    }

    /// The standard reason phrase of a status code, as .NET reports it.
    static func reason(_ status: Int) -> String {
        let phrases: [Int: String] = [
            300: "Multiple Choices", 301: "Moved Permanently", 302: "Found", 303: "See Other", 304: "Not Modified",
            307: "Temporary Redirect", 308: "Permanent Redirect", 400: "Bad Request", 401: "Unauthorized", 402: "Payment Required",
            403: "Forbidden", 404: "Not Found", 405: "Method Not Allowed", 406: "Not Acceptable", 408: "Request Timeout",
            409: "Conflict", 410: "Gone", 411: "Length Required", 412: "Precondition Failed", 413: "Request Entity Too Large",
            414: "Request-Uri Too Long", 415: "Unsupported Media Type", 418: "I'm a teapot", 421: "Misdirected Request",
            422: "Unprocessable Entity", 425: "Too Early", 426: "Upgrade Required", 428: "Precondition Required",
            429: "Too Many Requests", 431: "Request Header Fields Too Large", 451: "Unavailable For Legal Reasons",
            500: "Internal Server Error", 501: "Not Implemented", 502: "Bad Gateway", 503: "Service Unavailable",
            504: "Gateway Timeout", 505: "Http Version Not Supported",
        ]
        return phrases[status] ?? ""
    }

    /// `EnsureSuccessStatusCode`'s message.
    static func notSuccess(_ status: Int) -> String {
        "Response status code does not indicate success: \(status) (\(reason(status)))."
    }

    /// `DateTime.ToLocalTime().ToString("t")` in en-US: `3:05 PM`.
    static func shortTime(_ date: Date) -> String {
        let c = Calendar(identifier: .gregorian).dateComponents(in: .current, from: date)
        let h = c.hour ?? 0
        return "\(h % 12 == 0 ? 12 : h % 12):\(DotnetText.pad(c.minute ?? 0, 2)) \(h < 12 ? "AM" : "PM")"
    }
}
