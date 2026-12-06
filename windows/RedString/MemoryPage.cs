using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Newsroom;
using static RedString.Theme;

namespace RedString;

/// <summary>
/// The newsroom's memory: everything kept, searchable by words and meaning, narrowed by kind,
/// year and case, read in place, and gathered into collections to take out with citations.
/// </summary>
public sealed partial class DeskWindow
{
    const string MemorySection = "Memory";

    static readonly (string Key, string Label)[] MemoryModes =
    [
        ("everything", "Everything"),
        ("sources", "Sources"),
        ("passages", "Passages"),
        ("facts", "Facts"),
        ("parties", "Parties"),
    ];

    string memTab = "search";
    string memQuery = "";
    string memMode = "everything";
    string memSort = "best";
    Narrow memNarrow = new();
    int memLimit = 40;
    Hit? memPick;
    long memParty;
    string memFactFilter = "all";
    float[]? memVector;
    string memVectorFor = "";
    readonly List<(string Kind, long Ref)> memChosen = [];

    UIElement MemoryPage()
    {
        if (memParty > 0 && desk.Party(memParty) is { } party)
            return PartyFile(party);
        memParty = 0;
        var tabs = new SelectorBar();
        foreach (var (key, label) in new[] { ("search", "Search"), ("collections", "Collections"), ("safekeeping", "Safekeeping"), ("packs", "Packs") })
        {
            var item = new SelectorBarItem { Text = label, Tag = key, IsSelected = memTab == key };
            tabs.Items.Add(item);
        }
        tabs.SelectionChanged += (s, _) =>
        {
            if (s.SelectedItem?.Tag is string key && key != memTab)
            {
                memTab = key;
                Draw();
            }
        };
        UIElement body = memTab switch
        {
            "collections" => CollectionsTab(),
            "safekeeping" => SafekeepingTab(),
            "packs" => PacksTab(),
            _ => SearchTab(),
        };
        return Sheet(
            PageTitle(
                "Memory",
                "Everything the newsroom has kept: sources, passages, facts and the parties in them. Search it, read it, and take out what you need, always with its citations.",
                Act("Bring in files", () => _ = BringInFiles(), true, "")
            ),
            tabs,
            body
        );
    }

    // ---- Search ----------------------------------------------------------------------

    UIElement SearchTab()
    {
        var (sources, passages, embedded, facts, actors) = desk.Holdings();
        var box = new AutoSuggestBox
        {
            PlaceholderText = "Search by words or meaning: a name, a phrase, an idea",
            Text = memQuery,
            QueryIcon = new SymbolIcon(Symbol.Find),
        };
        AutomationProperties.SetName(box, "Search the memory");
        box.QuerySubmitted += async (_, e) => await RunMemorySearch(e.QueryText);
        var watch = Act("Watch this search", () =>
        {
            if (memQuery.Trim().Length == 0)
            {
                Notify("Search for something first", "A watch tells you when new sources match a search.", InfoBarSeverity.Informational);
                return;
            }
            Try(() => desk.AddWatch(memQuery));
            Notify("Watching", $"New sources that match “{memQuery}” will be counted here.");
            Draw();
        }, icon: "");

        // The counts are the mode switch: one place to see what is held and to pick what to search.
        var modes = Flow(8);
        foreach (var (key, label) in MemoryModes)
        {
            int n = key switch
            {
                "sources" => sources,
                "passages" => passages,
                "facts" => facts,
                "parties" => actors,
                _ => sources + facts + actors,
            };
            bool on = memMode == key;
            var tile = Tile(
                Column(0, Text(n.ToString("N0"), 20, on ? Ink : Soft), Label(label, on ? Red : Muted, 11.5)),
                $"{label}: {n:N0}",
                () =>
                {
                    memMode = key;
                    memPick = null;
                    memLimit = 40;
                    Draw();
                },
                on ? Hex(0x2B1B17) : null,
                on ? Hex(0x33201B) : null,
                on ? Hex(0x6A2A25) : null
            );
            tile.HorizontalAlignment = HorizontalAlignment.Left;
            tile.MinWidth = 124;
            modes.Children.Add(tile);
        }

        var hits = MemoryHits();
        var results = Column(8);
        if (hits.Count == 0)
            results.Children.Add(
                sources == 0
                    ? Empty("", "Nothing kept yet", "Sources arrive from the wire, from investigations, and from your own files. Bring in documents, notes, recordings or scans to start.", Act("Bring in files", () => _ = BringInFiles(), true))
                    : Empty("", "No matches", memNarrow != new Narrow() ? "Nothing matches with these filters. Try clearing them." : "Try other words, or search by meaning with a whole phrase.", Act("Clear filters", () => { memNarrow = new(); Draw(); }))
            );
        foreach (var h in hits.Take(memLimit))
            results.Children.Add(HitRow(h));
        if (hits.Count > memLimit)
            results.Children.Add(Act($"Show more ({hits.Count - memLimit} more)", () => { memLimit += 40; Draw(); }));
        if (hits.Count > 0 && embedded < passages && memQuery.Length > 0)
            results.Children.Add(Text($"{passages - embedded:N0} passages are not indexed for meaning yet, so they match by words only. Indexing runs in the background.", 12, Muted));

        var head = Split(box, watch, 8);
        var list = Column(12, Filters(), YearChart(), results);
        var side = memPick != null ? ReadingPane(memPick) : MemorySide();
        var parts = new List<UIElement> { head, modes };
        if (memChosen.Count > 0)
            parts.Add(Tray());
        parts.Add(MainSide(list, (FrameworkElement)side, 430, memPick != null));
        if (embedded < passages && active == null && desk.Setting("auto-index") != "off")
            _ = IndexQuietly();
        return Column(14, parts.ToArray());
    }

