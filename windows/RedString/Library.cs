using System.Diagnostics;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Newsroom;
using static RedString.Theme;

namespace RedString;

public sealed partial class DeskWindow
{
    sealed class Transfer(string repo, Weight weight)
    {
        public string Repo => repo;
        public Weight Weight => weight;
        public CancellationTokenSource Cancel { get; } = new();
        public long Done;
        public bool Running = true;
        public string Note = "Starting";
        long mark;
        long markTime = Environment.TickCount64;
        double speed;

        public void Update(long done)
        {
            var now = Environment.TickCount64;
            // Resumed bytes are hashed from disk and must not count as network speed.
            if (mark == 0 && done > 0)
            {
                mark = done;
                markTime = now;
            }
            if (now - markTime > 800)
            {
                var rate = (done - mark) * 1000d / (now - markTime);
                speed = speed == 0 ? rate : speed * .6 + rate * .4;
                mark = done;
                markTime = now;
            }
            Done = done;
            var eta = speed > 0 ? TimeSpan.FromSeconds((weight.Bytes - done) / speed) : default;
            Note =
                $"{Bytes(done)} of {Bytes(weight.Bytes)}"
                + (speed > 0 ? $"  ·  {Bytes(speed)}/s  ·  {Remaining(eta)} left" : "");
        }

        static string Remaining(TimeSpan t) =>
            t.TotalHours >= 1 ? $"{(int)t.TotalHours}h {t.Minutes}m"
            : t.TotalMinutes >= 1 ? $"{t.Minutes}m {t.Seconds}s"
            : $"{t.Seconds}s";
    }

    readonly List<Transfer> transfers = [];
    List<LocalModel>? library;
    string? libraryError;
    bool scanning;
    int modelTab;
    string libraryFilter = "";
    string hubQuery = "";
    string hubError = "";
    string hubHeading = "Popular GGUF releases";
    HubRepo[]? hubHits;
    string hubRepo = "";
    HubFiles? hubFiles;
    CancellationTokenSource? hubSearch;
    CancellationTokenSource? hubInspect;
    CancellationTokenSource? bench;
    string benchSystem = "You are a careful investigative editor.";
    string benchPrompt =
        "In three sentences, explain how to tell an allegation from an established fact.";
    string benchOutput = "";
    string benchStats = "";
    bool benchOpen;
    bool consoleOpen;
    Action? tabLive;

    // ---- Selection and scanning ----------------------------------------------------

    /// <summary>"auto" picks the projector stored beside the model, so switching models is safe.</summary>
    string ProjectorSetting(string model)
    {
        var choice = desk.Setting("projector:" + model, "auto");
        if (choice != "auto")
            return choice;
        return Models.ProjectorsFor(model).FirstOrDefault() ?? "";
    }

    async Task ScanLibrary()
    {
        if (scanning)
            return;
        scanning = true;
        libraryError = null;
        try
        {
            var imports = desk.Setting("imports")
                .Split('\n', StringSplitOptions.RemoveEmptyEntries)
                .Append(desk.Setting("model"))
                .Append(desk.Setting("embedding"))
                .Where(p => p.Length > 0)
                .ToArray();
            library = await Task.Run(() => models.Scan(imports));
        }
        catch (Exception e)
        {
            library ??= [];
            libraryError = e.Message;
        }
        finally
        {
            scanning = false;
        }
        if (section == ModelSection && !closing)
            Draw();
    }

    void UseModel(string path)
    {
        if (!Available())
            return;
        models.Stop();
        desk.Set("model", path);
        models.Projector = ProjectorSetting(path);
        Draw();
        Notify("Investigation model set", LocalModel.Clean(path));
    }

    /// <summary>Change an engine setting. The running model is stopped so it takes effect.</summary>
    bool Retune(string key, string value, Action apply)
    {
        if (!Available())
            return false;
        bool running = models.State != EngineState.Idle;
        models.Stop();
        desk.Set(key, value);
        apply();
        Report(running ? "Saved. The model was unloaded and will reload on next use." : "Saved.");
        return true;
    }

    long Needed(LocalModel m) => Hardware.Needed(m.Bytes, m.Info, models.Context, FileBytes(ProjectorSetting(m.Path)));

    // ---- Recommended settings (models.md 6.9, ui.md 11.3) ----------------------------

    static long FileBytes(string path) => path.Length > 0 && File.Exists(path) ? new FileInfo(path).Length : 0;

    /// <summary>Whether models run on a graphics card with memory of its own.</summary>
    bool OnGraphicsCard =>
        models.Backend != "cpu" && Machine.Current.GpuMemory > 0 && !Machine.Current.SharedMemory;

    Advisor.Setup Recommended(LocalModel m) =>
        Advisor.Tune(
            m.Bytes,
            m.Info,
            FileBytes(Models.ProjectorsFor(m.Path).FirstOrDefault() ?? ""),
            OnGraphicsCard,
            Machine.Current.GpuMemory,
            Machine.Current.Ram
        );

    /// <summary>The picture reader a recommendation turns on: the one beside the model, or none.</summary>
    static string RecommendedProjector(string model, Advisor.Setup s) =>
        s.Pictures ? Models.ProjectorsFor(model).FirstOrDefault() ?? "" : "";

    /// <summary>The settings that differ from the recommendation, named as the summary line names them.</summary>
    List<string> Differences(LocalModel m, Advisor.Setup s)
    {
        var differ = new List<string>();
        if (models.Context != s.Context)
            differ.Add("context window");
        if (models.Backend != "cpu" && models.GpuLayers != s.GpuLayers)
            differ.Add("GPU offload");
        if (ProjectorSetting(m.Path) != RecommendedProjector(m.Path, s))
            differ.Add("vision / audio");
        return differ;
    }

    /// <summary>Applies every recommended setting at once. The running model is stopped so they take effect.</summary>
    bool UseRecommended(LocalModel m, Advisor.Setup s)
    {
        if (!Available())
            return false;
        models.Stop();
        desk.Set("context", s.Context.ToString());
        models.Context = s.Context;
        if (models.Backend != "cpu")
        {
            desk.Set("gpu-layers", s.GpuLayers?.ToString() ?? "");
            models.GpuLayers = s.GpuLayers;
        }
        desk.Set("projector:" + m.Path, s.Pictures || Models.ProjectorsFor(m.Path).Length == 0 ? "auto" : "");
        models.Projector = ProjectorSetting(m.Path);
        desk.Set("tuned:" + m.Path, "recommended");
        Report("Set up for this PC.");
        return true;
    }

