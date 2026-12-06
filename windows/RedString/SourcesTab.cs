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
    // The wire is English-only for now (sources.md §1.4, §6).
    static readonly List<string> English = ["en"];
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
        EnsureScores();
        var board = ScoresNow(feeds);
        var tabs = new SelectorBar();
        int look = board.ToLookAt;
        foreach (var (key, label) in new[] { ("stories", "Stories"), ("sources", look > 0 ? $"Sources · {look} to look at" : "Sources") })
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
        string subtitle = $"{following} source{(following == 1 ? "" : "s")} you follow · {Scores.ResearchSources.Length} research sources built in";
        if (wireTab == "stories")
        {
            int sources = feeds.Count(f => f.Enabled && f.Kind != "doc");
            subtitle = Scores.Date(board.LastOk) is { } ok
                ? $"{board.Today} stor{(board.Today == 1 ? "y" : "ies")} today from {sources} source{(sources == 1 ? "" : "s")} · checked {Newsroom.Sources.Ago(ok, DateTime.UtcNow)}"
                : $"{following} source{(following == 1 ? "" : "s")} you follow · not checked yet";
        }
        return Sheet(
            PageTitle(
                "Source wire",
                subtitle,
                Act("Settings", () => _ = WireSettings()),
                Job("Refresh wire", Refresh, true, "\uE72C")
            ),
            tabs,
            wireTab == "sources" ? SourcesTab(feeds, board) : StoriesTab(feeds, board)
        );
    }

    UIElement SourcesTab(List<Feed> feeds, ScoreBoard board)
    {
        var page = Column(18, TopRow(feeds, board));
        if (beatOpen)
            page.Children.Add(BeatCard());
        if (CitedGroup() is { } cited)
            page.Children.Add(cited);
        if (CaseGroup() is { } leaned)
            page.Children.Add(leaned);
        page.Children.Add(YourSources(feeds, board));
        page.Children.Add(ResearchSection(board));
        return page;
    }

    /// <summary>The add box with the first two alerts beside it (scores.md 3.2); stacked when narrow.</summary>
    UIElement TopRow(List<Feed> feeds, ScoreBoard board)
    {
        var add = (FrameworkElement)AddCard(feeds);
        var cards = board.Alerts.Take(2).Select(a => AlertCard(a)).ToArray();
        if (cards.Length == 0)
            return add;
        var side = Row(16, cards);
        foreach (var c in cards)
            c.VerticalAlignment = VerticalAlignment.Stretch;
        var g = new Grid { ColumnSpacing = 16, RowSpacing = 16 };
        g.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
        g.ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        g.RowDefinitions.Add(new() { Height = GridLength.Auto });
        g.RowDefinitions.Add(new() { Height = GridLength.Auto });
        add.VerticalAlignment = VerticalAlignment.Stretch;
        Grid.SetColumn(side, 1);
        g.Children.Add(add);
        g.Children.Add(side);
        g.SizeChanged += (_, e) =>
        {
            bool narrow = e.NewSize.Width < 900;
            Grid.SetColumn(side, narrow ? 0 : 1);
            Grid.SetRow(side, narrow ? 1 : 0);
        };
        return g;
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
        // The beat is always one click away, not only on first run (ui.md).
        var beat = Link(
            "Your beat",
            () =>
            {
                OpenBeat("");
                Draw();
            }
        );
        ToolTipService.SetToolTip(beat, "The topics and places you cover, and sources proposed for them");
        var bar = MixBar(mix, 220);
        var mixRow = new Grid { ColumnSpacing = 14 };
        mixRow.ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        mixRow.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
        mixRow.ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        var legend = Legend(mix);
        Grid.SetColumn(legend, 1);
        var links = Row(16, beat, fill);
        Grid.SetColumn(links, 2);
        bar.VerticalAlignment = legend.VerticalAlignment = links.VerticalAlignment = VerticalAlignment.Center;
        mixRow.Children.Add(bar);
        mixRow.Children.Add(legend);
        mixRow.Children.Add(links);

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
            await Newsroom.Sources.Resolve(desk, text, l, English, stop.Token);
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
        if (ids.Count > 0)
            Did("source");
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
        RescoreAndDraw();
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

    // ---- Your sources (5.6, scores.md 4.1) ---------------------------------------------

    UIElement YourSources(List<Feed> feeds, ScoreBoard board)
    {
        var flagged = board.Alerts.Where(a => a.Kind is "changed" or "copies").Select(a => a.Feed).ToHashSet();
        var shown = feeds
            .OrderBy(f => !f.Enabled ? 2 : f.Fails >= 3 ? 0 : 1)
            .ThenByDescending(f => Scores.Rank(board.Of(f.Id)))
            .ThenBy(f => Desk.SourceName(f), StringComparer.OrdinalIgnoreCase)
            .ToList();
        var tiles = Flow(10);
        foreach (var f in sourcesAll ? shown : shown.Take(9))
            tiles.Children.Add(SourceTile(f, board.Of(f.Id), flagged.Contains(f.Id)));
        if (!sourcesAll && shown.Count > 9)
            tiles.Children.Add(
                MoreTile($"+ {shown.Count - 9} more", () =>
                {
                    sourcesAll = true;
                    Draw();
                })
            );
        if (shown.Count == 0)
            tiles.Children.Add(Text("You don't follow any sources yet. Paste one above, or let the wire propose them.", 13.5, Muted));
        var title = SectionTitle($"Feeds and watches · {feeds.Count}", Text("Sorted by track record", 12.5, Muted));
        return Column(12, title, tiles);
    }

    /// <summary>A dashed tile that opens the rest of a list.</summary>
    static FrameworkElement MoreTile(string text, Action click)
    {
        var b = Tile(Text(text, 13, Soft), text, click, Clear, Raised, Clear);
        b.HorizontalContentAlignment = HorizontalAlignment.Center;
        b.VerticalContentAlignment = VerticalAlignment.Center;
        var g = new Grid { Width = 236, MinHeight = 84 };
        g.Children.Add(
            new Microsoft.UI.Xaml.Shapes.Rectangle
            {
                Stroke = Hex(0x5C5040),
                StrokeThickness = 1,
                StrokeDashArray = [4, 3],
                RadiusX = 6,
                RadiusY = 6,
            }
        );
        b.VerticalAlignment = VerticalAlignment.Stretch;
        g.Children.Add(b);
        return g;
    }

    static readonly SolidColorBrush AmberEdge = Hex(0x5A4A2A),
        RedEdge = Hex(0x5A2A24);

    /// <summary>
    /// One followed source (scores.md 4.1): status dot and name; what it did lately; its track
    /// record; the kind tag. A click opens its history; the menu pauses, opens or removes it.
    /// </summary>
    UIElement SourceTile(Feed f, Record? r, bool flagged)
    {
        bool failing = f.Fails >= 3,
            moved = f.Enabled && f.Moved.Length > 0;
        bool amber = flagged || (f.Fails >= 1 && f.Fails < 3);
        var dot = Dot(failing ? Red : amber ? Amber : !f.Enabled ? Muted : Green, 7);
        var name = Text(Desk.SourceName(f), 13.5).Clamp(1);
        name.FontWeight = FontWeights.SemiBold;
        string line1;
        Brush tone1 = Muted;
        if (f.Kind == "doc")
            line1 = "Kept as a document";
        else if (!f.Enabled)
            line1 = "Paused";
        else if (moved)
        {
            line1 = "Moved to " + Scores.Where(f.Url, f.Moved);
            tone1 = Red;
        }
        else if (failing)
        {
            line1 = f.Status;
            tone1 = Red;
        }
        else if (f.Kind == "watch")
            line1 = f.Status == "Ready" ? "Waiting for the first refresh" : f.Status;
        else
            line1 = $"{r?.Today ?? 0} new" + (r is { First: > 0 } ? $" · first on {r.First} stor{(r.First == 1 ? "y" : "ies")}" : "");
        if (amber && tone1 == Muted && f.Enabled && r is { Before.Count: > 0 })
        {
            line1 = $"Own reporting {Math.Round(r.Before.Share * 100)}% → {Math.Round(r.Recent.Share * 100)}%";
            tone1 = Amber;
        }
        UIElement line2;
        if (moved)
        {
            var follow = Link("Follow the move", () => FollowMove(f));
            follow.Padding = new Thickness(0);
            follow.FontSize = 12;
            line2 = follow;
        }
        else if (r is { First: >= 3 })
            line2 = Text($"Held up {r.Held} of {r.First}", 12, r.Held * 5 >= r.First * 4 ? Green : Soft).Clamp(1);
        else if (r is { Stories: >= 10 })
            line2 = Text($"{Math.Round(r.Own * 100, MidpointRounding.ToEven)}% own reporting", 12, Soft).Clamp(1);
        else
            line2 = Text("Track record starts with its first stories", 12, Muted).Clamp(1);
        var (tag, tone) = KindTag(f.Kind);
        var body = Column(
            3,
            Row(7, dot, name),
            Text(line1, 12, tone1).Clamp(1),
            Split(line2, Chip(tag, tone), 6)
        );
        var edge = failing ? RedEdge : amber && f.Enabled ? AmberEdge : null;
        var tile = Tile(body, Desk.SourceName(f), () => _ = History(f), null, null, edge);
        tile.Width = 236;
        tile.Padding = new Thickness(12, 10, 12, 10);
        tile.HorizontalAlignment = HorizontalAlignment.Left;
        if (!f.Enabled)
            tile.Opacity = .6;
        ToolTipService.SetToolTip(tile, f.Url);
        var meta = f.Meta;
        var menu = new MenuFlyout();
        var history = new MenuFlyoutItem { Text = "History", Icon = new FontIcon { Glyph = "\uE81C" } };
        history.Click += (_, _) => _ = History(f);
        var pause = new MenuFlyoutItem { Text = f.Enabled ? "Pause" : "Resume", Icon = new FontIcon { Glyph = f.Enabled ? "\uE769" : "\uE768" } };
        pause.Click += (_, _) =>
        {
            desk.FeedEnabled(f.Id, !f.Enabled);
            RescoreAndDraw();
        };
        var site = new MenuFlyoutItem { Text = "Open site", Icon = new FontIcon { Glyph = "\uE774" } };
        site.Click += (_, _) => Open(meta.GetValueOrDefault("site", f.Url));
        var remove = new MenuFlyoutItem { Text = "Remove", Icon = new FontIcon { Glyph = "\uE74D" } };
        remove.Click += async (_, _) =>
        {
            if (await Confirm("Remove this source?", f.Url + "\n\nStories already collected are kept.", "Remove"))
            {
                desk.RemoveFeed(f.Id);
                RescoreAndDraw();
            }
        };
        menu.Items.Add(history);
        if (f.Kind != "doc")
            menu.Items.Add(pause);
        menu.Items.Add(site);
        menu.Items.Add(new MenuFlyoutSeparator());
        menu.Items.Add(remove);
        tile.ContextFlyout = menu;
        return tile;
    }

    // ---- Research sources (scores.md 4.2) ------------------------------------------------

    UIElement ResearchSection(ScoreBoard board)
    {
        var all = board.Research;
        var tiles = Flow(10);
        foreach (var t in researchAll ? all : all.Take(5))
            tiles.Children.Add(ResearchTileView(t, board));
        var col = Column(
            12,
            SectionTitle($"Research sources · {Scores.ResearchSources.Length}, built in, no account", Text("Investigators use these on every case", 12.5, Muted)),
            tiles
        );
        if (!researchAll && all.Count > 5)
        {
            var rest = new TextBlock { TextWrapping = TextWrapping.Wrap, FontSize = 12.5, Foreground = Soft };
            rest.Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = $"+ {all.Count - 5} more working normally: {string.Join(", ", all.Skip(5).Select(t => t.Name))}  " });
            var show = new Microsoft.UI.Xaml.Documents.Hyperlink { Foreground = Red, UnderlineStyle = Microsoft.UI.Xaml.Documents.UnderlineStyle.None };
            show.Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = "Show all", FontWeight = FontWeights.SemiBold });
            show.Click += (_, _) =>
            {
                researchAll = true;
                Draw();
            };
            rest.Inlines.Add(show);
            col.Children.Add(rest);
        }
        return col;
    }

    static Brush DotTone(string dot) => dot switch { "red" => Red, "amber" => Amber, _ => Green };

    UIElement ResearchTileView(ResearchTile t, ScoreBoard board)
    {
        var name = Text(t.Name, 13.5).Clamp(1);
        name.FontWeight = FontWeights.SemiBold;
        UIElement line2;
        if (t.Line2.StartsWith("Add a"))
        {
            var key = Link(t.Line2, () => _ = WireSettings(true));
            key.Padding = new Thickness(0);
            key.FontSize = 12;
            line2 = key;
        }
        else
            line2 = Text(t.Line2, 12, t.Line2.StartsWith("In RSN") ? Soft : Muted).Clamp(1);
        var body = Column(
            3,
            Row(7, Dot(DotTone(t.Dot), 7), name),
            Text(t.Line1, 12, t.Dot switch { "red" => Red, "amber" => Amber, _ => Muted }).Clamp(1),
            Split(line2, Chip("Records", Blue), 6)
        );
        var tile = Tile(body, t.Name, () => _ = ResearchHistory(t, board), null, null, t.Dot switch { "red" => RedEdge, "amber" => AmberEdge, _ => null });
        tile.Width = 236;
        tile.Padding = new Thickness(12, 10, 12, 10);
        tile.HorizontalAlignment = HorizontalAlignment.Left;
        return tile;
    }

    // ---- Alerts (scores.md 3.2) ------------------------------------------------------------

    static Brush AlertTone(string kind) =>
        kind switch
        {
            "changed" or "copies" => Amber,
            "right" => Green,
            _ => Red,
        };

    FrameworkElement AlertCard(Alert a)
    {
        var head = Label(Scores.Heading(a.Kind), AlertTone(a.Kind), 10.5);
        var close = new Button
        {
            Content = new FontIcon { Glyph = "\uE711", FontSize = 10 },
            Padding = new Thickness(5),
            MinWidth = 0,
            MinHeight = 0,
            Background = Clear,
            BorderThickness = new Thickness(0),
            VerticalAlignment = VerticalAlignment.Top,
        };
        AutomationProperties.SetName(close, "Dismiss: " + a.Title);
        ToolTipService.SetToolTip(close, "Dismiss");
        close.Click += (_, _) => Dismiss(a);
        var title = Text(a.Title, 13.5).Clamp(3);
        var detail = Text(a.Detail, 12, Muted).Clamp(2);
        var act = Link(a.Action, () => AlertAction(a));
        act.Padding = new Thickness(0, 2, 0, 0);
        act.FontSize = 12.5;
        var card = Card(Column(4, Split(head, close, 6), title, detail, act), 12);
        card.Padding = new Thickness(14, 10, 8, 12);
        card.Width = 250;
        card.VerticalAlignment = VerticalAlignment.Stretch;
        return card;
    }

    void Dismiss(Alert a)
    {
        Scores.Dismiss(desk, a.Key);
        if (scores != null)
            scores.Alerts.RemoveAll(x => x.Key == a.Key);
        Draw();
    }

    void AlertAction(Alert a)
    {
        var feed = desk.Feeds().FirstOrDefault(f => f.Id == a.Feed);
        switch (a.Action)
        {
            case "Pause it" when feed != null:
                desk.FeedEnabled(feed.Id, false);
                Report($"Paused {Desk.SourceName(feed)}.");
                RescoreAndDraw();
                break;
            case "Follow the move" when feed != null:
                FollowMove(feed);
                break;
            case "Open as a lead":
                wireTab = "stories";
                wireQuery = a.Key.Split(':')[1];
                wireLimit = 30;
                Draw();
                break;
            case "See them" when feed != null:
                _ = History(feed);
                break;
        }
    }

    /// <summary>Follows a feed to its new address, then refreshes only that feed (scores.md 3.2).</summary>
    void FollowMove(Feed feed)
    {
        if (feed.Moved.Length == 0)
            return;
        Try(() => desk.MoveFeed(feed.Id, feed.Moved));
        RescoreAndDraw();
        _ = Work(async ct =>
        {
            try
            {
                var n = await Wire.Refresh(desk, Report, ct, [feed.Id]);
                Report($"{Desk.SourceName(feed)} answers at its new address · {n} new.");
            }
            finally
            {
                RescoreAndDraw();
            }
        });
    }

    /// <summary>The model is asked which topics the cases and the wire point to (sources.md 3.3b).</summary>
    async Task SuggestTopics(CancellationToken ct)
    {
        var fresh = await Newsroom.Topics.Ask(desk, models, Report, ct);
        Report(TopicsSuggested(fresh) is { Length: > 0 } said ? said : "No new topics to suggest.");
        if (section is WireSection)
            Draw();
    }

    /// <summary>The line that says which topics were just suggested, or empty when none.</summary>
    static string TopicsSuggested(List<Newsroom.Topics.Idea> fresh) =>
        fresh.Count == 0 ? ""
        : $"{fresh.Count} topic{(fresh.Count == 1 ? "" : "s")} suggested for your beat: {string.Join(", ", fresh.Select(i => i.Topic.Label))}.";

    // ---- Scores (scores.md 1.6) ------------------------------------------------------------

    ScoreBoard? scores;
    bool scoring,
        scoresAgain,
        sourcesAll,
        researchAll;

    /// <summary>
    /// The scores, rebuilt when missing, older than ten minutes, or asked for. The desk is read
    /// here, on the UI thread; the counting runs off it on what was read.
    /// </summary>
    void EnsureScores(bool force = false)
    {
        if (scoring)
        {
            scoresAgain |= force;
            return;
        }
        if (!force && scores != null && DateTime.UtcNow - scores.Built < TimeSpan.FromMinutes(10))
            return;
        var now = DateTime.UtcNow;
        Scores.Inputs input;
        try
        {
            input = Scores.Read(desk, now);
        }
        catch (Exception e)
        {
            Report("Track records could not be read: " + e.Message);
            return;
        }
        scoring = true;
        _ = Score(input, now, TimeZoneInfo.Local.GetUtcOffset(now));
    }

    async Task Score(Scores.Inputs input, DateTime now, TimeSpan offset)
    {
        try
        {
            scores = await Task.Run(() => Scores.Compute(input, now, offset));
        }
        catch (Exception e)
        {
            Report("Track records could not be worked out: " + e.Message);
        }
        finally
        {
            scoring = false;
        }
        if (closing)
            return;
        if (scoresAgain)
        {
            scoresAgain = false;
            EnsureScores(true);
            return;
        }
        if (section == WireSection)
            Draw();
    }

    void RescoreAndDraw()
    {
        EnsureScores(true);
        Draw();
    }

    /// <summary>The scores to draw with: the last ones built, or until then, the research tiles alone.</summary>
    ScoreBoard ScoresNow(List<Feed> feeds)
    {
        if (scores != null)
            return scores;
        var now = DateTime.UtcNow;
        var offset = TimeZoneInfo.Local.GetUtcOffset(now);
        return new ScoreBoard
        {
            Feeds = feeds,
            Research = Scores.Research(desk.Calls(now.AddDays(-30)), desk.RunCases(), now, offset),
            LastOk = feeds.Select(f => f.Ok).Where(o => o.Length > 0).DefaultIfEmpty("").Max() ?? "",
            Built = DateTime.MinValue,
            Offset = offset,
        };
    }

    // ---- A source's history (scores.md 4.3) ---------------------------------------------------

    static readonly Dictionary<string, Brush> BucketTone = new()
    {
        ["none"] = Hex(0x2E2620),
        ["little"] = Hex(0x4A332A),
        ["some"] = Hex(0x8A4036),
        ["most"] = Hex(0xB94A3F),
        ["nearly all"] = Hex(0xC8302A),
    };

    static UIElement MonthStrip(double[] months)
    {
        var g = new Grid { ColumnSpacing = 4, RowSpacing = 4 };
        g.RowDefinitions.Add(new() { Height = new GridLength(22) });
        g.RowDefinitions.Add(new() { Height = GridLength.Auto });
        var now = DateTime.UtcNow;
        for (int m = 0; m < 12; m++)
        {
            g.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
            var bucket = Scores.Bucket(m < months.Length ? months[m] : -1);
            var cell = new Border
            {
                CornerRadius = new CornerRadius(3),
                Background = BucketTone.GetValueOrDefault(bucket, Clear),
                BorderBrush = bucket == "empty" ? Edge : Clear,
                BorderThickness = new Thickness(bucket == "empty" ? 1 : 0),
            };
            var month = new DateTime(now.Year, now.Month, 1).AddMonths(m - 11).ToString("MMM", System.Globalization.CultureInfo.InvariantCulture);
            ToolTipService.SetToolTip(cell, bucket == "empty" ? $"{month}: no stories" : $"{month}: {Math.Round(months[m] * 100)}% own reporting ({bucket})");
            Grid.SetColumn(cell, m);
            g.Children.Add(cell);
            var label = Label(month, Muted, 9.5);
            Grid.SetColumn(label, m);
            Grid.SetRow(label, 1);
            g.Children.Add(label);
        }
        return g;
    }

    static UIElement StripLegend()
    {
        var w = Flow(12, Text("Share of its reports with own reporting:", 11.5, Muted));
        foreach (var (bucket, brush) in BucketTone)
            w.Children.Add(Row(5, new Border { Width = 14, Height = 10, CornerRadius = new CornerRadius(2), Background = brush }, Text(bucket, 11.5, Muted)));
        return w;
    }

    static UIElement Numbers(params (string Label, string Value)[] items)
    {
        var w = Flow(22);
        foreach (var (label, value) in items)
        {
            var v = Head(value, 22);
            w.Children.Add(Column(0, v, Label(label, Muted, 10.5)));
        }
        return w;
    }

    async Task History(Feed f)
    {
        var r = scores?.Of(f.Id) ?? new Record(f.Id);
        var site = f.Meta.GetValueOrDefault("site", f.Url);
        var added = Scores.Date(f.Added) is { } at ? "added " + at.ToLocalTime().ToString("d MMM yyyy", System.Globalization.CultureInfo.InvariantCulture) : "";
        var host = Uri.TryCreate(site, UriKind.Absolute, out var u) ? u.Host : site;
        var (tag, _) = KindTag(f.Kind);
        var status = !f.Enabled ? "Paused" : f.Moved.Length > 0 ? "Moved to " + f.Moved : f.Status == "Ready" ? "Waiting for the first refresh" : f.Status;
        var col = Column(
            14,
            Text(Newsroom.Sources.Join(tag, host, added, status), 13, Soft),
            Column(6, Label("Last 12 months", Muted, 10.5), MonthStrip(r.Months), StripLegend()),
            Numbers(
                ("Stories", r.Stories.ToString()),
                ("First", r.First.ToString()),
                ("Held up", r.Held.ToString()),
                ("Own reporting", r.Stories == 0 ? "–" : $"{Math.Round(r.Own * 100, MidpointRounding.ToEven)}%")
            )
        );
        var stories = desk.Articles().Where(a => a.Feed == f.Id).Take(10).ToList();
        var list = Column(2, Label(stories.Count == 0 ? "No stories yet" : "Newest stories", Muted, 10.5));
        foreach (var a in stories)
        {
            var title = new HyperlinkButton
            {
                Content = Text(a.Title, 13.5, Ink).Clamp(1),
                Padding = new Thickness(0, 3, 0, 3),
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Left,
            };
            AutomationProperties.SetName(title, a.Title);
            var url = a.Url;
            title.Click += (_, _) => Open(url);
            list.Children.Add(Split(title, Label(Ago(a.Date))));
        }
        col.Children.Add(list);
        col.Width = 560;
        var dialog = Dialog(Desk.SourceName(f), col, "Close");
        dialog.CloseButtonText = "";
        dialog.Resources["ContentDialogMaxWidth"] = 760.0;
        await dialog.ShowAsync();
    }

    async Task ResearchHistory(ResearchTile t, ScoreBoard board)
    {
        var now = DateTime.UtcNow;
        var calls = desk.Calls(now.AddDays(-30)).Where(c => t.Tools.Contains(c.Tool)).Reverse().ToList();
        var col = Column(
            12,
            Row(8, Dot(DotTone(t.Dot), 8), Text(t.Line1, 13.5, t.Dot switch { "red" => Red, "amber" => Amber, _ => Soft })),
            Text(Newsroom.Sources.Join("Records", "built in, no account", t.Line2), 13, Muted),
            Label(calls.Count == 0 ? "No questions in the last 30 days" : $"Its {calls.Count} question{(calls.Count == 1 ? "" : "s")} in the last 30 days", Muted, 10.5)
        );
        var list = Column(2);
        foreach (var c in calls.Take(200))
        {
            var when = Scores.Date(c.At) is { } at ? Scores.When(at, now, board.Offset) : c.At;
            var line = Text($"{when} · {(c.Ok ? "answered" : c.Note)}" + (t.Tools.Length > 1 ? $" · {c.Tool}" : ""), 12.5, c.Ok ? Soft : Amber);
            line.FontFamily = Mono;
            list.Children.Add(line);
        }
        col.Children.Add(list);
        col.Width = 460;
        var dialog = Dialog(t.Name, col, "Close");
        dialog.CloseButtonText = "";
        dialog.Resources["ContentDialogMaxWidth"] = 760.0;
        await dialog.ShowAsync();
    }

    // ---- Sources that find sources (scores.md 5, 6) ---------------------------------------------

    string citedJson = "";
    List<Candidate> citedRows = [];
    string casePagesJson = "";
    long casePagesCase;
    List<Candidate> casePagesRows = [];

    bool Followed(string url)
    {
        try
        {
            return desk.IsYours(url);
        }
        catch (ArgumentException)
        {
            return false;
        }
    }

    UIElement? CitedGroup()
    {
        var json = desk.Setting("cited", "[]");
        if (json != citedJson)
        {
            citedJson = json;
            citedRows = Scores.LoadRows(json);
        }
        if (citedRows.Count == 0 || citedRows.Any(r => Followed(r.Url)))
            return null;
        return ProposalGroup(
            "Your sources keep citing",
            "Sites your sources link to again and again, checked for a feed",
            citedRows,
            "Follow",
            null
        );
    }

    UIElement? CaseGroup()
    {
        var json = desk.Setting("case-pages");
        if (json != casePagesJson)
        {
            casePagesJson = json;
            (casePagesCase, casePagesRows) = Scores.CasePagesSaved(desk);
        }
        if (casePagesCase == 0 || casePagesRows.Count == 0)
            return null;
        return ProposalGroup(
            $"RSN-{casePagesCase:000} leaned on these pages",
            "Watched for changes, they tell you when the record moves",
            casePagesRows,
            "Watch",
            () =>
            {
                desk.Set("case-pages", "");
                Draw();
            }
        );
    }

    /// <summary>A card of proposal rows (sources.md 5.5) with one button to follow the checked ones.</summary>
    UIElement ProposalGroup(string title, string help, List<Candidate> rows, string verb, Action? dismiss)
    {
        var host = new Border();
        void Paint()
        {
            var list = Column(0);
            foreach (var c in rows)
                list.Children.Add(CandidateRow(c, Paint));
            var on = rows.Where(r => r.Checked && r.State == "proposed").ToList();
            var go = Act($"{verb} {on.Count}", () => _ = Work(async ct =>
            {
                if (dismiss != null)
                    desk.Set("case-pages", "");
                await FollowRows(on, () => { }, ct);
            }), true);
            go.IsEnabled = on.Count > 0;
            var buttons = dismiss == null ? Row(8, go) : Row(8, Act("Not now", dismiss), go);
            var foot = Split(Text(help, 12.5, Muted), buttons, 16);
            foot.Margin = new Thickness(0, 10, 0, 0);
            host.Child = Column(0, list, foot);
        }
        Paint();
        var head = Head(title, 18);
        head.Margin = new Thickness(0, 0, 0, 6);
        return Card(Column(0, head, host), 16);
    }

    // ---- Settings (the old side cards) -----------------------------------------------

    async Task WireSettings(bool keysFirst = false)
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
        var body = keysFirst
            ? Column(20, ResearchSettings(), Column(10, SectionTitle("While the app is open"), automatic, commission, TraySettings()), LibrarySettings())
            : Column(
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
            desk.AllTopics().Where(x => beatTopics.Contains(x.Key)).ToList(),
            English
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
        foreach (var t in desk.AllTopics())
        {
            var key = t.Key;
            var chip = Toggle(t.Label, beatTopics.Contains(key), on =>
            {
                if (on)
                    beatTopics.Add(key);
                else
                    beatTopics.Remove(key);
                Propose();
            });
            if (!key.StartsWith("own-", StringComparison.Ordinal))
            {
                topics.Children.Add(chip);
                continue;
            }
            // An editor's own topic can be taken away again (sources.md 3.3a).
            var label = t.Label;
            var drop = IconButton("", "Remove the topic " + label, () =>
            {
                desk.RemoveOwnTopic(key);
                beatTopics.Remove(key);
                Draw();
                Propose();
            });
            topics.Children.Add(Row(2, chip, drop));
        }
        col.Children.Add(topics);

        void AddTopic(string text)
        {
            if (desk.AddOwnTopic(text) is not { } topic)
            {
                if (Newsroom.Topics.Label(text) != "")
                    Notify("That topic is already there", "Pick it from the list above.", InfoBarSeverity.Informational);
                return;
            }
            if (!beatTopics.Contains(topic.Key))
                beatTopics.Add(topic.Key);
            Did("topic");
            Draw();
            Propose();
        }
        var own = new TextBox { PlaceholderText = "Add your own topic", MaxLength = 40 };
        AutomationProperties.SetName(own, "Add your own topic");
        own.KeyDown += (_, e) =>
        {
            if (e.Key != Windows.System.VirtualKey.Enter)
                return;
            e.Handled = true;
            AddTopic(own.Text);
        };
        var addOwn = IconButton("", "Add this topic", () => AddTopic(own.Text));
        var ownRow = new Grid { ColumnSpacing = 6 };
        ownRow.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
        ownRow.ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        Grid.SetColumn(addOwn, 1);
        ownRow.Children.Add(own);
        ownRow.Children.Add(addOwn);
        col.Children.Add(ownRow);

        // What the newsroom's own cases are about, offered as topics: the model's ideas first,
        // then the industries its facts name. With a model chosen, it can be asked for more.
        var suggested = desk.SuggestedTopics();
        var canAsk = File.Exists(desk.Setting("model"));
        if (suggested.Count > 0 || canAsk)
        {
            col.Children.Add(Label("Suggested by your cases", Muted, 11));
            var offers = Flow(8);
            foreach (var t in suggested)
            {
                var label = t.Label;
                var offer = Act(label, () => AddTopic(label), icon: "");
                AutomationProperties.SetName(offer, "Add the suggested topic " + label);
                if (desk.TopicReason(t.Key) is { Length: > 0 } why)
                    ToolTipService.SetToolTip(offer, why);
                offers.Children.Add(offer);
            }
            if (canAsk)
            {
                var ask = Link("Suggest topics", () => _ = Work(SuggestTopics, "Suggest topics"));
                ToolTipService.SetToolTip(ask, "The model reads your case titles and the wire's headlines and suggests topics to follow");
                offers.Children.Add(ask);
            }
            col.Children.Add(offers);
        }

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
        col.Children.Add(Spaced(Text("Places and topics stay on this PC to choose outlets from the atlas. Checking a source asks that source directly; looking up your places asks Wikidata, and searches ask GDELT.", 12, Muted)));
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
            await Newsroom.Sources.Resolve(desk, text, l, English, stop.Token);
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
        Did("beat");
    }

    async Task StartWire(List<Candidate> rows, CancellationToken ct)
    {
        desk.Set("beat-topics", string.Join(",", desk.AllTopics().Where(t => beatTopics.Contains(t.Key)).Select(t => t.Key)));
        desk.Set("beat-places", System.Text.Json.JsonSerializer.Serialize(beatPlaces.Select(p => new { p.Name, p.Country, p.Lat, p.Lon })));
        CloseBeat();
        await FollowRows(rows, () => { }, ct);
    }
}
