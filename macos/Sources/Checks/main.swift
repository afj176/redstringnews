// The behavioural checks every app must pass (shared/spec/checks.md; windows/Checks/Program.cs).
//
// Runner contract: a fresh data root `<temp>/redstring-check-<GUID>`; `PASS <name>` on
// standard output for each check that passes, in order; the first failure prints
// `FAIL <name>` on standard error, cleans up and exits 1. A step that must be refused and is
// not stops the run with `FAIL Expected rejection`.
//
// A check whose code is not ported prints `TODO <name>: <what it needs>` on standard error
// (`pending`) and never PASS. While any check is TODO
// the run ends with exit status 2 (incomplete) instead of 0.
import Foundation
import NewsroomKit

struct CheckFailed: Error {
    let name: String
}

var todo: [String] = []

func check(_ ok: Bool, _ name: String) throws {
    if !ok { throw CheckFailed(name: name) }
    FileHandle.standardOutput.write(Data("PASS \(name)\n".utf8))

}

@MainActor func pending(_ name: String, _ needs: String) {
    todo.append(name)
    FileHandle.standardError.write(Data("TODO \(name): needs \(needs)\n".utf8))
}

func reject(_ work: () throws -> Void) throws {
    do {
        try work()
    } catch let e as NewsroomError where e.isValidation {
        return
    }
    throw CheckFailed(name: "Expected rejection")
}

func tempPath(_ name: String) -> String {
    (NSTemporaryDirectory() as NSString).appendingPathComponent(name)
}

func remove(_ path: String) {
    try? FileManager.default.removeItem(atPath: path)
}

let liveFlags = ["--pictures", "--records", "--open", "--sources", "--propose", "--research", "--online", "--machine", "--embedding", "--model", "--trial", "--advisor", "--followup-case", "--media"]
let root = tempPath("redstring-check-" + DotnetText.guidD())
var db: Desk? = nil
var status: Int32 = 0

