using System.Security.Cryptography;
using System.Text.RegularExpressions;

namespace Newsroom;

/// <summary>
/// Two operators over what people leave behind besides facts (patterns.md 7.2): one picture pinned
/// to two parties (<c>identity.same-photo</c>), and one misspelling in documents from separate
/// sites (<c>share.typo</c>).
/// </summary>
public static class Traces
{
    /// <summary>A picture pinned to a party: its SHA-256 (lower-case hex) and the page it came from ("" when the editor added it).</summary>
    public sealed record Portrait(long Party, string Sha, string Page);

    static string Name(Connections.Graph g, long p) => g.Names.GetValueOrDefault(p, "?");

    static string Lines(Patterns.Context c, IEnumerable<long> facts)
    {
        var byId = c.Graph.Facts.ToDictionary(f => f.Id);
        return string.Join("\n", facts.Select(id => Connections.Line(byId[id], c.Titles)));
    }

    /// <summary>The lowest fact id that names each party, as subject or object.</summary>
    static Dictionary<long, long> LowestByParty(Connections.Graph g)
    {
        var lowest = new Dictionary<long, long>();
        foreach (var f in g.Facts)
            foreach (var p in f.Object > 0 ? new[] { f.Subject, f.Object } : [f.Subject])
                if (!lowest.TryGetValue(p, out var id) || f.Id < id)
                    lowest[p] = f.Id;
        return lowest;
    }

    /// <summary>
    /// identity.same-photo: two parties with the same picture, at least one of them the case's, whose
    /// names are not one name written two ways.
    /// </summary>
    public static IEnumerable<Link> SamePhoto(string kind, Patterns.Context c)
    {
        var g = c.Graph;
        var lowest = LowestByParty(g);
        var links = new List<Link>();
        foreach (var group in c.Portraits.Where(p => lowest.ContainsKey(p.Party)).GroupBy(p => p.Sha).OrderBy(x => x.Key, StringComparer.Ordinal))
        {
            var first = new SortedDictionary<long, Portrait>();
            foreach (var p in group)
                first.TryAdd(p.Party, p);
            var parties = first.Keys.ToList();
            for (var i = 0; i < parties.Count; i++)
                for (var j = i + 1; j < parties.Count; j++)
                {
                    var (a, b) = (parties[i], parties[j]);
                    var (na, nb) = (Name(g, a), Name(g, b));
                    if (!c.Actors.Contains(a) && !c.Actors.Contains(b) || Ontology.Norm(na) == Ontology.Norm(nb) || Ontology.NamesFit(na, nb))
                        continue;
                    string Where(Portrait p) => $"picture {p.Sha[..12]}" + (p.Page != "" ? $", from {p.Page}" : ", added by the editor");
                    long[] facts = lowest[a] == lowest[b] ? [lowest[a]] : [lowest[a], lowest[b]];
                    links.Add(new(0, 0, kind, $"{kind}:same-photo:{a}-{b}",
                        $"{na} and {nb} are shown with the same picture",
                        $"One picture under two names: either it is pinned to the wrong subject, or one persona goes by both. Compare where each came from.\n{na}: {Where(first[a])}\n{nb}: {Where(first[b])}\n" + Lines(c, facts),
                        facts, Math.Round(1.2 * Math.Min(g.Rarity(a), g.Rarity(b)), 3), "new", ""));
                }
        }
        return links;
    }

    /// <summary>The site a source came from: the URL's host, lower-cased, without <c>www.</c>; <c>your files</c> for files; "" when unknown.</summary>
    public static string Site(string url)
    {
        if (url.StartsWith("file:", StringComparison.OrdinalIgnoreCase))
            return "your files";
        var m = Regex.Match(url, "^[A-Za-z][A-Za-z0-9+.-]*://([^/:?#]+)");
        if (!m.Success)
            return "";
        var host = m.Groups[1].Value.ToLowerInvariant();
        return host.StartsWith("www.", StringComparison.Ordinal) ? host[4..] : host;
    }

