// windows/Newsroom/Atlas.cs: the source atlas that ships with the app (shared/atlas, sources.md §3):
// news outlets from Wikidata with their websites, places and languages, kept on this computer so a
// beat can be turned into a wire without telling anyone what the beat is.
import Foundation

/// A news outlet in the atlas (sources.md 3.1).
public struct Outlet: Sendable, Equatable {
    public var id: String
    public var name: String
    public var site: String
    public var lat: Double?
    public var lon: Double?
    public var place: String
    public var country: String
    public var languages: [String]
    public var kind: String
    public var owner: String
    public var links: Int
    public var located: String
    public var feed: String

    public init(id: String, name: String, site: String, lat: Double?, lon: Double?, place: String, country: String,
                languages: [String], kind: String, owner: String, links: Int, located: String = "", feed: String = "") {
        self.id = id; self.name = name; self.site = site; self.lat = lat; self.lon = lon; self.place = place
        self.country = country; self.languages = languages; self.kind = kind; self.owner = owner; self.links = links
        self.located = located; self.feed = feed
    }

    /// Whether it can be someone's local or regional news: not a wire service or a TV channel, and a
    /// site that is only headquartered in a place is not that place's news.
    public var covers: Bool {
        kind != "wire" && kind != "channel" && !((kind == "online" || kind == "magazine") && located == "headquarters")
    }

    /// The number of the Wikidata id (`Q1234` → 1234), 0 when it has none.
    public var number: Int64 {
        let u = Array(id.utf16)
        guard u.count > 1 else { return 0 }
        return Int64(DotnetText.string(u[1...])) ?? 0
    }
}

/// A place a beat can cover: a town from the atlas, or a whole country (no coordinates).
public struct Area: Sendable, Equatable, Hashable {
    public var name: String
    public var country: String
    public var lat: Double?
    public var lon: Double?
    public var outlets: Int

    public init(_ name: String, _ country: String, _ lat: Double?, _ lon: Double?, _ outlets: Int = 0) {
        self.name = name; self.country = country; self.lat = lat; self.lon = lon; self.outlets = outlets
    }

    public var isCountry: Bool { lat == nil }
}

/// An outlet proposed for a beat, with the scope it was picked for (sources.md 3.4).
public struct Pick: Sendable, Equatable {
    public var outlet: Outlet
    public var scope: String
    public var distance: Double?
}

/// A topic a beat can follow (shared/atlas/topics.json).
public struct Topic: Sendable, Equatable {
    public var key: String
    public var label: String
    public var terms: [String]
    public var watch: String
    public var federal: [String]
    public var courts: Bool
    public var govuk: String
}

public enum Atlas {
    struct Data: Sendable {
        var outlets: [Outlet]
        var countries: Countries
    }

    /// ISO alpha-2 → English name, in file order (a .NET `Dictionary` keeps insertion order).
    public struct Countries: Sendable {
        public private(set) var order: [String] = []
        var names: [Units: String] = [:]

        public init() {}

        /// `TryAdd`: the first name for a code wins.
        mutating func add(_ iso: String, _ name: String) {
            if names[Units(iso)] == nil {
                names[Units(iso)] = name
                order.append(iso)
            }
        }

        public subscript(_ iso: String) -> String? { names[Units(iso)] }
        public var count: Int { order.count }
    }

    static let data: Data = {
        let outlets = (try? Shared.text("atlas/outlets.tsv")) ?? ""
        let countries = (try? Shared.text("atlas/countries.tsv")) ?? ""
        let (o, c) = read(outlets, countries)
        return Data(outlets: o, countries: c)
    }()
    static let topicList: [Topic] = (try? readTopics(Shared.text("atlas/topics.json"))) ?? []
    static let placeList: [Area] = makePlaces(outlets, countries)

    public static var outlets: [Outlet] { data.outlets }
    public static var countries: Countries { data.countries }
    public static var topics: [Topic] { topicList }
    public static var places: [Area] { placeList }

    /// Lines of a text split at `\n` with a trailing `\r` removed, then fields split at tabs (empty
    /// fields kept), as `Split('\n')` / `TrimEnd('\r')` / `Split('\t')`.
    static func rows(_ text: String) -> [[String]] {
        var out: [[String]] = []
        let bytes = Array(text.utf8)
        var start = 0
        func line(_ a: Int, _ b: Int) {
            var end = b
            while end > a && bytes[end - 1] == 0x0D { end -= 1 }
            var fields: [String] = []
            var f = a
            for i in a..<end where bytes[i] == 0x09 {
                fields.append(String(decoding: bytes[f..<i], as: UTF8.self))
                f = i + 1
            }
            fields.append(String(decoding: bytes[f..<end], as: UTF8.self))
            out.append(fields)
        }
        for i in 0..<bytes.count where bytes[i] == 0x0A {
            line(start, i)
            start = i + 1
        }
        line(start, bytes.count)
        return out
    }