    /// <summary>
    /// The set-up note above the settings (ui.md 11.3): nothing when the settings are the recommended
    /// ones; a banner offering them until the editor chooses their own; then a line saying which
    /// settings are their own, with a way back.
    /// </summary>
    UIElement? SetUpNote(LocalModel m)
    {
        if (m.IsEmbedding)
            return null;
        var s = Recommended(m);
        var differ = Differences(m, s);
        if (differ.Count == 0)
            return null;
        if (desk.Setting("tuned:" + m.Path) == "own")
            return Split(
                Row(6, Text("Custom settings", 13.5, Amber), Text($"· {string.Join(", ", differ)} changed", 13, Muted)),
                Act("Back to recommended", () =>
                {
                    if (UseRecommended(m, s))
                        Draw();
                })
            );
        var reader = RecommendedProjector(m.Path, s);
        var chips = Flow(
            6,
            Chip($"{s.Context:N0}-token context", Soft),
            Chip(
                models.Backend == "cpu" ? "Runs on the processor"
                    : s.GpuLayers == 999 ? "All layers on the GPU"
                    : "Automatic GPU offload",
                Soft
            )
        );
        if (s.Pictures)
            chips.Children.Add(Chip("Reads pictures", Blue));
        bool gpu = models.Backend != "cpu";
        var need = Advisor.Needed(m.Bytes, m.Info, s.Context, FileBytes(reader));
        var total = Math.Max(1, gpu ? Machine.Current.GpuMemory : Machine.Current.Ram);
        var use = Act(
            "Use these and load",
            async () =>
            {
                if (!UseRecommended(m, s))
                    return;
                Draw();
                await Work(async ct =>
                {
                    var clock = Stopwatch.StartNew();
                    await models.Ready(m.Path, Report, ct);
                    Report($"Model loaded in {clock.Elapsed.TotalSeconds:0.0} s.");
                });
            },
            true,
            ""
        );
        var own = Act("Choose my own", () =>
        {
            desk.Set("tuned:" + m.Path, "own");
            Draw();
        });
        use.HorizontalAlignment = own.HorizontalAlignment = HorizontalAlignment.Stretch;
        var actions = Column(8, use, own);
        actions.Width = 200;
        return new Border
        {
            Background = Hex(0x241C12),
            BorderBrush = Hex(0x6B4A1E),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(8),
            Padding = new Thickness(16, 12, 16, 12),
            MaxWidth = 720,
            HorizontalAlignment = HorizontalAlignment.Left,
            Child = Split(
                Column(
                    8,
                    Row(8, Glyph("", 15, Amber), Head("Set up for this PC", 18)),
                    chips,
                    Text(
                        $"About {Bytes(need)} of {Bytes(total)} {(gpu ? "GPU memory" : "system memory")}"
                            + (s.Pictures ? ", with pictures" : "") + ".",
                        12.5,
                        Soft
                    )
                ),
                actions,
                20
            ),
        };
    }

    /// <summary>The line under a setting: recommended, or what is recommended and a way to use it.</summary>
    static UIElement Mark(ComboBox box, bool recommended, string value, Action use)
    {
        if (recommended)
            return Row(6, Glyph("", 12, Green), Text("Recommended for this PC", 12.5, Green));
        box.BorderBrush = Amber;
        var link = new HyperlinkButton
        {
            Content = "Use it",
            Padding = new Thickness(0),
            FontSize = 12.5,
            Foreground = Red,
        };
        link.Click += (_, _) => use();
        return Row(4, Text($"Recommended: {value} ·", 12.5, Muted), link);
    }

    static (string Text, Brush Tone) Verdict(Fit fit) =>
        fit switch
        {
            Fit.Gpu => ("Fits on GPU", Green),
            Fit.Shared => ("GPU + RAM", Amber),
            Fit.Cpu => ("Runs on CPU", Blue),
            _ => ("Too large", Red),
        };

    Border FitChip(long needed)
    {
        var (text, tone) = Verdict(Hardware.Judge(needed, models.Backend));
        var chip = Chip(text, tone, true);
        ToolTipService.SetToolTip(
            chip,
            $"Estimated {Bytes(needed)} in memory at a {models.Context:N0}-token context."
        );
        return chip;
    }

    // ---- Page ----------------------------------------------------------------------

    UIElement ModelPage()
    {
        if (library == null)
            _ = ScanLibrary();
        tabLive = null;
        modelTab = Math.Clamp(modelTab, 0, 2);
        var hero = new ContentControl
        {
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            IsTabStop = false,
        };
        var queue = Column(10);
        var body = new ContentControl
        {
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            IsTabStop = false,
        };
        var tabs = new SelectorBar();
        foreach (
            var (title, icon) in new[]
            {
                ("Recommended", ""),
                ("Library", ""),
                ("Discover", ""),
            }
        )
            tabs.Items.Add(
                new SelectorBarItem { Text = title, Icon = new FontIcon { Glyph = icon } }
            );
        void Show()
        {
            tabLive = null;
            body.Content = modelTab switch { 1 => LibraryTab(), 2 => DiscoverTab(), _ => RecommendedTab() };
        }
        tabs.SelectedItem = tabs.Items[modelTab];
        tabs.SelectionChanged += (_, _) =>
        {
            modelTab = tabs.Items.IndexOf(tabs.SelectedItem);
            Show();
        };
        (EngineState, string, bool) shown = default;
        void Hero()
        {
            var now = (models.State, desk.Setting("model"), active != null || bench != null);
            if (hero.Content != null && now == shown)
                return;
            shown = now;
            hero.Content = ModelHero();
        }
        var (tryIt, syncBench) = TryIt();
        var (output, syncConsole) = RuntimeOutput();
        Hero();
        Transfers(queue);
        Show();
        live = () =>
        {
            Hero();
            Transfers(queue);
            syncBench();
            syncConsole();
            tabLive?.Invoke();
        };
        return Sheet(hero, HardwareStrip(), Column(8, tryIt, output), queue, tabs, body);
    }