    /// <summary>
    /// share.typo: a case source and another source, from a different site, that contain the same
    /// known misspellings, each found in 2 to <paramref name="rare"/> sources on file.
    /// </summary>
    public static IEnumerable<Link> Typo(string kind, Patterns.Context c, int rare)
    {
        var g = c.Graph;
        var misspelt = c.Misspelt;
        var count = new Dictionary<string, int>(StringComparer.Ordinal);
        foreach (var words in misspelt.Values)
            foreach (var w in words.Distinct())
                count[w] = count.GetValueOrDefault(w) + 1;
        var lowest = new Dictionary<long, long>();
        foreach (var f in g.Facts)
            if (!lowest.TryGetValue(f.Source, out var id) || f.Id < id)
                lowest[f.Source] = f.Id;
        string Title(long id) => c.Titles.GetValueOrDefault(id, "source " + id);
        string SiteOf(long id) => c.ArticleOf(id) is { } a ? Site(a.Url) : "";
        var others = misspelt.Keys.Order().ToList();
        var links = new List<Link>();
        foreach (var s in c.CaseSources.Order())
        {
            if (!misspelt.TryGetValue(s, out var mine) || !lowest.ContainsKey(s) || SiteOf(s) == "")
                continue;
            var telling = mine.Where(w => count[w] >= 2 && count[w] <= rare).ToHashSet(StringComparer.Ordinal);
            if (telling.Count == 0)
                continue;
            foreach (var o in others)
            {
                if (o == s || c.CaseSources.Contains(o) && o < s || !lowest.ContainsKey(o))
                    continue;
                var shared = misspelt[o].Where(telling.Contains).Distinct().Order(StringComparer.Ordinal).ToList();
                if (shared.Count == 0 || SiteOf(o) == "" || SiteOf(o) == SiteOf(s))
                    continue;
                var quoted = string.Join(", ", shared.Select(w => $"“{w}”"));
                long[] facts = [lowest[s], lowest[o]];
                var score = 0.0;
                foreach (var w in shared)
                    score += 1.0 / (count[w] - 1);
                links.Add(new(0, 0, kind, $"{kind}:typo:{s}-{o}",
                    $"{Title(s)} and {Title(o)} share the misspelling{(shared.Count == 1 ? "" : "s")} {quoted}",
                    "The same misspelling in documents from separate sites: one hand may have written both, or one copied the other.\n"
                        + string.Join("\n", shared.Select(w => $"“{w}” for “{Ontology.MeantFor(w)}”, in {count[w]} sources on file")) + "\n"
                        + Lines(c, facts),
                    facts, Math.Round(1.2 * Math.Min(1.0, score), 3), "new", ""));
            }
        }
        return links;
    }
}

public sealed partial class Desk
{
    /// <summary>Every picture pinned to a board subject, in any case, as the party it shows and its SHA-256.</summary>
    public List<Traces.Portrait> Portraits()
    {
        var pinned = Read("SELECT name,file,page FROM figures WHERE file<>'' ORDER BY id", r => (Name: r.GetString(0), File: r.GetString(1), Page: r.GetString(2)));
        var found = new List<Traces.Portrait>();
        foreach (var (name, file, page) in pinned)
        {
            if (!File.Exists(file) || Known(name) is not { } party)
                continue;
            using var stream = File.OpenRead(file);
            found.Add(new(party.Id, Convert.ToHexStringLower(SHA256.HashData(stream)), page));
        }
        return found;
    }

    /// <summary>For each source on file, the known misspellings it contains (kept when the source is stored).</summary>
    public Dictionary<long, List<string>> Misspelt()
    {
        var map = new Dictionary<long, List<string>>();
        foreach (var (source, word) in Read("SELECT source,word FROM misspellings ORDER BY source,word", r => (r.GetInt64(0), r.GetString(1))))
            (map.TryGetValue(source, out var l) ? l : map[source] = []).Add(word);
        return map;
    }
}
