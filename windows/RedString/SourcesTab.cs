using Microsoft.UI.Dispatching;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Newsroom;
using Windows.Storage.Pickers;
using static RedString.Theme;

namespace RedString;

/// <summary>
/// The Sources tab of the source wire (sources.md §5): one box that takes anything, a wire
/// proposed for the beat on first run, the sources followed and the research sources built in.
/// </summary>
public sealed partial class DeskWindow
{
    string wireTab = "";

    // The add box and its results (5.3). Kept across redraws so a refresh does not lose them.
    string addText = "";
    Newsroom.Sources.Lookup? lookup;
    CancellationTokenSource? lookupStop;
    Border? lookupHost;

    // The first-run proposal (5.4).
    bool beatOpen;
    bool beatLoaded;
    readonly List<Area> beatPlaces = [];
    readonly List<string> beatTopics = [];
    readonly List<string> beatLanguages = [];
    string beatFocus = "";
    Newsroom.Sources.Lookup? proposal;
    readonly Dictionary<string, Candidate> proposalKnown = [];
    CancellationTokenSource? proposalStop;
    DispatcherQueueTimer? proposalDelay;
    Border? proposalHost;
    Newsroom.Sources.Lookup? beatPaste;
    CancellationTokenSource? beatPasteStop;

    // Lookups report from many checks at once; the screen is repainted at most every 150 ms.
    DispatcherQueueTimer? paintTimer;
    bool lookupDirty,
        proposalDirty;

    static readonly (string Name, string Host)[] ResearchSources =
    [
        ("Web search", "html.duckduckgo.com"),
        ("Worldwide news", "api.gdeltproject.org"),
        ("Federal spending", "api.usaspending.gov"),
        ("Campaign donations", "api.open.fec.gov"),
        ("Lobbying", "lda.gov"),
        ("Company registries", "search.gleif.org"),
        ("SEC filings", "efts.sec.gov"),
        ("Offshore leaks", "offshoreleaks.icij.org"),
        ("Sanctions lists", "sanctionslistservice.ofac.treas.gov"),
        ("Nonprofit filings", "projects.propublica.org"),
        ("Court opinions", "www.courtlistener.com"),
        ("Federal rules", "www.federalregister.gov"),
        ("DocumentCloud", "api.www.documentcloud.org"),
        ("Internet Archive", "archive.org"),
        ("Historic newspapers", "www.loc.gov"),
        ("Research papers", "eutils.ncbi.nlm.nih.gov"),
        ("LittleSis", "littlesis.org"),
        ("Wikidata", "www.wikidata.org"),
    ];

    static readonly SolidColorBrush Tan = Hex(0xC98F5A);

    static Brush PartColor(string part) =>
        part switch
        {
            "local" => Red,
            "regional" => Amber,
            "national" => Soft,
            "wire" => Muted,
            "records" => Blue,
            _ => Tan,
        };

    static (string Text, Brush Color) KindTag(string kind) =>
        kind switch
        {
            "records" => ("Records", Blue),
            "search" => ("Search", Blue),
            "watch" => ("Watch", Amber),
            "doc" => ("Doc", Soft),
            "story" => ("Story", Green),
            "place" => ("Place", Amber),
            _ => ("Feed", Red),
        };

    // ---- The page ------------------------------------------------------------------

    UIElement WirePage()
    {
        var feeds = desk.Feeds();
        bool setUp = desk.Setting("sources-setup") == "done";
        if (wireTab == "")
            wireTab = setUp ? "stories" : "sources";
        if (wireTab == "sources" && !setUp && !beatOpen)
            OpenBeat("");
        var tabs = new SelectorBar();
        foreach (var (key, label) in new[] { ("stories", "Stories"), ("sources", "Sources") })
            tabs.Items.Add(new SelectorBarItem { Text = label, Tag = key, IsSelected = wireTab == key });
        tabs.SelectionChanged += (s, _) =>
        {
            if (s.SelectedItem?.Tag is string key && key != wireTab)
            {
                wireTab = key;
                Draw();
            }
        };
        int following = feeds.Count(f => f.Kind != "doc");
        return Sheet(
            PageTitle(
                "Source wire",
                $"{following} source{(following == 1 ? "" : "s")} you follow · {ResearchSources.Length} research sources built in",
                Act("Settings", () => _ = WireSettings()),
                Job("Refresh wire", Refresh, true, "")
            ),
            tabs,
            wireTab == "sources" ? SourcesTab(feeds) : StoriesTab()
        );
    }

    UIElement SourcesTab(List<Feed> feeds)
    {
        var page = Column(18, AddCard(feeds));
        if (beatOpen)
            page.Children.Add(BeatCard());
        page.Children.Add(YourSources(feeds));
        page.Children.Add(ResearchShelf());
        return page;
    }

    // ---- The add box (5.2, 5.3) ------------------------------------------------------

