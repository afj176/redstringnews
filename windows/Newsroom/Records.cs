using System.Globalization;
using System.Net.Http.Json;
using System.Text;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using System.Xml.Linq;

namespace Newsroom;

/// <summary>
/// What a records search found. A finding with a Body is a record in its own right: it is
/// stored as a citable source, and its Facts are stored with it. A finding without one is a
/// pointer to a document to open.
/// </summary>
public sealed record Finding(
    string Title,
    string Url,
    string Summary,
    string Date,
    string Origin,
    string Body = "",
    RecordFact[]? Facts = null
);

/// <summary>
/// Public records reporters search: courts, government money, campaign donations, lobbying,
/// companies and their owners, securities filings, offshore leaks, sanctions, nonprofits,
/// federal rules, congressional and government publications, documents, papers, historic
/// newspapers and documented relationships. Everything here works without signing up.
/// Services run by api.data.gov accept its public demonstration key; an editor can add a
/// free personal key for higher limits, but nothing requires one.
/// </summary>
public static partial class Research
{
    /// <summary>api.data.gov's public key: about 30 requests an hour per address, no signup.</summary>
    public const string DemoKey = "DEMO_KEY";

    static string Key(string? editor) => string.IsNullOrWhiteSpace(editor) ? DemoKey : editor.Trim();

    static async Task<JsonNode> PostJson(string url, object body, CancellationToken ct)
    {
        using var res = await Send(
            () => new(HttpMethod.Post, url) { Content = JsonContent.Create(body) },
            ct
        );
        return JsonNode.Parse(await res.Content.ReadAsStringAsync(ct))
            ?? throw new InvalidDataException("No usable answer from " + new Uri(url).Host + ".");
    }

    static string Money(JsonNode? n) =>
        double.TryParse(S(n), NumberStyles.Float, CultureInfo.InvariantCulture, out var v)
            ? v.ToString("C0", CultureInfo.GetCultureInfo("en-US"))
            : "";

    static string Short(string s, int n) => s.Length <= n ? s : s[..n].TrimEnd() + "…";

    /// <summary>"SNYDER, RICHARD D." reads as "Richard D. Snyder".</summary>
    public static string Natural(string name)
    {
        name = name.Trim();
        var parts = name.Split(',', 2, StringSplitOptions.TrimEntries);
        if (parts.Length == 2 && parts[1].Length > 0 && !Regex.IsMatch(parts[1], @"^(inc|llc|ltd|jr|sr|corp|co|lp)\.?$", RegexOptions.IgnoreCase))
            name = parts[1] + " " + parts[0];
        return Title(name);
    }

    /// <summary>All-capitals records read in ordinary capitals, keeping short acronyms.</summary>
    public static string Title(string s) =>
        s == s.ToUpperInvariant()
            ? Regex.Replace(
                CultureInfo.InvariantCulture.TextInfo.ToTitleCase(s.ToLowerInvariant()),
                @"\b(Llc|Inc|Lp|Llp|Usa|Us|Pac|Na|Ii|Iii|Iv)\b",
                m => m.Value.ToUpperInvariant()
            )
            : s;

    /// <summary>A record page made of lines, each of which can be quoted by a fact.</summary>
    static Finding Sheet(string title, string url, string summary, string origin, List<(string Line, RecordFact[] Facts)> rows, string note = "")
    {
        var body = string.Join("\n", rows.Select(r => r.Line).Prepend(note).Where(l => l.Length > 0));
        return new(
            title,
            url,
            summary,
            DateTime.UtcNow.ToString("yyyy-MM-dd"),
            origin,
            body,
            rows.SelectMany(r => r.Facts).ToArray()
        );
    }

    // ---- Government money --------------------------------------------------------------

    /// <summary>Federal contracts and grants from USAspending.gov, largest first.</summary>
    public static async Task<List<Finding>> Spending(string query, CancellationToken ct)
    {
        var rows = new List<(string, RecordFact[])>();
        foreach (var (codes, grant) in new[] { (new[] { "A", "B", "C", "D" }, false), (new[] { "02", "03", "04", "05" }, true) })
        {
            var json = await PostJson(
                "https://api.usaspending.gov/api/v2/search/spending_by_award/",
                new
                {
                    filters = new { keywords = new[] { query }, award_type_codes = codes },
                    fields = new[] { "Award ID", "Recipient Name", "Award Amount", "Awarding Agency", "Awarding Sub Agency", "Start Date", "Description", "generated_internal_id" },
                    limit = 8,
                    sort = "Award Amount",
                    order = "desc",
                },
                ct
            );
            foreach (var r in json["results"]?.AsArray() ?? [])
            {
                var agency = Title(S(r?["Awarding Agency"]));
                var recipient = Title(S(r?["Recipient Name"]));
                if (agency.Length == 0 || recipient.Length == 0)
                    continue;
                var date = S(r?["Start Date"]);
                var line =
                    $"{agency}{(S(r?["Awarding Sub Agency"]) is { Length: > 0 } sub && sub != S(r?["Awarding Agency"]) ? " (" + Title(sub) + ")" : "")} {(grant ? "granted" : "awarded a contract to")} {recipient}: {Money(r?["Award Amount"])} from {date}. "
                    + $"{Short(Title(S(r?["Description"])), 220)} Award {S(r?["Award ID"])}, usaspending.gov/award/{S(r?["generated_internal_id"])}";
                rows.Add((line, [new(agency, "organization", grant ? "funded" : "contracted_with", recipient, "organization", date, line)]));
            }
        }
        return rows.Count == 0
            ? []
            : [Sheet($"Federal contracts and grants: {query}", "https://www.usaspending.gov/search/?keywords=" + E(query), $"{rows.Count} awards", "USAspending.gov", rows)];
    }

