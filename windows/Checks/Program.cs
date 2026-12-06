using Newsroom;

[assembly: System.Runtime.Versioning.SupportedOSPlatform("windows")]

// Same number and date formatting on every OS (shared/spec/decisions.md).
System.Globalization.CultureInfo.DefaultThreadCurrentCulture = System.Globalization.CultureInfo.GetCultureInfo("en-US");
System.Globalization.CultureInfo.CurrentCulture = System.Globalization.CultureInfo.GetCultureInfo("en-US");
// Authoring a pack: `--pack <folder>` reads one pack from disk (packs.md 3) and runs every pattern
// and breaker on its fixture, printing what each gives. With `--fix` the fixtures' `expect` is
// rewritten from what was found, to be read over by the author. Not one of the checks.
if (args.Contains("--pack"))
{
    var folder = args[Array.IndexOf(args, "--pack") + 1];
    var fix = args.Contains("--fix");
    var indented = new System.Text.Json.JsonSerializerOptions { WriteIndented = true, Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping };
    var pack = Packs.Read(name =>
    {
        var path = Path.Combine(folder, name.Replace('/', Path.DirectorySeparatorChar));
        return File.Exists(path) ? File.ReadAllBytes(path) : null;
    });
    Console.WriteLine($"{pack.Id}: {pack.Sets.Sum(s => s.Patterns.Count)} patterns, {pack.Breakers.Count} breakers, {pack.Domains.Count} domains, {pack.Lenses.Count} lenses");
    var bad = 0;
    foreach (var set in pack.Sets)
        foreach (var pattern in set.Patterns)
        {
            if (pattern.Fixture == "")
            {
                Console.WriteLine($"FAIL {pattern.Id}: no fixture");
                bad++;
                continue;
            }
            var path = Path.Combine(folder, "fixtures", pattern.Fixture.Replace('/', Path.DirectorySeparatorChar));
            var fixture = System.Text.Json.Nodes.JsonNode.Parse(File.ReadAllText(path))!;
            var facts = FixtureFacts(fixture).Where(f => f.Modality != "not").ToList();
            var context = Connections.Context(
                facts,
                fixture["case"]!.AsArray().Select(n => n!.GetValue<long>()).ToHashSet(),
                fixture["board"]!.AsArray().Select(n => n!.GetValue<long>()).ToHashSet(),
                facts.Select(f => f.Source).Distinct().ToDictionary(id => id, id => "source " + id),
                [],
                null
            );
            var fine = fixture["fine"]?.AsObject().ToDictionary(p => long.Parse(p.Key), p => p.Value!.ToString()) ?? [];
            context.Fine = id => fine.GetValueOrDefault(id, "");
            var got = Patterns.Run(set, pattern, context).ToList();
            var intend = fixture["intend"]?.AsArray().Select(n => n!.ToString()).ToList() ?? [];
            var expect = fixture["expect"]!.AsArray();
            var same = got.Count == expect.Count
                && got.Zip(expect).All(x => x.First.Signature == x.Second!["signature"]!.ToString() && x.First.Title == x.Second!["title"]!.ToString()
                    && x.First.Score == x.Second!["score"]!.GetValue<double>());
            var meant = got.Select(l => l.Signature).SequenceEqual(intend);
            Console.WriteLine($"{(same && meant ? "PASS" : meant ? "DIFF" : "FAIL")} {pattern.Id}{(meant ? "" : "  (found is not what `intend` lists)")}");
            foreach (var l in got)
                Console.WriteLine($"     {l.Signature} | {l.Title} | {l.Score}");
            if (!same || !meant)
                bad++;
            if (fix && !same && meant)
            {
                fixture["expect"] = new System.Text.Json.Nodes.JsonArray(got.Select(l => (System.Text.Json.Nodes.JsonNode)new System.Text.Json.Nodes.JsonObject
                {
                    ["signature"] = l.Signature,
                    ["title"] = l.Title,
                    ["score"] = l.Score,
                }).ToArray());
                File.WriteAllText(path, fixture.ToJsonString(indented) + "\n");
                Console.WriteLine("     expect rewritten");
            }
        }
    foreach (var b in pack.Breakers)
    {
        var path = Path.Combine(folder, "fixtures", "breakers", b.Id + ".json");
        if (!File.Exists(path))
        {
            Console.WriteLine($"FAIL {b.Id}: no fixture");
            bad++;
            continue;
        }
        var fixture = System.Text.Json.Nodes.JsonNode.Parse(File.ReadAllText(path))!;
        var all = FixtureFacts(fixture);
        var context = Connections.Context(
            all.Where(f => f.Modality != "not").ToList(),
            fixture["case"]!.AsArray().Select(n => n!.GetValue<long>()).ToHashSet(),
            [],
            all.Select(f => f.Source).Distinct().ToDictionary(id => id, id => "source " + id),
            [],
            null
        );
        var sources = fixture["sources"]!.AsArray().ToDictionary(
            n => n!["id"]!.GetValue<long>(),
            n => new Breakers.Source(n!["id"]!.GetValue<long>(), n["title"]!.ToString(), n["url"]!.ToString(), n["date"]!.ToString(), n["confidential"]!.GetValue<bool>()));
        var fine = fixture["fine"]!.AsObject().ToDictionary(p => long.Parse(p.Key), p => p.Value!.ToString());
        context.Fine = id => fine.GetValueOrDefault(id, "");
        var evidence = new Breakers.Evidence(all, sources, id => fine.GetValueOrDefault(id, ""), []);
        var links = fixture["links"]!.AsArray();
        var expect = fixture["expect"]!.AsArray();
        var intend = fixture["intend"]?.AsArray().Select(n => n!.GetValue<int>()).ToList() ?? [];
        var lines = links.Select((l, i) =>
        {
            var ids = l!["facts"]!.AsArray().Select(x => x!.GetValue<long>()).ToArray();
            var link = new Link(0, 0, l["kind"]!.ToString(), "fixture:" + i, "", "", ids, 1, "new", "", l["pattern"]!.ToString());
            return Breakers.Lines(b, link, ids.Select(id => evidence.ById[id]).ToList(), context, evidence);
        }).ToList();
        var same = lines.Count == expect.Count && lines.Zip(expect).All(x => x.First.SequenceEqual(x.Second!.AsArray().Select(v => v!.ToString())));
        var meant = lines.Select(l => l.Count).SequenceEqual(intend);
        Console.WriteLine($"{(same && meant ? "PASS" : meant ? "DIFF" : "FAIL")} {b.Id}{(meant ? "" : "  (lines per link are not what `intend` lists)")}");
        for (var i = 0; i < lines.Count; i++)
            Console.WriteLine($"     link {i}: [{string.Join(" | ", lines[i])}]");
        if (!same || !meant)
            bad++;
        if (fix && !same && meant)
        {
            fixture["expect"] = new System.Text.Json.Nodes.JsonArray(lines.Select(l => (System.Text.Json.Nodes.JsonNode)new System.Text.Json.Nodes.JsonArray(l.Select(v => (System.Text.Json.Nodes.JsonNode)v).ToArray())).ToArray());
            File.WriteAllText(path, fixture.ToJsonString(indented) + "\n");
            Console.WriteLine("     expect rewritten");
        }
    }
    Console.WriteLine(bad == 0 ? "Pack is sound." : $"{bad} to fix.");
    Environment.ExitCode = bad == 0 ? 0 : 1;
    return;
}
var root = Path.Combine(Path.GetTempPath(), "redstring-check-" + Guid.NewGuid());
using var timeout = new CancellationTokenSource(TimeSpan.FromMinutes(15));
var ct = timeout.Token;
try
{
    using (var db = new Desk(root))
    {
        var rows = Wire.Parse(
            """<rss><channel><item><title>Rivergate bridge reopens after inspection</title><link>https://gazette.example/bridge</link><description>The Rivergate bridge reopened on Tuesday after inspectors completed a structural review.</description></item></channel></rss>""",
            "https://gazette.example/rss"
        );
        var a = rows.Single();
        Check(
            Gguf.Quant("Qwen3-8B-UD-Q4_K_XL") == "UD-Q4_K_XL"
                && Gguf.Quant("gemma-BF16") == "BF16"
                && Gguf.Quant("Inkling-2-Mini-IQ4_NL") == "IQ4_NL",
            "Quantization names"
        );
        Check(db.AddArticle(a.Title, a.Url, a.Body, a.Date), "RSS ingest");
        Check(
            !db.AddArticle(a.Title, a.Url + "#top", a.Body, a.Date),
            "Canonical URL deduplication"
        );
        var atom = Wire.Parse(
                """<feed xmlns="http://www.w3.org/2005/Atom"><entry><title>Inspection clears Rivergate crossing</title><link href="https://journal.example/inspection"/><summary>City engineers released the bridge inspection report on Monday.</summary></entry></feed>""",
                "https://journal.example/atom"
            )
            .Single();
        db.AddArticle(atom.Title, atom.Url, atom.Body, atom.Date);
        Check(
            Newsroom.Index.Leads(db.Articles()).Any(l => l.Sources.Length == 2),
            "Cross-publisher lead"
        );
        var src = db.Articles().Single(r => r.Url == a.Url);
        Draft draft = new(
            "Bridge review",
            "Inspectors completed the review.",
            [new("The bridge reopened.", src.Id, "The Rivergate bridge reopened on Tuesday")],
            "When is the next inspection?"
        );
        Reject(() =>
            db.SaveDraft(
                draft with
                {
                    Claims = [new("Unsupported", src.Id, "An invented quotation")],
                },
                "fixture",
                [src]
            )
        );
        var id = db.SaveDraft(draft, "fixture", [src]);
        Reject(() => db.Transition(id, "Published"));
        db.Review(id, "Reviewed copies", Desk.ChecklistDone);
        db.SaveMeta(id, new CaseMeta { People = [new("A. Person", "Engineer", "pending")] });
        Reject(() => db.Transition(id, "Published"));
        db.SaveMeta(
            id,
            new CaseMeta
            {
                People = [new("A. Person", "Engineer", "cleared")],
                States = ["verified"],
            }
        );
        Check(db.Cases().Single().FactCheck == 100, "Claim rulings persist");
        db.Revise(db.Cases().Single(), "Bridge review", "Revised.", "Next?", ["It reopened."]);
        Check(
            db.Cases().Single() is { FactCheck: 0, Checks: 0, Meta.People.Length: 1 },
            "Revision clears rulings and checks, keeps people"
        );
        db.Review(id, "Reviewed copies", Desk.ChecklistDone);
        db.Transition(id, "Published");
        Check(db.Cases().Single().Status == "Published", "Editorial publication gate");
        Check(
            System.Text.Json.JsonSerializer.Deserialize<Draft>(
                """{"Title":"T","Summary":"S","Claims":[],"OpenQuestion":"Q"}"""
            ) is { Subjects: null },
            "Drafts saved before subjects still open"
        );
        var named = Investigator.Subjects(
            draft with
            {
                Subjects =
                [
                    new("Rivergate bridge", "place", "The crossing"),
                    new("Invented Person", "person", "Never in the sources"),
                    new("rivergate BRIDGE", "place", "Duplicate"),
                    new("Inspectors", "robot", ""),
                ],
            },
            [src]
        );
        Check(
            named.Length == 2
                && named[0].Name == "Rivergate bridge"
                && named[1] is { Name: "Inspectors", Kind: "thing" },
            "Subjects must be named in the evidence"
        );
        var grounded = Investigator.Ground(
            draft with
            {
                Claims =
                [
                    new("Exact", src.Id, "The Rivergate bridge reopened on Tuesday"),
                    new("Curly and spaced", src.Id, "“the  Rivergate bridge reopened on tuesday”"),
                    new("Paraphrased", src.Id, "inspectors completed the structural review of the bridge"),
                    new("Invented", src.Id, "The mayor resigned over budget fraud allegations"),
                ],
            },
            [src]
        );
        Check(
            grounded.Claims.Length == 2
                && grounded.Claims[1].Quote.StartsWith("The Rivergate bridge reopened on Tuesday after inspectors")
                && db.SaveDraft(grounded, "fixture", [src]) > 0,
            "Quotations are held to the sources word for word"
        );
        db.AddFigure(id, "Rivergate bridge", "place", "The crossing");
        db.AddFigure(id, "Rivergate bridge", "place", "");
        db.SetPicture(id, "Rivergate bridge", "C:/nowhere.jpg", new("u", "t", "Bridge", "A. Photographer", "CC BY-SA 4.0", "https://commons.example/p", "Wikimedia Commons"), false);
        var pinned = db.Figures(id).Single();
        db.ConfirmFigure(id, "Rivergate bridge");
        Check(
            pinned is { Role: "The crossing", Credit: "A. Photographer", Confirmed: false }
                && db.Figures(id).Single().Confirmed,
            "Board subjects keep picture credits"
        );
        db.RemoveFigure(id, "Rivergate bridge");
        var kept = db.Keep("Page", "https://records.example/a#x", "short", "2026-01-01");
        var again = db.Keep("Page", "https://records.example/a", "a much longer reading of the page", "2026-01-01");
        Check(
            kept.Id == again.Id && again.Body.StartsWith("a much"),
            "Researched pages become citable sources"
        );
        var ddg = Research.ParseDuckDuckGo(
            """
            <div class="result results_links"><a rel="nofollow" class="result__a" href="https://records.example/filing">Filing &amp; record</a>
            <a class="result__snippet" href="https://records.example/filing">The <b>county</b> filing.</a></div>
            <div class="result"><a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fnews.example%2Fstory&amp;rut=1">Story</a></div>
            <div class="result result--ad"><a class="result__a" href="https://duckduckgo.com/y.js?ad=1">Ad</a></div>
            """
        );
        Check(
            ddg.Count == 2
                && ddg[0] is { Title: "Filing & record", Snippet: "The county filing." }
                && ddg[1].Url == "https://news.example/story",
            "Web search results parse"
        );
        Check(
            !Research.Public(System.Net.IPAddress.Parse("127.0.0.1"))
                && !Research.Public(System.Net.IPAddress.Parse("192.168.1.10"))
                && !Research.Public(System.Net.IPAddress.Parse("10.2.3.4"))
                && !Research.Public(System.Net.IPAddress.Parse("169.254.169.254"))
                && !Research.Public(System.Net.IPAddress.Parse("::1"))
                && !Research.Public(System.Net.IPAddress.Parse("fd00::1"))
                && Research.Public(System.Net.IPAddress.Parse("93.184.216.34")),
            "Research cannot reach this PC or the local network"
        );
        Check(
            Research.Sniff([0xFF, 0xD8, 0xFF, 0xE0, 0, 0, 0, 0, 0, 0, 0, 0]) == ".jpg"
                && Research.Sniff(System.Text.Encoding.ASCII.GetBytes("<html><body>nope")) == null,
            "Only real pictures are saved"
        );
        Check(
            Research.Fits("Flint River", "river in Michigan, United States", "Flint River", "lead in Flint, Michigan's water")
                && !Research.Fits("Flint River", "river in Georgia, United States", "Flint River", "lead in Flint, Michigan's water")
                && Research.Fits("Flint", "city in Genesee County, Michigan, United States", "Flint, Michigan", "water crisis")
                && !Research.Fits("Rick Snyder", "American politician", "Rick Snyder", "a bakery owner in Lyon"),
            "Pictures must be of the subject in the story, not a namesake"
        );
        var lite = Research.ParseDuckDuckGoLite(
            """
            <tr><td><a rel="nofollow" href="https://records.example/filing" class='result-link'>Filing &amp; record</a></td></tr>
            <tr><td class='result-snippet'>The <b>county</b> filing.</td></tr>
            <tr><td><a rel="nofollow" href="https://duckduckgo.com/y.js?ad=1" class='result-link'>Ad</a></td></tr>
            """
        );
        Check(
            lite.Count == 1 && lite[0] is { Title: "Filing & record", Snippet: "The county filing.", Site: "records.example" },
            "Backup web search results parse"
        );
        Check(
            Investigator.Repeats("web flint lead water", ["web flint lead water"])
                && Investigator.Repeats("web crisis flint lead water", ["web flint lead water"])
                && !Investigator.Repeats("web emails governor", ["web flint lead water"])
                && !Investigator.Repeats("news flint lead water", ["web flint lead water"])
                && !Investigator.Repeats("open https://b.example/x", ["open https://a.example/x"]),
            "Reworded repeat searches are caught"
        );
        db.AddFigure(id, "Harbor Authority", "organization", "Owns the bridge");
        db.SetPicture(id, "Harbor Authority", "C:/nowhere.jpg", new("u", "t", "Some other agency", "X", "CC BY 4.0", "https://openverse.example/p", "Openverse · Flickr"), false);
        db.AddFigure(id, "Mara Quist", "person", "Inspector");
        db.SetPicture(id, "Mara Quist", "C:/nowhere.jpg", new("u", "t", "Mara Quist", "X", "CC0", "https://commons.example/q", "Wikidata · inspector"), false);
        db.AddFigure(id, "Old Mill", "place", "");
        db.SetPicture(id, "Old Mill", "C:/nowhere.jpg", new("u", "t", "Unrelated", "X", "CC0", "https://commons.example/m", "Openverse"), true);
        Check(
            db.RecheckPictures() == 1
                && db.Figures(id).Single(f => f.Name == "Harbor Authority").File == ""
                && db.Figures(id).Single(f => f.Name == "Mara Quist").File.Length > 0
                && db.Figures(id).Single(f => f.Name == "Old Mill").File.Length > 0,
            "Old automatic pictures are held to the current rules"
        );
        foreach (var name in new[] { "Harbor Authority", "Mara Quist", "Old Mill" })
            db.RemoveFigure(id, name);
        await Memory(db, src);
        if (args.Contains("--pictures"))
        {
            var who = args[Array.IndexOf(args, "--pictures") + 1];
            var kind = args[Array.IndexOf(args, "--pictures") + 2];
            if (args.Contains("--rest-wikidata"))
                Research.Rest("www.wikidata.org", TimeSpan.FromMinutes(5));
            var problems = new List<string>();
            foreach (var p in await Research.Pictures(who, kind, args[Array.IndexOf(args, "--pictures") + 3], ct, problems))
                Console.WriteLine($"{p.Origin} | {p.Title} | {p.License} | ranked {Research.Ranked([p], kind, who, args[Array.IndexOf(args, "--pictures") + 3]).Any()}");
            Console.WriteLine("problems: " + string.Join(" / ", problems));
            if (args.Contains("--rest-wikidata"))
                return;
            var e = await Research.Profile(who, ct);
            Console.WriteLine($"entity {e?.Id} {e?.Label} | {e?.Description} | image {e?.Image}");
            foreach (var p in await Research.Pictures(who, kind, args.Length > Array.IndexOf(args, "--pictures") + 3 ? args[Array.IndexOf(args, "--pictures") + 3] : "", ct))
            {
                Console.WriteLine($"{p.Origin} | {p.Title} | {p.License} | {p.Credit} | {p.Thumb}");
                try { Console.WriteLine("  saved " + await Research.Download(p, root, ct)); }
                catch (Exception x) { Console.WriteLine("  download failed: " + x.Message); }
            }
        }
        if (args.Contains("--records"))
        {
            async Task Show(string name, Func<Task<List<Finding>>> run)
            {
                try
                {
                    var found = await run();
                    var first = found.FirstOrDefault();
                    var line = first == null ? "" : first.Body.Length > 0 ? string.Join(" / ", first.Body.Split('\n').Take(2)) : first.Summary;
                    Console.WriteLine($"{name}: {found.Count} findings, {found.Sum(f => f.Facts?.Length ?? 0)} facts | {first?.Title} | {first?.Url} | {line}");
                }
                catch (Exception e)
                {
                    Console.WriteLine($"{name}: FAILED {e.GetBaseException().Message}");
                }
            }
            await Show("courts", () => Research.GovInfo("Flint water lead", true, "", ct));
            await Show("government", () => Research.GovInfo("Flint water crisis", false, "", ct));
            await Show("spending", () => Research.Spending("Veolia", ct));
            await Show("donations", () => Research.Donations("Veolia", "", ct));
            await Show("lobbying", () => Research.Lobbying("Veolia", ct));
            await Show("companies", () => Research.Companies("Veolia Environnement", ct));
            await Show("filings", () => Research.Filings("Flint water", ct));
            await Show("offshore", () => Research.Offshore("Mossack Fonseca", ct));
            await Show("sanctions", () => Research.Sanctions("Viktor Bout", root, ct));
            await Show("nonprofits", () => Research.Nonprofits("Flint Community Schools", ct));
            await Show("rules", () => Research.Rules("lead service lines", "", ct));
            await Show("documents", () => Research.Documents("Flint water", ct));
            await Show("history", () => Research.History("Flint river", ct));
            await Show("papers", () => Research.Papers("Flint lead water children", ct));
            await Show("ties", () => Research.Ties("Rick Snyder", "Michigan governor Flint water", ct));
        }
        if (args.Contains("--open"))
        {
            var page = await Research.Open(args[Array.IndexOf(args, "--open") + 1], ct);
            Console.WriteLine($"{page.Title} | {page.Url} | {page.Body.Length} chars | {page.Body[..Math.Min(300, page.Body.Length)]}");
        }
        if (args.Contains("--sources") || args.Contains("--propose"))
        {
            // checks.md §4: look a paste up, or propose a wire for a place, live.
            static void Print(Sources.Lookup l)
            {
                Console.WriteLine($"== {l.Header}");
                foreach (var c in l.Rows)
                    Console.WriteLine(
                        $"[{(c.Checked ? "x" : " ")}] {c.State,-8} {c.Kind,-7} {c.Name} · {c.Detail} · {c.Metric} · {c.Why} · {c.Url}"
                    );
            }
            var lookup = new Sources.Lookup();
            lookup.Changed = () => { };
            var watch = System.Diagnostics.Stopwatch.StartNew();
            if (args.Contains("--sources"))
                await Sources.Resolve(db, args[Array.IndexOf(args, "--sources") + 1], lookup, ["en"], ct);
            else
            {
                var at = Array.IndexOf(args, "--propose");
                var place = Atlas.FindPlaces(args[at + 1]).First();
                var topics = Atlas.Topics.Where(t => args[at + 2].Split(',').Contains(t.Key)).ToList();
                Console.WriteLine($"Beat: {Atlas.Show(place)} · {string.Join(", ", topics.Select(t => t.Label))}");
                await Sources.Propose(db, new([place], topics, ["en"]), lookup, [], ct);
            }
            Print(lookup);
            Console.WriteLine($"{watch.Elapsed.TotalSeconds:0.0}s");
        }
        if (args.Contains("--research"))
        {
            async Task Try(string name, Func<Task<bool>> probe)
            {
                try
                {
                    Check(await probe(), name);
                }
                catch (Exception e)
                {
                    Console.WriteLine($"FAIL {name}: {e.GetBaseException().Message}");
                    Environment.ExitCode = 1;
                }
            }
            await Try("Web search", async () => (await Research.Web("ProPublica nursing home inspections", "", ct)).Count > 3);
            await Try("Worldwide news", async () => (await Research.News("climate", ct)).Count > 0);
            await Try("Open a page", async () => (await Research.Open("https://www.propublica.org/about", ct)).Body.Length > 200);
            await Try("Wikipedia", async () => (await Research.Wikipedia("Flint water crisis", ct))?.Body.Contains("Flint") == true);
            await Try("Wikidata profile", async () =>
            {
                var e = await Research.Profile("Rick Snyder", ct);
                Console.WriteLine("  " + e?.Facts.Replace("\n", "\n  "));
                return e?.Facts.Contains("Governor of Michigan") == true;
            });
            await Try("Domain record", async () => (await Research.Domain("propublica.org", ct)).Body.Contains("Registration"));
            await Try("Archive history", async () => (await Research.Archive("propublica.org", ct)).Contains("First capture"));
            await Try("Place lookup", async () => (await Research.Place("Flint, Michigan", ct)).Contains("43."));
            await Try("Pictures of a place", async () =>
            {
                var found = await Research.Pictures("Golden Gate Bridge", "place", "bridge in San Francisco", ct);
                var best = Research.Best(found, "place", "Golden Gate Bridge", "bridge in San Francisco");
                Console.WriteLine($"  {found.Count} found · best {best?.Title} · {best?.License} · {best?.Credit} · {best?.Origin}");
                if (best == null)
                    return false;
                var file = await Research.Download(best, root, ct);
                return new FileInfo(file).Length > 10_000;
            });
            await Try("Portrait needs a matching description", async () =>
            {
                const string story = "Michigan governor and politician during the Flint water crisis";
                var right = Research.Best(await Research.Pictures("Rick Snyder", "person", story, ct), "person", "Rick Snyder", story);
                var wrong = Research.Best(await Research.Pictures("Rick Snyder", "person", "a bakery owner in Lyon", ct), "person", "Rick Snyder", "a bakery owner in Lyon");
                Console.WriteLine($"  {right?.Title} · {right?.Origin}");
                return right != null && wrong == null;
            });
            await Try("Local addresses refused", async () =>
            {
                try
                {
                    await Research.Open("http://127.0.0.1:8080/", ct);
                    return false;
                }
                catch (HttpRequestException)
                {
                    return true;
                }
            });
        }
        if (args.Contains("--online"))
        {
            var hits = await Models.Search("unsloth", ct);
            Check(hits.Length > 0, "Live Hub search");
            var files = await Models.Files("bartowski/Qwen2.5-1.5B-Instruct-GGUF", ct);
            Check(files.Weights.Length > 0, "Revision, hash and weight sizes");
            Check(await Wire.Refresh(db, Console.WriteLine, ct) > 0, "Live wire intake");
        }
        if (args.Contains("--machine"))
        {
            var m = Machine.Current;
            Console.WriteLine($"{Machine.Arch} {m.Backend} {m.Api} {m.Toolkit} · {m.Ram >> 20} MB RAM");
            foreach (var g in m.Gpus)
                Console.WriteLine($"use {g.Name} · {g.Memory >> 20} MB · integrated {g.Integrated}");
            foreach (var g in m.Unused)
                Console.WriteLine($"skip {g.Name} · {g.Memory >> 20} MB · integrated {g.Integrated}");
            Console.WriteLine(string.Join(", ", Runtimes.For(m).Select(p => p.Name)));
            var cpu = Devices.Cpu();
            Console.WriteLine($"cpu {cpu.Name} | {cpu.Performance}P+{cpu.Efficient}E {cpu.Threads}T | L3 {cpu.Cache >> 20} MB | {string.Join(" ", cpu.Features)} | RAM {Devices.InstalledRam >> 30} GB");
            using var sensors = new Sensors();
            await Task.Delay(1500);
            var reading = sensors.Read();
            Console.WriteLine($"cpu {reading.Cpu:0.0}% ram {reading.RamUsed >> 20}/{reading.RamTotal >> 20} MB");
            foreach (var found in Devices.Adapters())
                Console.WriteLine($"{found.Kind} {found.Name} | luid {found.Luid:x} | {found.Dedicated >> 20} MB own {found.Shared >> 20} MB shared | integrated {found.Integrated} | driver {found.Driver} | {reading.Adapters.GetValueOrDefault(found.Luid)}");
            foreach (var (name, cards) in reading.Nvidia)
                Console.WriteLine($"nvml {name} {string.Join(" ", cards.Select(c => c.ToString()))}");
        }
        if (args.Contains("--embedding"))
        {
            const string repo = "ggml-org/bge-small-en-v1.5-Q8_0-GGUF";
            using var library = new Models(root);
            var weight = (await Models.Files(repo, ct)).Weights.First();
            var path = await library.Install(repo, weight, _ => { }, ct);
            db.Set("embedding", path);
            var matches = await Semantic.Search(db, "bridge inspection", Console.WriteLine, ct);
            Check(
                matches.Any(a => a.Title.Contains("Rivergate")),
                "Verified Hub weight download and local vector retrieval"
            );
        }
        if (args.Contains("--model"))
        {
            var path = args[Array.IndexOf(args, "--model") + 1];
            // A folder that already holds a runtime saves downloading one.
            string Arg(string name, string fallback) =>
                args.Contains(name) ? args[Array.IndexOf(args, name) + 1] : fallback;
            using var models = new Models(Arg("--runtime-root", root));
            // --desk writes the case into an existing app folder, to look at it in the app.
            using var other = args.Contains("--desk") ? new Desk(Arg("--desk", root)) : null;
            var target = other ?? db;
            long generated;
            try
            {
                generated = await new Investigator(target, models).Investigate(
                    Arg("--brief", "Rivergate bridge inspection"),
                    path,
                    line => Console.WriteLine("  > " + line),
                    ct
                );
            }
            finally
            {
                if (args.Contains("--trace"))
                    Console.WriteLine(target.Runs().First().Trace);
            }
            var made = target.Cases().Single(c => c.Id == generated);
            Console.WriteLine($"\n# {made.Draft.Title}\n{made.Draft.Summary}");
            foreach (var claim in made.Draft.Claims)
            {
                var cited = target.Articles().First(a => a.Id == claim.Source);
                Console.WriteLine($"- {claim.Text}\n    “{claim.Quote}” — {cited.Domain}");
            }
            Console.WriteLine("Open question: " + made.Draft.OpenQuestion);
            foreach (var f in target.Figures(generated))
                Console.WriteLine($"subject {f.Kind} {f.Name} ({f.Role}) · picture {(f.HasPicture ? Path.GetFileName(f.File) + " · " + f.Credit + " · " + f.License + " · " + f.Origin : "none")}");
            Console.WriteLine("people " + string.Join(", ", made.Meta.People.Select(p => p.Name)));
            void Connections()
            {
                var (sources, passages, embedded, facts, actors) = target.Holdings();
                Console.WriteLine($"\nmemory: {sources} sources, {passages} passages, {embedded} embedded, {facts} facts, {actors} parties");
                Console.WriteLine($"case facts: {target.FactsFrom(target.CaseSources(generated)).Count}");
                foreach (var l in target.Links(generated))
                    Console.WriteLine($"link {l.Kind} {l.Score:0.00} {l.Title}\n    {l.Detail.Replace("\n", "\n    ")}");
                foreach (var f in target.FollowUps(generated))
                    Console.WriteLine($"follow-up [{f.Status}] {f.Tool}({f.Argument}) — {f.Question}");
            }
            Connections();
            if (args.Contains("--follow"))
            {
                var more = await new Investigator(target, models).FollowUp(generated, path, line => Console.WriteLine("  > " + line), ct);
                Console.WriteLine($"\nfollow-ups found {more} new links");
                Connections();
            }
            Check(made.Draft.Claims.Length > 0, "Live model, tool loop and citation validation");
        }
        if (args.Contains("--trial"))
        {
            string Arg(string name) => args[Array.IndexOf(args, name) + 1];
            using var models = new Models(Arg("--runtime-root")) { Context = 8192 };
            var model = Arg("--trial");
            await models.Ready(model, Console.WriteLine, ct);
            var r = await Trial.Run(models, model, ct);
            Console.WriteLine($"TRIAL {r.Model}: {r.Found}/{r.Total} found, {r.Invented} invented of {r.Facts}, {r.ExactPercent}% exact, {r.Seconds:0.0}s");
            return;
        }
        if (args.Contains("--advisor"))
        {
            var pc = Machine.Current;
            var picks = Advisor.Pick(pc.GpuMemory, pc.Ram, pc.Backend != "cpu" && !pc.SharedMemory);
            foreach (var (tier, family) in picks)
            {
                var found = await Advisor.Resolve(family, ct);
                Console.WriteLine($"{tier}: {family.Name} -> {(found is { } f ? f.Repo + " / " + f.Weight.Name + " " + (f.Weight.Bytes >> 20) + " MB" : "none")}");
                if (args.Contains("--install") && args[Array.IndexOf(args, "--install") + 1] == tier && found is { } pick)
                {
                    using var models = new Models(args[Array.IndexOf(args, "--runtime-root") + 1]) { Context = 8192 };
                    long shown = 0;
                    var file = await models.Install(pick.Repo, pick.Weight, p =>
                    {
                        if (Environment.TickCount64 - shown < 15000) return;
                        shown = Environment.TickCount64;
                        Console.WriteLine($"  {p.Done >> 20} / {p.Total >> 20} MB");
                    }, ct);
                    Console.WriteLine("installed " + file);
                    await models.Ready(file, Console.WriteLine, ct);
                    var r = await Trial.Run(models, file, ct);
                    Console.WriteLine($"TRIAL {r.Model}: {r.Found}/{r.Total} found, {r.Invented} invented of {r.Facts}, {r.ExactPercent}% exact, {r.Seconds:0.0}s");
                }
            }
            return;
        }
        if (args.Contains("--followup-case"))
        {
            string Arg(string name) => args[Array.IndexOf(args, name) + 1];
            using var models = new Models(Arg("--runtime-root"));
            using var target = new Desk(Arg("--desk"));
            var caseNo = long.Parse(Arg("--followup-case"));
            var more = await new Investigator(target, models).FollowUp(caseNo, Arg("--followup-model"), line => Console.WriteLine("  > " + line), ct);
            foreach (var f in target.FollowUps(caseNo))
                Console.WriteLine($"[{f.Status}] {f.Tool}({f.Argument}) => {f.Result.Split('\n')[0]}");
            Console.WriteLine($"{more} new links · {target.Holdings()}");
        }
        if (args.Contains("--media"))
        {
            int pos = Array.IndexOf(args, "--media");
            using var models = new Models(root) { Projector = args[pos + 2] };
            await models.Ready(args[pos + 1], _ => { }, ct);
            foreach (var file in args.Skip(pos + 3))
            {
                var result = await models.Describe(
                    file.EndsWith(".wav") ? "audio/wav" : "image/png",
                    await File.ReadAllBytesAsync(file, ct),
                    ct
                );
                Check(
                    !string.IsNullOrWhiteSpace(result),
                    "Local media inference · " + Path.GetFileName(file)
                );
                Console.WriteLine(result);
            }
        }
    }
    using (var reopened = new Desk(root))
    {
        Check(
            reopened.Cases().Any(c => c.Status == "Published" && c.Notes == "Reviewed copies"),
            "Persistent archive"
        );
        reopened.Set("projector:old.gguf", "off");
        reopened.Set("projector:picked.gguf", "/models/mmproj-picked.gguf");
        reopened.Set("projector:/Users/ana/Library/Application Support/RedStringNews/models/a.gguf", "");
        reopened.Set(@"projector:C:\Users\ana\models\b.gguf", "");
        reopened.Set("projector:/home/ana/.local/share/RedStringNews/models/c.gguf", "");
        reopened.Set("projector-format", "");
    }
    using (var upgraded = new Desk(root))
    {
        Check(
            upgraded.Setting("projector:old.gguf", "auto") == ""
                && upgraded.Setting("projector:picked.gguf") == "/models/mmproj-picked.gguf"
                && upgraded.Setting("projector:/Users/ana/Library/Application Support/RedStringNews/models/a.gguf") == "auto"
                && upgraded.Setting(@"projector:C:\Users\ana\models\b.gguf", "auto") == ""
                && upgraded.Setting("projector:/home/ana/.local/share/RedStringNews/models/c.gguf", "auto") == ""
                && upgraded.Setting("projector-format") == "2",
            "Picture reader settings read the same on every system"
        );
    }
    SourceChecks();
    ScoreChecks();
    StoreChecks();
    UpdateChecks();
    await PieceChecks();
    LearningAndTopicChecks();
    GuideChecks();
}
catch (CheckFailed failed)
{
    // The runner contract shared by all three apps: FAIL <name> on stderr, exit 1.
    Console.Error.WriteLine("FAIL " + failed.Message);
    Environment.ExitCode = 1;
}
finally
{
    Microsoft.Data.Sqlite.SqliteConnection.ClearAllPools();
    Directory.Delete(root, true);
}
static void Check(bool ok, string name)
{
    if (!ok)
        throw new CheckFailed(name);
    Console.WriteLine("PASS " + name);
}
static void Reject(Action a)
{
    try
    {
        a();
    }
    catch (Exception e) when (e is InvalidDataException or InvalidOperationException or ArgumentException)
    {
        return;
    }
    throw new CheckFailed("Expected rejection");
}