    bool indexing;

    /// <summary>Keeps the meaning index current without a button or a blocking job.</summary>
    async Task IndexQuietly()
    {
        if (indexing)
            return;
        indexing = true;
        try
        {
            await Task.Delay(1500);
            if (!closing && active == null)
                await desk.Vectors.CatchUp(_ => { }, CancellationToken.None, 600);
        }
        catch (Exception)
        {
            // Words still work; the Models page reports problems with the search model.
        }
        finally
        {
            indexing = false;
        }
    }

    async Task RunMemorySearch(string text)
    {
        memQuery = text.Trim();
        memPick = null;
        memLimit = 40;
        if (memQuery.Length > 0 && memVectorFor != memQuery && desk.CanSearchVectors && desk.Holdings().Embedded > 0)
        {
            try
            {
                using var soon = new CancellationTokenSource(TimeSpan.FromSeconds(10));
                memVector = await desk.Vectors.Query(memQuery, _ => { }, soon.Token);
                memVectorFor = memQuery;
            }
            catch (Exception)
            {
                memVector = null;
            }
        }
        if (memMode == "everything" && memQuery.Length == 0)
            memSort = "best";
        Draw();
    }

    List<Hit> MemoryHits()
    {
        var hits = desk.Search(memQuery, memVectorFor == memQuery ? memVector : null, memMode, memNarrow, 400);
        if (memQuery.Trim().Length > 0 && !desk.Done().Contains("search"))
            DispatcherQueue.TryEnqueue(() => Did("search"));
        static DateTime When(Hit h) =>
            DateTime.TryParse(h.Date, System.Globalization.CultureInfo.InvariantCulture, System.Globalization.DateTimeStyles.AdjustToUniversal, out var d) ? d
            : int.TryParse(h.Date.Length >= 4 ? h.Date[..4] : "", out var y) ? new DateTime(y, 1, 1) : DateTime.MinValue;
        return memSort switch
        {
            "newest" => hits.OrderByDescending(When).ToList(),
            "oldest" => hits.Where(h => When(h) > DateTime.MinValue).OrderBy(When).Concat(hits.Where(h => When(h) == DateTime.MinValue)).ToList(),
            _ => hits,
        };
    }

    UIElement Filters()
    {
        ComboBox Pick(string name, IEnumerable<string> items, int index, Action<int> chosen)
        {
            var c = new ComboBox { MinWidth = 130 };
            foreach (var i in items)
                c.Items.Add(i);
            c.SelectedIndex = Math.Max(0, index);
            AutomationProperties.SetName(c, name);
            c.SelectionChanged += (_, _) =>
            {
                chosen(c.SelectedIndex);
                memPick = null;
                Draw();
            };
            return c;
        }
        var kinds = SourceKinds.All;
        var kind = Pick("Kind of source", kinds.Select(k => k.Label).Prepend("All kinds"), Array.FindIndex(kinds, k => k.Key == memNarrow.Kind) + 1,
            i => memNarrow = memNarrow with { Kind = i == 0 ? "" : kinds[i - 1].Key });
        var years = desk.Articles().Select(a => SourceKinds.Year(a.Date)).Where(y => y > 1800).Distinct().OrderByDescending(y => y).ToList();
        if (memNarrow.Year > 0 && !years.Contains(memNarrow.Year))
            years.Add(memNarrow.Year);
        var year = Pick("Year", years.Select(y => y.ToString()).Prepend("Any year"), years.IndexOf(memNarrow.Year) + 1,
            i => memNarrow = memNarrow with { Year = i == 0 ? 0 : years[i - 1] });
        var cases = desk.Cases();
        var inCase = Pick("Case", cases.Select(c => $"RSN-{c.Id:000} {Clip(c.Draft.Title, 34)}").Prepend("Any case"), cases.FindIndex(c => c.Id == memNarrow.Case) + 1,
            i => memNarrow = memNarrow with { Case = i == 0 ? 0 : cases[i - 1].Id });
        var sorts = new[] { ("best", "Best match"), ("newest", "Newest first"), ("oldest", "Oldest first") };
        var sort = Pick("Order", sorts.Select(s => s.Item2), Array.FindIndex(sorts, s => s.Item1 == memSort), i => memSort = sorts[i].Item1);
        var trusted = new CheckBox { Content = "Checked facts and records only", IsChecked = memNarrow.Trusted };
        trusted.Click += (_, _) => { memNarrow = memNarrow with { Trusted = trusted.IsChecked == true }; Draw(); };
        var secret = new CheckBox { Content = "Include confidential", IsChecked = memNarrow.Confidential };
        secret.Click += (_, _) => { memNarrow = memNarrow with { Confidential = secret.IsChecked == true }; Draw(); };
        var row = Flow(10, kind, year, inCase, sort, trusted, secret);
        if (memNarrow != new Narrow())
            row.Children.Add(Act("Clear filters", () => { memNarrow = new(); Draw(); }));
        return row;
    }

    static string Clip(string s, int n) => s.Length > n ? s[..(n - 1)] + "…" : s;