@MainActor func run() async throws {
    let desk = try Desk(root)
    db = desk
    Models.register()
    desk.embedder = LlamaEmbedder(root: root)

    // ---- Setup before check 1 ------------------------------------------------------------
    func only<T>(_ rows: [T]) throws -> T {
        guard rows.count == 1 else { throw NewsroomError.invalidOperation(rows.isEmpty ? "Sequence contains no elements" : "Sequence contains more than one element") }
        return rows[0]
    }
    let a = try only(try Wire.parse(
        #"<rss><channel><item><title>Rivergate bridge reopens after inspection</title><link>https://gazette.example/bridge</link><description>The Rivergate bridge reopened on Tuesday after inspectors completed a structural review.</description></item></channel></rss>"#,
        "https://gazette.example/rss"))

    try check(Gguf.quant("Qwen3-8B-UD-Q4_K_XL") == "UD-Q4_K_XL" && Gguf.quant("gemma-BF16") == "BF16" && Gguf.quant("Inkling-2-Mini-IQ4_NL") == "IQ4_NL",
              "Quantization names")
    try check(try desk.addArticle(a.title, a.url, a.body, a.date), "RSS ingest")
    try check(!(try desk.addArticle(a.title, a.url + "#top", a.body, a.date)), "Canonical URL deduplication")
    let atom = try only(try Wire.parse(
        #"<feed xmlns="http://www.w3.org/2005/Atom"><entry><title>Inspection clears Rivergate crossing</title><link href="https://journal.example/inspection"/><summary>City engineers released the bridge inspection report on Monday.</summary></entry></feed>"#,
        "https://journal.example/atom"))
    try desk.addArticle(atom.title, atom.url, atom.body, atom.date)
    try check(Index.leads(try desk.articles()).contains { $0.sources.count == 2 }, "Cross-publisher lead")

    // ---- Setup before check 5 ------------------------------------------------------------
    let srcMatches = try desk.articles().filter { $0.url == a.url }
    guard srcMatches.count == 1 else { throw CheckFailed(name: "Setup: the RSS article is not on file once") }
    let src = srcMatches[0]
    let draft = Draft(title: "Bridge review", summary: "Inspectors completed the review.",
                      claims: [Claim(text: "The bridge reopened.", source: src.id, quote: "The Rivergate bridge reopened on Tuesday")],
                      openQuestion: "When is the next inspection?")
    try reject {
        var bad = draft
        bad.claims = [Claim(text: "Unsupported", source: src.id, quote: "An invented quotation")]
        _ = try desk.saveDraft(bad, "fixture", [src])
    }
    let id = try desk.saveDraft(draft, "fixture", [src])
    try reject { try desk.transition(id, "Published") }
    try desk.review(id, "Reviewed copies", Desk.checklistDone)
    try desk.saveMeta(id, CaseMeta(people: [Person(name: "A. Person", role: "Engineer", legal: "pending")]))
    try reject { try desk.transition(id, "Published") }
    try desk.saveMeta(id, CaseMeta(states: ["verified"], people: [Person(name: "A. Person", role: "Engineer", legal: "cleared")]))

    func single() throws -> CaseFile {
        let all = try desk.cases()
        guard all.count == 1 else { throw NewsroomError.invalidOperation("Sequence contains more than one element") }
        return all[0]
    }
    try check(try single().factCheck == 100, "Claim rulings persist")
    try desk.revise(try single(), "Bridge review", "Revised.", "Next?", ["It reopened."])
    let revised = try single()
    try check(revised.factCheck == 0 && revised.checks == 0 && revised.meta.people.count == 1, "Revision clears rulings and checks, keeps people")
    try desk.review(id, "Reviewed copies", Desk.checklistDone)
    try desk.transition(id, "Published")
    try check(try single().status == "Published", "Editorial publication gate")
    let legacy = try Draft.parse(#"{"Title":"T","Summary":"S","Claims":[],"OpenQuestion":"Q"}"#)
    try check(legacy != nil && legacy!.subjects == nil, "Drafts saved before subjects still open")
    var withSubjects = draft
    withSubjects.subjects = [
        Subject(name: "Rivergate bridge", kind: "place", role: "The crossing"),
        Subject(name: "Invented Person", kind: "person", role: "Never in the sources"),
        Subject(name: "rivergate BRIDGE", kind: "place", role: "Duplicate"),
        Subject(name: "Inspectors", kind: "robot", role: ""),
    ]
    let named = Investigator.subjects(withSubjects, [src])
    try check(named.count == 2 && named[0].name == "Rivergate bridge" && named[1].name == "Inspectors" && named[1].kind == "thing",
              "Subjects must be named in the evidence")
    var toGround = draft
    toGround.claims = [
        Claim(text: "Exact", source: src.id, quote: "The Rivergate bridge reopened on Tuesday"),
        Claim(text: "Curly and spaced", source: src.id, quote: "“the  Rivergate bridge reopened on tuesday”"),
        Claim(text: "Paraphrased", source: src.id, quote: "inspectors completed the structural review of the bridge"),
        Claim(text: "Invented", source: src.id, quote: "The mayor resigned over budget fraud allegations"),
    ]
    let grounded = Investigator.ground(toGround, [src])
    try check(grounded.claims.count == 2
              && grounded.claims[1].quote.hasPrefix("The Rivergate bridge reopened on Tuesday after inspectors")
              && (try desk.saveDraft(grounded, "fixture", [src])) > 0,
              "Quotations are held to the sources word for word")

    try desk.addFigure(id, "Rivergate bridge", "place", "The crossing")
    try desk.addFigure(id, "Rivergate bridge", "place", "")
    try desk.setPicture(id, "Rivergate bridge", "C:/nowhere.jpg",
                        Picture(url: "u", thumb: "t", title: "Bridge", credit: "A. Photographer", license: "CC BY-SA 4.0", page: "https://commons.example/p", origin: "Wikimedia Commons"), false)
    let figures = try desk.figures(id)
    guard figures.count == 1 else { throw CheckFailed(name: "Board subjects keep picture credits") }
    let pinned = figures[0]
    try desk.confirmFigure(id, "Rivergate bridge")
    let confirmed = try desk.figures(id)
    try check(pinned.role == "The crossing" && pinned.credit == "A. Photographer" && !pinned.confirmed && confirmed.count == 1 && confirmed[0].confirmed,
              "Board subjects keep picture credits")
    try desk.removeFigure(id, "Rivergate bridge")
    let kept = try desk.keep("Page", "https://records.example/a#x", "short", "2026-01-01")
    let again = try desk.keep("Page", "https://records.example/a", "a much longer reading of the page", "2026-01-01")
    try check(kept.id == again.id && again.body.hasPrefix("a much"), "Researched pages become citable sources")

    let ddg = Research.parseDuckDuckGo("""
        <div class="result results_links"><a rel="nofollow" class="result__a" href="https://records.example/filing">Filing &amp; record</a>
        <a class="result__snippet" href="https://records.example/filing">The <b>county</b> filing.</a></div>
        <div class="result"><a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fnews.example%2Fstory&amp;rut=1">Story</a></div>
        <div class="result result--ad"><a class="result__a" href="https://duckduckgo.com/y.js?ad=1">Ad</a></div>
        """)
    try check(ddg.count == 2 && ddg[0].title == "Filing & record" && ddg[0].snippet == "The county filing." && ddg[1].url == "https://news.example/story",
              "Web search results parse")
    try check(!Research.isPublic("127.0.0.1") && !Research.isPublic("192.168.1.10") && !Research.isPublic("10.2.3.4")
              && !Research.isPublic("169.254.169.254") && !Research.isPublic("::1") && !Research.isPublic("fd00::1")
              && Research.isPublic("93.184.216.34"),
              "Research cannot reach this PC or the local network")
    try check(Research.sniff([0xFF, 0xD8, 0xFF, 0xE0, 0, 0, 0, 0, 0, 0, 0, 0]) == ".jpg" && Research.sniff(Array("<html><body>nope".utf8)) == nil,
              "Only real pictures are saved")
    try check(Research.fits("Flint River", "river in Michigan, United States", "Flint River", "lead in Flint, Michigan's water")
              && !Research.fits("Flint River", "river in Georgia, United States", "Flint River", "lead in Flint, Michigan's water")
              && Research.fits("Flint", "city in Genesee County, Michigan, United States", "Flint, Michigan", "water crisis")
              && !Research.fits("Rick Snyder", "American politician", "Rick Snyder", "a bakery owner in Lyon"),
              "Pictures must be of the subject in the story, not a namesake")
    let lite = Research.parseDuckDuckGoLite("""
        <tr><td><a rel="nofollow" href="https://records.example/filing" class='result-link'>Filing &amp; record</a></td></tr>
        <tr><td class='result-snippet'>The <b>county</b> filing.</td></tr>
        <tr><td><a rel="nofollow" href="https://duckduckgo.com/y.js?ad=1" class='result-link'>Ad</a></td></tr>
        """)
    try check(lite.count == 1 && lite[0].title == "Filing & record" && lite[0].snippet == "The county filing." && lite[0].site == "records.example",
              "Backup web search results parse")
    try check(Investigator.repeats("web flint lead water", ["web flint lead water"])
              && Investigator.repeats("web crisis flint lead water", ["web flint lead water"])
              && !Investigator.repeats("web emails governor", ["web flint lead water"])
              && !Investigator.repeats("news flint lead water", ["web flint lead water"])
              && !Investigator.repeats("open https://b.example/x", ["open https://a.example/x"]),
              "Reworded repeat searches are caught")

    try desk.addFigure(id, "Harbor Authority", "organization", "Owns the bridge")
    try desk.setPicture(id, "Harbor Authority", "C:/nowhere.jpg", Picture(url: "u", thumb: "t", title: "Some other agency", credit: "X", license: "CC BY 4.0", page: "https://openverse.example/p", origin: "Openverse · Flickr"), false)
    try desk.addFigure(id, "Mara Quist", "person", "Inspector")
    try desk.setPicture(id, "Mara Quist", "C:/nowhere.jpg", Picture(url: "u", thumb: "t", title: "Mara Quist", credit: "X", license: "CC0", page: "https://commons.example/q", origin: "Wikidata · inspector"), false)
    try desk.addFigure(id, "Old Mill", "place", "")
    try desk.setPicture(id, "Old Mill", "C:/nowhere.jpg", Picture(url: "u", thumb: "t", title: "Unrelated", credit: "X", license: "CC0", page: "https://commons.example/m", origin: "Openverse"), true)
    let takenDown = try desk.recheckPictures()
    func figure(_ name: String) throws -> Figure {
        let f = try desk.figures(id).filter { $0.name == name }
        guard f.count == 1 else { throw NewsroomError.invalidOperation("Sequence contains no matching element") }
        return f[0]
    }
    try check(takenDown == 1 && (try figure("Harbor Authority")).file.isEmpty && !(try figure("Mara Quist")).file.isEmpty && !(try figure("Old Mill")).file.isEmpty,
              "Old automatic pictures are held to the current rules")
    for name in ["Harbor Authority", "Mara Quist", "Old Mill"] { try desk.removeFigure(id, name) }

    // ---- Memory ----------------------------------------------------------------------------
    try check(Desk.followUpArgument("lobbying", "Purdue Frederick Company, 1952") == "Purdue Frederick Company"
              && Desk.followUpArgument("spending", "Purdue Pharma | Sackler family") == "Purdue Pharma"
              && Desk.followUpArgument("filings", "Purdue Pharma (1996)") == "Purdue Pharma"
              && Desk.followUpArgument("web", "a, b | c d e f g h i j k l") == "a b c d e f g h i j",
              "Follow-up lookups get one name, and searches a short query")
    try check(!(try desk.passagesOfArticle(src.id)).isEmpty && (try desk.find("Rivergate inspectors", nil)).contains { $0.passage.article == src.id },
              "Every source is split into passages and searchable by words")
    try check(desk.canSearchVectors, "The vector search extension loads")
    try desk.prepareVectors("check", 3)
    let passage = try desk.passagesOfArticle(src.id)[0].id
    guard let otherPassage = try desk.passagesOf((try desk.find("Rivergate", nil)).map(\.passage.id)).first(where: { $0.id != passage })?.id else {
        throw CheckFailed(name: "Vectors are stored and searched by meaning")
    }
    try desk.putVectors(false, [(id: passage, vector: [1, 0, 0]), (id: otherPassage, vector: [0, 1, 0])])
    let near = try desk.nearest(false, [0.9, 0.1, 0], 2)
    try check(near.count == 2 && near[0].id == passage && near[0].distance < near[1].distance, "Vectors are stored and searched by meaning")
    let epa = try desk.resolve("Environmental Protection Agency (EPA)", "organization")
    let mdeq = try desk.resolve("Michigan Department of Environmental Quality", "organization")
    let gov = try desk.resolve("Gov. Rick Snyder", "person")
    try check(try desk.resolve("EPA", "organization") == epa
              && desk.resolve("Environmental Protection Agency", "organization") == epa
              && desk.resolve("MDEQ", "organization") == mdeq
              && desk.resolve("Rick Snyder", "person") == gov
              && desk.resolve("Rick Snyder's", "person") == gov
              && desk.resolve("Rick Scott", "person") != gov,
              "Names, titles and acronyms resolve to one party")
    let memo = try desk.keep("City hired Veolia", "https://records.example/veolia",
                             "In February 2015, the City of Flint paid Veolia $40,000 to review the water system. Veolia's report did not mention lead. Mayor Dayne Walling praised the review.",
                             "2015-03-01")
    let stored = try Facts.store(desk, memo, [
        Facts.Found(subject: "City of Flint", subjectKind: "organization", relation: "paid", object: "Veolia", objectKind: "organization", date: "2015-02", quote: "the City of Flint paid Veolia $40,000 to review the water system"),
        Facts.Found(subject: "Dayne Walling", subjectKind: "person", relation: "decided", object: "Veolia", objectKind: "organization", date: "2015", quote: "Mayor Dayne Walling praised the review of Veolia work"),
        Facts.Found(subject: "Veolia", subjectKind: "organization", relation: "knew_of", object: "lead", objectKind: "text", date: "2015", quote: "Veolia executives knew about lead in January"),
        Facts.Found(subject: "City of Flint", subjectKind: "organization", relation: "paid", object: "Halliburton", objectKind: "organization", date: "2015", quote: "the City of Flint paid Halliburton"),
    ])
    let memoFacts = try desk.factsFrom([memo.id])
    try check(stored == 2
              && memoFacts.contains { $0.relation == "paid" && $0.objectName == "Veolia" && $0.date == "2015-02" }
              && memoFacts.contains { $0.subjectName == "Dayne Walling" && $0.quote == "Mayor Dayne Walling praised the review." },
              "Facts are kept only when the source names both parties and states them")

    // ---- Connected -------------------------------------------------------------------------
    let tip = try desk.keep("Builder gave to mayor's campaign", "https://records.example/tip", "Acme Builders donated $25,000 to Friends of Jane Roe in March 2019.", "2019-04-01")
    let other = try desk.keep("Harbor board minutes", "https://records.example/minutes", "Mayor Jane Roe chairs the Harbor Authority. The Harbor Authority awarded Acme Builders a $4 million dredging contract in June 2020. Jane Roe leads Friends of Jane Roe.", "2020-07-01")
    try Facts.store(desk, tip, [RecordFact(subject: "Acme Builders", subjectKind: "organization", relation: "donated_to", object: "Friends of Jane Roe", objectKind: "organization", date: "2019-03", line: "Acme Builders donated $25,000 to Friends of Jane Roe in March 2019.")])
    try Facts.store(desk, other, [
        RecordFact(subject: "Jane Roe", subjectKind: "person", relation: "leads", object: "Harbor Authority", objectKind: "organization", date: "2018", line: "Mayor Jane Roe chairs the Harbor Authority."),
        RecordFact(subject: "Harbor Authority", subjectKind: "organization", relation: "contracted_with", object: "Acme Builders", objectKind: "organization", date: "2020-06", line: "The Harbor Authority awarded Acme Builders a $4 million dredging contract in June 2020."),
        RecordFact(subject: "Jane Roe", subjectKind: "person", relation: "leads", object: "Friends of Jane Roe", objectKind: "organization", date: "", line: "Jane Roe leads Friends of Jane Roe."),
    ])
    let caseId = try desk.saveDraft(Draft(title: "Builder and mayor", summary: "A builder gave to a mayor's campaign.",
                                          claims: [Claim(text: "Donation", source: tip.id, quote: "Acme Builders donated $25,000 to Friends of Jane Roe")],
                                          openQuestion: "Was the contract connected?"), "fixture", [tip])
    try desk.addCaseSources(caseId, [tip.id])
    try desk.addFigure(caseId, "Acme Builders", "organization", "Donor")
    try desk.addFigure(caseId, "Jane Roe", "person", "Mayor")
    let links = try Connections.find(desk, caseId)
    try check(links.contains { $0.kind == "chain" && $0.title.contains("Friends of Jane Roe") && $0.facts.count == 2 },
              "Chains of sourced facts join subjects no single fact connects")
    try check(links.contains { $0.kind == "timing" && $0.title.contains("then Harbor Authority had a contract with Acme Builders") },
              "Money followed by a favor between the same circles is flagged")
    try check(links.contains { $0.kind == "elsewhere" && $0.title.hasPrefix("Jane Roe also appears") },
              "Subjects found in reporting outside the case resurface")
    let savedLinks = try desk.saveLinks(caseId, links)
    for chainLink in savedLinks where chainLink.kind == "chain" {
        try desk.judgeLink(chainLink.id, "dismissed")
    }
    let foundAgain = try desk.saveLinks(caseId, try Connections.find(desk, caseId))
    try check(foundAgain.isEmpty && (try desk.links(caseId)).allSatisfy { $0.kind != "chain" }, "Editors' rulings on links survive a new search")
    try check(Connections.before("2019-03", "2020-06") && !Connections.before("2019", "2019-06") && !Connections.before("", "2020"),
              "Dates are only ordered when the order is certain")

    // ---- Holdings --------------------------------------------------------------------------
    let all = try desk.search("Acme Builders", nil, "everything", Narrow())
    try check(all.contains { $0.kind == "party" && $0.title.contains("Acme") } && all.contains { $0.kind == "fact" } && all.contains { $0.kind == "source" },
              "The memory finds parties, facts and sources in one search")
    try check(try desk.resurfaced(10).contains { $0.caseFile.id == caseId && $0.fact.source == other.id },
              "Facts outside a case about its parties come back into view")

    try desk.setConfidential(other.id, true)
    guard let acmeParty = try desk.known("Acme Builders") else { throw NewsroomError.invalidOperation("Acme Builders is not on file.") }
    let b = try Exports.gather(desk, "Acme", [(kind: "party", ref: acmeParty.id, note: "")], ExportOptions())
    try check(!(try desk.shareable()).contains { $0.id == other.id }
              && (try desk.search("dredging", nil, "sources", Narrow(confidential: false))).isEmpty
              && !(try desk.search("dredging", nil, "sources", Narrow())).isEmpty
              && b.leftOut > 0 && b.sources.allSatisfy { $0.id != other.id },
              "Confidential sources stay out of research and exports unless asked for")
    try desk.setConfidential(other.id, false)

    let col = try desk.addCollection("Acme and the mayor")
    let acme = try desk.known("Acme Builders")!.id
    let fact = try desk.factsFrom([tip.id]).first!
    try check(try desk.addToCollection(col, [(kind: "party", ref: acme), (kind: "fact", ref: fact.id), (kind: "source", ref: other.id)]) == 3
              && desk.addToCollection(col, [(kind: "fact", ref: fact.id)]) == 0,
              "Collections keep each thing once")
    var items = try desk.items(col)
    try desk.moveItem(items[2].id, -2)
    try desk.noteItem(items[0].id, "Ask the clerk for the signed contract")
    items = try desk.items(col)
    try check(items[0].kind == "source" && items[1].note.hasPrefix("Ask the clerk"), "Collection items reorder and keep notes")

    let bundle = try Exports.gather(desk, "Acme and the mayor", items.map { (kind: $0.kind, ref: $0.ref, note: $0.note) }, ExportOptions())
    let dossier = try Exports.dossier(desk, bundle)
    let csv = Exports.factsCsv(bundle)
    _ = try DotnetJSON.parse(try Exports.json(desk, bundle))
    _ = try XML.load(Array(try Exports.graphMl(bundle).utf8))
    try check(dossier.contains("[1]") && dossier.contains("Acme Builders donated $25,000") && DotnetText.split(csv, "\n")[0].hasPrefix("date,subject,relation"),
              "Exports cite numbered sources with exact quotes")
    let pack = tempPath("rsn-pack-\(DotnetText.guidN()).zip")
    do {
        defer { remove(pack) }
        try Exports.write(desk, bundle, "pack", pack, ExportOptions())
        let zip = try ZipReader(path: pack)
        defer { zip.close() }
        guard let sumsEntry = zip.entry("checksums.sha256") else { throw CheckFailed(name: "Evidence packs carry their sources and checksums that match") }
        let sums = DotnetText.split(try zip.text(sumsEntry), "\n").filter { !$0.isEmpty }
        var ok = sums.count >= 8
        for line in sums where ok {
            let parts = DotnetText.splitOnce(DotnetText.trim(line), "  ")
            guard parts.count == 2, let e = zip.entry(parts[1]) else { throw NewsroomError.invalidOperation("Missing entry \(line)") }
            ok = DotnetText.hexLower(try zip.sha256(e)) == DotnetText.lowerInvariant(parts[0])
        }
        try check(ok && zip.entries.contains { $0.name.hasPrefix("sources/") }, "Evidence packs carry their sources and checksums that match")
    }

    let roe = try desk.known("Jane Roe")!.id
    let walling = try desk.resolve("Jon Pike", "person", other.id)
    try desk.merge(roe, walling)
    try check(try desk.aliases(roe).contains("jon pike") && desk.actorById(walling) == nil, "Two names merge into one party")
    let back = try desk.split(roe, "jon pike")
    try check(back != roe && (try desk.aliases(back)).contains("jon pike") && !(try desk.aliases(roe)).contains("jon pike"), "A wrongly merged name splits back off")

    try reject { _ = try desk.addEditorFact("Acme Builders", "organization", "paid", "Jane Roe", "person", "2019", tip, "Acme paid Jane Roe in cash") }
    let mine = try desk.addEditorFact("Acme Builders", "organization", "donated_to", "Friends of Jane Roe", "organization", "2019-03", tip, "Acme Builders donated $25,000 to Friends of Jane Roe in March 2019.")
    let edited = try desk.factsByIds([fact.id]).first!
    try desk.editFact(edited.id, "funded", "Friends of Jane Roe", "organization", "2019-03-15")
    let after = try desk.factsByIds([fact.id]).first!
    try check(after.relation == "funded" && after.date == "2019-03-15" && after.status == "accepted", "Editors correct facts, and corrections count as checked")
    try check(mine >= 0, "Editors add facts only with a quotation the source contains")

    try desk.addWatch("dredging permit")
    let watches = try desk.watches()
    guard watches.count == 1 else { throw NewsroomError.invalidOperation("Sequence contains more than one element") }
    try check(try desk.fresh(watches[0]) == 0, "A new watch starts with nothing new")
    try desk.keep("Permit filed", "https://records.example/permit", "The Harbor Authority filed a dredging permit for the east channel.", "2021-01-01")
    try check(try desk.fresh(desk.watches()[0]) == 1, "Watched searches count new sources that match")

    let trialFound = (try Shared.json("fixtures/checks/holdings.json")["trialFound"]?.array ?? []).map { f in
        Facts.Found(subject: f["Subject"]?.text ?? "", subjectKind: f["SubjectKind"]?.text ?? "", relation: f["Relation"]?.text ?? "",
                    object: f["Object"]?.text ?? "", objectKind: f["ObjectKind"]?.text ?? "", date: f["Date"]?.text ?? "", quote: f["Quote"]?.text ?? "")
    }
    let score = Trial.score("check", trialFound, 1)
    try check(score.found == 4 && score.invented == 1 && score.exactQuotes >= 3, "The test story counts facts found and facts invented")
    let keptScore = try Trial.Result.load("x", score.save())
    try check(keptScore != nil && keptScore!.found == 4 && keptScore!.invented == 1, "Test story results are kept")
    let gb: Int64 = 1 << 30
    let big = Advisor.pick(24 * gb, 64 * gb, gpu: true)
    let small = Advisor.pick(0, 16 * gb, gpu: false)
    try check(big["quick"]!.billions < big["balanced"]!.billions && big["balanced"]!.billions < big["best"]!.billions
              && big["balanced"]!.billions >= 20 && Advisor.estimate(big["best"]!) <= 24 * gb
              && small["best"]!.billions <= 15 && small["quick"]!.billions <= small["balanced"]!.billions,
              "Model picks fit the PC and differ by tier")
    let mistral = Gguf(architecture: "llama", name: "", sizeLabel: "24B", contextLength: 131072, layers: 40, embedding: 5120,
                       heads: 32, kvHeads: 8, hasPooling: false, hasChatTemplate: true)
    let qwen = Gguf(architecture: "qwen3", name: "", sizeLabel: "8B", contextLength: 40960, layers: 36, embedding: 4096,
                    heads: 32, kvHeads: 8, hasPooling: false, hasChatTemplate: true)
    let tuned: [Bool] = [
        Advisor.tune(weights: 14_300_000_000, info: mistral, projector: 900_000_000, gpu: true, gpuMemory: 24 * gb, ram: 64 * gb) == Advisor.Setup(32768, 999, true),
        Advisor.tune(weights: 14_300_000_000, info: mistral, projector: 900_000_000, gpu: false, gpuMemory: 0, ram: 16 * gb) == Advisor.Setup(4096, nil, false),
        Advisor.tune(weights: 5_400_000_000, info: qwen, projector: 0, gpu: true, gpuMemory: 8 * gb, ram: 32 * gb) == Advisor.Setup(8192, 999, false),
        Advisor.tune(weights: 5_400_000_000, info: qwen, projector: 0, gpu: false, gpuMemory: 0, ram: 32 * gb) == Advisor.Setup(16384, nil, false),
        Advisor.tune(weights: 5_400_000_000, info: nil, projector: 0, gpu: true, gpuMemory: 24 * gb, ram: 64 * gb) == Advisor.Setup(65536, 999, false),
    ]
    let neededBytes: Int64 = gb + gb / 12 + (700 << 20) + (1 << 20)
    try check(!tuned.contains(false) && Advisor.needed(weights: gb, info: nil, context: 8192, projector: 1 << 20) == neededBytes,
              "Settings are recommended for the model and the PC")
    try check(Advisor.caution("Qwen2.5-Coder-7B-Instruct-Q5_K_M.gguf", nil).contains("code") && Advisor.caution("Qwen3-14B-Q4_K_M.gguf", nil) == "",
              "A model tuned for code is pointed out")

    // ---- Brought in ------------------------------------------------------------------------
    let folder = tempPath("rsn-files-\(DotnetText.guidN())")
    let restoreRoot = tempPath("rsn-restore-\(DotnetText.guidN())")
    let backup = tempPath("rsn-backup-\(DotnetText.guidN()).zip")
    defer {
        remove(folder)
        remove(backup)
        remove(restoreRoot)
    }
    try FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)
    try Data("Call with the harbor clerk: the dredging bid was reopened twice before Acme Builders won it.".utf8)
        .write(to: URL(fileURLWithPath: (folder as NSString).appendingPathComponent("notes.txt")))
    try Data("From: Source <source@example.org>\r\nTo: Desk <desk@example.org>\r\nSubject: =?UTF-8?Q?Harbor_contract_=E2=80=94_minutes?=\r\nDate: Tue, 3 Mar 2020 10:00:00 +0000\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nThe board minutes from June show the vote on the dredging contract was 4=\r\n to 3.\r\n".utf8)
        .write(to: URL(fileURLWithPath: (folder as NSString).appendingPathComponent("tip.eml")))
    let docx = try ZipWriter(path: (folder as NSString).appendingPathComponent("memo.docx"))
    try docx.add("word/document.xml", Array("<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body><w:p><w:r><w:t>Internal memo: the Harbor Authority waived the performance bond for Acme Builders.</w:t></w:r></w:p></w:body></w:document>".utf8), level: .optimal)
    try docx.close()
    let first = try await Imports.bring(desk, [folder], confidential: true, readers: .none, progress: { _ in })
    let second = try await Imports.bring(desk, [folder], confidential: true, readers: .none, progress: { _ in })
    let mail = first.first { $0.path.hasSuffix(".eml") }
    let mailArticle = try mail.flatMap { try desk.articleById($0.source) }
    try check(first.filter(\.added).count == 3 && second.allSatisfy { !$0.added && $0.source > 0 }
              && mailArticle != nil && mailArticle!.title.contains("Harbor contract — minutes") && mailArticle!.body.contains("4 to 3"),
              "Files are brought in once: text, email and Word documents")
    try check(try first.filter(\.added).allSatisfy { try desk.isConfidential($0.source) } && !(try desk.search("performance bond", nil, "sources", Narrow())).isEmpty,
              "Brought-in files are confidential and searchable")

    let about = try Backup.create(desk, backup, progress: { _ in })
    try check(try Backup.inspect(backup).sources == about.sources && about.sources > 0, "Backups describe and verify themselves")
    try FileManager.default.createDirectory(atPath: restoreRoot, withIntermediateDirectories: true)
    try Backup.stage(restoreRoot, backup)
    let keptFolder = try Backup.applyPending(restoreRoot)
    let restored = try Desk(restoreRoot)
    defer { restored.close() }
    try check(!keptFolder.isEmpty && (try restored.articles()).count == about.sources && !(try restored.search("performance bond", nil, "sources", Narrow())).isEmpty,
              "A backup restores the whole memory on another PC")
    restored.close()

    // ---- 52-57: the relation tree, wordings, fact details and identifiers (research.md 6) -----
    let keys = Set(Ontology.relations.map(\.key))
    try check(Facts.common.allSatisfy { Ontology.get($0) != nil }
              && Facts.phrase("paid") == "paid" && Facts.phrase("works_for") == "works or worked for"
              && Facts.family("lobbied") == "money" && Facts.family("regulates") == "power" && Facts.family("knew_of") == "warning"
              && Ontology.relations.count >= 250 && Ontology.families.count == 29
              && Ontology.relations.allSatisfy { $0.parent.isEmpty || keys.contains($0.parent) }
              && Ontology.top("awarded_contract_to") == "favor" && Ontology.top("paid") == "money" && Ontology.top("nonsense") == "other"
              && Ontology.under("bribed", "money") && !Ontology.under("paid", "favor")
              && Ontology.fine("Organization/Shell Company", "organization") == "organization/shell company"
              && Ontology.fine("asset/vessel", "thing") == "asset/vessel" && Ontology.fine("asset/spaceship", "thing") == "asset"
              && Ontology.fine("person/lobbyist", "organization") == "" && Ontology.fine("", "person") == "",
              "The relation tree keeps every old relation and places the new ones")

    let wordings: [(wording: String, family: String, key: String)] = [
        ("steered the deal to", "favor", "awarded_contract_to"),
        ("Was told about", "knowledge", "knew_of"),
        ("went to", "movement", "travelled_to"),
        ("went to", "education", "studied_at"),
        ("went to", "", "studied_at"),
        ("has allegedly wired money to", "money", "transferred_to"),
        ("is the brother-in-law of", "kinship", "in_law_of"),
        ("Sits on the board of", "", "board_member_of"),
        ("did something unusual with", "money", "money"),
        ("", "harm", "harm"),
        ("paid", "", "paid"),
        ("awarded_contract_to", "", "awarded_contract_to"),
        ("zzz", "nonsense", "other"),
    ]
    try check(wordings.allSatisfy { Ontology.map($0.wording, $0.family) == $0.key }, "Relations in a source's own words find their place")

    let deal = try desk.keep(
        "Harbor deal",
        "https://records.example/harbor-deal",
        "Kestrel Holdings, a shell company, wired $2 million to Marlow Dredging in May 2021, prosecutors allege. Ann Pike served as chair of the Harbor Authority from 2016 to 2022 in Port Ellis.",
        "2021-06-01")
    let dealStored = try Facts.store(desk, deal, [
        Facts.Found(subject: "Kestrel Holdings", subjectKind: "organization", relation: "wired money to", object: "Marlow Dredging", objectKind: "organization", date: "2021-05",
                    quote: "Kestrel Holdings, a shell company, wired $2 million to Marlow Dredging in May 2021, prosecutors allege.",
                    subjectType: "organization/shell company", family: "money", objectType: "organization/company", amount: "$2 million", modality: "alleged"),
        Facts.Found(subject: "Ann Pike", subjectKind: "person", relation: "served as chair of", object: "Harbor Authority", objectKind: "organization", date: "2016",
                    quote: "Ann Pike served as chair of the Harbor Authority from 2016 to 2022 in Port Ellis.",
                    subjectType: "person/official", family: "governance", until: "2022", role: "chair", place: "Port Ellis"),
    ])
    let dealFacts = try desk.factsFrom([deal.id])
    let wire = dealFacts.first { $0.subjectName == "Kestrel Holdings" }
    let chair = dealFacts.first { $0.subjectName == "Ann Pike" }
    var detailed = false
    if dealStored == 2, let wire, let chair {
        let wireFrom = try desk.fine(wire.subject), wireTo = try desk.fine(wire.object), chairFine = try desk.fine(chair.subject)
        detailed = wire.relation == "transferred_to" && wire.modality == "alleged" && wire.amount == "$2 million" && wire.phrase == "wired money to"
            && wire.sentence == "Kestrel Holdings transferred money to Marlow Dredging (2021-05) [alleged]"
            && chair.relation == "chairs" && chair.role == "chair" && chair.place == "Port Ellis" && chair.until == "2022" && chair.date == "2016"
            && chair.modality == "stated" && chair.sentence == "Ann Pike chairs Harbor Authority (2016)"
            && wireFrom == "organization/shell company" && wireTo == "organization/company" && chairFine == "person/official"
    }
    try check(detailed, "Facts keep how sure the source is, sums, roles, places and end dates")

    let minutes = try desk.keep("Meeting minutes", "https://records.example/no-meeting", "Ann Pike did not meet Kestrel Holdings in 2021, the minutes show.", "2021-07-01")
    try Facts.store(desk, minutes, [
        Facts.Found(subject: "Ann Pike", subjectKind: "person", relation: "met", object: "Kestrel Holdings", objectKind: "organization", date: "2021",
                    quote: "Ann Pike did not meet Kestrel Holdings in 2021, the minutes show.", family: "contact", modality: "not"),
    ])
    let never = try desk.factsFrom([minutes.id]).first
    let usable = try Connections.usable(desk)
    var joinsNothing = false
    if let never {
        joinsNothing = never.modality == "not" && never.relation == "met_with"
            && never.sentence == "Ann Pike met with Kestrel Holdings (2021) [did not happen]"
            && !usable.contains { $0.id == never.id } && usable.contains { $0.id == wire?.id }
    }
    try check(joinsNothing, "Facts that did not happen join nothing")

    let identifierText =
        "Write to Tips@Kestrel-Holdings.com or call +44 20 7946 0958. The US desk is on (212) 555-0187. "
        + "See https://www.kestrel-holdings.com/about and marlowdredging.co.uk. LEI 5493001KJTIIGC8Y1R12; "
        + "IBAN GB82 WEST 1234 5698 7654 32, not GB00 WEST 1234 5698 7654 32. The tanker IMO 9074729, not IMO 1234568. "
        + "EIN 12-3456789, company number 01234567. Payments went to 0x52908400098527886E0F7030069857D2E4169EE7 "
        + "and bc1qar0srrr7xfkvy5l643lydnw9re59gtzzwf5mdq in 2019."
    let expectedIdentifiers = [
        "company number 01234567",
        "crypto wallet 0x52908400098527886e0f7030069857d2e4169ee7",
        "crypto wallet bc1qar0srrr7xfkvy5l643lydnw9re59gtzzwf5mdq",
        "email tips@kestrel-holdings.com",
        "iban GB82WEST12345698765432",
        "lei 5493001KJTIIGC8Y1R12",
        "phone +12125550187",
        "phone +442079460958",
        "tax number 12-3456789",
        "vessel imo 9074729",
        "web domain kestrel-holdings.com",
        "web domain marlowdredging.co.uk",
    ]
    let readIdentifiers = Identifiers.read(identifierText).map { $0.kind + " " + $0.value }
    try check(readIdentifiers == expectedIdentifiers, "Identifiers are read exactly from text")

    let filing = try desk.keep("Kestrel filing", "https://records.example/kestrel-filing", "Kestrel Holdings (company number 01234567) lists tips@kestrel-holdings.com.", "2021-08-01")
    let filingAgain = try desk.keep("Kestrel filing", "https://records.example/kestrel-filing", "Kestrel Holdings (company number 01234567) lists tips@kestrel-holdings.com.", "2021-08-01")
    let mentioned = try desk.mentions(filing.id).map { $0.kind + " " + $0.value }
    let sharing = try desk.sourcesMentioning("email", "tips@kestrel-holdings.com")
    try desk.forget(filing.id)
    try check(filingAgain.id == filing.id
              && mentioned == ["company number 01234567", "email tips@kestrel-holdings.com", "web domain kestrel-holdings.com"]
              && sharing == [filing.id] && (try desk.sourcesMentioning("email", "tips@kestrel-holdings.com")).isEmpty,
              "Sources are scanned for identifiers once")
    try traced()
    try patterned()
    try broken()
    let berth = try weighed(desk)
    try cappedCheck()
    try shaped()
    try namedCheck(desk, berth)
    try packed(desk, berth)
    try refused(desk)
    try exported(desk, berth)
    try asked(desk, berth)
    try harvestedCheck(desk)
    let dock = try learnt(desk, berth)
    try told(desk, dock)
    try viewed(desk, dock)
    try quick()

    // ---- Live modes ------------------------------------------------------------------------
    if CommandLine.arguments.contains("--pictures") {
        try await ResearchLive.pictures(root)
        if CommandLine.arguments.contains("--rest-wikidata") { return }
    }
    if CommandLine.arguments.contains("--records") { await ResearchLive.records(root) }
    if CommandLine.arguments.contains("--open") { try await ResearchLive.open() }
    if CommandLine.arguments.contains("--sources") || CommandLine.arguments.contains("--propose") { try await sourcesLive(desk) }
    if CommandLine.arguments.contains("--research") { await ResearchLive.research(root, check) }
    if CommandLine.arguments.contains("--online") { try await ResearchLive.online(desk, check) }
    if CommandLine.arguments.contains("--machine") { try await ModelsLive.machine() }
    if CommandLine.arguments.contains("--embedding") {
        try check(try await ModelsLive.embedding(desk, root), "Verified Hub weight download and local vector retrieval")
    }
    if CommandLine.arguments.contains("--model") { try await ResearchLive.model(desk, root, check) }
    if CommandLine.arguments.contains("--trial") {
        try await ModelsLive.trial()
        return
    }
    if CommandLine.arguments.contains("--advisor") {
        try await ModelsLive.advisor()
        return
    }
    if CommandLine.arguments.contains("--followup-case") { try await ResearchLive.followUpCase() }
    if CommandLine.arguments.contains("--media") { try await ModelsLive.media(root, check) }

    // ---- 58 --------------------------------------------------------------------------------
    desk.close()
    db = nil
    let reopened = try Desk(root)
    db = reopened
    try check(try reopened.cases().contains { $0.status == "Published" && $0.notes == "Reviewed copies" }, "Persistent archive")
    try reopened.set("projector:old.gguf", "off")
    try reopened.set("projector:picked.gguf", "/models/mmproj-picked.gguf")
    try reopened.set("projector:/Users/ana/Library/Application Support/RedStringNews/models/a.gguf", "")
    try reopened.set("projector:C:\\Users\\ana\\models\\b.gguf", "")
    try reopened.set("projector:/home/ana/.local/share/RedStringNews/models/c.gguf", "")
    try reopened.set("projector-format", "")
    reopened.close()
    db = nil
    let upgraded = try Desk(root)
    try check(try upgraded.setting("projector:old.gguf", "auto") == ""
                && upgraded.setting("projector:picked.gguf") == "/models/mmproj-picked.gguf"
                && upgraded.setting("projector:/Users/ana/Library/Application Support/RedStringNews/models/a.gguf") == "auto"
                && upgraded.setting("projector:C:\\Users\\ana\\models\\b.gguf", "auto") == ""
                && upgraded.setting("projector:/home/ana/.local/share/RedStringNews/models/c.gguf", "auto") == ""
                && upgraded.setting("projector-format") == "2",
              "Picture reader settings read the same on every system")
    upgraded.close()
    try sourceChecks()
    try scoreChecks()
    try storeChecks()
    try updateChecks()
    try await pieceChecks()
    try learningChecks()
    try guideChecks()
}

