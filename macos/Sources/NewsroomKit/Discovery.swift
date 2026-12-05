// The daily automatic assignment (windows/Newsroom/Discovery.cs, research.md 8): grade the
// strongest cross-publisher leads with the model and investigate the first that qualifies.
// Crossref `Papers` is not ported: nothing calls it on Windows (research.md 4.15).
import Foundation

public enum Discovery {
    public static func sweep(_ desk: Desk, _ models: any ChatModel, progress: @escaping @Sendable (String) -> Void) async throws {
        let model = try desk.setting("model")
        var isDirectory: ObjCBool = false
        if !FileManager.default.fileExists(atPath: model, isDirectory: &isDirectory) || isDirectory.boolValue {
            progress("Wire updated. Select a model to enable automatic investigations.")
            return
        }
        let day = Clock.format(Date(), "yyyy-MM-dd")
        if try desk.setting("commission-day") == day {
            progress("Wire updated. Today’s automatic assignment has already run.")
            return
        }
        for lead in Index.leads(try desk.shareable()).prefix(3) {
            let ids = lead.sources.map(\.id).sorted().map(String.init).joined(separator: ",")
            let key = "lead-" + DotnetText.hexUpper(SHA256Hasher.hash(Array(ids.utf8)))
            if try desk.setting(key) != "" { continue }
            try await models.ready(model, progress: progress)
            progress("Grading lead · " + lead.anchor)
            let headlines = lead.sources.prefix(7).map { $0.domain + " — " + $0.title }.joined(separator: "\n")
            let response = try await models.chat(system: try Prompts.text("discovery-grade-system.txt"),
                                                 prompt: try Prompts.fill("discovery-grade.txt", ["headlines": headlines]),
                                                 schema: try Prompts.text("discovery-grade-schema.json"))
            guard let grade = try JSON.parse(response) else { throw JSON.missing }
            let run = try desk.begin("Lead assessment · " + lead.anchor, Investigator.fileName(model))
            try desk.log(run, "\(JSON.s(JSON.get(grade, "score")))/10 · \(JSON.s(JSON.get(grade, "reason")))")
            try desk.finish(run, "Graded")
            guard let scoreNode = JSON.get(grade, "score") else { throw JSON.missing }
            guard let score = scoreNode.int, case .int = scoreNode else {
                throw NewsroomError.invalidOperation("An element of type 'Number' cannot be converted to 'System.Int32'.")
            }
            if score < 7 {
                try desk.set(key, response)
                continue
            }
            _ = try await Investigator(desk, models).investigate(lead.anchor, model, progress: progress)
            try desk.set(key, response)
            try desk.set("commission-day", day)
            progress("Automatic investigation ready for review.")
            return
        }
        progress("Wire updated. No new lead met the assignment threshold.")
    }
}