    UIElement ModelHero()
    {
        var path = desk.Setting("model");
        var model = library?.FirstOrDefault(m =>
            m.Path.Equals(path, StringComparison.OrdinalIgnoreCase)
        );
        bool present = File.Exists(path);
        var (tone, state) = models.State switch
        {
            EngineState.Ready when models.LoadedModel == path => (Green, "Loaded and ready"),
            EngineState.Loading => (Amber, "Loading"),
            _ when present => (Amber, "Standby · loads on first use"),
            _ => (Red, "No model selected"),
        };
        var stack = Column(
            10,
            Row(8, Dot(tone), Label("Investigation model · " + state, tone)),
            Head(present ? LocalModel.Clean(path) : "Pick a model to start", 34).Clamp(2)
        );
        stack.MaxWidth = 720;
        stack.HorizontalAlignment = HorizontalAlignment.Left;
        if (!present)
        {
            var intro = Text(
                "Investigations run entirely on this PC. See the picks for this PC below, choose one of your own weights, or find one on Discover.",
                14,
                Soft
            );
            intro.MaxWidth = 400;
            intro.HorizontalAlignment = HorizontalAlignment.Left;
            stack.Children.Add(intro);
            stack.Children.Add(
                Row(
                    Act(
                        "See picks for this PC",
                        () =>
                        {
                            modelTab = 0;
                            Draw();
                        },
                        true
                    ),
                    Act("Choose a GGUF file…", ImportModel)
                )
            );
            return Banner(processor, stack, 200);
        }
        if (model != null)
        {
            var needed = Needed(model);
            var chips = Flow(6);
            foreach (
                var fact in new[]
                {
                    model.Info?.Architecture ?? "",
                    model.Info?.SizeLabel ?? "",
                    model.Quant,
                    Bytes(model.Bytes),
                    model.Info is { ContextLength: > 0 } info
                        ? Short(info.ContextLength) + " max context"
                        : "",
                    models.Projector.Length > 0 ? "Vision / audio" : "",
                }
            )
                if (fact.Length > 0)
                    chips.Children.Add(Chip(fact, Soft));
            stack.Children.Add(chips);
            stack.Children.Add(MemoryMeter(model, needed));
            if (model.Info is { HasChatTemplate: false })
                stack.Children.Add(
                    Text(
                        "This weight has no chat template. Investigations need an instruction-tuned model.",
                        13,
                        Amber
                    )
                );
            if (model.IsEmbedding)
                stack.Children.Add(
                    Text(
                        "This is an embedding model. It can't write; choose a chat model instead.",
                        13,
                        Red
                    )
                );
        }
        else
            stack.Children.Add(Text(scanning ? "Reading model details…" : path, 13, Muted));
        bool busy = active != null || bench != null;
        Button primary;
        if (models.State == EngineState.Ready)
        {
            primary = Act(
                "Unload",
                () =>
                {
                    if (Available())
                        models.Stop();
                },
                icon: ""
            );
        }
        else
        {
            primary = Job(
                models.State == EngineState.Loading ? "Loading…" : "Load model",
                async ct =>
                {
                    var clock = Stopwatch.StartNew();
                    await models.Ready(desk.Setting("model"), Report, ct);
                    Report($"Model loaded in {clock.Elapsed.TotalSeconds:0.0} s.");
                },
                true,
                ""
            );
        }
        primary.IsEnabled = !busy;
        if (model != null && SetUpNote(model) is { } note)
            stack.Children.Add(note);
        stack.Children.Add(InferenceSettings());
        if (Models.GpuProblem.Length > 0)
            stack.Children.Add(Text(Models.GpuProblem, 13, Amber));
        stack.Children.Add(primary);
        return Banner(processor, stack, 220);
    }

    /// <summary>How much of the GPU (or RAM) the model will occupy.</summary>
    UIElement MemoryMeter(LocalModel model, long needed)
    {
        bool gpu = models.Backend != "cpu";
        var total = Math.Max(1, gpu ? Machine.Current.GpuMemory : Machine.Current.Ram);
        var (verdict, tone) = Verdict(Hardware.Judge(needed, models.Backend));
        var reader = FileBytes(ProjectorSetting(model.Path));
        var weights = Math.Min(1, model.Bytes / (double)total);
        var working = Math.Min(1 - weights, (needed - model.Bytes - reader) / (double)total);
        var pictures = Math.Min(1 - weights - working, reader / (double)total);
        var bar = new Grid { Height = 8, CornerRadius = new CornerRadius(4), Background = Edge };
        foreach (
            var (share, brush) in new (double, Brush)[]
            {
                (weights, tone),
                (working, new SolidColorBrush(((SolidColorBrush)tone).Color) { Opacity = .45 }),
                (pictures, Blue),
                (Math.Max(0, 1 - weights - working - pictures), Clear),
            }
        )
        {
            bar.ColumnDefinitions.Add(new() { Width = new GridLength(share, GridUnitType.Star) });
            var piece = new Border { Background = brush };
            Grid.SetColumn(piece, bar.ColumnDefinitions.Count - 1);
            bar.Children.Add(piece);
        }
        var place = gpu ? "GPU memory" : "system memory";
        var meter = Column(
            5,
            bar,
            Split(
                Text(
                    $"About {Bytes(needed)} of {Bytes(total)} {place} at {models.Context:N0} tokens"
                        + (reader > 0 ? ", with pictures" : ""),
                    12.5,
                    Soft
                ),
                Label(verdict, tone)
            )
        );
        meter.MaxWidth = 560;
        meter.HorizontalAlignment = HorizontalAlignment.Left;
        bar.MinWidth = 460;
        return meter;
    }

    // ---- Library tab ---------------------------------------------------------------