do {
    try await run()
    if !todo.isEmpty {
        FileHandle.standardError.write(Data("\(todo.count) checks are not implemented yet (TODO above); the run is incomplete.\n".utf8))
        status = 2
    }
} catch let failed as CheckFailed {
    FileHandle.standardError.write(Data("FAIL \(failed.name)\n".utf8))
    status = 1
} catch {
    FileHandle.standardError.write(Data("FAIL \(errorMessage(error))\n".utf8))
    status = 1
}
db?.close()
remove(root)
exit(status)

func fixtureFacts(_ fixture: JSONValue) -> [Fact] {
    func str(_ n: JSONValue, _ key: String) -> String { n[key]?.text ?? "" }
    func num(_ n: JSONValue, _ key: String) -> Int64 { n[key]?.int ?? 0 }
    return (fixture["facts"]?.array ?? []).map { n in
        Fact(id: num(n, "id"), subject: num(n, "subject"), subjectName: str(n, "subjectName"), subjectKind: str(n, "subjectKind"),
             relation: str(n, "relation"), object: num(n, "object"), objectName: str(n, "objectName"), objectKind: str(n, "objectKind"),
             value: str(n, "value"), date: str(n, "date"), source: num(n, "source"), quote: str(n, "quote"),
             status: str(n, "status").isEmpty ? "proposed" : str(n, "status"), origin: "model",
             modality: str(n, "modality").isEmpty ? "stated" : str(n, "modality"), amount: str(n, "amount"), role: str(n, "role"),
             place: str(n, "place"), until: str(n, "until"))
    }
}