// checks.md 3f: finding the models already on a computer, and the speech route, offline.
static void StoreChecks()
{
    var fixture = Fixture("checks/stores.json");
    var tmp = Path.Combine(Path.GetTempPath(), "rsn-stores-" + Guid.NewGuid().ToString("N"));
    var slash = tmp.Replace('\\', '/');
    string At(string rel) => Path.Combine(tmp, rel.Replace('/', Path.DirectorySeparatorChar));
    string Rel(string path) => Path.GetRelativePath(tmp, path).Replace('\\', '/');
    string Fill(string text) => text.Replace("{tmp}", slash);
    try
    {
        var stamp = DateTime.Parse((string)fixture["stamp"]!, null, System.Globalization.DateTimeStyles.AdjustToUniversal);
        Directory.CreateDirectory(tmp);
        foreach (var item in fixture["files"]!.AsArray())
        {
            if (item!["dir"] is { } dir)
            {
                Directory.CreateDirectory(At((string)dir!));
                continue;
            }
            var path = At((string)item["path"]!);
            Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            if (item["gguf"] is System.Text.Json.Nodes.JsonArray kv)
                File.WriteAllBytes(path, GgufBytes(kv));
            else
                File.WriteAllText(path, Fill((string)item["text"]!));
        }
        foreach (var f in Directory.EnumerateFiles(tmp, "*", SearchOption.AllDirectories))
            File.SetLastWriteTimeUtc(f, stamp);
        foreach (var d in Directory.EnumerateDirectories(tmp, "*", SearchOption.AllDirectories).Append(tmp))
            Directory.SetLastWriteTimeUtc(d, stamp);
        var env = fixture["env"]!.AsObject().ToDictionary(e => e.Key, e => Fill((string)e.Value!));
        var home = At((string)fixture["home"]!);

        // 61.1
        var known = Stores.Known(n => env.GetValueOrDefault(n), home, []);
        var library = At("rsn/models");
        var plan = Stores.Plan(library, known, [], [At("added"), "  ", slash + "/hf/hub"], []);
        var hidden = Stores.Plan(library, known, [], [], [slash + "/lmdl/"]);
        string Places(IEnumerable<Place> ps) => string.Join(" | ", ps.Select(p => $"{p.Kind} {Rel(p.Path)}" + (p.Why.StartsWith("found in ") ? "" : $" ({p.Why})")));
        Check(
            Places(plan) == "Ollama home/.ollama/models (default) | LMStudio lmdl (LM Studio settings) | HuggingFace hf/hub (HF_HOME) | Unsloth home/.unsloth/studio/exports (Unsloth Studio) | Library rsn/models (Red String downloads) | Folder added (added)"
                && Places(hidden) == "Ollama home/.ollama/models (default) | HuggingFace hf/hub (HF_HOME) | Unsloth home/.unsloth/studio/exports (Unsloth Studio) | Library rsn/models (Red String downloads)"
                && string.Join(",", plan.Select(p => p.Name)).StartsWith("Ollama,LM Studio,Hugging Face,Unsloth,Red String,")
                && plan.Select(p => p.Auto).SequenceEqual([true, true, true, true, true, false]),
            "Model stores are read where each app keeps them"
        );

        // 61.2
        var dirs = new Dictionary<string, long>();
        var ollama = Stores.Ollama(At("home/.ollama/models"), dirs);
        string Blob(char c) => "home/.ollama/models/blobs/sha256-" + new string(c, 64);
        Check(
            string.Join(" | ", ollama.Select(f => $"{f.Title} {Rel(f.Path)} [{f.Publisher}] {string.Join(",", f.Projectors.Select(Rel))}".TrimEnd()))
                == $"gemma:4b {Blob('0')} [] | llava:7b {Blob('a')} [] {Blob('b')} | localhost:11434/team/qwen:8b {Blob('e')} [team]"
                && dirs.Count == 14
                && ollama.All(f => f.Kind == PlaceKind.Ollama),
            "Ollama names come from its manifests and point at the weights"
        );

        // 61.3
        var speech = Gguf.Read(At("hf/hub/models--audio-cpp--audio.cpp-gguf/snapshots/680/Parakeet-TDT-0.6B-v3-GGUF/parakeet-tdt-0.6b-v3-q8_0.gguf"));
        var voice = Gguf.Read(At("hf/hub/models--audio-cpp--audio.cpp-gguf/snapshots/680/Kokoro-GGUF/kokoro-82m-q8_0.gguf"));
        var chat = Gguf.Read(At("single/picked-Q5_K_M.gguf"));
        Check(
            speech is { IsAudio: true, IsSpeech: true, Family: "parakeet_tdt", IsEmbedding: false }
                && voice is { IsAudio: true, IsSpeech: false, Family: "kokoro_tts" }
                && chat is { IsAudio: false, IsSpeech: false, Family: "", HasChatTemplate: true, ContextLength: 4096 }
                && Speech.Families.Count == 41
                && string.Join(" ", Speech.Rank(["x/zeta.gguf", "y/moonshine-streaming-tiny-q8_0.gguf", "w/Alpha.gguf", "z/parakeet-tdt-0.6b-v3-q8_0.gguf"])) == "z/parakeet-tdt-0.6b-v3-q8_0.gguf y/moonshine-streaming-tiny-q8_0.gguf w/Alpha.gguf x/zeta.gguf"
                && Speech.Name("/m/QWEN3-ASR-1.7B-Q8_0.gguf") == "Qwen3-ASR 1.7B",
            "Speech models are told apart by their header"
        );

        // 61.4
        var cache = At("rsn/models-found.json");
        var finder = new ModelFinder(cache);
        finder.Load();
        string[] imports = [At("single/picked-Q5_K_M.gguf"), At("nothing.gguf"), slash + "/lmdl/lmstudio-community/gemma-3-4b-it-GGUF/gemma-3-4b-it-Q4_K_M.gguf"];
        var none = new HashSet<string>();
        var first = finder.Look(plan, imports, none, null, CancellationToken.None);
        string Rows(IEnumerable<LocalModel> ms) => string.Join(" | ", ms.Select(m => $"{m.Origin}: {m.Title} [{m.Publisher}] {m.Quant} {m.Bytes} {m.Projectors.Length}{(m.IsSpeech ? " speech" : "")}"));
        var firstRead = (finder.PlacesRead, finder.HeadersRead, finder.New.Count);
        var reports = string.Join(" ", finder.Reports.Select(r => $"{r.State}/{r.Models}/{r.New}"));
        var again = new ModelFinder(cache);
        again.Load();
        var remembered = again.Remembered(plan, imports);
        var second = again.Look(plan, imports, none, null, CancellationToken.None);
        var secondRead = (again.PlacesRead, again.HeadersRead, again.New.Count);
        File.WriteAllBytes(At("added/notes/new-model-Q6_K.gguf"), GgufBytes(fixture["files"]!.AsArray().First(f => (string?)f!["path"] == "single/picked-Q5_K_M.gguf")!["gguf"]!.AsArray()));
        var third = again.Look(plan, imports, none, null, CancellationToken.None);
        Check(
            Rows(first) == "Ollama: gemma:4b []  164 0 | Ollama: llava:7b []  199 1 | Ollama: localhost:11434/team/qwen:8b [team]  162 0 | LM Studio: gemma-3-4b-it-Q4_K_M [lmstudio-community] Q4_K_M 164 1 | Hugging Face cache: parakeet-tdt-0.6b-v3-q8_0 [audio-cpp] Q8_0 130 0 speech | Hugging Face cache: Phi-4-Q4_K_M [bartowski] Q4_K_M 171 0 | Unsloth: Qwen3-4B-Q4_K_M [unsloth] Q4_K_M 162 0 | Unsloth: my_model.Q8_0 [] Q8_0 162 0 | Added folder: old-model-Q4_0 [] Q4_0 105 0 | Imported: picked-Q5_K_M [] Q5_K_M 166 0"
                && firstRead == (6, 12, 0)
                && reports == "ok/3/0 ok/1/0 ok/3/0 ok/1/0 ok/0/0 ok/1/0"
                && Rows(remembered) == Rows(first)
                && Rows(second) == Rows(first)
                && secondRead == (0, 0, 0)
                && (again.PlacesRead, again.HeadersRead) == (1, 1)
                && string.Join(",", again.New.Select(Rel)) == "added/notes/new-model-Q6_K.gguf"
                && third.Count == 11
                && third[8].Title == "new-model-Q6_K"
                && Models.Name(ollama[0].Path) == "gemma:4b"
                && Models.ProjectorsFor(ollama[1].Path).Select(Rel).SequenceEqual([Blob('b')])
                && Models.SpeechModels().Select(Rel).SequenceEqual(["hf/hub/models--audio-cpp--audio.cpp-gguf/snapshots/680/Parakeet-TDT-0.6B-v3-GGUF/parakeet-tdt-0.6b-v3-q8_0.gguf"]),
            "A second look only rereads what changed"
        );

        // 61.5
        var swept = Stores.Sweep(At("drive"), Stores.SweepDepth, CancellationToken.None);
        Check(
            swept.Complete
                && swept.Folders == 13
                && Places(swept.Places) == "LMStudio drive/backup/.lmstudio/models | HuggingFace drive/stuff/hub | Ollama drive/tools/store"
                && string.Join(" | ", swept.Suggestions.Select(x => $"{Rel(x.Path)} {x.Files} {x.Bytes}")) == "drive/a/b/c/d 1 162 | drive/Work/models 1 166"
                && Places(Stores.Plan(library, known, swept.Places, [], [])) == "Ollama home/.ollama/models (default) | Ollama drive/tools/store | LMStudio lmdl (LM Studio settings) | LMStudio drive/backup/.lmstudio/models | HuggingFace hf/hub (HF_HOME) | HuggingFace drive/stuff/hub | Unsloth home/.unsloth/studio/exports (Unsloth Studio) | Library rsn/models (Red String downloads)",
            "Drive sweeps find stores and skip system folders"
        );

        // 61.6
        string Route((string Route, string Path) r) => r.Path.Length > 0 ? $"{r.Route} {r.Path}" : r.Route;
        string[] found = ["/m/moonshine-streaming-tiny-q8_0.gguf", "/m/parakeet-tdt-0.6b-v3-q8_0.gguf"];
        string Build(string os, string arch, string backend) =>
            AudioRuntimes.Pick(os, arch, backend) is { } b ? $"{b.Asset} {b.Bytes} {b.Sha[..8]} {b.Folder} {b.Backend}" : "none";
        Check(
            string.Join(" | ", new[]
            {
                Route(Speech.Choose("", found, true, true)),
                Route(Speech.Choose("", found, false, true)),
                Route(Speech.Choose("", [], true, false)),
                Route(Speech.Choose("model", found, true, true)),
                Route(Speech.Choose("model", found, true, false)),
                Route(Speech.Choose("off", found, true, true)),
                Route(Speech.Choose("/x/mine.gguf", found, true, false)),
                Route(Speech.Choose("/x/mine.gguf", found, false, true)),
            }) == "audio.cpp /m/parakeet-tdt-0.6b-v3-q8_0.gguf | model | none | model | none | none | audio.cpp /x/mine.gguf | model"
                && string.Join(", ", new[] { ("best", 12L << 30), ("best", (12L << 30) - 1), ("balanced", 24L << 30), ("quick", 0L) }.Select(t => Speech.Pair(t.Item1, t.Item2).Name)) == "Qwen3-ASR 1.7B, Parakeet TDT 0.6B v3, Parakeet TDT 0.6B v3, Parakeet TDT 0.6B v3"
                && Build("windows", "x64", "cpu") == "audio-v0.9.7-bin-windows-x64-cpu-portable.zip 38205663 d6eb194a audio-v0.9.7-cpu cpu"
                && Build("windows", "x64", "cuda") == "audio-v0.9.7-bin-windows-x64-vulkan-portable.zip 55515226 8adbafdc audio-v0.9.7-vulkan vulkan"
                && Build("windows", "x64", "vulkan") == Build("windows", "x64", "cuda")
                && Build("windows", "arm64", "cpu") == "none"
                && Build("linux", "x64", "cpu") == "audio-v0.9.7-bin-ubuntu-x64-cpu-portable.tar.gz 73750946 32b0e038 audio-v0.9.7-cpu cpu"
                && Build("linux", "x64", "cuda") == "audio-v0.9.7-bin-ubuntu-x64-vulkan-portable.tar.gz 87567326 31b238ae audio-v0.9.7-vulkan vulkan"
                && Build("linux", "arm64", "vulkan") == "none"
                && Build("macos", "arm64", "metal") == "audio-v0.9.7-bin-macos-arm64-metal.tar.gz 42090031 10a56675 audio-v0.9.7-metal metal"
                && Build("macos", "x64", "cpu") == "audio-v0.9.7-bin-macos-x64-metal.tar.gz 44567786 0f9a802e audio-v0.9.7-metal cpu"
                && string.Join(" ", AudioRuntimes.Args(AudioRuntimes.Pick("linux", "x64", "vulkan")!, 8123, "/m/p.gguf", "parakeet_tdt")) == "--host 127.0.0.1 --port 8123 --backend vulkan --no-ui --model /m/p.gguf --family parakeet_tdt --model-id speech --task asr --mode offline --max-loaded-models 1"
                && AudioRuntimes.Pick("macos", "arm64", "metal")!.Url == "https://github.com/0xShug0/audio.cpp/releases/download/v0.9.7/audio-v0.9.7-bin-macos-arm64-metal.tar.gz"
                && Speech.Memory(915735472) == 1144669340
                && Speech.Parakeet.Weight.Parts.Single() is { Bytes: 915735472, Hash: "50d4acd0c99b71cd16a8521c3ffc14aa95fc7363b85df8e7cb5dae0c6c5c1b06" }
                && Speech.Parakeet.Weight.Revision == "680397a54fcb7164b8bbcbb6c124b15f225f0806",
            "Recordings go to audio.cpp when a speech model is there"
        );
    }
    finally
    {
        Directory.Delete(tmp, true);
    }
}