    UIElement LibraryTab()
    {
        if (library == null)
            return Card(
                Row(12, new ProgressRing { Width = 20, Height = 20 }, Text("Looking for models…"))
            );
        var filter = new TextBox
        {
            PlaceholderText = "Filter by name, publisher or architecture",
            Text = libraryFilter,
        };
        AutomationProperties.SetName(filter, "Filter models");
        var tools = Split(
            filter,
            Row(
                Act("Add GGUF file…", ImportModel, icon: ""),
                IconButton("", "Rescan disk", () => _ = ScanLibrary())
            )
        );
        var chat = Column(8);
        var embeddings = Column(8);
        var chatTitle = new ContentControl
        {
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            IsTabStop = false,
        };
        var embedTitle = new ContentControl
        {
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            IsTabStop = false,
        };
        void Fill()
        {
            chat.Children.Clear();
            embeddings.Children.Clear();
            var current = desk.Setting("model");
            var rows = library!
                .Where(m =>
                    (m.Title + " " + m.Publisher + " " + m.Info?.Architecture).Contains(
                        libraryFilter.Trim(),
                        StringComparison.OrdinalIgnoreCase
                    )
                )
                .OrderByDescending(m => m.Path == current)
                .ThenBy(m => m.Title, StringComparer.OrdinalIgnoreCase)
                .ToArray();
            foreach (var m in rows)
                (m.IsEmbedding ? embeddings : chat).Children.Add(ModelRow(m));
            chatTitle.Content = SectionTitle(
                "Chat models",
                Label(
                    $"{chat.Children.Count} · {Bytes(rows.Where(m => !m.IsEmbedding).Sum(m => m.Bytes))}"
                )
            );
            embedTitle.Content = SectionTitle(
                "Embedding models",
                Label(embeddings.Children.Count.ToString())
            );
            if (chat.Children.Count == 0)
                chat.Children.Add(
                    library!.Count == 0
                        ? Empty(
                            "",
                            "No local models yet",
                            "Download a weight from Hugging Face, or add a GGUF you already have.",
                            Act(
                                "Discover models",
                                () =>
                                {
                                    modelTab = 2;
                                    Draw();
                                },
                                true
                            )
                        )
                        : Text("No chat models match.", 14, Muted)
                );
            if (embeddings.Children.Count == 0)
                embeddings.Children.Add(
                    Text(
                        "None found. Semantic retrieval is optional; search Discover for “embedding” to add one.",
                        13.5,
                        Muted
                    )
                );
        }
        filter.TextChanged += (_, _) =>
        {
            libraryFilter = filter.Text;
            Fill();
        };
        Fill();
        var panel = Column(14, tools);
        if (libraryError != null)
            panel.Children.Add(Text(libraryError, 13, Red));
        panel.Children.Add(chatTitle);
        panel.Children.Add(chat);
        panel.Children.Add(embedTitle);
        panel.Children.Add(embeddings);
        return panel;
    }

    UIElement ModelRow(LocalModel m)
    {
        bool embedding = m.IsEmbedding;
        bool current = desk.Setting(embedding ? "embedding" : "model") == m.Path;
        var title = Head(m.Title, 17).Clamp(2);
        var facts = Flow(6);
        if (current)
            facts.Children.Add(Chip("In use", Red, true));
        foreach (var fact in new[] { m.Info?.Architecture ?? "", m.Info?.SizeLabel ?? "", m.Quant })
            if (fact.Length > 0)
                facts.Children.Add(Chip(fact));
        if (m.Projectors.Length > 0)
            facts.Children.Add(Chip("Vision / audio", Blue));
        if (m.Info == null)
            facts.Children.Add(Chip("Unreadable header", Amber));
        else if (!embedding && !m.Info.HasChatTemplate)
            facts.Children.Add(Chip("No chat template", Amber));
        var origin = Text(
            (m.Publisher.Length > 0 ? m.Publisher + "  ·  " : "") + m.Origin,
            12.5,
            Muted
        );
        var size = Column(5, Head(Bytes(m.Bytes), 16), FitChip(Needed(m)));
        size.Width = 118;
        foreach (FrameworkElement child in size.Children)
            child.HorizontalAlignment = HorizontalAlignment.Right;
        Button use;
        if (current && embedding)
            use = Act(
                "Turn off",
                () =>
                {
                    desk.Set("embedding", "");
                    Draw();
                }
            );
        else if (current)
        {
            use = Act("Selected", () => { });
            use.IsEnabled = false;
        }
        else
            use = Act(
                "Use",
                () =>
                {
                    if (!embedding)
                    {
                        UseModel(m.Path);
                        return;
                    }
                    desk.Set("embedding", m.Path);
                    Draw();
                    Notify("Semantic retrieval on", m.Title);
                }
            );
        use.MinWidth = 88;
        AutomationProperties.SetName(use, use.Content + " " + m.Title);
        var menu = new MenuFlyout();
        void Item(string text, string icon, Action action)
        {
            var item = new MenuFlyoutItem { Text = text, Icon = new FontIcon { Glyph = icon } };
            item.Click += (_, _) => Try(action);
            menu.Items.Add(item);
        }
        Item(
            "Show in File Explorer",
            "",
            () => Process.Start("explorer.exe", $"/select,\"{m.Path}\"")
        );
        Item(
            "Copy path",
            "",
            () =>
            {
                var data = new Windows.ApplicationModel.DataTransfer.DataPackage();
                data.SetText(m.Path);
                Windows.ApplicationModel.DataTransfer.Clipboard.SetContent(data);
                Report("Path copied.");
            }
        );
        if (m.Managed)
            Item("Delete download…", "", () => DeleteModel(m));
        else if (m.Origin == "Imported")
            Item("Remove from list", "", () => ForgetModel(m));
        var more = IconButton("", "More for " + m.Title, () => { });
        more.Flyout = menu;
        var row = Split(
            Column(6, title, facts, origin),
            Row(14, size, use, more),
            16
        );
        var card = current ? (FrameworkElement)Spine(row, Yarn) : Card(row);
        ToolTipService.SetToolTip(title, m.Path);
        return card;
    }

    async void ImportModel()
    {
        try
        {
            var file = await Pick(".gguf");
            if (file == null)
                return;
            if (Gguf.Read(file.Path) == null)
                throw new InvalidDataException("That file is not a readable GGUF model.");
            var imports = desk.Setting("imports")
                .Split('\n', StringSplitOptions.RemoveEmptyEntries)
                .Append(file.Path)
                .Distinct(StringComparer.OrdinalIgnoreCase);
            desk.Set("imports", string.Join("\n", imports));
            library = null;
            if (Gguf.Read(file.Path) is { IsEmbedding: true })
            {
                desk.Set("embedding", file.Path);
                Draw();
                Notify("Semantic retrieval on", file.Name);
            }
            else
                UseModel(file.Path);
        }
        catch (Exception e)
        {
            Fail(e);
        }
    }