    /// <summary>Individual campaign contributions reported to the FEC, by donor or employer.</summary>
    public static async Task<List<Finding>> Donations(string name, string key, CancellationToken ct)
    {
        var rows = new List<(string, RecordFact[])>();
        // A company's name is searched as an employer first: as a donor name it finds people
        // who happen to share it.
        bool company = !name.Trim().Contains(' ') || Regex.IsMatch(name, @"\b(inc|llc|ltd|corp|corporation|company|co|group|holdings|partners|lp|bank|associates)\b\.?", RegexOptions.IgnoreCase);
        foreach (var field in company ? new[] { "contributor_employer", "contributor_name" } : new[] { "contributor_name", "contributor_employer" })
        {
            var json = await Json(
                $"https://api.open.fec.gov/v1/schedules/schedule_a/?{field}={E(name)}&per_page=20&sort=-contribution_receipt_date&api_key={Key(key)}",
                ct
            );
            foreach (var r in json["results"]?.AsArray() ?? [])
            {
                var donor = Natural(S(r?["contributor_name"]));
                var place = string.Join(", ", new[] { Title(S(r?["contributor_city"])), S(r?["contributor_state"]) }.Where(x => x.Length > 0));
                var committee = Title(S(r?["committee"]?["name"]));
                var date = S(r?["contribution_receipt_date"]);
                if (donor.Length == 0 || committee.Length == 0)
                    continue;
                var work = string.Join(", ", new[] { Title(S(r?["contributor_employer"])), Title(S(r?["contributor_occupation"])) }.Where(x => x.Length > 0 && !x.Contains("Not Employed", StringComparison.OrdinalIgnoreCase)));
                // Donors are named with their town: a common name is many different people.
                var who = place.Length > 0 ? $"{donor} of {place}" : donor;
                var line = $"{who}{(work.Length > 0 ? $" ({work})" : "")} gave {Money(r?["contribution_receipt_amount"])} to {committee} on {date[..Math.Min(10, date.Length)]}.";
                rows.Add((line, [new(who, "person", "donated_to", committee, "organization", date, line)]));
            }
            if (rows.Count >= 5)
                break;
        }
        return rows.Count == 0
            ? []
            : [
                Sheet(
                    $"Campaign contributions (FEC): {name}",
                    "https://www.fec.gov/data/receipts/individual-contributions/?contributor_name=" + E(name),
                    $"{rows.Count} contributions",
                    "Federal Election Commission",
                    rows,
                    "Donors who share a name may be different people; check the town and employer."
                ),
            ];
    }

    /// <summary>Federal lobbying disclosures (lda.gov), by client or lobbying firm.</summary>
    public static async Task<List<Finding>> Lobbying(string name, CancellationToken ct)
    {
        var rows = new List<(string, RecordFact[])>();
        foreach (var field in new[] { "client_name", "registrant_name" })
        {
            var json = await Json($"https://lda.gov/api/v1/filings/?{field}={E(name)}&page_size=15&ordering=-dt_posted", ct);
            foreach (var r in json["results"]?.AsArray() ?? [])
            {
                var client = Title(S(r?["client"]?["name"]));
                var firm = Title(S(r?["registrant"]?["name"]));
                var year = S(r?["filing_year"]);
                var issues = new List<string>();
                var offices = new List<string>();
                var people = new List<string>();
                foreach (var a in r?["lobbying_activities"]?.AsArray() ?? [])
                {
                    issues.Add(S(a?["general_issue_code_display"]));
                    offices.AddRange((a?["government_entities"]?.AsArray() ?? []).Select(g => S(g?["name"])));
                    people.AddRange((a?["lobbyists"]?.AsArray() ?? []).Select(l => Title($"{S(l?["lobbyist"]?["first_name"])} {S(l?["lobbyist"]?["last_name"])}".Trim())));
                }
                offices = offices.Where(o => o.Length > 0).Distinct().Take(6).ToList();
                var income = Money(r?["income"]);
                var self = Desk.NameKey(firm) == Desk.NameKey(client);
                var line =
                    $"{(self ? $"{client} lobbied on its own behalf" : $"{firm} lobbied for {client}")} in {year} ({S(r?["filing_period_display"])}){(income.Length > 0 ? $", paid {income}" : "")}"
                    + (issues.Any(i => i.Length > 0) ? $"; issues: {string.Join(", ", issues.Where(i => i.Length > 0).Distinct().Take(4))}" : "")
                    + (offices.Count > 0 ? $"; contacted: {string.Join(", ", offices)}" : "")
                    + (people.Any(p => p.Length > 0) ? $"; lobbyists: {string.Join(", ", people.Where(p => p.Length > 0).Distinct().Take(5))}" : "")
                    + ".";
                var facts = new List<RecordFact>();
                if (firm.Length > 0 && client.Length > 0)
                    facts.Add(new(client, "organization", self ? "lobbied" : "paid", self ? "Congress" : firm, "organization", year, line));
                foreach (var o in offices)
                    facts.Add(new(client, "organization", "lobbied", Title(o), "organization", year, line));
                rows.Add((line, facts.ToArray()));
            }
            if (rows.Count > 0)
                break;
        }
        return rows.Count == 0
            ? []
            : [Sheet($"Lobbying disclosures: {name}", "https://lda.gov/filings/public/filing/search/?client=" + E(name), $"{rows.Count} filings", "Lobbying Disclosure Act filings (lda.gov)", rows)];
    }