// checks.md 3g: model compatibility and updates (updates.md), offline.
static void UpdateChecks()
{
    var fx = Fixture("checks/updates.json");
    static string Yes(IEnumerable<bool> all) => string.Concat(all.Select(b => b ? "T" : "F"));
    string Show(Need? n) => n?.ToString() ?? "ok";

    Check(
        string.Join(",", new[] { "b12977", "b0012", "v1.1.1", "b", "B12" }.Select(Updates.BuildNumber)) == "12977,12,-1,-1,-1"
            && string.Join(
                ",",
                new[] { "v1.2", "0.16.0-check", " V2 ", "1.2.3+abc", "1.x", "1.2.3.4", "", "1..2" }
                    .Select(Updates.Version)
                    .Select(v => v is { } x ? $"{x.Major}.{x.Minor}.{x.Patch}" : "none")
            ) == "1.2.0,0.16.0,2.0.0,1.2.3,none,none,none,none"
            && Yes([
                Updates.Newer("v0.16.0", "0.15.1"),
                Updates.Newer("1.0", "1.0.0"),
                Updates.Newer("x", "1"),
                Updates.Newer("0.15.10", "0.15.9"),
                Updates.Newer("1", "x"),
            ]) == "TFFTF",
        "Versions compare by build and by release"
    );

    var s = Support.Parse((string)fx["arch"]!, (string)fx["vocab"]!)!;
    Check(
        s != null
            && string.Join(",", s.Architectures) == "(unknown),gemma4,llama,qwen4exp"
            && string.Join(",", s.Tokenizers) == "gpt2,llama,no_vocab,none"
            && string.Join(",", s.Pretokenizers) == "default,llama-bpe,llama3,qwen2,qwen35"
            && Support.Parse((string)fx["arch"]!, "") == null
            && Support.Parse("", (string)fx["vocab"]!) == null,
        "Support lists are read from llama.cpp's source"
    );

    var headers = fx["headers"]!.AsArray().Select(h => new Header((string)h![0]!, (string)h[1]!, (string)h[2]!)).ToArray();
    var consoles = fx["console"]!.AsArray().Select(c => c!.AsArray().Select(l => (string)l!).ToArray()).ToArray();
    Check(
        string.Join(" | ", headers.Select(h => Show(Support.Check(h, s)))) == "pre-tokenizer qwen4 | ok | ok | ok | ok | architecture mamba9 | tokenizer plamo9 | ok | ok"
            && Support.Check(headers[0], null) == null
            && string.Join(" | ", consoles.Select(c => Show(Support.FromConsole(c)))) == "pre-tokenizer qwen4 | architecture mamba9 | tokenizer plamo9 | ok"
            && Support.Reason(consoles[0]) == consoles[0][1]
            && Support.Reason(consoles[3]) == consoles[3][0]
            && Support.Reason([]) == null,
        "Models that need a newer llama.cpp are told apart"
    );

    var full = GgufBytes(
        System.Text.Json.Nodes.JsonNode.Parse("""[["general.architecture", "qwen4exp"], ["tokenizer.ggml.model", "gpt2"], ["tokenizer.ggml.pre", "qwen4"]]""")!.AsArray()
    );
    var bad = (byte[])full.Clone();
    bad[0] = (byte)'X';
    Check(
        Gguf.Peek(full)?.ToString() == "qwen4exp/gpt2/qwen4"
            && Gguf.Peek(full[..^3])?.ToString() == "qwen4exp/gpt2/"
            && Gguf.Peek(full[..40])?.ToString() == "//"
            && Gguf.Peek(full[..23]) == null
            && Gguf.Peek(bad) == null,
        "A cut-off header still names its tokenizer"
    );

    var packages = fx["pinned"]!.AsArray()
        .Select(p => Updates.Packages(p!.AsArray().Select(n => (string)n!).ToArray(), "b12716", fx["release"]!))
        .ToArray();
    var sums = Updates.Sums((string)fx["sums"]!);
    Check(
        string.Join(
            " | ",
            packages.Select(list => list == null ? "none" : string.Join(",", list.Select(a => $"{a.Name}:{a.Bytes}:{a.Sha[..8]}")))
        ) == "llama-b12977-bin-win-cuda-13.5-x64.zip:234979953:1d39d900,cudart-llama-bin-win-cuda-13.5-x64.zip:426314199:c2bf4cc2 | none | llama-b12977-bin-ubuntu-x64.tar.gz:23818051:a0a13d30 | none"
            && packages[0]![0].Url == "https://github.com/ggml-org/llama.cpp/releases/download/b12977/llama-b12977-bin-win-cuda-13.5-x64.zip"
            && string.Join(" | ", sums.OrderBy(p => p.Key, StringComparer.Ordinal).Select(p => $"{p.Key}={p.Value[^4..]}"))
                == "RedStringNews-linux-x86_64.AppImage=1111 | RedStringNews-macos-universal.dmg=0000 | RedStringNews-windows-x64-setup.exe=a3b3"
            && Yes([
                Updates.Offered("llama", "b12716", "v1.1.1", "b12977", ""),
                Updates.Offered("llama", "b12977", "v1.1.1", "b12977", ""),
                Updates.Offered("llama", "b12716", "v1.1.1", "b12977", "v1.1.1"),
                Updates.Offered("audio", "v0.9.7", "v0.9.8", "v0.9.8", ""),
                Updates.Offered("audio", "v0.9.7", "v0.9.8", "v0.9.8", "v0.9.8"),
                Updates.Offered("app", "0.15.1", "v0.16.0", "v0.16.0", ""),
                Updates.Offered("app", "0.16.0", "v0.16.0", "v0.16.0", ""),
                Updates.Offered("app", "1.0.0", "v0.16.0", "v0.16.0", ""),
            ]) == "TFFTFTFF",
        "Updates are offered once, for this computer, with checksums"
    );
}

// Section 3j: know your desk, and the sample that keeps nothing (guide.md).
static void GuideChecks()
{
    var root = Path.Combine(Path.GetTempPath(), $"rsn-guide-{Guid.NewGuid():N}");
    try
    {
        using var desk = new Desk(root);
        var welcomed = desk.Welcome();
        var again = desk.Welcome();
        var go = new[] { "models", "beat", "wire", "sources", "memory", "collections", "safekeeping", "packs", "cases" };
        var sound = Guide.Groups.Count == 5
            && Guide.Items.Count == 21
            && Guide.Tips.Count == 5
            && Guide.Items.Select(i => i.Id).Distinct().Count() == 21
            && Guide.Items.All(i => Guide.Groups.Any(g => g.Id == i.Group) && go.Contains(i.Go) && i.Title != "" && i.How != "");
        var first = desk.NextStep()?.Id;
        var nothing = desk.CatchUp();
        desk.AddOwnTopic("Port dredging");
        var caught = desk.CatchUp();
        var once = desk.Did("model");
        var twice = desk.Did("model");
        var unknown = desk.Did("nothing");
        var second = desk.NextStep()?.Id;
        desk.Did("refresh");
        var part = desk.Proficiency()[0];
        var partly = part.Count == 2 && !part.Complete && part.Items.Count == 4;
        desk.Did("investigate");
        desk.Did("beat");
        var tip = desk.TakeTip("board");
        var tipAgain = desk.TakeTip("board");
        desk.SetTips(false);
        var off = desk.TakeTip("packs");
        desk.SetTips(true);
        var on = desk.TakeTip("packs");
        Check(
            welcomed && !again && sound
                && first == "model" && nothing == 0 && caught == 1 && once && !twice && !unknown && second == "beat" && partly
                && string.Join(",", desk.Done()) == "topic,model,refresh,investigate,beat"
                && desk.Proficiency()[0].Complete && !desk.Proficiency()[1].Complete
                && desk.NextStep() == null
                && tip?.Title == "The board can fill the screen" && tipAgain == null
                && off == null && on?.Id == "packs" && desk.TakeTip("nope") == null,
            "A new newsroom is welcomed once, and what it has done is ticked"
        );

        var sample = Sample.Load(desk);
        var links = desk.AllLinks(sample);
        foreach (var l in links)
            desk.JudgeLink(l.Id, "accepted");
        var named = desk.NamePattern(links[0].Id, "Water shape");
        var (cases, headlines) = desk.TopicMaterial();
        var held = desk.Kept();
        var later = desk.Welcome();
        Sample.Remove(desk);
        Check(
            desk.IsSample(sample) == false
                && links.Count == 13
                && named == ""
                && desk.LearnedPatterns().Count == 0
                && desk.NamedPatterns().Count == 0
                && cases.Count == 0 && headlines.Count == 0
                && desk.SuggestedTopics().Count == 0
                && held.Sources == 4 && held.Facts == 8 && held.Passages > 0 && held.Parties > 0
                && !later
                && desk.Kept() == (0, 0, 0, 0)
                && desk.Cases().Count == 0,
            "Nothing done in the sample is learned or kept"
        );
    }
    finally
    {
        Microsoft.Data.Sqlite.SqliteConnection.ClearAllPools();
        if (Directory.Exists(root))
            Directory.Delete(root, true);
    }
}

// Section 3i: enforcement records on the wire, where a pattern came from, and own topics.
static void LearningAndTopicChecks()
{
    var root = Path.Combine(Path.GetTempPath(), $"rsn-learning-{Guid.NewGuid():N}");
    try
    {
        using var desk = new Desk(root);
        (string Title, string Url, string Date)[] wire =
        [
            ("Contractor pleads guilty", "https://www.justice.gov/opa/pr/a", "2026-01-03"),
            ("Council meets", "https://gazette.example/council", "2026-01-04"),
            ("SEC charges adviser", "https://www.sec.gov/news/press-release/b", "2026-01-05"),
            ("Record c", "https://www.justice.gov/opa/pr/c", "2026-01-06"),
            ("Record d", "https://www.justice.gov/opa/pr/d", "2026-01-07"),
            ("Record e", "https://www.justice.gov/opa/pr/e", "2026-01-08"),
            ("Record f", "https://www.justice.gov/opa/pr/f", "2026-01-09"),
            ("Record g", "https://www.justice.gov/opa/pr/g", "2026-01-10"),
        ];
        foreach (var (title, url, date) in wire)
            desk.AddArticle(title, url, "A record.", date);
        var waiting = Harvest.Waiting(desk).Select(a => a.Title).ToList();
        desk.AddHarvest(desk.Articles().Single(a => a.Title == "Record g").Id, null);
        var next = Harvest.Waiting(desk, 2).Select(a => a.Title).ToList();
        var before = desk.FollowsEnforcement();
        var added = desk.FollowEnforcement();
        var again = desk.FollowEnforcement();
        Check(
            string.Join("|", waiting) == "Record g|Record f|Record e|Record d|Record c"
                && string.Join("|", next) == "Record f|Record e"
                && Harvest.Feeds.Count == 3
                && Harvest.Feeds[0].Name == "Justice Department press releases"
                && Harvest.Feeds.All(f => Harvest.IsRecord(f.Url))
                && !before
                && added == 3
                && again == 0
                && desk.FollowsEnforcement()
                && desk.Feeds().Count == 7
                && desk.Feeds().Single(f => f.Url == Harvest.Feeds[2].Url).Name == "CFTC enforcement",
            "Enforcement records on the wire wait to be read"
        );

        Check(
            Learned.Origin("learned.timing-money-then-favor", Packs.Builtin) == "Learned here"
                && Learned.Origin("named.berth-for-donations", Packs.Builtin) == "Named here"
                && Learned.Origin("harvest.kickbacks-for-county-paving-contracts", Packs.Builtin) == "From the public record"
                && Learned.Origin("shells.staffless-winner", Packs.Builtin) == "Shell and front companies"
                && Learned.Origin("money.round-sums", Packs.Builtin) == ""
                && Learned.Origin("path", Packs.Builtin) == "",
            "A link says where its pattern came from"
        );

        var own = Topics.Own("  Data   centers ")!;
        var suggested = Topics.Suggest(["Shipping", "Dredging", "shipping", "Health", "Dredging", "Dredging", ""], Atlas.Topics);
        var first = desk.AddOwnTopic("Data centers");
        var second = desk.AddOwnTopic("data  centers");
        var all = desk.AllTopics();
        desk.Set("beat-topics", "contracts,own-data-centers");
        var source = desk.Articles().Single(a => a.Title == "Council meets");
        var firm = desk.Resolve("Gull Marine", "organization");
        desk.AddFact(firm, "in_industry", 0, "Dredging", "2026", source.Id, "Gull Marine is a dredging firm.", "model");
        desk.AddFact(firm, "in_industry", 0, "Data centers", "2026", source.Id, "Gull Marine also runs data centers.", "model");
        var offered = desk.SuggestedTopics().Select(t => t.Key).ToList();
        desk.RemoveOwnTopic("own-data-centers");
        Check(
            own.Key == "own-data-centers"
                && own.Label == "Data centers"
                && own.Terms.SequenceEqual(["Data centers"])
                && own.Watch == "data\\s+centers"
                && own.Federal.Length == 0
                && !own.Courts
                && own.Govuk == "Data centers"
                && Topics.Own("Courts") == null
                && Topics.Own("health") == null
                && Topics.Own("!!!") == null
                && Topics.Label(new string('x', 50)).Length == 40
                && string.Join("|", suggested.Select(t => t.Label)) == "Dredging|Shipping"
                && first?.Key == "own-data-centers"
                && second?.Label == "Data centers"
                && all.Count == 15
                && all[^1].Key == "own-data-centers"
                && string.Join("|", offered) == "own-dredging"
                && desk.OwnTopics().Count == 0
                && desk.Setting("beat-topics") == "contracts",
            "Editors add their own topics, and cases suggest more"
        );

        // 64.4: what the model is asked about topics, and how its answer is read (sources.md 3.3b).
        var have = Atlas.Topics;
        var ideas = Topics.Read(
            """{"topics":[{"label":"  Port   dredging ","why":"Three cases turn on  dredging contracts."},{"label":"Health","why":"x"},{"label":"port dredging","why":"again"},{"label":"!!!","why":""},{"label":7,"why":"no"},"loose",{"label":"Shipping lines"}]}""",
            have
        );
        var question = Topics.Question(["Courts"], [], ["  Council\n meets "]);
        var (cases, headlines) = desk.TopicMaterial();
        desk.KeepTopicIdeas(ideas);
        var mixed = string.Join("|", desk.SuggestedTopics().Select(t => t.Key));
        var reason = desk.TopicReason("own-port-dredging");
        var none = desk.TopicReason("own-dredging");
        desk.AddOwnTopic("Port dredging");
        Check(
            string.Join("|", ideas.Select(i => i.Topic.Label + "=" + i.Why)) == "Port dredging=Three cases turn on dredging contracts.|Shipping lines="
                && Topics.Read("not json", have).Count == 0
                && Topics.Read("[]", have).Count == 0
                && Topics.Read("""{"topics":{}}""", have).Count == 0
                && question.EndsWith("Topics it follows:\n- Courts\n\nIts cases:\n- (none)\n\nRecent headlines:\n- Council meets\n", StringComparison.Ordinal)
                && !question.Contains("{{", StringComparison.Ordinal)
                && cases.Count == 0
                && headlines.Count == 8
                && headlines[0] == "Record g"
                && mixed == "own-port-dredging|own-shipping-lines|own-data-centers|own-dredging"
                && reason == "Three cases turn on dredging contracts."
                && none == ""
                && string.Join("|", desk.TopicIdeas().Select(i => i.Topic.Key)) == "own-shipping-lines",
            "The model's topic ideas are read with care"
        );
    }
    finally
    {
        Microsoft.Data.Sqlite.SqliteConnection.ClearAllPools();
        if (Directory.Exists(root))
            Directory.Delete(root, true);
    }
}
/// <summary>3h: the pieces of a long job stop, fail and retry on their own (ui.md 4.5).</summary>
static async Task PieceChecks()
{
    static string Show(Pieces p) => string.Join(" | ", p.All.Select(x => $"{x.Name}:{x.State}:{x.Note}"));

    var job = Pieces.Current = new Pieces();
    int changes = 0;
    job.Changed += () => Interlocked.Increment(ref changes);
    bool failedOnce = false;
    await Pieces.Each(
        ["a", "b", "c", "d"],
        s => s,
        CancellationToken.None,
        async (s, token) =>
        {
            await Task.Yield();
            switch (s)
            {
                case "a":
                    job.All[1].Stop();
                    return "1 new";
                case "c" when !failedOnce:
                    failedOnce = true;
                    throw new IOException("timed out");
                case "c":
                    return "3 new";
                default:
                    job.All[2].Retry();
                    job.All[3].Stop();
                    token.ThrowIfCancellationRequested();
                    return "never";
            }
        },
        (_, e) => e.Message
    );
    job.Close();
    bool late = job.All[1].CanRetry;
    Check(
        Show(job) == "a:Done:1 new | b:Stopped:Skipped | c:Done:3 new | d:Stopped:Stopped" && changes > 0 && !late,
        "A stopped piece is skipped and the rest carry on"
    );

    var whole = Pieces.Current = new Pieces();
    using var stop = new CancellationTokenSource();
    bool thrown = false;
    try
    {
        await Pieces.Each(
            ["x", "y"],
            s => s,
            stop.Token,
            async (s, token) =>
            {
                await Task.Yield();
                stop.Cancel();
                token.ThrowIfCancellationRequested();
                return "";
            },
            (_, e) => e.Message
        );
    }
    catch (OperationCanceledException)
    {
        thrown = true;
    }
    whole.Close();
    var odd = Pieces.Current = new Pieces();
    bool rethrown = false;
    try
    {
        await Pieces.Each(["z"], s => s, CancellationToken.None, (_, _) => throw new FormatException("bad"), (_, e) => e.Message, e => e is IOException);
    }
    catch (FormatException)
    {
        rethrown = true;
    }
    Pieces.Current = null;
    Check(
        thrown && Show(whole) == "x:Stopped:Stopped | y:Stopped:Stopped" && rethrown && Show(odd) == "z:Failed:bad",
        "Stopping the whole job stops every piece"
    );
}

