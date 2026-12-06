// The records the interface shows. They mirror the C# records in windows/Newsroom (same names
// and fields, lowerCamelCase) so RedStringNews/Core.swift can map NewsroomKit's types onto them.
import Foundation

public struct Article: Hashable, Sendable, Identifiable {
    public var id: Int64, title: String, url: String, body: String, date: String
    /// The feed that stored it (0 = unknown), when it was first stored, and its outbound links (scores.md 1.1).
    public var feed: Int64 = 0, seen = "", links = ""
    public init(id: Int64, title: String, url: String, body: String, date: String, feed: Int64 = 0, seen: String = "", links: String = "") {
        self.id = id; self.title = title; self.url = url; self.body = body; self.date = date
        self.feed = feed; self.seen = seen; self.links = links
    }
    /// "your files" for file: URLs, else the host without "www.".
    public var domain: String {
        if url.lowercased().hasPrefix("file:") { return "your files" }
        return (URL(string: url)?.host ?? "").replacingOccurrences(of: "www.", with: "")
    }
    public static let missingURL = "https://unavailable.invalid/"
}

public struct Claim: Hashable, Sendable {
    public var text: String, source: Int64, quote: String
    public init(text: String, source: Int64, quote: String) { self.text = text; self.source = source; self.quote = quote }
}

public struct Subject: Hashable, Sendable {
    public var name: String, kind: String, role: String
    public init(name: String, kind: String, role: String) { self.name = name; self.kind = kind; self.role = role }
}

public struct Draft: Hashable, Sendable {
    public var title: String, summary: String, claims: [Claim], openQuestion: String, subjects: [Subject]
    public init(title: String, summary: String, claims: [Claim], openQuestion: String, subjects: [Subject] = []) {
        self.title = title; self.summary = summary; self.claims = claims; self.openQuestion = openQuestion; self.subjects = subjects
    }
}

public struct Person: Hashable, Sendable {
    public var name: String, role: String, legal: String
    public init(name: String, role: String, legal: String) { self.name = name; self.role = role; self.legal = legal }
}

public struct Spot: Hashable, Sendable {
    public var x: Double, y: Double
    public init(x: Double, y: Double) { self.x = x; self.y = y }
}

public struct CaseMeta: Hashable, Sendable {
    public var states: [String], people: [Person], layout: [String: Spot]
    public init(states: [String] = [], people: [Person] = [], layout: [String: Spot] = [:]) {
        self.states = states; self.people = people; self.layout = layout
    }
    public func state(_ claim: Int) -> String { claim < states.count ? states[claim] : "unverified" }
    public func verified(_ claims: Int) -> Int { (0..<max(0, claims)).filter { state($0) == "verified" }.count }
    /// States padded to the claim count so one can be set.
    public func withState(_ claim: Int, _ value: String, claims: Int) -> CaseMeta {
        var m = self
        var s = states
        while s.count < claims { s.append("unverified") }
        if claim < s.count { s[claim] = value }
        m.states = s
        return m
    }
}

public struct CaseFile: Hashable, Sendable, Identifiable {
    public var id: Int64, draft: Draft, status: String, notes: String, checks: Int, model: String, date: String, meta: CaseMeta
    public init(id: Int64, draft: Draft, status: String, notes: String, checks: Int, model: String, date: String, meta: CaseMeta) {
        self.id = id; self.draft = draft; self.status = status; self.notes = notes; self.checks = checks
        self.model = model; self.date = date; self.meta = meta
    }
    public var factCheck: Int {
        draft.claims.isEmpty ? 0 : 100 * meta.verified(draft.claims.count) / draft.claims.count
    }
    public var legalClear: Bool { meta.people.allSatisfy { $0.legal == "cleared" } }
    public var checksDone: Int { checks.nonzeroBitCount }
}

public struct Figure: Hashable, Sendable {
    public var id: Int64, caseId: Int64, name: String, kind: String, role: String
    public var file: String, credit: String, license: String, page: String, origin: String, confirmed: Bool
    public init(id: Int64, caseId: Int64, name: String, kind: String, role: String, file: String, credit: String,
                license: String, page: String, origin: String, confirmed: Bool) {
        self.id = id; self.caseId = caseId; self.name = name; self.kind = kind; self.role = role; self.file = file
        self.credit = credit; self.license = license; self.page = page; self.origin = origin; self.confirmed = confirmed
    }
    public var hasPicture: Bool { !file.isEmpty && FileManager.default.fileExists(atPath: file) }
}