/// The `fine` map of a fixture, by party id.
func fixtureFine(_ fixture: JSONValue) -> [Int64: String] {
    var fine: [Int64: String] = [:]
    for m in fixture["fine"]?.members ?? [] { if let id = Int64(m.key) { fine[id] = m.value.text } }
    return fine
}

/// Section 3c: at most 60 links show, shared out across the sets (patterns.md 1).
func cappedCheck() throws {
    var sets = (0..<24).map { i in
        (0..<5).map { j in Link(id: 0, caseId: 0, kind: "timing", signature: "s\(i):\(j)", title: "", detail: "", facts: [], score: 1, status: "new", created: "") }
    }
    sets[1] = Array(sets[1].prefix(1))
    let kept = Connections.capped(sets)
    let expected = (0..<24).flatMap { i in (0..<(i == 1 ? 1 : i <= 13 ? 3 : 2)).map { "s\(i):\($0)" } }
    try check(kept.count == 60 && kept.map(\.signature) == expected, "No more than 60 links show, shared out across the sets")
}

/// Section 3b: every breaker writes exactly the lines its fixture expects (shared/spec/breakers.md 5).
func broken() throws {
    for b in Breakers.all { try broke(b, try Shared.json("fixtures/breakers/" + b.id + ".json")) }
    for pack in Packs.builtin {
        for b in pack.breakers {
            guard let bytes = pack.files["fixtures/breakers/\(b.id).json"] else { throw NewsroomError.invalidData("Missing fixture for " + b.id) }
            try broke(b, try DotnetJSON.parse(bytes: bytes))
        }
    }
}

func broke(_ b: Breakers.Breaker, _ fixture: JSONValue) throws {
    let all = fixtureFacts(fixture)
    let usable = all.filter { $0.modality != "not" }
    let caseSources = (fixture["case"]?.array ?? []).compactMap(\.int)
    var titles: [Int64: String] = [:]
    for f in all { titles[f.source] = "source \(f.source)" }
    let context = Connections.context(usable, caseSources, [], titles, [:], nil)
    var sources: [Int64: Breakers.Source] = [:]
    for n in fixture["sources"]?.array ?? [] {
        let id = n["id"]?.int ?? 0
        sources[id] = Breakers.Source(id: id, title: n["title"]?.text ?? "", url: n["url"]?.text ?? "", date: n["date"]?.text ?? "",
                                      confidential: n["confidential"]?.bool ?? false)
    }
    let fine = fixtureFine(fixture)
    context.fine = { fine[$0] ?? "" }
    let rulings = (fixture["rulings"]?.array ?? []).map { n in
        Breakers.Ruling(pattern: n["pattern"]?.text ?? "", status: n["status"]?.text ?? "", reason: n["reason"]?.text ?? "",
                        facts: (n["facts"]?.array ?? []).compactMap(\.int), against: (n["against"]?.array ?? []).map(\.text))
    }
    let evidence = Breakers.Evidence(all: all, sources: sources, fine: { fine[$0] ?? "" }, rulings: rulings)
    let links = fixture["links"]?.array ?? []
    let expect = fixture["expect"]?.array ?? []
    var ok = links.count == expect.count
    var i = 0
    while ok && i < links.count {
        let ids = (links[i]["facts"]?.array ?? []).compactMap(\.int)
        let link = Link(id: 0, caseId: 0, kind: links[i]["kind"]?.text ?? "", signature: "fixture:\(i)", title: "", detail: "", facts: ids,
                        score: 1, status: "new", created: "", pattern: links[i]["pattern"]?.text ?? "")
        let lines = Breakers.lines(b, link, ids.compactMap { evidence.byId[$0] }, context, evidence)
        let want = (expect[i].array ?? []).map(\.text)
        ok = lines.count == want.count && zip(lines, want).allSatisfy { DotnetText.ordinalEquals($0, $1) }
        if !ok {
            FileHandle.standardError.write(Data("\(b.id) link \(i): got [\(lines.joined(separator: " | "))]\n".utf8))
        }
        i += 1
    }
    try check(ok, "Breaker " + b.id)
}