    // ---- Companies -------------------------------------------------------------------

    /// <summary>
    /// Legal entities worldwide from GLEIF, with the parent companies they report, and
    /// companies registered with the SEC.
    /// </summary>
    public static async Task<List<Finding>> Companies(string name, CancellationToken ct)
    {
        var rows = new List<(string, RecordFact[])>();
        var wanted = Index.Terms(name);
        var json = await Json("https://api.gleif.org/api/v1/lei-records?page%5Bsize%5D=10&filter%5Bfulltext%5D=" + E(name), ct);
        var picked = (json["data"]?.AsArray() ?? [])
            .Where(d => Index.Terms(S(d?["attributes"]?["entity"]?["legalName"]?["name"])).IsSupersetOf(wanted))
            // The shortest name holding every word is usually the parent, not a subsidiary.
            .OrderBy(d => S(d?["attributes"]?["entity"]?["legalName"]?["name"]).Length)
            .Take(5)
            .ToList();
        foreach (var d in picked)
        {
            var entity = d?["attributes"]?["entity"];
            var legal = Title(S(entity?["legalName"]?["name"]));
            var lei = S(d?["id"]);
            var address = entity?["legalAddress"];
            var line =
                $"{legal} (LEI {lei}) is {(S(entity?["category"]) is "GENERAL" or "" ? "an entity" : "a " + S(entity?["category"]).ToLowerInvariant().Replace('_', ' '))} registered in {S(entity?["jurisdiction"])}, {S(entity?["status"]).ToLowerInvariant()}, with its legal address in {Title(S(address?["city"]))}, {S(address?["country"])}.";
            var facts = new List<RecordFact>();
            foreach (var (relation, label) in new[] { ("direct-parent", "direct parent"), ("ultimate-parent", "ultimate parent") })
            {
                var link = S(d?["relationships"]?[relation]?["links"]?["related"]);
                if (link.Length == 0)
                    continue;
                try
                {
                    var parent = await Json(link, ct);
                    var parentName = Title(S(parent["data"]?["attributes"]?["entity"]?["legalName"]?["name"]));
                    if (parentName.Length == 0 || parentName == legal)
                        continue;
                    var sentence = $"{legal} reports {parentName} (LEI {S(parent["data"]?["id"])}) as its {label}.";
                    line += " " + sentence;
                    facts.Add(new(parentName, "organization", "owns", legal, "organization", "", sentence));
                }
                catch (HttpRequestException) { }
            }
            rows.Add((line, facts.ToArray()));
        }
        try
        {
            var sec = await Json("https://efts.sec.gov/LATEST/search-index?keysTyped=" + E(name), ct);
            foreach (var h in (sec["hits"]?["hits"]?.AsArray() ?? []).Take(5))
            {
                var company = Title(S(h?["_source"]?["entity"]));
                if (company.Length > 0)
                    rows.Add(($"{company} files with the US Securities and Exchange Commission (CIK {S(h?["_id"])}).", []));
            }
        }
        catch (HttpRequestException) { }
        return rows.Count == 0
            ? []
            : [Sheet($"Company registers: {name}", "https://search.gleif.org/#/search/simpleSearch=" + E(name), $"{rows.Count} entities", "GLEIF and SEC EDGAR", rows)];
    }

