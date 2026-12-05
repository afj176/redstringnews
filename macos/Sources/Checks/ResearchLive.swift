// Live modes of the check runner that use the research and investigator code (shared/spec/
// checks.md section 4: `--pictures`, `--records`, `--open`, `--research`, `--online`, `--model`,
// `--followup-case`), with Windows' arguments and output lines (windows/Checks/Program.cs).
import Foundation
import NewsroomKit

/// The live flags handled here.
let researchFlags: Set<String> = ["--pictures", "--records", "--open", "--research", "--online", "--model", "--followup-case"]

/// The value `offset` places after a flag (`args[Array.IndexOf(args, name) + offset]`).
func argument(_ name: String, _ offset: Int) throws -> String {
    let args = CommandLine.arguments
    guard let at = args.firstIndex(of: name), at + offset < args.count else {
        throw NewsroomError.argument("Index was outside the bounds of the array.")
    }
    return args[at + offset]
}

func argument(_ name: String, fallback: String) -> String {
    asked(name) ? ((try? argument(name)) ?? fallback) : fallback
}

/// The problems `Research.pictures` reports, collected from any thread.
final class Problems: @unchecked Sendable {
    private let lock = NSLock()
    private var items: [String] = []
    func add(_ line: String) { lock.lock(); items.append(line); lock.unlock() }
    var all: [String] { lock.lock(); defer { lock.unlock() }; return items }
}

func yesNo(_ b: Bool) -> String { b ? "True" : "False" }

@MainActor enum ResearchLive {
    /// `--pictures <subject> <kind> <context> [--rest-wikidata]`.
    static func pictures(_ root: String) async throws {
        let who = try argument("--pictures", 1)
        let kind = try argument("--pictures", 2)
        if asked("--rest-wikidata") { Research.rest("www.wikidata.org", 5 * 60) }
        let problems = Problems()
        let context = try argument("--pictures", 3)
        for p in try await Research.pictures(who, kind, context, problem: { problems.add($0) }) {
            say("\(p.origin) | \(p.title) | \(p.license) | ranked \(yesNo(!Research.ranked([p], kind, who, context).isEmpty))")
        }
        say("problems: " + problems.all.joined(separator: " / "))
        if asked("--rest-wikidata") { return }
        let e = try await Research.profile(who)
        say("entity \(e?.id ?? "") \(e?.label ?? "") | \(e?.description ?? "") | image \(e?.image ?? "")")
        for p in try await Research.pictures(who, kind, context) {
            say("\(p.origin) | \(p.title) | \(p.license) | \(p.credit) | \(p.thumb)")
            do { say("  saved " + (try await Research.download(p, root))) } catch { say("  download failed: " + errorMessage(error)) }
        }
    }

    /// `--records`: one line per public-records tool.
    static func records(_ root: String) async {
        func show(_ name: String, _ run: () async throws -> [Finding]) async {
            do {
                let found = try await run()
                let first = found.first
                let line = first.map { f in DotnetText.length(f.body) > 0 ? DotnetText.split(f.body, "\n").prefix(2).joined(separator: " / ") : f.summary } ?? ""
                let facts = found.reduce(0) { $0 + ($1.facts?.count ?? 0) }
                say("\(name): \(found.count) findings, \(facts) facts | \(first?.title ?? "") | \(first?.url ?? "") | \(line)")
            } catch {
                say("\(name): FAILED \(errorMessage(error))")
            }
        }
        await show("courts") { try await Research.govInfo("Flint water lead", true, "") }
        await show("government") { try await Research.govInfo("Flint water crisis", false, "") }
        await show("spending") { try await Research.spending("Veolia") }
        await show("donations") { try await Research.donations("Veolia", "") }
        await show("lobbying") { try await Research.lobbying("Veolia") }
        await show("companies") { try await Research.companies("Veolia Environnement") }
        await show("filings") { try await Research.filings("Flint water") }
        await show("offshore") { try await Research.offshore("Mossack Fonseca") }
        await show("sanctions") { try await Research.sanctions("Viktor Bout", root) }
        await show("nonprofits") { try await Research.nonprofits("Flint Community Schools") }
        await show("rules") { try await Research.rules("lead service lines", "") }
        await show("documents") { try await Research.documents("Flint water") }
        await show("history") { try await Research.history("Flint river") }
        await show("papers") { try await Research.papers("Flint lead water children") }
        await show("ties") { try await Research.ties("Rick Snyder", "Michigan governor Flint water") }
    }

