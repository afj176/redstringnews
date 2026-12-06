using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Newsroom;
using static RedString.Theme;

namespace RedString;

public sealed partial class DeskWindow
{
    // ---- Desk ----------------------------------------------------------------------

    UIElement DeskPage()
    {
        var articles = desk.Articles();
        var cases = desk.Cases();
        var leads = Newsroom.Index.Leads(articles);
        var review = cases.Where(c => c.Status == "Review").ToArray();
        var published = cases.Where(c => c.Status == "Published").ToArray();

        var title = Display("Follow the string", 46);
        var intro = Text(
            articles.Count == 0
                ? "Pull in the wire, find what the headlines share, and build the case."
                : $"{Plural(leads.Count, "lead")} across {Plural(articles.Select(a => a.Domain).Distinct().Count(), "publisher")}. {Plural(review.Length, "draft")} waiting on you.",
            15,
            Soft
        );
        intro.MaxWidth = 480;
        intro.HorizontalAlignment = HorizontalAlignment.Left;
        var hero = Banner(
            darkroom,
            Column(
                10,
                Label("Assignment desk", Red),
                title,
                intro,
                Row(
                    Job("New investigation", Commission, true, "", wait: false),
                    Job("Refresh wire", Refresh, icon: "")
                )
            ),
            220
        );

        var left = Column(12, SectionTitle("Cross-source leads", Count(leads.Count)));
        if (leads.Count == 0)
            left.Children.Add(
                articles.Count == 0
                    ? Empty(
                        "",
                        "No coverage yet",
                        "Refresh the wire to pull today's stories, or open the fictional Northbrook sample to look around.",
                        Job("Refresh wire", Refresh, true),
                        Act("Load sample case", LoadSample)
                    )
                    : Empty(
                        "",
                        "No leads yet",
                        "Nothing on the wire overlaps across publishers. More coverage will surface leads.",
                        Job("Refresh wire", Refresh, true)
                    )
            );
        var strongest = leads.Count > 0 ? leads[0].Score : 1;
        foreach (var lead in leads)
            left.Children.Add(LeadCard(lead, strongest));

        var right = Column(22);
        var run = new ContentControl
        {
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            IsTabStop = false,
        };
        right.Children.Add(run);
        void Live()
        {
            run.Visibility = active == null ? Visibility.Collapsed : Visibility.Visible;
            if (active == null)
                return;
            var steps = Column(4);
            foreach (var line in activity.TakeLast(8))
            {
                var t = Text(line, 12.5, Soft).Clamp(2);
                t.FontFamily = Mono;
                steps.Children.Add(t);
            }
            if (activity.Count == 0)
                steps.Children.Add(Text("Warming up…", 13, Muted));
            run.Content = Spine(
                Column(10, Row(8, Dot(Red), Label("Live run", Red)), steps),
                Yarn
            );
        }
        Live();
        live = Live;

        var queue = Column(8, SectionTitle("Review queue", Count(review.Length)));
        foreach (var c in review.Take(6))
            queue.Children.Add(CaseTile(c));
        if (review.Length == 0)
            queue.Children.Add(Text("Finished drafts land here for review.", 14, Muted));
        right.Children.Add(queue);
        if (published.Length > 0)
        {
            var recent = Column(8, SectionTitle("Recently published"));
            foreach (var c in published.Take(3))
                recent.Children.Add(CaseTile(c));
            right.Children.Add(recent);
        }
        if (cases.Any(c => c.Model == Sample.Model))
            right.Children.Add(Act("Remove sample case", RemoveSample));
        return NextStepCard() is { } next
            ? Sheet(hero, next, MainSide(left, right, 350))
            : Sheet(hero, MainSide(left, right, 350));
    }

    static string Plural(int n, string noun) => n == 1 ? "1 " + noun : $"{n:N0} {noun}s";

