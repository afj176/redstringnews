using System.Text.RegularExpressions;
using System.Globalization;
using System.Reflection;
using System.Text.Json;

namespace Newsroom;

/// <summary>A news outlet in the atlas that ships with the app (sources.md 3.1).</summary>
public sealed record Outlet(
    string Id,
    string Name,
    string Site,
    double? Lat,
    double? Lon,
    string Place,
    string Country,
    string[] Languages,
    string Kind,
    string Owner,
    int Links,
    string Located = "",
    string Feed = ""
)
{
    /// <summary>
    /// Whether it can be someone's local or regional news: not a wire service or a TV channel,
    /// and a site that is only headquartered in a place is not that place's news.
    /// </summary>
    public bool Covers =>
        Kind is not ("wire" or "channel") && !(Kind is "online" or "magazine" && Located == "headquarters");

    public long Number => long.TryParse(Id.AsSpan(1), out var n) ? n : 0;
}

/// <summary>A place a beat can cover: a town from the atlas, or a whole country (no coordinates).</summary>
public sealed record Area(string Name, string Country, double? Lat, double? Lon, int Outlets = 0)
{
    public bool IsCountry => Lat == null;
}

/// <summary>An outlet proposed for a beat, with the scope it was picked for (sources.md 3.4).</summary>
public sealed record Pick(Outlet Outlet, string Scope, double? Distance);

/// <summary>A topic a beat can follow (shared/atlas/topics.json).</summary>
public sealed record Topic(
    string Key,
    string Label,
    string[] Terms,
    string Watch,
    string[] Federal,
    bool Courts,
    string Govuk
);

/// <summary>
/// The source atlas: news outlets from Wikidata with their websites, places and languages, kept
/// on this PC so a beat can be turned into a wire without telling anyone what the beat is.
/// </summary>
public static class Atlas
{
    static readonly Lazy<(List<Outlet> Outlets, Dictionary<string, string> Countries)> data = new(() =>
        Read(Text("atlas.outlets.tsv"), Text("atlas.countries.tsv"))
    );
    static readonly Lazy<List<Topic>> topics = new(() => ReadTopics(Text("atlas.topics.json")));
    static readonly Lazy<List<Area>> places = new(() => MakePlaces(Outlets, Countries));

    public static List<Outlet> Outlets => data.Value.Outlets;
    public static Dictionary<string, string> Countries => data.Value.Countries;
    public static List<Topic> Topics => topics.Value;
    public static List<Area> Places => places.Value;

    static string Text(string resource)
    {
        using var stream =
            typeof(Atlas).Assembly.GetManifestResourceStream(resource)
            ?? throw new InvalidOperationException("The atlas is missing from this build: " + resource);
        using var reader = new StreamReader(stream);
        return reader.ReadToEnd();
    }

    public static (List<Outlet>, Dictionary<string, string>) Read(string outlets, string countries)
    {
        var list = new List<Outlet>();
        foreach (var line in outlets.Split('\n').Skip(1))
        {
            var f = line.TrimEnd('\r').Split('\t');
            if (f.Length < 11)
                continue;
            static double? Number(string s) =>
                double.TryParse(s, NumberStyles.Float, CultureInfo.InvariantCulture, out var d) ? d : null;
            var lat = Number(f[3]);
            var lon = Number(f[4]);
            list.Add(
                new(
                    f[0],
                    f[1],
                    f[2],
                    lat is null || lon is null ? null : lat,
                    lat is null || lon is null ? null : lon,
                    f[5],
                    f[6],
                    f[7].Length == 0 ? [] : f[7].Split(','),
                    f[8],
                    f[9],
                    int.TryParse(f[10], NumberStyles.Integer, CultureInfo.InvariantCulture, out var links) ? links : 0,
                    f.Length > 11 ? f[11] : "",
                    f.Length > 12 && f[12].StartsWith("http") ? f[12] : ""
                )
            );
        }
        var names = new Dictionary<string, string>();
        foreach (var line in countries.Split('\n').Skip(1))
        {
            var f = line.TrimEnd('\r').Split('\t');
            if (f.Length >= 2 && f[0].Length > 0)
                names.TryAdd(f[0], f[1]);
        }
        return (list, names);
    }