    void ForgetModel(LocalModel m)
    {
        if (desk.Setting("model") == m.Path)
        {
            if (!Available())
                return;
            models.Stop();
            desk.Set("model", "");
        }
        if (desk.Setting("embedding") == m.Path)
            desk.Set("embedding", "");
        desk.Set(
            "imports",
            string.Join(
                "\n",
                desk.Setting("imports")
                    .Split('\n', StringSplitOptions.RemoveEmptyEntries)
                    .Where(p => !p.Equals(m.Path, StringComparison.OrdinalIgnoreCase))
            )
        );
        library?.Remove(m);
        Draw();
    }

    async void DeleteModel(LocalModel m)
    {
        try
        {
            if (
                !Available()
                || !await Confirm(
                    "Delete " + m.Title + "?",
                    $"This permanently removes {Bytes(m.Bytes)} from disk. You can download it again later.",
                    "Delete"
                )
                || !Available()
            )
                return;
            models.Delete(m);
            if (desk.Setting("model") == m.Path)
                desk.Set("model", "");
            if (desk.Setting("embedding") == m.Path)
                desk.Set("embedding", "");
            library?.Remove(m);
            Draw();
            Notify("Deleted", $"{Bytes(m.Bytes)} freed.");
        }
        catch (Exception e)
        {
            Fail(e);
        }
    }

    // ---- Discover tab --------------------------------------------------------------

    UIElement DiscoverTab()
    {
        var query = new AutoSuggestBox
        {
            PlaceholderText = "Search Hugging Face: model, publisher or repository",
            QueryIcon = new SymbolIcon(Symbol.Find),
            Text = hubQuery,
        };
        AutomationProperties.SetName(query, "Search Hugging Face");
        var results = Column(6);
        var details = Column(10);
        var ring = new ProgressRing
        {
            Width = 18,
            Height = 18,
            IsActive = false,
        };
        var title = Head(hubHeading, 17);

        void ShowResults()
        {
            title.Text = hubHeading;
            results.Children.Clear();
            if (hubError.Length > 0)
                results.Children.Add(
                    Card(
                        Column(
                            Text(hubError, 13.5, Red),
                            Act("Try again", () => _ = Search(hubQuery))
                        )
                    )
                );
            else if (hubHits is { Length: 0 })
                results.Children.Add(Text("No GGUF repositories match.", 14, Muted));
            foreach (var hit in hubHits ?? [])
            {
                var slash = hit.Id.IndexOf('/');
                bool chosen = hit.Id == hubRepo;
                var tile = Tile(
                    Column(
                        3,
                        Text(hit.Id[..Math.Max(0, slash)], 12, Muted),
                        Head(hit.Id[(slash + 1)..], 15).Clamp(2),
                        Text(
                            $"↓ {Short(hit.Downloads)}   ♥ {Short(hit.Likes)}"
                                + (hit.Updated.Length > 0 ? "   " + Ago(hit.Updated) : ""),
                            12,
                            Muted
                        )
                    ),
                    hit.Id,
                    () => _ = Inspect(hit.Id),
                    chosen ? Hex(0x2B1B17) : null,
                    chosen ? Hex(0x2B1B17) : null,
                    chosen ? Yarn : null
                );
                results.Children.Add(tile);
            }
        }

        void ShowDetails()
        {
            details.Children.Clear();
            if (hubRepo.Length == 0)
            {
                details.Children.Add(
                    Empty(
                        "",
                        "Choose a repository",
                        "Its quantizations appear here with download size and whether each one fits this PC."
                    )
                );
                return;
            }
            var link = IconButton(
                "",
                "Open on Hugging Face",
                () => Open("https://huggingface.co/" + hubRepo)
            );
            details.Children.Add(
                Split(
                    Column(
                        2,
                        Label(hubRepo[..hubRepo.IndexOf('/')]),
                        Head(hubRepo[(hubRepo.IndexOf('/') + 1)..], 21)
                    ),
                    link
                )
            );
            if (hubFiles == null)
            {
                details.Children.Add(
                    Row(10, new ProgressRing { Width = 18, Height = 18 }, Text("Reading weights…"))
                );
                return;
            }
            if (hubFiles.Weights.Length == 0)
            {
                details.Children.Add(Text("No complete GGUF weights here.", 14, Muted));
                return;
            }
            CheckBox? vision = null;
            if (hubFiles.Projectors.Length > 0)
            {
                var projector =
                    hubFiles.Projectors.FirstOrDefault(p => p.Quant is "F16" or "Q8_0" or "BF16")
                    ?? hubFiles.Projectors[0];
                vision = new CheckBox
                {
                    Content = $"Include vision / audio projector (+{Bytes(projector.Bytes)})",
                    IsChecked = true,
                    Tag = projector,
                };
                details.Children.Add(vision);
            }
            // The largest mainstream quant that stays on the GPU (or a modest RAM share).
            var best =
                hubFiles.Weights.LastOrDefault(w =>
                    Hardware.Judge(Hardware.Needed(w.Bytes, null, models.Context), models.Backend)
                        is Fit.Gpu
                )
                ?? hubFiles.Weights.FirstOrDefault(w => w.Quant == "Q4_K_M");
            foreach (var w in hubFiles.Weights)
            {
                var needed = Hardware.Needed(w.Bytes, null, models.Context);
                var fit = Hardware.Judge(needed, models.Backend);
                var quant = w.Quant.Length > 0 ? w.Quant : LocalModel.Clean(w.Name);
                var name = Row(8, Head(quant, 16));
                if (ReferenceEquals(w, best))
                    name.Children.Add(Chip("Best fit", Green, true));
                if (w.Parts.Length > 1)
                    name.Children.Add(Chip(w.Parts.Length + " parts"));
                bool have =
                    library?.Any(m =>
                        m.Bytes == w.Bytes
                        && m.Title == LocalModel.Clean(w.Parts[0].Name.Split('/')[^1])
                    ) == true;
                bool running = transfers.Any(t =>
                    t.Running && t.Repo == hubRepo && t.Weight.Name == w.Name
                );
                var button = Act(
                    have ? "On this PC" : running ? "Downloading" : "Download",
                    () => _ = Fetch(hubRepo, w, vision?.IsChecked == true ? (Weight)vision.Tag : null),
                    ReferenceEquals(w, best) && !have,
                    have ? "" : ""
                );
                AutomationProperties.SetName(button, button.Name + "Download " + quant);
                button.IsEnabled = !have && !running && fit != Fit.TooLarge;
                details.Children.Add(
                    Card(
                        Split(
                            Column(5, name, Row(8, Text(Bytes(w.Bytes), 13, Soft), FitChip(needed))),
                            button
                        ),
                        12
                    )
                );
            }
        }

        async Task Search(string term)
        {
            hubSearch?.Cancel();
            var mine = hubSearch = new();
            hubQuery = term;
            hubError = "";
            ring.IsActive = true;
            try
            {
                var hits = await Models.Search(term, mine.Token);
                hubHits = hits;
                hubHeading =
                    term.Trim().Length == 0
                        ? "Popular GGUF releases"
                        : $"{hits.Length} results for “{term.Trim()}”";
            }
            catch (OperationCanceledException) when (mine.IsCancellationRequested)
            {
                return;
            }
            catch (Exception e)
            {
                hubHits = null;
                hubError = "Couldn't reach Hugging Face. " + e.GetBaseException().Message;
            }
            finally
            {
                if (ReferenceEquals(mine, hubSearch))
                    ring.IsActive = false;
            }
            ShowResults();
        }

        async Task Inspect(string repo)
        {
            hubInspect?.Cancel();
            var mine = hubInspect = new();
            hubRepo = repo;
            hubFiles = null;
            ShowResults();
            ShowDetails();
            try
            {
                hubFiles = await Models.Files(repo, mine.Token);
                ShowDetails();
            }
            catch (OperationCanceledException) when (mine.IsCancellationRequested) { }
            catch (Exception e)
            {
                hubRepo = "";
                ShowResults();
                ShowDetails();
                Fail(e);
            }
        }

        query.QuerySubmitted += (_, _) => _ = Search(query.Text);
        var quick = Flow(6, Label("Try"));
        foreach (
            var name in new[] { "unsloth", "bartowski", "ggml-org", "LiquidAI", "Qwen", "embedding" }
        )
        {
            var b = Act(
                name,
                () =>
                {
                    query.Text = name;
                    _ = Search(name);
                }
            );
            b.Padding = new Thickness(9, 2, 9, 3);
            b.FontSize = 12.5;
            quick.Children.Add(b);
        }
        ShowResults();
        ShowDetails();
        if (hubHits == null && hubError.Length == 0)
            _ = Search(hubQuery);
        var counts = (transfers.Count(t => t.Running), library?.Count);
        tabLive = () =>
        {
            var now = (transfers.Count(t => t.Running), library?.Count);
            if (now == counts)
                return;
            counts = now;
            ShowDetails();
        };
        // Results scroll on their own so the chosen repository stays in view.
        var left = Column(
            10,
            Split(title, ring),
            new ScrollViewer
            {
                Content = results,
                MaxHeight = 620,
                Padding = new Thickness(0, 0, 14, 0),
            }
        );
        return Column(14, query, quick, MainSide(left, details, 540, true));
    }