public struct Feed: Hashable, Sendable, Identifiable {
    public var id: Int64, url: String, enabled: Bool, status: String
    /// `feed`, `records`, `search`, `watch` or `doc` (sources.md 1.1).
    public var kind: String
    /// The display name; blank means the host.
    public var name: String
    /// The meta JSON read as strings (sources.md 1.2).
    public var meta: [String: String]
    public var added: String
    public var seen: String
    /// Health (scores.md 1.3): failures in a row, since when, the last good refresh, and where it moved.
    public var fails = 0, since = "", ok = "", moved = ""
    public init(id: Int64, url: String, enabled: Bool, status: String, kind: String = "feed", name: String = "",
                meta: [String: String] = [:], added: String = "", seen: String = "",
                fails: Int = 0, since: String = "", ok: String = "", moved: String = "") {
        self.id = id; self.url = url; self.enabled = enabled; self.status = status
        self.kind = kind; self.name = name; self.meta = meta; self.added = added; self.seen = seen
        self.fails = fails; self.since = since; self.ok = ok; self.moved = moved
    }
}

/// A town, region or country from the source atlas (Atlas.Area).
public struct Place: Hashable, Sendable {
    public var name: String, country: String, lat: Double?, lon: Double?, outlets: Int
    public init(name: String, country: String, lat: Double?, lon: Double?, outlets: Int = 0) {
        self.name = name; self.country = country; self.lat = lat; self.lon = lon; self.outlets = outlets
    }
    public var isCountry: Bool { lat == nil }
}

/// A topic of the beat (Atlas.Topics): its key and label.
public struct BeatTopic: Hashable, Sendable, Identifiable {
    public var key: String, label: String
    public var id: String { key }
    public init(key: String, label: String) { self.key = key; self.label = label }
}

/// One proposed row of a lookup (Sources.Candidate, sources.md 5.5), as the screen shows it.
public struct SourceRow: Hashable, Sendable, Identifiable {
    /// Candidate.Uid: the row to check or uncheck.
    public var id: Int
    public var url: String, kind: String, name: String, detail: String, metric: String, tone: String
    public var state: String, checked: Bool, why: String, scope: String
    /// The tooltip: the address, and how much of its headlines repeat another source.
    public var tip: String
    public var place: Place?
    public var order: Int
    /// The part of the mix it counts toward when checked; "" when unchecked (Mix([r])).
    public var part: String
    public init(id: Int, url: String, kind: String, name: String, detail: String, metric: String, tone: String,
                state: String, checked: Bool, why: String, scope: String, tip: String, place: Place?, order: Int, part: String) {
        self.id = id; self.url = url; self.kind = kind; self.name = name; self.detail = detail; self.metric = metric
        self.tone = tone; self.state = state; self.checked = checked; self.why = why; self.scope = scope; self.tip = tip
        self.place = place; self.order = order; self.part = part
    }
}

public struct Run: Hashable, Sendable, Identifiable {
    public var id: Int64, topic: String, model: String, state: String, trace: String, date: String
    public init(id: Int64, topic: String, model: String, state: String, trace: String, date: String) {
        self.id = id; self.topic = topic; self.model = model; self.state = state; self.trace = trace; self.date = date
    }
}

public struct Exhibit: Hashable, Sendable, Identifiable {
    public var id: Int64, source: Int64, file: String, description: String, model: String
    public init(id: Int64, source: Int64, file: String, description: String, model: String) {
        self.id = id; self.source = source; self.file = file; self.description = description; self.model = model
    }
    public var ext: String { (file as NSString).pathExtension.lowercased() }
}

public struct Lead: Hashable, Sendable {
    public var anchor: String, sources: [Article], score: Double
    public init(anchor: String, sources: [Article], score: Double) { self.anchor = anchor; self.sources = sources; self.score = score }
}

// MARK: memory

public struct Hit: Hashable, Sendable {
    public var kind: String, id: Int64, source: Int64, title: String, text: String, date: String, score: Double
    public init(kind: String, id: Int64, source: Int64, title: String, text: String, date: String, score: Double) {
        self.kind = kind; self.id = id; self.source = source; self.title = title; self.text = text; self.date = date; self.score = score
    }
}