    public static List<Topic> ReadTopics(string json)
    {
        using var doc = JsonDocument.Parse(json);
        return doc
            .RootElement.EnumerateArray()
            .Select(t => new Topic(
                t.GetProperty("key").GetString()!,
                t.GetProperty("label").GetString()!,
                t.GetProperty("terms").EnumerateArray().Select(x => x.GetString()!).ToArray(),
                t.GetProperty("watch").GetString()!,
                t.GetProperty("federal").EnumerateArray().Select(x => x.GetString()!).ToArray(),
                t.GetProperty("courts").GetBoolean(),
                t.GetProperty("govuk").GetString()!
            ))
            .ToList();
    }

    public static List<Area> MakePlaces(List<Outlet> outlets, Dictionary<string, string> countries)
    {
        var towns = new List<Area>();
        var index = new Dictionary<(string, string), int>();
        foreach (var o in outlets)
        {
            if (o.Lat is null || o.Place.Length == 0)
                continue;
            if (index.TryGetValue((o.Place, o.Country), out var at))
                towns[at] = towns[at] with { Outlets = towns[at].Outlets + 1 };
            else
            {
                index[(o.Place, o.Country)] = towns.Count;
                towns.Add(new(o.Place, o.Country, o.Lat, o.Lon, 1));
            }
        }
        var present = outlets.Select(o => o.Country).Where(c => c.Length > 0).ToHashSet();
        foreach (var (iso, name) in countries)
            if (present.Contains(iso))
                towns.Add(new(name, iso, null, null, outlets.Count(o => o.Country == iso)));
        return towns;
    }

    /// <summary>How a place is shown: "Northbrook, United States", or a country's name.</summary>
    public static string Show(Area s) =>
        s.IsCountry ? s.Name : $"{s.Name}, {Countries.GetValueOrDefault(s.Country, s.Country)}";

    public static List<Area> FindPlaces(string query) => FindPlaces(Places, query);

    public static List<Area> FindPlaces(List<Area> all, string query)
    {
        var q = query.Trim();
        if (q.Length == 0)
            return [];
        IEnumerable<Area> Rank(IEnumerable<Area> s) =>
            s.OrderBy(p => p.IsCountry ? 0 : 1)
                .ThenByDescending(p => p.Outlets)
                .ThenBy(p => p.Name, StringComparer.Ordinal);
        var starts = all.Where(p => p.Name.StartsWith(q, StringComparison.OrdinalIgnoreCase));
        var inside = all.Where(p =>
            !p.Name.StartsWith(q, StringComparison.OrdinalIgnoreCase)
            && p.Name.Contains(q, StringComparison.OrdinalIgnoreCase)
        );
        return Rank(starts).Concat(Rank(inside)).Take(8).ToList();
    }

    /// <summary>The whole-country place for an ISO 3166 alpha-2 region code.</summary>
    public static Area? Home(string region) =>
        Places.FirstOrDefault(p => p.IsCountry && p.Country.Equals(region, StringComparison.OrdinalIgnoreCase));

    public static double Distance(double lat1, double lon1, double lat2, double lon2)
    {
        static double R(double d) => d * Math.PI / 180;
        var dLat = R(lat2 - lat1);
        var dLon = R(lon2 - lon1);
        var a =
            Math.Sin(dLat / 2) * Math.Sin(dLat / 2)
            + Math.Cos(R(lat1)) * Math.Cos(R(lat2)) * Math.Sin(dLon / 2) * Math.Sin(dLon / 2);
        return 2 * 6371.0088 * Math.Asin(Math.Min(1, Math.Sqrt(a)));
    }

    /// <summary>
    /// An outlet's own site: a home page or a section (bbc.co.uk/radiokent), not a catalogue or
    /// archive entry, which ends in a page file or a number or carries a query (sources.md 3.4).
    /// </summary>
    public static bool OwnSite(string site) =>
        Uri.TryCreate(site, UriKind.Absolute, out var u)
        && u.Query.Length == 0
        && !Regex.IsMatch(u.AbsolutePath, @"(\.(html?|php|aspx?|cfm|jsp)|/\d+/?)$", RegexOptions.IgnoreCase);