    /// <summary>Full-text search of SEC filings since 2001, for documents to open.</summary>
    public static async Task<List<Finding>> Filings(string query, CancellationToken ct)
    {
        var json = await Json("https://efts.sec.gov/LATEST/search-index?q=" + E(query.Contains('"') ? query : $"\"{query}\""), ct);
        var found = new List<Finding>();
        foreach (var h in (json["hits"]?["hits"]?.AsArray() ?? []).Take(10))
        {
            var src = h?["_source"];
            var id = S(h?["_id"]).Split(':');
            var cik = S(At(src?["ciks"], 0)).TrimStart('0');
            if (id.Length != 2 || cik.Length == 0)
                continue;
            var url = $"https://www.sec.gov/Archives/edgar/data/{cik}/{id[0].Replace("-", "")}/{id[1]}";
            found.Add(new($"{S(src?["form"])}: {S(At(src?["display_names"], 0))}", url, S(src?["file_description"]), S(src?["file_date"]), "SEC EDGAR"));
        }
        return found;
    }

    /// <summary>Names in the ICIJ Offshore Leaks database (Panama, Paradise, Pandora Papers and more).</summary>
    public static async Task<List<Finding>> Offshore(string name, CancellationToken ct)
    {
        using var res = await Send(
            () =>
                new(HttpMethod.Post, "https://offshoreleaks.icij.org/api/v1/reconcile")
                {
                    Content = new FormUrlEncodedContent(
                        new Dictionary<string, string> { ["queries"] = "{\"q0\":{\"query\":" + System.Text.Json.JsonSerializer.Serialize(name) + ",\"limit\":8}}" }
                    ),
                },
            ct
        );
        var json = JsonNode.Parse(await res.Content.ReadAsStringAsync(ct));
        var rows = new List<(string, RecordFact[])>();
        foreach (var r in json?["q0"]?["result"]?.AsArray() ?? [])
        {
            if ((r?["score"]?.GetValue<double>() ?? 0) < 55)
                continue;
            rows.Add(($"{Title(S(r?["name"]))}: {S(r?["description"])} offshoreleaks.icij.org/nodes/{S(r?["id"])}", []));
        }
        return rows.Count == 0
            ? []
            : [
                Sheet(
                    $"Offshore Leaks names: {name}",
                    "https://offshoreleaks.icij.org/search?q=" + E(name),
                    $"{rows.Count} similar names",
                    "ICIJ Offshore Leaks",
                    rows,
                    "These are name matches only. A shared name is not proof that this is the same party; open the record to check addresses, dates and connections."
                ),
            ];
    }

    // ---- Sanctions -------------------------------------------------------------------

    static (DateTime Loaded, List<(string Name, string Line)> Rows)? sanctions;

    /// <summary>
    /// The US Treasury's Specially Designated Nationals list (OFAC), with alternative names,
    /// downloaded once a week and searched on this PC.
    /// </summary>
    public static async Task<List<Finding>> Sanctions(string name, string root, CancellationToken ct)
    {
        if (sanctions is not { } list || DateTime.UtcNow - list.Loaded > TimeSpan.FromDays(1))
            sanctions = list = (DateTime.UtcNow, await SanctionRows(root, ct));
        var wanted = Desk.NameKey(name).Split(' ', StringSplitOptions.RemoveEmptyEntries).ToHashSet();
        var rows = list.Rows
            .Where(r => wanted.Count > 0 && wanted.IsSubsetOf(Desk.NameKey(r.Name).Split(' ', StringSplitOptions.RemoveEmptyEntries)))
            .Select(r => r.Line)
            .Distinct()
            .Take(12)
            .Select(l => (l, Array.Empty<RecordFact>()))
            .ToList();
        var stamp = DateTime.UtcNow.ToString("yyyy-MM-dd");
        var none = $"No name matching {name} is on the OFAC Specially Designated Nationals list as checked on {stamp}.";
        return
        [
            Sheet(
                $"Sanctions check (OFAC): {name}",
                "https://sanctionssearch.ofac.treas.gov/?name=" + E(name),
                rows.Count == 0 ? "no match" : $"{rows.Count} possible matches",
                "US Treasury OFAC",
                rows.Count == 0 ? [(none, [])] : rows,
                rows.Count == 0 ? "" : "A listed name can belong to someone else; compare dates of birth, places and identifiers."
            ),
        ];
    }

    static async Task<List<(string, string)> > SanctionRows(string root, CancellationToken ct)
    {
        var folder = Path.Combine(root, "records");
        Directory.CreateDirectory(folder);
        async Task<string> Cached(string file, string url)
        {
            var path = Path.Combine(folder, file);
            if (!File.Exists(path) || DateTime.UtcNow - File.GetLastWriteTimeUtc(path) > TimeSpan.FromDays(7))
            {
                try
                {
                    await File.WriteAllBytesAsync(path, await Bytes(url, ct), ct);
                }
                catch (HttpRequestException) when (File.Exists(path)) { }
            }
            return await File.ReadAllTextAsync(path, Encoding.Latin1, ct);
        }
        const string service = "https://sanctionslistservice.ofac.treas.gov/api/PublicationPreview/exports/";
        var sdn = Csv(await Cached("sdn.csv", service + "SDN.CSV"));
        var alt = Csv(await Cached("alt.csv", service + "ALT.CSV"));
        string F(string[] r, int i) => i < r.Length && r[i].Trim() != "-0-" ? r[i].Trim() : "";
        var lines = new Dictionary<string, string>();
        var rows = new List<(string, string)>();
        foreach (var r in sdn)
        {
            if (r.Length < 4)
                continue;
            var listed = F(r, 1);
            var line = $"{listed} is on the OFAC Specially Designated Nationals list ({(F(r, 2).Length > 0 ? F(r, 2) : "entity")}; program {F(r, 3)}).{(F(r, 11).Length > 0 ? " " + Short(F(r, 11), 300) : "")}";
            lines[F(r, 0)] = line;
            rows.Add((listed, line));
        }
        foreach (var r in alt)
            if (r.Length >= 4 && lines.TryGetValue(F(r, 0), out var line))
                rows.Add((F(r, 3), line + $" Also known as {F(r, 3)}."));
        return rows;
    }