/// <summary>A GGUF v3 header with these keys and no tensors (checks.md 3f).</summary>
static byte[] GgufBytes(System.Text.Json.Nodes.JsonArray kv)
{
    using var stream = new MemoryStream();
    using var w = new BinaryWriter(stream);
    void Str(string s)
    {
        var b = System.Text.Encoding.UTF8.GetBytes(s);
        w.Write((ulong)b.Length);
        w.Write(b);
    }
    w.Write("GGUF"u8);
    w.Write(3u);
    w.Write(0ul);
    w.Write((ulong)kv.Count);
    foreach (var pair in kv)
    {
        Str((string)pair![0]!);
        if (pair[1]!.GetValueKind() == System.Text.Json.JsonValueKind.String)
        {
            w.Write(8u);
            Str((string)pair[1]!);
        }
        else
        {
            w.Write(4u);
            w.Write((uint)pair[1]!);
        }
    }
    w.Flush();
    return stream.ToArray();
}

// checks.md §59: finding, checking and following sources (sources.md), offline.
static void SourceChecks()
{
    static string Rows(IEnumerable<Found> links) => string.Join(" | ", links.Select(l => $"{l.Url} {l.Title}".TrimEnd()));

    // 59.1
    var url = Sources.Classify("  https://example.com/feed ");
    var bare = Sources.Classify("example.com");
    var many = Sources.Classify("a.example/x, b.example\na.example/x");
    var name = Sources.Classify("Northbrook   Water Authority");
    var opml = Sources.Classify("<?xml version=\"1.0\"?><opml version=\"2.0\"></opml>");
    var corp = Sources.Classify("Acme Corp.");
    Reject(() => Sources.Classify("   "));
    Check(
        url is { Kind: PasteKind.Url, Values: ["https://example.com/feed"] }
            && bare is { Kind: PasteKind.Url, Values: ["https://example.com"] }
            && many.Kind == PasteKind.Many
            && string.Join(" ", many.Values) == "https://a.example/x https://b.example"
            && name is { Kind: PasteKind.Name, Values: ["Northbrook Water Authority"] }
            && opml.Kind == PasteKind.Opml
            && corp.Kind == PasteKind.Name,
        "Pastes are told apart"
    );

    // 59.2
    var home = """
        <html><head><link rel="alternate" type="application/rss+xml" title="News" href="/feed/">
        <link rel="alternate" type="application/rss+xml" href="/comments/feed/"><link rel="stylesheet" href="/s.css">
        <LINK REL="Alternate" TYPE="application/atom+xml" HREF="https://www.example.org/atom.xml"></head>
        <body><a href="https://rss.example.org/rss.xml">RSS</a><a href="/about">About</a>
        <a href="https://other.example/feed">Theirs</a><a href='/news/?feed=rss2'>Posts</a><a href="/feed/">Again</a></body></html>
        """;
    var feeds = Sources.FeedLinks(home, "https://www.example.org/news");
    Check(
        Rows(feeds)
                == "https://www.example.org/feed/ News | https://www.example.org/atom.xml | https://rss.example.org/rss.xml | https://www.example.org/news/?feed=rss2"
            && string.Join(" ", Sources.Guesses("https://www.example.org/news?x=1"))
                == "https://www.example.org/feed https://www.example.org/rss https://www.example.org/feed.xml https://www.example.org/rss.xml https://www.example.org/atom.xml https://www.example.org/index.xml https://www.example.org/feeds/posts/default https://www.example.org/?feed=rss2",
        "Feeds are found on a page and where they usually are"
    );

    // 59.3
    var story = """
        <html lang="en-GB"><head><title>Ignored | Site</title><meta property="og:title" content="Council &amp; the water deal">
        <meta property="og:site_name" content="Northbrook Courier"><meta property="article:published_time" content="2026-03-04T05:00:00-05:00"></head>
        <body><article><p>The council voted on Tuesday to award the water contract to Kestrel.</p></article>
        <a href="/agendas">Meeting agendas</a><a href="/minutes/2026#top">Minutes</a><a href="/sports">Sports</a>
        <a href="https://other.example/agendas">Theirs</a><a href="/story/1">Council</a></body></html>
        """;
    var facts = Sources.Facts(story, "https://www.example.org/story/1");
    var village = Sources.Facts("<html><head><title> Northbrook  Village </title></head><body><p>Welcome</p></body></html>", "https://www.example.org/");
    var courts = Atlas.Topics.Where(t => t.Key == "courts").ToList();
    var town = """<a href="/court/calendar">Calendar</a><a href="/sports">Sports</a><a href="/court/calendar">Again</a><a href="/news">Press room</a>""";
    Check(
        facts.Title == "Council & the water deal"
            && facts.Site == "Northbrook Courier"
            && facts.Published.StartsWith("2026-03-04T10:00:00")
            && facts.Words == 12
            && facts.IsArticle
            && facts.Language == "en"
            && Rows(facts.Watch) == "https://www.example.org/agendas Meeting agendas | https://www.example.org/minutes/2026 Minutes"
            && village is { Title: "Northbrook Village", Site: "example.org", IsArticle: false, Language: "", Published: "" }
            && Rows(Sources.WatchLinks(town, "https://town.example/", Sources.WatchWords([]))) == "https://town.example/news Press room"
            && Rows(Sources.WatchLinks(town, "https://town.example/", Sources.WatchWords(courts)))
                == "https://town.example/court/calendar Calendar | https://town.example/news Press room",
        "Pages are read for what they are and what to watch"
    );

    // 59.4
    var rss = """
        <rss version="2.0"><channel><title>Northbrook &lt;b&gt;Courier&lt;/b&gt;</title><link>https://courier.example/</link><language>en-us</language>
        <item><title>Council approves water contract</title><link>https://courier.example/a</link><pubDate>Tue, 03 Mar 2026 10:00:00 GMT</pubDate></item>
        <item><title>School board meets</title><link>/b</link><pubDate>Sun, 01 Mar 2026 10:00:00 GMT</pubDate></item>
        <item><title>Undated note</title><link>https://courier.example/c</link></item>
        </channel></rss>
        """;
    var now = new DateTime(2026, 3, 5, 0, 0, 0, DateTimeKind.Utc);
    var described = Sources.Describe(rss, "https://courier.example/feed", now);
    var atom = Sources.Describe(
        """<feed xmlns="http://www.w3.org/2005/Atom" xml:lang="fr-FR"><title>Le Fil</title><link rel="self" href="/atom.xml"/><link href="/"/><entry><title>Un</title><link href="https://fil.example/1"/><updated>2026-03-04T00:00:00Z</updated></entry></feed>""",
        "https://fil.example/atom.xml",
        now
    );
    var courierRow = new Candidate { Url = "https://courier.example/feed" };
    Sources.Judge(courierRow, described, []);
    var filRow = new Candidate { Url = "https://fil.example/atom.xml" };
    Sources.Judge(filRow, atom, []);
    Check(
        described.Title == "Northbrook Courier"
            && described.Site == "https://courier.example/"
            && described.Language == "en"
            && described.Items.Count == 3
            && described.Items[1].Url == "https://courier.example/b"
            && described.Dated == 2
            && described.Newest == new DateTime(2026, 3, 3, 10, 0, 0, DateTimeKind.Utc)
            && described.Oldest == new DateTime(2026, 3, 1, 10, 0, 0, DateTimeKind.Utc)
            && described.PerDay == 1
            && !described.Stale
            && Sources.Describe(rss, "https://courier.example/feed", now.AddDays(60)).Stale
            && atom is { Title: "Le Fil", Site: "https://fil.example/", Language: "fr", Dated: 1, PerDay: 0 }
            && courierRow is { State: "proposed", Name: "Northbrook Courier", Detail: "~1 a day" }
            && filRow is { State: "left", Name: "Le Fil", Detail: "not in English" }
            && Sources.Cadence(1) == "~1 a day"
            && Sources.Cadence(2.5) == "~2 a day"
            && Sources.Cadence(0.5) == "~4 a week"
            && Sources.Cadence(0.1) == "now and then"
            && Sources.Cadence(0) == ""
            && Sources.Plainly("evanstonil - RSS", "https://city.example/rss.xml") == null
            && Sources.Plainly(" City Feed ", "https://city.example/") == null
            && Sources.Plainly("city.example", "https://city.example/rss") == null
            && Sources.Plainly("  ", "https://city.example/rss") == null
            && Sources.Plainly(" Feedback and News ", "https://city.example/rss") == "Feedback and News"
            && Sources.Patience("https://API.gdeltproject.org/api/v2/doc/doc?query=x") == 90 && Sources.Patience("https://city.example/rss") == 12,
        "Feeds are described: name, site, language and how often"
    );

    // 59.5
    var copy = Sources.Copies(
        ["Council approves new water contract with Kestrel", "School board meets Tuesday night downtown", "Hi there"],
        [("Mayor resigns after budget dispute", "Gazette"), ("Council approves new water contract for Kestrel firm", "Courier")]
    );
    var list = Sources.Opml(
        """<opml version="2.0"><body><outline text="News"><outline text="Courier" xmlUrl="https://courier.example/feed"/><outline title="Gazette" text="g" xmlUrl=" https://gazette.example/rss "/><outline text="Dup" xmlUrl="https://courier.example/feed"/><outline text="Bad" xmlUrl="ftp://x.example/f"/></outline></body></opml>"""
    );
    Reject(() => Sources.Opml("<html><body></body></html>"));
    Reject(() => Sources.Opml("not a list"));
    Check(
        copy == new Copying(0.5, 2, "Courier")
            && Sources.Copies(["Hi"], []) == new Copying(0, 0, "")
            && string.Join("|", Sources.Changed("a\nb\n c ", "b\nc\nd\n\n d\ne")) == "d|e"
            && Rows(list) == "https://courier.example/feed Courier | https://gazette.example/rss Gazette"
            && Wire.ChangeUrl("https://x.example/a?b=1", new DateTime(2026, 3, 5, 14, 7, 0, DateTimeKind.Utc)) == "https://x.example/a?b=1&rsn-change=202603051407"
            && Wire.ChangeUrl("https://x.example/a", new DateTime(2026, 3, 5, 14, 7, 0, DateTimeKind.Utc)) == "https://x.example/a?rsn-change=202603051407",
        "Copies, changes and feed lists are read"
    );

    // 59.6 and 59.7, on a desk of their own.
    var root = Path.Combine(Path.GetTempPath(), "rsn-sources-" + Guid.NewGuid().ToString("N"));
    try
    {
        using var desk = new Desk(root);
        var courier = desk.AddSource(
            " https://courier.example/feed ",
            "feed",
            " Northbrook Courier ",
            new Dictionary<string, string> { ["site"] = "https://www.courier.example/", ["country"] = "US", ["place"] = "Northbrook", ["scope"] = "local", ["owner"] = "" }
        );
        var search = desk.AddSource(Sources.Gdelt("\"Northbrook\""), "search", "News mentioning Northbrook", new Dictionary<string, string> { ["scope"] = "search" });
        var watch = desk.AddSource("https://www.northbrook.example/agendas", "watch", "Northbrook: Agendas", new Dictionary<string, string> { ["scope"] = "watch" });
        var again = desk.AddSource("https://courier.example/feed", "feed", "Again", new Dictionary<string, string>());
        desk.WatchSeen(watch!.Value, "line one\nline two");
        var rows = desk.Feeds();
        var mine = rows.Single(f => f.Id == courier);
        var bbc = rows.Single(f => f.Url == "https://feeds.npr.org/1001/rss.xml");
        Check(
            courier != null && search != null && again == null
                && mine is { Kind: "feed", Name: "Northbrook Courier", Enabled: true, Status: "Ready" }
                && mine.Meta.Count == 4
                && mine.Meta["site"] == "https://www.courier.example/"
                && DateTime.TryParse(mine.Added, out _)
                && bbc is { Kind: "feed", Name: "", Added: "", Seen: "" }
                && bbc.Meta.Count == 0
                && rows.Single(f => f.Id == watch).Seen == "line one\nline two"
                && Desk.SourceName(mine) == "Northbrook Courier"
                && Desk.SourceName(bbc) == "npr.org"
                && Sources.WriteMeta(new Dictionary<string, string> { ["why"] = "its own site", ["owner"] = "", ["scope"] = "local", ["atlas"] = "Q10", ["place"] = "Zürich" })
                    == """{"scope":"local","place":"Zürich","why":"its own site","atlas":"Q10"}"""
                && Sources.ReadMeta("""{"scope":"wire","n":3,"x":"y"}""") is { Count: 2 } m && m["scope"] == "wire"
                && Sources.ReadMeta("not json").Count == 0
                && desk.IsYours("https://courier.example/feed")
                && desk.IsYours("http://www.courier.example/feed/")
                && !desk.IsYours("https://courier.example/other")
                && desk.IsYours(Sources.Gdelt("\"Northbrook\""))
                && !desk.IsYours(Sources.Gdelt("\"Glenview\""))
                && desk.IsYours("https://northbrook.example/agendas/")
                && desk.FollowsHost("courier.example")
                && desk.FollowsHost("WWW.courier.example")
                && desk.FollowsHost("npr.org")
                && !desk.FollowsHost("northbrook.example")
                && !desk.FollowsHost("api.gdeltproject.org"),
            "Sources keep their kind, name and details"
        );
        desk.FeedEnabled(bbc.Id, false);
        var mix = Sources.Mix(desk.Feeds());
        Check(
            string.Join(", ", mix.Select(p => Sources.Legend(p.Part, p.Count))) == "1 local, 0 regional, 3 national and world, 0 wire, 1 records and searches, 1 watches and documents"
                && Sources.Thin(mix) == "regional"
                && Sources.Thin(Sources.Parts.Select(p => (p, 1))) == ""
                && Sources.Thin(Sources.Parts.Select(p => (p, 0))) == "local",
            "The wire's mix shows what is thin"
        );
    }
    finally
    {
        Microsoft.Data.Sqlite.SqliteConnection.ClearAllPools();
        Directory.Delete(root, true);
    }

    // 59.8
    var (outlets, countries) = Atlas.Read(
        """
        id	name	site	lat	lon	place	country	languages	kind	owner	links
        Q10	Northbrook Courier	https://courier.example/	42.1275	-87.8290	Northbrook	US	en	paper	Courier Group	2	published	https://courier.example/rss
        Q11	Northbrook Online	https://nbonline.example/	42.13	-87.83	Northbrook	US		online		0
        Q12	WNBK Radio	https://wnbk.example/	42.12	-87.84	Northbrook	US	en	broadcast		1
        Q13	Glenview Gazette	https://gazette.example/	42.07	-87.79	Glenview	US	en	paper	courier group	1
        Q14	Milwaukee Journal	https://journal.example/	43.0389	-87.9065	Milwaukee	US	en	paper		12
        Q15	Le Quotidien	https://quotidien.example/	48.85	2.35	Paris	FR	fr	paper		60
        Q16	National Daily	https://national.example/			Capital	US	en	paper		30
        Q17	Small National	https://small.example/				US	en	paper		5
        Q18	US Wire	https://wire.example/				US	en	wire		20
        Q19	Semanal	https://semanal.example/	42.128	-87.829	Northbrook	US	es	paper		3
        Q20	Short row	https://short.example/
        Q21	Headquartered Here	https://hq.example/	42.1275	-87.8290	Northbrook	US	en	online		9	headquarters	not a feed
        Q22	Northbrook Movies	https://movies.example/	42.1275	-87.8290	Northbrook	US	en	channel		1	published	
        """.Replace("\r", ""),
        "iso\tname\nDE\tGermany\nFR\tFrance\nUS\tUnited States\n"
    );
    var places = Atlas.MakePlaces(outlets, countries);
    var northbrook = places.Single(p => p.Name == "Northbrook");
    var picks = Atlas.Propose(outlets, [northbrook], ["en"]);
    var anyLanguage = Atlas.Propose(outlets, [northbrook], []);
    var france = Atlas.Propose(outlets, [places.Single(p => p.Name == "France")], ["fr"]);
    var milwaukee = Atlas.Distance(42.1275, -87.829, 43.0389, -87.9065);
    Check(
        outlets.Count == 12
            && outlets[0] is { Located: "published", Feed: "https://courier.example/rss", Covers: true }
            && outlets[1] is { Located: "", Feed: "", Covers: true }
            && outlets[10] is { Feed: "", Covers: false }
            && !outlets[11].Covers
            && outlets[1].Languages.Length == 0
            && outlets[6].Lat == null
            && northbrook is { Country: "US", Lat: 42.1275, Lon: -87.829, Outlets: 6 }
            && string.Join(" | ", places.Select(p => $"{p.Name} {p.Country} {p.Outlets}")) == "Northbrook US 6 | Glenview US 1 | Milwaukee US 1 | Paris FR 1 | France FR 1 | United States US 11"
            && string.Join(" ", Atlas.FindPlaces(places, "north").Select(p => p.Name)) == "Northbrook"
            && string.Join(" ", Atlas.FindPlaces(places, "an").Select(p => p.Name)) == "France"
            && string.Join(" ", Atlas.FindPlaces(places, "  ").Select(p => p.Name)) == ""
            && milwaukee > 100 && milwaukee < 103
            && string.Join(" ", picks.Select(p => $"{p.Outlet.Id}:{p.Scope}")) == "Q10:local Q11:local Q12:local Q14:regional Q16:national Q21:national Q18:wire"
            && picks[3].Distance > 100 && picks[4].Distance == null && picks[5].Distance == null
            && string.Join(" ", anyLanguage.Select(p => p.Outlet.Id)) == "Q10 Q19 Q11 Q12 Q14 Q16 Q21 Q18"
            && string.Join(" ", france.Select(p => $"{p.Outlet.Id}:{p.Scope}")) == "Q15:national"
            && Atlas.OwnSite("https://news.example/") && Atlas.OwnSite("https://www.bbc.co.uk/radiokent/")
            && !Atlas.OwnSite("https://archive.example/papers/19132") && !Atlas.OwnSite("http://lists.example/ethnic.HTM")
            && !Atlas.OwnSite("https://news.example/?id=4") && !Atlas.OwnSite("not a url"),
        "The atlas proposes local, regional, national and wire outlets"
    );

    // 59.9
    var beat = Atlas.Topics.Where(t => t.Key is "contracts" or "courts").ToList();
    var plans = Sources.Plans([northbrook], beat);
    var london = Sources.Plans([new Area("London", "GB", 51.5072, -0.1276)], courts);
    var named = Sources.NamePlans("Kestrel Holdings", "0001234567", "");
    var contact = Sources.NamePlans("Kestrel", "", "desk@example.org");
    Check(
        string.Join(" | ", plans.Select(p => $"{p.Kind} {p.Name}")) == "search News mentioning Northbrook | records Federal Register: General Services Administration | records Federal Register: Small Business Administration | records Federal Register: Justice Department | records Court opinions mentioning Northbrook"
            && plans[0].Url == "https://api.gdeltproject.org/api/v2/doc/doc?mode=artlist&format=rss&maxrecords=50&sort=datedesc&timespan=1w&query=%22Northbrook%22%20%28contract%20OR%20procurement%20OR%20bid%20OR%20tender%20OR%20no-bid%20OR%20court%29"
            && plans[1].Url == "https://www.federalregister.gov/api/v1/documents.rss?conditions%5Bagencies%5D%5B%5D=general-services-administration"
            && plans[4].Url == "https://www.courtlistener.com/feed/search/?type=o&q=%22Northbrook%22"
            && plans[0].Scope == "search" && plans[1].Scope == "records" && plans[0].Why == "worldwide news search"
            && string.Join(" | ", london.Select(p => p.Name)) == "News mentioning London | GOV.UK: Courts"
            && london[1].Url == "https://www.gov.uk/search/news-and-communications.atom?keywords=courts"
            && Sources.Plans([places.Single(p => p.Name == "United States")], []).Single().Url.EndsWith("query=%22United%20States%22")
            && string.Join(" | ", named.Select(p => p.Name)) == "News mentioning Kestrel Holdings | Federal Register mentions of Kestrel Holdings | Court opinions mentioning Kestrel Holdings | SEC filings by Kestrel Holdings"
            && named[1].Url == "https://www.federalregister.gov/api/v1/documents.rss?conditions%5Bterm%5D=%22Kestrel%20Holdings%22"
            && named[3] is { Needs: true, Why: "Add an SEC contact in Settings to follow filings" }
            && named[3].Url == "https://www.sec.gov/cgi-bin/browse-edgar?action=getcompany&CIK=0001234567&type=&dateb=&owner=include&count=40&output=atom"
            && contact.Count == 3
            && contact[2].Url == "https://www.courtlistener.com/feed/search/?type=o&q=Kestrel",
        "Records and searches are planned for a beat and a name"
    );

    // 59.10
    Check(
        Atlas.Outlets.Count > 10000
            && Atlas.Outlets.All(o => o.Site.StartsWith("http") && o.Kind is "paper" or "online" or "broadcast" or "channel" or "wire" or "magazine")
            && Atlas.Countries.Count > 150
            && Atlas.Home("us") is { Name: "United States", IsCountry: true }
            && string.Join(",", Atlas.Topics.Select(t => t.Key)) == "local-government,contracts,courts,environment,health,labor,elections,education,policing,housing,business,technology,transport,energy",
        "The atlas ships with the app"
    );
}
// checks.md §60: track records, alerts, research tiles and sources that find sources (scores.md), offline.
static void ScoreChecks()
{
    var now = new DateTime(2026, 6, 15, 12, 0, 0, DateTimeKind.Utc);
    var zero = TimeSpan.Zero;
    static string O(DateTime d) => d.ToString("O");
    static Article A(long id, long feed, string date, string title) => new(id, title, $"https://f{feed}.example/{id}", "", date) { Feed = feed };
    static Feed F(long id, string kind, string name) => new(id, $"https://f{id}.example/rss", true, "Ready") { Kind = kind, Name = name };
    static string R(IEnumerable<Record> records) =>
        string.Join(" ", records.Select(r => $"{r.Feed}:{r.Stories}/{(int)Math.Round(r.Own * 100, MidpointRounding.ToEven)}/{r.First}/{r.Held}/{r.CopiedFrom}"));
    static string Shown(IEnumerable<Alert> alerts) => string.Join("\n", alerts.Select(a => $"{a.Kind}|{a.Title}|{a.Detail}|{a.Action}"));

    // 60.1
    var description = "<p>See <a href=\"https://other.example/a#x\">this</a>, <a href='/local'>that</a>,\n<a HREF=\"http://www.city.gov/notice\">the notice</a>, <a href=\"mailto:x@y.z\">mail</a> and\n<a href=\"https://other.example/a\">again</a>.</p>";
    var rss = $"<rss version=\"2.0\"><channel><title>News</title><item><title>Story</title><link>https://news.example/story</link><description>{System.Security.SecurityElement.Escape(description)}</description></item></channel></rss>";
    var item = Wire.Parse(rss, "https://news.example/feed").Single();
    Check(
        item.Links == "https://other.example/a\nhttp://www.city.gov/notice"
            && item.Body == Wire.Plain(description)
            && Wire.Links("", "https://a.example/").Count == 0,
        "Wire items keep their outbound links"
    );

    // 60.2
    var root = Path.Combine(Path.GetTempPath(), "rsn-scores-" + Guid.NewGuid().ToString("N"));
    try
    {
        using var desk = new Desk(root);
        var f = desk.AddSource("https://courier.example/rss", "feed", "Courier", new Dictionary<string, string>())!.Value;
        var added = desk.AddArticle("A story here", "https://courier.example/1", "b", "2026-06-15T10:00:00.0000000Z", f, "https://x.example/");
        var stored = desk.Articles().Single(a => a.Url == "https://courier.example/1");
        Feed Row() => desk.Feeds().Single(x => x.Id == f);
        var counts = new[] { desk.FeedFailed(f) };
        var since = Row().Since;
        counts = [.. counts, desk.FeedFailed(f), desk.FeedFailed(f)];
        var failing = Row();
        desk.FeedOk(f);
        var healed = Row();
        desk.FeedMoved(f, "https://courier.example/rss.xml");
        var moved = Row();
        desk.MoveFeed(f, "https://courier.example/rss.xml");
        var followed = Row();
        desk.Call("web", true, "", 1);
        desk.Call("web", false, "check", 1);
        var calls = desk.Calls(DateTime.UtcNow.AddDays(-1));
        var run = desk.Begin("a brief", "model.gguf");
        desk.RunCase(run, 7);
        Check(
            added
                && stored.Feed == f && stored.Seen.Length > 0 && stored.Links == "https://x.example/"
                && string.Join(",", counts) == "1,2,3"
                && since.Length > 0 && failing.Since == since && failing.Fails == 3
                && healed is { Fails: 0, Since: "" } && healed.Ok.Length > 0
                && moved.Moved == "https://courier.example/rss.xml"
                && followed is { Url: "https://courier.example/rss.xml", Moved: "", Status: "Ready", Fails: 0 }
                && calls.Count == 2 && calls[1] is { Ok: false, Note: "check" } && calls[0].Ok
                && desk.RunCases().GetValueOrDefault(run) == 7
                && Scores.Note("x asked us to slow down. It will…") == "limit"
                && Scores.Note("api.example answered 429.") == "limit"
                && Scores.Note("DuckDuckGo asked for a human check.") == "check"
                && Scores.Note("The operation timed out.") == "down",
            "Articles remember their feed, feeds their health, and research calls are kept"
        );
    }
    finally
    {
        Microsoft.Data.Sqlite.SqliteConnection.ClearAllPools();
        Directory.Delete(root, true);
    }

    // 60.3
    var feeds = new List<Feed> { F(1, "feed", "Courier"), F(2, "feed", "Wire"), F(3, "records", "Records") };
    var articles = new List<Article>
    {
        A(1, 1, "2026-06-01T08:00:00Z", "Water authority awards pipe contract to former board member firm"),
        A(2, 2, "2026-06-01T10:00:00Z", "Water authority awards pipe contract to former board member firm"),
        A(3, 3, "2026-06-02T09:00:00Z", "Authority awards pipe contract former board member firm notice"),
        A(4, 1, "2026-06-03T09:00:00Z", "Mayor opens library branch downtown today") with { Seen = "2026-06-15T11:00:00.0000000Z" },
        A(5, 2, "2026-06-04T09:00:00Z", "Ferry service cancelled after storm damage harbor"),
        A(6, 1, "2026-06-05T09:00:00Z", "Ferry service cancelled after storm damage harbor"),
        A(7, 2, "2026-06-05T10:00:00Z", "Ok"),
        A(8, 1, "2024-01-01T00:00:00Z", "Too old to count anything here"),
    };
    var records = Scores.Records(feeds, articles, now);
    Check(
        R(records) == "1:3/67/1/1/2 2:3/67/1/0/1 3:1/0/0/0/1"
            && records[0].Today == 1
            && Math.Round(records[0].Months[11] * 100) == 67
            && records[0].Months[10] == -1
            && Scores.Rank(records[0]) == -1
            && Scores.Bucket(-1) == "empty" && Scores.Bucket(0.1) == "none" && Scores.Bucket(0.3) == "little"
            && Scores.Bucket(0.5) == "some" && Scores.Bucket(0.7) == "most" && Scores.Bucket(0.9) == "nearly all",
        "Copies, stories and track records are counted"
    );

    // 60.4
    var coast = new List<Feed>
    {
        F(10, "feed", "Harbor Daily"),
        F(11, "feed", "Pelican Wire"),
        new(12, "https://bayside.example/feed", true, "answered 404")
        {
            Kind = "feed",
            Name = "Bayside Ledger",
            Fails = 4,
            Since = "2026-06-15T09:40:00.0000000Z",
            Moved = "https://bayside.example/rss.xml",
        },
        F(13, "feed", "Coastline Today"),
        F(14, "feed", "Quiet Paused") with { Enabled = false, Fails = 5 },
    };
    var scored = new List<Record>
    {
        new(10) { Before = (0.4, 40), Recent = (0.09, 22), CopiedFrom = 11 },
        new(11) { First = 6, Held = 5 },
        new(13) { Month = (0.03, 30), CopiedFrom = 11 },
    };
    var alerts = Scores.Alerts(coast, scored, [], now, zero, new HashSet<string>());
    Check(
        Shown(alerts)
                == "changed|Harbor Daily now reads like Pelican Wire|Own reporting fell from 40% to 9% in three weeks.|Pause it\n"
                    + "failing|Bayside Ledger, since 09:40|Moved to /rss.xml|Follow the move\n"
                    + "copies|Coastline Today adds nothing new|97% copies of Pelican Wire|Pause it\n"
                    + "right|Pelican Wire: 5 of 6 scoops held up|When it reports something first, others and the record agree 83% of the time.|See them"
            && string.Join(" ", alerts.Select(a => a.Key)) == "changed:10:2026-06 failing:12:2026-06-15T09:40:00.0000000Z copies:13:2026-06 right:11:2026-06"
            && Scores.Alerts(coast, scored, [], now, zero, new HashSet<string> { "copies:13:2026-06" }).Count == 3
            && Scores.When(new DateTime(2026, 6, 14, 9, 40, 0, DateTimeKind.Utc), now, zero) == "14 Jun 09:40",
        "Alerts say when a source changes hands, stops answering or adds nothing"
    );

    // 60.5
    var quiet = Enumerable.Range(0, 8)
        .Select(w => A(100 + w, 1 + w % 3, O(now.AddDays(-9 - (7 * w + 3))), "Authority audit delayed week"))
        .Append(A(200, 1, O(now.AddDays(-2)), "Week ahead in council"))
        .ToList();
    Check(
        string.Join("|", Scores.Quiet(quiet, now).Select(q => $"{q.Term} {q.Days} {q.Sources}")) == "audit 12 3|authority 12 3|delayed 12 3"
            && Shown(Scores.Alerts([], [], quiet, now, zero, new HashSet<string>()))
                == "quiet|Nobody has mentioned “audit” in 12 days|3 sources covered it most weeks before.|Open as a lead",
        "A subject that went quiet is noticed"
    );

    // 60.6
    long id = 0;
    Call C(string tool, DateTime at, bool ok, string note, long run = 0) => new(++id, tool, O(at), ok, note, run);
    var asked = new List<Call>
    {
        C("web", now.AddDays(-3), true, "", 1),
        C("web", now.AddDays(-2), true, "", 1),
        C("web", now.AddDays(-1), true, "", 1),
        C("web", now.AddHours(-2), false, "check"),
        C("web", now.AddHours(-1), false, "check"),
        C("courts", new DateTime(2026, 6, 15, 9, 40, 0, DateTimeKind.Utc), false, "down"),
        C("courts", new DateTime(2026, 6, 15, 10, 40, 0, DateTimeKind.Utc), false, "down"),
        C("courts", new DateTime(2026, 6, 15, 11, 40, 0, DateTimeKind.Utc), false, "down"),
        C("companies", now.AddDays(-1), true, "", 2),
        C("companies", now.AddDays(-1), true, "", 2),
        C("donations", now.AddHours(-3), false, "limit"),
        C("history", now.AddDays(-1), true, ""),
        C("spending", now.AddDays(-20), true, ""),
    };
    var tiles = Scores.Research(asked, new Dictionary<long, long> { [2] = 14 }, now, zero);
    Check(
        tiles.Count == 18
            && string.Join("\n", tiles.Take(7).Select(t => $"{t.Name}|{t.Dot}|{t.Line1}|{t.Line2}"))
                == "Court opinions|red|Not answering since 09:40|Nothing in cases yet\n"
                    + "Web search|amber|Asked for a human check 2 times|Add a Brave key\n"
                    + "Campaign donations|amber|Shared limit hit 1 time|Add a free key\n"
                    + "Company registries|green|2 answers this week|In RSN-014\n"
                    + "Historic newspapers|green|1 answer this week|Nothing in cases yet\n"
                    + "Internet Archive|green|1 answer this week|Nothing in cases yet\n"
                    + "DocumentCloud|green|No questions this week|Nothing in cases yet",
        "Research tiles show answers, limits, failures and cases"
    );

    // 60.7
    var citing = new List<Feed> { F(1, "feed", "A"), F(2, "feed", "B"), F(3, "feed", "C"), F(4, "feed", "D") with { Url = "https://courier.example/rss" } };
    const string common = "https://city.gov/notice\nhttps://www.youtube.com/watch?v=1\nhttps://courier.example/x";
    var linked = new List<Article>
    {
        A(1, 1, O(now.AddDays(-1)), "One") with { Links = common + "\nhttps://city.gov/other\nhttps://blog.example/p" },
        A(2, 2, O(now.AddDays(-1)), "Two") with { Links = common + "\nhttps://blog.example/p" },
        A(3, 3, O(now.AddDays(-1)), "Three") with { Links = common },
    };
    Check(
        string.Join(" | ", Scores.Cited(citing, linked, now).Select(c => $"{c.Host} {c.Feeds} {c.Links} {c.Url}")) == "city.gov 3 4 https://city.gov/",
        "Sources your sources cite are found"
    );

    // 60.8
    static Article Page(string url, string title) => new(0, title, url, "", "");
    var read = new List<Article>
    {
        Page("file:///C:/x.pdf", "X"),
        Page("https://www.youtube.com/watch?v=2", "Video"),
        Page("https://county.example/agenda", "Board agenda"),
        Page("https://courier.example/story", "Ours"),
        Page("https://www.state.example/procurement", ""),
        Page("https://county.example/minutes", "Minutes"),
        Page("https://a.example/1", "A"),
        Page("https://b.example/2", "B"),
    };
    var pages = Scores.CasePages(14, read, url => url.Contains("courier.example"));
    Check(
        string.Join("\n", pages.Select(p => $"{p.Name}|{p.Url}|{p.Why}"))
                == "Board agenda|https://county.example/agenda|RSN-014 relied on it\n"
                    + "state.example|https://www.state.example/procurement|RSN-014 relied on it\n"
                    + "A|https://a.example/1|RSN-014 relied on it"
            && pages.All(p => p is { Kind: "watch", Checked: true, State: "proposed" }),
        "Cases leave pages worth watching"
    );
}