    UIElement LeadCard(Lead lead, double strongest)
    {
        var sources = Flow(6);
        foreach (var domain in lead.Sources.Select(a => a.Domain).Distinct().Take(4))
            sources.Children.Add(Chip(domain, Amber));
        var strength = new ProgressBar
        {
            Value = 100 * lead.Score / strongest,
            Width = 90,
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetName(strength, "Lead strength");
        var others = Column(3);
        foreach (var a in lead.Sources.Skip(1).Take(2))
            others.Children.Add(Text("— " + a.Title, 13, Muted).Clamp(1));
        return Card(
            Column(
                10,
                Split(
                    sources,
                    Row(
                        8,
                        Label($"{lead.Sources.Length} stories"),
                        strength
                    )
                ),
                Head(lead.Sources[0].Title, 20).Clamp(3),
                others,
                Split(
                    Text("Shared: " + lead.Anchor.Replace(" ", ", "), 13, Soft),
                    Job("Investigate", ct => Investigate(lead.Anchor, ct), icon: "")
                )
            )
        );
    }

    Button CaseTile(CaseFile c)
    {
        bool current = section is CaseSection && selected == c.Id;
        var bar = new ProgressBar
        {
            Value = c.FactCheck,
            Margin = new Thickness(0, 4, 0, 0),
            Background = Edge,
        };
        AutomationProperties.SetName(bar, "Claims verified");
        return Tile(
            Column(
                5,
                Split(Label($"RSN-{c.Id:000}", Amber), Label(Ago(c.Date))),
                Head(c.Draft.Title, 16).Clamp(3),
                Text(
                    c.Status == "Review"
                        ? $"{c.FactCheck}% verified · {System.Numerics.BitOperations.PopCount((uint)c.Checks)}/{Desk.Checklist.Length} checks"
                        : c.Status,
                    12.5,
                    Muted
                ),
                bar
            ),
            c.Draft.Title,
            () => OpenCase(c.Id),
            current ? Hex(0x2B1B17) : null,
            current ? Hex(0x2B1B17) : null,
            current ? Yarn : null
        );
    }

    void LoadSample() =>
        Try(() =>
        {
            OpenCase(Sample.Load(desk));
            Notify("Sample loaded", "Northbrook is fictional. Remove it from the desk any time.");
        });

    async void RemoveSample()
    {
        try
        {
            if (
                await Confirm(
                    "Remove the Northbrook sample?",
                    "The sample case and its fictional sources are deleted. Nothing else changes.",
                    "Remove"
                )
            )
            {
                Sample.Remove(desk);
                Draw();
            }
        }
        catch (Exception e)
        {
            Fail(e);
        }
    }

    async Task Commission(CancellationToken ct)
    {
        var topic = new TextBox
        {
            Header = "What are you looking into?",
            PlaceholderText = "A topic, organization or event covered on the wire",
            AcceptsReturn = true,
            MinHeight = 96,
            MinWidth = 420,
            TextWrapping = TextWrapping.Wrap,
        };
        var match = Text("", 13, Muted);
        var dialog = new ContentDialog
        {
            Background = Hex(0x1A1612),
            Resources = DialogPalette(),
            XamlRoot = shell.XamlRoot,
            Title = "New investigation",
            Content = Column(10, topic, match),
            PrimaryButtonText = "Investigate",
            CloseButtonText = "Cancel",
            DefaultButton = ContentDialogButton.Primary,
            IsPrimaryButtonEnabled = false,
        };
        var articles = desk.Articles();
        topic.TextChanged += (_, _) =>
        {
            bool blank = string.IsNullOrWhiteSpace(topic.Text);
            var n = blank ? 0 : Newsroom.Index.Search(articles, topic.Text, 50).Length;
            match.Text =
                blank ? ""
                : n == 0 ? "Nothing on the wire matches yet. The investigation starts on the web and in public records."
                : $"{n}{(n == 50 ? "+" : "")} stories on the wire match, and the investigation also searches the web and public records.";
            dialog.IsPrimaryButtonEnabled = !blank;
        };
        using var hide = ct.Register(() => DispatcherQueue.TryEnqueue(dialog.Hide));
        if (await dialog.ShowAsync() == ContentDialogResult.Primary)
            await Investigate(topic.Text, ct);
        else
            Report("Ready");
    }

    async Task Investigate(string topic, CancellationToken ct)
    {
        if (string.IsNullOrWhiteSpace(topic))
            throw new InvalidOperationException("Enter an investigation brief.");
        if (!File.Exists(desk.Setting("model")))
            throw new InvalidOperationException("Choose a model on the Models page first.");
        Report("Opening investigation: " + topic.Trim());
        var id = await new Investigator(desk, models).Investigate(
            topic.Trim(),
            desk.Setting("model"),
            Report,
            ct
        );
        Report("Draft ready for review.");
        Did("investigate");
        if (section is DeskSection or LogSection)
            Draw();
        else
            DrawRail();
        Notify(
            "Draft ready for review",
            desk.Cases().First(c => c.Id == id).Draft.Title,
            InfoBarSeverity.Success,
            Act(
                "Open case",
                () =>
                {
                    toast.IsOpen = false;
                    OpenCase(id);
                }
            )
        );
        // While the model is still loaded, it says which topics the cases now point to
        // (sources.md 3.3b). A failure here never fails the investigation.
        try
        {
            var said = TopicsSuggested(await Newsroom.Topics.Ask(desk, models, _ => { }, ct));
            Report(said.Length > 0 ? "Draft ready for review. " + said : "Draft ready for review.");
        }
        catch (Exception e) when (e is HttpRequestException or IOException or InvalidOperationException or System.Text.Json.JsonException && !ct.IsCancellationRequested)
        {
            Report("Draft ready for review.");
        }
    }

    async Task Refresh(CancellationToken ct)
    {
        var n = await Wire.Refresh(desk, Report, ct);
        await AfterRefresh(ct);
        Report(n == 1 ? "1 new article." : $"{n} new articles.");
        Did("refresh");
        if (section is DeskSection or WireSection)
            Draw();
        // One tip at most: the topics the cases suggest, else that the wire can teach (guide.md 3).
        if (desk.SuggestedTopics().Count > 0)
            Tip("suggested");
        else if (!desk.FollowsEnforcement())
            Tip("refreshed");
        await HarvestWire(ct);
    }

    /// <summary>
    /// After every refresh: the once-a-day look at what the sources cite (scores.md 5), then the
    /// track records again (1.6).
    /// </summary>
    async Task AfterRefresh(CancellationToken ct)
    {
        try
        {
            await Scores.CitedPass(desk, Report, ct);
        }
        catch (Exception e) when (!ct.IsCancellationRequested)
        {
            Report("Could not check what your sources cite: " + e.Message);
        }
        EnsureScores(true);
    }

    /// <summary>
    /// After every refresh, when a model is chosen: the enforcement records waiting on the wire
    /// are read for the schemes they describe (harvest.md 7.2). It comes after the refresh has
    /// said what it brought in, so what the reading says is what stays on the status line.
    /// </summary>
    async Task HarvestWire(CancellationToken ct)
    {
        var read = Harvest.Waiting(desk).Count;
        if (!File.Exists(desk.Setting("model")) || read == 0)
            return;
        try
        {
            var kept = await Harvest.Wire(desk, models, Report, ct);
            if (kept > 0)
            {
                Report($"{kept} scheme{(kept == 1 ? "" : "s")} harvested from the public record.");
                DispatcherQueue.TryEnqueue(() => Notify(
                    kept == 1 ? "A scheme was harvested" : $"{kept} schemes were harvested",
                    "Read from enforcement records on the wire. Every case is now checked for the same shape."));
            }
            else
                Report($"{read} enforcement record{(read == 1 ? "" : "s")} read. None described a new scheme.");
        }
        catch (Exception e) when (e is HttpRequestException or InvalidDataException or System.Text.Json.JsonException or InvalidOperationException or IOException && !ct.IsCancellationRequested)
        {
            Report("Schemes could not be read: " + e.Message);
        }
    }

    // ---- Wire ----------------------------------------------------------------------

    string wireQuery = "";
    string wirePublisher = "";
    int wireLimit = 30;

    /// <summary>
    /// The Stories tab of the source wire (scores.md 7): what the sources brought in, each story
    /// with who it came from and how that source has held up, and beside them what was noticed.
    /// </summary>
    UIElement StoriesTab(List<Feed> feeds, ScoreBoard board)
    {
        var rows = desk.Articles();
        var exhibits = desk.Exhibits();
        var byId = feeds.ToDictionary(f => f.Id);
        string From(Article a) => a.Feed != 0 && byId.TryGetValue(a.Feed, out var f) ? Desk.SourceName(f) : a.Domain;
        var publishers = rows.GroupBy(From)
            .OrderByDescending(g => g.Count())
            .Select(g => (Domain: g.Key, Count: g.Count()))
            .ToArray();
        var query = new AutoSuggestBox
        {
            PlaceholderText = "Search headlines and text",
            QueryIcon = new SymbolIcon(Symbol.Find),
            Text = wireQuery,
        };
        AutomationProperties.SetName(query, "Search the wire");
        var publisher = new ComboBox
        {
            MinWidth = 210,
            ItemsSource = new[] { "All sources" }
                .Concat(publishers.Select(p => $"{p.Domain} ({p.Count})"))
                .ToArray(),
            SelectedIndex =
                1 + Array.FindIndex(publishers, p => p.Domain == wirePublisher),
        };
        AutomationProperties.SetName(publisher, "Source");
        var list = Column(8);
        void Fill()
        {
            list.Children.Clear();
            var scope = wirePublisher == "" ? rows : rows.Where(a => From(a) == wirePublisher);
            var found = Newsroom.Index.Search(scope, wireQuery, wireLimit + 1);
            foreach (var a in found.Take(wireLimit))
                list.Children.Add(Story(a, exhibits, a.Feed != 0 ? byId.GetValueOrDefault(a.Feed) : null, board));
            if (found.Length > wireLimit)
                list.Children.Add(
                    Act(
                        "Show more",
                        () =>
                        {
                            wireLimit += 30;
                            Fill();
                        }
                    )
                );
            if (found.Length == 0)
                list.Children.Add(
                    rows.Count == 0
                        ? Empty(
                            "\uE789",
                            "The wire is quiet",
                            "Refresh your feeds to pull in the first stories.",
                            Job("Refresh wire", Refresh, true)
                        )
                        : Text("No stories match.", 14, Muted)
                );
        }
        query.TextChanged += (_, _) =>
        {
            wireQuery = query.Text;
            wireLimit = 30;
            Fill();
        };
        publisher.SelectionChanged += (_, _) =>
        {
            wirePublisher =
                publisher.SelectedIndex > 0 ? publishers[publisher.SelectedIndex - 1].Domain : "";
            wireLimit = 30;
            Fill();
        };
        Fill();
        var main = Column(10, Split(query, publisher, 8), list);
        return Beside(main, StoriesSide(feeds, board), 340, 900);
    }

    /// <summary>Main and side columns, side by side from <paramref name="wide"/> pixels, else stacked.</summary>
    static Grid Beside(FrameworkElement main, FrameworkElement side, double sideWidth, double wide)
    {
        var g = new Grid { RowSpacing = 16, ColumnSpacing = 22 };
        var second = new ColumnDefinition { Width = new GridLength(sideWidth) };
        g.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
        g.ColumnDefinitions.Add(second);
        g.RowDefinitions.Add(new() { Height = GridLength.Auto });
        g.RowDefinitions.Add(new() { Height = GridLength.Auto });
        main.VerticalAlignment = side.VerticalAlignment = VerticalAlignment.Top;
        Grid.SetColumn(side, 1);
        g.Children.Add(main);
        g.Children.Add(side);
        g.SizeChanged += (_, e) =>
        {
            bool narrow = e.NewSize.Width < wide;
            second.Width = new GridLength(narrow ? 0 : sideWidth);
            g.ColumnSpacing = narrow ? 0 : 22;
            Grid.SetColumn(side, narrow ? 0 : 1);
            Grid.SetRow(side, narrow ? 1 : 0);
        };
        return g;
    }

    /// <summary>The side column: add a source, what was noticed, and the mix (scores.md 7).</summary>
    FrameworkElement StoriesSide(List<Feed> feeds, ScoreBoard board)
    {
        var box = new TextBox { PlaceholderText = "Paste a site, article, PDF or a name", FontSize = 13.5 };
        AutomationProperties.SetName(box, "Add a source from the stories");
        box.KeyDown += (_, e) =>
        {
            if (e.Key == Windows.System.VirtualKey.Enter && box.Text.Trim().Length > 0)
            {
                e.Handled = true;
                addText = box.Text.Trim();
                wireTab = "sources";
                Draw();
                Look();
            }
        };
        var add = Card(Column(10, Head("Add a source", 18), box, Text("The same box as on Sources. Results open there.", 12, Muted)), 16);

        var noticed = Column(10, Head("Noticed about your sources", 18));
        var shown = board.Alerts.Take(3).ToList();
        foreach (var a in shown)
            noticed.Children.Add(Column(3, Label(Scores.Heading(a.Kind), AlertTone(a.Kind), 10), Text(a.Title, 13).Clamp(2)));
        if (shown.Count == 0)
            noticed.Children.Add(Text(board.Built == DateTime.MinValue ? "Working out track records…" : "Nothing needs a look. Track records grow with every refresh.", 12.5, Muted));
        var open = Link("Open Sources", () =>
        {
            wireTab = "sources";
            Draw();
        });
        open.Padding = new Thickness(0);
        noticed.Children.Add(open);

        var mix = Newsroom.Sources.Mix(feeds);
        var thin = Newsroom.Sources.Thin(mix);
        var bar = MixBar(mix, double.NaN);
        bar.HorizontalAlignment = HorizontalAlignment.Stretch;
        var mixCard = Card(
            Column(
                8,
                Head("Your mix", 18),
                bar,
                Text(thin.Length == 0 ? "Balanced." : $"Thin on {Newsroom.Sources.Legend(thin, 0)[2..]}.", 12.5, Muted)
            ),
            16
        );
        var side = Column(12, add, Card(noticed, 16), mixCard);
        side.Width = double.NaN;
        return side;
    }

    UIElement Story(Article a, List<Exhibit> exhibits, Feed? feed, ScoreBoard board)
    {
        int media = exhibits.Count(e => e.Source == a.Id);
        var who = Row(8, Label(feed != null ? Desk.SourceName(feed) : a.Domain, Amber));
        if (feed != null && board.Of(feed.Id) is { First: >= 3 } r)
            who.Children.Add(Text($"· scoops hold up {r.Held} of {r.First}", 12, Green));
        if (feed is { Kind: "watch" })
            who.Children.Add(Chip("Watch", Amber));
        var head = Column(
            6,
            Split(who, Label(Ago(a.Date))),
            Head(a.Title, 18).Clamp(3)
        );
        if (a.Body.Length > 0)
            head.Children.Add(Text(a.Body[..Math.Min(a.Body.Length, 420)], 13.5, Muted).Clamp(2));
        head.Children.Add(
            Row(
                Job("Investigate", ct => Investigate(a.Title, ct), icon: "\uE721"),
                Act("Open source", () => Open(a.Url), icon: "\uE8A7"),
                IconButton(
                    "\uE723",
                    "Attach image, video or audio evidence",
                    async () => await Work(ct => Attach(a, ct))
                )
            )
        );
        if (media > 0)
            head.Children.Add(MediaControls(a, exhibits));
        return Card(head, 14);
    }

    /// <summary>How deep investigations go, and an optional search key.</summary>
    UIElement ResearchSettings()
    {
        int[] depths = [6, 12, 20, 30];
        var current = int.TryParse(desk.Setting("research-steps"), out var n) ? n : Investigator.DefaultSteps;
        var depth = new ComboBox
        {
            Header = "How far investigators dig",
            ItemsSource = new[] { "6 · quick", "12 · standard", "20 · thorough", "30 · exhaustive" },
            SelectedIndex = Math.Max(0, Array.IndexOf(depths, current)),
            HorizontalAlignment = HorizontalAlignment.Stretch,
        };
        depth.SelectionChanged += (_, _) =>
            desk.Set("research-steps", depths[Math.Max(0, depth.SelectedIndex)].ToString());
        var column = Column(
            10,
            SectionTitle("Web research and public records"),
            Text(
                "Investigators search the web and worldwide news, read pages and documents, and check public records: federal spending, campaign donations, lobbying, company registries and ownership, SEC filings, offshore leaks, sanctions lists, nonprofit filings, court opinions, federal rules, DocumentCloud, the Internet Archive, historic newspapers, research papers, LittleSis and Wikidata. None of it needs an account. Nothing on this PC or your network is reachable.",
                13,
                Muted
            ),
            depth,
            Label("Optional upgrades", Soft, 12),
            KeyField(
                "brave-key",
                "Brave Search API key",
                "Uses DuckDuckGo without one",
                "Steadier web search when DuckDuckGo asks for a human check."
            ),
            KeyField(
                "data-gov-key",
                "api.data.gov key",
                "Uses the shared demo key without one",
                "Free from api.data.gov. Lifts the shared limit of about 30 lookups an hour on campaign finance, court opinions, Congress and federal dockets."
            ),
            KeyField(
                "sec-contact",
                "Contact for SEC downloads",
                "Reads filings from the Internet Archive without one",
                "SEC.gov serves filing documents only to programs that give a name and email address. It is sent to sec.gov and nowhere else.",
                secret: false
            )
        );
        return column;
    }

    /// <summary>A saved setting entered once, shown as saved, with replace and remove.</summary>
    UIElement KeyField(string setting, string header, string placeholder, string help, bool secret = true)
    {
        var has = desk.Setting(setting).Length > 0;
        Control box;
        Func<string> value;
        Action clear;
        if (secret)
        {
            var p = new PasswordBox { Header = header, PlaceholderText = has ? "Saved" : placeholder };
            (box, value, clear) = (p, () => p.Password, () => p.Password = "");
        }
        else
        {
            var t = new TextBox { Header = header, PlaceholderText = has ? desk.Setting(setting) : placeholder };
            (box, value, clear) = (t, () => t.Text, () => t.Text = "");
        }
        void Apply()
        {
            if (setting == "sec-contact")
                Research.SecContact = desk.Setting(setting);
        }
        var save = Act(
            has ? "Replace" : "Save",
            () =>
            {
                desk.Set(setting, value().Trim());
                clear();
                Apply();
                Draw();
                Report(desk.Setting(setting).Length > 0 ? $"{header} saved." : $"{header} cleared.");
            }
        );
        FrameworkElement actions = has ? Row(save, Act("Remove", () =>
        {
            desk.Set(setting, "");
            Apply();
            Draw();
        })) : save;
        actions.VerticalAlignment = VerticalAlignment.Bottom;
        var row = Split(box, actions, 8);
        return Column(4, row, Text(help, 12, Muted));
    }

    /// <summary>What the newsroom remembers: stored sources, search index and facts on file.</summary>
    UIElement LibrarySettings()
    {
        var (sources, passages, embedded, facts, actors) = desk.Holdings();
        string Model() =>
            File.Exists(desk.Setting("model")) ? desk.Setting("model") : throw new InvalidOperationException("Choose a model on the Models page first.");
        return Column(
            10,
            SectionTitle("Newsroom memory"),
            Text(
                "Everything the wire and investigators bring in is kept, split into passages and indexed for meaning as well as words, so a document read months ago can surface when a new lead makes sense of it. Facts read from sources are kept with their exact quotes, and the same party under different names is merged.",
                13,
                Muted
            ),
            Flow(
                18,
                Stat(sources, "sources"),
                Stat(passages, "passages"),
                Stat(embedded, "indexed for meaning"),
                Stat(facts, "facts on file"),
                Stat(actors, "parties")
            ),
            Flow(
                8,
                Act("Open the memory", () => Go(MemorySection), true, ""),
                Job(
                    "Index for search",
                    async ct =>
                    {
                        var n = await desk.Vectors.CatchUp(Report, ct);
                        Report(n == 0 ? "Search index is up to date." : $"Indexed {n} passages and facts.");
                        Draw();
                    },
                    passages > embedded,
                    ""
                ),
                Job(
                    "Read the wire for facts",
                    async ct =>
                    {
                        var n = await new Investigator(desk, models).ReadWire(25, Model(), Report, ct);
                        Report($"Read {n} reports. Facts on file: {desk.Holdings().Facts}.");
                        Draw();
                    },
                    icon: ""
                )
            ),
            Text("Indexing uses a small local model (about 36 MB), downloaded the first time. Reading for facts uses the investigation model on up to 25 unread reports at a time.", 12, Muted)
        );
    }

    static UIElement Stat(int n, string what) =>
        Column(0, Text(n.ToString("N0"), 20, Ink), Label(what, Muted, 11.5));

    // ---- Archive -------------------------------------------------------------------

    UIElement ArchivePage()
    {
        var cases = desk.Cases().Where(c => c.Status == "Published").ToArray();
        if (selected != 0 && cases.FirstOrDefault(c => c.Id == selected) is { } file)
            return CaseView(
                file,
                Act(
                    "Archive",
                    () =>
                    {
                        selected = 0;
                        Draw();
                    },
                    icon: ""
                )
            );
        selected = 0;
        if (cases.Length == 0)
            return Sheet(
                PageTitle("Archive", "Every published investigation"),
                Empty(
                    "",
                    "Nothing published yet",
                    "Cases appear here once they clear editorial review.",
                    Act("Open case files", () => Go(CaseSection), true)
                )
            );
        var grid = new VariableSizedWrapGrid
        {
            Orientation = Orientation.Horizontal,
            ItemWidth = 330,
            ItemHeight = 268,
        };
        foreach (var c in cases)
        {
            var dek = Text(c.Draft.Summary, 13.5, Hex(0x3B3225)).Clamp(4);
            dek.FontFamily = Serif;
            var body = new Grid();
            body.RowDefinitions.Add(new() { Height = new GridLength(1, GridUnitType.Star) });
            body.RowDefinitions.Add(new() { Height = GridLength.Auto });
            body.Children.Add(
                Column(
                    8,
                    Split(
                        Label($"RSN-{c.Id:000}", Hex(0x9A2A20)),
                        Label(Ago(c.Date), Hex(0x6B4F2A))
                    ),
                    Display(c.Draft.Title, 23, Hex(0x1A1612)).Clamp(3),
                    new Border { Height = 1, Background = Hex(0x1A1612, 90) },
                    dek
                )
            );
            var foot = Label(
                $"{c.Draft.Claims.Length} claims · {c.Draft.Claims.Select(x => x.Source).Distinct().Count()} sources",
                Hex(0x6B4F2A)
            );
            Grid.SetRow(foot, 1);
            body.Children.Add(foot);
            var tile = Tile(
                body,
                c.Draft.Title,
                () => OpenCase(c.Id),
                Hex(0xF1E9D2),
                Hex(0xFBF5E4),
                Hex(0xD9CBA4)
            );
            tile.VerticalAlignment = VerticalAlignment.Stretch;
            tile.Margin = new Thickness(0, 0, 16, 16);
            tile.Padding = new Thickness(18);
            tile.CornerRadius = new CornerRadius(2);
            grid.Children.Add(tile);
        }
        return Sheet(
            PageTitle(
                "Archive",
                cases.Length == 1 ? "1 published case" : $"{cases.Length} published cases"
            ),
            grid
        );
    }

    // ---- Log -----------------------------------------------------------------------

    long openRun;

    UIElement LogPage()
    {
        var runs = desk.Runs();
        var title = PageTitle(
            "Research log",
            "Every tool call, excerpt and validation failure, as it happened"
        );
        if (runs.Count == 0)
            return Sheet(
                title,
                Empty(
                    "",
                    "No runs yet",
                    "Start an investigation and each step is recorded here.",
                    Act("Open the desk", () => Go(DeskSection), true)
                )
            );
        var run = runs.FirstOrDefault(r => r.Id == openRun) ?? runs[0];
        var list = Column(8);
        foreach (var r in runs)
        {
            var tone = Tone(r.State);
            bool current = r.Id == run.Id;
            list.Children.Add(
                Tile(
                    Column(
                        5,
                        Split(
                            Row(7, Dot(tone), Label(r.State, tone)),
                            Label(r.Date.Length > 0 ? Ago(r.Date) : "")
                        ),
                        Head(r.Topic, 15).Clamp(2)
                    ),
                    r.Topic + ", " + r.State,
                    () =>
                    {
                        openRun = r.Id;
                        Draw();
                    },
                    current ? Hex(0x2B1B17) : null,
                    current ? Hex(0x2B1B17) : null,
                    current ? Yarn : null
                )
            );
        }
        var trace = Column(10);
        int shown = -1;
        void Fill()
        {
            var now = desk.Runs().FirstOrDefault(r => r.Id == run.Id) ?? run;
            if (now.Trace.Length == shown)
                return;
            shown = now.Trace.Length;
            trace.Children.Clear();
            trace.Children.Add(
                Column(
                    6,
                    Row(Chip(now.State, Tone(now.State), true), Chip(now.Model)),
                    Head(now.Topic, 24)
                )
            );
            foreach (
                var line in now.Trace.Split('\n', StringSplitOptions.RemoveEmptyEntries)
            )
                trace.Children.Add(TraceLine(line));
        }
        Fill();
        live = Fill;
        // Trace on the left reads first; the run list is the side column.
        return Sheet(title, MainSide(Card(trace, 20), list, 330));
    }

    static Microsoft.UI.Xaml.Media.SolidColorBrush Tone(string state) =>
        state switch
        {
            "Completed" or "Graded" => Green,
            "Failed" => Red,
            "Working" => Amber,
            _ => Muted,
        };

    static UIElement TraceLine(string line)
    {
        if (line.StartsWith('{'))
        {
            // Excerpts are stored truncated, so the JSON may not parse.
            try
            {
                var json = System.Text.Json.Nodes.JsonNode.Parse(line)!;
                var card = Card(
                    Column(
                        3,
                        Label($"Source {json["source"]} · {json["Domain"]}", Amber),
                        Text(json["Title"]?.ToString() ?? "", 14),
                        Text(json["excerpt"]?.ToString() ?? "", 13, Muted).Clamp(3)
                    ),
                    11
                );
                card.Margin = new Thickness(20, 0, 0, 0);
                return card;
            }
            catch (System.Text.Json.JsonException) { }
        }
        int dot = line.IndexOf(" · ", StringComparison.Ordinal);
        if (dot > 0 && Investigator.Tools.ContainsKey(line[..dot]))
            return Row(10, Chip(line[..dot], Blue, true), Text(line[(dot + 3)..], 14));
        bool step =
            line.StartsWith("Research ")
            || line.StartsWith("Drafting")
            || line.StartsWith("Correcting");
        var text = Text(line, step ? 14 : 13, step ? Ink : Muted);
        if (step)
            text.FontWeight = Microsoft.UI.Text.FontWeights.SemiBold;
        else
            text.Margin = new Thickness(20, 0, 0, 0);
        return text.Selectable();
    }
}
