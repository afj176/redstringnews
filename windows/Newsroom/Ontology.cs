using System.Reflection;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

namespace Newsroom;

/// <summary>
/// The model of the world facts are stated in (shared/ontology, shared/spec/research.md 6.1):
/// a tree of relations, the wordings that name them, kinds of party and industries. Loaded once
/// from the shared files, which are embedded in the build.
/// </summary>
public static class Ontology
{
    public sealed record Relation(string Key, string Phrase, string Parent, string Family);

    public sealed record Kind(string Key, string Base, string[] Subkinds);

    public static readonly IReadOnlyList<Relation> Relations;
    public static readonly IReadOnlyList<Kind> Kinds;
    public static readonly IReadOnlyList<string> Industries;
    static readonly Dictionary<string, Relation> byKey;
    static readonly Dictionary<string, string[]> wordings;

    /// <summary>For each given name in nicknames.json, the groups that hold it, by index.</summary>
    static readonly Dictionary<string, HashSet<int>> nickGroups = [];

    /// <summary>Words that open a wording without changing the relation ("has allegedly paid").</summary>
    static readonly HashSet<string> lead =
    [
        "has", "have", "had", "was", "were", "is", "are", "been", "be", "being", "the", "a", "an",
        "allegedly", "reportedly", "apparently", "also", "later", "then", "previously", "formerly",
        "once", "publicly", "secretly", "quietly", "repeatedly", "personally", "directly", "indirectly",
    ];

    static Ontology()
    {
        var relations = Load("relations.json")["relations"]!.AsArray()
            .Select(n => new Relation(n!["key"]!.ToString(), n["phrase"]!.ToString(), n["parent"]!.ToString(), n["family"]!.ToString()))
            .ToList();
        Relations = relations;
        byKey = relations.ToDictionary(r => r.Key);
        wordings = Load("synonyms.json").AsObject()
            .ToDictionary(p => p.Key, p => p.Value is JsonArray a ? a.Select(x => x!.ToString()).ToArray() : [p.Value!.ToString()]);
        Kinds = Load("kinds.json")["kinds"]!.AsArray()
            .Select(n => new Kind(n!["key"]!.ToString(), n["base"]!.ToString(), n["subkinds"]!.AsArray().Select(s => s!.ToString()).ToArray()))
            .ToList();
        Industries = Load("industries.json")["industries"]!.AsArray().Select(s => s!.ToString()).ToList();
        var groups = Load("nicknames.json")["nicknames"]!.AsArray();
        for (int g = 0; g < groups.Count; g++)
            foreach (var name in groups[g]!.AsArray())
                (nickGroups.TryGetValue(name!.ToString(), out var held) ? held : nickGroups[name.ToString()] = []).Add(g);
        misspellings = Load("misspellings.json")["misspellings"]!.AsObject().ToDictionary(p => p.Key, p => p.Value!.ToString());
    }

    /// <summary>Known misspellings (misspellings.json) and the word each was meant to be.</summary>
    static readonly Dictionary<string, string> misspellings;

    /// <summary>The word a misspelling was meant to be, or "" when it is not a known misspelling.</summary>
    public static string MeantFor(string misspelling) => misspellings.GetValueOrDefault(misspelling, "");

    /// <summary>
    /// The known misspellings in a text (patterns.md 7.2): runs of ASCII letters, lower-cased, that
    /// misspellings.json lists; each once, in ordinal order.
    /// </summary>
    public static List<string> Misspelt(string text)
    {
        var found = new SortedSet<string>(StringComparer.Ordinal);
        foreach (Match m in Regex.Matches(text ?? "", "[A-Za-z]+"))
        {
            var word = m.Value.ToLowerInvariant();
            if (misspellings.ContainsKey(word))
                found.Add(word);
        }
        return [.. found];
    }

    static readonly HashSet<string> counts = ["a", "an", "one", "the", "two", "three", "several", "some"];
    static readonly HashSet<string> veiled = ["unnamed", "anonymous", "unidentified"];

    /// <summary>
    /// True when a name describes a person without naming them (patterns.md 4.4): after
    /// <see cref="Norm"/>, an optional first word a, an, one, the, two, three, several or some,
    /// then unnamed, anonymous or unidentified.
    /// </summary>
    public static bool Unnamed(string name)
    {
        var words = Norm(name).Split(' ', StringSplitOptions.RemoveEmptyEntries);
        var at = words.Length > 0 && counts.Contains(words[0]) ? 1 : 0;
        return at < words.Length && veiled.Contains(words[at]);
    }

    static readonly HashSet<string> roleFiller = ["a", "an", "the", "of", "at", "for", "and", "in", "to", "on", "with", "from", "its", "his", "her", "their", "unnamed", "anonymous", "unidentified"];

    /// <summary>Role words that say only that someone works somewhere: such a role fits any other.</summary>
    static readonly HashSet<string> vague =
    [
        "senior", "junior", "high", "ranking", "top", "official", "officials", "officer", "staff", "staffer",
        "employee", "member", "executive", "person", "source", "insider", "aide", "figure", "worker",
    ];