public struct Narrow: Hashable, Sendable {
    public var kind: String, year: Int, caseId: Int64, trusted: Bool, confidential: Bool
    public init(kind: String = "", year: Int = 0, caseId: Int64 = 0, trusted: Bool = false, confidential: Bool = true) {
        self.kind = kind; self.year = year; self.caseId = caseId; self.trusted = trusted; self.confidential = confidential
    }
    public var isDefault: Bool { self == Narrow() }
}

public struct Holdings: Hashable, Sendable {
    public var sources: Int, passages: Int, embedded: Int, facts: Int, actors: Int
    public init(sources: Int = 0, passages: Int = 0, embedded: Int = 0, facts: Int = 0, actors: Int = 0) {
        self.sources = sources; self.passages = passages; self.embedded = embedded; self.facts = facts; self.actors = actors
    }
}

public struct Collection: Hashable, Sendable, Identifiable {
    public var id: Int64, name: String, count: Int, created: String
    public init(id: Int64, name: String, count: Int, created: String) { self.id = id; self.name = name; self.count = count; self.created = created }
}

public struct Kept: Hashable, Sendable, Identifiable {
    public var id: Int64, collection: Int64, kind: String, ref: Int64, note: String, position: Int
    public init(id: Int64, collection: Int64, kind: String, ref: Int64, note: String, position: Int) {
        self.id = id; self.collection = collection; self.kind = kind; self.ref = ref; self.note = note; self.position = position
    }
}

public struct Watch: Hashable, Sendable, Identifiable {
    public var id: Int64, query: String, seen: Int64, created: String, fresh: Int
    public init(id: Int64, query: String, seen: Int64, created: String, fresh: Int = 0) {
        self.id = id; self.query = query; self.seen = seen; self.created = created; self.fresh = fresh
    }
}

public struct Snapshot: Hashable, Sendable, Identifiable {
    public var id: Int64, article: Int64, taken: String, sha256: String, file: String, archive: String
    public init(id: Int64, article: Int64, taken: String, sha256: String, file: String, archive: String) {
        self.id = id; self.article = article; self.taken = taken; self.sha256 = sha256; self.file = file; self.archive = archive
    }
}

public struct PartyRow: Hashable, Sendable, Identifiable {
    public var id: Int64, name: String, kind: String, facts: Int, sources: Int
    public init(id: Int64, name: String, kind: String, facts: Int, sources: Int) {
        self.id = id; self.name = name; self.kind = kind; self.facts = facts; self.sources = sources
    }
}

public struct Fact: Hashable, Sendable, Identifiable {
    public var id: Int64, subject: Int64, subjectName: String, subjectKind: String, relation: String
    public var object: Int64, objectName: String, objectKind: String, value: String, date: String
    public var source: Int64, quote: String, status: String, origin: String
    /// How sure the source is (stated, alleged, disputed, planned, reported, not), and the relation's phrase.
    public var modality: String, said: String
    public init(id: Int64, subject: Int64, subjectName: String, subjectKind: String, relation: String, object: Int64,
                objectName: String, objectKind: String, value: String, date: String, source: Int64, quote: String,
                status: String, origin: String, modality: String = "stated", said: String = "") {
        self.modality = modality; self.said = said
        self.id = id; self.subject = subject; self.subjectName = subjectName; self.subjectKind = subjectKind
        self.relation = relation; self.object = object; self.objectName = objectName; self.objectKind = objectKind
        self.value = value; self.date = date; self.source = source; self.quote = quote; self.status = status; self.origin = origin
    }
    public var target: String { object > 0 ? objectName : value }
    /// "{subject} {phrase} {target}" + " ({date})" + " [{modality}]" unless stated.
    public var sentence: String {
        let s = "\(subjectName) \(said.isEmpty ? Fact.phrase(relation) : said) \(target)".trimmingCharacters(in: .whitespaces)
        return s + (date.isEmpty ? "" : " (\(date))")
            + (modality.isEmpty || modality == "stated" ? "" : modality == "not" ? " [did not happen]" : " [\(modality)]")
    }
    public static func phrase(_ relation: String) -> String {
        Strings.shared.raw("relation." + relation) ?? relation.replacingOccurrences(of: "_", with: " ")
    }
    public static let relations = [
        "works_for", "leads", "member_of", "appointed", "owns", "founded", "related_to", "associate_of", "paid",
        "funded", "donated_to", "lobbied", "contracted_with", "approved", "decided", "regulates", "investigated",
        "sued", "charged", "warned", "knew_of", "denied", "said", "met_with", "communicated_with", "located_in",
        "part_of", "affected", "caused", "other",
    ]
    public static let objectKinds = ["person", "organization", "place", "thing", "event", "amount", "text"]
    public static let subjectKinds = ["person", "organization", "place", "thing", "event"]
}