    /// <summary>
    /// How what is held spreads over time: facts by the year they happened, everything else by
    /// the year it was published. A bar narrows the search to its year.
    /// </summary>
    UIElement YearChart()
    {
        bool facts = memMode == "facts";
        var years = (facts ? desk.AllFacts().Select(f => SourceKinds.Year(f.Date)) : desk.Articles().Select(a => SourceKinds.Year(a.Date)))
            .Where(y => y > 1800 && y <= DateTime.Now.Year + 1)
            .GroupBy(y => y)
            .ToDictionary(g => g.Key, g => g.Count());
        if (years.Count < 2)
            return new Border();
        int first = Math.Max(years.Keys.Min(), years.Keys.Max() - 29), last = years.Keys.Max();
        int peak = years.Where(p => p.Key >= first).Max(p => p.Value);
        var bars = new Grid { Height = 64, ColumnSpacing = 3 };
        for (int y = first; y <= last; y++)
        {
            bars.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
            int n = years.GetValueOrDefault(y);
            bool on = memNarrow.Year == y;
            var bar = new Border
            {
                Height = n == 0 ? 2 : Math.Max(4, 54.0 * n / peak),
                VerticalAlignment = VerticalAlignment.Bottom,
                Background = on ? Red : n == 0 ? Edge : Hex(0x7A5A40),
                CornerRadius = new CornerRadius(2, 2, 0, 0),
            };
            var hit = new Button
            {
                Content = bar,
                Padding = new Thickness(0),
                BorderThickness = new Thickness(0),
                HorizontalAlignment = HorizontalAlignment.Stretch,
                VerticalAlignment = VerticalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Stretch,
                VerticalContentAlignment = VerticalAlignment.Bottom,
                Background = Clear,
                IsEnabled = n > 0,
            };
            hit.Resources["ButtonBackground"] = Clear;
            hit.Resources["ButtonBackgroundPointerOver"] = Hex(0x262019);
            hit.Resources["ButtonBackgroundDisabled"] = Clear;
            int year = y;
            var name = $"{y}: {n} {(facts ? "facts" : "sources")}";
            AutomationProperties.SetName(hit, name);
            ToolTipService.SetToolTip(hit, name);
            hit.Click += (_, _) =>
            {
                memNarrow = memNarrow with { Year = memNarrow.Year == year ? 0 : year };
                memPick = null;
                Draw();
            };
            Grid.SetColumn(hit, y - first);
            bars.Children.Add(hit);
        }
        var axis = Split(Label(first.ToString()), Label(last.ToString()));
        var caption = Split(
            Label(facts ? "Facts by the year they happened" : "Sources by the year they were published"),
            Label(memNarrow.Year > 0 ? $"Showing {memNarrow.Year} · select it again to clear" : "Select a year to narrow", memNarrow.Year > 0 ? Red : Muted)
        );
        return Card(Column(6, caption, bars, axis), 12);
    }

    static (string Label, Brush Color) KindOf(Hit h) =>
        h.Kind switch
        {
            "party" => ("Party", Red),
            "fact" => ("Fact", Blue),
            "passage" => ("Passage", Soft),
            _ => ("Source", Green),
        };

    UIElement HitRow(Hit h)
    {
        var (label, color) = KindOf(h);
        var key = (h.Kind, h.Id);
        var a = h.Source > 0 ? desk.ArticleById(h.Source) : null;
        var meta = new List<string>();
        if (a != null)
            meta.Add(a.Domain);
        if (h.Date.Length > 0)
            meta.Add(Ago(h.Date));
        if (h.Kind == "source" && a != null)
            meta.Add(SourceKinds.Label(SourceKinds.Of(a)).TrimEnd('s'));
        var chips = Row(6, Chip(label, color));
        if (h.Source > 0 && desk.IsConfidential(h.Source))
            chips.Children.Add(Chip("Confidential", Amber, true));
        var body = Column(4, chips, Text(h.Title, 15).Clamp(2));
        if (h.Text.Length > 0)
            body.Children.Add(Text(h.Kind == "fact" ? "“" + h.Text + "”" : h.Text, 13, Soft).Clamp(3));
        if (meta.Count > 0)
            body.Children.Add(Text(string.Join(" · ", meta), 12, Muted).Clamp(1));
        var pick = new CheckBox
        {
            IsChecked = memChosen.Contains(key),
            MinWidth = 0,
            Padding = new Thickness(0),
            VerticalAlignment = VerticalAlignment.Top,
        };
        AutomationProperties.SetName(pick, "Choose " + h.Title);
        pick.Click += (_, _) =>
        {
            if (pick.IsChecked == true)
                memChosen.Add(key);
            else
                memChosen.Remove(key);
            Draw();
        };
        bool open = memPick != null && memPick.Kind == h.Kind && memPick.Id == h.Id;
        var tile = Tile(
            body,
            $"{label}: {h.Title}",
            () =>
            {
                if (h.Kind == "party")
                {
                    memParty = h.Id;
                    memFactFilter = "all";
                    scroll = null;
                }
                else
                    memPick = h;
                Draw();
            },
            open ? Hex(0x2B1B17) : null,
            null,
            open ? Hex(0x6A2A25) : null
        );
        var g = new Grid { ColumnSpacing = 8 };
        g.ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        g.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
        pick.Margin = new Thickness(0, 12, 0, 0);
        g.Children.Add(pick);
        Grid.SetColumn(tile, 1);
        g.Children.Add(tile);
        return g;
    }