    /// <summary>
    /// True when two roles could be one post (patterns.md 4.4): both have a word after <see cref="Norm"/>
    /// other than fillers; and either one has only vague words ("a senior official"), or they share a
    /// word that is not vague.
    /// </summary>
    public static bool RolesFit(string a, string b)
    {
        var wa = Norm(a).Split(' ', StringSplitOptions.RemoveEmptyEntries).Where(w => !roleFiller.Contains(w)).ToHashSet();
        var wb = Norm(b).Split(' ', StringSplitOptions.RemoveEmptyEntries).Where(w => !roleFiller.Contains(w)).ToHashSet();
        if (wa.Count == 0 || wb.Count == 0)
            return false;
        if (wa.All(vague.Contains) || wb.All(vague.Contains))
            return true;
        return wa.Any(w => !vague.Contains(w) && wb.Contains(w));
    }

    static JsonNode Load(string file)
    {
        using var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("ontology." + file)
            ?? throw new InvalidOperationException("Missing ontology file " + file);
        return JsonNode.Parse(stream)!;
    }

    public static Relation? Get(string key) => byKey.GetValueOrDefault(key);

    /// <summary>The top-level families: relations with no parent, in file order.</summary>
    public static IEnumerable<string> Families => Relations.Where(r => r.Parent == "").Select(r => r.Key);

    /// <summary>The family at the top of a relation's branch; unknown relations are <c>other</c>.</summary>
    public static string Top(string key)
    {
        var at = Get(key);
        if (at == null)
            return "other";
        for (int guard = 0; at.Parent != "" && guard < 16; guard++)
            at = byKey[at.Parent];
        return at.Key;
    }

    /// <summary>True when the relation is the ancestor itself or sits anywhere beneath it.</summary>
    public static bool Under(string key, string ancestor)
    {
        for (var at = Get(key); at != null; at = at.Parent == "" ? null : Get(at.Parent))
            if (at.Key == ancestor)
                return true;
        return false;
    }

    /// <summary>
    /// True when two person names could name one person (patterns.md 4.3): both have a given name
    /// and the same surname, they are not the same name, the first given names agree, and every
    /// further given name of the one with fewer agrees, in order, with one of the other's.
    /// </summary>
    public static bool NamesFit(string a, string b)
    {
        var ta = Norm(a).Split(' ', StringSplitOptions.RemoveEmptyEntries);
        var tb = Norm(b).Split(' ', StringSplitOptions.RemoveEmptyEntries);
        if (ta.Length < 2 || tb.Length < 2 || ta[^1] != tb[^1] || ta.SequenceEqual(tb))
            return false;
        var (s, l) = tb.Length < ta.Length ? (tb[..^1], ta[..^1]) : (ta[..^1], tb[..^1]);
        if (!GivenAgree(s[0], l[0]))
            return false;
        var at = 0;
        foreach (var name in s.Skip(1))
        {
            at++;
            while (at < l.Length && !GivenAgree(name, l[at]))
                at++;
            if (at >= l.Length)
                return false;
        }
        return true;
    }

    /// <summary>Two given names agree: equal, one is the other's initial, or some nickname group holds both.</summary>
    static bool GivenAgree(string x, string y) =>
        x == y
        || (x.Length == 1 && y.StartsWith(x, StringComparison.Ordinal))
        || (y.Length == 1 && x.StartsWith(y, StringComparison.Ordinal))
        || (nickGroups.TryGetValue(x, out var gx) && nickGroups.TryGetValue(y, out var gy) && gx.Overlaps(gy));

    /// <summary>Lower case, runs of anything but letters and digits as one space, trimmed.</summary>
    public static string Norm(string s) => Regex.Replace(s.ToLowerInvariant(), @"[^\p{L}\p{N}]+", " ").Trim();

    /// <summary>
    /// The relation a wording names. A relation key or a known wording wins; then the same with
    /// leading auxiliaries and adverbs removed; then the family given with it; then <c>other</c>.
    /// When a wording names more than one relation, the one in the given family is chosen, else
    /// the first.
    /// </summary>
    public static string Map(string wording, string family)
    {
        var w = Norm(wording);
        for (int pass = 0; pass < 2 && w != ""; pass++)
        {
            if (byKey.ContainsKey(w.Replace(' ', '_')))
                return w.Replace(' ', '_');
            if (wordings.TryGetValue(w, out var keys))
                return keys.FirstOrDefault(k => Top(k) == family) ?? keys[0];
            var words = w.Split(' ').ToList();
            while (words.Count > 1 && lead.Contains(words[0]))
                words.RemoveAt(0);
            w = string.Join(' ', words);
        }
        return Get(family) is { Parent: "" } ? family : "other";
    }

    /// <summary>The base party kind (person, organization, place, thing, event) of a kind.</summary>
    public static string BaseOf(string kind) => Kinds.FirstOrDefault(k => k.Key == kind)?.Base ?? "thing";

    /// <summary>
    /// A finer kind as <c>kind</c> or <c>kind/sub-kind</c>, when it is in the kinds file and its base
    /// is the party's kind; an unknown sub-kind is dropped, anything else gives "".
    /// </summary>
    public static string Fine(string type, string partyKind)
    {
        var parts = type.Trim().ToLowerInvariant().Split('/', 2);
        var kind = Kinds.FirstOrDefault(k => k.Key == parts[0].Trim());
        if (kind == null || kind.Base != partyKind)
            return "";
        var sub = parts.Length > 1 ? parts[1].Trim() : "";
        return sub != "" && kind.Subkinds.Contains(sub) ? kind.Key + "/" + sub : kind.Key;
    }
}
