// HTTP for the models code: Hugging Face and GitHub (User-Agent `RedStringNews/1.0`,
// redirects followed, system proxy) and the local llama-server (no proxy, no redirects, no
// timeout). URLSession with a delegate, so bodies can be read as they arrive on macOS and
// on Linux alike (FoundationNetworking has no `bytes(for:)`).
import Foundation
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

/// A finished or started HTTP exchange's status line.
struct ModelResponse: Sendable {
    let status: Int

    var success: Bool { status >= 200 && status <= 299 }

    /// `HttpResponseMessage.EnsureSuccessStatusCode`'s message.
    var failure: NewsroomError {
        .http("Response status code does not indicate success: \(status) (\(ModelResponse.reason(status))).")
    }

    static func reason(_ status: Int) -> String {
        switch status {
        case 400: return "Bad Request"
        case 401: return "Unauthorized"
        case 403: return "Forbidden"
        case 404: return "Not Found"
        case 405: return "Method Not Allowed"
        case 408: return "Request Timeout"
        case 409: return "Conflict"
        case 410: return "Gone"
        case 413: return "Request Entity Too Large"
        case 416: return "Requested Range Not Satisfiable"
        case 429: return "Too Many Requests"
        case 500: return "Internal Server Error"
        case 501: return "Not Implemented"
        case 502: return "Bad Gateway"
        case 503: return "Service Unavailable"
        case 504: return "Gateway Timeout"
        default: return HTTPURLResponse.localizedString(forStatusCode: status)
        }
    }
}

/// One HTTP request: headers first, then the body in pieces as they arrive. Reading stops
/// URLSession when more than 32 MiB waits unread.
final class ModelTransfer: NSObject, URLSessionDataDelegate, @unchecked Sendable {
    struct Stalled: Error {}

    private let lock = NSLock()
    private let follow: Bool
    private var session: URLSession?
    private var task: URLSessionDataTask?
    private var response: ModelResponse?
    private var head: CheckedContinuation<ModelResponse, Error>?
    private var pieces: [Data] = []
    private var waiting = 0
    private var paused = false
    private var finished = false
    private var failure: Error?
    private var reader: CheckedContinuation<Data?, Error>?
    private var readerTicket = 0

    private init(follow: Bool) {
        self.follow = follow
    }

    /// The web client (Hugging Face, GitHub).
    static func web(_ url: URL, method: String = "GET", headers: [String: String] = [:]) -> (URLRequest, URLSessionConfiguration, Bool) {
        var request = URLRequest(url: url)
        request.httpMethod = method
        request.setValue("RedStringNews/1.0", forHTTPHeaderField: "User-Agent")
        for (k, v) in headers { request.setValue(v, forHTTPHeaderField: k) }
        request.cachePolicy = .reloadIgnoringLocalCacheData
        let configuration = URLSessionConfiguration.default
        configuration.urlCache = nil
        configuration.timeoutIntervalForRequest = 7 * 86_400
        configuration.timeoutIntervalForResource = 7 * 86_400
        return (request, configuration, true)
    }

    /// The local client (llama-server): no proxy, no redirects, no timeout.
    static func local(_ url: URL, method: String = "GET", key: String, body: [UInt8]? = nil) -> (URLRequest, URLSessionConfiguration, Bool) {
        var request = URLRequest(url: url)
        request.httpMethod = method
        request.setValue("Bearer " + key, forHTTPHeaderField: "Authorization")
        if let body {
            request.httpBody = Data(body)
            request.setValue("application/json; charset=utf-8", forHTTPHeaderField: "Content-Type")
        }
        request.cachePolicy = .reloadIgnoringLocalCacheData
        let configuration = URLSessionConfiguration.ephemeral
        configuration.urlCache = nil
        configuration.timeoutIntervalForRequest = 7 * 86_400
        configuration.timeoutIntervalForResource = 7 * 86_400
        #if os(macOS)
        configuration.connectionProxyDictionary = [:]
        #endif
        return (request, configuration, false)
    }