static async Task Memory(Desk db, Article src)
{
    await Task.CompletedTask;
    Check(
        Desk.FollowUpArgument("lobbying", "Purdue Frederick Company, 1952") == "Purdue Frederick Company"
            && Desk.FollowUpArgument("spending", "Purdue Pharma | Sackler family") == "Purdue Pharma"
            && Desk.FollowUpArgument("filings", "Purdue Pharma (1996)") == "Purdue Pharma"
            && Desk.FollowUpArgument("web", "a, b | c d e f g h i j k l") == "a b c d e f g h i j",
        "Follow-up lookups get one name, and searches a short query"
    );
    Check(
        db.PassagesOfArticle(src.Id).Count > 0
            && db.Find("Rivergate inspectors", null).Any(p => p.Passage.Article == src.Id),
        "Every source is split into passages and searchable by words"
    );
    Check(db.CanSearchVectors, "The vector search extension loads");
    db.PrepareVectors("check", 3);
    var passage = db.PassagesOfArticle(src.Id)[0].Id;
    var other = db.PassagesOf(db.Find("Rivergate", null).Select(p => p.Passage.Id)).First(p => p.Id != passage).Id;
    db.PutVectors(false, [(passage, [1f, 0f, 0f]), (other, [0f, 1f, 0f])]);
    var near = db.Nearest(false, [0.9f, 0.1f, 0f], 2);
    Check(near.Count == 2 && near[0].Id == passage && near[0].Distance < near[1].Distance, "Vectors are stored and searched by meaning");
    var epa = db.Resolve("Environmental Protection Agency (EPA)", "organization");
    var mdeq = db.Resolve("Michigan Department of Environmental Quality", "organization");
    var gov = db.Resolve("Gov. Rick Snyder", "person");
    Check(
        db.Resolve("EPA", "organization") == epa
            && db.Resolve("Environmental Protection Agency", "organization") == epa
            && db.Resolve("MDEQ", "organization") == mdeq
            && db.Resolve("Rick Snyder", "person") == gov
            && db.Resolve("Rick Snyder's", "person") == gov
            && db.Resolve("Rick Scott", "person") != gov,
        "Names, titles and acronyms resolve to one party"
    );
    var memo = db.Keep(
        "City hired Veolia",
        "https://records.example/veolia",
        "In February 2015, the City of Flint paid Veolia $40,000 to review the water system. Veolia's report did not mention lead. Mayor Dayne Walling praised the review.",
        "2015-03-01"
    );
    var stored = Facts.Store(
        db,
        memo,
        new Facts.Found[]
        {
            new("City of Flint", "organization", "paid", "Veolia", "organization", "2015-02", "the City of Flint paid Veolia $40,000 to review the water system"),
            new("Dayne Walling", "person", "decided", "Veolia", "organization", "2015", "Mayor Dayne Walling praised the review of Veolia work"),
            new("Veolia", "organization", "knew_of", "lead", "text", "2015", "Veolia executives knew about lead in January"),
            new("City of Flint", "organization", "paid", "Halliburton", "organization", "2015", "the City of Flint paid Halliburton"),
        }
    );
    var facts = db.FactsFrom([memo.Id]);
    Check(
        stored == 2
            && facts.Any(f => f.Relation == "paid" && f.ObjectName == "Veolia" && f.Date == "2015-02")
            && facts.Any(f => f.SubjectName == "Dayne Walling" && f.Quote == "Mayor Dayne Walling praised the review."),
        "Facts are kept only when the source names both parties and states them"
    );
    Connected(db);
}
static void Connected(Desk db)
{
    var tip = db.Keep("Builder gave to mayor's campaign", "https://records.example/tip", "Acme Builders donated $25,000 to Friends of Jane Roe in March 2019.", "2019-04-01");
    var other = db.Keep("Harbor board minutes", "https://records.example/minutes", "Mayor Jane Roe chairs the Harbor Authority. The Harbor Authority awarded Acme Builders a $4 million dredging contract in June 2020. Jane Roe leads Friends of Jane Roe.", "2020-07-01");
    Facts.Store(db, tip, new RecordFact[] { new("Acme Builders", "organization", "donated_to", "Friends of Jane Roe", "organization", "2019-03", "Acme Builders donated $25,000 to Friends of Jane Roe in March 2019.") });
    Facts.Store(db, other, new RecordFact[]
    {
        new("Jane Roe", "person", "leads", "Harbor Authority", "organization", "2018", "Mayor Jane Roe chairs the Harbor Authority."),
        new("Harbor Authority", "organization", "contracted_with", "Acme Builders", "organization", "2020-06", "The Harbor Authority awarded Acme Builders a $4 million dredging contract in June 2020."),
        new("Jane Roe", "person", "leads", "Friends of Jane Roe", "organization", "", "Jane Roe leads Friends of Jane Roe."),
    });
    var id = db.SaveDraft(new("Builder and mayor", "A builder gave to a mayor's campaign.", [new("Donation", tip.Id, "Acme Builders donated $25,000 to Friends of Jane Roe")], "Was the contract connected?"), "fixture", [tip]);
    db.AddCaseSources(id, [tip.Id]);
    db.AddFigure(id, "Acme Builders", "organization", "Donor");
    db.AddFigure(id, "Jane Roe", "person", "Mayor");
    var links = Connections.Find(db, id);
    Check(
        links.Any(l => l.Kind == "chain" && l.Title.Contains("Friends of Jane Roe") && l.Facts.Length == 2),
        "Chains of sourced facts join subjects no single fact connects"
    );
    Check(
        links.Any(l => l.Kind == "timing" && l.Title.Contains("then Harbor Authority had a contract with Acme Builders")),
        "Money followed by a favor between the same circles is flagged"
    );
    Check(
        links.Any(l => l.Kind == "elsewhere" && l.Title.StartsWith("Jane Roe also appears")),
        "Subjects found in reporting outside the case resurface"
    );
    var saved = db.SaveLinks(id, links);
    foreach (var chain in saved.Where(l => l.Kind == "chain"))
        db.JudgeLink(chain.Id, "dismissed");
    var again = db.SaveLinks(id, Connections.Find(db, id));
    Check(again.Count == 0 && db.Links(id).All(l => l.Kind != "chain"), "Editors' rulings on links survive a new search");
    Check(Connections.Before("2019-03", "2020-06") && !Connections.Before("2019", "2019-06") && !Connections.Before("", "2020"), "Dates are only ordered when the order is certain");
    Holdings(db, id, tip, other);
}
static void Holdings(Desk db, long caseId, Article tip, Article other)
{
    var all = db.Search("Acme Builders", null, "everything", new());
    Check(all.Any(h => h.Kind == "party" && h.Title.Contains("Acme")) && all.Any(h => h.Kind == "fact") && all.Any(h => h.Kind == "source"),
        "The memory finds parties, facts and sources in one search");
    Check(db.Resurfaced(10).Any(r => r.Case.Id == caseId && r.Fact.Source == other.Id),
        "Facts outside a case about its parties come back into view");

    db.SetConfidential(other.Id, true);
    var b = Exports.Gather(db, "Acme", [("party", db.Known("Acme Builders")!.Id, "")], new());
    Check(!db.Shareable().Any(a => a.Id == other.Id)
            && !db.Search("dredging", null, "sources", new(Confidential: false)).Any()
            && db.Search("dredging", null, "sources", new()).Any()
            && b.LeftOut > 0 && b.Sources.All(a => a.Id != other.Id),
        "Confidential sources stay out of research and exports unless asked for");
    db.SetConfidential(other.Id, false);

    var col = db.AddCollection("Acme and the mayor");
    var acme = db.Known("Acme Builders")!.Id;
    var fact = db.FactsFrom([tip.Id]).First();
    Check(db.AddToCollection(col, [("party", acme), ("fact", fact.Id), ("source", other.Id)]) == 3
            && db.AddToCollection(col, [("fact", fact.Id)]) == 0, "Collections keep each thing once");
    var items = db.Items(col);
    db.MoveItem(items[2].Id, -2);
    db.NoteItem(items[0].Id, "Ask the clerk for the signed contract");
    items = db.Items(col);
    Check(items[0].Kind == "source" && items[1].Note.StartsWith("Ask the clerk"), "Collection items reorder and keep notes");

    var bundle = Exports.Gather(db, "Acme and the mayor", items.Select(i => (i.Kind, i.Ref, i.Note)), new());
    var dossier = Exports.Dossier(db, bundle);
    var csv = Exports.FactsCsv(bundle);
    System.Text.Json.JsonDocument.Parse(Exports.Json(db, bundle)).Dispose();
    System.Xml.Linq.XDocument.Parse(Exports.GraphMl(bundle));
    Check(dossier.Contains("[1]") && dossier.Contains("Acme Builders donated $25,000") && csv.Split('\n')[0].StartsWith("date,subject,relation"),
        "Exports cite numbered sources with exact quotes");
    var pack = Path.Combine(Path.GetTempPath(), $"rsn-pack-{Guid.NewGuid():N}.zip");
    try
    {
        Exports.Write(db, bundle, "pack", pack, new());
        using var zip = System.IO.Compression.ZipFile.OpenRead(pack);
        var sums = new StreamReader(zip.GetEntry("checksums.sha256")!.Open()).ReadToEnd().Split('\n', StringSplitOptions.RemoveEmptyEntries);
        bool ok = sums.Length >= 8 && sums.All(line =>
        {
            var parts = line.Trim().Split("  ", 2);
            using var e = zip.GetEntry(parts[1])!.Open();
            return Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(e)).Equals(parts[0], StringComparison.OrdinalIgnoreCase);
        });
        Check(ok && zip.Entries.Any(e => e.FullName.StartsWith("sources/")), "Evidence packs carry their sources and checksums that match");
    }
    finally
    {
        File.Delete(pack);
    }

    var roe = db.Known("Jane Roe")!.Id;
    var walling = db.Resolve("Jon Pike", "person", other.Id);
    db.Merge(roe, walling);
    Check(db.Aliases(roe).Contains("jon pike") && db.ActorById(walling) == null, "Two names merge into one party");
    var back = db.Split(roe, "jon pike");
    Check(back != roe && db.Aliases(back).Contains("jon pike") && !db.Aliases(roe).Contains("jon pike"), "A wrongly merged name splits back off");

    Reject(() => db.AddEditorFact("Acme Builders", "organization", "paid", "Jane Roe", "person", "2019", tip, "Acme paid Jane Roe in cash"));
    var mine = db.AddEditorFact("Acme Builders", "organization", "donated_to", "Friends of Jane Roe", "organization", "2019-03", tip, "Acme Builders donated $25,000 to Friends of Jane Roe in March 2019.");
    var edited = db.FactsByIds([fact.Id]).First();
    db.EditFact(edited.Id, "funded", "Friends of Jane Roe", "organization", "2019-03-15");
    var after = db.FactsByIds([fact.Id]).First();
    Check(after.Relation == "funded" && after.Date == "2019-03-15" && after.Status == "accepted", "Editors correct facts, and corrections count as checked");
    Check(mine >= 0, "Editors add facts only with a quotation the source contains");

    db.AddWatch("dredging permit");
    var seen = db.Watches().Single();
    Check(db.Fresh(seen) == 0, "A new watch starts with nothing new");
    db.Keep("Permit filed", "https://records.example/permit", "The Harbor Authority filed a dredging permit for the east channel.", "2021-01-01");
    Check(db.Fresh(db.Watches().Single()) == 1, "Watched searches count new sources that match");

    var story = new Article(0, Trial.Title, "https://example.invalid/trial", Trial.Story, Trial.Date);
    var perfect = new List<Facts.Found>
    {
        new("Harlow County Board of Commissioners", "organization", "approved", "Brightwell Engineering", "organization", "2023-06", "The Harlow County Board of Commissioners approved a $4.2 million contract with Brightwell Engineering in June 2023"),
        new("Martin Vale", "person", "works_for", "Brightwell Engineering", "organization", "", "Martin Vale, is the chief operating officer of Brightwell Engineering"),
        new("Brightwell Engineering", "organization", "donated_to", "Harlow Forward", "organization", "2022", "Campaign finance reports show Brightwell Engineering donated $15,000 to the Harlow Forward political action committee in 2022."),
        new("Brightwell Engineering", "organization", "part_of", "Calder Group", "organization", "", "Brightwell Engineering is a subsidiary of Calder Group, a holding company based in Denver."),
        new("Dana Okafor", "person", "paid", "Calder Group", "organization", "2021", "Okafor received consulting fees from Calder Group in 2021."),
    };
    var score = Trial.Score("check", perfect, 1);
    Check(score.Found == 4 && score.Invented == 1 && score.ExactQuotes >= 3, "The test story counts facts found and facts invented");
    Check(Trial.Result.Load("x", score.Save()) is { Found: 4, Invented: 1 }, "Test story results are kept");

    var gb = 1L << 30;
    var big = Advisor.Pick(24 * gb, 64 * gb, true);
    var cpu = Advisor.Pick(0, 16 * gb, false);
    Check(big["quick"].Billions < big["balanced"].Billions && big["balanced"].Billions < big["best"].Billions
            && big["balanced"].Billions >= 20 && Advisor.Estimate(big["best"]) <= 24 * gb
            && cpu["best"].Billions <= 15 && cpu["quick"].Billions <= cpu["balanced"].Billions,
        "Model picks fit the PC and differ by tier");
    var mistral = new Gguf("llama", "", "24B", 131072, 40, 5120, 32, 8, false, true);
    var qwen = new Gguf("qwen3", "", "8B", 40960, 36, 4096, 32, 8, false, true);
    Check(Advisor.Tune(14_300_000_000, mistral, 900_000_000, true, 24 * gb, 64 * gb) == new Advisor.Setup(32768, 999, true)
            && Advisor.Tune(14_300_000_000, mistral, 900_000_000, false, 0, 16 * gb) == new Advisor.Setup(4096, null, false)
            && Advisor.Tune(5_400_000_000, qwen, 0, true, 8 * gb, 32 * gb) == new Advisor.Setup(8192, 999, false)
            && Advisor.Tune(5_400_000_000, qwen, 0, false, 0, 32 * gb) == new Advisor.Setup(16384, null, false)
            && Advisor.Tune(5_400_000_000, null, 0, true, 24 * gb, 64 * gb) == new Advisor.Setup(65536, 999, false)
            && Advisor.Needed(1L << 30, null, 8192, 1L << 20) == (1L << 30) + (1L << 30) / 12 + (700L << 20) + (1L << 20),
        "Settings are recommended for the model and the PC");
    Check(Advisor.Caution("Qwen2.5-Coder-7B-Instruct-Q5_K_M.gguf", null).Contains("code") && Advisor.Caution("Qwen3-14B-Q4_K_M.gguf", null) == "",
        "A model tuned for code is pointed out");
    BroughtIn(db).GetAwaiter().GetResult();
    Threads(db);
    Patterned();
    Broken();
    var berth = Weighed(db);
    Capped();
    Shaped();
    Named(db, berth);
    Packed(db, berth);
    Refused(db);
    Exported(db, berth);
    Asked(db, berth);
    Harvested(db);
    var dock = Learnt(db, berth);
    Told(db, dock);
    Viewed(db, dock);
    Quick();
}
static System.Text.Json.Nodes.JsonNode Fixture(string path)
{
    using var stream = typeof(Program).Assembly.GetManifestResourceStream("fixtures/" + path)
        ?? throw new InvalidOperationException("Missing fixture " + path);
    return System.Text.Json.Nodes.JsonNode.Parse(stream)!;
}
static List<Fact> FixtureFacts(System.Text.Json.Nodes.JsonNode fixture)
{
    string Str(System.Text.Json.Nodes.JsonNode n, string key) => n[key]?.ToString() ?? "";
    long Num(System.Text.Json.Nodes.JsonNode n, string key) => n[key]?.GetValue<long>() ?? 0;
    return fixture["facts"]!.AsArray()
        .Select(n => new Fact(Num(n!, "id"), Num(n!, "subject"), Str(n!, "subjectName"), Str(n!, "subjectKind"), Str(n!, "relation"),
            Num(n!, "object"), Str(n!, "objectName"), Str(n!, "objectKind"), Str(n!, "value"), Str(n!, "date"), Num(n!, "source"),
            Str(n!, "quote"), Str(n!, "status") is "" ? "proposed" : Str(n!, "status"), "model",
            Str(n!, "modality") is "" ? "stated" : Str(n!, "modality"), "", Str(n!, "amount"), Str(n!, "role"), Str(n!, "place"), Str(n!, "until")))
        .ToList();
}
// Section 3b: every breaker writes exactly the lines its fixture expects (shared/spec/breakers.md 5).
static void Broken()
{
    foreach (var b in Breakers.All)
        Broke(b, Fixture("breakers/" + b.Id + ".json"));
    foreach (var pack in Packs.Builtin)
        foreach (var b in pack.Breakers)
            Broke(b, System.Text.Json.Nodes.JsonNode.Parse(pack.Files[$"fixtures/breakers/{b.Id}.json"])!);
}
static void Broke(Breakers.Breaker b, System.Text.Json.Nodes.JsonNode fixture)
{
    {
        var all = FixtureFacts(fixture);
        var usable = all.Where(f => f.Modality != "not").ToList();
        var caseSources = fixture["case"]!.AsArray().Select(n => n!.GetValue<long>()).ToHashSet();
        var titles = all.Select(f => f.Source).Distinct().ToDictionary(id => id, id => "source " + id);
        var context = Connections.Context(usable, caseSources, [], titles, [], null);
        var sources = fixture["sources"]!.AsArray().ToDictionary(
            n => n!["id"]!.GetValue<long>(),
            n => new Breakers.Source(n!["id"]!.GetValue<long>(), n["title"]!.ToString(), n["url"]!.ToString(), n["date"]!.ToString(), n["confidential"]!.GetValue<bool>()));
        var fine = fixture["fine"]!.AsObject().ToDictionary(p => long.Parse(p.Key), p => p.Value!.ToString());
        context.Fine = id => fine.GetValueOrDefault(id, "");
        var rulings = fixture["rulings"]!.AsArray().Select(n => new Breakers.Ruling(
            n!["pattern"]!.ToString(), n["status"]!.ToString(), n["reason"]!.ToString(),
            n["facts"]!.AsArray().Select(x => x!.GetValue<long>()).ToArray(), n["against"]!.AsArray().Select(x => x!.ToString()).ToArray())).ToList();
        var evidence = new Breakers.Evidence(all, sources, id => fine.GetValueOrDefault(id, ""), rulings);
        var links = fixture["links"]!.AsArray();
        var expect = fixture["expect"]!.AsArray();
        var ok = links.Count == expect.Count;
        for (int i = 0; ok && i < links.Count; i++)
        {
            var ids = links[i]!["facts"]!.AsArray().Select(x => x!.GetValue<long>()).ToArray();
            var link = new Link(0, 0, links[i]!["kind"]!.ToString(), "fixture:" + i, "", "", ids, 1, "new", "", links[i]!["pattern"]!.ToString());
            var lines = Breakers.Lines(b, link, ids.Select(id => evidence.ById[id]).ToList(), context, evidence);
            var want = expect[i]!.AsArray().Select(x => x!.ToString()).ToList();
            ok = lines.SequenceEqual(want);
            if (!ok)
                Console.Error.WriteLine($"{b.Id} link {i}: got [{string.Join(" | ", lines)}]");
        }
        Check(ok, "Breaker " + b.Id);
    }
}
// Section 3c: links on a desk carry strength, confidence, for and against; dismissal reasons are learned.
// Section 3c: at most 60 links show, shared out across the sets (patterns.md 1).
static void Capped()
{
    var sets = Enumerable.Range(0, 24)
        .Select(i => Enumerable.Range(0, 5).Select(j => new Link(0, 0, "timing", $"s{i}:{j}", "", "", [], 1, "new", "")).ToList())
        .ToList();
    sets[1] = sets[1].Take(1).ToList();
    var kept = Connections.Capped(sets);
    var expected = Enumerable.Range(0, 24).SelectMany(i => Enumerable.Range(0, i == 1 ? 1 : i <= 13 ? 3 : 2).Select(j => $"s{i}:{j}")).ToList();
    Check(kept.Count == 60 && kept.Select(l => l.Signature).SequenceEqual(expected), "No more than 60 links show, shared out across the sets");
}
static long Weighed(Desk db)
{
    var grant = db.Keep("Port grant record", "https://records.example/port-grant", "Tern Logistics donated $40,000 to Friends of Orrin Marsh in April 2021.", "2021-05-01");
    var minutes = db.Keep("Port council minutes", "https://council.example/minutes-2022", "Orrin Marsh chairs the Port Council. The Port Council awarded Tern Logistics a berth contract in January 2022. Orrin Marsh leads Friends of Orrin Marsh.", "2022-02-01");
    var column = db.Keep("Dock talk", "https://news.example/opinion/dock-talk", "Tern Logistics donated to Friends of Orrin Marsh in April 2021, and look what happened.", "2022-03-01");
    Facts.Store(db, grant, new RecordFact[] { new("Tern Logistics", "organization", "donated_to", "Friends of Orrin Marsh", "organization", "2021-04", "Tern Logistics donated $40,000 to Friends of Orrin Marsh in April 2021.") });
    Facts.Store(db, minutes, new RecordFact[]
    {
        new("Orrin Marsh", "person", "leads", "Port Council", "organization", "2019", "Orrin Marsh chairs the Port Council."),
        new("Port Council", "organization", "contracted_with", "Tern Logistics", "organization", "2022-01", "The Port Council awarded Tern Logistics a berth contract in January 2022."),
        new("Orrin Marsh", "person", "leads", "Friends of Orrin Marsh", "organization", "", "Orrin Marsh leads Friends of Orrin Marsh."),
    });
    Facts.Store(db, column, new RecordFact[] { new("Tern Logistics", "organization", "donated_to", "Friends of Orrin Marsh", "organization", "2021-04", "Tern Logistics donated to Friends of Orrin Marsh in April 2021, and look what happened.") });
    var id = db.SaveDraft(new("Port berth", "A shipper gave to a council chair's group.", [new("Donation", grant.Id, "Tern Logistics donated $40,000")], "Was the berth connected?"), "fixture", [grant]);
    db.AddCaseSources(id, [grant.Id]);
    db.AddFigure(id, "Tern Logistics", "organization", "Donor");
    db.AddFigure(id, "Orrin Marsh", "person", "Chair");
    Link? Timed(IEnumerable<Link> links, long source) =>
        links.FirstOrDefault(l => l.Pattern == "timing.money-then-favor" && db.FactsByIds(l.Facts).Any(f => f.Source == source && f.Relation == "donated_to"));
    var found = Connections.Find(db, id);
    var plain = Timed(found, grant.Id);
    var opinion = Timed(found, column.Id);
    db.SaveLinks(id, found);
    var stored = Timed(db.Links(id), grant.Id);
    Check(
        plain != null && opinion != null && stored != null
            && plain.Strength > 0 && plain.Strength <= 1
            && plain.Confidence > opinion.Confidence && plain.Confidence < 1
            && plain.Support.Split('\n').Contains("2 independent sources")
            && plain.Support.Split('\n').Any(l => l.EndsWith(": also in 1 other source"))
            && opinion.Against.Split('\n').Contains("src.opinion\tDock talk is opinion, not reporting.")
            && !plain.Against.Contains("src.opinion")
            && stored.Confidence == plain.Confidence && stored.Support == plain.Support && stored.Against == plain.Against && stored.Strength == plain.Strength,
        "Links carry strength, confidence and the case for and against them"
    );
    var dismissed = Timed(db.Links(id), column.Id)!;
    db.JudgeLink(dismissed.Id, "dismissed", "identity");
    var again = Timed(Connections.Find(db, id), grant.Id);
    db.JudgeLink(stored.Id, "dismissed", "not a reason");
    var unknownReason = db.LinkById(stored.Id)!.Reason;
    db.JudgeLink(stored.Id, "new");
    Check(
        db.LinkById(dismissed.Id)!.Reason == "identity" && unknownReason == "" && db.LinkById(stored.Id)!.Reason == ""
            && again != null && again.Confidence < plain.Confidence
            && again.Against.Split('\n').Contains("ruling.reason\tAn editor dismissed a link between Tern Logistics and Friends of Orrin Marsh and Port Council: Same name, different party.")
            && again.Against.Split('\n').Contains("ruling.record\tEditors dismissed 1 of 1 links like this"),
        "Editors' reasons for dismissing teach the finder"
    );
    return id;
}
// Section 3c: a shape nobody wrote a pattern for is found among ordinary facts (generate.md 1).
static void Shaped()
{
    var fixture = Fixture("patterns/shape.unusual.json");
    var facts = FixtureFacts(fixture);
    var caseSources = fixture["case"]!.AsArray().Select(n => n!.GetValue<long>()).ToHashSet();
    var titles = facts.Select(f => f.Source).Distinct().ToDictionary(id => id, id => "source " + id);
    var sets = Connections.RunSets(Patterns.Sets, Connections.Context(facts, caseSources, [], titles, [], null));
    var shapes = sets[^1];
    long[] planted = [1, 2, 3];
    Check(
        Patterns.Sets[^1].Patterns.Single().Operator == "shape"
            && shapes.Count > 0 && shapes[0].Facts.Order().SequenceEqual(planted)
            && sets.Take(sets.Count - 1).All(s => s.All(l => !planted.All(l.Facts.Contains))),
        "An unusual shape is found without a pattern for it"
    );
}
// Section 3c: an editor names a link's shape, and the library runs it first (generate.md 3).
static void Named(Desk db, long berth)
{
    var link = db.Links(berth).First(l => l.Pattern == "timing.money-then-favor");
    var id = db.NamePattern(link.Id, "Berth for {donations}!");
    var taken = db.NamePattern(link.Id, "berth for donations");
    var empty = db.NamePattern(link.Id, " !! ");
    var found = Connections.Find(db, berth);
    var first = found.FirstOrDefault();
    Check(
        id == "named.berth-for-donations" && taken == "" && empty == "" && db.NamedPatterns().Count == 1
            && first != null && first.Pattern == id && first.Kind == "chain" && first.Facts.Order().SequenceEqual(link.Facts.Order())
            && first.Title.StartsWith("Berth for donations!: Tern Logistics donated to Friends of Orrin Marsh; Port Council had a contract with Tern Logistics")
            && found.Count(l => l.Pattern == id) == 2,
        "An editor names a shape, and the library runs it first"
    );
}
// A sample pack of shared/fixtures/packs, written out to a folder as an editor would have it.
static string SamplePack(string name)
{
    var folder = Path.Combine(Path.GetTempPath(), $"rsn-domain-pack-{Guid.NewGuid():N}");
    var assembly = typeof(Program).Assembly;
    var prefix = $"fixtures/packs/{name}/";
    foreach (var resource in assembly.GetManifestResourceNames())
    {
        var path = resource.Replace('\\', '/');
        if (!path.StartsWith(prefix, StringComparison.Ordinal))
            continue;
        var file = Path.Combine([folder, .. path[prefix.Length..].Split('/')]);
        Directory.CreateDirectory(Path.GetDirectoryName(file)!);
        using var from = assembly.GetManifestResourceStream(resource)!;
        using var to = File.Create(file);
        from.CopyTo(to);
    }
    return folder;
}
// Section 3c: a pack written as data alone, once imported, finds its cases; removed, it stops (packs.md 6).
static void Packed(Desk db, long berth)
{
    var folder = SamplePack("harbour");
    var pack = db.ImportPack(folder);
    Directory.Delete(folder, true);
    var copy = Path.Combine(db.Root, "packs", "harbour");
    var copied = File.Exists(Path.Combine(copy, "pack.json")) && File.Exists(Path.Combine(copy, "patterns.json"))
        && File.Exists(Path.Combine(copy, "fixtures", "patterns", "harbour.donor-contractor.json")) && !File.Exists(Path.Combine(copy, "notes.txt.json"));
    var imported = db.ImportedPacks();
    var found = Connections.Find(db, berth).Where(l => l.Pattern == "harbour.donor-contractor").ToList();
    db.RemovePack("harbour");
    var after = Connections.Find(db, berth);
    Check(
        pack.Id == "harbour" && copied && imported.Count == 1 && imported[0].Author == "Harbour Desk" && imported[0].Version == "2"
            && found.Count == 2 && found.All(l => l.Title == "Tern Logistics gave to Friends of Orrin Marsh (2021-04), then won a contract from Port Council (2022-01)")
            && after.All(l => l.Pattern != "harbour.donor-contractor") && !Directory.Exists(copy) && db.ImportedPacks().Count == 0,
        "A domain pack written as data alone finds its cases"
    );
}
// Section 3c: a pack that names code, a path or another's ids is refused whole (packs.md 3).
static void Refused(Desk db)
{
    var builtin = Path.Combine(Path.GetTempPath(), $"rsn-domain-pack-{Guid.NewGuid():N}");
    foreach (var (name, bytes) in Packs.Builtin[0].Files)
    {
        var file = Path.Combine([builtin, .. name.Split('/')]);
        Directory.CreateDirectory(Path.GetDirectoryName(file)!);
        File.WriteAllBytes(file, bytes);
    }
    string[] folders = [SamplePack("bad-reserved"), SamplePack("bad-code"), SamplePack("bad-path"), SamplePack("bad-prefix"), builtin];
    var refused = folders.Count(folder =>
    {
        try
        {
            db.ImportPack(folder);
            return false;
        }
        catch (InvalidDataException)
        {
            return true;
        }
    });
    foreach (var folder in folders)
        Directory.Delete(folder, true);
    Check(
        refused == 5 && db.ImportedPacks().Count == 0 && !Directory.Exists(Path.Combine(db.Root, "packs", "bad-code"))
            && Packs.Builtin.Select(p => p.Id).SequenceEqual(["shells", "public-contracts", "campaign-money", "lobbying-and-influence", "charities-and-nonprofits", "markets", "buyouts", "digital-currency", "sanctions-and-trade", "tech-infrastructure", "data-and-surveillance", "energy-and-utilities", "pollution-and-permits", "land-and-housing", "farming-and-food", "drugs-and-devices", "health-billing", "work-and-supply-chains", "policing-and-courts", "schools-and-universities", "media-and-influence"]),
        "A pack that would run code or break a rule is refused"
    );
}
// Section 3c: the newsroom's named patterns leave as a pack and come back in (packs.md 7).
static void Exported(Desk db, long berth)
{
    var folder = Path.Combine(Path.GetTempPath(), $"rsn-domain-pack-{Guid.NewGuid():N}");
    var pack = db.ExportPack(folder, "port-desk", "Port desk", "Port Desk", "Shapes our editors named.");
    var imported = db.ImportPack(folder);
    Directory.Delete(folder, true);
    var found = Connections.Find(db, berth);
    db.RemovePack("port-desk");
    Check(
        pack.Sets.Count == 1 && pack.Sets[0].Patterns.Count == 1 && pack.Sets[0].Patterns[0].Id == "port-desk.berth-for-donations"
            && pack.Sources.SequenceEqual(["Patterns named by the editors of Port Desk"]) && imported.Author == "Port Desk"
            && found.Count(l => l.Pattern == "port-desk.berth-for-donations") == 2,
        "The newsroom's named patterns travel as a pack"
    );
}
// Section 3c: lenses cross every domain; a case's questions become its research steps (packs.md 5).
static void Asked(Desk db, long berth)
{
    var crossing = Lenses.Crossing([.. Lenses.All, .. Packs.Builtin.SelectMany(p => p.Lenses)], [.. Lenses.Domains, .. Packs.Builtin.SelectMany(p => p.Domains)]);
    var added = db.AskLenses(berth);
    var again = db.AskLenses(berth);
    var asked = db.FollowUps(berth).Where(f => f.Link == 0).ToList();
    string[] want =
    [
        "companies|Tern Logistics|Who really owns Tern Logistics?",
        "filings|Friends of Orrin Marsh beneficial owner|Who controls Friends of Orrin Marsh behind its nonprofits and charities structure?",
        "donations|Tern Logistics|Whom has Tern Logistics given political money to?",
        "web|Friends of Orrin Marsh registered address|Which other nonprofits and charities share Friends of Orrin Marsh's owners, address or agent?",
        "ties|Tern Logistics|Who are Tern Logistics' documented partners, relatives and boards?",
        "documents|Friends of Orrin Marsh accounts|Where did the money in Friends of Orrin Marsh come from, and where did it go?",
        "spending|Tern Logistics|What public money has Tern Logistics received?",
        "web|Friends of Orrin Marsh foreign investor|Is there foreign money behind Friends of Orrin Marsh?",
    ];
    Check(crossing == 12942 && added == 8 && again == 0 && asked.Select(f => $"{f.Tool}|{f.Argument}|{f.Question}").SequenceEqual(want),
        "Lenses cross every domain, and a case's questions become research steps");
}
// Section 3c: connections for a case among 100,000 facts are found within the budget (connections.md 11).
static void Quick()
{
    ulong x = 1;
    int R(int m)
    {
        x = x * 6364136223846793005UL + 1442695040888963407UL;
        return (int)((x >> 33) % (ulong)m);
    }
    const int parties = 20000;
    string[] kinds = ["person", "organization", "person", "organization", "organization", "place", "thing"];
    var facts = new List<Fact>();
    for (var i = 1; i <= 100000; i++)
    {
        long s = 1 + R(R(parties) + 1);
        long o = 1 + R(parties);
        if (o == s)
            o = s % parties + 1;
        var relation = Facts.Common[R(Facts.Common.Length - 1)];
        var year = 2005 + R(18);
        var month = 1 + R(12);
        facts.Add(new Fact(i, s, "Party " + s, kinds[s % kinds.Length], relation, o, "Party " + o, kinds[o % kinds.Length], "",
            $"{year}-{month:00}", 1 + (i - 1) / 4, "q", i % 3 == 0 ? "record" : "found", "model"));
    }
    var clock = System.Diagnostics.Stopwatch.StartNew();
    var titles = facts.Select(f => f.Source).Distinct().ToDictionary(id => id, id => "source " + id);
    var context = Connections.Context(facts, Enumerable.Range(1, 10).Select(i => (long)i).ToHashSet(), [], titles, [], null);
    context.Evidence = new(facts, titles.Keys.ToDictionary(id => id, id => new Breakers.Source(id, "source " + id, "", "", false)), _ => "", []);
    var kept = Connections.Capped(Connections.RunSets(Patterns.Sets, context));
    var seconds = clock.Elapsed.TotalSeconds;
    Console.Error.WriteLine($"100,000 facts: {seconds:0.00} s, {kept.Count} links");
    Check(kept.Count > 0 && seconds < 8, "Connections among 100,000 facts are found in under 8 seconds");
}
// Section 3a: every pattern with a fixture finds exactly what the fixture expects (shared/spec/patterns.md 8).
static void Patterned()
{
    foreach (var set in Patterns.Sets)
        foreach (var pattern in set.Patterns.Where(p => p.Fixture != ""))
            Matched(set, pattern, Fixture(pattern.Fixture));
    foreach (var pack in Packs.Builtin)
        foreach (var set in pack.Sets)
            foreach (var pattern in set.Patterns.Where(p => p.Fixture != ""))
                Matched(set, pattern, System.Text.Json.Nodes.JsonNode.Parse(pack.Files["fixtures/" + pattern.Fixture])!);
}
static void Matched(Patterns.Set set, Patterns.Pattern pattern, System.Text.Json.Nodes.JsonNode fixture)
{
        {
            string Str(System.Text.Json.Nodes.JsonNode n, string key) => n[key]?.ToString() ?? "";
            var facts = FixtureFacts(fixture).Where(f => f.Modality != "not").ToList();
            var caseSources = fixture["case"]!.AsArray().Select(n => n!.GetValue<long>()).ToHashSet();
            var board = fixture["board"]!.AsArray().Select(n => n!.GetValue<long>()).ToHashSet();
            var titles = facts.Select(f => f.Source).Distinct().ToDictionary(id => id, id => "source " + id);
            var caseOf = fixture["cases"]?.AsObject().ToDictionary(p => long.Parse(p.Key), p => p.Value!.ToString()) ?? [];
            var context = Connections.Context(facts, caseSources, board, titles, caseOf, null);
            var fine = fixture["fine"]?.AsObject().ToDictionary(p => long.Parse(p.Key), p => p.Value!.ToString()) ?? [];
            context.Fine = id => fine.GetValueOrDefault(id, "");
            foreach (var s in fixture["sources"]?.AsArray() ?? [])
                context.Sources[s!["id"]!.GetValue<long>()] = new Article(s["id"]!.GetValue<long>(), Str(s, "title"), Str(s, "url"), Str(s, "body"), Str(s, "date"));
            context.Portraits = fixture["pictures"]?.AsArray()
                .Select(p => new Traces.Portrait(p!["party"]!.GetValue<long>(), Str(p, "sha256"), Str(p, "page"))).ToList() ?? [];
            var got = Patterns.Run(set, pattern, context).ToList();
            var expect = fixture["expect"]!.AsArray();
            Check(
                got.Count == expect.Count
                    && got.Zip(expect).All(x => x.First.Signature == Str(x.Second!, "signature") && x.First.Title == Str(x.Second!, "title")
                        && x.First.Score == x.Second!["score"]!.GetValue<double>()),
                "Pattern " + pattern.Id
            );
        }
}
// Check 57a: unnamed people, misspellings and pictures, on a desk of their own (checks.md 57a).
static void Traced()
{
    var root = Path.Combine(Path.GetTempPath(), $"rsn-traces-{Guid.NewGuid():N}");
    bool ok;
    using (var side = new Desk(root))
    {
        const string U = "an unnamed senior official at the Northbrook Water Authority";
        const string Water = "Northbrook Water Authority";
        var memo = side.Keep("Water memo", "https://nbwater.example/memo-1",
            "A senior official at the Northbrook Water Authority, who asked not to be named, said the report was pulled. Marcus Hale leads the Northbrook Water Authority. Staff will recieve bids.", "2026-01-10");
        var brief = side.Keep("Water brief", "https://courier.example/brief",
            "A senior official at the Northbrook Water Authority said the vote was close.", "2026-01-12");
        var note = side.Keep("Water note", "https://pelican.example/note",
            "A senior official at the Northbrook Water Authority, speaking on condition of anonymity, confirmed the award. Maintainance is seperate.", "2026-01-15");
        Facts.Found Official(string quote) =>
            new(U, "person", "works for", Water, "organization", "2026-01", quote, Family: "employment", Role: "senior official");
        var inMemo = Facts.Store(side, memo, [
            Official("A senior official at the Northbrook Water Authority, who asked not to be named, said the report was pulled."),
            new("Marcus Hale", "person", "leads", Water, "organization", "", "Marcus Hale leads the Northbrook Water Authority.", Family: "governance"),
        ]);
        var inBrief = Facts.Store(side, brief, [Official("A senior official at the Northbrook Water Authority said the vote was close.")]);
        var inNote = Facts.Store(side, note, [Official("A senior official at the Northbrook Water Authority, speaking on condition of anonymity, confirmed the award.")]);
        var m = side.FactsFrom([memo.Id]).FirstOrDefault(f => f.SubjectName == U);
        var n = side.FactsFrom([note.Id]).FirstOrDefault(f => f.SubjectName == U);
        var misspelt = side.Misspelt();
        var seperate = side.SourcesMisspelling("seperate");
        side.Forget(note.Id);

        var caseId = side.SaveDraft(
            new Draft("Water memo", "An official spoke.", [new("The report was pulled.", memo.Id, "said the report was pulled")], "Who pulled it?"),
            "fixture", [memo]);
        Directory.CreateDirectory(root);
        var (one, two, other) = (Path.Combine(root, "one.jpg"), Path.Combine(root, "two.jpg"), Path.Combine(root, "other.jpg"));
        File.WriteAllBytes(one, [1, 2, 3]);
        File.WriteAllBytes(two, [1, 2, 3]);
        File.WriteAllBytes(other, [1, 2, 3]);
        foreach (var (name, kind, file) in new[] { ("Marcus Hale", "person", one), (Water, "organization", two), ("Nobody Known", "person", other) })
        {
            side.AddFigure(caseId, name, kind, "");
            side.SetPicture(caseId, name, file, null, true);
        }
        var portraits = side.Portraits().Select(p => $"{side.ActorById(p.Party)?.Name} {p.Sha} {p.Page}").Order(StringComparer.Ordinal).ToArray();
        const string sha = "039058c6f2c0cb492c533b0a4d14ef77cc0f78abccced5287d84a1a2011cfb81";
        ok = inMemo == 2 && inBrief == 0 && inNote == 1 && m != null && n != null && m.Subject != n.Subject
            && side.Fine(m.Subject) == "person/unnamed" && side.Resolve(U, "person", memo.Id) == m.Subject
            && misspelt.GetValueOrDefault(memo.Id)?.SequenceEqual(["recieve"]) == true
            && misspelt.GetValueOrDefault(note.Id)?.SequenceEqual(["maintainance", "seperate"]) == true
            && seperate.SequenceEqual([note.Id]) && side.SourcesMisspelling("seperate").Count == 0
            && portraits.SequenceEqual([$"Marcus Hale {sha} ", $"{Water} {sha} "]);
    }
    try { Directory.Delete(root, true); } catch (IOException) { }
    Check(ok, "Unnamed people stay apart, and misspellings and pictures are read from what the desk keeps");
}