    UIElement AddCard(List<Feed> feeds)
    {
        var box = new TextBox
        {
            PlaceholderText = "Paste a site, feed, article, PDF or a name",
            Text = addText,
            AcceptsReturn = true,
            TextWrapping = TextWrapping.Wrap,
            MaxHeight = 120,
            FontSize = 15,
            Padding = new Thickness(12, 9, 12, 9),
        };
        AutomationProperties.SetName(box, "Add a source");
        box.TextChanged += (_, _) => addText = box.Text;
        // Enter looks it up; a pasted feed list keeps its line breaks.
        box.PreviewKeyDown += (_, e) =>
        {
            if (e.Key == Windows.System.VirtualKey.Enter && !Shift())
            {
                e.Handled = true;
                Look();
            }
            else if (e.Key == Windows.System.VirtualKey.Escape && lookup != null)
            {
                e.Handled = true;
                CloseLookup();
            }
        };
        var file = IconButton("", "Choose a feed list (.opml) or a PDF", () => _ = ChooseSourceFile());
        var look = Act("Look it up", Look, true);
        var top = new Grid { ColumnSpacing = 8 };
        top.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
        top.ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        top.ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        top.Children.Add(box);
        Grid.SetColumn(file, 1);
        Grid.SetColumn(look, 2);
        file.VerticalAlignment = look.VerticalAlignment = VerticalAlignment.Top;
        file.Margin = look.Margin = new Thickness(0, 2, 0, 0);
        top.Children.Add(file);
        top.Children.Add(look);

        var mix = Newsroom.Sources.Mix(feeds);
        var thin = Newsroom.Sources.Thin(mix);
        var fill = Link(
            thin.Length > 0 ? $"Fill a gap: {Newsroom.Sources.Legend(thin, 0)[2..]}" : "Fill a gap",
            () =>
            {
                OpenBeat(thin);
                Draw();
            }
        );
        ToolTipService.SetToolTip(fill, "Propose sources for your beat again, for the thinnest part of the mix");
        var bar = MixBar(mix, 220);
        var mixRow = new Grid { ColumnSpacing = 14 };
        mixRow.ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        mixRow.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
        mixRow.ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        var legend = Legend(mix);
        Grid.SetColumn(legend, 1);
        Grid.SetColumn(fill, 2);
        bar.VerticalAlignment = legend.VerticalAlignment = fill.VerticalAlignment = VerticalAlignment.Center;
        mixRow.Children.Add(bar);
        mixRow.Children.Add(legend);
        mixRow.Children.Add(fill);

        lookupHost = new Border();
        PaintLookup();
        return Card(Column(12, top, mixRow, lookupHost), 16);
    }