    /// <summary>What is chosen, and what can be done with it all at once.</summary>
    UIElement Tray()
    {
        var addTo = new MenuFlyout();
        foreach (var c in desk.Collections())
        {
            var item = new MenuFlyoutItem { Text = $"{c.Name} ({c.Count})" };
            long id = c.Id;
            item.Click += (_, _) => AddChosen(id, c.Name);
            addTo.Items.Add(item);
        }
        if (addTo.Items.Count > 0)
            addTo.Items.Add(new MenuFlyoutSeparator());
        var fresh = new MenuFlyoutItem { Text = "New collection…" };
        fresh.Click += async (_, _) =>
        {
            var name = await AskText("New collection", "Name", memQuery.Length > 0 ? memQuery : "");
            if (name.Length > 0)
                AddChosen(desk.AddCollection(name), name);
        };
        addTo.Items.Add(fresh);
        var toCollection = new DropDownButton { Content = "Add to collection", Flyout = addTo };

        var toCase = new MenuFlyout();
        foreach (var c in desk.Cases().Where(c => c.Status != "Published"))
        {
            var item = new MenuFlyoutItem { Text = $"RSN-{c.Id:000} {Clip(c.Draft.Title, 48)}" };
            long id = c.Id;
            item.Click += (_, _) =>
            {
                var sources = ChosenSources();
                desk.AddCaseSources(id, sources);
                Notify("Added to the case", $"{sources.Count} sources are now part of RSN-{id:000}. Its connections use them the next time they are worked out.", InfoBarSeverity.Success,
                    Act("Open case", () => OpenCase(id)));
            };
            toCase.Items.Add(item);
        }
        var caseButton = new DropDownButton { Content = "Add to case", Flyout = toCase, IsEnabled = toCase.Items.Count > 0 };
        return Card(
            Split(
                Row(10, Glyph("", 16, Red), Text($"{memChosen.Count} chosen", 14)),
                Flow(
                    8,
                    toCollection,
                    caseButton,
                    Act("Take out", () => _ = ShowExport(memQuery.Length > 0 ? memQuery : "From the memory", memChosen.Select(c => (c.Kind, c.Ref, "")).ToList()), true, ""),
                    Act("Clear", () => { memChosen.Clear(); Draw(); })
                )
            ),
            12
        );
    }

    List<long> ChosenSources()
    {
        var ids = new List<long>();
        foreach (var (kind, id) in memChosen)
            switch (kind)
            {
                case "source":
                    ids.Add(id);
                    break;
                case "passage":
                    ids.AddRange(desk.PassagesOf([id]).Select(p => p.Article));
                    break;
                case "fact":
                    ids.AddRange(desk.FactsByIds([id]).Select(f => f.Source));
                    break;
                case "party":
                    ids.AddRange(desk.FactsAbout(id).Select(f => f.Source));
                    break;
            }
        return ids.Distinct().ToList();
    }

    void AddChosen(long collection, string name)
    {
        var n = desk.AddToCollection(collection, memChosen);
        memChosen.Clear();
        Notify("Added", $"{n} new item(s) in “{name}”.", InfoBarSeverity.Success, Act("Open", () =>
        {
            memTab = "collections";
            memCollection = collection;
            Draw();
        }));
        Draw();
    }

    /// <summary>When nothing is open: what came back into relevance, and watched searches.</summary>
    UIElement MemorySide()
    {
        var col = Column(14);
        var back = desk.Resurfaced(5);
        var resurfaced = Column(8, SectionTitle("Back in play"),
            Text("Facts in sources no case uses yet, about parties in your open cases.", 12.5, Muted));
        if (back.Count == 0)
            resurfaced.Children.Add(Text("Nothing new right now. This fills in as the wire and your files bring in material about the people and organizations in your cases.", 13, Soft));
        foreach (var (c, f) in back)
        {
            var a = desk.ArticleById(f.Source);
            resurfaced.Children.Add(Card(Column(6,
                Label($"RSN-{c.Id:000} · {Clip(c.Draft.Title, 40)}", Red),
                Text(f.Sentence, 14),
                Text("“" + f.Quote + "”", 12.5, Soft).Clamp(3),
                Text(a?.Domain ?? "", 12, Muted),
                Flow(6,
                    Act("Add to case", () =>
                    {
                        desk.AddCaseSources(c.Id, [f.Source]);
                        Notify("Added to the case", $"The source is now part of RSN-{c.Id:000}.");
                        Draw();
                    }),
                    Act("Read it", () =>
                    {
                        memPick = new Hit("fact", f.Id, f.Source, f.Sentence, f.Quote, f.Date, 0);
                        Draw();
                    }))), 12));
        }
        col.Children.Add(resurfaced);

        var watches = Column(8, SectionTitle("Watched searches"));
        var list = desk.Watches();
        if (list.Count == 0)
            watches.Children.Add(Text("Search for a name or idea and choose “Watch this search”. New sources that match are counted here.", 13, Soft));
        foreach (var w in list)
        {
            var n = desk.Fresh(w);
            var open = Tile(
                Split(Text(w.Query, 14).Clamp(1), n > 0 ? Chip($"{n} new", Red, true) : Label("nothing new")),
                $"{w.Query}: {n} new",
                async () =>
                {
                    desk.SeenWatch(w.Id);
                    await RunMemorySearch(w.Query);
                }
            );
            watches.Children.Add(Split(open, IconButton("", "Stop watching " + w.Query, () => { desk.DropWatch(w.Id); Draw(); }), 6));
        }
        col.Children.Add(watches);
        return col;
    }

    // ---- Reading pane ----------------------------------------------------------------