// Checks 52-57: the relation tree, wordings, fact details and identifiers (shared/spec/research.md 6).
static void Threads(Desk db)
{
    var keys = Ontology.Relations.Select(r => r.Key).ToHashSet();
    Check(Facts.Common.All(k => Ontology.Get(k) != null)
            && Facts.Phrase("paid") == "paid" && Facts.Phrase("works_for") == "works or worked for"
            && Facts.Family("lobbied") == "money" && Facts.Family("regulates") == "power" && Facts.Family("knew_of") == "warning"
            && Ontology.Relations.Count >= 250 && Ontology.Families.Count() == 29
            && Ontology.Relations.All(r => r.Parent == "" || keys.Contains(r.Parent))
            && Ontology.Top("awarded_contract_to") == "favor" && Ontology.Top("paid") == "money" && Ontology.Top("nonsense") == "other"
            && Ontology.Under("bribed", "money") && !Ontology.Under("paid", "favor")
            && Ontology.Fine("Organization/Shell Company", "organization") == "organization/shell company"
            && Ontology.Fine("asset/vessel", "thing") == "asset/vessel" && Ontology.Fine("asset/spaceship", "thing") == "asset"
            && Ontology.Fine("person/lobbyist", "organization") == "" && Ontology.Fine("", "person") == "",
        "The relation tree keeps every old relation and places the new ones");

    (string Wording, string Family, string Key)[] wordings =
    [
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
    ];
    Check(wordings.All(w => Ontology.Map(w.Wording, w.Family) == w.Key), "Relations in a source's own words find their place");

    var deal = db.Keep(
        "Harbor deal",
        "https://records.example/harbor-deal",
        "Kestrel Holdings, a shell company, wired $2 million to Marlow Dredging in May 2021, prosecutors allege. Ann Pike served as chair of the Harbor Authority from 2016 to 2022 in Port Ellis.",
        "2021-06-01"
    );
    var stored = Facts.Store(db, deal, new Facts.Found[]
    {
        new("Kestrel Holdings", "organization", "wired money to", "Marlow Dredging", "organization", "2021-05",
            "Kestrel Holdings, a shell company, wired $2 million to Marlow Dredging in May 2021, prosecutors allege.",
            SubjectType: "organization/shell company", Family: "money", ObjectType: "organization/company", Amount: "$2 million", Modality: "alleged"),
        new("Ann Pike", "person", "served as chair of", "Harbor Authority", "organization", "2016",
            "Ann Pike served as chair of the Harbor Authority from 2016 to 2022 in Port Ellis.",
            SubjectType: "person/official", Family: "governance", Until: "2022", Role: "chair", Place: "Port Ellis"),
    });
    var dealFacts = db.FactsFrom([deal.Id]);
    var wire = dealFacts.FirstOrDefault(f => f.SubjectName == "Kestrel Holdings");
    var chair = dealFacts.FirstOrDefault(f => f.SubjectName == "Ann Pike");
    Check(stored == 2 && wire != null && chair != null
            && wire.Relation == "transferred_to" && wire.Modality == "alleged" && wire.Amount == "$2 million" && wire.Phrase == "wired money to"
            && wire.Sentence == "Kestrel Holdings transferred money to Marlow Dredging (2021-05) [alleged]"
            && chair.Relation == "chairs" && chair.Role == "chair" && chair.Place == "Port Ellis" && chair.Until == "2022" && chair.Date == "2016"
            && chair.Modality == "stated" && chair.Sentence == "Ann Pike chairs Harbor Authority (2016)"
            && db.Fine(wire.Subject) == "organization/shell company" && db.Fine(wire.Object) == "organization/company" && db.Fine(chair.Subject) == "person/official",
        "Facts keep how sure the source is, sums, roles, places and end dates");

    var minutes = db.Keep("Meeting minutes", "https://records.example/no-meeting", "Ann Pike did not meet Kestrel Holdings in 2021, the minutes show.", "2021-07-01");
    Facts.Store(db, minutes, new Facts.Found[]
    {
        new("Ann Pike", "person", "met", "Kestrel Holdings", "organization", "2021", "Ann Pike did not meet Kestrel Holdings in 2021, the minutes show.",
            Family: "contact", Modality: "not"),
    });
    var never = db.FactsFrom([minutes.Id]).FirstOrDefault();
    var usable = Connections.Usable(db);
    Check(never != null && never.Modality == "not" && never.Relation == "met_with"
            && never.Sentence == "Ann Pike met with Kestrel Holdings (2021) [did not happen]"
            && !usable.Any(f => f.Id == never.Id) && usable.Any(f => f.Id == wire!.Id),
        "Facts that did not happen join nothing");

    const string text =
        "Write to Tips@Kestrel-Holdings.com or call +44 20 7946 0958. The US desk is on (212) 555-0187. "
        + "See https://www.kestrel-holdings.com/about and marlowdredging.co.uk. LEI 5493001KJTIIGC8Y1R12; "
        + "IBAN GB82 WEST 1234 5698 7654 32, not GB00 WEST 1234 5698 7654 32. The tanker IMO 9074729, not IMO 1234568. "
        + "EIN 12-3456789, company number 01234567. Payments went to 0x52908400098527886E0F7030069857D2E4169EE7 "
        + "and bc1qar0srrr7xfkvy5l643lydnw9re59gtzzwf5mdq in 2019.";
    string[] expected =
    [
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
    ];
    var read = Identifiers.Read(text).Select(m => m.Kind + " " + m.Value).ToArray();
    Check(read.SequenceEqual(expected), "Identifiers are read exactly from text");

    var filing = db.Keep("Kestrel filing", "https://records.example/kestrel-filing", "Kestrel Holdings (company number 01234567) lists tips@kestrel-holdings.com.", "2021-08-01");
    var again = db.Keep("Kestrel filing", "https://records.example/kestrel-filing", "Kestrel Holdings (company number 01234567) lists tips@kestrel-holdings.com.", "2021-08-01");
    var mentioned = db.Mentions(filing.Id).Select(m => m.Kind + " " + m.Value).ToArray();
    var sharing = db.SourcesMentioning("email", "tips@kestrel-holdings.com");
    db.Forget(filing.Id);
    Check(again.Id == filing.Id
            && mentioned.SequenceEqual(["company number 01234567", "email tips@kestrel-holdings.com", "web domain kestrel-holdings.com"])
            && sharing.SequenceEqual([filing.Id]) && db.SourcesMentioning("email", "tips@kestrel-holdings.com").Count == 0,
        "Sources are scanned for identifiers once");
    Traced();
}
static async Task BroughtIn(Desk db)
{
    var folder = Path.Combine(Path.GetTempPath(), $"rsn-files-{Guid.NewGuid():N}");
    Directory.CreateDirectory(folder);
    var restoreRoot = Path.Combine(Path.GetTempPath(), $"rsn-restore-{Guid.NewGuid():N}");
    var backup = Path.Combine(Path.GetTempPath(), $"rsn-backup-{Guid.NewGuid():N}.zip");
    try
    {
        File.WriteAllText(Path.Combine(folder, "notes.txt"), "Call with the harbor clerk: the dredging bid was reopened twice before Acme Builders won it.");
        File.WriteAllText(Path.Combine(folder, "tip.eml"),
            "From: Source <source@example.org>\r\nTo: Desk <desk@example.org>\r\nSubject: =?UTF-8?Q?Harbor_contract_=E2=80=94_minutes?=\r\nDate: Tue, 3 Mar 2020 10:00:00 +0000\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nThe board minutes from June show the vote on the dredging contract was 4=\r\n to 3.\r\n");
        var docx = Path.Combine(folder, "memo.docx");
        using (var zip = System.IO.Compression.ZipFile.Open(docx, System.IO.Compression.ZipArchiveMode.Create))
        {
            using var w = new StreamWriter(zip.CreateEntry("word/document.xml").Open());
            w.Write("<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body><w:p><w:r><w:t>Internal memo: the Harbor Authority waived the performance bond for Acme Builders.</w:t></w:r></w:p></w:body></w:document>");
        }
        var first = await Imports.Bring(db, [folder], true, new Readers(), _ => { }, CancellationToken.None);
        var again = await Imports.Bring(db, [folder], true, new Readers(), _ => { }, CancellationToken.None);
        var mail = first.FirstOrDefault(r => r.Path.EndsWith(".eml"));
        Check(first.Count(r => r.Added) == 3 && again.All(r => !r.Added && r.Source > 0)
                && mail != null && db.ArticleById(mail.Source) is { } m && m.Title.Contains("Harbor contract — minutes") && m.Body.Contains("4 to 3"),
            "Files are brought in once: text, email and Word documents");
        Check(first.Where(r => r.Added).All(r => db.IsConfidential(r.Source)) && db.Search("performance bond", null, "sources", new()).Any(),
            "Brought-in files are confidential and searchable");

        var about = Backup.Create(db, backup, _ => { }, CancellationToken.None);
        Check(Backup.Inspect(backup).Sources == about.Sources && about.Sources > 0, "Backups describe and verify themselves");
        Directory.CreateDirectory(restoreRoot);
        Backup.Stage(restoreRoot, backup);
        var kept = Backup.ApplyPending(restoreRoot);
        using (var restored = new Desk(restoreRoot))
            Check(kept.Length > 0 && restored.Articles().Count == about.Sources && restored.Search("performance bond", null, "sources", new()).Any(),
                "A backup restores the whole memory on another PC");
    }
    finally
    {
        Microsoft.Data.Sqlite.SqliteConnection.ClearAllPools();
        Directory.Delete(folder, true);
        File.Delete(backup);
        if (Directory.Exists(restoreRoot))
            Directory.Delete(restoreRoot, true);
    }
}

