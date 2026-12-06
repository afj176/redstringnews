// checks.md 3i: enforcement records on the wire (harvest.md 7.1–7.2), where a pattern came from
// (learn.md 2.1), and own topics (sources.md 3.3a), offline.
// windows/Checks/Program.cs `LearningAndTopicChecks()`.
import Foundation
import NewsroomKit

func learningChecks() throws {
    let folder = tempPath("rsn-learning-\(DotnetText.guidN())")
    defer { remove(folder) }
    let desk = try Desk(folder)
    defer { desk.close() }

    // 64.1
    let wire: [(title: String, url: String, date: String)] = [
        ("Contractor pleads guilty", "https://www.justice.gov/opa/pr/a", "2026-01-03"),
        ("Council meets", "https://gazette.example/council", "2026-01-04"),
        ("SEC charges adviser", "https://www.sec.gov/news/press-release/b", "2026-01-05"),
        ("Record c", "https://www.justice.gov/opa/pr/c", "2026-01-06"),
        ("Record d", "https://www.justice.gov/opa/pr/d", "2026-01-07"),
        ("Record e", "https://www.justice.gov/opa/pr/e", "2026-01-08"),
        ("Record f", "https://www.justice.gov/opa/pr/f", "2026-01-09"),
        ("Record g", "https://www.justice.gov/opa/pr/g", "2026-01-10"),
    ]
    for item in wire { try desk.addArticle(item.title, item.url, "A record.", item.date) }
    let waiting = try Harvest.waiting(desk).map(\.title)
    let recordG = try desk.articles().filter { $0.title == "Record g" }
    guard recordG.count == 1 else { throw CheckFailed(name: "Setup: Record g is not on file once") }
    try desk.addHarvest(recordG[0].id, nil)
    let next = try Harvest.waiting(desk, 2).map(\.title)
    let before = try desk.followsEnforcement()
    let added = try desk.followEnforcement()
    let again = try desk.followEnforcement()
    let follows = try desk.followsEnforcement()
    let feeds = try desk.feeds()
    let third = Harvest.feeds.count == 3 ? feeds.filter { $0.url == Harvest.feeds[2].url } : []
    let waited = waiting.joined(separator: "|") == "Record g|Record f|Record e|Record d|Record c"
        && next.joined(separator: "|") == "Record f|Record e"
    let listed = Harvest.feeds.count == 3
        && Harvest.feeds[0].name == "Justice Department press releases"
        && Harvest.feeds.allSatisfy { Harvest.isRecord($0.url) }
    let followed = !before && added == 3 && again == 0 && follows
    let named = feeds.count == 7 && third.count == 1 && third[0].name == "CFTC enforcement"
    try check(waited && listed && followed && named, "Enforcement records on the wire wait to be read")

    // 64.2
    let packs = Packs.builtin
    try check(Learned.origin("learned.timing-money-then-favor", packs) == "Learned here"
              && Learned.origin("named.berth-for-donations", packs) == "Named here"
              && Learned.origin("harvest.kickbacks-for-county-paving-contracts", packs) == "From the public record"
              && Learned.origin("shells.staffless-winner", packs) == "Shell and front companies"
              && Learned.origin("money.round-sums", packs) == ""
              && Learned.origin("path", packs) == "",
              "A link says where its pattern came from")

    // 64.3
    let own = Topics.own("  Data   centers ")
    let suggested = Topics.suggest(["Shipping", "Dredging", "shipping", "Health", "Dredging", "Dredging", ""], Atlas.topics)
    let first = try desk.addOwnTopic("Data centers")
    let second = try desk.addOwnTopic("data  centers")
    let all = try desk.allTopics()
    try desk.set("beat-topics", "contracts,own-data-centers")
    let council = try desk.articles().filter { $0.title == "Council meets" }
    guard council.count == 1 else { throw CheckFailed(name: "Setup: Council meets is not on file once") }
    let source = council[0].id
    let firm = try desk.resolve("Gull Marine", "organization")
    try desk.addFact(firm, "in_industry", 0, "Dredging", "2026", source, "Gull Marine is a dredging firm.", "model")
    try desk.addFact(firm, "in_industry", 0, "Data centers", "2026", source, "Gull Marine also runs data centers.", "model")
    let offered = try desk.suggestedTopics().map(\.key)
    try desk.removeOwnTopic("own-data-centers")
    let left = try desk.ownTopics()
    let beat = try desk.setting("beat-topics")
    let ownOk = own.map {
        $0.key == "own-data-centers"
            && $0.label == "Data centers"
            && $0.terms == ["Data centers"]
            && $0.watch == #"data\s+centers"#
            && $0.federal.isEmpty
            && !$0.courts
            && $0.govuk == "Data centers"
    } ?? false
    let noneOk = Topics.own("Courts") == nil && Topics.own("health") == nil && Topics.own("!!!") == nil
    try check(ownOk
              && noneOk
              && DotnetText.length(Topics.label(String(repeating: "x", count: 50))) == 40
              && suggested.map(\.label).joined(separator: "|") == "Dredging|Shipping"
              && first?.key == "own-data-centers"
              && second?.label == "Data centers"
              && all.count == 15
              && all.last?.key == "own-data-centers"
              && offered.joined(separator: "|") == "own-dredging"
              && left.isEmpty
              && beat == "contracts",
              "Editors add their own topics, and cases suggest more")

    // 64.4: what the model is asked about topics, and how its answer is read (sources.md 3.3b).
    let have = Atlas.topics
    let answer = #"{"topics":[{"label":"  Port   dredging ","why":"Three cases turn on  dredging contracts."},{"label":"Health","why":"x"},{"label":"port dredging","why":"again"},{"label":"!!!","why":""},{"label":7,"why":"no"},"loose",{"label":"Shipping lines"}]}"#
    let ideas = Topics.read(answer, have)
    let question = try Topics.question(["Courts"], [], ["  Council\n meets "])
    let material = try desk.topicMaterial()
    try desk.keepTopicIdeas(ideas)
    let mixed = try desk.suggestedTopics().map(\.key).joined(separator: "|")
    let reason = try desk.topicReason("own-port-dredging")
    let noReason = try desk.topicReason("own-dredging")
    try desk.addOwnTopic("Port dredging")
    let remaining = try desk.topicIdeas().map(\.topic.key).joined(separator: "|")
    let readOk = ideas.map { $0.topic.label + "=" + $0.why }.joined(separator: "|") == "Port dredging=Three cases turn on dredging contracts.|Shipping lines="
        && Topics.read("not json", have).isEmpty
        && Topics.read("[]", have).isEmpty
        && Topics.read(#"{"topics":{}}"#, have).isEmpty
    let askedOk = DotnetText.endsWithOrdinal(question, "Topics it follows:\n- Courts\n\nIts cases:\n- (none)\n\nRecent headlines:\n- Council meets\n")
        && !DotnetText.containsOrdinal(question, "{{")
    let materialOk = material.cases.isEmpty && material.headlines.count == 8 && material.headlines.first == "Record g"
    let keptOk = mixed == "own-port-dredging|own-shipping-lines|own-data-centers|own-dredging"
        && reason == "Three cases turn on dredging contracts."
        && noReason.isEmpty
        && remaining == "own-shipping-lines"
    try check(readOk && askedOk && materialOk && keptOk, "The model's topic ideas are read with care")
}