/// Section 3c: links on a desk carry strength, confidence, for and against; dismissal reasons are learned.
@discardableResult
func weighed(_ db: Desk) throws -> Int64 {
    let grant = try db.keep("Port grant record", "https://records.example/port-grant", "Tern Logistics donated $40,000 to Friends of Orrin Marsh in April 2021.", "2021-05-01")
    let minutes = try db.keep("Port council minutes", "https://council.example/minutes-2022", "Orrin Marsh chairs the Port Council. The Port Council awarded Tern Logistics a berth contract in January 2022. Orrin Marsh leads Friends of Orrin Marsh.", "2022-02-01")
    let column = try db.keep("Dock talk", "https://news.example/opinion/dock-talk", "Tern Logistics donated to Friends of Orrin Marsh in April 2021, and look what happened.", "2022-03-01")
    try Facts.store(db, grant, [RecordFact(subject: "Tern Logistics", subjectKind: "organization", relation: "donated_to", object: "Friends of Orrin Marsh", objectKind: "organization", date: "2021-04", line: "Tern Logistics donated $40,000 to Friends of Orrin Marsh in April 2021.")])
    try Facts.store(db, minutes, [
        RecordFact(subject: "Orrin Marsh", subjectKind: "person", relation: "leads", object: "Port Council", objectKind: "organization", date: "2019", line: "Orrin Marsh chairs the Port Council."),
        RecordFact(subject: "Port Council", subjectKind: "organization", relation: "contracted_with", object: "Tern Logistics", objectKind: "organization", date: "2022-01", line: "The Port Council awarded Tern Logistics a berth contract in January 2022."),
        RecordFact(subject: "Orrin Marsh", subjectKind: "person", relation: "leads", object: "Friends of Orrin Marsh", objectKind: "organization", date: "", line: "Orrin Marsh leads Friends of Orrin Marsh."),
    ])
    try Facts.store(db, column, [RecordFact(subject: "Tern Logistics", subjectKind: "organization", relation: "donated_to", object: "Friends of Orrin Marsh", objectKind: "organization", date: "2021-04", line: "Tern Logistics donated to Friends of Orrin Marsh in April 2021, and look what happened.")])
    let id = try db.saveDraft(Draft(title: "Port berth", summary: "A shipper gave to a council chair's group.",
                                    claims: [Claim(text: "Donation", source: grant.id, quote: "Tern Logistics donated $40,000")],
                                    openQuestion: "Was the berth connected?"), "fixture", [grant])
    try db.addCaseSources(id, [grant.id])
    try db.addFigure(id, "Tern Logistics", "organization", "Donor")
    try db.addFigure(id, "Orrin Marsh", "person", "Chair")
    func timed(_ links: [Link], _ source: Int64) throws -> Link? {
        for l in links where l.pattern == "timing.money-then-favor" {
            if try db.factsByIds(l.facts).contains(where: { $0.source == source && $0.relation == "donated_to" }) { return l }
        }
        return nil
    }
    func lines(_ s: String) -> [String] { DotnetText.split(s, "\n") }
    let found = try Connections.find(db, id)
    let plain = try timed(found, grant.id)
    let opinion = try timed(found, column.id)
    _ = try db.saveLinks(id, found)
    let stored = try timed(try db.links(id), grant.id)
    var ok = false
    if let plain, let opinion, let stored {
        ok = plain.strength > 0 && plain.strength <= 1
            && plain.confidence > opinion.confidence && plain.confidence < 1
            && lines(plain.support).contains("2 independent sources")
            && lines(plain.support).contains { DotnetText.endsWithOrdinal($0, ": also in 1 other source") }
            && lines(opinion.against).contains("src.opinion\tDock talk is opinion, not reporting.")
            && !DotnetText.containsOrdinal(plain.against, "src.opinion")
            && stored.confidence == plain.confidence && stored.support == plain.support && stored.against == plain.against && stored.strength == plain.strength
    }
    try check(ok, "Links carry strength, confidence and the case for and against them")
    guard let plain, let stored, let dismissed = try timed(try db.links(id), column.id) else {
        throw NewsroomError.invalidOperation("Sequence contains no matching element")
    }
    try db.judgeLink(dismissed.id, "dismissed", "identity")
    let again = try timed(try Connections.find(db, id), grant.id)
    try db.judgeLink(stored.id, "dismissed", "not a reason")
    let unknownReason = try db.linkById(stored.id)?.reason
    try db.judgeLink(stored.id, "new")
    let dismissedReason = try db.linkById(dismissed.id)?.reason
    let finalReason = try db.linkById(stored.id)?.reason
    var learned = false
    if let again {
        learned = dismissedReason == "identity" && unknownReason == "" && finalReason == ""
            && again.confidence < plain.confidence
            && lines(again.against).contains("ruling.reason\tAn editor dismissed a link between Tern Logistics and Friends of Orrin Marsh and Port Council: Same name, different party.")
            && lines(again.against).contains("ruling.record\tEditors dismissed 1 of 1 links like this")
    }
    try check(learned, "Editors' reasons for dismissing teach the finder")
    return id
}

/// Section 3c: a shape nobody wrote a pattern for is found among ordinary facts (generate.md 1).
func shaped() throws {
    let fixture = try Shared.json("fixtures/patterns/shape.unusual.json")
    let facts = fixtureFacts(fixture)
    let caseSources = (fixture["case"]?.array ?? []).compactMap(\.int)
    var titles: [Int64: String] = [:]
    for f in facts { titles[f.source] = "source \(f.source)" }
    let sets = try Connections.runSets(Patterns.sets, Connections.context(facts, caseSources, [], titles, [:], nil))
    let shapes = sets[sets.count - 1]
    let planted: [Int64] = [1, 2, 3]
    let last = Patterns.sets[Patterns.sets.count - 1].patterns
    try check(last.count == 1 && last[0].operator == "shape"
              && !shapes.isEmpty && shapes[0].facts.sorted() == planted
              && sets.dropLast().allSatisfy { s in s.allSatisfy { l in !planted.allSatisfy(l.facts.contains) } },
              "An unusual shape is found without a pattern for it")
}

/// Section 3c: an editor names a link's shape, and the library runs it first (generate.md 3).
func namedCheck(_ db: Desk, _ berth: Int64) throws {
    guard let link = try db.links(berth).first(where: { $0.pattern == "timing.money-then-favor" }) else {
        throw NewsroomError.invalidOperation("Sequence contains no matching element")
    }
    let id = try db.namePattern(link.id, "Berth for {donations}!")
    let taken = try db.namePattern(link.id, "berth for donations")
    let empty = try db.namePattern(link.id, " !! ")
    let found = try Connections.find(db, berth)
    let stored = try db.namedPatterns().count
    var ok = id == "named.berth-for-donations" && taken == "" && empty == "" && stored == 1
    if let first = found.first {
        ok = ok && first.pattern == id && first.kind == "chain" && first.facts.sorted() == link.facts.sorted()
            && DotnetText.startsWithOrdinal(first.title, "Berth for donations!: Tern Logistics donated to Friends of Orrin Marsh; Port Council had a contract with Tern Logistics")
            && found.filter { $0.pattern == id }.count == 2
    } else {
        ok = false
    }
    try check(ok, "An editor names a shape, and the library runs it first")
}

/// A sample pack of shared/fixtures/packs, written out to a new `rsn-domain-pack-<32 hex>` folder as an
/// editor would have it.
func samplePack(_ name: String) throws -> String {
    let folder = tempPath("rsn-domain-pack-" + DotnetText.guidN())
    let fm = FileManager.default
    try fm.createDirectory(atPath: folder, withIntermediateDirectories: true)
    guard let from = Shared.url("fixtures/packs/" + name)?.path else { throw NewsroomError.io("Missing sample pack " + name) }
    for case let rel as String in fm.enumerator(atPath: from)?.allObjects ?? [] where rel.hasSuffix(".json") {
        let source = (from as NSString).appendingPathComponent(rel)
        var isDirectory: ObjCBool = false
        if !fm.fileExists(atPath: source, isDirectory: &isDirectory) || isDirectory.boolValue { continue }
        let target = (folder as NSString).appendingPathComponent(rel)
        try fm.createDirectory(atPath: (target as NSString).deletingLastPathComponent, withIntermediateDirectories: true)
        try fm.copyItem(atPath: source, toPath: target)
    }
    return folder
}

/// Section 3c: a pack written as data alone, once imported, finds its cases; removed, it stops (packs.md 6).
func packed(_ db: Desk, _ berth: Int64) throws {
    let folder = try samplePack("harbour")
    let pack: Packs.Pack
    do {
        pack = try db.importPack(folder)
        remove(folder)
    } catch {
        remove(folder)
        throw error
    }
    let fm = FileManager.default
    let copy = ((db.root as NSString).appendingPathComponent("packs") as NSString).appendingPathComponent("harbour")
    func has(_ rel: String) -> Bool { fm.fileExists(atPath: (copy as NSString).appendingPathComponent(rel)) }
    let copied = has("pack.json") && has("patterns.json") && has("fixtures/patterns/harbour.donor-contractor.json") && !has("notes.txt.json")
    let imported = try db.importedPacks()
    let found = try Connections.find(db, berth).filter { $0.pattern == "harbour.donor-contractor" }
    try db.removePack("harbour")
    let after = try Connections.find(db, berth)
    try check(pack.id == "harbour" && copied && imported.count == 1 && imported[0].author == "Harbour Desk" && imported[0].version == "2"
              && found.count == 2 && found.allSatisfy { $0.title == "Tern Logistics gave to Friends of Orrin Marsh (2021-04), then won a contract from Port Council (2022-01)" }
              && after.allSatisfy { $0.pattern != "harbour.donor-contractor" } && !fm.fileExists(atPath: copy) && (try db.importedPacks()).isEmpty,
              "A domain pack written as data alone finds its cases")
}

/// Section 3c: a pack that names code, a path or another's ids is refused whole (packs.md 3).
func refused(_ db: Desk) throws {
    var folders: [String] = []
    defer { for f in folders { remove(f) } }
    for name in ["bad-reserved", "bad-code", "bad-path", "bad-prefix"] { folders.append(try samplePack(name)) }
    let builtin = tempPath("rsn-domain-pack-" + DotnetText.guidN())
    folders.append(builtin)
    for name in Packs.builtin[0].paths {
        let file = (builtin as NSString).appendingPathComponent(name)
        try FileManager.default.createDirectory(atPath: (file as NSString).deletingLastPathComponent, withIntermediateDirectories: true)
        try Data(Packs.builtin[0].files[name]!).write(to: URL(fileURLWithPath: file))
    }
    var count = 0
    for folder in folders {
        do {
            try db.importPack(folder)
        } catch let e as NewsroomError {
            if case .invalidData = e { count += 1 } else { throw e }
        }
    }
    for f in folders { remove(f) }
    folders = []
    let badCode = ((db.root as NSString).appendingPathComponent("packs") as NSString).appendingPathComponent("bad-code")
    try check(count == 5 && (try db.importedPacks()).isEmpty && !FileManager.default.fileExists(atPath: badCode)
              && Packs.builtin.map(\.id) == ["shells", "public-contracts", "campaign-money", "lobbying-and-influence", "charities-and-nonprofits", "markets", "buyouts", "digital-currency", "sanctions-and-trade", "tech-infrastructure", "data-and-surveillance", "energy-and-utilities", "pollution-and-permits", "land-and-housing", "farming-and-food", "drugs-and-devices", "health-billing", "work-and-supply-chains", "policing-and-courts", "schools-and-universities", "media-and-influence"],
              "A pack that would run code or break a rule is refused")
}

/// Section 3c: the newsroom's named patterns leave as a pack and come back in (packs.md 7).
func exported(_ db: Desk, _ berth: Int64) throws {
    let folder = tempPath("rsn-domain-pack-" + DotnetText.guidN())
    let pack: Packs.Pack
    let imported: Packs.Pack
    do {
        pack = try db.exportPack(folder, "port-desk", "Port desk", "Port Desk", "Shapes our editors named.")
        imported = try db.importPack(folder)
        remove(folder)
    } catch {
        remove(folder)
        throw error
    }
    let found = try Connections.find(db, berth)
    try db.removePack("port-desk")
    try check(pack.sets.count == 1 && pack.sets[0].patterns.count == 1 && pack.sets[0].patterns[0].id == "port-desk.berth-for-donations"
              && pack.sources == ["Patterns named by the editors of Port Desk"] && imported.author == "Port Desk"
              && found.filter { $0.pattern == "port-desk.berth-for-donations" }.count == 2,
              "The newsroom's named patterns travel as a pack")
}

/// Section 3c: lenses cross every domain; a case's questions become its research steps (packs.md 5).
func asked(_ db: Desk, _ berth: Int64) throws {
    let crossing = Lenses.crossing(Lenses.all + Packs.builtin.flatMap(\.lenses), Lenses.domains + Packs.builtin.flatMap(\.domains))
    let added = try db.askLenses(berth)
    let again = try db.askLenses(berth)
    let asked = try db.followUps(berth).filter { $0.link == 0 }.map { "\($0.tool)|\($0.argument)|\($0.question)" }
    let want = [
        "companies|Tern Logistics|Who really owns Tern Logistics?",
        "filings|Friends of Orrin Marsh beneficial owner|Who controls Friends of Orrin Marsh behind its nonprofits and charities structure?",
        "donations|Tern Logistics|Whom has Tern Logistics given political money to?",
        "web|Friends of Orrin Marsh registered address|Which other nonprofits and charities share Friends of Orrin Marsh's owners, address or agent?",
        "ties|Tern Logistics|Who are Tern Logistics' documented partners, relatives and boards?",
        "documents|Friends of Orrin Marsh accounts|Where did the money in Friends of Orrin Marsh come from, and where did it go?",
        "spending|Tern Logistics|What public money has Tern Logistics received?",
        "web|Friends of Orrin Marsh foreign investor|Is there foreign money behind Friends of Orrin Marsh?",
    ]
    if asked != want || crossing != 12942 || added != 8 || again != 0 {
        FileHandle.standardError.write(Data("crossing \(crossing), added \(added), again \(again)\n\(asked.joined(separator: "\n"))\n".utf8))
    }
    try check(crossing == 12942 && added == 8 && again == 0 && asked.count == want.count && zip(asked, want).allSatisfy { DotnetText.ordinalEquals($0, $1) },
              "Lenses cross every domain, and a case's questions become research steps")
}