// Section 3c: harvested schemes (shared/spec/harvest.md 9).
static void Harvested(Desk db)
{
    string[] names = [.. typeof(Program).Assembly.GetManifestResourceNames()
        .Where(n => n.StartsWith("fixtures/harvest/", StringComparison.Ordinal)).Select(n => n["fixtures/harvest/".Length..^5]).Order(StringComparer.Ordinal)];
    var kept = new List<(long Source, Harvest.Template Template)>();
    var sources = new List<Article>();
    var results = new List<(string Name, bool Ok)>();
    foreach (var name in names)
    {
        var fixture = Fixture("harvest/" + name + ".json");
        var t = Harvest.Read(fixture["answer"]!.ToJsonString());
        var got = t == null ? null : System.Text.Json.Nodes.JsonNode.Parse(Harvest.ToJson(t));
        var ok = System.Text.Json.Nodes.JsonNode.DeepEquals(got, fixture["expect"]) && (t == null || Harvest.ToJson(Harvest.FromJson(Harvest.ToJson(t))) == Harvest.ToJson(t));
        if (!ok)
            Console.Error.WriteLine($"harvest {name}: got {got?.ToJsonString() ?? "null"}");
        results.Add((name, ok));
        var a = db.Keep(fixture["title"]!.ToString(), fixture["url"]!.ToString(), fixture["text"]!.ToString(), fixture["date"]!.ToString());
        db.AddHarvest(a.Id, t);
        sources.Add(a);
    }

    foreach (var (name, ok) in results)
        Check(ok, "Harvest " + name);

    // Templates of one shape merge, count their cases and keep where each came from.
    var library = db.HarvestLibrary();
    var first = library.FirstOrDefault();
    Check(
        db.Harvests().Count == 4 && sources.All(a => db.Harvested(a.Id)) && library.Count == 3
            && first is { Id: "harvest.kickbacks-for-county-paving-contracts", Count: 2 }
            && first.Sources.SequenceEqual([sources[0].Id, sources[1].Id])
            && string.Join(",", first.Outcomes.Select(o => $"{o.Key}={o.Value}")) == "convicted=1,pleaded=1"
            && first.Flags.Length == 3 && first.Caught.Length == 2
            && library.Select(s => s.Id).SequenceEqual(["harvest.kickbacks-for-county-paving-contracts", "harvest.hidden-ownership-of-a-supplier-by-a-purchasing-official", "harvest.straw-donors-reimbursed-by-an-employer"]),
        "Harvested templates of one shape merge and count their cases"
    );

    // A harvested scheme finds its twin in a new case, and not the same acts in the other order.
    Link? Twin(string award, string paid)
    {
        var facts = new List<Fact>
        {
            new(1, 1, "Dunmore City", "organization", "awarded_contract_to", 2, "Kell Builders", "organization", "", award, 1, "q", "found", "model"),
            new(2, 2, "Kell Builders", "organization", "paid", 3, "Ray Ashe", "person", "", paid, 1, "q", "found", "model"),
            new(3, 3, "Ray Ashe", "person", "works_for", 1, "Dunmore City", "organization", "", "", 2, "q", "found", "model"),
        };
        var titles = new Dictionary<long, string> { [1] = "source 1", [2] = "source 2" };
        var context = Connections.Context(facts, [1, 2], [], titles, [], null);
        return Connections.RunSets([Harvest.Set(library)], context).SelectMany(l => l).FirstOrDefault(l => l.Pattern == "harvest.kickbacks-for-county-paving-contracts");
    }
    var twin = Twin("2022-01", "2022-03");
    Check(
        twin is { Title: "Kickbacks for county paving contracts (2 cases on the record): Dunmore City awarded a contract to Kell Builders; Kell Builders paid Ray Ashe; Ray Ashe works or worked for Dunmore City" }
            && twin.Facts.Order().SequenceEqual([1L, 2L, 3L]) && Twin("2022-03", "2022-01") == null,
        "A harvested scheme finds its twin in a case"
    );

    Check(
        Harvest.IsRecord("https://www.justice.gov/opa/pr/x") && Harvest.IsRecord("https://oig.hhs.gov/fraud/x") && Harvest.IsRecord("https://sec.gov/x")
            && !Harvest.IsRecord("https://justice.gov.example/x") && !Harvest.IsRecord("https://notjustice.gov/x") && !Harvest.IsRecord("https://records.example/press/x")
            && !Harvest.IsRecord("not a url"),
        "Only the public record of enforcement is harvested"
    );

    // The harvested schemes leave as a pack, each traceable to its cases, and come back in.
    var folder = Path.Combine(Path.GetTempPath(), $"rsn-domain-pack-{Guid.NewGuid():N}");
    try
    {
        var pack = db.ExportHarvest(folder, "harvest-desk", "Harvested schemes", "Harvest Desk", "Schemes from the public record.");
        var imported = db.ImportPack(folder);
        db.RemovePack("harvest-desk");
        Check(
            pack.Sets.Count == 1 && pack.Sets[0].Patterns.Select(p => p.Id).SequenceEqual(library.Select(s => "harvest-desk." + s.Id["harvest.".Length..]))
                && pack.Sources.Length == 4 && pack.Sources[0] == sources[0].Title + " (" + sources[0].Url + ")" && imported.Id == "harvest-desk",
            "Harvested schemes travel as a pack that names their cases"
        );
    }
    finally
    {
        if (Directory.Exists(folder))
            Directory.Delete(folder, true);
    }
}