public struct Link: Hashable, Sendable, Identifiable {
    public var id: Int64, caseId: Int64, kind: String, signature: String, title: String, detail: String
    public var facts: [Int64], score: Double, status: String, created: String
    /// The pattern that made it, how much it would matter (0–1) and how well the evidence holds it up (0–1).
    public var pattern: String, strength: Double, confidence: Double
    /// The lines for and against it (`{breaker id}<TAB>{text}`), joined by newlines; an editor's dismissal reason key.
    public var support: String, against: String, reason: String
    public init(id: Int64, caseId: Int64, kind: String, signature: String, title: String, detail: String,
                facts: [Int64], score: Double, status: String, created: String, pattern: String = "", strength: Double = 0,
                confidence: Double = 0, support: String = "", against: String = "", reason: String = "") {
        self.id = id; self.caseId = caseId; self.kind = kind; self.signature = signature; self.title = title
        self.detail = detail; self.facts = facts; self.score = score; self.status = status; self.created = created
        self.pattern = pattern; self.strength = strength; self.confidence = confidence
        self.support = support; self.against = against; self.reason = reason
    }
}

/// What an editor asks the connections list to show (board.md §2; NewsroomKit's LinkFilter).
public struct LinkFilter: Hashable, Sendable {
    public var layer = "", pattern = "", party: Int64 = 0, from = 0, to = 0, confidence = 0.0, weak = false, dismissed = false
    public init() {}
}

/// A layer strings are drawn in (design/layers.json): its string colour as '#RRGGBB' and its label palette token.
public struct LinkLayer: Hashable, Sendable {
    public var id: String, name: String, string: String, text: String
    public init(id: String, name: String, string: String, text: String) { self.id = id; self.name = name; self.string = string; self.text = text }
    /// The string colour at an alpha (0–255).
    public func color(_ alpha: Double = 255) -> RGBA { (RGBA(hex: string) ?? RGBA(r: 1, g: 0, b: 1)).opacity(alpha / 255) }
}

/// A step that would settle a link (stories.md §5).
public struct SettleStep: Hashable, Sendable {
    public var link: Int64, question: String, tool: String, argument: String
    public init(link: Int64, question: String, tool: String, argument: String) {
        self.link = link; self.question = question; self.tool = tool; self.argument = argument
    }
}

/// A case's links as the Connections tab shows them: all of them, those the filter keeps, their
/// facts by id, and per link its layer and the steps that would settle it.
public struct LinkBoard: Sendable {
    public var all: [Link], shown: [Link], facts: [Int64: Fact], layers: [Int64: LinkLayer], settle: [Int64: [SettleStep]]
    public init(all: [Link] = [], shown: [Link] = [], facts: [Int64: Fact] = [:], layers: [Int64: LinkLayer] = [:],
                settle: [Int64: [SettleStep]] = [:]) {
        self.all = all; self.shown = shown; self.facts = facts; self.layers = layers; self.settle = settle
    }
    /// A link's facts that were found, in its order.
    public func facts(of link: Link) -> [Fact] { link.facts.compactMap { facts[$0] } }
}

/// One of the nearest chains of facts between two parties, and what kept it off the list (board.md §3).
public struct WhyPath: Hashable, Sendable {
    public var facts: [Int64], confidence: Double, lines: [String]
    public init(facts: [Int64], confidence: Double, lines: [String]) { self.facts = facts; self.confidence = confidence; self.lines = lines }
}

/// A connection drawn on the board between two subjects (board.md §1): its layer's colour, its
/// width by confidence, and whether an editor accepted it (solid) or not (dashed).
public struct BoardLead: Hashable, Sendable {
    public var a: String, b: String, title: String, color: RGBA, width: Double, accepted: Bool
    public init(a: String, b: String, title: String, color: RGBA, width: Double, accepted: Bool) {
        self.a = a; self.b = b; self.title = title; self.color = color; self.width = width; self.accepted = accepted
    }
}