/// `JsonNode.DeepEquals`: objects by member name in any order, numbers by value.
func jsonDeepEquals(_ a: JSONValue, _ b: JSONValue) -> Bool {
    switch (a, b) {
    case (.object(let x), .object(let y)):
        guard x.count == y.count else { return false }
        return x.allSatisfy { m in y.contains { DotnetText.ordinalEquals($0.key, m.key) && jsonDeepEquals(m.value, $0.value) } }
    case (.array(let x), .array(let y)):
        return x.count == y.count && zip(x, y).allSatisfy { jsonDeepEquals($0, $1) }
    case (.string(let x), .string(let y)):
        return DotnetText.ordinalEquals(x, y)
    default:
        if let x = a.double, let y = b.double { return x == y }
        return a == b
    }
}

/// Section 3c: harvested schemes (harvest.md 9).
func harvestedCheck(_ db: Desk) throws {
    guard let folder = Shared.url("fixtures/harvest")?.path else { throw NewsroomError.io("Missing fixtures/harvest") }
    let names = try FileManager.default.contentsOfDirectory(atPath: folder)
        .filter { DotnetText.endsWithOrdinal($0, ".json") }
        .map { DotnetText.prefix($0, DotnetText.length($0) - 5) }
        .sorted(by: DotnetText.ordinalLess)
    var sources: [Article] = []
    var results: [(name: String, ok: Bool)] = []
    for name in names {
        let fixture = try Shared.json("fixtures/harvest/" + name + ".json")
        let t = Harvest.read(DotnetJSON.encode(fixture["answer"] ?? .null))
        let got = try t.map { try DotnetJSON.parse(Harvest.toJson($0)) } ?? .null
        var ok = jsonDeepEquals(got, fixture["expect"] ?? .null)
        if let t {
            let again = Harvest.toJson(try Harvest.fromJson(Harvest.toJson(t)))
            ok = ok && DotnetText.ordinalEquals(again, Harvest.toJson(t))
        }
        if !ok { FileHandle.standardError.write(Data("harvest \(name): got \(DotnetJSON.encode(got))\n".utf8)) }
        results.append((name, ok))
        let a = try db.keep(fixture["title"]?.text ?? "", fixture["url"]?.text ?? "", fixture["text"]?.text ?? "", fixture["date"]?.text ?? "")
        try db.addHarvest(a.id, t)
        sources.append(a)
    }
    for r in results { try check(r.ok, "Harvest " + r.name) }

    // Templates of one shape merge, count their cases and keep where each came from.
    let library = try db.harvestLibrary()
    var merged = try db.harvests().count == 4 && library.count == 3 && sources.count >= 2
    for a in sources {
        if try !db.harvested(a.id) { merged = false }
    }
    if merged, let first = library.first {
        merged = first.id == "harvest.kickbacks-for-county-paving-contracts" && first.count == 2
            && first.sources == [sources[0].id, sources[1].id]
            && first.outcomes.map { "\($0.key)=\($0.value)" }.joined(separator: ",") == "convicted=1,pleaded=1"
            && first.flags.count == 3 && first.caught.count == 2
            && library.map(\.id) == ["harvest.kickbacks-for-county-paving-contracts", "harvest.hidden-ownership-of-a-supplier-by-a-purchasing-official",
                                     "harvest.straw-donors-reimbursed-by-an-employer"]
    } else {
        merged = false
    }
    try check(merged, "Harvested templates of one shape merge and count their cases")

    // A harvested scheme finds its twin in a new case, and not the same acts in the other order.
    func twin(_ award: String, _ paid: String) throws -> Link? {
        let facts = [
            Fact(id: 1, subject: 1, subjectName: "Dunmore City", subjectKind: "organization", relation: "awarded_contract_to", object: 2,
                 objectName: "Kell Builders", objectKind: "organization", value: "", date: award, source: 1, quote: "q", status: "found", origin: "model"),
            Fact(id: 2, subject: 2, subjectName: "Kell Builders", subjectKind: "organization", relation: "paid", object: 3,
                 objectName: "Ray Ashe", objectKind: "person", value: "", date: paid, source: 1, quote: "q", status: "found", origin: "model"),
            Fact(id: 3, subject: 3, subjectName: "Ray Ashe", subjectKind: "person", relation: "works_for", object: 1,
                 objectName: "Dunmore City", objectKind: "organization", value: "", date: "", source: 2, quote: "q", status: "found", origin: "model"),
        ]
        let context = Connections.context(facts, [1, 2], [], [1: "source 1", 2: "source 2"], [:], nil)
        return try Connections.runSets([try Harvest.set(library)], context).joined()
            .first { $0.pattern == "harvest.kickbacks-for-county-paving-contracts" }
    }
    let found = try twin("2022-01", "2022-03")
    try check(found?.title == "Kickbacks for county paving contracts (2 cases on the record): Dunmore City awarded a contract to Kell Builders; Kell Builders paid Ray Ashe; Ray Ashe works or worked for Dunmore City"
              && found?.facts.sorted() == [1, 2, 3] && (try twin("2022-03", "2022-01")) == nil,
              "A harvested scheme finds its twin in a case")

    try check(Harvest.isRecord("https://www.justice.gov/opa/pr/x") && Harvest.isRecord("https://oig.hhs.gov/fraud/x") && Harvest.isRecord("https://sec.gov/x")
              && !Harvest.isRecord("https://justice.gov.example/x") && !Harvest.isRecord("https://notjustice.gov/x")
              && !Harvest.isRecord("https://records.example/press/x") && !Harvest.isRecord("not a url"),
              "Only the public record of enforcement is harvested")

    // The harvested schemes leave as a pack, each traceable to its cases, and come back in.
    let packFolder = tempPath("rsn-domain-pack-" + DotnetText.guidN())
    let pack: Packs.Pack
    let imported: Packs.Pack
    do {
        pack = try db.exportHarvest(packFolder, "harvest-desk", "Harvested schemes", "Harvest Desk", "Schemes from the public record.")
        imported = try db.importPack(packFolder)
        try db.removePack("harvest-desk")
        remove(packFolder)
    } catch {
        remove(packFolder)
        throw error
    }
    try check(pack.sets.count == 1
              && pack.sets[0].patterns.map(\.id) == library.map { "harvest-desk." + DotnetText.substring($0.id, from: DotnetText.length("harvest.")) }
              && pack.sources.count == 4 && pack.sources[0] == sources[0].title + " (" + sources[0].url + ")" && imported.id == "harvest-desk",
              "Harvested schemes travel as a pack that names their cases")
}

/// The fixture names of one folder of shared/fixtures, without .json, in ordinal order.
func fixtureNames(_ folder: String) throws -> [String] {
    guard let path = Shared.url("fixtures/" + folder)?.path else { throw NewsroomError.io("Missing fixtures/" + folder) }
    return try FileManager.default.contentsOfDirectory(atPath: path)
        .filter { DotnetText.endsWithOrdinal($0, ".json") }
        .map { DotnetText.prefix($0, DotnetText.length($0) - 5) }
        .sorted(by: DotnetText.ordinalLess)
}

/// A pattern fixture's context, no board (patterns.md 8).
func fixtureContext(_ fixture: JSONValue) -> Patterns.Context {
    let facts = fixtureFacts(fixture).filter { $0.modality != "not" }
    let caseSources = (fixture["case"]?.array ?? []).compactMap(\.int)
    var titles: [Int64: String] = [:]
    for f in facts { titles[f.source] = "source \(f.source)" }
    let context = Connections.context(facts, caseSources, [], titles, [:], nil)
    let fine = fixtureFine(fixture)
    context.fine = { fine[$0] ?? "" }
    return context
}

/// `value.ToString("0.000")`: the double to 15 significant digits, then rounded half away from
/// zero to 3 decimals.
func netFixed3(_ value: Double) -> String {
    if value == 0 || !value.isFinite { return "0.000" }
    let e = String(format: "%.14e", abs(value))
    let parts = e.split(separator: "e")
    let digits = Array(parts[0].replacingOccurrences(of: ".", with: "")).map { Int(String($0))! }
    let exponent = Int(parts[1])!
    // digits[k] stands for 10^(exponent - k); keep those at 10^-3 and above, the next one rounds.
    let keep = exponent + 4
    var n = 0
    if keep >= 0 {
        for k in 0..<keep { n = n * 10 + (k < digits.count ? digits[k] : 0) }
        if keep < digits.count && digits[keep] >= 5 { n += 1 }
    }
    let sign = value < 0 && n > 0 ? "-" : ""
    return "\(sign)\(n / 1000).\(DotnetText.pad(n % 1000, 3))"
}