    /// <summary>Downloads run beside everything else, so research is never blocked by one.</summary>
    async Task Fetch(string repo, Weight weight, Weight? projector, bool useNow = false)
    {
        if (transfers.Any(t => t.Running && t.Repo == repo && t.Weight.Name == weight.Name))
            return;
        var bundle =
            projector == null ? weight : weight with { Parts = [.. weight.Parts, projector.Parts[0]] };
        var transfer = new Transfer(repo, bundle);
        transfers.RemoveAll(t => !t.Running && t.Repo == repo && t.Weight.Name == weight.Name);
        transfers.Insert(0, transfer);
        DrawRail();
        live?.Invoke();
        try
        {
            var path = await models.Install(
                repo,
                bundle,
                p =>
                {
                    transfer.Update(p.Done);
                    QueueRefresh();
                },
                transfer.Cancel.Token
            );
            transfers.Remove(transfer);
            transfer.Running = false;
            if (closing)
                return;
            var embed = Gguf.Read(path) is { IsEmbedding: true };
            if (useNow && !embed && active == null && bench == null)
            {
                UseModel(path);
                library = null;
                await ScanLibrary();
                return;
            }
            var use = Act(
                "Use it now",
                () =>
                {
                    toast.IsOpen = false;
                    if (embed)
                    {
                        desk.Set("embedding", path);
                        Draw();
                    }
                    else
                        UseModel(path);
                }
            );
            Notify(
                "Download verified",
                LocalModel.Clean(path),
                InfoBarSeverity.Success,
                use
            );
            library = null;
            await ScanLibrary();
        }
        catch (OperationCanceledException)
        {
            transfer.Note = "Paused. Resume picks up where it stopped.";
        }
        catch (Exception e)
        {
            transfer.Note = e.GetBaseException().Message;
            Fail(e);
        }
        finally
        {
            transfer.Running = false;
            if (!closing)
            {
                DrawRail();
                live?.Invoke();
            }
        }
    }

    readonly Dictionary<Transfer, (ProgressBar Bar, TextBlock Note, bool Running)> transferRows = [];

    /// <summary>Rebuild rows only when the set changes; otherwise update in place.</summary>
    void Transfers(StackPanel panel)
    {
        bool same =
            panel.Children.Count == transfers.Count
            && transfers.All(t =>
                transferRows.TryGetValue(t, out var row) && row.Running == t.Running
            );
        if (!same || panel.Tag == null)
        {
            panel.Tag = "built";
            panel.Children.Clear();
            transferRows.Clear();
            foreach (var t in transfers)
            {
                var bar = new ProgressBar { Maximum = 100 };
                var note = Text("", 12.5, Muted);
                Button action = t.Running
                    ? Act("Pause", () => t.Cancel.Cancel())
                    : Act("Resume", () => _ = Resume(t));
                var buttons = Row(action);
                if (!t.Running)
                    buttons.Children.Add(
                        IconButton(
                            "",
                            "Dismiss",
                            () =>
                            {
                                transfers.Remove(t);
                                live?.Invoke();
                            }
                        )
                    );
                transferRows[t] = (bar, note, t.Running);
                panel.Children.Add(
                    Card(
                        Split(
                            Column(
                                6,
                                Head(LocalModel.Clean(t.Weight.Name.Split('/')[^1]), 15).Clamp(1),
                                bar,
                                note
                            ),
                            buttons,
                            18
                        ),
                        13
                    )
                );
            }
        }
        panel.Visibility = transfers.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        foreach (var (t, row) in transferRows)
        {
            row.Bar.Value = 100d * t.Done / Math.Max(1, t.Weight.Bytes);
            row.Bar.ShowPaused = !t.Running;
            row.Note.Text = t.Note;
        }
    }