    UIElement ReadingPane(Hit h)
    {
        var a = h.Source > 0 ? desk.ArticleById(h.Source) : null;
        var close = IconButton("", "Close", () => { memPick = null; Draw(); });
        if (a == null)
            return Card(Split(Text("That is no longer on file.", 14, Soft), close));
        bool secret = desk.IsConfidential(a.Id);
        var col = Column(12);
        col.Children.Add(Split(Row(6, Chip(KindOf(h).Label, KindOf(h).Color), Chip(SourceKinds.Label(SourceKinds.Of(a)).TrimEnd('s'), Muted)), close));
        col.Children.Add(Head(a.Title, 22).Selectable());
        col.Children.Add(Text($"{a.Domain} · {(a.Date.Length > 0 ? Ago(a.Date) : "undated")}{(desk.OriginOf(a.Id) is { Length: > 0 } o ? " · " + o : "")}", 12.5, Muted));

        // What was matched, then the facts this source holds.
        bool matched = h.Text.Trim().Length > a.Title.Length + 20 || h.Kind == "fact";
        if (matched && (h.Kind is "passage" or "fact" || (h.Kind == "source" && memQuery.Length > 0)))
            col.Children.Add(Spine(Text(h.Kind == "fact" ? "“" + h.Text + "”" : h.Text, 14, Ink).Selectable(), h.Kind == "fact" ? Blue : Amber));
        else
            col.Children.Add(Text(a.Body.Length > 900 ? a.Body[..900] + "…" : a.Body, 13.5, Soft).Selectable());

        var facts = desk.FactsFrom([a.Id]);
        var factList = Column(6, Label($"Facts from this source · {facts.Count}"));
        foreach (var f in facts.Take(8))
            factList.Children.Add(FactLine(f, compact: true));
        if (facts.Count == 0)
            factList.Children.Add(Text("None read yet.", 13, Muted));
        col.Children.Add(factList);

        var cases = desk.CasesBySource().GetValueOrDefault(a.Id) ?? [];
        if (cases.Count > 0)
        {
            var used = Flow(6, Label("Used in"));
            foreach (var id in cases)
                used.Children.Add(Act($"RSN-{id:000}", () => OpenCase(id)));
            col.Children.Add(used);
        }
        var copies = desk.Snapshots(a.Id);
        if (copies.Count > 0)
        {
            var kept = Column(4, Label("Kept copies"));
            foreach (var s in copies.Take(3))
                kept.Children.Add(Split(
                    Text($"{Ago(s.Taken)} · SHA-256 {s.Sha256[..12]}…{(s.Archive.Length > 0 ? " · archived" : "")}", 12.5, Soft),
                    Row(4,
                        IconButton("", "Open the kept copy", () => Open(new Uri(s.File).AbsoluteUri)),
                        s.Archive.Length > 0 ? IconButton("", "Open the archived copy", () => Open(s.Archive)) : new Border())));
            col.Children.Add(kept);
        }

        var addTo = new MenuFlyout();
        foreach (var c in desk.Collections())
        {
            var item = new MenuFlyoutItem { Text = c.Name };
            long id = c.Id;
            item.Click += (_, _) =>
            {
                desk.AddToCollection(id, [(h.Kind, h.Id)]);
                Notify("Added", $"In “{c.Name}”.");
            };
            addTo.Items.Add(item);
        }
        var fresh = new MenuFlyoutItem { Text = "New collection…" };
        fresh.Click += async (_, _) =>
        {
            var name = await AskText("New collection", "Name", "");
            if (name.Length > 0)
            {
                desk.AddToCollection(desk.AddCollection(name), [(h.Kind, h.Id)]);
                Notify("Added", $"In “{name}”.");
            }
        };
        if (addTo.Items.Count > 0)
            addTo.Items.Add(new MenuFlyoutSeparator());
        addTo.Items.Add(fresh);

        var actions = Flow(8,
            new DropDownButton { Content = "Add to collection", Flyout = addTo },
            a.Url.StartsWith("file:", StringComparison.OrdinalIgnoreCase)
                ? Act("Open file", () => Open(a.Url), icon: "")
                : Act("Open original", () => Open(a.Url), icon: ""));
        if (a.Url.StartsWith("http", StringComparison.OrdinalIgnoreCase))
            actions.Children.Add(Job("Keep a copy now", async ct =>
            {
                var s = await Snapshots.Keep(desk, a, ct);
                Report(s == null ? "Nothing to keep." : $"Kept a copy, SHA-256 {s.Sha256[..12]}….");
                Draw();
            }, icon: ""));
        actions.Children.Add(Job("Read for facts", async ct =>
        {
            var model = desk.Setting("model");
            if (!File.Exists(model))
                throw new InvalidOperationException("Choose a model on the Models page first.");
            await models.Ready(model, Report, ct);
            var n = await Facts.Read(desk, models, a, model, ct);
            Report(n == 0 ? "No new facts in this source." : $"{n} new facts on file.");
            Draw();
        }, icon: ""));
        actions.Children.Add(Act("Add a fact", () => _ = AddFactDialog(a), icon: ""));
        col.Children.Add(actions);

        var lockBox = new ToggleSwitch { Header = "Confidential", IsOn = secret, OnContent = "Never sent to search or shared in exports", OffContent = "Not marked" };
        lockBox.Toggled += (_, _) => { desk.SetConfidential(a.Id, lockBox.IsOn); Draw(); };
        col.Children.Add(lockBox);
        col.Children.Add(Act("Forget this source", async () =>
        {
            if (await Confirm("Forget this source?", $"“{a.Title}”, its passages, its {facts.Count} facts and its kept copies are removed from the memory. Cases that cite it keep their quotations. This cannot be undone.", "Forget"))
            {
                Try(() =>
                {
                    foreach (var s in copies)
                        File.Delete(s.File);
                    desk.Forget(a.Id);
                });
                memPick = null;
                Draw();
            }
        }, icon: ""));
        return Card(col, 18);
    }