    static List<string[]> Csv(string text)
    {
        var rows = new List<string[]>();
        foreach (var raw in text.Split('\n'))
        {
            var fields = new List<string>();
            var cell = new StringBuilder();
            bool quoted = false;
            foreach (var ch in raw.TrimEnd('\r'))
            {
                if (ch == '"')
                    quoted = !quoted;
                else if (ch == ',' && !quoted)
                {
                    fields.Add(cell.ToString());
                    cell.Clear();
                }
                else
                    cell.Append(ch);
            }
            fields.Add(cell.ToString());
            if (fields.Count > 1)
                rows.Add(fields.ToArray());
        }
        return rows;
    }

    // ---- Nonprofits ------------------------------------------------------------------

    /// <summary>US nonprofits and their IRS Form 990 finances, from ProPublica's Nonprofit Explorer.</summary>
    public static async Task<List<Finding>> Nonprofits(string name, CancellationToken ct)
    {
        JsonNode json;
        try
        {
            json = await Json("https://projects.propublica.org/nonprofits/api/v2/search.json?q=" + E(name), ct);
        }
        catch (HttpRequestException e) when (e.Message.Contains("404"))
        {
            return [];
        }
        var rows = new List<(string, RecordFact[])>();
        foreach (var o in (json["organizations"]?.AsArray() ?? []).Take(5))
        {
            var org = Title(S(o?["name"]));
            var ein = S(o?["ein"]);
            var line = $"{org} (EIN {S(o?["strein"])}) is a nonprofit in {Title(S(o?["city"]))}, {S(o?["state"])}. projects.propublica.org/nonprofits/organizations/{ein}";
            if (rows.Count < 2)
            {
                try
                {
                    var detail = await Json($"https://projects.propublica.org/nonprofits/api/v2/organizations/{ein}.json", ct);
                    foreach (var f in (detail["filings_with_data"]?.AsArray() ?? []).Take(3))
                        line += $" Tax year {S(f?["tax_prd_yr"])}: revenue {Money(f?["totrevenue"])}, expenses {Money(f?["totfuncexpns"])}, assets {Money(f?["totassetsend"])}.";
                }
                catch (HttpRequestException) { }
            }
            rows.Add((line, []));
        }
        return rows.Count == 0
            ? []
            : [Sheet($"Nonprofit filings: {name}", "https://projects.propublica.org/nonprofits/search?q=" + E(name), $"{rows.Count} organizations", "ProPublica Nonprofit Explorer (IRS Form 990)", rows)];
    }

    // ---- Government ------------------------------------------------------------------

    /// <summary>Federal Register rules and notices, and regulations.gov dockets.</summary>
    public static async Task<List<Finding>> Rules(string query, string key, CancellationToken ct)
    {
        var found = new List<Finding>();
        var fr = await Json(
            "https://www.federalregister.gov/api/v1/documents.json?per_page=6&order=relevance&fields%5B%5D=title&fields%5B%5D=type&fields%5B%5D=abstract&fields%5B%5D=html_url&fields%5B%5D=publication_date&fields%5B%5D=agencies&conditions%5Bterm%5D=" + E(query),
            ct
        );
        foreach (var d in fr["results"]?.AsArray() ?? [])
        {
            var agencies = string.Join(", ", (d?["agencies"]?.AsArray() ?? []).Select(a => S(a?["name"])).Where(a => a.Length > 0));
            var body = $"{S(d?["type"])} published in the Federal Register on {S(d?["publication_date"])} by {agencies}.\n{S(d?["abstract"])}";
            found.Add(new(S(d?["title"]), S(d?["html_url"]), Short(S(d?["abstract"]), 200), S(d?["publication_date"]), "Federal Register", body));
        }
        try
        {
            var regs = await Json($"https://api.regulations.gov/v4/documents?filter%5BsearchTerm%5D={E(query)}&page%5Bsize%5D=5&sort=-postedDate&api_key={Key(key)}", ct);
            foreach (var d in regs["data"]?.AsArray() ?? [])
            {
                var a = d?["attributes"];
                found.Add(new(S(a?["title"]), "https://www.regulations.gov/document/" + S(d?["id"]), $"{S(a?["documentType"])} in docket {S(a?["docketId"])} ({S(a?["agencyId"])})", S(a?["postedDate"]) is { Length: >= 10 } p ? p[..10] : "", "regulations.gov"));
            }
        }
        catch (HttpRequestException) { }
        return found;
    }