    Task Resume(Transfer t) => Fetch(t.Repo, t.Weight, null);

    // ---- Settings, bench and runtime output -----------------------------------------

    /// <summary>Context, GPU offload and projector, shown under the selected model.</summary>
    UIElement InferenceSettings()
    {
        var model = desk.Setting("model");
        var max = (int)(
            library?.FirstOrDefault(m => m.Path == model)?.Info?.ContextLength ?? 0
        );
        var sizes = new[] { 4096, 8192, 16384, 32768, 65536, 131072 };
        var context = new ComboBox
        {
            Header = "Context window",
            MinWidth = 180,
            ItemsSource = sizes
                .Select(s => $"{s:N0} tokens" + (max > 0 && s > max ? " (over limit)" : ""))
                .ToArray(),
            SelectedIndex = Array.IndexOf(sizes, models.Context),
        };
        ToolTipService.SetToolTip(
            context,
            "A larger context lets the investigator hold more evidence, and uses more memory."
        );
        context.SelectionChanged += (_, _) =>
        {
            if (context.SelectedIndex < 0 || sizes[context.SelectedIndex] == models.Context)
                return;
            var size = sizes[context.SelectedIndex];
            if (Retune("context", size.ToString(), () => models.Context = size))
            {
                desk.Set("tuned:" + model, "own");
                Draw();
            }
        };

        var layerOptions = new (string Name, int? Value)[]
        {
            ("Automatic", null),
            ("All layers", 999),
            ("32 layers", 32),
            ("16 layers", 16),
            ("None", 0),
        };
        var offload = new ComboBox
        {
            Header = "GPU offload",
            MinWidth = 150,
            ItemsSource = layerOptions.Select(o => o.Name).ToArray(),
            SelectedIndex = Math.Max(
                0,
                Array.FindIndex(layerOptions, o => o.Value == models.GpuLayers)
            ),
            IsEnabled = models.Backend != "cpu",
        };
        offload.SelectionChanged += (_, _) =>
        {
            if (
                offload.SelectedIndex < 0
                || layerOptions[offload.SelectedIndex].Value == models.GpuLayers
            )
                return;
            var value = layerOptions[offload.SelectedIndex].Value;
            if (Retune("gpu-layers", value?.ToString() ?? "", () => models.GpuLayers = value))
            {
                desk.Set("tuned:" + model, "own");
                Draw();
            }
        };

        var siblings = Models.ProjectorsFor(model);
        var choice = desk.Setting("projector:" + model, "auto");
        var custom = choice is "auto" or "" || siblings.Contains(choice) ? null : choice;
        var paths = new List<string> { "auto", "" };
        paths.AddRange(siblings);
        if (custom != null)
            paths.Add(custom);
        paths.Add("browse");
        var projector = new ComboBox
        {
            Header = "Vision / audio",
            MinWidth = 180,
            MaxWidth = 300,
            ItemsSource = paths
                .Select(p =>
                    p == "auto"
                        ? siblings.Length > 0 ? "Automatic · " + Path.GetFileName(siblings[0])
                        : "Automatic · none found"
                    : p == "" ? "Off"
                    : p == "browse" ? "Choose projector file…"
                    : Path.GetFileName(p)
                )
                .ToArray(),
            SelectedIndex = Math.Max(0, paths.IndexOf(choice)),
        };
        ToolTipService.SetToolTip(
            projector,
            "The projector lets the model read images, video frames and WAV audio on exhibits."
        );
        projector.SelectionChanged += async (_, _) =>
        {
            if (projector.SelectedIndex < 0 || paths[projector.SelectedIndex] == choice)
                return;
            var picked = paths[projector.SelectedIndex];
            if (picked == "browse")
            {
                try
                {
                    var f = await Pick(".gguf");
                    if (f == null)
                    {
                        projector.SelectedIndex = Math.Max(0, paths.IndexOf(choice));
                        return;
                    }
                    picked = f.Path;
                }
                catch (Exception e)
                {
                    Fail(e);
                    return;
                }
            }
            if (Retune("projector:" + model, picked, () => models.Projector = ProjectorSetting(model)))
            {
                desk.Set("tuned:" + model, "own");
                Draw();
            }
        };

        var machine = Machine.Current;
        var runtime =
            (models.Backend == "cpu" ? "Runs on the CPU" : $"Runs on {machine.GpuNames} with {Models.Label(models.Backend)}")
            + $" · llama.cpp {Models.RuntimeBuild}"
            + (models.RuntimeInstalled ? "" : $" · {Models.RuntimeBytes / 1_000_000:N0} MB download on first load");
        var row = Flow(12);
        var lm = library?.FirstOrDefault(m => m.Path == model);
        if (lm == null || lm.IsEmbedding)
        {
            row.Children.Add(context);
            row.Children.Add(offload);
            row.Children.Add(projector);
        }
        else
        {
            // Each setting says whether it is the recommended one, and offers it when it is not.
            var s = Recommended(lm);
            row.Children.Add(Column(6, context, Mark(context, models.Context == s.Context, $"{s.Context:N0} tokens", () =>
            {
                if (Retune("context", s.Context.ToString(), () => models.Context = s.Context))
                    desk.Set("tuned:" + model, "own");
                Draw();
            })));
            if (models.Backend == "cpu")
                row.Children.Add(offload);
            else
                row.Children.Add(Column(6, offload, Mark(offload, models.GpuLayers == s.GpuLayers,
                    layerOptions.First(o => o.Value == s.GpuLayers).Name, () =>
                    {
                        if (Retune("gpu-layers", s.GpuLayers?.ToString() ?? "", () => models.GpuLayers = s.GpuLayers))
                            desk.Set("tuned:" + model, "own");
                        Draw();
                    })));
            var wanted = RecommendedProjector(model, s);
            if (siblings.Length == 0 && ProjectorSetting(model) == "")
                row.Children.Add(Column(6, projector, Text("This model has no picture reader", 12.5, Muted)));
            else
                row.Children.Add(Column(6, projector, Mark(projector, ProjectorSetting(model) == wanted,
                    s.Pictures ? "Automatic · " + Path.GetFileName(wanted) : "Off", () =>
                    {
                        if (Retune("projector:" + model, s.Pictures ? "auto" : "", () => models.Projector = ProjectorSetting(model)))
                            desk.Set("tuned:" + model, "own");
                        Draw();
                    })));
        }
        return Column(8, row, Text(runtime, 12.5, Muted));
    }