// The fixture names of one folder of shared/fixtures, without .json, in ordinal order.
static string[] FixtureNames(string folder) =>
    [.. typeof(Program).Assembly.GetManifestResourceNames()
        .Where(n => n.StartsWith("fixtures/" + folder + "/", StringComparison.Ordinal))
        .Select(n => n[("fixtures/" + folder + "/").Length..^5])
        .Order(StringComparer.Ordinal)];

static Patterns.Context FixtureContext(System.Text.Json.Nodes.JsonNode fixture)
{
    var facts = FixtureFacts(fixture).Where(f => f.Modality != "not").ToList();
    var caseSources = fixture["case"]!.AsArray().Select(n => n!.GetValue<long>()).ToHashSet();
    var titles = facts.Select(f => f.Source).Distinct().ToDictionary(id => id, id => "source " + id);
    var context = Connections.Context(facts, caseSources, [], titles, [], null);
    var fine = fixture["fine"]?.AsObject().ToDictionary(p => long.Parse(p.Key), p => p.Value!.ToString()) ?? [];
    context.Fine = id => fine.GetValueOrDefault(id, "");
    return context;
}

// Section 3c: predicted ties, brainstormed ideas and learned patterns (shared/spec/learn.md 5).
static long Learnt(Desk db, long berth)
{
    var results = new List<(string Name, bool Ok)>();
    foreach (var name in FixtureNames("predict"))
    {
        var fixture = Fixture("predict/" + name + ".json");
        var c = FixtureContext(fixture);
        var got = new System.Text.Json.Nodes.JsonArray(Predict.Ties(c)
            .Select(t => (System.Text.Json.Nodes.JsonNode)$"{c.Graph.Names[t.A]}|{c.Graph.Names[t.B]}|{t.Score:0.000}|{t.Question}|{t.Argument}").ToArray());
        var ok = System.Text.Json.Nodes.JsonNode.DeepEquals(got, fixture["expect"]);
        if (!ok)
            Console.Error.WriteLine($"predict {name}: got {got.ToJsonString()}");
        results.Add(("Predict " + name, ok));
    }
    foreach (var name in FixtureNames("brainstorm"))
    {
        var fixture = Fixture("brainstorm/" + name + ".json");
        var c = FixtureContext(fixture);
        var ideas = Brainstorm.Read(fixture["answer"]!.ToJsonString());
        var got = new System.Text.Json.Nodes.JsonObject
        {
            ["ideas"] = ideas.Count,
            ["links"] = new System.Text.Json.Nodes.JsonArray(Brainstorm.Links(ideas, c)
                .Select(l => (System.Text.Json.Nodes.JsonNode)$"{l.Signature}|{l.Title}|{l.Score:0.000}").ToArray()),
            ["steps"] = new System.Text.Json.Nodes.JsonArray(ideas.Where(i => Brainstorm.Proof(i, c) == null && i.Question != "")
                .Select(i => (System.Text.Json.Nodes.JsonNode)$"{i.Question}|{i.Tool}|{Desk.FollowUpArgument(i.Tool, i.Argument)}").ToArray()),
        };
        var ok = System.Text.Json.Nodes.JsonNode.DeepEquals(got, fixture["expect"])
            && ideas.All(i => Brainstorm.ToJson(Brainstorm.FromJson(Brainstorm.ToJson(i))) == Brainstorm.ToJson(i))
            && Brainstorm.Read("[]").Count == 0 && Brainstorm.Read("not json").Count == 0 && Brainstorm.Read("{\"Ideas\": 3}").Count == 0;
        if (!ok)
            Console.Error.WriteLine($"brainstorm {name}: got {got.ToJsonString()}");
        results.Add(("Brainstorm " + name, ok));
    }
    foreach (var (name, ok) in results)
        Check(ok, name);

    // An accepted link becomes a pattern, which finds its twin in another case and not the link itself.
    var link = db.Links(berth).First(l => l.Pattern == "timing.money-then-favor");
    db.JudgeLink(link.Id, "accepted");
    var learned = db.LearnedPatterns();
    var same = Connections.Find(db, berth).Where(l => l.Pattern.StartsWith("learned.", StringComparison.Ordinal)).ToList();
    var gift = db.Keep("Dock fund record", "https://records.example/dock-fund", "Gannet Shipping donated $25,000 to Friends of Ivo Lund in March 2020.", "2020-04-01");
    var board = db.Keep("Dock board minutes", "https://board.example/minutes-2021", "Ivo Lund chairs the Dock Board. The Dock Board contracted with Gannet Shipping in May 2021.", "2021-06-01");
    Facts.Store(db, gift, new RecordFact[] { new("Gannet Shipping", "organization", "donated_to", "Friends of Ivo Lund", "organization", "2020-03", "Gannet Shipping donated $25,000 to Friends of Ivo Lund in March 2020.") });
    Facts.Store(db, board, new RecordFact[]
    {
        new("Ivo Lund", "person", "leads", "Dock Board", "organization", "2018", "Ivo Lund chairs the Dock Board."),
        new("Dock Board", "organization", "contracted_with", "Gannet Shipping", "organization", "2021-05", "The Dock Board contracted with Gannet Shipping in May 2021."),
        new("Ivo Lund", "person", "leads", "Friends of Ivo Lund", "organization", "", "Ivo Lund chairs the Dock Board."),
    });
    var dock = db.SaveDraft(new("Dock board", "A shipper gave to a board chair's group.", [new("Donation", gift.Id, "Gannet Shipping donated $25,000")], "Was the contract connected?"), "fixture", [gift]);
    db.AddCaseSources(dock, [gift.Id]);
    var twins = Connections.Find(db, dock).Where(l => l.Pattern == "learned.timing-money-then-favor").ToList();
    var twice = db.Learn(link.Id);
    db.JudgeLink(link.Id, "new");
    Check(
        learned.Count == 1 && learned[0]["id"]!.ToString() == "learned.timing-money-then-favor" && same.Count == 0 && twice == ""
            && twins.Count == 1 && twins[0].Title == "Like a connection editors accepted: Gannet Shipping donated to Friends of Ivo Lund; Dock Board had a contract with Gannet Shipping"
            && db.LearnedPatterns().Count == 0,
        "An accepted link becomes a pattern that finds its twin in another case"
    );

    // The ties the graph says are probably there become research steps, once.
    var before = db.FollowUps(dock).Select(f => f.Id).ToHashSet();
    var added = db.PredictTies(dock);
    var again = db.PredictTies(dock);
    var asked = db.FollowUps(dock).Where(f => !before.Contains(f.Id)).Select(f => $"{f.Tool}|{f.Argument}|{f.Question}").ToList();
    Check(
        added == 2 && again == 0 && asked.SequenceEqual([
            "web|Friends of Ivo Lund Dock Board|Is there a tie between Friends of Ivo Lund and Dock Board (2018–2021)? Both are tied to Gannet Shipping and Ivo Lund.",
            "web|Gannet Shipping Ivo Lund|Is there a tie between Gannet Shipping and Ivo Lund (2018–2021)? Both are tied to Dock Board and Friends of Ivo Lund.",
        ]),
        "Predicted ties become research steps"
    );

    // Brainstormed ideas reach the board only when the facts bear them out; the rest are questions.
    Brainstorm.Idea[] thought =
    [
        new("The shipper gave to the chair's group and won a contract.", [new("Gannet Shipping", "donated to", "Friends of Ivo Lund"), new("Dock Board", "contracted with", "Gannet Shipping")], "Did the chair vote on the contract?", "documents", "Dock Board vote Gannet Shipping"),
        new("The chair owns part of the shipper.", [new("Ivo Lund", "owns", "Gannet Shipping")], "Does Ivo Lund own shares in Gannet Shipping?", "companies", "Gannet Shipping"),
    ];
    var steps = db.AddIdeas(dock, thought);
    var stepsAgain = db.AddIdeas(dock, thought);
    var shown = Connections.Find(db, dock).Where(l => l.Pattern == "brainstorm").ToList();
    Check(
        steps == 1 && stepsAgain == 0 && db.Ideas(dock).Count == 2 && shown.Count == 1
            && shown[0].Title == "Imagined, then found on the record: The shipper gave to the chair's group and won a contract." && shown[0].Facts.Length == 2
            && db.FollowUps(dock).Any(f => f.Question == "Does Ivo Lund own shares in Gannet Shipping?" && f.Tool == "companies"),
        "Brainstormed ideas reach the board only when the facts bear them out"
    );
    return dock;
}

// Section 3c: hypotheses, the sceptic, settle steps and watching (shared/spec/stories.md 8).
static void Told(Desk db, long dock)
{
    static string N(double x) => x.ToString("0.000", System.Globalization.CultureInfo.InvariantCulture);
    var results = new List<(string Name, bool Ok)>();
    foreach (var name in FixtureNames("stories"))
    {
        var fixture = Fixture("stories/" + name + ".json");
        var c = FixtureContext(fixture);
        var facts = FixtureFacts(fixture).ToDictionary(f => f.Id);
        var links = fixture["links"]!.AsArray().Select((n, i) => new Link(i + 1, 0, n!["kind"]!.ToString(), n["signature"]!.ToString(), n["title"]!.ToString(), "",
            n["facts"]!.AsArray().Select(x => x!.GetValue<long>()).ToArray(), n["score"]!.GetValue<double>(), "new", "", n["pattern"]!.ToString(),
            Against: string.Join("\n", n["against"]!.AsArray().Select(x => x!.ToString())))).ToList();
        static System.Text.Json.Nodes.JsonArray A(IEnumerable<string> xs) => new(xs.Select(x => (System.Text.Json.Nodes.JsonNode)x).ToArray());
        static System.Text.Json.Nodes.JsonArray Ids(IEnumerable<long> xs) => new(xs.Select(x => (System.Text.Json.Nodes.JsonNode)x).ToArray());
        var got = new System.Text.Json.Nodes.JsonObject
        {
            ["hypotheses"] = new System.Text.Json.Nodes.JsonArray(Stories.Build(links, facts, c).Select(h => (System.Text.Json.Nodes.JsonNode)new System.Text.Json.Nodes.JsonObject
            {
                ["key"] = h.Key,
                ["account"] = h.Account,
                ["score"] = N(h.Score),
                ["cast"] = A(h.Cast.Select(m => $"{m.Name}|{m.Kind}|{m.Links}")),
                ["links"] = A(h.Links.Select(l => l.Signature)),
                ["timeline"] = Ids(h.Timeline.Select(f => f.Id)),
                ["money"] = Ids(h.Money),
                ["motive"] = Ids(h.Motive),
                ["means"] = Ids(h.Means),
                ["opportunity"] = Ids(h.Opportunity),
                ["innocent"] = A(h.Innocent),
                ["rival"] = A(h.Rival),
                ["matrix"] = A(h.Matrix.Select(r => $"{r.Fact}|{r.Guilty}|{r.Innocent}|{r.Rival}")),
                ["settle"] = A(h.Settle.Select(st => $"{st.Link}|{st.Question}|{st.Tool}|{Desk.FollowUpArgument(st.Tool, st.Argument)}")),
            }).ToArray()),
            ["doubts"] = A(Stories.Doubts(fixture["sceptic"]!.ToJsonString()).Select(d => $"{d.Text}|{d.Question}|{d.Tool}|{d.Argument}")),
        };
        var ok = System.Text.Json.Nodes.JsonNode.DeepEquals(got, fixture["expect"])
            && Stories.Doubts("[]").Count == 0 && Stories.Doubts("not json").Count == 0 && Stories.Doubts("{\"Doubts\": {}}").Count == 0;
        if (!ok)
            Console.Error.WriteLine($"stories {name}: got {got.ToJsonString()}");
        results.Add(("Story " + name, ok));
    }
    foreach (var (name, ok) in results)
        Check(ok, name);

    db.SaveLinks(dock, Connections.Find(db, dock));
    var hypotheses = db.Hypotheses(dock);
    var first = hypotheses.FirstOrDefault();
    var titles = new Dictionary<long, string>();
    Check(hypotheses.Count == 1 && first != null && N(first.Score) == "1.772" && first.Links.Count == 6
            && first.Account == "Friends of Ivo Lund and Dock Board: 6 connections, 2018–2021. Strongest: Gannet Shipping donated to Friends of Ivo Lund (2020-03), then Dock Board had a contract with Gannet Shipping (2021-05)"
            && Stories.Brief(first, titles).StartsWith("Account: " + first.Account + "\nFacts:\n- ", StringComparison.Ordinal),
        "Connections that share parties and fit in time become hypotheses");

    var key = first!.Key;
    db.WatchHypothesis(dock, key);
    var quiet = db.Rewatch(dock);
    var weakest = first.Links.OrderBy(l => l.Score).First();
    db.JudgeLink(weakest.Id, "dismissed");
    var weaker = db.Rewatch(dock);
    db.JudgeLink(weakest.Id, "new");
    var stronger = db.Rewatch(dock);
    db.UnwatchHypothesis(dock, key);
    Check(
        quiet.Count == 0 && weaker.Count == 1 && weaker[0].Key == key && weaker[0].Change == "weaker" && N(weaker[0].Before) == "1.772" && N(weaker[0].After) == "1.662"
            && stronger.Count == 1 && stronger[0].Change == "stronger" && stronger[0].After == weaker[0].Before && db.Rewatch(dock).Count == 0,
        "A watched hypothesis says when it grows stronger or weaker"
    );

    var factsBefore = db.AllFacts().Count;
    Stories.Doubt[] doubts =
    [
        new("The contract may have been the lowest bid.", "Was Gannet Shipping the lowest bid for the Dock Board contract?", "documents", "Dock Board Gannet Shipping bids"),
        new("Ivo Lund may have stood aside.", "Did Ivo Lund vote on the Gannet Shipping contract?", "government", "Ivo Lund Dock Board vote 2021"),
    ];
    var doubted = db.AddDoubts(dock, key, doubts);
    var again = db.AddDoubts(dock, key, doubts);
    Check(doubted == 2 && again == 0 && db.Doubted(dock, key) && !db.Doubted(dock, "h:0") && db.AllFacts().Count == factsBefore,
        "The sceptic's doubts become research steps, never facts");

    var settled = db.AddSettle(dock, key);
    var steps = db.FollowUps(dock).Where(f => f.Link != 0).ToList();
    Check(settled == 6 && steps.Count == 6 && steps[5].Tool == "companies" && steps[5].Argument == "Friends of Ivo Lund"
            && steps[0].Question == "Ask Dock Board whether the money from Gannet Shipping was known when the decision on Gannet Shipping was taken." && steps.All(f => first.Links.Any(l => l.Id == f.Link)) && db.AddSettle(dock, key) == 0 && db.AddSettle(dock, "h:0") == 0,
        "Every hypothesis says what would settle it");
}

// Section 3c: layers, filters and why not (shared/spec/board.md 5).
static void Viewed(Desk db, long dock)
{
    var results = new List<(string Name, bool Ok)>();
    foreach (var name in FixtureNames("whynot"))
    {
        var fixture = Fixture("whynot/" + name + ".json");
        var c = FixtureContext(fixture);
        var all = FixtureFacts(fixture);
        var sources = fixture["sources"]!.AsArray().ToDictionary(
            n => n!["id"]!.GetValue<long>(),
            n => new Breakers.Source(n!["id"]!.GetValue<long>(), n["title"]!.ToString(), n["url"]!.ToString(), n["date"]!.ToString(), n["confidential"]!.GetValue<bool>()));
        c.Evidence = new(all, sources, c.Fine, []);
        long Id(string party) => c.Graph.Names.FirstOrDefault(p => p.Value == party).Key;
        var got = new System.Text.Json.Nodes.JsonArray();
        foreach (var ask in fixture["ask"]!.AsArray())
        {
            var paths = WhyNot.Ask(c, Id(ask![0]!.ToString()), Id(ask[1]!.ToString()));
            got.Add(new System.Text.Json.Nodes.JsonArray(paths.Select(p => (System.Text.Json.Nodes.JsonNode)
                $"{string.Join("-", p.Facts)}|{p.Confidence.ToString("0.000", System.Globalization.CultureInfo.InvariantCulture)}|{string.Join(" / ", p.Lines)}").ToArray()));
        }
        var ok = System.Text.Json.Nodes.JsonNode.DeepEquals(got, fixture["expect"]);
        if (!ok)
            Console.Error.WriteLine($"whynot {name}: got {got.ToJsonString()}");
        results.Add(("Why not " + name, ok));
    }
    foreach (var (name, ok) in results)
        Check(ok, name);

    Fact F(string relation, string date) => new(0, 1, "A", "organization", relation, 2, "B", "organization", "", date, 1, "q", "found", "model");
    Check(
        Layers.All.Count == 6 && Ontology.Families.All(f => Layers.All.Count(l => l.Families.Contains(f)) == 1)
            && Layers.Of("paid").Id == "money" && Layers.Of("awarded_contract_to").Id == "power" && Layers.Of("related_to").Id == "people"
            && Layers.Of("knew_of").Id == "knowledge" && Layers.Of("located_in").Id == "place" && Layers.Of("works_for").Id == "work"
            && Layers.Of("nonsense").Id == "work"
            && Layers.Of([F("works_for", ""), F("paid", ""), F("paid", "")]).Id == "money" && Layers.Of([F("works_for", ""), F("paid", "")]).Id == "work"
            && Layers.Width(0) == 1.2 && Layers.Width(0.5) == 2.4 && Layers.Width(1) == 3.6 && Layers.Width(2) == 3.6,
        "Strings take the colour of their layer and the weight of their confidence"
    );

    var links = db.AllLinks(dock);
    var facts = db.FactsByIds(links.SelectMany(l => l.Facts).Distinct().ToList()).ToDictionary(f => f.Id);
    var ivo = db.Known("Ivo Lund")!.Id;
    var shown = new LinkFilter().Apply(links, facts);
    var weak = new LinkFilter(Weak: true).Apply(links, facts);
    var money = new LinkFilter(Weak: true, Layer: "money").Apply(links, facts);
    var party = new LinkFilter(Weak: true, Party: ivo).Apply(links, facts);
    var years = new LinkFilter(Weak: true, From: 2021, To: 2021).Apply(links, facts);
    var sure = new LinkFilter(Weak: true, Confidence: 0.8).Apply(links, facts);
    var pattern = new LinkFilter(Weak: true, Pattern: "brainstorm").Apply(links, facts);
    db.JudgeLink(shown[0].Id, "dismissed");
    var after = new LinkFilter().Apply(db.AllLinks(dock), facts);
    var dismissed = new LinkFilter(Dismissed: true).Apply(db.AllLinks(dock), facts);
    db.JudgeLink(shown[0].Id, "new");
    Check(
        links.Count == 6 && shown.Count == 1 && weak.Count == 6 && money.Count == 3 && party.Count == 2 && years.Count == 4
            && sure.Count == 5 && pattern.Count == 1 && after.Count == 0 && dismissed.Count == 1 && dismissed[0].Id == shown[0].Id,
        "Filters show only the links an editor asks for"
    );

    var before = db.AllFacts().Count;
    var sample = Sample.Load(db);
    var sampleLinks = db.AllLinks(sample);
    var sampleStories = db.Hypotheses(sample);
    var sampleFacts = db.AllFacts().Count - before;
    Sample.Remove(db);
    var gone = !db.Cases().Any(x => x.Model == Sample.Model) && db.AllLinks(sample).Count == 0 && db.AllFacts().Count == before;
    Check(
        sampleFacts == 8 && sampleLinks.Count == 13
            && sampleLinks[0].Title == "Northbrook Water Authority is in 6 record lines but barely in the reporting"
            && sampleStories.Count == 1 && sampleStories[0].Links.Count == 13 && gone,
        "The sample case shows its connections, and leaves nothing behind"
    );
}

sealed class CheckFailed(string name) : Exception(name);
