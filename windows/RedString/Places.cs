using System.Diagnostics;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Newsroom;
using Windows.Storage.Pickers;
using static RedString.Theme;

namespace RedString;

/// <summary>
/// Finding the models already on this PC (models.md 2.6, ui.md 11.9): the places strip, the Library
/// grouped by place, the Places page, and the look that runs in the background.
/// </summary>
public sealed partial class DeskWindow
{
    ModelFinder? finder;
    List<Place> modelPlaces = [];
    List<Suggestion> seenFolders = [];
    readonly Dictionary<string, PlaceReport> placeReports = new(StringComparer.OrdinalIgnoreCase);
    readonly HashSet<string> patientPlaces = new(StringComparer.OrdinalIgnoreCase);
    readonly HashSet<string> skippedSlow = new(StringComparer.OrdinalIgnoreCase);
    readonly HashSet<string> openGroups = new(StringComparer.OrdinalIgnoreCase);
    readonly HashSet<string> wholeGroups = new(StringComparer.OrdinalIgnoreCase);
    readonly HashSet<string> openPlaces = new(StringComparer.OrdinalIgnoreCase);
    LookProgress? lookNow;
    CancellationTokenSource? looking;
    readonly Stopwatch lookClock = new();
    DateTime lookedAt;
    int lookNew;
    bool lookAgain;
    bool placesPage;
    string libraryKind = "all";
    string placeDraft = "";

    ModelFinder Finder => finder ??= new(Path.Combine(desk.Root, "models-found.json"));