/// A hypothesis (stories.md): connections that share parties, told as one account and argued both ways.
public struct Hypothesis: Sendable, Identifiable {
    public struct Member: Hashable, Sendable {
        public var party: Int64, name: String, kind: String, links: Int
        public init(party: Int64, name: String, kind: String, links: Int) { self.party = party; self.name = name; self.kind = kind; self.links = links }
    }
    public struct Row: Hashable, Sendable {
        public var fact: Int64, guilty: String, innocent: String, rival: String
        public init(fact: Int64, guilty: String, innocent: String, rival: String) {
            self.fact = fact; self.guilty = guilty; self.innocent = innocent; self.rival = rival
        }
    }
    public var key: String, account: String, score: Double
    /// The score as `0.000` in the invariant culture.
    public var scoreText: String
    public var cast: [Member], links: Int, timeline: [Fact]
    public var money: [Int64], motive: [Int64], means: [Int64], opportunity: [Int64]
    public var innocent: [String], rival: [String], matrix: [Row], settle: [SettleStep]
    /// Stories.Brief with the titles of its sources.
    public var brief: String
    public var watched: Bool, doubted: Bool
    public var id: String { key }
    public init(key: String, account: String, score: Double, scoreText: String, cast: [Member], links: Int, timeline: [Fact],
                money: [Int64], motive: [Int64], means: [Int64], opportunity: [Int64], innocent: [String], rival: [String],
                matrix: [Row], settle: [SettleStep], brief: String, watched: Bool, doubted: Bool) {
        self.key = key; self.account = account; self.score = score; self.scoreText = scoreText; self.cast = cast; self.links = links
        self.timeline = timeline; self.money = money; self.motive = motive; self.means = means; self.opportunity = opportunity
        self.innocent = innocent; self.rival = rival; self.matrix = matrix; self.settle = settle; self.brief = brief
        self.watched = watched; self.doubted = doubted
    }
}

/// A domain pack as the Packs tab lists it (packs.md).
public struct PackInfo: Hashable, Sendable, Identifiable {
    public var id: String, name: String, version: String, author: String, about: String
    public var patterns: Int, breakers: Int, lenses: Int, domains: Int
    /// Comes with the app (cannot be removed).
    public var builtin: Bool
    public init(id: String, name: String, version: String, author: String, about: String, patterns: Int, breakers: Int, lenses: Int,
                domains: Int, builtin: Bool) {
        self.id = id; self.name = name; self.version = version; self.author = author; self.about = about
        self.patterns = patterns; self.breakers = breakers; self.lenses = lenses; self.domains = domains; self.builtin = builtin
    }
}

/// A pattern the newsroom named or learned: its id and why it matters.
public struct LearnedShape: Hashable, Sendable {
    public var id: String, why: String
    public init(id: String, why: String) { self.id = id; self.why = why }
}

/// A scheme harvested from the record of enforcement (harvest.md): its first template's name and
/// summary, how many cases have it and its red flags.
public struct SchemeInfo: Hashable, Sendable, Identifiable {
    public var id: String, name: String, summary: String, count: Int, flags: [String]
    public init(id: String, name: String, summary: String, count: Int, flags: [String]) {
        self.id = id; self.name = name; self.summary = summary; self.count = count; self.flags = flags
    }
}

public struct FollowUp: Hashable, Sendable, Identifiable {
    public var id: Int64, caseId: Int64, link: Int64, question: String, tool: String, argument: String, status: String, result: String
    public init(id: Int64, caseId: Int64, link: Int64, question: String, tool: String, argument: String, status: String, result: String) {
        self.id = id; self.caseId = caseId; self.link = link; self.question = question; self.tool = tool
        self.argument = argument; self.status = status; self.result = result
    }
    public var isOpen: Bool { status != "done" }
}

public struct Brought: Hashable, Sendable {
    public var path: String, source: Int64, note: String, added: Bool
    public init(path: String, source: Int64, note: String, added: Bool) { self.path = path; self.source = source; self.note = note; self.added = added }
}

