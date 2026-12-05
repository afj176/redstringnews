// The offline part of windows/Newsroom/Research.cs that the data layer needs: picture records,
// name matching and the safe automatic picture choice. Web research (search, open pages,
// registries, image search and download) belongs to the research code, which adds it in an
// extension of `Research`.
import Foundation

/// A web search result.
public struct WebHit: Sendable, Equatable {
    public let title: String
    public let url: String
    public let snippet: String
    public let date: String
    public let site: String

    public init(title: String, url: String, snippet: String, date: String = "", site: String = "") {
        self.title = title
        self.url = url
        self.snippet = snippet
        self.date = date
        self.site = site
    }
}

/// A candidate image with the attribution needed to use it.
public struct Picture: Sendable, Equatable {
    public let url: String
    public let thumb: String
    public let title: String
    public let credit: String
    public let license: String
    public let page: String
    public let origin: String

    public init(url: String, thumb: String, title: String, credit: String, license: String, page: String, origin: String) {
        self.url = url
        self.thumb = thumb
        self.title = title
        self.credit = credit
        self.license = license
        self.page = page
        self.origin = origin
    }
}

/// Structured facts about a person, place or organization from Wikidata.
public struct Entity: Sendable, Equatable {
    public let id: String
    public let label: String
    public let description: String
    public let facts: String
    public let image: String
    public let logo: String

    public init(id: String, label: String, description: String, facts: String, image: String, logo: String) {
        self.id = id
        self.label = label
        self.description = description
        self.facts = facts
        self.image = image
        self.logo = logo
    }

    public var url: String { "https://www.wikidata.org/wiki/" + id }
}

public enum Research {
    static let parentheticalRx = Rx(#"\s*\([^)]*\)"#)

    /// A name without a parenthetical abbreviation: "Agency (EPA)" is "Agency".
    public static func bare(_ name: String) -> String {
        DotnetText.trim(parentheticalRx.replace(name, ""))
    }

    /// Words that every country, person or record shares, which prove nothing about a match.
    static let generic: Set<String> = Set("united states america american human country national government state city county public people person organization company male female".split(separator: " ").map(String.init))

    static func covers(_ label: String, _ description: String, _ subject: String) -> Bool {
        let name = Index.terms(bare(subject))
        let titled = Set(Index.terms(label))
        let described = Set(Index.terms(description))
        return !name.isEmpty && name.contains(where: titled.contains) && name.allSatisfy { titled.contains($0) || described.contains($0) }
    }

    /// True when a reference entry (label and description) is the subject of a story.
    public static func fits(_ label: String, _ description: String, _ subject: String, _ context: String) -> Bool {
        if !covers(label, description, subject) { return false }
        let name = Index.terms(bare(subject))
        let labelTerms = Set(Index.terms(label))
        if DotnetText.trim(context).isEmpty || !name.allSatisfy(labelTerms.contains) { return true }
        let story = Set(Index.terms(context)).subtracting(name).subtracting(generic)
        let nameSet = Set(name)
        return Index.terms(description).filter { !nameSet.contains($0) }.contains(where: story.contains)
    }

    /// The file extension of picture bytes (.jpg, .png, .gif, .webp), or nil.
    public static func sniff(_ b: [UInt8]) -> String? {
        if b.count < 12 { return nil }
        if b[0] == 0xFF && b[1] == 0xD8 { return ".jpg" }
        if b[0] == 0x89 && b[1] == 0x50 && b[2] == 0x4E && b[3] == 0x47 { return ".png" }
        if b[0] == 0x47 && b[1] == 0x49 && b[2] == 0x46 { return ".gif" }
        if b[0] == 0x52 && b[1] == 0x49 && b[2] == 0x46 && b[3] == 0x46 && b[8] == 0x57 && b[9] == 0x45 && b[10] == 0x42 && b[11] == 0x50 { return ".webp" }
        return nil
    }

    /// The image to pin automatically, or nil when nothing is a safe match. Wikidata's own
    /// image wins, since its entity was matched to the story. People get nothing else: a
    /// search by name finds strangers. Other subjects may take a collection picture whose
    /// title mentions something from the story besides the name.
    public static func best(_ candidates: [Picture], _ kind: String, _ subject: String, _ context: String) -> Picture? {
        ranked(candidates, kind, subject, context).first
    }

    /// Safe automatic choices, best first. See `best`.
    public static func ranked(_ candidates: [Picture], _ kind: String, _ subject: String, _ context: String) -> [Picture] {
        func encyclopedic(_ p: Picture) -> Bool { p.origin.hasPrefix("Wikidata") || p.origin.hasPrefix("Wikipedia") }
        var out = candidates.filter(encyclopedic)
        // A person's name finds strangers, and an agency's name finds other agencies.
        if kind == "person" || kind == "organization" { return out }
        let name = Set(Index.terms(bare(subject)))
        let story = Set(Index.terms(context)).subtracting(name).subtracting(generic)
        out += candidates.filter { p in
            !encyclopedic(p)
                && !DotnetText.containsIgnoreCase(p.license, "rights reserved")
                && (kind == "thing" || kind == "event" || !p.origin.hasPrefix("Openverse"))
                && Index.terms(p.title).filter { !name.contains($0) }.contains(where: story.contains)
        }
        return out
    }
}