    /// Sends the request and waits for the response headers.
    static func start(_ setup: (URLRequest, URLSessionConfiguration, Bool)) async throws -> (ModelTransfer, ModelResponse) {
        let transfer = ModelTransfer(follow: setup.2)
        let session = URLSession(configuration: setup.1, delegate: transfer, delegateQueue: nil)
        let task = session.dataTask(with: setup.0)
        transfer.lock.withLock {
            transfer.session = session
            transfer.task = task
        }
        let response = try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (c: CheckedContinuation<ModelResponse, Error>) in
                transfer.lock.lock()
                if let r = transfer.response {
                    transfer.lock.unlock()
                    c.resume(returning: r)
                } else if let e = transfer.failure {
                    transfer.lock.unlock()
                    c.resume(throwing: e)
                } else {
                    transfer.head = c
                    transfer.lock.unlock()
                    task.resume()
                }
            }
        } onCancel: {
            transfer.cancel()
        }
        return (transfer, response)
    }

    /// The whole body of a request.
    static func fetch(_ setup: (URLRequest, URLSessionConfiguration, Bool)) async throws -> (ModelResponse, [UInt8]) {
        let (transfer, response) = try await start(setup)
        defer { transfer.cancel() }
        var body: [UInt8] = []
        while let piece = try await transfer.next() { body += piece }
        return (response, body)
    }

    /// The next piece of the body, or nil at its end. With `stall`, a piece that takes longer
    /// than that many seconds throws `Stalled`.
    func next(stall: Double? = nil) async throws -> Data? {
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (c: CheckedContinuation<Data?, Error>) in
                lock.lock()
                if !pieces.isEmpty {
                    let piece = pieces.removeFirst()
                    waiting -= piece.count
                    let resume = paused && waiting < 8 << 20
                    if resume { paused = false }
                    let t = task
                    lock.unlock()
                    if resume { t?.resume() }
                    c.resume(returning: piece)
                    return
                }
                if let e = failure {
                    lock.unlock()
                    c.resume(throwing: e)
                    return
                }
                if finished {
                    lock.unlock()
                    c.resume(returning: nil)
                    return
                }
                readerTicket += 1
                let ticket = readerTicket
                reader = c
                lock.unlock()
                if let stall {
                    DispatchQueue.global().asyncAfter(deadline: .now() + stall) { [weak self] in
                        self?.expire(ticket)
                    }
                }
            }
        } onCancel: {
            cancel()
        }
    }

    private func expire(_ ticket: Int) {
        lock.lock()
        guard ticket == readerTicket, let c = reader else {
            lock.unlock()
            return
        }
        reader = nil
        lock.unlock()
        c.resume(throwing: Stalled())
    }

    /// Stops the request. Waiting readers get `CancellationError`.
    func cancel() {
        lock.lock()
        let t = task
        let s = session
        let h = head
        let r = reader
        head = nil
        reader = nil
        if failure == nil && !finished { failure = CancellationError() }
        finished = true
        task = nil
        session = nil
        lock.unlock()
        t?.cancel()
        s?.invalidateAndCancel()
        h?.resume(throwing: CancellationError())
        r?.resume(throwing: CancellationError())
    }

    private func headers(_ response: URLResponse?) {
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        lock.lock()
        if self.response != nil {
            lock.unlock()
            return
        }
        let r = ModelResponse(status: status)
        self.response = r
        let h = head
        head = nil
        lock.unlock()
        h?.resume(returning: r)
    }

    // ---- URLSessionDataDelegate ---------------------------------------------------------

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse,
                    completionHandler: @escaping @Sendable (URLSession.ResponseDisposition) -> Void) {
        headers(response)
        completionHandler(.allow)
    }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        headers(dataTask.response)
        lock.lock()
        if finished {
            lock.unlock()
            return
        }
        if let c = reader {
            reader = nil
            lock.unlock()
            c.resume(returning: data)
            return
        }
        pieces.append(data)
        waiting += data.count
        let pause = !paused && waiting > 32 << 20
        if pause { paused = true }
        lock.unlock()
        if pause { dataTask.suspend() }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        lock.lock()
        if finished && failure != nil {
            lock.unlock()
            session.finishTasksAndInvalidate()
            return
        }
        let failed: Error? = error.map { e in
            if let u = e as? URLError, u.code == .cancelled { return CancellationError() }
            return NewsroomError.http(e.localizedDescription)
        }
        let h = head
        head = nil
        if response == nil && failed == nil {
            response = ModelResponse(status: (task.response as? HTTPURLResponse)?.statusCode ?? 0)
        }
        let r = response
        if let failed { failure = failed }
        finished = true
        let c = pieces.isEmpty ? reader : nil
        if c != nil { reader = nil }
        lock.unlock()
        session.finishTasksAndInvalidate()
        if let h {
            if let failed { h.resume(throwing: failed) } else if let r { h.resume(returning: r) }
        }
        if let c {
            if let failed { c.resume(throwing: failed) } else { c.resume(returning: nil) }
        }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest, completionHandler: @escaping @Sendable (URLRequest?) -> Void) {
        completionHandler(follow ? request : nil)
    }
}

/// Runs work with a time limit; past it the work is cancelled and `NewsroomError.timeout`
/// is thrown (a linked `CancelAfter` token in C#).
func modelTimeout<T: Sendable>(_ seconds: Double, _ work: @escaping @Sendable () async throws -> T) async throws -> T {
    try await withThrowingTaskGroup(of: T?.self) { group in
        group.addTask { try await work() }
        group.addTask {
            try await Task.sleep(nanoseconds: UInt64(seconds * 1_000_000_000))
            return nil
        }
        defer { group.cancelAll() }
        guard let first = try await group.next() else { throw NewsroomError.timeout("The operation was canceled.") }
        guard let value = first else { throw NewsroomError.timeout("The operation was canceled.") }
        return value
    }
}
