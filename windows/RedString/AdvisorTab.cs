using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Newsroom;
using static RedString.Theme;

namespace RedString;

/// <summary>Which models suit this PC for the newsroom's work, and how they do on a test story.</summary>
public sealed partial class DeskWindow
{
    readonly Dictionary<string, (string Repo, Weight Weight)?> advisorFiles = [];
    readonly HashSet<string> advisorLooking = [];
    string advisorError = "";

    /// <summary>The memory a model can run in: the graphics card's own, or system memory without one.</summary>
    (long Usable, bool Gpu, string Where) Capacity()
    {
        var pc = Machine.Current;
        bool gpu = models.Backend != "cpu" && pc.GpuMemory > 0 && !pc.SharedMemory;
        return gpu ? (pc.GpuMemory, true, "graphics memory") : (pc.Ram, false, "system memory");
    }

    UIElement RecommendedTab()
    {
        var pc = Machine.Current;
        var (usable, gpu, where) = Capacity();
        var picks = Advisor.Pick(pc.GpuMemory, pc.Ram, gpu);
        var current = desk.Setting("model");
        var inUse = library?.FirstOrDefault(m => m.Path.Equals(current, StringComparison.OrdinalIgnoreCase));
        long currentNeed = inUse != null ? Hardware.Needed(inUse.Bytes, inUse.Info, models.Context) : 0;
        var balanced = picks["balanced"];

        // This PC, and how much of it the model in use takes.
        var bar = new Grid { Height = 12, CornerRadius = new CornerRadius(6), Background = Edge };
        double Share(long need) => Math.Clamp((double)need / usable, 0, 1);
        bar.ColumnDefinitions.Add(new() { Width = new GridLength(Share(Advisor.Estimate(balanced)), GridUnitType.Star) });
        bar.ColumnDefinitions.Add(new() { Width = new GridLength(1 - Share(Advisor.Estimate(balanced)), GridUnitType.Star) });
        bar.Children.Add(new Border { Background = Yarn });
        if (currentNeed > 0)
            bar.Children.Add(new Border { Background = Hex(0x8A7A68), HorizontalAlignment = HorizontalAlignment.Left, Width = 0, Tag = Share(currentNeed) });
        bar.SizeChanged += (_, e) =>
        {
            foreach (var b in bar.Children.OfType<Border>().Where(b => b.Tag is double))
                b.Width = e.NewSize.Width * (double)b.Tag;
        };
        AutomationProperties.SetName(bar, $"The model in use needs about {Bytes(currentNeed)}; the Balanced pick about {Bytes(Advisor.Estimate(balanced))}, of {Bytes(usable)}.");
        var legend = Flow(16,
            Row(6, Dot(Hex(0x8A7A68)), Text(inUse != null ? $"In use now: {Models.Name(inUse.Path)} · {Bytes(currentNeed)}" : "No model in use", 12, Muted)),
            Row(6, Dot(Yarn), Text($"Balanced pick · about {Bytes(Advisor.Estimate(balanced))}", 12, Muted)));
        var thisPc = Card(Split(
            Column(4, Label("This PC"), Text(gpu ? pc.GpuNames : "No graphics card the runtime can use", 16),
                Text(gpu ? $"{Bytes(pc.GpuMemory)} graphics memory · {Bytes(pc.Ram)} system memory · {Models.Label(models.Backend)}" : $"{Bytes(pc.Ram)} system memory · models run on the processor, so smaller ones are suggested", 13, Soft)),
            WithWidth(Column(6, Split(Text($"Usable {where}", 12, Soft), Text($"about {Bytes(usable * .94)}", 12, Soft)), bar, legend), 440)));

        var parts = new List<UIElement> { thisPc };

        // A plain word about the model in use when something else would do the work better.
        if (inUse != null)
        {
            var caution = Advisor.Caution(inUse.Path, inUse.Info);
            var share = (int)(100 * Share(currentNeed));
            var larger = Advisor.Estimate(balanced) > currentNeed * 1.6;
            var sentence = caution.Length > 0
                ? $"You are using {Models.Name(inUse.Path)}. It {caution}"
                : larger && share < 45
                    ? $"You are using {Models.Name(inUse.Path)}, which takes about {share}% of this PC. {balanced.Name} also fits; larger models usually catch more in long documents. Compare them on the test story before switching."
                    : "";
            if (sentence.Length > 0)
                parts.Add(new Border
                {
                    Background = Hex(0x241C12),
                    BorderBrush = Hex(0x6B4A1E),
                    BorderThickness = new Thickness(1),
                    CornerRadius = new CornerRadius(8),
                    Padding = new Thickness(16, 12, 16, 12),
                    Child = Split(Text(sentence, 14), Job("Test it on the story", ct => RunTrial(inUse.Path, ct), icon: "")),
                });
        }

        // Three picks, named, with their real files and whether they fit.
        var tiers = new Grid { ColumnSpacing = 14, RowSpacing = 14 };
        int col = 0;
        foreach (var tier in Advisor.Tiers)
        {
            tiers.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
            var card = TierCard(tier, picks[tier.Key], usable, gpu);
            Grid.SetColumn(card, col++);
            tiers.Children.Add(card);
        }
        tiers.SizeChanged += (_, e) =>
        {
            bool narrow = e.NewSize.Width < 860;
            int i = 0;
            tiers.RowDefinitions.Clear();
            foreach (var child in tiers.Children.OfType<FrameworkElement>())
            {
                if (narrow)
                    tiers.RowDefinitions.Add(new() { Height = GridLength.Auto });
                Grid.SetColumn(child, narrow ? 0 : i);
                Grid.SetRow(child, narrow ? i : 0);
                i++;
            }
            for (int c = 0; c < tiers.ColumnDefinitions.Count; c++)
                tiers.ColumnDefinitions[c].Width = narrow && c > 0 ? new GridLength(0) : new GridLength(1, GridUnitType.Star);
        };
        parts.Add(tiers);
        if (advisorError.Length > 0)
            parts.Add(Text("Hugging Face could not be reached, so files are not shown: " + advisorError, 12.5, Amber));
        parts.Add(Text("Picks are general instruction-following models from publishers whose conversions are widely used. Sizes include a 16,000-token context. Your own results on the test story below count for more than any list.", 12, Muted));

        parts.Add(MainSide((FrameworkElement)TrialCard(), (FrameworkElement)SearchModelCard(), 360));
        return Column(16, parts.ToArray());
    }