    /// <summary>
    /// GovInfo: court opinions (courts) or congressional hearings, reports, bills, the
    /// Congressional Record and GAO reports (government).
    /// </summary>
    public static async Task<List<Finding>> GovInfo(string query, bool courts, string key, CancellationToken ct)
    {
        var q = courts ? $"{query} collection:USCOURTS" : query;
        var json = await PostJson(
            "https://api.govinfo.gov/search?api_key=" + Key(key),
            new { query = q, pageSize = 10, offsetMark = "*", sorts = new[] { new { field = "score", sortOrder = "DESC" } } },
            ct
        );
        var found = new List<Finding>();
        foreach (var r in json["results"]?.AsArray() ?? [])
        {
            var collection = S(r?["collectionCode"]);
            if (!courts && collection == "USCOURTS")
                continue;
            var package = S(r?["packageId"]);
            var granule = S(r?["granuleId"]);
            var url = $"https://www.govinfo.gov/content/pkg/{package}/pdf/{(granule.Length > 0 ? granule : package)}.pdf";
            var author = string.Join(", ", (r?["governmentAuthor"]?.AsArray() ?? []).Select(a => S(a)));
            found.Add(new(S(r?["title"]), url, $"{Collection(collection)}{(author.Length > 0 ? " · " + author : "")}", S(r?["dateIssued"]), "GovInfo"));
        }
        return found;
    }

    static string Collection(string code) =>
        code switch
        {
            "USCOURTS" => "Federal court opinion",
            "CHRG" => "Congressional hearing",
            "CRPT" => "Congressional report",
            "CREC" => "Congressional Record",
            "BILLS" => "Bill",
            "PLAW" => "Public law",
            "GAOREPORTS" => "GAO report",
            "FR" => "Federal Register",
            "CFR" => "Code of Federal Regulations",
            "CPRT" => "Committee print",
            _ => code,
        };

    // ---- Documents, papers and history -----------------------------------------------

    /// <summary>Public documents on DocumentCloud and texts in the Internet Archive.</summary>
    public static async Task<List<Finding>> Documents(string query, CancellationToken ct)
    {
        var found = new List<Finding>();
        try
        {
            var dc = await Json("https://api.www.documentcloud.org/api/documents/search/?per_page=8&q=" + E(query), ct);
            foreach (var d in dc["results"]?.AsArray() ?? [])
                found.Add(
                    new(
                        S(d?["title"]),
                        S(d?["canonical_url"]),
                        $"{S(d?["page_count"])} pages{(S(d?["source"]).Length > 0 ? " · " + S(d?["source"]) : "")}. {Short(S(d?["description"]), 220)}",
                        S(d?["created_at"]) is { Length: >= 10 } c ? c[..10] : "",
                        "DocumentCloud"
                    )
                );
        }
        catch (HttpRequestException) { }
        try
        {
            var ia = await Json(
                "https://archive.org/advancedsearch.php?rows=6&output=json&fl%5B%5D=identifier&fl%5B%5D=title&fl%5B%5D=date&fl%5B%5D=description&q=" + E($"({query}) AND mediatype:texts"),
                ct
            );
            foreach (var d in ia["response"]?["docs"]?.AsArray() ?? [])
                found.Add(
                    new(
                        S(d?["title"]),
                        "https://archive.org/details/" + S(d?["identifier"]),
                        Short(Wire.Plain(S(d?["description"] is JsonArray arr ? At(arr, 0) : d?["description"])), 220),
                        S(d?["date"]) is { Length: >= 10 } t ? t[..10] : "",
                        "Internet Archive"
                    )
                );
        }
        catch (HttpRequestException) { }
        return found;
    }