    static bool Shift() =>
        Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(Windows.System.VirtualKey.Shift)
            .HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);

    static HyperlinkButton Link(string text, Action click)
    {
        var b = new HyperlinkButton
        {
            Content = text,
            Foreground = Red,
            Padding = new Thickness(4, 2, 4, 2),
            FontSize = 13.5,
        };
        b.Click += (_, _) => click();
        return b;
    }

    /// <summary>A bar split by the parts of the mix, each in its colour (2.10).</summary>
    static Border MixBar(IReadOnlyList<(string Part, int Count)> mix, double width)
    {
        var g = new Grid { Height = 8 };
        int total = mix.Sum(m => m.Count);
        foreach (var (part, n) in mix)
        {
            if (n == 0)
                continue;
            g.ColumnDefinitions.Add(new() { Width = new GridLength(n, GridUnitType.Star) });
            var piece = new Border { Background = PartColor(part) };
            ToolTipService.SetToolTip(piece, Newsroom.Sources.Legend(part, n));
            Grid.SetColumn(piece, g.ColumnDefinitions.Count - 1);
            g.Children.Add(piece);
        }
        if (total == 0)
            g.Children.Add(new Border { Background = Edge });
        return new Border
        {
            Child = g,
            Width = width,
            CornerRadius = new CornerRadius(4),
            Background = Edge,
        };
    }

    static FrameworkElement Legend(IReadOnlyList<(string Part, int Count)> mix, bool zeros = false)
    {
        var w = Flow(12);
        foreach (var (part, n) in mix)
            if (n > 0 || zeros)
                w.Children.Add(
                    Row(
                        5,
                        new Border
                        {
                            Width = 8,
                            Height = 8,
                            CornerRadius = new CornerRadius(1),
                            Background = PartColor(part),
                        },
                        Text(Newsroom.Sources.Legend(part, n), 12.5, n == 0 ? Muted : Soft)
                    )
                );
        return w;
    }

    void Look()
    {
        var text = addText.Trim();
        if (text.Length == 0)
            return;
        Paste paste;
        try
        {
            paste = Newsroom.Sources.Classify(text);
        }
        catch (ArgumentException e)
        {
            Report(e.Message);
            return;
        }
        lookupStop?.Cancel();
        var stop = lookupStop = new CancellationTokenSource();
        var l = lookup = new Newsroom.Sources.Lookup();
        l.Header = paste.Kind == PasteKind.Name ? $"Looking up “{paste.Values[0]}”…" : "Looking it up…";
        l.Changed = () => lookupDirty = true;
        PaintLookup();
        StartPainting();
        _ = Resolve(l, text, stop);
    }

    async Task Resolve(Newsroom.Sources.Lookup l, string text, CancellationTokenSource stop)
    {
        try
        {
            await Newsroom.Sources.Resolve(desk, text, l, BeatLanguagesOrSystem(), stop.Token);
        }
        catch (OperationCanceledException) when (stop.IsCancellationRequested) { }
        catch (Exception e)
        {
            l.Header = e is InvalidDataException or ArgumentException ? e.Message : "That lookup stopped: " + e.Message;
            l.Done = true;
            l.Say("");
        }
        lookupDirty = true;
    }

    void CloseLookup()
    {
        lookupStop?.Cancel();
        lookup = null;
        PaintLookup();
    }

    void StartPainting()
    {
        if (paintTimer == null)
        {
            paintTimer = DispatcherQueue.CreateTimer();
            paintTimer.Interval = TimeSpan.FromMilliseconds(150);
            paintTimer.Tick += (_, _) =>
            {
                if (lookupDirty)
                {
                    lookupDirty = false;
                    PaintLookup();
                }
                if (proposalDirty)
                {
                    proposalDirty = false;
                    PaintProposal();
                }
                bool busy = lookup is { Done: false } || proposal is { Done: false } || beatPaste is { Done: false };
                if (!busy && !lookupDirty && !proposalDirty)
                    paintTimer!.Stop();
            };
        }
        paintTimer.Start();
    }

    void PaintLookup()
    {
        if (lookupHost == null)
            return;
        if (lookup is not { } l)
        {
            lookupHost.Child = null;
            return;
        }
        List<Candidate> rows;
        lock (l.Rows)
            rows = [.. l.Rows];
        var list = Column(0);
        foreach (var c in rows)
            list.Children.Add(CandidateRow(c, () => PaintLookup()));
        if (rows.Count == 0 && !l.Done)
            list.Children.Add(Text("Nothing found yet.", 13, Muted));
        if (rows.Count == 0 && l.Done)
            list.Children.Add(Text("Nothing to follow here. Try the site's address, or a name.", 13, Muted));
        int on = rows.Count(r => r.Checked && r.State == "proposed");
        int left = rows.Count(r => r.State == "left");
        var follow = Act(
            on == 1 ? "Follow with 1 source" : $"Follow with {on} sources",
            () => _ = Work(ct => FollowRows(rows, () => CloseLookup(), ct)),
            true
        );
        if (rows.Any(r => r.Checked && r.Kind == "story") && on == rows.Count(r => r.Checked && r.Kind == "story"))
            AutomationProperties.SetName(follow, "Add the story");
        follow.IsEnabled = on > 0;
        var help = rows.Count > 6 ? $"{rows.Count} found, {left} left out." : "Track records start from the first refresh.";
        var foot = Split(Text(help, 12.5, Muted), Row(8, Act("Close", CloseLookup), follow));
        foot.Margin = new Thickness(0, 10, 0, 0);
        lookupHost.Child = Column(
            0,
            Divider(),
            Header(l),
            list,
            foot
        );
    }

    static Border Divider() => new() { Height = 1, Background = Edge, Margin = new Thickness(0, 2, 0, 10) };

    static Grid Header(Newsroom.Sources.Lookup l)
    {
        var head = Text(l.Header, 14);
        head.FontWeight = FontWeights.SemiBold;
        UIElement right = l.Done
            ? Text(l.Progress, 12, Muted)
            : Row(8, new ProgressRing { Width = 18, Height = 18, MinWidth = 18, MinHeight = 18, IsActive = true }, Text(l.Progress, 12, Muted));
        var g = Split(head, right);
        g.Margin = new Thickness(0, 0, 0, 6);
        return g;
    }

    /// <summary>One proposed row (5.5): checkbox, name · detail, metric, kind tag.</summary>
    UIElement CandidateRow(Candidate c, Action changed)
    {
        var g = new Grid
        {
            ColumnSpacing = 12,
            Padding = new Thickness(0, 7, 0, 7),
            BorderBrush = Edge,
            BorderThickness = new Thickness(0, 0, 0, 1),
            MinHeight = 38,
        };
        g.ColumnDefinitions.Add(new() { Width = new GridLength(28) });
        g.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
        g.ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        g.ColumnDefinitions.Add(new() { Width = new GridLength(70) });
        bool muted = c.State is "left" or "yours";
        UIElement lead;
        if (c.State == "proposed" && c.Kind != "place")
        {
            var box = new CheckBox { IsChecked = c.Checked, MinWidth = 0, Padding = new Thickness(0) };
            AutomationProperties.SetName(box, c.Name);
            box.Checked += (_, _) =>
            {
                c.Checked = true;
                changed();
            };
            box.Unchecked += (_, _) =>
            {
                c.Checked = false;
                changed();
            };
            lead = box;
        }
        else if (c.State == "yours")
            lead = Glyph("", 13, Green);
        else if (c.State == "checking")
            lead = new ProgressRing { Width = 18, Height = 18, MinWidth = 18, MinHeight = 18, IsActive = true };
        else if (c.State == "needs")
            lead = Glyph("", 13, Amber);
        else if (c.Kind == "place")
            lead = Glyph("", 14, Amber);
        else
            lead = new Border();
        if (lead is FrameworkElement fe)
        {
            fe.VerticalAlignment = VerticalAlignment.Center;
            fe.HorizontalAlignment = HorizontalAlignment.Left;
        }
        g.Children.Add(lead);

        var line = new TextBlock { TextWrapping = TextWrapping.NoWrap, TextTrimming = TextTrimming.CharacterEllipsis, VerticalAlignment = VerticalAlignment.Center };
        if (c.State == "left")
            line.Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = "Left out: ", Foreground = Muted, FontSize = 13.5 });
        line.Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = c.Name.Length > 0 ? c.Name : c.Url, Foreground = muted ? Muted : Ink, FontSize = 14 });
        var detail = c.Detail;
        if (c.Why.Length > 0 && !detail.Contains(c.Why) && c.Metric != c.Why && c.State == "proposed")
            detail = Newsroom.Sources.Join(detail, c.Why);
        if (detail.Length > 0)
            line.Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = " · " + detail, Foreground = Muted, FontSize = 12.5 });
        var tip = c.Url.Length > 0 ? c.Url : c.Name;
        if (c.Copy is { Considered: > 0 } copy && copy.Share > 0)
            tip += $"\n{Math.Round(copy.Share * 100)}% of its recent headlines repeat {copy.Of}";
        ToolTipService.SetToolTip(line, tip);
        Grid.SetColumn(line, 1);
        g.Children.Add(line);

        UIElement metric = c.Kind == "place" && c.Place is { } place
            ? Link("Build a wire", () =>
            {
                if (!beatPlaces.Any(p => p.Name == place.Name && p.Country == place.Country))
                    beatPlaces.Add(place);
                OpenBeat("");
                CloseLookup();
                Draw();
            })
            : c.State == "needs"
                ? Link("Settings", () => _ = WireSettings())
                : Text(c.Metric, 12.5, c.Tone switch { "good" => Green, "warn" => Amber, _ => Soft });
        if (metric is FrameworkElement m)
            m.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetColumn((FrameworkElement)metric, 2);
        g.Children.Add(metric);

        var (tag, tone) = KindTag(c.Kind);
        var chip = Chip(tag, tone);
        chip.HorizontalAlignment = HorizontalAlignment.Right;
        Grid.SetColumn(chip, 3);
        g.Children.Add(chip);
        if (muted)
            g.Opacity = .78;
        return g;
    }

    async Task FollowRows(List<Candidate> rows, Action after, CancellationToken ct)
    {
        var (ids, story) = Newsroom.Sources.Follow(desk, rows);
        after();
        Report(
            (ids.Count == 1 ? "Following 1 new source." : $"Following {ids.Count} new sources.")
                + (story ? " Added the story." : "")
        );
        Draw();
        if (ids.Count == 0)
            return;
        var n = await Newsroom.Sources.Backfill(desk, ids, Report, ct);
        Report(n == 1 ? "1 story from the last 30 days." : $"{n} stories from the last 30 days.");
        Draw();
    }

    async Task ChooseSourceFile()
    {
        var picker = new FileOpenPicker();
        foreach (var ext in new[] { ".opml", ".xml", ".pdf" })
            picker.FileTypeFilter.Add(ext);
        WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(this));
        if (await picker.PickSingleFileAsync() is not { } file)
            return;
        if (file.FileType.Equals(".pdf", StringComparison.OrdinalIgnoreCase))
        {
            // A document of the reporter's own goes in through the usual import path.
            await Work(async ct =>
            {
                var readers = WindowsReaders.For(models, hearing, () => desk.Setting("model"), () => desk.Setting("speech"));
                var results = await Task.Run(() => Imports.Bring(desk, [file.Path], false, readers, Report, ct), ct);
                Report(results.Any(r => r.Added) ? $"Kept {file.Name} as a primary document." : $"{file.Name} was already kept.");
            });
            return;
        }
        addText = await File.ReadAllTextAsync(file.Path);
        if (!addText.TrimStart().StartsWith('<'))
            addText = "";
        Draw();
        Look();
    }

    // ---- Your sources (5.6) ----------------------------------------------------------

    UIElement YourSources(List<Feed> feeds)
    {
        var shown = feeds.OrderBy(f => f.Enabled ? 0 : 1).ThenBy(f => Order(f)).ThenBy(f => f.Id).ToList();
        var tiles = Flow(10);
        foreach (var f in shown)
            tiles.Children.Add(SourceTile(f));
        if (shown.Count == 0)
            tiles.Children.Add(Text("You don't follow any sources yet. Paste one above, or let the wire propose them.", 13.5, Muted));
        return Column(
            12,
            SectionTitle($"Your sources · {feeds.Count}", Text("paused ones are dimmed", 12.5, Muted)),
            tiles
        );

        static int Order(Feed f) => Array.IndexOf(Newsroom.Sources.Parts, Newsroom.Sources.Part(f));
    }

    UIElement SourceTile(Feed f)
    {
        bool ok =
            f.Status == "Ready"
            || f.Status.StartsWith("Watching")
            || f.Status.Contains(" new")
            || f.Status.Contains("changed")
            || f.Status.Contains("nothing new");
        var dot = Dot(!f.Enabled ? Muted : ok ? Green : Red);
        var name = Text(Desk.SourceName(f), 14).Clamp(1);
        name.FontWeight = FontWeights.SemiBold;
        var status = f.Kind == "doc" ? "Kept as a document" : f.Status == "Ready" ? "Waiting for the first refresh" : f.Status;
        var meta = f.Meta;
        var scope = Newsroom.Sources.Part(f) switch
        {
            "national" => meta.GetValueOrDefault("scope", "") == "" ? "" : "national",
            var p => p,
        };
        var detail = Newsroom.Sources.Join(scope, meta.GetValueOrDefault("place", ""), meta.TryGetValue("language", out var lang) ? Newsroom.Sources.Language(lang) : "");
        if (detail.Length == 0 && meta.TryGetValue("why", out var why))
            detail = why;
        var (tag, tone) = KindTag(f.Kind);
        var body = Column(
            3,
            Row(7, dot, name),
            Text(status, 12, ok || !f.Enabled ? Muted : Red).Clamp(1),
            Split(Text(detail, 12, Soft).Clamp(1), Chip(tag, tone), 6)
        );
        var tile = Tile(body, Desk.SourceName(f), () => { });
        tile.Width = 236;
        tile.Padding = new Thickness(12, 10, 12, 10);
        tile.HorizontalAlignment = HorizontalAlignment.Left;
        if (!f.Enabled)
            tile.Opacity = .55;
        ToolTipService.SetToolTip(tile, f.Url);
        var menu = new MenuFlyout();
        var pause = new MenuFlyoutItem { Text = f.Enabled ? "Pause" : "Resume", Icon = new FontIcon { Glyph = f.Enabled ? "" : "" } };
        pause.Click += (_, _) =>
        {
            desk.FeedEnabled(f.Id, !f.Enabled);
            Draw();
        };
        var site = new MenuFlyoutItem { Text = "Open site", Icon = new FontIcon { Glyph = "" } };
        site.Click += (_, _) => Open(meta.GetValueOrDefault("site", f.Url));
        var remove = new MenuFlyoutItem { Text = "Remove", Icon = new FontIcon { Glyph = "" } };
        remove.Click += async (_, _) =>
        {
            if (await Confirm("Remove this source?", f.Url + "\n\nStories already collected are kept.", "Remove"))
            {
                desk.RemoveFeed(f.Id);
                Draw();
            }
        };
        if (f.Kind != "doc")
            menu.Items.Add(pause);
        menu.Items.Add(site);
        menu.Items.Add(new MenuFlyoutSeparator());
        menu.Items.Add(remove);
        tile.Flyout = menu;
        return tile;
    }

    // ---- Research sources ------------------------------------------------------------

    UIElement ResearchShelf()
    {
        var chips = Flow(8);
        foreach (var (name, host) in ResearchSources)
        {
            bool resting = Research.Resting(host);
            var chip = new Border
            {
                Padding = new Thickness(10, 5, 10, 6),
                CornerRadius = new CornerRadius(14),
                BorderBrush = Edge,
                BorderThickness = new Thickness(1),
                Background = Surface,
                Child = Row(6, Dot(resting ? Amber : Green, 6), Text(name, 13, Soft)),
            };
            ToolTipService.SetToolTip(
                chip,
                resting ? $"{host} asked to slow down; investigators try it again later." : $"Investigators read {host} when a case needs it."
            );
            chips.Children.Add(chip);
        }
        var key = desk.Setting("brave-key").Length > 0 ? "" : " Web search is steadier with a free Brave key (Settings).";
        return Column(
            12,
            SectionTitle($"Research sources · {ResearchSources.Length}", Text("built in, no account", 12.5, Muted)),
            chips,
            Text("Investigators use these on every case; the records your beat follows are in your sources above." + key, 12.5, Muted)
        );
    }

    // ---- Settings (the old side cards) -----------------------------------------------

    async Task WireSettings()
    {
        var automatic = new ToggleSwitch { Header = "Refresh every 30 minutes", IsOn = desk.Setting("automatic") == "yes" };
        var commission = new ToggleSwitch { Header = "Grade leads and commission up to one case a day", IsOn = desk.Setting("commission") == "yes" };
        automatic.Toggled += (_, _) =>
        {
            desk.Set("automatic", automatic.IsOn ? "yes" : "no");
            if (!automatic.IsOn)
                commission.IsOn = false;
        };
        commission.Toggled += (_, _) =>
        {
            desk.Set("commission", commission.IsOn ? "yes" : "no");
            if (commission.IsOn)
                automatic.IsOn = true;
        };
        var body = Column(
            20,
            Column(10, SectionTitle("While the app is open"), automatic, commission, TraySettings()),
            ResearchSettings(),
            LibrarySettings()
        );
        body.MinWidth = 520;
        var dialog = Dialog("Wire settings", body, "Done");
        dialog.CloseButtonText = "";
        dialog.Resources["ContentDialogMaxWidth"] = 760.0;
        await dialog.ShowAsync();
        Draw();
    }

    // ---- First run: a wire built for the beat (5.4) ---------------------------------

    void OpenBeat(string focus)
    {
        beatOpen = true;
        beatFocus = focus;
        if (!beatLoaded)
        {
            beatLoaded = true;
            LoadBeat();
        }
        Propose(0);
    }

    void LoadBeat()
    {
        beatTopics.Clear();
        beatTopics.AddRange(desk.Setting("beat-topics").Split(',', StringSplitOptions.RemoveEmptyEntries));
        if (beatTopics.Count == 0)
            beatTopics.AddRange(["local-government", "contracts"]);
        beatLanguages.Clear();
        beatLanguages.AddRange(desk.Setting("beat-languages").Split(',', StringSplitOptions.RemoveEmptyEntries));
        if (beatLanguages.Count == 0)
            beatLanguages.AddRange(SystemLanguages().Take(2));
        if (beatPlaces.Count == 0)
        {
            try
            {
                foreach (var p in System.Text.Json.JsonSerializer.Deserialize<List<Area>>(desk.Setting("beat-places", "[]")) ?? [])
                    beatPlaces.Add(p);
            }
            catch (System.Text.Json.JsonException) { }
        }
        if (beatPlaces.Count == 0 && Atlas.Home(SystemRegion()) is { } home)
            beatPlaces.Add(home);
    }

    static string SystemRegion()
    {
        try
        {
            return new Windows.Globalization.GeographicRegion().CodeTwoLetter;
        }
        catch (Exception)
        {
            return System.Globalization.RegionInfo.CurrentRegion.TwoLetterISORegionName;
        }
    }

    static List<string> SystemLanguages()
    {
        var found = new List<string>();
        try
        {
            foreach (var tag in Windows.System.UserProfile.GlobalizationPreferences.Languages)
                if (tag.Length >= 2 && !found.Contains(tag[..2].ToLowerInvariant()))
                    found.Add(tag[..2].ToLowerInvariant());
        }
        catch (Exception) { }
        if (found.Count == 0)
            found.Add(System.Globalization.CultureInfo.CurrentUICulture.TwoLetterISOLanguageName);
        return found;
    }

    List<string> BeatLanguagesOrSystem()
    {
        if (!beatLoaded)
        {
            var saved = desk.Setting("beat-languages").Split(',', StringSplitOptions.RemoveEmptyEntries).ToList();
            return saved.Count > 0 ? saved : SystemLanguages().Take(2).ToList();
        }
        return [.. beatLanguages];
    }

    /// <summary>Re-runs the proposal after the answers have been still for a moment.</summary>
    void Propose(int delayMs = 600)
    {
        proposalDelay ??= DispatcherQueue.CreateTimer();
        proposalDelay.Stop();
        proposalDelay.Interval = TimeSpan.FromMilliseconds(Math.Max(1, delayMs));
        proposalDelay.IsRepeating = false;
        proposalDelay.Tick -= RunProposal;
        proposalDelay.Tick += RunProposal;
        proposalDelay.Start();
    }

    void RunProposal(DispatcherQueueTimer t, object o)
    {
        t.Stop();
        proposalStop?.Cancel();
        var stop = proposalStop = new CancellationTokenSource();
        var p = proposal = new Newsroom.Sources.Lookup();
        p.Changed = () => proposalDirty = true;
        var beat = new Newsroom.Sources.Beat(
            [.. beatPlaces],
            Atlas.Topics.Where(x => beatTopics.Contains(x.Key)).ToList(),
            [.. beatLanguages]
        );
        PaintProposal();
        StartPainting();
        _ = Proposing(p, beat, stop);
    }

    async Task Proposing(Newsroom.Sources.Lookup p, Newsroom.Sources.Beat beat, CancellationTokenSource stop)
    {
        try
        {
            if (beat.Places.Count == 0)
            {
                p.Done = true;
                p.Say("Add a place to see what covers it.");
                return;
            }
            await Newsroom.Sources.Propose(desk, beat, p, proposalKnown, stop.Token);
        }
        catch (OperationCanceledException) when (stop.IsCancellationRequested) { }
        catch (Exception e)
        {
            p.Done = true;
            p.Say("The proposal stopped: " + e.Message);
        }
        proposalDirty = true;
    }

    UIElement BeatCard()
    {
        proposalHost = new Border();
        PaintProposal();
        var g = new Grid { ColumnSpacing = 20 };
        g.ColumnDefinitions.Add(new() { Width = new GridLength(380) });
        g.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
        var questions = Card(Questions(), 20);
        var answer = Card(proposalHost, 20);
        Grid.SetColumn(answer, 1);
        g.Children.Add(questions);
        g.Children.Add(answer);
        // Side by side when there is room; stacked when there is not.
        g.SizeChanged += (_, e) =>
        {
            bool narrow = e.NewSize.Width < 900;
            g.ColumnDefinitions[0].Width = narrow ? new GridLength(1, GridUnitType.Star) : new GridLength(380);
            g.ColumnDefinitions[1].Width = narrow ? new GridLength(0) : new GridLength(1, GridUnitType.Star);
            g.RowDefinitions.Clear();
            if (narrow)
            {
                g.RowDefinitions.Add(new() { Height = GridLength.Auto });
                g.RowDefinitions.Add(new() { Height = GridLength.Auto });
                g.RowSpacing = 16;
            }
            Grid.SetColumn(answer, narrow ? 0 : 1);
            Grid.SetRow(answer, narrow ? 1 : 0);
        };
        return g;
    }

    UIElement Questions()
    {
        var col = Column(10, Head("What do you cover?", 21));

        // Topics
        col.Children.Add(Label("Topics", Muted, 11));
        var topics = Flow(8);
        foreach (var t in Atlas.Topics)
        {
            var key = t.Key;
            topics.Children.Add(
                Toggle(t.Label, beatTopics.Contains(key), on =>
                {
                    if (on)
                        beatTopics.Add(key);
                    else
                        beatTopics.Remove(key);
                    Propose();
                })
            );
        }
        col.Children.Add(topics);

        // Places
        col.Children.Add(Spaced(Label("Places", Muted, 11)));
        var places = Flow(8);
        void FillPlaces()
        {
            places.Children.Clear();
            foreach (var p in beatPlaces.ToList())
            {
                var chip = Toggle(Atlas.Show(p) + "  ✕", true, _ =>
                {
                    beatPlaces.Remove(p);
                    FillPlaces();
                    Propose();
                });
                AutomationProperties.SetName(chip, "Remove " + Atlas.Show(p));
                places.Children.Add(chip);
            }
        }
        FillPlaces();
        var find = new AutoSuggestBox
        {
            PlaceholderText = "Add a town, region or country",
            QueryIcon = new SymbolIcon(Symbol.Add),
        };
        AutomationProperties.SetName(find, "Add a place");
        List<Area> found = [];
        find.TextChanged += (s, e) =>
        {
            if (e.Reason != AutoSuggestionBoxTextChangeReason.UserInput)
                return;
            found = Atlas.FindPlaces(s.Text);
            s.ItemsSource = found.Select(p => p.IsCountry ? $"{p.Name} · whole country" : $"{Atlas.Show(p)} · {p.Outlets} outlet{(p.Outlets == 1 ? "" : "s")}").ToList();
        };
        void AddPlace(Area p)
        {
            if (!beatPlaces.Any(x => x.Name == p.Name && x.Country == p.Country))
                beatPlaces.Add(p);
            find.Text = "";
            find.ItemsSource = null;
            FillPlaces();
            Propose();
        }
        find.SuggestionChosen += (s, e) =>
        {
            var i = ((List<string>)s.ItemsSource).IndexOf((string)e.SelectedItem);
            if (i >= 0 && i < found.Count)
                AddPlace(found[i]);
        };
        find.QuerySubmitted += (s, e) =>
        {
            if (e.ChosenSuggestion == null && Atlas.FindPlaces(s.Text).FirstOrDefault() is { } first)
                AddPlace(first);
        };
        col.Children.Add(places);
        col.Children.Add(find);
        var region = Atlas.Home(SystemRegion());
        if (region != null && beatPlaces.Count == 1 && beatPlaces[0] == region)
            col.Children.Add(Text($"Guessed from this PC's region. Add your town for local outlets and its own pages.", 12, Muted));

        // Languages
        col.Children.Add(Spaced(Label("Languages", Muted, 11)));
        var languages = Flow(8);
        foreach (var code in SystemLanguages().Concat(["en", "es", "fr", "de", "pt", "ar", "zh"]).Distinct())
        {
            var c = code;
            languages.Children.Add(
                Toggle(Newsroom.Sources.Language(c), beatLanguages.Contains(c), on =>
                {
                    if (on)
                        beatLanguages.Add(c);
                    else
                        beatLanguages.Remove(c);
                    Propose();
                })
            );
        }
        col.Children.Add(languages);

        // Or start from something you have
        col.Children.Add(Spaced(Label("Or start from something you have", Muted, 11)));
        var paste = new TextBox { PlaceholderText = "Paste a site you trust, a story or a PDF", TextWrapping = TextWrapping.Wrap };
        AutomationProperties.SetName(paste, "Start from a site you trust");
        paste.KeyDown += (_, e) =>
        {
            if (e.Key == Windows.System.VirtualKey.Enter && paste.Text.Trim().Length > 0)
            {
                e.Handled = true;
                StartFrom(paste.Text.Trim());
            }
        };
        col.Children.Add(paste);
        col.Children.Add(Text("What it is, the site it comes from and its neighbours join the list on the right.", 12, Muted));
        col.Children.Add(Spaced(Text("Places, topics and languages stay on this PC to choose outlets from the atlas. Checking a source asks that source directly; looking up your places asks Wikidata, and searches ask GDELT.", 12, Muted)));
        return col;
    }

    static FrameworkElement Spaced(FrameworkElement e)
    {
        e.Margin = new Thickness(0, 8, 0, 0);
        return e;
    }

    /// <summary>A chip that turns on and off, red-ringed when on.</summary>
    static Microsoft.UI.Xaml.Controls.Primitives.ToggleButton Toggle(string text, bool on, Action<bool> changed)
    {
        var b = new Microsoft.UI.Xaml.Controls.Primitives.ToggleButton
        {
            Content = text,
            IsChecked = on,
            CornerRadius = new CornerRadius(16),
            Padding = new Thickness(12, 5, 12, 6),
            FontSize = 13.5,
        };
        void Paint()
        {
            bool now = b.IsChecked == true;
            foreach (var state in new[] { "", "PointerOver", "Pressed" })
            {
                b.Resources["ToggleButtonBackgroundChecked" + state] = Hex(0xC8302A, 40);
                b.Resources["ToggleButtonBorderBrushChecked" + state] = Red;
                b.Resources["ToggleButtonForegroundChecked" + state] = Ink;
                b.Resources["ToggleButtonBackground" + state] = state == "PointerOver" ? Raised : Surface;
                b.Resources["ToggleButtonBorderBrush" + state] = Edge;
                b.Resources["ToggleButtonForeground" + state] = Soft;
            }
            _ = now;
        }
        Paint();
        b.Click += (_, _) => changed(b.IsChecked == true);
        return b;
    }

    void StartFrom(string text)
    {
        beatPasteStop?.Cancel();
        var stop = beatPasteStop = new CancellationTokenSource();
        var l = beatPaste = new Newsroom.Sources.Lookup();
        l.Changed = () => proposalDirty = true;
        StartPainting();
        _ = Pasted(l, text, stop);
    }

    async Task Pasted(Newsroom.Sources.Lookup l, string text, CancellationTokenSource stop)
    {
        try
        {
            await Newsroom.Sources.Resolve(desk, text, l, [.. beatLanguages], stop.Token);
        }
        catch (OperationCanceledException) when (stop.IsCancellationRequested) { }
        catch (Exception e)
        {
            l.Header = "That lookup stopped: " + e.Message;
            l.Done = true;
        }
        // A place it found joins the beat.
        lock (l.Rows)
            foreach (var c in l.Rows.Where(r => r.Kind == "place" && r.Place != null))
                if (!beatPlaces.Any(p => p.Name == c.Place!.Name))
                {
                    beatPlaces.Add(c.Place!);
                    Propose();
                }
        proposalDirty = true;
    }

    /// <summary>Every row the proposal and the pasted start have, without places, once each.</summary>
    List<Candidate> ProposalRows()
    {
        var rows = new List<Candidate>();
        foreach (var l in new[] { beatPaste, proposal })
            if (l != null)
                lock (l.Rows)
                    rows.AddRange(l.Rows.Where(r => r.Kind != "place"));
        return rows.DistinctBy(r => r.Url.Length > 0 ? r.Url : r.Name).ToList();
    }

    void PaintProposal()
    {
        if (proposalHost == null || !beatOpen)
            return;
        var rows = ProposalRows();
        var on = rows.Where(r => r.Checked && r.State == "proposed").ToList();
        var mix = Newsroom.Sources.Mix(rows);
        var p = proposal;
        bool working = p is { Done: false } || beatPaste is { Done: false };
        var title = Head($"Proposed: {on.Count} source{(on.Count == 1 ? "" : "s")}", 21);
        UIElement progress = working
            ? Row(8, new ProgressRing { Width = 18, Height = 18, MinWidth = 18, MinHeight = 18, IsActive = true }, Text(p?.Progress ?? "", 12, Muted))
            : Text(p?.Progress.Length > 0 ? $"from the source atlas · {p.Progress}" : "", 12, Muted);
        var col = Column(10, Split(title, progress));
        col.Children.Add(Widen(MixBar(mix, double.NaN)));
        col.Children.Add(Legend(mix));

        var groups = new (string Title, Func<Candidate, bool> Holds)[]
        {
            ("Outlets", r => r.State != "left" && r.Kind == "feed" && r.Meta.GetValueOrDefault("scope", "") is "local" or "regional" or "national" or "wire" or ""),
            ("Records and searches", r => r.State != "left" && r.Kind is "records" or "search"),
            ("Pages to watch", r => r.State != "left" && r.Kind == "watch"),
            ("Also from what you pasted", r => r.State != "left" && r.Kind is "story" or "doc"),
            ("Left out", r => r.State == "left"),
        };
        var focus = beatFocus;
        var placed = new HashSet<Candidate>();
        var list = Column(0);
        foreach (var (name, holds) in groups)
        {
            var members = rows.Where(r => !placed.Contains(r) && holds(r)).OrderBy(r => FocusRank(r, focus)).ThenBy(r => r.Order).ToList();
            if (members.Count == 0)
                continue;
            placed.UnionWith(members);
            var head = Label($"{name} · {members.Count(m => m.Checked && m.State == "proposed")} of {members.Count}", Muted, 11);
            if (name == "Left out")
                head.Text = $"LEFT OUT · {members.Count}";
            head.Margin = new Thickness(0, 12, 0, 4);
            list.Children.Add(head);
            foreach (var r in members)
                list.Children.Add(CandidateRow(r, () => PaintProposal()));
        }
        if (rows.Count == 0)
            list.Children.Add(
                Text(
                    working ? "Finding outlets near your places and the records that fit your topics…" : p?.Progress ?? "",
                    13.5,
                    Muted
                )
            );
        col.Children.Add(list);

        var start = Act(
            on.Count == 1 ? "Start with this one" : $"Start with these {on.Count}",
            () => _ = Work(ct => StartWire(on, ct)),
            true
        );
        start.IsEnabled = on.Count > 0;
        var later = Act("Not now", () =>
        {
            CloseBeat();
            Draw();
        });
        var help = Text(
            "Each one was checked live: it answers, it published this month, and it isn't a copy of another pick. History from the last 30 days comes in after Start.",
            12.5,
            Muted
        );
        var foot = Split(help, Row(8, later, start), 16);
        foot.Margin = new Thickness(0, 14, 0, 0);
        col.Children.Add(foot);
        proposalHost.Child = col;
    }

    static FrameworkElement Widen(FrameworkElement e)
    {
        e.HorizontalAlignment = HorizontalAlignment.Stretch;
        return e;
    }

    static int FocusRank(Candidate r, string focus) =>
        focus.Length == 0 ? 0
        : Newsroom.Sources.Mix([r]).FirstOrDefault(m => m.Count > 0).Part == focus ? 0
        : 1;

    void CloseBeat()
    {
        beatOpen = false;
        proposalStop?.Cancel();
        beatPasteStop?.Cancel();
        proposalDelay?.Stop();
        desk.Set("sources-setup", "done");
    }

    async Task StartWire(List<Candidate> rows, CancellationToken ct)
    {
        desk.Set("beat-topics", string.Join(",", Atlas.Topics.Where(t => beatTopics.Contains(t.Key)).Select(t => t.Key)));
        desk.Set("beat-languages", string.Join(",", beatLanguages));
        desk.Set("beat-places", System.Text.Json.JsonSerializer.Serialize(beatPlaces.Select(p => new { p.Name, p.Country, p.Lat, p.Lon })));
        CloseBeat();
        await FollowRows(rows, () => { }, ct);
    }
}
