// The editorial copilot on a case dossier (research.md 12; windows/RedString/Cases.cs `Copilot` → `Ask`).
// The UI shows "Reading the case…" while waiting, reports "Copilot answered." and keeps the
// answer per case, clearing it when another case is opened.
import Foundation

public enum Copilot {
    /// Answers the editor's question from the case's draft only. An empty or blank question is
    /// refused with "Enter a question first."; the model comes from the desk's `model` setting.
    public static func ask(_ desk: Desk, _ models: any ChatModel, draft: Draft, question: String,
                           progress: @escaping @Sendable (String) -> Void) async throws -> String {
        if question.utf16.allSatisfy(DotnetText.isWhiteSpace) {
            throw NewsroomError.argument("Enter a question first.")
        }
        try await models.ready(try desk.setting("model"), progress: progress)
        return try await ask(models, draft: draft, question: question)
    }

    /// The chat call alone, for a model that is already loaded: no schema, the default token limit.
    public static func ask(_ models: any ChatModel, draft: Draft, question: String) async throws -> String {
        try await models.chat(system: try Prompts.text("copilot-system.txt"),
                              prompt: try Prompts.fill("copilot-user.txt", ["draftJson": draft.json, "question": question]))
    }
}