    /// `--open <url>`.
    static func open() async throws {
        let page = try await Research.open(try argument("--open", 1))
        say("\(page.title) | \(page.url) | \(DotnetText.length(page.body)) chars | \(DotnetText.prefix(page.body, 300))")
    }

    /// `--research`: probes of the live sources; a failure prints `FAIL <name>: <message>`, sets
    /// exit status 1 and the run goes on.
    static func research(_ root: String, _ check: (Bool, String) throws -> Void) async {
        func attempt(_ name: String, _ probe: () async throws -> Bool) async {
            do {
                try check(try await probe(), name)
            } catch let failed as CheckFailed {
                say("FAIL \(name): \(failed.name)")
                status = 1
            } catch {
                say("FAIL \(name): \(errorMessage(error))")
                status = 1
            }
        }
        await attempt("Web search") { try await Research.web("ProPublica nursing home inspections", "").count > 3 }
        await attempt("Worldwide news") { try await Research.news("climate").count > 0 }
        await attempt("Open a page") { DotnetText.length(try await Research.open("https://www.propublica.org/about").body) > 200 }
        await attempt("Wikipedia") { (try await Research.wikipedia("Flint water crisis")).map { DotnetText.containsOrdinal($0.body, "Flint") } == true }
        await attempt("Wikidata profile") {
            let e = try await Research.profile("Rick Snyder")
            say("  " + (e.map { DotnetText.replace($0.facts, "\n", "\n  ") } ?? ""))
            return e.map { DotnetText.containsOrdinal($0.facts, "Governor of Michigan") } == true
        }
        await attempt("Domain record") { DotnetText.containsOrdinal(try await Research.domain("propublica.org").body, "Registration") }
        await attempt("Archive history") { DotnetText.containsOrdinal(try await Research.archive("propublica.org"), "First capture") }
        await attempt("Place lookup") { DotnetText.containsOrdinal(try await Research.place("Flint, Michigan"), "43.") }
        await attempt("Pictures of a place") {
            let found = try await Research.pictures("Golden Gate Bridge", "place", "bridge in San Francisco")
            let best = Research.best(found, "place", "Golden Gate Bridge", "bridge in San Francisco")
            say("  \(found.count) found · best \(best?.title ?? "") · \(best?.license ?? "") · \(best?.credit ?? "") · \(best?.origin ?? "")")
            guard let best else { return false }
            let file = try await Research.download(best, root)
            let size = (try FileManager.default.attributesOfItem(atPath: file)[.size] as? NSNumber)?.int64Value ?? 0
            return size > 10_000
        }
        await attempt("Portrait needs a matching description") {
            let story = "Michigan governor and politician during the Flint water crisis"
            let right = Research.best(try await Research.pictures("Rick Snyder", "person", story), "person", "Rick Snyder", story)
            let wrong = Research.best(try await Research.pictures("Rick Snyder", "person", "a bakery owner in Lyon"), "person", "Rick Snyder", "a bakery owner in Lyon")
            say("  \(right?.title ?? "") · \(right?.origin ?? "")")
            return right != nil && wrong == nil
        }
        await attempt("Local addresses refused") {
            do {
                _ = try await Research.open("http://127.0.0.1:8080/")
                return false
            } catch let e as NewsroomError {
                if case .http = e { return true }
                throw e
            }
        }
    }