/// Section 3c: predicted ties, brainstormed ideas and learned patterns (learn.md 5).
func learnt(_ db: Desk, _ berth: Int64) throws -> Int64 {
    var results: [(name: String, ok: Bool)] = []
    for name in try fixtureNames("predict") {
        let fixture = try Shared.json("fixtures/predict/" + name + ".json")
        let c = fixtureContext(fixture)
        let got = JSONValue.strings(Predict.ties(c).map {
            "\(c.graph.names[$0.a] ?? "")|\(c.graph.names[$0.b] ?? "")|\(netFixed3($0.score))|\($0.question)|\($0.argument)"
        })
        let ok = jsonDeepEquals(got, fixture["expect"] ?? .null)
        if !ok { FileHandle.standardError.write(Data("predict \(name): got \(DotnetJSON.encode(got))\n".utf8)) }
        results.append(("Predict " + name, ok))
    }
    for name in try fixtureNames("brainstorm") {
        let fixture = try Shared.json("fixtures/brainstorm/" + name + ".json")
        let c = fixtureContext(fixture)
        let ideas = Brainstorm.read(DotnetJSON.encode(fixture["answer"] ?? .null))
        let got = JSONValue.obj(
            ("ideas", .int(Int64(ideas.count))),
            ("links", JSONValue.strings(Brainstorm.links(ideas, c).map { "\($0.signature)|\($0.title)|\(netFixed3($0.score))" })),
            ("steps", JSONValue.strings(ideas.filter { Brainstorm.proof($0, c) == nil && !$0.question.isEmpty }.map {
                "\($0.question)|\($0.tool)|\(Desk.followUpArgument($0.tool, $0.argument))"
            }))
        )
        var ok = jsonDeepEquals(got, fixture["expect"] ?? .null)
        for i in ideas {
            let again = Brainstorm.toJson(try Brainstorm.fromJson(Brainstorm.toJson(i)))
            ok = ok && DotnetText.ordinalEquals(again, Brainstorm.toJson(i))
        }
        ok = ok && Brainstorm.read("[]").isEmpty && Brainstorm.read("not json").isEmpty && Brainstorm.read("{\"Ideas\": 3}").isEmpty
        if !ok { FileHandle.standardError.write(Data("brainstorm \(name): got \(DotnetJSON.encode(got))\n".utf8)) }
        results.append(("Brainstorm " + name, ok))
    }
    for r in results { try check(r.ok, r.name) }

    // An accepted link becomes a pattern, which finds its twin in another case and not the link itself.
    guard let link = try db.links(berth).first(where: { $0.pattern == "timing.money-then-favor" }) else {
        throw NewsroomError.invalidOperation("Sequence contains no matching element")
    }
    try db.judgeLink(link.id, "accepted")
    let learned = try db.learnedPatterns()
    let same = try Connections.find(db, berth).filter { DotnetText.startsWithOrdinal($0.pattern, "learned.") }
    let gift = try db.keep("Dock fund record", "https://records.example/dock-fund", "Gannet Shipping donated $25,000 to Friends of Ivo Lund in March 2020.", "2020-04-01")
    let board = try db.keep("Dock board minutes", "https://board.example/minutes-2021", "Ivo Lund chairs the Dock Board. The Dock Board contracted with Gannet Shipping in May 2021.", "2021-06-01")
    try Facts.store(db, gift, [RecordFact(subject: "Gannet Shipping", subjectKind: "organization", relation: "donated_to", object: "Friends of Ivo Lund", objectKind: "organization", date: "2020-03", line: "Gannet Shipping donated $25,000 to Friends of Ivo Lund in March 2020.")])
    try Facts.store(db, board, [
        RecordFact(subject: "Ivo Lund", subjectKind: "person", relation: "leads", object: "Dock Board", objectKind: "organization", date: "2018", line: "Ivo Lund chairs the Dock Board."),
        RecordFact(subject: "Dock Board", subjectKind: "organization", relation: "contracted_with", object: "Gannet Shipping", objectKind: "organization", date: "2021-05", line: "The Dock Board contracted with Gannet Shipping in May 2021."),
        RecordFact(subject: "Ivo Lund", subjectKind: "person", relation: "leads", object: "Friends of Ivo Lund", objectKind: "organization", date: "", line: "Ivo Lund chairs the Dock Board."),
    ])
    let dock = try db.saveDraft(Draft(title: "Dock board", summary: "A shipper gave to a board chair's group.",
                                      claims: [Claim(text: "Donation", source: gift.id, quote: "Gannet Shipping donated $25,000")],
                                      openQuestion: "Was the contract connected?"), "fixture", [gift])
    try db.addCaseSources(dock, [gift.id])
    let twins = try Connections.find(db, dock).filter { $0.pattern == "learned.timing-money-then-favor" }
    let twice = try db.learn(link.id)
    try db.judgeLink(link.id, "new")
    try check(learned.count == 1 && learned[0]["id"]?.text == "learned.timing-money-then-favor" && same.isEmpty && twice.isEmpty
              && twins.count == 1
              && DotnetText.ordinalEquals(twins[0].title, "Like a connection editors accepted: Gannet Shipping donated to Friends of Ivo Lund; Dock Board had a contract with Gannet Shipping")
              && (try db.learnedPatterns()).isEmpty,
              "An accepted link becomes a pattern that finds its twin in another case")

    // The ties the graph says are probably there become research steps, once.
    let before = Set(try db.followUps(dock).map(\.id))
    let added = try db.predictTies(dock)
    let again = try db.predictTies(dock)
    let asked = try db.followUps(dock).filter { !before.contains($0.id) }.map { "\($0.tool)|\($0.argument)|\($0.question)" }
    let want = [
        "web|Friends of Ivo Lund Dock Board|Is there a tie between Friends of Ivo Lund and Dock Board (2018\u{2013}2021)? Both are tied to Gannet Shipping and Ivo Lund.",
        "web|Gannet Shipping Ivo Lund|Is there a tie between Gannet Shipping and Ivo Lund (2018\u{2013}2021)? Both are tied to Dock Board and Friends of Ivo Lund.",
    ]
    if added != 2 || again != 0 || asked.count != want.count {
        FileHandle.standardError.write(Data("added \(added), again \(again)\n\(asked.joined(separator: "\n"))\n".utf8))
    }
    try check(added == 2 && again == 0 && asked.count == want.count && zip(asked, want).allSatisfy { DotnetText.ordinalEquals($0, $1) },
              "Predicted ties become research steps")

    // Brainstormed ideas reach the board only when the facts bear them out; the rest are questions.
    let thought = [
        Brainstorm.Idea("The shipper gave to the chair's group and won a contract.",
                        [Brainstorm.Act("Gannet Shipping", "donated to", "Friends of Ivo Lund"), Brainstorm.Act("Dock Board", "contracted with", "Gannet Shipping")],
                        "Did the chair vote on the contract?", "documents", "Dock Board vote Gannet Shipping"),
        Brainstorm.Idea("The chair owns part of the shipper.", [Brainstorm.Act("Ivo Lund", "owns", "Gannet Shipping")],
                        "Does Ivo Lund own shares in Gannet Shipping?", "companies", "Gannet Shipping"),
    ]
    let steps = try db.addIdeas(dock, thought)
    let stepsAgain = try db.addIdeas(dock, thought)
    let shown = try Connections.find(db, dock).filter { $0.pattern == "brainstorm" }
    try check(steps == 1 && stepsAgain == 0 && (try db.ideas(dock)).count == 2 && shown.count == 1
              && DotnetText.ordinalEquals(shown[0].title, "Imagined, then found on the record: The shipper gave to the chair's group and won a contract.")
              && shown[0].facts.count == 2
              && (try db.followUps(dock)).contains { $0.question == "Does Ivo Lund own shares in Gannet Shipping?" && $0.tool == "companies" },
              "Brainstormed ideas reach the board only when the facts bear them out")
    return dock
}

/// Section 3c: hypotheses, the sceptic, settle steps and watching (stories.md 8).
func told(_ db: Desk, _ dock: Int64) throws {
    var results: [(name: String, ok: Bool)] = []
    for name in try fixtureNames("stories") {
        let fixture = try Shared.json("fixtures/stories/" + name + ".json")
        let c = fixtureContext(fixture)
        var facts: [Int64: Fact] = [:]
        for f in fixtureFacts(fixture) { facts[f.id] = f }
        let links = (fixture["links"]?.array ?? []).enumerated().map { i, n in
            Link(id: Int64(i + 1), caseId: 0, kind: n["kind"]?.text ?? "", signature: n["signature"]?.text ?? "", title: n["title"]?.text ?? "", detail: "",
                 facts: (n["facts"]?.array ?? []).compactMap(\.int), score: n["score"]?.double ?? 0, status: "new", created: "",
                 pattern: n["pattern"]?.text ?? "", against: (n["against"]?.array ?? []).map(\.text).joined(separator: "\n"))
        }
        let got = JSONValue.obj(
            ("hypotheses", .array(Stories.build(links, facts, c).map { h in
                JSONValue.obj(
                    ("key", .string(h.key)),
                    ("account", .string(h.account)),
                    ("score", .string(netFixed3(h.score))),
                    ("cast", JSONValue.strings(h.cast.map { "\($0.name)|\($0.kind)|\($0.links)" })),
                    ("links", JSONValue.strings(h.links.map(\.signature))),
                    ("timeline", JSONValue.ints(h.timeline.map(\.id))),
                    ("money", JSONValue.ints(h.money)),
                    ("motive", JSONValue.ints(h.motive)),
                    ("means", JSONValue.ints(h.means)),
                    ("opportunity", JSONValue.ints(h.opportunity)),
                    ("innocent", JSONValue.strings(h.innocent)),
                    ("rival", JSONValue.strings(h.rival)),
                    ("matrix", JSONValue.strings(h.matrix.map { "\($0.fact)|\($0.guilty)|\($0.innocent)|\($0.rival)" })),
                    ("settle", JSONValue.strings(h.settle.map { "\($0.link)|\($0.question)|\($0.tool)|\(Desk.followUpArgument($0.tool, $0.argument))" }))
                )
            })),
            ("doubts", JSONValue.strings(Stories.doubts(DotnetJSON.encode(fixture["sceptic"] ?? .null)).map { "\($0.text)|\($0.question)|\($0.tool)|\($0.argument)" }))
        )
        let ok = jsonDeepEquals(got, fixture["expect"] ?? .null)
            && Stories.doubts("[]").isEmpty && Stories.doubts("not json").isEmpty && Stories.doubts("{\"Doubts\": {}}").isEmpty
        if !ok { FileHandle.standardError.write(Data("stories \(name): got \(DotnetJSON.encode(got))\n".utf8)) }
        results.append(("Story " + name, ok))
    }
    for r in results { try check(r.ok, r.name) }

    _ = try db.saveLinks(dock, try Connections.find(db, dock))
    let hypotheses = try db.hypotheses(dock)
    let first = hypotheses.first
    let account = "Friends of Ivo Lund and Dock Board: 6 connections, 2018\u{2013}2021. Strongest: Gannet Shipping donated to Friends of Ivo Lund (2020-03), then Dock Board had a contract with Gannet Shipping (2021-05)"
    try check(hypotheses.count == 1 && first != nil && netFixed3(first!.score) == "1.772" && first!.links.count == 6
              && DotnetText.ordinalEquals(first!.account, account)
              && DotnetText.startsWithOrdinal(Stories.brief(first!, [:]), "Account: " + first!.account + "\nFacts:\n- "),
              "Connections that share parties and fit in time become hypotheses")
    guard let first else { return }

    let key = first.key
    try db.watchHypothesis(dock, key)
    let quiet = try db.rewatch(dock)
    var weakest = first.links[0]
    for l in first.links where l.score < weakest.score { weakest = l }
    try db.judgeLink(weakest.id, "dismissed")
    let weaker = try db.rewatch(dock)
    try db.judgeLink(weakest.id, "new")
    let stronger = try db.rewatch(dock)
    try db.unwatchHypothesis(dock, key)
    try check(quiet.isEmpty && weaker.count == 1 && weaker[0].key == key && weaker[0].change == "weaker"
              && netFixed3(weaker[0].before) == "1.772" && netFixed3(weaker[0].after) == "1.662"
              && stronger.count == 1 && stronger[0].change == "stronger" && stronger[0].after == weaker[0].before && (try db.rewatch(dock)).isEmpty,
              "A watched hypothesis says when it grows stronger or weaker")

    let factsBefore = try db.allFacts().count
    let doubts = [
        Stories.Doubt("The contract may have been the lowest bid.", "Was Gannet Shipping the lowest bid for the Dock Board contract?", "documents", "Dock Board Gannet Shipping bids"),
        Stories.Doubt("Ivo Lund may have stood aside.", "Did Ivo Lund vote on the Gannet Shipping contract?", "government", "Ivo Lund Dock Board vote 2021"),
    ]
    let doubted = try db.addDoubts(dock, key, doubts)
    let again = try db.addDoubts(dock, key, doubts)
    try check(doubted == 2 && again == 0 && (try db.doubted(dock, key)) && !(try db.doubted(dock, "h:0")) && (try db.allFacts()).count == factsBefore,
              "The sceptic's doubts become research steps, never facts")

    let settled = try db.addSettle(dock, key)
    let steps = try db.followUps(dock).filter { $0.link != 0 }
    try check(settled == 6 && steps.count == 6 && steps[5].tool == "companies" && steps[5].argument == "Friends of Ivo Lund"
              && steps[0].question == "Ask Dock Board whether the money from Gannet Shipping was known when the decision on Gannet Shipping was taken."
              && steps.allSatisfy { s in first.links.contains { $0.id == s.link } }
              && (try db.addSettle(dock, key)) == 0 && (try db.addSettle(dock, "h:0")) == 0,
              "Every hypothesis says what would settle it")
}