    /// <summary>A prompt box that measures the model's speed on this PC.</summary>
    (UIElement, Action) TryIt()
    {
        var system = new TextBox
        {
            Header = "System",
            Text = benchSystem,
            TextWrapping = TextWrapping.Wrap,
        };
        var prompt = new TextBox
        {
            Header = "Prompt",
            Text = benchPrompt,
            AcceptsReturn = true,
            TextWrapping = TextWrapping.Wrap,
            MinHeight = 90,
            MaxHeight = 220,
        };
        system.TextChanged += (_, _) => benchSystem = system.Text;
        prompt.TextChanged += (_, _) => benchPrompt = prompt.Text;
        var heat = new Slider
        {
            Header = "Temperature",
            Minimum = 0,
            Maximum = 1.5,
            StepFrequency = .05,
            Value = .3,
        };
        var output = Text("", 15, Ink).Selectable();
        output.LineHeight = 23;
        var stats = Label("");
        var run = Act("Run", () => { }, true, "\uE768");
        var stop = Act("Stop", () => bench?.Cancel(), icon: "\uE71A");
        void Sync()
        {
            output.Text =
                benchOutput.Length > 0 ? benchOutput
                : bench != null
                    ? models.State == EngineState.Ready ? "Thinking…" : "Loading the model…"
                : File.Exists(desk.Setting("model"))
                    ? "The reply streams here, with speed measured on this PC."
                : "Pick a model first.";
            output.Foreground = benchOutput.Length > 0 ? Ink : Muted;
            stats.Text = benchStats.ToUpperInvariant();
            run.IsEnabled = bench == null && active == null && File.Exists(desk.Setting("model"));
            stop.Visibility = bench != null ? Visibility.Visible : Visibility.Collapsed;
        }
        run.Click += async (_, _) =>
        {
            if (!Available() || string.IsNullOrWhiteSpace(benchPrompt))
                return;
            bench = new();
            benchOutput = "";
            benchStats = "";
            var builder = new System.Text.StringBuilder();
            try
            {
                live?.Invoke();
                var clock = Stopwatch.StartNew();
                await models.Ready(desk.Setting("model"), Report, bench.Token);
                var loadTime = clock.Elapsed;
                clock.Restart();
                TimeSpan first = default;
                var reply = await models.Stream(
                    benchSystem,
                    benchPrompt,
                    heat.Value,
                    piece =>
                    {
                        if (builder.Length == 0)
                            first = clock.Elapsed;
                        builder.Append(piece);
                        benchOutput = builder.ToString();
                        QueueRefresh();
                    },
                    bench.Token
                );
                benchOutput = reply.Text;
                benchStats =
                    $"{reply.TokensPerSecond:0.0} tok/s · {reply.Tokens} tokens · first token {first.TotalMilliseconds:0} ms"
                    + (loadTime.TotalSeconds > 1 ? $" · load {loadTime.TotalSeconds:0.0} s" : "");
                Report("Test run finished.");
            }
            catch (OperationCanceledException) when (bench.IsCancellationRequested)
            {
                benchStats = "Stopped";
            }
            catch (Exception e)
            {
                Fail(e);
            }
            finally
            {
                bench.Dispose();
                bench = null;
                if (!closing)
                    live?.Invoke();
            }
        };
        Sync();
        var reply = Card(Column(12, SectionTitle("Reply", stats), output), 20);
        reply.MinHeight = 220;
        var form = Column(14, system, prompt, heat, Row(run, stop));
        var expander = Fold(
            "Try it",
            "Send a prompt and measure speed on this PC",
            MainSide(reply, form, 360),
            benchOpen || bench != null,
            open => benchOpen = open
        );
        return (expander, Sync);
    }

    /// <summary>What llama-server printed, for when loading goes wrong.</summary>
    (UIElement, Action) RuntimeOutput()
    {
        var log = Text("", 12, Soft).Selectable();
        log.FontFamily = Mono;
        var logScroll = new ScrollViewer
        {
            Content = log,
            Height = 260,
            Padding = new Thickness(12),
            Background = Chrome,
            CornerRadius = new CornerRadius(4),
        };
        string last = "";
        void Sync()
        {
            var lines = models.Console();
            var text =
                lines.Length == 0
                    ? "Nothing yet. Runtime output appears here when a model loads."
                    : string.Join("\n", lines.TakeLast(200));
            if (text == last)
                return;
            last = text;
            log.Text = text;
            logScroll.UpdateLayout();
            logScroll.ChangeView(null, logScroll.ScrollableHeight, null, true);
        }
        Sync();
        logScroll.Loaded += (_, _) =>
            logScroll.ChangeView(null, logScroll.ScrollableHeight, null, true);
        var expander = Fold(
            "Runtime output",
            "What llama.cpp printed while loading and running",
            logScroll,
            consoleOpen,
            open => consoleOpen = open
        );
        return (expander, Sync);
    }

    static Expander Fold(string title, string hint, UIElement content, bool open, Action<bool> remember)
    {
        var expander = new Expander
        {
            Header = Row(10, Text(title, 14.5, Ink), Text(hint, 12.5, Muted)),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            Content = content,
            IsExpanded = open,
        };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(expander, title);
        expander.Expanding += (_, _) => remember(true);
        expander.Collapsed += (_, _) => remember(false);
        return expander;
    }
}
