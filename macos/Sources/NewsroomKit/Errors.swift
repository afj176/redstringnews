// Error types. The C# app throws InvalidDataException, InvalidOperationException and
// ArgumentException for refusals the editor should read; these mirror them one for one.
import Foundation

/// A refusal or failure with a sentence for the editor (`Exception.Message` in C#).
public enum NewsroomError: Error, LocalizedError, CustomStringConvertible, Equatable, Sendable {
    /// `InvalidDataException`: the data is not acceptable.
    case invalidData(String)
    /// `InvalidOperationException`: not possible in the current state.
    case invalidOperation(String)
    /// `ArgumentException`: a bad value was given.
    case argument(String)
    /// `IOException` and file-system failures.
    case io(String)
    /// `HttpRequestException`: a network request failed (research code raises this). `status` is
    /// `HttpRequestException.StatusCode`: the answer's status when the server answered (research.md
    /// 2.4), nil when there was no answer (no connection, a refused address).
    case http(String, status: Int? = nil)
    /// A request timed out (`TaskCanceledException` without cancellation in C#).
    case timeout(String)
    /// `PlatformNotSupportedException` / `NotSupportedException`.
    case notSupported(String)

    /// The sentence, as `Exception.Message`.
    public var message: String {
        switch self {
        case .invalidData(let m), .invalidOperation(let m), .argument(let m), .io(let m), .http(let m, _), .timeout(let m), .notSupported(let m):
            return m
        }
    }

    public var errorDescription: String? { message }
    public var description: String { message }

    /// True for the three refusal types the checks treat as an expected rejection.
    public var isValidation: Bool {
        switch self {
        case .invalidData, .invalidOperation, .argument: return true
        default: return false
        }
    }
}

/// An SQLite error (a programming or storage problem, not a refusal).
public struct SQLiteError: Error, LocalizedError, CustomStringConvertible, Sendable {
    public let code: Int32
    public let message: String
    public var errorDescription: String? { message }
    public var description: String { "SQLite error \(code): \(message)" }
}

/// The message of an error, as C# `Exception.Message` / `GetBaseException().Message`.
public func errorMessage(_ error: Error) -> String {
    if let e = error as? NewsroomError { return e.message }
    if let e = error as? SQLiteError { return e.message }
    return (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
}