    static FrameworkElement WithWidth(FrameworkElement f, double width)
    {
        f.Width = width;
        return f;
    }

    FrameworkElement TierCard(Advisor.Tier tier, Advisor.Family family, long usable, bool gpu)
    {
        bool recommended = tier.Key == "balanced";
        var tone = tier.Key switch { "quick" => Blue, "best" => Amber, _ => Red };
        var col = Column(10);
        col.Children.Add(Split(Label(recommended ? "Balanced · recommended" : tier.Label, tone), new Border()));
        col.Children.Add(Text(tier.Why, 12.5, Muted));
        col.Children.Add(Head(family.Name, 26));
        var need = Advisor.Estimate(family);
        string file;
        Weight? weight = null;
        string repo = "";
        if (advisorFiles.TryGetValue(family.Search, out var found))
        {
            if (found is { } f)
            {
                (repo, weight) = f;
                need = Hardware.Needed(f.Weight.Bytes, null, 16384);
                file = $"{repo.Split('/')[0]} · {Advisor.QuantFor(family.Billions)} · {Bytes(f.Weight.Bytes)}";
            }
            else
                file = "No trusted download found right now";
        }
        else
        {
            file = $"{Advisor.QuantFor(family.Billions)} · about {Bytes(need - (900L << 20))}";
            if (advisorLooking.Add(family.Search))
                _ = ResolvePick(family);
        }
        col.Children.Add(Text(file, 13, Soft));
        var fit = Hardware.Judge(need, models.Backend);
        var share = Math.Clamp((double)need / usable, 0, 1);
        var meter = new Grid { Height = 8, CornerRadius = new CornerRadius(4), Background = Edge };
        meter.ColumnDefinitions.Add(new() { Width = new GridLength(share, GridUnitType.Star) });
        meter.ColumnDefinitions.Add(new() { Width = new GridLength(1 - share, GridUnitType.Star) });
        meter.Children.Add(new Border { Background = tone, CornerRadius = new CornerRadius(4) });
        col.Children.Add(meter);
        col.Children.Add(Text(fit switch
        {
            Fit.Gpu when share > .85 => "Just fits on the graphics card · keep the context near 16k",
            Fit.Gpu => "All on the graphics card, with room for a long context",
            Fit.Shared => "Partly in system memory · slower",
            Fit.Cpu => "Runs on the processor",
            _ => "Too large for this PC",
        }, 12, Muted));
        col.Children.Add(Text(family.Strength, 14, Soft));
        if (Setting(TrialSettingFor(family)) is { } result)
            col.Children.Add(Text($"Test story: {result.Found} of {result.Total} facts, {result.Invented} invented", 12.5, result.Invented == 0 ? Green : Amber));

        // The speech model this pick works with (ui.md 11.8): one already found wins.
        var heard = Speech.Rank(Models.SpeechModels()).FirstOrDefault();
        var pair = AudioRuntimes.Current == null || desk.Setting("speech") is "off" or "model" ? null
            : heard == null ? Speech.Pair(tier.Key, gpu ? Machine.Current.GpuMemory : 0) : null;
        if (heard != null && AudioRuntimes.Current != null && desk.Setting("speech") is not ("off" or "model"))
        {
            var where = library?.FirstOrDefault(m => m.Path.Equals(heard, StringComparison.OrdinalIgnoreCase))?.Origin ?? "";
            col.Children.Add(PairLine("\u2713", Green, Speech.Name(heard), where.Length > 0 ? "found in " + (where == "Downloaded" ? "Red String" : where) : "on this PC"));
        }
        else if (pair != null)
            col.Children.Add(PairLine("+", Amber, pair.Name, Bytes(pair.Bytes) + (pair == Speech.Qwen3Asr ? " · " + pair.Languages : "")));

        // Installed already? Then use it; otherwise download it.
        var installed = library?.FirstOrDefault(m => !m.IsEmbedding && !m.IsSpeech && Matches(m.Path, family));
        Button action;
        if (installed != null)
            action = desk.Setting("model").Equals(installed.Path, StringComparison.OrdinalIgnoreCase)
                ? pair != null
                    ? Act($"Download {pair.Name} · {Bytes(pair.Bytes)}", () => _ = Fetch(Speech.Repo, pair.Weight, null, true), false, "\uE896")
                    : Act("In use", () => { })
                : heard != null && AudioRuntimes.Current != null
                    ? Act("Use both", () => { UseModel(installed.Path); if (desk.Setting("speech").Length == 0) desk.Set("speech", heard); }, recommended, "\uE73E")
                    : Act("Use it", () => UseModel(installed.Path), recommended, "\uE73E");
        else if (weight != null && pair != null)
            action = Act($"Download both · {Bytes(weight.Bytes + pair.Bytes)}", () => _ = FetchBoth(repo, weight, pair, recommended), recommended, "\uE896");
        else if (weight != null)
            action = Act(recommended ? "Download and use" : "Download", () => _ = Fetch(repo, weight, null, useNow: recommended), recommended, "\uE896");
        else
            action = Act("Find it on Discover", () => { hubQuery = family.Search; hubHits = null; hubError = ""; modelTab = 2; Draw(); });
        action.IsEnabled = !(installed != null && desk.Setting("model").Equals(installed.Path, StringComparison.OrdinalIgnoreCase) && pair == null) && fit != Fit.TooLarge;
        action.HorizontalAlignment = HorizontalAlignment.Stretch;
        col.Children.Add(new Border { Height = 2 });
        col.Children.Add(action);
        var card = Card(col, 18);
        card.BorderBrush = recommended ? Hex(0x7A2A24) : Edge;
        card.VerticalAlignment = VerticalAlignment.Stretch;
        return card;
    }