    string[] Lines(string key) =>
        desk.Setting(key).Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);

    void SetLines(string key, IEnumerable<string> lines) =>
        desk.Set(key, string.Join("\n", lines.Distinct(StringComparer.OrdinalIgnoreCase)));

    string[] ModelImports() =>
        Lines("imports").Append(desk.Setting("model")).Append(desk.Setting("embedding")).Append(desk.Setting("speech"))
            .Where(p => p.Length > 0 && p is not ("off" or "model"))
            .ToArray();

    /// <summary>Fixed drives, then the home folder, then whole drives the editor added (models.md 2.6.4).</summary>
    IEnumerable<string> SweepRoots()
    {
        var roots = new List<string>();
        foreach (var d in DriveInfo.GetDrives())
        {
            try
            {
                if (d.DriveType == DriveType.Fixed && d.IsReady)
                    roots.Add(d.RootDirectory.FullName);
            }
            catch (IOException) { }
        }
        roots.Add(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile));
        roots.AddRange(Lines("places-drives"));
        return roots.Distinct(StringComparer.OrdinalIgnoreCase);
    }

    static string Home => Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);

    List<Place> PlanPlaces(IEnumerable<Place> swept) =>
        Stores.Plan(
            models.Library,
            Stores.Known(Environment.GetEnvironmentVariable, Home),
            swept,
            Lines("places"),
            Lines("places-hidden")
        );

    /// <summary>
    /// Shows what earlier looks found at once, then sweeps the drives and reads every place again in
    /// the background, only where something changed. Forced, it sweeps every drive again.
    /// </summary>
    async Task ScanLibrary(bool force = false)
    {
        if (looking != null)
        {
            lookAgain = true;
            return;
        }
        looking = new();
        var ct = looking.Token;
        libraryError = null;
        lookNow = new("", 0, 1, 0);
        lookClock.Restart();
        var imports = ModelImports();
        var patient = new HashSet<string>(patientPlaces, StringComparer.OrdinalIgnoreCase);
        try
        {
            await Task.Run(
                () =>
                {
                    var f = Finder;
                    if (!f.Loaded)
                        f.Load();
                    var first = PlanPlaces(f.CachedPlaces());
                    var remembered = f.Remembered(first, imports);
                    if (remembered.Count > 0 || library == null)
                        DispatcherQueue.TryEnqueue(() =>
                        {
                            library ??= remembered;
                            if (library.Count == 0)
                                library = remembered;
                            modelPlaces = first;
                            RefreshModels();
                        });
                    var roots = SweepRoots().ToList();
                    var sweeps = f.Sweeps(
                        roots,
                        force,
                        patient,
                        p => DispatcherQueue.TryEnqueue(() =>
                        {
                            lookNow = p;
                            QueueRefresh();
                        }),
                        ct
                    );
                    var plan = PlanPlaces(sweeps.SelectMany(s => s.Places));
                    DispatcherQueue.TryEnqueue(() =>
                    {
                        modelPlaces = plan;
                        seenFolders = sweeps
                            .SelectMany(s => s.Suggestions)
                            .Where(x => !plan.Any(p => Inside(x.Path, p.Path)))
                            .Where(x => !Lines("places-dismissed").Contains(x.Path, StringComparer.OrdinalIgnoreCase))
                            .ToList();
                        foreach (var s in sweeps.Where(s => !s.Complete))
                            placeReports[s.Root] = new(new(PlaceKind.Folder, s.Root, true, "drive"), "slow", 0, 0, 0, true);
                    });
                    var found = f.Look(
                        plan,
                        imports,
                        patient,
                        (p, report) => DispatcherQueue.TryEnqueue(() =>
                        {
                            lookNow = p;
                            if (report != null)
                                placeReports[report.Place.Path] = report;
                            QueueRefresh();
                        }),
                        ct
                    );
                    DispatcherQueue.TryEnqueue(() =>
                    {
                        library = found;
                        _ = JudgeLibrary();
                        lookNew = f.New.Count;
                        lookedAt = DateTime.Now;
                    });
                },
                ct
            );
        }
        catch (OperationCanceledException)
        {
            library ??= [];
        }
        catch (Exception e)
        {
            library ??= [];
            libraryError = e.Message;
        }
        finally
        {
            looking.Dispose();
            looking = null;
            lookNow = null;
            lookClock.Stop();
        }
        if (closing)
            return;
        RefreshModels();
        if (lookAgain)
        {
            lookAgain = false;
            _ = ScanLibrary();
        }
    }

    /// <summary>Redraw the Models page if it is showing, keeping the hero's model in step.</summary>
    void RefreshModels()
    {
        models.Projector = ProjectorSetting(desk.Setting("model"));
        if (section == ModelSection && !closing)
            Draw();
    }

    static bool Inside(string path, string folder)
    {
        var p = Path.TrimEndingDirectorySeparator(path);
        var f = Path.TrimEndingDirectorySeparator(folder);
        return p.Equals(f, StringComparison.OrdinalIgnoreCase)
            || p.StartsWith(f + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase);
    }

    /// <summary>The kind a model is listed under: chat, speech or search by meaning.</summary>
    static string KindOf(LocalModel m) => m.IsSpeech ? "speech" : m.IsEmbedding ? "embedding" : "chat";

    // ---- Library tab (ui.md 11.9) --------------------------------------------------------

    UIElement LibraryTab()
    {
        if (placesPage)
            return PlacesPage();
        if (library == null)
            return Card(Row(12, new ProgressRing { Width = 20, Height = 20 }, Text("Looking for models…")));
        var panel = Column(14);
        var models_ = library;
        int drives = models_.Select(m => Path.GetPathRoot(m.Path) ?? "").Distinct(StringComparer.OrdinalIgnoreCase).Count();
        int places = models_.Select(m => m.Place).Where(p => p.Length > 0).Distinct(StringComparer.OrdinalIgnoreCase).Count()
            + (models_.Any(m => m.Place.Length == 0) ? 1 : 0);
        var summary = models_.Count == 0
            ? "No models on this PC yet"
            : $"{Many(models_.Count, "model")} on this PC · {Bytes(models_.Sum(m => m.Bytes))} · found in {Many(places, "place")} on {Many(drives, "drive")}";
        panel.Children.Add(
            Split(
                Text(summary, 14, Soft),
                Row(
                    Act("Add a folder or drive", () => { placesPage = true; Draw(); }, icon: "\uE710"),
                    Act("Look again", () => _ = ScanLibrary(true), icon: "\uE72C")
                )
            )
        );
        if (libraryError != null)
            panel.Children.Add(Text(libraryError, 13, Red));
        if (looking != null && lookNow != null)
            panel.Children.Add(LookCard());
        foreach (var slow in SlowPlaces())
            panel.Children.Add(SlowBanner(slow));
        if (models_.Count == 0 && looking == null)
        {
            panel.Children.Add(EmptyLibrary());
            return panel;
        }
        panel.Children.Add(PlacesStrip());

        var filter = new TextBox { PlaceholderText = "Filter by name, publisher or architecture", Text = libraryFilter };
        AutomationProperties.SetName(filter, "Filter models");
        var pills = Row(6);
        foreach (var (key, name) in new[] { ("all", "All"), ("chat", "Chat"), ("speech", "Speech"), ("embedding", "Search by meaning") })
        {
            int n = key == "all" ? models_.Count : models_.Count(m => KindOf(m) == key);
            if (n == 0 && key != "all")
                continue;
            var pill = Act($"{name} {n}", () => { libraryKind = key; Draw(); }, libraryKind == key);
            pills.Children.Add(pill);
        }
        panel.Children.Add(Split(pills, filter));
        var groups = Column(14);
        void Fill()
        {
            groups.Children.Clear();
            var current = new[] { desk.Setting("model"), desk.Setting("embedding"), desk.Setting("speech") };
            var shown = models_
                .Where(m => libraryKind == "all" || KindOf(m) == libraryKind)
                .Where(m => (m.Title + " " + m.Publisher + " " + m.Info?.Architecture + " " + m.Origin)
                    .Contains(libraryFilter.Trim(), StringComparison.OrdinalIgnoreCase))
                .ToList();
            if (shown.Count == 0)
            {
                groups.Children.Add(Text("No models match.", 14, Muted));
                return;
            }
            var order = modelPlaces.Select(p => p.Path).ToList();
            var byPlace = shown
                .GroupBy(m => m.Place, StringComparer.OrdinalIgnoreCase)
                .OrderBy(g => g.Key.Length == 0 ? int.MaxValue : order.FindIndex(p => p.Equals(g.Key, StringComparison.OrdinalIgnoreCase)) is var i and >= 0 ? i : int.MaxValue - 1)
                .ToList();
            // One group starts open: the one holding the model in use, else the first.
            if (openGroups.Count == 0)
                openGroups.Add(byPlace.FirstOrDefault(g => g.Any(m => current.Contains(m.Path)))?.Key ?? byPlace[0].Key);
            bool filtering = libraryFilter.Trim().Length > 0;
            foreach (var g in byPlace)
                groups.Children.Add(Group(g.Key, g.ToList(), filtering || openGroups.Contains(g.Key), current));
        }
        filter.TextChanged += (_, _) =>
        {
            libraryFilter = filter.Text;
            Fill();
        };
        Fill();
        panel.Children.Add(groups);
        return panel;
    }

    Place PlaceOf(string path) =>
        path.Length == 0
            ? new(PlaceKind.Imported, "", false, "chosen")
            : modelPlaces.FirstOrDefault(p => p.Path.Equals(path, StringComparison.OrdinalIgnoreCase))
                ?? new(PlaceKind.Folder, path, false, "added");

    /// <summary>What a group or tile says under the place's name.</summary>
    static string PlaceNote(Place p) =>
        p.Kind switch
        {
            PlaceKind.Library => "only these can be deleted from here",
            PlaceKind.Folder => "a folder you added",
            PlaceKind.Imported => "files you chose one by one",
            PlaceKind.LMStudio when p.Why == "LM Studio settings" => p.Path + ", read from LM Studio's settings",
            PlaceKind.Unsloth => p.Path,
            _ => p.Path,
        };

    UIElement Group(string placePath, List<LocalModel> rows, bool open, string[] current)
    {
        var place = PlaceOf(placePath);
        var name = place.Kind == PlaceKind.Library ? "Red String downloads" : place.Name;
        var head = Split(
            Column(
                2,
                Head(name, 17),
                Text($"{Many(rows.Count, "model")} · {Bytes(rows.Sum(m => m.Bytes))} · {PlaceNote(place)}", 12.5, Muted)
            ),
            place.Kind is PlaceKind.Library or PlaceKind.Imported
                ? new TextBlock()
                : Label("Used where they are, never copied", Muted)
        );
        var stack = Column(8, head);
        if (!open)
        {
            var show = Act($"Show {rows.Count}", () => { openGroups.Add(placePath); Draw(); });
            stack.Children.Clear();
            stack.Children.Add(Split(head, show));
            return Card(stack, 14);
        }
        var ordered = rows
            .OrderByDescending(m => current.Contains(m.Path))
            .ThenBy(m => m.Title, StringComparer.OrdinalIgnoreCase)
            .ToList();
        bool whole = wholeGroups.Contains(placePath) || libraryFilter.Trim().Length > 0;
        foreach (var m in whole ? ordered : ordered.Take(3))
            stack.Children.Add(ModelRow(m));
        if (!whole && ordered.Count > 3)
            stack.Children.Add(
                Row(
                    8,
                    Text($"+ {ordered.Count - 3} more", 13, Muted),
                    Act("Show all", () => { wholeGroups.Add(placePath); Draw(); })
                )
            );
        return stack;
    }

    // ---- Places strip and look progress --------------------------------------------------

    string TileState(Place p, out Brush tone)
    {
        tone = Muted;
        if (lookNow is { } now && looking != null && now.Current.Equals(p.Path, StringComparison.OrdinalIgnoreCase))
        {
            tone = Amber;
            return "Reading";
        }
        if (!placeReports.TryGetValue(p.Path, out var r))
            return looking != null ? "Waiting" : "";
        switch (r.State)
        {
            case "missing":
                tone = Red;
                return "Not connected";
            case "slow":
                tone = Amber;
                return "Slow";
        }
        if (r.New > 0)
        {
            tone = Green;
            return $"{r.New} new";
        }
        return r.Reread ? "" : "Unchanged";
    }

    /// <summary>The end of a place's path that names it: ".ollama\models", "huggingface\hub".</summary>
    static string PlaceShort(string path)
    {
        var parts = Path.TrimEndingDirectorySeparator(path).Split(Path.DirectorySeparatorChar, '/');
        return parts.Length >= 2 && parts[^1] is "models" or "hub" or "exports" or "outputs"
            ? parts[^2] + Path.DirectorySeparatorChar + parts[^1]
            : parts[^1];
    }

    UIElement PlacesStrip()
    {
        var tiles = Flow(10);
        foreach (var p in modelPlaces)
        {
            var ms = library!.Where(m => m.Place.Equals(p.Path, StringComparison.OrdinalIgnoreCase)).ToList();
            var state = TileState(p, out var tone);
            // Empty automatic places stay on the Places page; the strip shows where models are.
            if (ms.Count == 0 && p.Auto && state is not ("Reading" or "Slow" or "Not connected"))
                continue;
            var badge = p.Kind == PlaceKind.Library ? "App" : p.Auto ? "Auto" : "Folder";
            var where = p.Kind == PlaceKind.Library ? "Downloaded here"
                : !p.Auto ? "You added it"
                : $"{Path.GetPathRoot(p.Path)?.TrimEnd('\\')} · {(p.Why == "LM Studio settings" ? "from its settings" : PlaceShort(p.Path))}";
            var body = Column(
                3,
                Split(Text(p.Kind == PlaceKind.Folder ? Path.GetFileName(Path.TrimEndingDirectorySeparator(p.Path)) is { Length: > 0 } leaf ? leaf : p.Path : p.Name, 14, Ink), Label(badge, Muted)),
                Text($"{Many(ms.Count, "model")} · {Bytes(ms.Sum(m => m.Bytes))}", 12.5, Soft),
                Text(where, 12, Muted).Clamp(1)
            );
            if (state.Length > 0)
                body.Children.Add(Label(state, tone));
            var tile = Tile(body, p.Name, () =>
            {
                openGroups.Clear();
                openGroups.Add(p.Path);
                Draw();
            });
            tile.Width = 190;
            ToolTipService.SetToolTip(tile, p.Path);
            tiles.Children.Add(tile);
        }
        var add = Tile(Column(4, Glyph("\uE710", 16, Red), Text("Add a place", 13.5, Soft)), "Add a place", () => { placesPage = true; Draw(); });
        add.Width = 150;
        tiles.Children.Add(add);
        var checkedNote = looking != null ? "looking now"
            : lookedAt == default ? ""
            : $"checked {Ago(lookedAt.ToUniversalTime().ToString("O")).Trim()}" + (lookNew > 0 ? $", {lookNew} new" : ", nothing new");
        return Column(
            10,
            Split(
                Row(8, Head("Where your models are", 17), Text(checkedNote.Length > 0 ? "· " + checkedNote : "", 13, Muted)),
                Act("Manage places", () => { placesPage = true; Draw(); })
            ),
            tiles
        );
    }

    UIElement LookCard()
    {
        var now = lookNow!;
        var bar = new ProgressBar { Maximum = Math.Max(1, now.Total), Value = now.Done, IsIndeterminate = now.Total <= 1 && now.Done == 0 };
        var where = now.Current.Length == 0 ? "Starting" : now.Current;
        var detail = Text($"{where}{(now.Folders > 0 ? $" · {now.Folders:N0} folders read" : "")} · {lookClock.Elapsed.TotalSeconds:0} s", 12.5, Muted);
        var title = Text($"Looking for models · {now.Done} of {now.Total} places done", 14, Ink);
        tabLive = () =>
        {
            if (lookNow is not { } n)
                return;
            bar.Maximum = Math.Max(1, n.Total);
            bar.Value = n.Done;
            title.Text = $"Looking for models · {n.Done} of {n.Total} places done";
            detail.Text = $"{(n.Current.Length == 0 ? "Starting" : n.Current)}{(n.Folders > 0 ? $" · {n.Folders:N0} folders read" : "")} · {lookClock.Elapsed.TotalSeconds:0} s";
        };
        return Card(
            Column(
                8,
                Split(Column(4, title, detail), Act("Stop", () => looking?.Cancel(), icon: "\uE71A")),
                bar,
                Text("You can use the app meanwhile. Models already known show at once; new ones are marked.", 12.5, Muted)
            ),
            14
        );
    }

    IEnumerable<string> SlowPlaces() =>
        placeReports.Values.Where(r => r.State == "slow" && !skippedSlow.Contains(r.Place.Path) && !patientPlaces.Contains(r.Place.Path))
            .Select(r => r.Place.Path)
            .ToList();

    UIElement SlowBanner(string path)
    {
        var found = library?.Count(m => m.Place.Equals(path, StringComparison.OrdinalIgnoreCase)) ?? 0;
        var body = Column(
            8,
            Row(8, Glyph("\uE7BA", 15, Amber), Head("Slow drive", 17)),
            Text($"{path} answers slowly, so it was paused after 15 seconds. {Many(found, "model")} found there so far {(found == 1 ? "is" : "are")} listed.", 13.5, Soft),
            Text("Pointing at the folder that holds the models, not the whole drive, makes it quick.", 12.5, Muted),
            Row(
                Act("Keep looking", () => { patientPlaces.Add(path); _ = ScanLibrary(true); }, true),
                Act("Choose a folder in it…", async () =>
                {
                    if (await PickFolder() is { } folder)
                    {
                        SetLines("places", Lines("places").Where(p => !p.Equals(path, StringComparison.OrdinalIgnoreCase)).Append(folder));
                        SetLines("places-drives", Lines("places-drives").Where(p => !p.Equals(path, StringComparison.OrdinalIgnoreCase)));
                        placeReports.Remove(path);
                        _ = ScanLibrary();
                    }
                }),
                Act("Skip it", () => { skippedSlow.Add(path); Draw(); })
            )
        );
        return new Border
        {
            Background = Hex(0x241C12),
            BorderBrush = Hex(0x6B4A1E),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(8),
            Padding = new Thickness(16, 12, 16, 12),
            Child = body,
        };
    }

    UIElement EmptyLibrary()
    {
        var known = Stores.Known(Environment.GetEnvironmentVariable, Home);
        var looked = Column(6, Label($"Where it looked · {lookClock.Elapsed.TotalSeconds:0.0} s", Muted));
        foreach (var (kind, fallback) in new[]
        {
            (PlaceKind.Ollama, Path.Combine(Home, ".ollama", "models")),
            (PlaceKind.LMStudio, Path.Combine(Home, ".lmstudio", "models")),
            (PlaceKind.HuggingFace, Path.Combine(Home, ".cache", "huggingface", "hub")),
            (PlaceKind.Unsloth, Path.Combine(Home, ".unsloth", "studio")),
        })
        {
            var place = known.FirstOrDefault(p => p.Kind == kind);
            var name = new Place(kind, "", true, "").Name;
            looked.Children.Add(Split(Column(2, Text(name, 13.5, Ink), Text(place?.Path ?? fallback, 12, Muted)), Label(place == null ? "Not installed" : "No GGUF files", Muted)));
        }
        var roots = SweepRoots().Where(r => r.Length <= 3).Select(r => r.TrimEnd('\\'));
        looked.Children.Add(Split(Column(2, Text("Drives", 13.5, Ink), Text($"{string.Join(", ", roots)} · 4 levels", 12, Muted)), Label("Nothing matching", Muted)));
        var drives = string.Join(" and ", roots);
        var main = Card(
            Column(
                12,
                Glyph("\uE950", 30, Red),
                Head("No models found in the usual places", 21),
                Text($"Red String looked on {drives} for Ollama, LM Studio, Hugging Face and Unsloth, and in its own downloads. If you keep models somewhere else, add that folder; otherwise download one picked for this PC.", 14, Muted),
                Row(
                    Act("See picks for this PC", () => { modelTab = 0; Draw(); }, true),
                    Act("Add a folder or drive", () => { placesPage = true; Draw(); }),
                    Act("Choose a GGUF file…", ImportModel)
                ),
                looked
            ),
            20
        );
        var side = Column(
            12,
            Card(Column(6, Head("Already use another app?", 16), Text("Ollama, LM Studio and Unsloth keep their models in their own folders. If you moved them, Red String reads the new place from the app's settings or OLLAMA_MODELS. If it still missed them, add the folder: the models are used where they are and nothing is copied.", 13, Soft))),
            Card(Column(6, Head("Kept on a USB or network drive?", 16), Text("Those are only searched once you add them, so a sleeping disk never slows Models down. When the drive is unplugged its models are hidden, not forgotten.", 13, Soft)))
        );
        return MainSide(main, side, 340);
    }

    async Task<string?> PickFolder()
    {
        var picker = new FolderPicker();
        picker.FileTypeFilter.Add("*");
        WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(this));
        return (await picker.PickSingleFolderAsync())?.Path;
    }

    // ---- Places page (ui.md 11.9.2) ------------------------------------------------------

    void AddPlace(string path)
    {
        path = path.Trim().Trim('"');
        if (path.Length == 0)
            return;
        if (!Directory.Exists(path))
        {
            Notify("That folder was not found", path, InfoBarSeverity.Warning);
            return;
        }
        var full = Stores.Norm(path);
        bool drive = Path.GetPathRoot(full) is { } r && Path.TrimEndingDirectorySeparator(r).Equals(Path.TrimEndingDirectorySeparator(full), StringComparison.OrdinalIgnoreCase);
        if (drive)
            SetLines("places-drives", Lines("places-drives").Append(full));
        else
            SetLines("places", Lines("places").Append(full));
        SetLines("places-hidden", Lines("places-hidden").Where(p => !p.Equals(full, StringComparison.OrdinalIgnoreCase)));
        placeDraft = "";
        Report($"Looking in {full}.");
        _ = ScanLibrary(drive);
        Draw();
    }

    UIElement PlacesPage()
    {
        var back = Row(
            6,
            new HyperlinkButton { Content = "Models", Padding = new Thickness(0) }.With(b => b.Click += (_, _) => { placesPage = false; Draw(); }),
            Text("›", 13, Muted),
            new HyperlinkButton { Content = "Library", Padding = new Thickness(0) }.With(b => b.Click += (_, _) => { placesPage = false; Draw(); }),
            Text("›", 13, Muted),
            Text("Places", 13, Soft)
        );
        var main = Column(16);
        main.Children.Add(Column(6, back, Head("Where to look for models", 26), Text("Red String finds Ollama, LM Studio, Hugging Face and Unsloth on every fixed drive by itself. Add any other folder or drive here.", 14, Soft)));

        // Add box
        var box = new TextBox { PlaceholderText = @"A folder, such as D:\Weights", Text = placeDraft, MinWidth = 320 };
        AutomationProperties.SetName(box, "Folder to add");
        box.TextChanged += (_, _) => placeDraft = box.Text;
        box.KeyDown += (_, e) =>
        {
            if (e.Key == Windows.System.VirtualKey.Enter)
                AddPlace(box.Text);
        };
        var add = Column(
            10,
            Head("Add a folder or a whole drive", 16),
            Split(box, Row(Act("Choose folder…", async () => { if (await PickFolder() is { } f) AddPlace(f); }), Act("Add", () => AddPlace(box.Text), true)))
        );
        var fixedDrives = new List<string>();
        var others = Flow(8, Text("Or a whole drive:", 13, Muted));
        foreach (var d in DriveInfo.GetDrives())
        {
            try
            {
                if (!d.IsReady)
                    continue;
                var root = d.RootDirectory.FullName;
                if (d.DriveType == DriveType.Fixed)
                {
                    fixedDrives.Add(root.TrimEnd('\\'));
                    continue;
                }
                if (d.DriveType is not (DriveType.Removable or DriveType.Network))
                    continue;
                if (Lines("places-drives").Contains(root, StringComparer.OrdinalIgnoreCase))
                    continue;
                var label = $"{root.TrimEnd('\\')} · {(d.VolumeLabel.Length > 0 ? d.VolumeLabel : "Drive")} ({(d.DriveType == DriveType.Network ? "network" : "USB")})";
                others.Children.Add(Act(label, () => AddPlace(root)));
            }
            catch (IOException) { }
        }
        others.Children.Add(Text($"{string.Join(" and ", fixedDrives)} {(fixedDrives.Count == 1 ? "is" : "are")} already covered", 12.5, Muted));
        add.Children.Add(others);
        main.Children.Add(Card(add, 18));

        // Folders you added
        var added = Column(10, SectionTitle("Folders you added", Label("Looked through to 6 levels deep", Muted)));
        var addedPaths = Lines("places").Concat(Lines("places-drives")).ToList();
        if (addedPaths.Count == 0)
            added.Children.Add(Text("None yet.", 13.5, Muted));
        foreach (var path in addedPaths)
        {
            var ms = library?.Where(m => m.Place.Equals(Stores.Norm(path), StringComparison.OrdinalIgnoreCase)).ToList() ?? [];
            placeReports.TryGetValue(Stores.Norm(path), out var r);
            var note = r?.State == "missing"
                ? "Drive not connected · models from the last look are hidden until it's back"
                : $"{Many(ms.Count, "model")} · {Bytes(ms.Sum(m => m.Bytes))}" + (ms.Count > 0 ? " · " + string.Join(", ", ms.Take(3).Select(m => m.Title)) : "");
            added.Children.Add(Card(Split(
                Column(3, Text(path, 14, Ink), Text(note, 12.5, r?.State == "missing" ? Amber : Muted).Clamp(2)),
                Act("Remove", () =>
                {
                    SetLines("places", Lines("places").Where(p => !p.Equals(path, StringComparison.OrdinalIgnoreCase)));
                    SetLines("places-drives", Lines("places-drives").Where(p => !p.Equals(path, StringComparison.OrdinalIgnoreCase)));
                    placeReports.Remove(Stores.Norm(path));
                    _ = ScanLibrary();
                    Draw();
                })
            ), 14));
        }
        main.Children.Add(added);

        // Found by itself
        var auto = Column(10, SectionTitle("Found by itself", Label($"Fixed drives {string.Join(" and ", fixedDrives)} · 4 levels deep, system folders skipped", Muted)));
        foreach (var p in modelPlaces.Where(p => p.Auto && p.Kind != PlaceKind.Library))
        {
            var ms = library?.Where(m => m.Place.Equals(p.Path, StringComparison.OrdinalIgnoreCase)).ToList() ?? [];
            var open = openPlaces.Contains(p.Path);
            var why = p.Why switch
            {
                "default" or "Unsloth Studio" or "LM Studio settings" or "system" => "",
                var w when w.StartsWith("found in ") => "",
                var w => $" ({w})",
            };
            var head = Split(
                Column(3, Text(p.Name, 14.5, Ink), Text(p.Path + why, 12.5, Muted)),
                Row(10, Text(ms.Count == 0 ? "Nothing yet" : $"{Many(ms.Count, "model")} · {Bytes(ms.Sum(m => m.Bytes))}", 13, Soft),
                    IconButton(open ? "\uE70E" : "\uE70D", open ? "Hide what it found" : "Show what it found", () => { if (!openPlaces.Remove(p.Path)) openPlaces.Add(p.Path); Draw(); }),
                    Act("Hide", () =>
                    {
                        SetLines("places-hidden", Lines("places-hidden").Append(p.Path));
                        _ = ScanLibrary();
                        Draw();
                    }))
            );
            var card = Column(8, head);
            if (open)
            {
                if (ms.Count > 0)
                    card.Children.Add(Text(string.Join(" · ", ms.Select(m => m.Title)), 13, Soft));
                var how = p.Kind switch
                {
                    PlaceKind.Ollama => "Read from Ollama's manifests; each name points at its weight file in blobs. Nothing is copied or moved.",
                    PlaceKind.LMStudio when p.Why == "LM Studio settings" => "The folder named in LM Studio's own settings.",
                    PlaceKind.HuggingFace => "Hugging Face's download cache, read where it is.",
                    PlaceKind.Unsloth => "Unsloth Studio's exports, and unsloth repos in the Hugging Face cache.",
                    _ => "",
                };
                if (how.Length > 0)
                    card.Children.Add(Text(how, 12.5, Muted));
            }
            auto.Children.Add(Card(card, 14));
        }
        main.Children.Add(auto);

        // Also seen while looking
        var dismissed = Lines("places-dismissed");
        var suggestions = seenFolders.Where(s => !dismissed.Contains(s.Path, StringComparer.OrdinalIgnoreCase) && !Lines("places").Contains(s.Path, StringComparer.OrdinalIgnoreCase)).ToList();
        if (suggestions.Count > 0)
        {
            var seen = Column(10, SectionTitle("Also seen while looking"));
            foreach (var s in suggestions)
                seen.Children.Add(Card(Split(
                    Text($"{s.Path} has {Many(s.Files, "GGUF file")} ({Bytes(s.Bytes)}) that belong to no app", 13.5, Soft),
                    Row(
                        Act("Add " + s.Path, () => AddPlace(s.Path), true),
                        Act("Not now", () => { SetLines("places-dismissed", Lines("places-dismissed").Append(s.Path)); Draw(); })
                    )
                ), 14));
            main.Children.Add(seen);
        }

        // Hidden
        var hidden = Lines("places-hidden");
        if (hidden.Length > 0)
            main.Children.Add(Card(Column(8,
                Text($"Hidden: {Many(hidden.Length, "place")}", 13.5, Soft),
                Column(6, hidden.Select(h => (UIElement)Split(Text(h, 12.5, Muted), Act("Show again", () =>
                {
                    SetLines("places-hidden", Lines("places-hidden").Where(p => !p.Equals(h, StringComparison.OrdinalIgnoreCase)));
                    _ = ScanLibrary();
                    Draw();
                }))).ToArray())
            ), 14));

        var side = Column(
            12,
            Card(Column(8,
                Label("How looking works", Muted),
                Text("Each app's own folders first: its default, its environment variable, and the folder its settings name.", 13, Soft),
                Text("Then a shallow pass over every fixed drive for those apps' folders, skipping Windows, Program Files, recycle bins and code folders.", 13, Soft),
                Text("What it found is remembered. Next time only folders that changed are read again, so opening Models is instant.", 13, Soft),
                Text("USB and network drives are only searched when you add them.", 13, Soft))),
            Card(Column(8,
                Label("Hide vs remove", Muted),
                Text("Hide stops looking in a found place. Remove forgets a folder you added. Neither touches a file.", 13, Soft)))
        );
        return MainSide(main, side, 320);
    }
}

static class ElementExtensions
{
    public static T With<T>(this T element, Action<T> setup)
    {
        setup(element);
        return element;
    }
}
