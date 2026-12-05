// What the research code needs from a local language model, and the shared prompt files.
// The models code (llama.cpp, Models.swift) conforms to `ChatModel`; the investigator, the
// fact reader and discovery only ever talk to this protocol (Models.Chat / Ready / Context in
// windows/Newsroom/Models.cs; research.md 5.17).
import Foundation

/// One chat message: `system` or `user` and its text.
public struct ChatMessage: Sendable, Equatable {
    public let role: String
    public let content: String

    public init(role: String, content: String) {
        self.role = role
        self.content = content
    }
}

/// A local chat model (`Models` in the C#).
///
/// - `context`: the context size in tokens the model runs with (`Models.Context`, setting
///   `context`, default 8192). Research budgets are worked out from it.
/// - `ready`: loads the model file at `model` unless it is already loaded
///   (`Models.Ready(model, progress, ct)`); progress lines as the models spec gives them.
///   Throws `NewsroomError.invalidOperation("Choose a model on the Models page first.")`
///   when the file is missing.
/// - `chat`: one non-streaming completion (`Models.Chat`): POST `/v1/chat/completions` with
///   `{"model":"newsroom","messages":[…],"temperature":0.15,"max_tokens":maxTokens,
///   "chat_template_kwargs":{"enable_thinking":false}}`, plus
///   `"response_format":{"type":"json_schema","json_schema":{"name":"newsroom","schema":…}}`
///   when `schema` is given (the schema is JSON text, embedded as a JSON value, not as a
///   string). Returns `choices[0].message.content`. A non-2xx answer throws
///   `NewsroomError.io("Inference failed: " + body)`.
///
/// Cancellation is the calling task's: implementations stop and throw `CancellationError`
/// when `Task.isCancelled` (the C# CancellationToken).
public protocol ChatModel: AnyObject, Sendable {
    var context: Int { get }
    func ready(_ model: String, progress: @escaping @Sendable (String) -> Void) async throws
    func chat(_ messages: [ChatMessage], schema: String?, maxTokens: Int) async throws -> String
}

extension ChatModel {
    /// `Models.Chat(system, prompt, ct, schema, maxTokens)`.
    public func chat(system: String, prompt: String, schema: String? = nil, maxTokens: Int = 1400) async throws -> String {
        try await chat([ChatMessage(role: "system", content: system), ChatMessage(role: "user", content: prompt)], schema: schema, maxTokens: maxTokens)
    }
}

/// How the check runner and the app get a chat model for a runtime folder without this
/// module knowing the models code. The models code registers its factory once
/// (`ChatModels.register { root in Models(root) }`).
public enum ChatModels {
    private static let factory = Locked<(@Sendable (String) -> any ChatModel)?>(nil)

    public static func register(_ make: @escaping @Sendable (String) -> any ChatModel) {
        factory.with { $0 = make }
    }

    /// A model client whose runtime and library live under `root`, or nil when no models code
    /// is registered.
    public static func make(_ root: String) -> (any ChatModel)? {
        factory.with { $0 }?(root)
    }
}

/// The prompt files in `shared/prompts`, filled in one pass: `{{name}}` is replaced with its
/// value, and nothing inside a value is ever replaced again (Windows builds the same text by
/// concatenation). Unknown names are left as they are.
public enum Prompts {
    private static let cache = Locked<[String: String]>([:])

    /// A prompt file's text (cached).
    public static func text(_ name: String) throws -> String {
        if let t = cache.with({ $0[name] }) { return t }
        let t = try Shared.prompt(name)
        cache.with { $0[name] = t }
        return t
    }

    /// A prompt file with its placeholders filled.
    public static func fill(_ name: String, _ values: [String: String] = [:]) throws -> String {
        render(try text(name), values)
    }

    public static func render(_ template: String, _ values: [String: String]) -> String {
        let u = Array(template.utf16)
        var out: [UInt16] = []
        out.reserveCapacity(u.count)
        var i = 0
        while i < u.count {
            if i + 1 < u.count && u[i] == 0x7B && u[i + 1] == 0x7B {
                var j = i + 2
                while j + 1 < u.count && !(u[j] == 0x7D && u[j + 1] == 0x7D) && u[j] != 0x7B { j += 1 }
                if j + 1 < u.count && u[j] == 0x7D && u[j + 1] == 0x7D, let v = values[DotnetText.string(u[(i + 2)..<j])] {
                    out.append(contentsOf: v.utf16)
                    i = j + 2
                    continue
                }
            }
            out.append(u[i])
            i += 1
        }
        return DotnetText.string(out)
    }
}