    static int KindOrder(string kind) =>
        kind switch
        {
            "paper" => 0,
            "online" => 1,
            "magazine" => 2,
            _ => 3,
        };

    public static List<Pick> Propose(IReadOnlyList<Area> places, IReadOnlyCollection<string> languages) =>
        Propose(Outlets, places, languages);

    /// <summary>Outlets for a beat: local, regional, national and one wire service (sources.md 3.4).</summary>
    public static List<Pick> Propose(
        List<Outlet> outlets,
        IReadOnlyList<Area> places,
        IReadOnlyCollection<string> languages
    )
    {
        bool Speaks(Outlet o) =>
            languages.Count == 0 || o.Languages.Length == 0 || o.Languages.Any(languages.Contains);
        // A catalogue or archive entry is not an outlet's own site (sources.md 3.4).
        var speaking = outlets.Where(o => Speaks(o) && OwnSite(o.Site)).ToList();
        var taken = new HashSet<string>();
        var local = new List<Pick>();
        var regional = new List<Pick>();
        var national = new List<Pick>();
        var wire = new List<Pick>();
        void Take(List<Pick> into, IEnumerable<(Outlet O, double? D)> ranked, string scope, int max)
        {
            var owners = into.Select(p => p.Outlet.Owner).Where(o => o.Length > 0).ToHashSet(StringComparer.OrdinalIgnoreCase);
            int n = 0;
            foreach (var (o, d) in ranked)
            {
                if (n == max)
                    break;
                if (taken.Contains(o.Id) || (o.Owner.Length > 0 && owners.Contains(o.Owner)))
                    continue;
                taken.Add(o.Id);
                if (o.Owner.Length > 0)
                    owners.Add(o.Owner);
                into.Add(new(o, scope, d));
                n++;
            }
        }
        foreach (var p in places.Where(p => !p.IsCountry))
        {
            var near = speaking
                .Where(o => o.Covers && o.Lat is not null)
                .Select(o => (O: o, D: (double?)Distance(p.Lat!.Value, p.Lon!.Value, o.Lat!.Value, o.Lon!.Value)))
                .ToList();
            Take(
                local,
                near.Where(x => x.D <= 40)
                    .OrderBy(x => KindOrder(x.O.Kind))
                    .ThenBy(x => x.D)
                    .ThenByDescending(x => x.O.Links)
                    .ThenBy(x => x.O.Number),
                "local",
                12
            );
            Take(
                regional,
                near.Where(x => x.D > 40 && x.D <= 250)
                    .OrderByDescending(x => x.O.Links)
                    .ThenBy(x => x.D)
                    .ThenBy(x => x.O.Number),
                "regional",
                6
            );
        }
        foreach (var country in places.Select(p => p.Country).Where(c => c.Length > 0).Distinct())
        {
            Take(
                national,
                speaking
                    .Where(o => o.Kind != "wire" && o.Country == country && o.Links >= 8)
                    .OrderByDescending(o => o.Links)
                    .ThenBy(o => o.Number)
                    .Select(o => (o, (double?)null)),
                "national",
                5
            );
            Take(
                wire,
                speaking
                    .Where(o => o.Kind == "wire" && o.Country == country)
                    .OrderByDescending(o => o.Links)
                    .ThenBy(o => o.Number)
                    .Select(o => (o, (double?)null)),
                "wire",
                1
            );
        }
        return [.. local, .. regional, .. national, .. wire];
    }

    /// <summary>The atlas outlet whose website is on this host, if any.</summary>
    public static Outlet? ByHost(string host)
    {
        var h = Bare(host);
        return Outlets.FirstOrDefault(o =>
            Uri.TryCreate(o.Site, UriKind.Absolute, out var u) && Bare(u.Host) == h
        );
    }

    static string Bare(string host) =>
        host.ToLowerInvariant() is var h && h.StartsWith("www.") ? h[4..] : host.ToLowerInvariant();
}