    static UIElement PairLine(string mark, Microsoft.UI.Xaml.Media.Brush tone, string name, string detail)
    {
        var text = new TextBlock { FontSize = 12.5, Foreground = Soft, TextWrapping = TextWrapping.Wrap };
        text.Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = "Hears recordings with " });
        text.Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = name, Foreground = Ink, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold });
        text.Inlines.Add(new Microsoft.UI.Xaml.Documents.Run { Text = " · " + detail });
        var row = Row(8, Text(mark, 13, tone), text);
        return new Border { BorderBrush = Edge, BorderThickness = new Thickness(0, 1, 0, 0), Padding = new Thickness(0, 9, 0, 0), Child = row };
    }

    /// <summary>The chat model first, then its speech model, which waits in the queue until then.</summary>
    async Task FetchBoth(string repo, Weight weight, SpeechPick pick, bool useNow)
    {
        var waiting = new Transfer(Speech.Repo, pick.Weight) { Running = false, Waits = true, Note = "Next, after the investigation model" };
        transfers.Add(waiting);
        live?.Invoke();
        await Fetch(repo, weight, null, useNow);
        transfers.Remove(waiting);
        live?.Invoke();
        ActivityChanged();
        if (!waiting.Cancel.IsCancellationRequested && library?.Any(m => Path.GetFileName(m.Path).Equals(Path.GetFileName(weight.Parts[0].Name), StringComparison.OrdinalIgnoreCase)) == true)
            await Fetch(Speech.Repo, pick.Weight, null, desk.Setting("speech").Length == 0);
    }

    static bool Matches(string path, Advisor.Family f)
    {
        var name = Path.GetFileName(path).Replace('_', '-').ToLowerInvariant();
        var want = f.Search.ToLowerInvariant();
        return name.Contains(want) && !System.Text.RegularExpressions.Regex.IsMatch(name.Replace(want, ""), "coder|vl|embed");
    }

    string TrialSettingFor(Advisor.Family f) =>
        library?.FirstOrDefault(m => Matches(m.Path, f)) is { } m ? Trial.SettingFor(m.Path) : "";

    Trial.Result? Setting(string key) =>
        key.Length == 0 || desk.Setting(key) is not { Length: > 0 } saved ? null : Trial.Result.Load(key[6..], saved);

    async Task ResolvePick(Advisor.Family family)
    {
        try
        {
            using var soon = new CancellationTokenSource(TimeSpan.FromSeconds(40));
            advisorFiles[family.Search] = await Advisor.Resolve(family, soon.Token);
        }
        catch (Exception e)
        {
            advisorError = e.GetBaseException().Message;
            advisorLooking.Remove(family.Search);
            return;
        }
        if (section == ModelSection && modelTab == 0 && !closing)
            Draw();
    }

    async Task RunTrial(string path, CancellationToken ct)
    {
        var info = Gguf.Read(path);
        if (info is { IsEmbedding: true })
            throw new InvalidOperationException("That is a search model; it does not read stories.");
        Report($"Loading {Models.Name(path)} for the test story");
        var projector = models.Projector;
        try
        {
            models.Projector = "";
            await models.Ready(path, Report, ct);
            Report("Reading the test story");
            var result = await Trial.Run(models, path, ct);
            desk.Set(Trial.SettingFor(path), result.Save());
            Report($"{Models.Name(path)}: {result.Found} of {result.Total} facts, {result.Invented} invented, {result.ExactPercent}% exact quotes, {result.Seconds:0} s.");
        }
        finally
        {
            models.Projector = projector;
            // A model tried out is not left holding the graphics card.
            if (!path.Equals(desk.Setting("model"), StringComparison.OrdinalIgnoreCase))
                models.Stop();
        }
        Draw();
    }

    UIElement TrialCard()
    {
        var rows = (library ?? []).Where(m => !m.IsEmbedding).Select(m => (Model: m, Result: Setting(Trial.SettingFor(m.Path)))).OrderByDescending(r => r.Result?.Found ?? -1).ThenBy(r => r.Result?.Invented ?? 99).ToList();
        var table = new Grid { ColumnSpacing = 12, RowSpacing = 0 };
        foreach (var w in new[] { 2.2, 1, 1, 1, .8, 1 })
            table.ColumnDefinitions.Add(new() { Width = new GridLength(w, GridUnitType.Star) });
        int row = 0;
        void Cell(UIElement e, int c)
        {
            if (e is FrameworkElement f)
            {
                f.VerticalAlignment = VerticalAlignment.Center;
                f.Margin = new Thickness(0, 8, 0, 8);
            }
            Grid.SetRow((FrameworkElement)e, row);
            Grid.SetColumn((FrameworkElement)e, c);
            table.Children.Add(e);
        }
        table.RowDefinitions.Add(new() { Height = GridLength.Auto });
        foreach (var (h, c) in new[] { ("Model", 0), ("Facts found", 1), ("Invented", 2), ("Exact quotes", 3), ("Time", 4) })
            Cell(Label(h), c);
        var current = desk.Setting("model");
        foreach (var (m, r) in rows.Take(8))
        {
            row++;
            table.RowDefinitions.Add(new() { Height = GridLength.Auto });
            var line = new Border { BorderBrush = Edge, BorderThickness = new Thickness(0, 1, 0, 0) };
            Grid.SetRow(line, row);
            Grid.SetColumnSpan(line, 6);
            table.Children.Add(line);
            bool using_ = m.Path.Equals(current, StringComparison.OrdinalIgnoreCase);
            Cell(Text(Models.Name(m.Path) + (using_ ? " (in use)" : ""), 13.5).Clamp(2), 0);
            if (r == null)
            {
                Cell(Text("not tested", 13, Muted), 1);
                var path = m.Path;
                Cell(Job("Test", ct => RunTrial(path, ct)), 5);
                continue;
            }
            Cell(Text($"{r.Found} of {r.Total}", 13.5, r.Found >= r.Total * .75 ? Green : r.Found >= r.Total / 2 ? Ink : Amber), 1);
            Cell(Text(r.Invented.ToString(), 13.5, r.Invented == 0 ? Green : r.Invented <= 2 ? Amber : Red), 2);
            Cell(Text($"{r.ExactPercent}%", 13.5), 3);
            Cell(Text($"{r.Seconds:0} s", 13.5, Soft), 4);
            var again = m.Path;
            Cell(IconButton("", "Test again", () => _ = Work(ct => RunTrial(again, ct))), 5);
        }
        UIElement body = rows.Count == 0
            ? Text("Install a model to test it here.", 13, Muted)
            : table;
        return Card(Column(12,
            SectionTitle("How each model does on a test story"),
            Text($"The same invented news story, with {Trial.Keys.Length} facts the newsroom should find. Runs on this PC; nothing leaves it. A good model finds most facts, invents none and quotes the story word for word.", 13, Muted),
            body), 18);
    }

    UIElement SearchModelCard()
    {
        var path = desk.Setting("embedding");
        bool installed = path.Length > 0 && File.Exists(path);
        var name = installed ? Models.Name(path) : "bge-small-en v1.5";
        var (_, passages, embedded, _, _) = desk.Holdings();
        return Card(Column(10,
            Label("Search by meaning"),
            Text($"{name}{(installed ? $" · {Bytes(new FileInfo(path).Length)} · installed" : " · downloads the first time it is needed (about 36 MB)")}", 15),
            Text($"{embedded:N0} of {passages:N0} passages indexed. Small and quick, and enough for English reporting. A larger multilingual search model finds looser matches and other languages; choosing one re-indexes the memory in the background.", 13, Soft),
            Act("See search models", () => { hubQuery = "bge-m3"; hubHits = null; hubError = ""; modelTab = 2; Draw(); })), 18);
    }
}