    /// <summary>
    /// Research papers from OpenAlex, with their abstracts kept as sources, plus PubMed and
    /// arXiv titles to open.
    /// </summary>
    public static async Task<List<Finding>> Papers(string query, CancellationToken ct)
    {
        var found = new List<Finding>();
        try
        {
            var oa = await Json(
                "https://api.openalex.org/works?per-page=6&select=id,doi,title,publication_date,authorships,primary_location,abstract_inverted_index&search=" + E(query),
                ct
            );
            foreach (var w in oa["results"]?.AsArray() ?? [])
            {
                var authors = (w?["authorships"]?.AsArray() ?? []).Take(4).Select(a => S(a?["author"]?["display_name"])).Where(a => a.Length > 0).ToList();
                var venue = S(w?["primary_location"]?["source"]?["display_name"]);
                var doi = S(w?["doi"]);
                var abstractText = Abstract(w?["abstract_inverted_index"]);
                var body = $"{string.Join(", ", authors)}{(authors.Count > 0 ? ". " : "")}{(venue.Length > 0 ? venue + ", " : "")}{S(w?["publication_date"])}.\n{abstractText}";
                found.Add(new(S(w?["title"]), doi.StartsWith("http") ? doi : S(w?["id"]), Short(abstractText, 200), S(w?["publication_date"]), "OpenAlex", abstractText.Length > 0 ? body : ""));
            }
        }
        catch (HttpRequestException) { }
        try
        {
            var ids = await Json("https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esearch.fcgi?db=pubmed&retmode=json&retmax=5&term=" + E(query), ct);
            var list = (ids["esearchresult"]?["idlist"]?.AsArray() ?? []).Select(S).Where(x => x.Length > 0).ToList();
            if (list.Count > 0)
            {
                var sum = await Json("https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esummary.fcgi?db=pubmed&retmode=json&id=" + string.Join(",", list), ct);
                foreach (var id in list)
                {
                    var d = sum["result"]?[id];
                    found.Add(new(S(d?["title"]), $"https://pubmed.ncbi.nlm.nih.gov/{id}/", $"{S(d?["fulljournalname"])} · {S(d?["sortfirstauthor"])}", S(d?["sortpubdate"]) is { Length: >= 10 } p ? p[..10].Replace('/', '-') : "", "PubMed"));
                }
            }
        }
        catch (HttpRequestException) { }
        try
        {
            var xml = XDocument.Parse(await Get("https://export.arxiv.org/api/query?max_results=4&search_query=" + E("all:" + query), ct));
            XNamespace atom = "http://www.w3.org/2005/Atom";
            foreach (var e in xml.Descendants(atom + "entry"))
                found.Add(
                    new(
                        Regex.Replace(e.Element(atom + "title")?.Value ?? "", @"\s+", " ").Trim(),
                        e.Element(atom + "id")?.Value ?? "",
                        Short(Regex.Replace(e.Element(atom + "summary")?.Value ?? "", @"\s+", " ").Trim(), 200),
                        (e.Element(atom + "published")?.Value ?? "") is { Length: >= 10 } p ? p[..10] : "",
                        "arXiv"
                    )
                );
        }
        catch (Exception e) when (e is HttpRequestException or System.Xml.XmlException) { }
        return found.Where(f => f.Title.Length > 0 && f.Url.StartsWith("http")).ToList();
    }

    static string Abstract(JsonNode? index)
    {
        if (index is not JsonObject words)
            return "";
        var placed = new SortedDictionary<int, string>();
        foreach (var (word, at) in words)
            foreach (var p in at?.AsArray() ?? [])
                placed[p!.GetValue<int>()] = word;
        return string.Join(" ", placed.Values);
    }

    /// <summary>Historic American newspapers, 1756–1963, from the Library of Congress.</summary>
    public static async Task<List<Finding>> History(string query, CancellationToken ct)
    {
        var json = await Json("https://www.loc.gov/collections/chronicling-america/?fo=json&c=8&at=results&q=" + E(query), ct);
        var found = new List<Finding>();
        foreach (var r in json["results"]?.AsArray() ?? [])
        {
            var text = Regex.Replace(S(At(r?["description"], 0)), @"\s+", " ").Trim();
            var paper = S(At(r?["partof_title"], 0)) is { Length: > 0 } t ? t : S(r?["title"]);
            var url = S(r?["id"]);
            if (url.Length == 0)
                continue;
            var named = CultureInfo.InvariantCulture.TextInfo.ToTitleCase(paper);
            found.Add(new($"{named}, {S(r?["date"])}", url, Short(text, 220), S(r?["date"]), "Library of Congress, Chronicling America", text.Length > 80 ? $"{named}, {S(r?["date"])} (newspaper page text, read by machine):\n{text}" : ""));
        }
        return found;
    }

    // ---- Relationships ---------------------------------------------------------------

    static readonly Dictionary<int, string> littleSis = new()
    {
        [1] = "works_for",
        [2] = "member_of",
        [3] = "member_of",
        [4] = "related_to",
        [5] = "donated_to",
        [6] = "paid",
        [7] = "lobbied",
        [8] = "associate_of",
        [9] = "associate_of",
        [10] = "owns",
        [11] = "part_of",
        [12] = "other",
    };

    // Wikidata properties that tie parties together, and the fact each states.
    static readonly (string Property, string Relation, bool Reverse, string From, string To)[] wikiTies =
    [
        ("P108", "works_for", false, "person", "organization"),
        ("P39", "works_for", false, "person", "thing"),
        ("P463", "member_of", false, "thing", "organization"),
        ("P102", "member_of", false, "person", "organization"),
        ("P127", "owns", true, "thing", "thing"),
        ("P1830", "owns", false, "thing", "thing"),
        ("P749", "owns", true, "organization", "organization"),
        ("P355", "owns", false, "organization", "organization"),
        ("P112", "founded", true, "person", "organization"),
        ("P169", "leads", true, "person", "organization"),
        ("P488", "leads", true, "person", "organization"),
        ("P3320", "member_of", true, "person", "organization"),
        ("P26", "related_to", false, "person", "person"),
        ("P40", "related_to", false, "person", "person"),
        ("P22", "related_to", false, "person", "person"),
        ("P25", "related_to", false, "person", "person"),
        ("P3373", "related_to", false, "person", "person"),
        ("P1038", "related_to", false, "person", "person"),
        ("P69", "member_of", false, "person", "organization"),
    ];