public struct BackupContents: Hashable, Sendable {
    public var created: String, machine: String, files: Int, bytes: Int64, sources: Int, facts: Int, cases: Int
    public init(created: String, machine: String, files: Int, bytes: Int64, sources: Int, facts: Int, cases: Int) {
        self.created = created; self.machine = machine; self.files = files; self.bytes = bytes
        self.sources = sources; self.facts = facts; self.cases = cases
    }
}

/// An item chosen on the Search tab: (kind, id).
public struct Chosen: Hashable, Sendable {
    public var kind: String, id: Int64
    public init(kind: String, id: Int64) { self.kind = kind; self.id = id }
}

public struct ExportOptions: Hashable, Sendable {
    public var sourceText: Bool, trustedOnly: Bool, confidential: Bool
    public init(sourceText: Bool = true, trustedOnly: Bool = false, confidential: Bool = false) {
        self.sourceText = sourceText; self.trustedOnly = trustedOnly; self.confidential = confidential
    }
}

/// What an export would hold, for the counts line.
public struct ExportCounts: Hashable, Sendable {
    public var facts: Int, sources: Int, parties: Int, leftOut: Int
    public init(facts: Int = 0, sources: Int = 0, parties: Int = 0, leftOut: Int = 0) {
        self.facts = facts; self.sources = sources; self.parties = parties; self.leftOut = leftOut
    }
    public var isEmpty: Bool { facts == 0 && sources == 0 && parties == 0 }
}

public enum ExportFormat: String, CaseIterable, Sendable {
    case pack, dossier, facts, timeline, citations, json, graph
    public var name: String { str("export.format.\(rawValue).name") }
    public var what: String { str("export.format.\(rawValue).what") }
    public var ext: String {
        switch self {
        case .pack: return ".zip"
        case .dossier, .citations: return ".md"
        case .facts, .timeline: return ".csv"
        case .json: return ".json"
        case .graph: return ".graphml"
        }
    }
}

public struct Picture: Hashable, Sendable {
    public var title: String, url: String, thumb: String, page: String, credit: String, license: String, origin: String
    public init(title: String, url: String, thumb: String, page: String, credit: String, license: String, origin: String) {
        self.title = title; self.url = url; self.thumb = thumb; self.page = page; self.credit = credit; self.license = license; self.origin = origin
    }
}

// MARK: models

public enum EngineState: Sendable { case stopped, loading, ready }

/// Advisor.Setup (models.md 6.9): the settings recommended for a model on this Mac.
public struct RecommendedSetup: Hashable, Sendable {
    public var context: Int, gpuLayers: Int?, pictures: Bool
    public init(context: Int, gpuLayers: Int?, pictures: Bool) { self.context = context; self.gpuLayers = gpuLayers; self.pictures = pictures }
}

public struct LocalModel: Hashable, Sendable, Identifiable {
    public var path: String, title: String, publisher: String, origin: String, architecture: String
    public var sizeLabel: String, quant: String, bytes: Int64, maxContext: Int64, chatTemplate: Bool
    public var embedding: Bool, readable: Bool, projector: Bool, managed: Bool, kvBytesPerToken: Double
    /// A speech model for audio.cpp (models.md 2.7), its audio.cpp family, and the path of the place it was found in
    /// ("" for files chosen one by one).
    public var speech: Bool, family: String, place: String
    public var id: String { path }
    public init(path: String, title: String, publisher: String, origin: String, architecture: String, sizeLabel: String,
                quant: String, bytes: Int64, maxContext: Int64, chatTemplate: Bool, embedding: Bool, readable: Bool,
                projector: Bool, managed: Bool, kvBytesPerToken: Double = 0, speech: Bool = false, family: String = "", place: String = "") {
        self.path = path; self.title = title; self.publisher = publisher; self.origin = origin
        self.architecture = architecture; self.sizeLabel = sizeLabel; self.quant = quant; self.bytes = bytes
        self.maxContext = maxContext; self.chatTemplate = chatTemplate; self.embedding = embedding
        self.readable = readable; self.projector = projector; self.managed = managed; self.kvBytesPerToken = kvBytesPerToken
        self.speech = speech; self.family = family; self.place = place
    }
}

public struct Gpu: Hashable, Sendable {
    public var name: String, memory: Int64, integrated: Bool
    public init(name: String, memory: Int64, integrated: Bool) { self.name = name; self.memory = memory; self.integrated = integrated }
}