    /// <summary>One fact with how far it can be trusted and what can be done about it.</summary>
    UIElement FactLine(Fact f, bool compact = false)
    {
        var (tone, word) = f.Status switch
        {
            "accepted" => (Green, "Checked"),
            "record" => (Blue, "Record"),
            _ => f.Origin == "editor" ? (Green, "Yours") : (Amber, "Read by model"),
        };
        var col = Column(4,
            Split(Text(f.Sentence, 14).Selectable(), Chip(word, tone)),
            Text("“" + f.Quote + "”", 12.5, Soft).Selectable().Clamp(compact ? 2 : 6));
        if (!compact)
        {
            var a = desk.ArticleById(f.Source);
            var actions = Flow(6);
            if (f.Status is not ("accepted" or "record"))
                actions.Children.Add(Act("Checked", () => { desk.JudgeFact(f.Id, true); Draw(); }, icon: ""));
            actions.Children.Add(Act("Edit", () => _ = EditFactDialog(f), icon: ""));
            actions.Children.Add(Act("Wrong", async () =>
            {
                if (await Confirm("Mark this fact wrong?", "It leaves the party file, searches, exports and connections. The source stays.", "Mark wrong"))
                {
                    desk.JudgeFact(f.Id, false);
                    Draw();
                }
            }, icon: ""));
            if (a != null)
                actions.Children.Add(Act(a.Domain, () => { memParty = 0; memTab = "search"; memPick = new Hit("fact", f.Id, f.Source, f.Sentence, f.Quote, f.Date, 0); Draw(); }, icon: ""));
            var choose = new CheckBox { Content = "Choose", IsChecked = memChosen.Contains(("fact", f.Id)), MinWidth = 0 };
            choose.Click += (_, _) =>
            {
                if (choose.IsChecked == true)
                    memChosen.Add(("fact", f.Id));
                else
                    memChosen.Remove(("fact", f.Id));
            };
            actions.Children.Add(choose);
            col.Children.Add(actions);
        }
        return compact ? col : Spine(col, tone);
    }

    // ---- Fact dialogs ----------------------------------------------------------------

    ContentDialog Dialog(string title, UIElement content, string primary) =>
        new()
        {
            Background = Hex(0x1A1612),
            Resources = DialogPalette(),
            XamlRoot = shell.XamlRoot,
            Title = title,
            Content = new ScrollViewer { Content = content, MaxHeight = 560 },
            PrimaryButtonText = primary,
            CloseButtonText = "Cancel",
            DefaultButton = ContentDialogButton.Primary,
        };

    async Task<string> AskText(string title, string header, string text)
    {
        var box = new TextBox { Header = header, Text = text, MinWidth = 360 };
        box.Loaded += (_, _) => { box.Focus(FocusState.Programmatic); box.SelectAll(); };
        return await Dialog(title, box, "Save").ShowAsync() == ContentDialogResult.Primary ? box.Text.Trim() : "";
    }

    static readonly string[] PartyKinds = ["person", "organization", "place", "thing", "event"];
    static readonly string[] ObjectKinds = ["person", "organization", "place", "thing", "event", "amount", "text"];

    static ComboBox Choice(string header, IEnumerable<string> items, int index)
    {
        var c = new ComboBox { Header = header, MinWidth = 200 };
        foreach (var i in items)
            c.Items.Add(i);
        c.SelectedIndex = Math.Max(0, index);
        return c;
    }

    async Task EditFactDialog(Fact f)
    {
        var relations = Facts.Picker(f.Relation);
        var relation = Choice("Relation", relations.Select(r => r.Phrase), Array.FindIndex(relations, r => r.Key == f.Relation));
        var other = new TextBox { Header = "Whom or what", Text = f.Target };
        var otherKind = Choice("Which is a", ObjectKinds, Array.IndexOf(ObjectKinds, f.Object > 0 ? f.ObjectKind : "text"));
        var date = new TextBox { Header = "When (YYYY, YYYY-MM or YYYY-MM-DD)", Text = f.Date, PlaceholderText = "Leave empty when unknown" };
        var body = Column(10,
            Text($"{f.SubjectName} …", 15),
            relation, other, otherKind, date,
            Text("The quotation stays as the source wrote it. Your correction is marked checked.", 12, Muted),
            Spine(Text("“" + f.Quote + "”", 12.5, Soft), Blue));
        if (await Dialog("Correct this fact", body, "Save").ShowAsync() != ContentDialogResult.Primary)
            return;
        Try(() => desk.EditFact(f.Id, relations[relation.SelectedIndex].Key, other.Text.Trim(), ObjectKinds[otherKind.SelectedIndex], Facts.Day(date.Text.Trim())));
        Draw();
    }