/// Section 3c: layers, filters and why not (board.md 5).
func viewed(_ db: Desk, _ dock: Int64) throws {
    var results: [(name: String, ok: Bool)] = []
    for name in try fixtureNames("whynot") {
        let fixture = try Shared.json("fixtures/whynot/" + name + ".json")
        let c = fixtureContext(fixture)
        let all = fixtureFacts(fixture)
        var sources: [Int64: Breakers.Source] = [:]
        for n in fixture["sources"]?.array ?? [] {
            let id = n["id"]?.int ?? 0
            sources[id] = Breakers.Source(id: id, title: n["title"]?.text ?? "", url: n["url"]?.text ?? "", date: n["date"]?.text ?? "",
                                          confidential: n["confidential"]?.bool ?? false)
        }
        c.evidence = Breakers.Evidence(all: all, sources: sources, fine: c.fine, rulings: [])
        // The first party of that name, in the order the graph met them (as a .NET dictionary keeps it).
        var met: [Int64] = []
        var seen = Set<Int64>()
        for f in c.graph.facts {
            if seen.insert(f.subject).inserted { met.append(f.subject) }
            if f.object != 0 && seen.insert(f.object).inserted { met.append(f.object) }
        }
        func id(_ party: String) -> Int64 {
            met.first { DotnetText.ordinalEquals(c.graph.names[$0] ?? "", party) } ?? 0
        }
        let got = JSONValue.array((fixture["ask"]?.array ?? []).map { ask in
            let pair = ask.array ?? []
            let paths = WhyNot.ask(c, id(pair.first?.text ?? ""), id(pair.count > 1 ? pair[1].text : ""))
            return JSONValue.strings(paths.map { p in
                "\(p.facts.map(String.init).joined(separator: "-"))|\(netFixed3(p.confidence))|\(p.lines.joined(separator: " / "))"
            })
        })
        let ok = jsonDeepEquals(got, fixture["expect"] ?? .null)
        if !ok { FileHandle.standardError.write(Data("whynot \(name): got \(DotnetJSON.encode(got))\n".utf8)) }
        results.append(("Why not " + name, ok))
    }
    for r in results { try check(r.ok, r.name) }

    func f(_ relation: String, _ date: String) -> Fact {
        Fact(id: 0, subject: 1, subjectName: "A", subjectKind: "organization", relation: relation, object: 2, objectName: "B", objectKind: "organization",
             value: "", date: date, source: 1, quote: "q", status: "found", origin: "model")
    }
    let families = Ontology.families
    try check(Layers.all.count == 6 && families.allSatisfy { fam in Layers.all.filter { $0.families.contains { DotnetText.ordinalEquals($0, fam) } }.count == 1 }
              && Layers.of("paid").id == "money" && Layers.of("awarded_contract_to").id == "power" && Layers.of("related_to").id == "people"
              && Layers.of("knew_of").id == "knowledge" && Layers.of("located_in").id == "place" && Layers.of("works_for").id == "work"
              && Layers.of("nonsense").id == "work"
              && Layers.of([f("works_for", ""), f("paid", ""), f("paid", "")]).id == "money" && Layers.of([f("works_for", ""), f("paid", "")]).id == "work"
              && Layers.width(0) == 1.2 && Layers.width(0.5) == 2.4 && Layers.width(1) == 3.6 && Layers.width(2) == 3.6,
              "Strings take the colour of their layer and the weight of their confidence")

    let links = try db.allLinks(dock)
    var ids: [Int64] = []
    for id in links.flatMap(\.facts) where !ids.contains(id) { ids.append(id) }
    var facts: [Int64: Fact] = [:]
    for x in try db.factsByIds(ids) { facts[x.id] = x }
    let ivo = try db.known("Ivo Lund")?.id ?? 0
    let shown = LinkFilter().apply(links, facts)
    let weak = LinkFilter(weak: true).apply(links, facts)
    let money = LinkFilter(layer: "money", weak: true).apply(links, facts)
    let party = LinkFilter(party: ivo, weak: true).apply(links, facts)
    let years = LinkFilter(from: 2021, to: 2021, weak: true).apply(links, facts)
    let sure = LinkFilter(confidence: 0.8, weak: true).apply(links, facts)
    let pattern = LinkFilter(pattern: "brainstorm", weak: true).apply(links, facts)
    var after: [Link] = [], dismissed: [Link] = []
    if let first = shown.first {
        try db.judgeLink(first.id, "dismissed")
        after = LinkFilter().apply(try db.allLinks(dock), facts)
        dismissed = LinkFilter(dismissed: true).apply(try db.allLinks(dock), facts)
        try db.judgeLink(first.id, "new")
    }
    try check(links.count == 6 && shown.count == 1 && weak.count == 6 && money.count == 3 && party.count == 2 && years.count == 4
              && sure.count == 5 && pattern.count == 1 && after.isEmpty && dismissed.count == 1 && dismissed[0].id == shown[0].id,
              "Filters show only the links an editor asks for")

    let before = try db.allFacts().count
    let sample = try Sample.load(db)
    let sampleLinks = try db.allLinks(sample)
    let sampleStories = try db.hypotheses(sample)
    let sampleFacts = try db.allFacts().count - before
    try Sample.remove(db)
    let gone = try !db.cases().contains { $0.model == Sample.model } && db.allLinks(sample).isEmpty && db.allFacts().count == before
    try check(sampleFacts == 8 && sampleLinks.count == 13
              && sampleLinks[0].title == "Northbrook Water Authority is in 6 record lines but barely in the reporting"
              && sampleStories.count == 1 && sampleStories[0].links.count == 13 && gone,
              "The sample case shows its connections, and leaves nothing behind")
}

/// Section 3c: connections for a case among 100,000 facts are found within the budget (connections.md 11).
func quick() throws {
    var x: UInt64 = 1
    func r(_ m: Int) -> Int {
        x = x &* 6364136223846793005 &+ 1442695040888963407
        return Int((x >> 33) % UInt64(m))
    }
    let parties = 20000
    let kinds = ["person", "organization", "person", "organization", "organization", "place", "thing"]
    var facts: [Fact] = []
    facts.reserveCapacity(100000)
    for i in 1...100000 {
        let s = Int64(1 + r(r(parties) + 1))
        var o = Int64(1 + r(parties))
        if o == s { o = s % Int64(parties) + 1 }
        let relation = Facts.common[r(Facts.common.count - 1)]
        let year = 2005 + r(18)
        let month = 1 + r(12)
        facts.append(Fact(id: Int64(i), subject: s, subjectName: "Party \(s)", subjectKind: kinds[Int(s % 7)], relation: relation,
                          object: o, objectName: "Party \(o)", objectKind: kinds[Int(o % 7)], value: "",
                          date: "\(year)-\(DotnetText.pad(month, 2))", source: Int64(1 + (i - 1) / 4), quote: "q",
                          status: i % 3 == 0 ? "record" : "found", origin: "model"))
    }
    let clock = Date()
    var titles: [Int64: String] = [:]
    for f in facts where titles[f.source] == nil { titles[f.source] = "source \(f.source)" }
    let context = Connections.context(facts, (1...10).map { Int64($0) }, [], titles, [:], nil)
    var sources: [Int64: Breakers.Source] = [:]
    for id in titles.keys { sources[id] = Breakers.Source(id: id, title: "source \(id)", url: "", date: "", confidential: false) }
    context.evidence = Breakers.Evidence(all: facts, sources: sources, fine: { _ in "" }, rulings: [])
    let kept = Connections.capped(try Connections.runSets(Patterns.sets, context))
    let seconds = Date().timeIntervalSince(clock)
    FileHandle.standardError.write(Data("100,000 facts: \(String(format: "%.2f", seconds)) s, \(kept.count) links\n".utf8))
    try check(!kept.isEmpty && seconds < 8, "Connections among 100,000 facts are found in under 8 seconds")
}

/// Section 3a: every pattern with a fixture finds exactly what the fixture expects (shared/spec/patterns.md 8).
func patterned() throws {
    for set in Patterns.sets {
        for pattern in set.patterns where !pattern.fixture.isEmpty { try matched(set, pattern, try Shared.json("fixtures/" + pattern.fixture)) }
    }
    for pack in Packs.builtin {
        for set in pack.sets {
            for pattern in set.patterns where !pattern.fixture.isEmpty {
                guard let bytes = pack.files["fixtures/" + pattern.fixture] else { throw NewsroomError.invalidData("Missing fixture " + pattern.fixture) }
                try matched(set, pattern, try DotnetJSON.parse(bytes: bytes))
            }
        }
    }
}

// Check 57a: unnamed people, misspellings and pictures, on a desk of their own (checks.md 57a).
func traced() throws {
    let root = tempPath("rsn-traces-" + DotnetText.guidD())
    var ok = false
    do {
        let side = try Desk(root)
        defer { side.close() }
        let u = "an unnamed senior official at the Northbrook Water Authority"
        let water = "Northbrook Water Authority"
        let memo = try side.keep("Water memo", "https://nbwater.example/memo-1",
            "A senior official at the Northbrook Water Authority, who asked not to be named, said the report was pulled. Marcus Hale leads the Northbrook Water Authority. Staff will recieve bids.", "2026-01-10")
        let brief = try side.keep("Water brief", "https://courier.example/brief",
            "A senior official at the Northbrook Water Authority said the vote was close.", "2026-01-12")
        let note = try side.keep("Water note", "https://pelican.example/note",
            "A senior official at the Northbrook Water Authority, speaking on condition of anonymity, confirmed the award. Maintainance is seperate.", "2026-01-15")
        func official(_ quote: String) -> Facts.Found {
            Facts.Found(subject: u, subjectKind: "person", relation: "works for", object: water, objectKind: "organization", date: "2026-01", quote: quote,
                        family: "employment", role: "senior official")
        }
        let inMemo = try Facts.store(side, memo, [
            official("A senior official at the Northbrook Water Authority, who asked not to be named, said the report was pulled."),
            Facts.Found(subject: "Marcus Hale", subjectKind: "person", relation: "leads", object: water, objectKind: "organization", date: "",
                        quote: "Marcus Hale leads the Northbrook Water Authority.", family: "governance"),
        ])
        let inBrief = try Facts.store(side, brief, [official("A senior official at the Northbrook Water Authority said the vote was close.")])
        let inNote = try Facts.store(side, note, [official("A senior official at the Northbrook Water Authority, speaking on condition of anonymity, confirmed the award.")])
        let m = try side.factsFrom([memo.id]).first { $0.subjectName == u }
        let n = try side.factsFrom([note.id]).first { $0.subjectName == u }
        let misspelt = try side.misspelt()
        let seperate = try side.sourcesMisspelling("seperate")
        try side.forget(note.id)

        let caseId = try side.saveDraft(
            Draft(title: "Water memo", summary: "An official spoke.", claims: [Claim(text: "The report was pulled.", source: memo.id, quote: "said the report was pulled")],
                  openQuestion: "Who pulled it?"),
            "fixture", [memo])
        try FileManager.default.createDirectory(atPath: root, withIntermediateDirectories: true)
        let one = (root as NSString).appendingPathComponent("one.jpg")
        let two = (root as NSString).appendingPathComponent("two.jpg")
        let other = (root as NSString).appendingPathComponent("other.jpg")
        for file in [one, two, other] { try Data([1, 2, 3]).write(to: URL(fileURLWithPath: file)) }
        for (name, kind, file) in [("Marcus Hale", "person", one), (water, "organization", two), ("Nobody Known", "person", other)] {
            try side.addFigure(caseId, name, kind, "")
            try side.setPicture(caseId, name, file, nil, true)
        }
        let portraits = try side.portraits().map { p in "\((try side.actorById(p.party))?.name ?? "") \(p.sha) \(p.page)" }
            .sorted { Array($0.utf16).lexicographicallyPrecedes(Array($1.utf16)) }
        let sha = "039058c6f2c0cb492c533b0a4d14ef77cc0f78abccced5287d84a1a2011cfb81"
        if let m, let n {
            let fine = try side.fine(m.subject)
            let again = try side.resolve(u, "person", memo.id)
            let left = try side.sourcesMisspelling("seperate")
            ok = inMemo == 2 && inBrief == 0 && inNote == 1 && m.subject != n.subject
                && fine == "person/unnamed" && again == m.subject
                && misspelt[memo.id] == ["recieve"]
                && misspelt[note.id] == ["maintainance", "seperate"]
                && seperate == [note.id] && left.isEmpty
                && portraits == ["Marcus Hale \(sha) ", "\(water) \(sha) "]
        }
    }
    remove(root)
    try check(ok, "Unnamed people stay apart, and misspellings and pictures are read from what the desk keeps")
}

func matched(_ set: Patterns.PatternSet, _ pattern: Patterns.Pattern, _ fixture: JSONValue) throws {
    func str(_ n: JSONValue, _ key: String) -> String { n[key]?.text ?? "" }
    let facts = fixtureFacts(fixture).filter { $0.modality != "not" }
    let caseSources = (fixture["case"]?.array ?? []).compactMap(\.int)
    let board = (fixture["board"]?.array ?? []).compactMap(\.int)
    var titles: [Int64: String] = [:]
    for f in facts { titles[f.source] = "source \(f.source)" }
    var caseOf: [Int64: String] = [:]
    for m in fixture["cases"]?.members ?? [] { if let id = Int64(m.key) { caseOf[id] = m.value.text } }
    let context = Connections.context(facts, caseSources, board, titles, caseOf, nil)
    let fine = fixtureFine(fixture)
    context.fine = { fine[$0] ?? "" }
    for s in fixture["sources"]?.array ?? [] {
        let id = s["id"]?.int ?? 0
        context.sources[id] = Article(id: id, title: str(s, "title"), url: str(s, "url"), body: str(s, "body"), date: str(s, "date"))
    }
    context.portraits = (fixture["pictures"]?.array ?? []).map { p in
        Traces.Portrait(party: p["party"]?.int ?? 0, sha: str(p, "sha256"), page: str(p, "page"))
    }
    let got = try Patterns.run(set, pattern, context)
    let expect = fixture["expect"]?.array ?? []
    try check(got.count == expect.count
              && zip(got, expect).allSatisfy { g, e in
                  g.signature == str(e, "signature") && g.title == str(e, "title") && g.score == e["score"]?.double
              },
              "Pattern " + pattern.id)
}