    /// `double.TryParse(s, NumberStyles.Float, InvariantCulture)`.
    static func number(_ s: String) -> Double? {
        let t = DotnetText.trim(s)
        guard !t.isEmpty, t.unicodeScalars.allSatisfy({ "0123456789+-.eE".unicodeScalars.contains($0) }) else { return nil }
        return Double(t)
    }

    public static func read(_ outlets: String, _ countries: String) -> ([Outlet], Countries) {
        var list: [Outlet] = []
        for f in rows(outlets).dropFirst() {
            if f.count < 11 { continue }
            let lat = number(f[3])
            let lon = number(f[4])
            let both = lat != nil && lon != nil
            let t = DotnetText.trim(f[10])
            list.append(Outlet(
                id: f[0], name: f[1], site: f[2],
                lat: both ? lat : nil, lon: both ? lon : nil,
                place: f[5], country: f[6],
                languages: f[7].isEmpty ? [] : DotnetText.split(f[7], ","),
                kind: f[8], owner: f[9],
                links: Int32(t).map(Int.init) ?? 0,
                located: f.count > 11 ? f[11] : "",
                feed: f.count > 12 && f[12].hasPrefix("http") ? f[12] : ""))
        }
        var names = Countries()
        for f in rows(countries).dropFirst() where f.count >= 2 && !f[0].isEmpty {
            names.add(f[0], f[1])
        }
        return (list, names)
    }

    public static func readTopics(_ json: String) throws -> [Topic] {
        guard let items = try DotnetJSON.parse(json).array else { throw NewsroomError.invalidData("The topics are not a list.") }
        return items.map { t in
            Topic(
                key: t["key"]?.string ?? "",
                label: t["label"]?.string ?? "",
                terms: (t["terms"]?.array ?? []).map { $0.string ?? "" },
                watch: t["watch"]?.string ?? "",
                federal: (t["federal"]?.array ?? []).map { $0.string ?? "" },
                courts: t["courts"]?.bool ?? false,
                govuk: t["govuk"]?.string ?? "")
        }
    }

    public static func makePlaces(_ outlets: [Outlet], _ countries: Countries) -> [Area] {
        var towns: [Area] = []
        var index: [Units: Int] = [:]
        var perCountry: [Units: Int] = [:]
        for o in outlets {
            if !o.country.isEmpty { perCountry[Units(o.country), default: 0] += 1 }
            if o.lat == nil || o.place.isEmpty { continue }
            let key = Units(o.place + "\u{0}" + o.country)
            if let at = index[key] {
                towns[at].outlets += 1
            } else {
                index[key] = towns.count
                towns.append(Area(o.place, o.country, o.lat, o.lon, 1))
            }
        }
        for iso in countries.order {
            if let n = perCountry[Units(iso)], n > 0, let name = countries[iso] {
                towns.append(Area(name, iso, nil, nil, n))
            }
        }
        return towns
    }

    /// How a place is shown: "Northbrook, United States", or a country's name.
    public static func show(_ s: Area) -> String {
        s.isCountry ? s.name : "\(s.name), \(countries[s.country] ?? s.country)"
    }

    public static func findPlaces(_ query: String) -> [Area] { findPlaces(places, query) }

    public static func findPlaces(_ all: [Area], _ query: String) -> [Area] {
        let q = DotnetText.trim(query)
        if q.isEmpty { return [] }
        func rank(_ s: [Area]) -> [Area] {
            s.enumerated().sorted { a, b in
                let x = a.element, y = b.element
                if x.isCountry != y.isCountry { return x.isCountry }
                if x.outlets != y.outlets { return x.outlets > y.outlets }
                if x.name != y.name, !DotnetText.ordinalEquals(x.name, y.name) { return DotnetText.ordinalLess(x.name, y.name) }
                return a.offset < b.offset
            }.map(\.element)
        }
        let starts = all.filter { DotnetText.startsWithIgnoreCase($0.name, q) }
        let inside = all.filter { !DotnetText.startsWithIgnoreCase($0.name, q) && DotnetText.containsIgnoreCase($0.name, q) }
        return Array((rank(starts) + rank(inside)).prefix(8))
    }

    /// The whole-country place for an ISO 3166 alpha-2 region code.
    public static func home(_ region: String) -> Area? {
        places.first { $0.isCountry && DotnetText.ordinalEquals(DotnetText.upperInvariant($0.country), DotnetText.upperInvariant(region)) }
    }

    public static func distance(_ lat1: Double, _ lon1: Double, _ lat2: Double, _ lon2: Double) -> Double {
        func r(_ d: Double) -> Double { d * Double.pi / 180 }
        let dLat = r(lat2 - lat1)
        let dLon = r(lon2 - lon1)
        let a = sin(dLat / 2) * sin(dLat / 2) + cos(r(lat1)) * cos(r(lat2)) * sin(dLon / 2) * sin(dLon / 2)
        return 2 * 6371.0088 * asin(min(1, a.squareRoot()))
    }