/// What the model runtime can use on this Mac.
public struct MachineInfo: Hashable, Sendable {
    public var backend: String, gpus: [Gpu], ram: Int64, sharedMemory: Bool, runtimeBuild: String
    public var runtimeInstalled: Bool, runtimeDownloadMB: Int
    public init(backend: String = "cpu", gpus: [Gpu] = [], ram: Int64 = 0, sharedMemory: Bool = false, runtimeBuild: String = "",
                runtimeInstalled: Bool = true, runtimeDownloadMB: Int = 0) {
        self.backend = backend; self.gpus = gpus; self.ram = ram; self.sharedMemory = sharedMemory
        self.runtimeBuild = runtimeBuild; self.runtimeInstalled = runtimeInstalled; self.runtimeDownloadMB = runtimeDownloadMB
    }
    public var gpuMemory: Int64 { gpus.map(\.memory).max() ?? 0 }
    public var gpuBackend: Bool { backend != "cpu" }
}

public struct HardwareTile: Hashable, Sendable {
    public var kind: String, name: String, details: String, runsModels: Bool, meters: [String]
    public init(kind: String, name: String, details: String, runsModels: Bool, meters: [String]) {
        self.kind = kind; self.name = name; self.details = details; self.runsModels = runsModels; self.meters = meters
    }
}

/// One sensor reading: per tile, per meter (value text, fraction 0…1 or nil), plus an extra line.
public struct MeterReading: Hashable, Sendable {
    public var text: String, fraction: Double?
    public init(text: String, fraction: Double?) { self.text = text; self.fraction = fraction }
}

public struct HubRepo: Hashable, Sendable, Identifiable {
    public var id: String, downloads: Int64, likes: Int64, updated: String, task: String
    public init(id: String, downloads: Int64, likes: Int64, updated: String, task: String) {
        self.id = id; self.downloads = downloads; self.likes = likes; self.updated = updated; self.task = task
    }
    public var owner: String { id.split(separator: "/").first.map(String.init) ?? "" }
    public var name: String { id.split(separator: "/").dropFirst().joined(separator: "/") }
}

public struct Weight: Hashable, Sendable {
    public var name: String, quant: String, bytes: Int64, parts: Int
    public init(name: String, quant: String, bytes: Int64, parts: Int) { self.name = name; self.quant = quant; self.bytes = bytes; self.parts = parts }
}

public struct HubFiles: Hashable, Sendable {
    public var weights: [Weight], projectors: [Weight]
    public init(weights: [Weight] = [], projectors: [Weight] = []) { self.weights = weights; self.projectors = projectors }
}

public struct TrialResult: Hashable, Sendable {
    public var model: String, found: Int, total: Int, invented: Int, facts: Int, exactQuotes: Int, seconds: Double, when: String
    public init(model: String, found: Int, total: Int, invented: Int, facts: Int, exactQuotes: Int, seconds: Double, when: String) {
        self.model = model; self.found = found; self.total = total; self.invented = invented; self.facts = facts
        self.exactQuotes = exactQuotes; self.seconds = seconds; self.when = when
    }
    /// Trial.Result.ExactPercent: `Math.Round(100.0 * ExactQuotes / Facts)` (half to even), 0 without facts.
    public var exactPercent: Int {
        facts == 0 ? 0 : Int((100.0 * Double(exactQuotes) / Double(facts)).rounded(.toNearestOrEven))
    }
}

/// One Recommended-tab tier pick.
public struct TierPick: Hashable, Sendable {
    public var key: String, family: String, quant: String, estimate: Int64
    public var repo: String, file: String, publisher: String, bytes: Int64, resolved: Bool, installedPath: String
    /// The family's search term (Advisor.Family.Search), used by "Find it on Discover".
    public var search: String
    public init(key: String, family: String, quant: String, estimate: Int64, repo: String = "", file: String = "",
                publisher: String = "", bytes: Int64 = 0, resolved: Bool = false, installedPath: String = "", search: String = "") {
        self.key = key; self.family = family; self.quant = quant; self.estimate = estimate; self.repo = repo
        self.file = file; self.publisher = publisher; self.bytes = bytes; self.resolved = resolved; self.installedPath = installedPath
        self.search = search
    }
}