    /// `--online`: the Hub and the live wire.
    static func online(_ desk: Desk, _ check: (Bool, String) throws -> Void) async throws {
        let hits = try await Models.search("unsloth")
        try check(!hits.isEmpty, "Live Hub search")
        let files = try await Models.files("bartowski/Qwen2.5-1.5B-Instruct-GGUF")
        try check(!files.weights.isEmpty, "Revision, hash and weight sizes")
        try check(try await Wire.refresh(desk, progress: { say($0) }) > 0, "Live wire intake")
    }

    /// `--model <file.gguf> [--runtime-root dir] [--desk dir] [--brief text] [--trace] [--follow]`:
    /// one investigation with a real model, then its case, subjects, links and follow-ups.
    static func model(_ desk: Desk, _ root: String, _ check: (Bool, String) throws -> Void) async throws {
        let path = try argument("--model", 1)
        let models = Models(argument("--runtime-root", fallback: root))
        defer { models.dispose() }
        let other = asked("--desk") ? try Desk(argument("--desk", fallback: root)) : nil
        defer { other?.close() }
        let target = other ?? desk
        let generated: Int64
        do {
            defer {
                if asked("--trace"), let run = try? target.runs().first { say(run.trace) }
            }
            generated = try await Investigator(target, models).investigate(argument("--brief", fallback: "Rivergate bridge inspection"), path,
                                                                            progress: { say("  > " + $0) })
        }
        let matching = try target.cases().filter { $0.id == generated }
        guard matching.count == 1 else { throw NewsroomError.invalidOperation("Sequence contains no matching element") }
        let made = matching[0]
        say("\n# \(made.draft.title)\n\(made.draft.summary)")
        let articles = try target.articles()
        for claim in made.draft.claims {
            guard let cited = articles.first(where: { $0.id == claim.source }) else { throw NewsroomError.invalidOperation("Sequence contains no matching element") }
            say("- \(claim.text)\n    “\(claim.quote)” — \(cited.domain)")
        }
        say("Open question: " + made.draft.openQuestion)
        for f in try target.figures(generated) {
            let picture = f.hasPicture ? (f.file as NSString).lastPathComponent + " · " + f.credit + " · " + f.license + " · " + f.origin : "none"
            say("subject \(f.kind) \(f.name) (\(f.role)) · picture \(picture)")
        }
        say("people " + made.meta.people.map(\.name).joined(separator: ", "))
        func connections() throws {
            let h = try target.holdings()
            say("\nmemory: \(h.sources) sources, \(h.passages) passages, \(h.embedded) embedded, \(h.facts) facts, \(h.actors) parties")
            say("case facts: \(try target.factsFrom(try target.caseSources(generated)).count)")
            for l in try target.links(generated) {
                say("link \(l.kind) \(String(format: "%.2f", l.score)) \(l.title)\n    \(DotnetText.replace(l.detail, "\n", "\n    "))")
            }
            for f in try target.followUps(generated) {
                say("follow-up [\(f.status)] \(f.tool)(\(f.argument)) — \(f.question)")
            }
        }
        try connections()
        if asked("--follow") {
            let more = try await Investigator(target, models).followUp(generated, path, log: { say("  > " + $0) })
            say("\nfollow-ups found \(more) new links")
            try connections()
        }
        try check(!made.draft.claims.isEmpty, "Live model, tool loop and citation validation")
    }

    /// `--followup-case <id> --followup-model <file> --runtime-root <dir> --desk <dir>`.
    static func followUpCase() async throws {
        let models = Models(try argument("--runtime-root"))
        defer { models.dispose() }
        let target = try Desk(try argument("--desk"))
        defer { target.close() }
        let text = try argument("--followup-case")
        guard let caseNo = Int64(text) else { throw NewsroomError.invalidData("The input string '\(text)' was not in a correct format.") }
        let more = try await Investigator(target, models).followUp(caseNo, try argument("--followup-model"), log: { say("  > " + $0) })
        for f in try target.followUps(caseNo) {
            say("[\(f.status)] \(f.tool)(\(f.argument)) => \(DotnetText.split(f.result, "\n")[0])")
        }
        say("\(more) new links · \(try target.holdings())")
    }
}