    async Task AddFactDialog(Article a)
    {
        var relations = Facts.Picker();
        var subject = new TextBox { Header = "Who or what", PlaceholderText = "As the source names them" };
        var subjectKind = Choice("Which is a", PartyKinds, 0);
        var relation = Choice("Relation", relations.Select(r => r.Phrase), 0);
        var other = new TextBox { Header = "Whom or what" };
        var otherKind = Choice("Which is a", ObjectKinds, 1);
        var date = new TextBox { Header = "When it happened", PlaceholderText = "YYYY, YYYY-MM or YYYY-MM-DD; empty if unknown" };
        var quote = new TextBox { Header = "The sentence in the source that says so", AcceptsReturn = true, TextWrapping = TextWrapping.Wrap, MinHeight = 80 };
        var body = Column(10,
            Text($"From “{a.Title}”", 13, Muted),
            Split(subject, subjectKind), relation, Split(other, otherKind), date, quote,
            Text("Paste the words as they appear. A fact is only kept when the source contains its quotation.", 12, Muted));
        if (await Dialog("Add a fact", body, "Add").ShowAsync() != ContentDialogResult.Primary)
            return;
        try
        {
            desk.AddEditorFact(subject.Text.Trim(), PartyKinds[subjectKind.SelectedIndex], relations[relation.SelectedIndex].Key, other.Text.Trim(), ObjectKinds[otherKind.SelectedIndex], Facts.Day(date.Text.Trim()), a, quote.Text);
            Notify("Fact added", "It is on file, marked as yours.");
            Draw();
        }
        catch (Exception e)
        {
            Fail(e);
        }
    }

    // ---- Party file ------------------------------------------------------------------

    UIElement PartyFile(PartyRow p)
    {
        var all = desk.FactsAbout(p.Id).Where(f => f.Subject != f.Object).ToList();
        var shown = memFactFilter switch
        {
            "record" => all.Where(f => f.Status == "record").ToList(),
            "checked" => all.Where(f => f.Status == "accepted" || f.Origin == "editor").ToList(),
            "model" => all.Where(f => f.Status is not ("accepted" or "record") && f.Origin != "editor").ToList(),
            _ => all,
        };
        var sources = all.Select(f => f.Source).Distinct().ToList();
        var bySource = desk.CasesBySource();
        var caseIds = sources.SelectMany(s => bySource.GetValueOrDefault(s) ?? []).Distinct().ToList();

        // A portrait, when a case board already found a licensed one.
        UIElement face;
        var key = Desk.NameKey(p.Name);
        var picture = desk.Cases().SelectMany(c => desk.Figures(c.Id)).FirstOrDefault(f => f.HasPicture && Desk.NameKey(f.Name) == key);
        if (picture != null)
        {
            var image = new Image { Source = new BitmapImage(new Uri(picture.File)) { DecodePixelWidth = 180 }, Stretch = Stretch.UniformToFill };
            AutomationProperties.SetName(image, "Picture of " + p.Name);
            face = new Border { Width = 88, Height = 88, CornerRadius = new CornerRadius(44), Child = image, BorderBrush = Edge, BorderThickness = new Thickness(1) };
            ToolTipService.SetToolTip(face, picture.Credit);
        }
        else
        {
            var initials = Display(Desk.Initials(key), 30, Soft);
            initials.HorizontalAlignment = HorizontalAlignment.Center;
            initials.VerticalAlignment = VerticalAlignment.Center;
            face = new Border { Width = 88, Height = 88, CornerRadius = new CornerRadius(44), Background = Raised, BorderBrush = Edge, BorderThickness = new Thickness(1), Child = initials };
        }

        var records = all.Count(f => f.Status == "record");
        var checkedCount = all.Count(f => f.Status == "accepted" || f.Origin == "editor");
        var header = Row(18, face, Column(4,
            Label(p.Kind, Red),
            Display(p.Name, 34).Selectable(),
            Text($"{all.Count} facts from {sources.Count} source{(sources.Count == 1 ? "" : "s")} · {records} from records · {checkedCount} checked · {caseIds.Count} case{(caseIds.Count == 1 ? "" : "s")}", 13.5, Muted)));

        var back = Act("Memory", () => { memParty = 0; Draw(); }, icon: "");
        var top = Split(back, Flow(8,
            Act("Take out", () => _ = ShowExport(p.Name, [("party", p.Id, "")]), true, ""),
            Act("Merge with…", () => _ = MergeDialog(p), icon: "")));

        // Names it is on file under. A wrong merge is undone here.
        var names = Column(6, SectionTitle("Names on file"));
        var aliases = desk.Aliases(p.Id);
        var own = Desk.NameKey(p.Name);
        var nameRow = Flow(6);
        foreach (var alias in aliases)
        {
            if (alias == own)
            {
                nameRow.Children.Add(Chip(alias, Ink, true));
                continue;
            }
            var split = new Button { Content = Row(6, Text(alias, 13), Glyph("", 11, Muted)), Padding = new Thickness(8, 3, 8, 4) };
            AutomationProperties.SetName(split, $"Split {alias} off into its own party");
            ToolTipService.SetToolTip(split, "Not the same party? Split this name off.");
            split.Click += async (_, _) =>
            {
                if (!await Confirm($"Split “{alias}” off?", $"“{alias}” becomes a party of its own. Facts whose quotation uses that name, and not “{p.Name}”, go with it.", "Split"))
                    return;
                try
                {
                    var id = desk.Split(p.Id, alias);
                    Notify("Split", $"“{alias}” is now its own party.", InfoBarSeverity.Success, Act("Open it", () => { memParty = id; Draw(); }));
                    Draw();
                }
                catch (Exception e)
                {
                    Fail(e);
                }
            };
            nameRow.Children.Add(split);
        }
        names.Children.Add(nameRow);
        if (aliases.Count > 1)
            names.Children.Add(Text("Names were merged because they look like the same party. Select one that is not, to split it off.", 12, Muted));

        // Facts, grouped the way a reporter reads a dossier: ties, money, power, scrutiny…
        var filters = Flow(6);
        foreach (var (k, label, n) in new[] { ("all", "All", all.Count), ("record", "From records", records), ("checked", "Checked", checkedCount), ("model", "Read by model", all.Count - records - checkedCount) })
        {
            var b = new Microsoft.UI.Xaml.Controls.Primitives.ToggleButton { Content = $"{label} · {n}", IsChecked = memFactFilter == k };
            b.Click += (_, _) => { memFactFilter = k; Draw(); };
            filters.Children.Add(b);
        }
        var factCol = Column(10, SectionTitle("What is on file", filters));
        string FamilyName(string f) => f switch
        {
            "tie" => "Ties: jobs, ownership, family",
            "money" => "Money: payments, funding, donations, lobbying",
            "favor" => "Decisions and contracts",
            "power" => "Appointments and oversight",
            "scrutiny" => "Investigations, lawsuits and charges",
            "warning" => "Warnings and what was known",
            "denial" => "Denials",
            "statement" => "Statements",
            "contact" => "Meetings and contact",
            "harm" => "Harm",
            "place" => "Places",
            _ => "Other",
        };
        foreach (var group in shown.GroupBy(f => Facts.Family(f.Relation)).OrderByDescending(g => g.Count()))
        {
            factCol.Children.Add(Label($"{FamilyName(group.Key)} · {group.Count()}", Soft, 11.5));
            foreach (var f in group.OrderBy(f => f.Date.Length == 0).ThenBy(f => f.Date))
                factCol.Children.Add(FactLine(f));
        }
        if (shown.Count == 0)
            factCol.Children.Add(Text("Nothing under this filter.", 13, Muted));
        if (memChosen.Count > 0)
            factCol.Children.Insert(1, Tray());

        // The side: cases, and what has not been checked yet.
        var side = Column(16);
        var casesCol = Column(6, SectionTitle("Cases"));
        foreach (var id in caseIds)
            if (desk.Cases().FirstOrDefault(c => c.Id == id) is { } c)
                casesCol.Children.Add(Tile(Column(2, Label($"RSN-{c.Id:000} · {c.Status}"), Text(c.Draft.Title, 14).Clamp(2)), c.Draft.Title, () => OpenCase(c.Id)));
        if (caseIds.Count == 0)
            casesCol.Children.Add(Text("No case uses these sources yet.", 13, Muted));
        side.Children.Add(casesCol);

        bool person = p.Kind == "person";
        var gaps = Column(8, SectionTitle("Not checked yet"),
            Text("Public records that have not been searched for this name. Each lookup is kept in the memory.", 12.5, Muted));
        int open = 0;
        // A register counts as searched when it was looked up from here, or its records are already on file.
        var hosts = sources.Select(id => desk.ArticleById(id)?.Url ?? "")
            .Select(u => Uri.TryCreate(u, UriKind.Absolute, out var x) ? x.Host : "").ToList();
        foreach (var (tool, what, people, orgs, host) in Investigator.Registers)
        {
            if (person ? !people : !orgs)
                continue;
            var looked = desk.Setting($"looked:{tool}:{p.Id}");
            if (looked.Length > 0 || hosts.Any(h => h == host || h.EndsWith("." + host)))
                continue;
            open++;
            gaps.Children.Add(Split(Text(what, 13.5, Soft), Job("Look up", async ct =>
            {
                var result = await new Investigator(desk, models).Lookup(tool, p.Name, Report, ct);
                desk.Set($"looked:{tool}:{p.Id}", DateTime.Now.ToString("yyyy-MM-dd"));
                Report(result.Split('\n').FirstOrDefault(l => l.Trim().Length > 0) ?? "Done.");
                Draw();
            })));
        }
        if (open == 0)
            gaps.Children.Add(Text("Every register suited to this party has been searched.", 13, Soft));
        side.Children.Add(gaps);

        return Sheet(top, header, names, MainSide(factCol, side, 360));
    }