    static func kindOrder(_ kind: String) -> Int {
        switch kind {
        case "paper": return 0
        case "online": return 1
        case "magazine": return 2
        default: return 3
        }
    }

    public static func propose(_ places: [Area], _ languages: [String]) -> [Pick] {
        propose(outlets, places, languages)
    }

    /// A stable sort by a list of comparisons (`OrderBy(...).ThenBy(...)`).
    static func ordered<T>(_ items: [T], _ before: (T, T) -> Bool?) -> [T] {
        items.enumerated().sorted { a, b in before(a.element, b.element) ?? (a.offset < b.offset) }.map(\.element)
    }

    static let pageRx = Rx(#"(\.(html?|php|aspx?|cfm|jsp)|/\d+/?)$"#, ignoreCase: true)

    /// An outlet's site that is its own front door (sources.md 3.4): an absolute address with no
    /// query, whose path is not a page (`.html`, `.php`, …) or a numbered item.
    public static func ownSite(_ site: String) -> Bool {
        guard let u = WebAddress.parse(site) else { return false }
        return u.query.isEmpty && !pageRx.isMatch(u.path)
    }

    /// Outlets for a beat: local, regional, national and one wire service (sources.md 3.4).
    public static func propose(_ outlets: [Outlet], _ places: [Area], _ languages: [String]) -> [Pick] {
        let wanted = Set(languages.map(Units.init))
        func speaks(_ o: Outlet) -> Bool {
            languages.isEmpty || o.languages.isEmpty || o.languages.contains { wanted.contains(Units($0)) }
        }
        let speaking = outlets.filter { speaks($0) && ownSite($0.site) }
        var taken = Set<Units>()
        var local: [Pick] = []
        var regional: [Pick] = []
        var national: [Pick] = []
        var wire: [Pick] = []
        func take(_ into: inout [Pick], _ ranked: [(o: Outlet, d: Double?)], _ scope: String, _ max: Int) {
            var owners = Set(into.map(\.outlet.owner).filter { !$0.isEmpty }.map(FoldedUnits.init))
            var n = 0
            for (o, d) in ranked {
                if n == max { break }
                if taken.contains(Units(o.id)) || (!o.owner.isEmpty && owners.contains(FoldedUnits(o.owner))) { continue }
                taken.insert(Units(o.id))
                if !o.owner.isEmpty { owners.insert(FoldedUnits(o.owner)) }
                into.append(Pick(outlet: o, scope: scope, distance: d))
                n += 1
            }
        }
        for p in places where !p.isCountry {
            let near: [(o: Outlet, d: Double?)] = speaking.filter { $0.covers && $0.lat != nil }
                .map { (o: $0, d: distance(p.lat!, p.lon!, $0.lat!, $0.lon!)) }
            take(&local, ordered(near.filter { $0.d! <= 40 }) { x, y in
                let kx = kindOrder(x.o.kind), ky = kindOrder(y.o.kind)
                if kx != ky { return kx < ky }
                if x.d! != y.d! { return x.d! < y.d! }
                if x.o.links != y.o.links { return x.o.links > y.o.links }
                if x.o.number != y.o.number { return x.o.number < y.o.number }
                return nil
            }, "local", 12)
            take(&regional, ordered(near.filter { $0.d! > 40 && $0.d! <= 250 }) { x, y in
                if x.o.links != y.o.links { return x.o.links > y.o.links }
                if x.d! != y.d! { return x.d! < y.d! }
                if x.o.number != y.o.number { return x.o.number < y.o.number }
                return nil
            }, "regional", 6)
        }
        var seen = Set<Units>()
        for country in places.map(\.country) where !country.isEmpty && seen.insert(Units(country)).inserted {
            func byLinks(_ x: Outlet, _ y: Outlet) -> Bool? {
                if x.links != y.links { return x.links > y.links }
                if x.number != y.number { return x.number < y.number }
                return nil
            }
            take(&national, ordered(speaking.filter { $0.kind != "wire" && $0.country == country && $0.links >= 8 }, byLinks)
                .map { (o: $0, d: nil) }, "national", 5)
            take(&wire, ordered(speaking.filter { $0.kind == "wire" && $0.country == country }, byLinks)
                .map { (o: $0, d: nil) }, "wire", 1)
        }
        return local + regional + national + wire
    }

    /// Each outlet's site host without `www.`, in outlet order (for `ByHost`).
    static let hosts: [String] = outlets.map { o in WebAddress.parse(o.site).map { bare($0.host) } ?? "\u{0}" }

    /// The atlas outlet whose website is on this host, if any.
    public static func byHost(_ host: String) -> Outlet? {
        let h = bare(host)
        guard let i = hosts.firstIndex(where: { DotnetText.ordinalEquals($0, h) }) else { return nil }
        return outlets[i]
    }

    static func bare(_ host: String) -> String {
        let h = DotnetText.lowerInvariant(host)
        return h.hasPrefix("www.") ? DotnetText.substring(h, from: 4) : h
    }
}