    /// <summary>
    /// Documented relationships of a person or organization: LittleSis (board seats, jobs,
    /// donations, family, ownership) and Wikidata, in both directions.
    /// </summary>
    public static async Task<List<Finding>> Ties(string name, string context, CancellationToken ct)
    {
        var found = new List<Finding>();
        try
        {
            var search = await Json("https://littlesis.org/api/entities/search?q=" + E(name), ct);
            var entity = (search["data"]?.AsArray() ?? [])
                .FirstOrDefault(e => Desk.NameKey(S(e?["attributes"]?["name"])) == Desk.NameKey(name));
            if (entity != null)
            {
                var id = S(entity["id"]);
                var label = S(entity["attributes"]?["name"]);
                var rel = await Json($"https://littlesis.org/api/entities/{id}/relationships", ct);
                var rows = new List<(string, RecordFact[])>();
                foreach (var r in (rel["data"]?.AsArray() ?? []).Take(60))
                {
                    var a = r?["attributes"];
                    var first = Party(S(r?["entity"]));
                    var second = Party(S(r?["related"]));
                    if (first.Name.Length == 0 || second.Name.Length == 0)
                        continue;
                    var when = string.Join("–", new[] { S(a?["start_date"]), S(a?["end_date"]) }.Where(x => x.Length > 0));
                    var amount = Money(a?["amount"]);
                    var line = Regex.Replace(S(a?["description"]), @"\s+", " ").Trim().TrimEnd('.')
                        + (amount.Length > 0 ? $", {amount}" : "") + (when.Length > 0 ? $" ({when})" : "") + ".";
                    var relation = littleSis.GetValueOrDefault(a?["category_id"]?.GetValue<int>() ?? 12, "other");
                    rows.Add((line, [new(first.Name, first.Kind, relation, second.Name, second.Kind, S(a?["start_date"]), line)]));
                }
                if (rows.Count > 0)
                    found.Add(Sheet($"Relationships on LittleSis: {label}", $"https://littlesis.org/entities/{id}", $"{rows.Count} relationships", "LittleSis (CC BY-SA 4.0)", rows, S(entity["attributes"]?["blurb"])));
            }
        }
        catch (HttpRequestException) { }
        try
        {
            if (await Match(name, context, ct) is { } who)
            {
                var values = string.Join(" ", wikiTies.Select(t => "wdt:" + t.Property).Distinct());
                var sparql =
                    $"SELECT ?p ?s ?sLabel ?o ?oLabel WHERE {{ VALUES ?p {{ {values} }} {{ wd:{who.Id} ?p ?o . BIND(wd:{who.Id} AS ?s) }} UNION {{ ?s ?p wd:{who.Id} . BIND(wd:{who.Id} AS ?o) }} SERVICE wikibase:label {{ bd:serviceParam wikibase:language \"en\". }} }} LIMIT 80";
                var json = await Json("https://query.wikidata.org/sparql?format=json&query=" + E(sparql), ct);
                var rows = new List<(string, RecordFact[])>();
                foreach (var b in json["results"]?["bindings"]?.AsArray() ?? [])
                {
                    var property = S(b?["p"]?["value"]).Split('/').Last();
                    var tie = wikiTies.FirstOrDefault(t => t.Property == property);
                    string s = S(b?["sLabel"]?["value"]), o = S(b?["oLabel"]?["value"]);
                    if (tie.Property == null || s.Length == 0 || o.Length == 0 || Regex.IsMatch(s + o, @"^Q\d+|\bQ\d+$"))
                        continue;
                    var (from, to) = tie.Reverse ? (o, s) : (s, o);
                    var line = $"{from} {Facts.Phrase(tie.Relation)} {to} (Wikidata {property}).";
                    rows.Add((line, [new(from, tie.From, tie.Relation, to, tie.To, "", line)]));
                }
                if (rows.Count > 0)
                    found.Add(Sheet($"Relationships on Wikidata: {who.Label}", who.Url, $"{rows.Count} relationships", "Wikidata (CC0)", rows.DistinctBy(r => r.Item1).ToList(), who.Description));
            }
        }
        catch (Exception e) when (e is HttpRequestException or InvalidDataException) { }
        return found;
    }

    static (string Name, string Kind) Party(string url)
    {
        var m = Regex.Match(url, @"/(person|org)/\d+-([^/?#]+)");
        return m.Success ? (Uri.UnescapeDataString(m.Groups[2].Value).Replace('_', ' '), m.Groups[1].Value == "person" ? "person" : "organization") : ("", "");
    }
}