    async Task MergeDialog(PartyRow p)
    {
        var search = new AutoSuggestBox { Header = $"The same party as {p.Name}, under another name", PlaceholderText = "Type a name", MinWidth = 380 };
        PartyRow? chosen = null;
        search.TextChanged += (s, e) =>
        {
            if (e.Reason == AutoSuggestionBoxTextChangeReason.UserInput)
                s.ItemsSource = desk.Parties(s.Text, 8).Where(x => x.Id != p.Id).Select(x => $"{x.Name} ({x.Kind}, {x.Facts} facts)").ToList();
        };
        search.SuggestionChosen += (s, e) =>
        {
            var text = e.SelectedItem?.ToString() ?? "";
            chosen = desk.Parties(text.Split(" (")[0], 8).FirstOrDefault(x => x.Id != p.Id);
        };
        var body = Column(10, search, Text("Their facts and names join this party file. If it turns out wrong, split the name off again.", 12.5, Muted));
        if (await Dialog("Merge parties", body, "Merge").ShowAsync() != ContentDialogResult.Primary)
            return;
        chosen ??= desk.Parties(search.Text, 1).FirstOrDefault(x => x.Id != p.Id);
        if (chosen == null)
        {
            Notify("No party by that name", "Choose one from the suggestions.", InfoBarSeverity.Warning);
            return;
        }
        Try(() => desk.Merge(p.Id, chosen.Id));
        Notify("Merged", $"{chosen.Name} is now part of {p.Name}.");
        Draw();
    }
}
