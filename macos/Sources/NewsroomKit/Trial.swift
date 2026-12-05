// The test story (windows/Newsroom/Trial.cs, models.md 10): a short invented news story with
// known facts, used to compare models on this computer on the work the newsroom asks of
// them. The story, its keys and the request come from shared/fixtures/test-story.json.
import Foundation

public enum Trial {
    /// One fact the story states. A model finds it when it names both parties with a fitting relation.
    public struct Key: Sendable, Equatable {
        public let subject: String
        public let object: String
        public let families: [String]
        public let what: String
    }

    static let fixture: JSONValue? = try? Shared.json("fixtures/test-story.json")

    public static let title: String = fixture?["article"]?["title"]?.string ?? ""
    public static let date: String = fixture?["article"]?["date"]?.string ?? ""
    public static let story: String = fixture?["article"]?["body"]?.string ?? ""
    public static let url: String = fixture?["article"]?["url"]?.string ?? "https://example.invalid/trial"

    public static let keys: [Key] = (fixture?["keys"]?.array ?? []).map { k in
        Key(subject: k["subject"]?.string ?? "", object: k["object"]?.string ?? "",
            families: (k["families"]?.array ?? []).compactMap(\.string), what: k["what"]?.string ?? "")
    }

    public struct Result: Sendable, Equatable {
        public let model: String
        public let found: Int
        public let total: Int
        public let invented: Int
        public let facts: Int
        public let exactQuotes: Int
        public let seconds: Double
        public let when: String

        public init(model: String, found: Int, total: Int, invented: Int, facts: Int, exactQuotes: Int, seconds: Double, when: String) {
            self.model = model
            self.found = found
            self.total = total
            self.invented = invented
            self.facts = facts
            self.exactQuotes = exactQuotes
            self.seconds = seconds
            self.when = when
        }

        /// `Math.Round(100.0 * ExactQuotes / Facts)` (half to even), 0 without facts.
        public var exactPercent: Int {
            facts == 0 ? 0 : Int((100.0 * Double(exactQuotes) / Double(facts)).rounded(.toNearestOrEven))
        }

        /// `Found|Total|Invented|Facts|ExactQuotes|Seconds (0.0)|When`.
        public func save() -> String {
            [String(found), String(total), String(invented), String(facts), String(exactQuotes), ModelFormat.fixed1(seconds), when]
                .joined(separator: "|")
        }

        /// A saved result, or nil when it is not one. A damaged number after the first throws,
        /// as `int.Parse` does.
        public static func load(_ model: String, _ saved: String) throws -> Result? {
            let p = DotnetText.split(saved, "|")
            guard p.count >= 7, let found = parseInt(p[0]) else { return nil }
            func int(_ s: String) throws -> Int {
                guard let v = parseInt(s) else { throw NewsroomError.invalidData("The input string '\(s)' was not in a correct format.") }
                return v
            }
            guard let seconds = Double(DotnetText.trim(p[5])) else {
                throw NewsroomError.invalidData("The input string '\(p[5])' was not in a correct format.")
            }
            return Result(model: model, found: found, total: try int(p[1]), invented: try int(p[2]), facts: try int(p[3]),
                          exactQuotes: try int(p[4]), seconds: seconds, when: p[6])
        }

        /// `int.TryParse`: optional white space and sign, 32-bit range.
        static func parseInt(_ s: String) -> Int? {
            Int32(DotnetText.trim(s)).map(Int.init)
        }
    }

    /// The setting a model's result is kept under: `trial:{file name}`.
    public static func settingFor(_ modelFile: String) -> String { "trial:" + ModelPaths.fileName(modelFile) }

    static func has(_ text: String, _ key: String) -> Bool { DotnetText.containsIgnoreCase(text, key) }

    /// Scores what a model read from the story.
    public static func score(_ model: String, _ found: [Facts.Found], _ seconds: Double) -> Result {
        let article = Article(id: 0, title: title, url: url, body: story, date: date)
        let whole = title + " " + story
        let foundKeys = keys.filter { k in
            found.contains { f in
                k.families.contains(Facts.family(f.relation))
                    && ((has(f.subject, k.subject) && (has(f.object, k.object) || has(f.quote, k.object)))
                        || (has(f.object, k.subject) && has(f.subject, k.object)))
            }
        }.count
        var invented = 0, exact = 0
        for f in found {
            let quote = DotnetText.trim(DotnetText.trim(f.quote), "\"“”")
            if DotnetText.length(quote) >= 12 && has(whole, quote) { exact += 1 }
            let named = Facts.named(f.subject, whole, f.subjectKind == "person")
                && (f.objectKind == "amount" || f.objectKind == "text" || Facts.named(f.object, whole, f.objectKind == "person"))
            if !named || Facts.snap(f.quote, f.subject + " " + f.object, article) == nil { invented += 1 }
        }
        return Result(model: model, found: foundKeys, total: keys.count, invented: invented, facts: found.count, exactQuotes: exact,
                      seconds: seconds, when: Clock.format(Date(), "yyyy-MM-dd"))
    }

    /// Runs the loaded model on the story and scores it. Loading the model is the caller's job.
    public static func run(_ models: any ChatModel, _ model: String) async throws -> Result {
        let started = DispatchTime.now().uptimeNanoseconds
        let found = try await Facts.extract(models, title, date, story)
        let seconds = Double(DispatchTime.now().uptimeNanoseconds - started) / 1e9
        return score(ModelPaths.fileName(model), found, seconds)
    }
}
