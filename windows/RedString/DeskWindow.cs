using Microsoft.UI;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;
using Microsoft.UI.Xaml.Media.Imaging;
using Newsroom;
using Windows.Graphics;
using static RedString.Theme;

namespace RedString;

public sealed partial class DeskWindow : Window
{
    const string DeskSection = "Desk";
    const string WireSection = "Source wire";
    const string CaseSection = "Case files";
    const string ArchiveSection = "Archive";
    const string ModelSection = "Models";
    const string LogSection = "Research log";

    static readonly (string Name, string Icon)[] Sections =
    [
        (DeskSection, ""),
        (WireSection, ""),
        (MemorySection, ""),
        (CaseSection, ""),
        (ArchiveSection, ""),
        (ModelSection, ""),
        (LogSection, ""),
    ];

    readonly BitmapImage darkroom = LoadArt("darkroom.png");
    readonly BitmapImage processor = LoadArt("processor.png");
    readonly Desk desk;
    readonly string home;
    readonly Models models;
    readonly Hearing hearing;
    readonly Grid shell = new() { Background = Bg };
    readonly StackPanel rail = new() { Spacing = 2 };
    readonly ColumnDefinition railColumn = new() { Width = new GridLength(212) };
    readonly ContentControl workspace = new()
    {
        HorizontalContentAlignment = HorizontalAlignment.Stretch,
        VerticalContentAlignment = VerticalAlignment.Stretch,
        IsTabStop = false,
    };
    readonly TextBlock status = Text("Ready", 12.5, Soft).Clamp(1);
    readonly InfoBar toast = new()
    {
        HorizontalAlignment = HorizontalAlignment.Right,
        VerticalAlignment = VerticalAlignment.Top,
        Margin = new Thickness(20),
        MaxWidth = 480,
    };
    readonly Microsoft.UI.Xaml.Shapes.Ellipse engineDot = Dot(Muted);
    readonly TextBlock engineTitle = Text("", 12.5).Clamp(1);
    readonly TextBlock engineState = Label("");
    readonly DispatcherTimer timer = new() { Interval = TimeSpan.FromMinutes(30) };
    readonly DispatcherTimer toastTimer = new() { Interval = TimeSpan.FromSeconds(7) };
    readonly List<string> activity = [];
    CancellationTokenSource? active;
    Button? engineCard;
    ScrollViewer? scroll;

    /// <summary>Refreshes the live parts of the visible page without rebuilding it.</summary>
    Action? live;
    string section = DeskSection;
    long selected;
    bool closing;
    bool railCompact;
    int refreshQueued;

    /// <summary>The board alone fills the screen (ui.md 9.2).</summary>
    bool boardFull;
    Microsoft.UI.Windowing.AppWindowPresenterKind beforeFull;
    FrameworkElement? titleStrip;
    FrameworkElement? sidePane;
    FrameworkElement? footStrip;

    static BitmapImage LoadArt(string filename)
    {
        var image = new BitmapImage { DecodePixelWidth = 1600 };
        image.UriSource = new Uri(Path.Combine(AppContext.BaseDirectory, "Assets", filename));
        return image;
    }

    [System.Runtime.InteropServices.DllImport("user32.dll")]
    static extern uint GetDpiForWindow(nint hwnd);

    public DeskWindow()
    {
        Title = "Red String News";
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "newsroom.ico"));
        var root = Desk.HomeOverride()
            ?? Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                "RedStringNews"
            );
        // Restores and encryption changes happen before anything opens the memory.
        Directory.CreateDirectory(root);
        var restored = Backup.ApplyPending(root);
        var protectedNote = Protection.ApplyPending(root);
        desk = new(root);
        home = root;
        Updates.Activate(root, desk);
        Research.SecContact = desk.Setting("sec-contact");
        models = new(root)
        {
            Context = int.TryParse(desk.Setting("context"), out var ctx) ? ctx : 8192,
            GpuLayers = int.TryParse(desk.Setting("gpu-layers"), out var layers) ? layers : null,
        };
        models.Projector = ProjectorSetting(desk.Setting("model"));
        models.Changed += QueueRefresh;
        hearing = new(root);
        hearing.Changed += QueueRefresh;

        var scale = GetDpiForWindow(WinRT.Interop.WindowNative.GetWindowHandle(this)) / 96d;
        var area = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Primary).WorkArea;
        AppWindow.Resize(
            new SizeInt32(
                (int)Math.Min(1400 * scale, area.Width * .95),
                (int)Math.Min(920 * scale, area.Height * .95)
            )
        );
        if (AppWindow.Presenter is OverlappedPresenter presenter)
        {
            presenter.PreferredMinimumWidth = (int)(760 * scale);
            presenter.PreferredMinimumHeight = (int)(560 * scale);
        }

        BuildShell();
        BuildLock();
        BuildTray();
        if (LockWanted)
        {
            Lock();
            bool asked = false;
            Activated += (_, e) =>
            {
                if (!asked && e.WindowActivationState != WindowActivationState.Deactivated)
                {
                    asked = true;
                    _ = Unlock();
                }
            };
        }
        toast.Closed += (_, _) => toastTimer.Stop();
        toastTimer.Tick += (_, _) => toast.IsOpen = false;
        Content = shell;
        // A new newsroom opens on the fictional sample; one with work is caught up (guide.md 1, 2.2).
        try
        {
            if (desk.Welcome())
            {
                selected = Sample.Load(desk);
                section = CaseSection;
            }
            desk.CatchUp();
        }
        catch (Exception e) when (e is Microsoft.Data.Sqlite.SqliteException or InvalidOperationException or IOException) { }
        Draw();
        if (restored.Length > 0)
            DispatcherQueue.TryEnqueue(() => Notify("Backup restored", $"What was here before is kept in {Path.GetFileName(restored)} in the newsroom folder."));
        if (protectedNote.Length > 0)
            DispatcherQueue.TryEnqueue(() => Notify("Encryption", protectedNote, protectedNote.Contains("could not") ? InfoBarSeverity.Warning : InfoBarSeverity.Success));
        DispatcherQueue.TryEnqueue(StartUpdates);
        timer.Tick += async (_, _) =>
        {
            if (active == null && desk.Setting("automatic") == "yes")
                await Work(async ct =>
                {
                    var n = await Wire.Refresh(desk, Report, ct);
                    await AfterRefresh(ct);
                    Report($"{n} new articles");
                    await HarvestWire(ct);
                    if (desk.Setting("commission") == "yes")
                        await Discovery.Sweep(desk, models, Report, ct);
                    if (section is DeskSection or LogSection)
                        Draw();
                }, "Refresh wire");
        };
        timer.Start();
        Closed += (_, _) =>
        {
            closing = true;
            timer.Stop();
            updateTimer.Stop();
            trayTimer.Stop();
            foreach (var q in line)
                q.Turn.TrySetResult(false);
            foreach (var job in updateJobs.Values)
                job.Cancel.Cancel();
            models.Changed -= QueueRefresh;
            active?.Cancel();
            foreach (var t in transfers)
                t.Cancel.Cancel();
            bench?.Cancel();
            models.Stop();
            hearing.Stop();
            if (active == null)
            {
                hearing.Dispose();
                models.Dispose();
                desk.Dispose();
            }
        };
    }

    void BuildShell()
    {
        shell.RowDefinitions.Add(new() { Height = new GridLength(44) });
        shell.RowDefinitions.Add(new() { Height = new GridLength(1, GridUnitType.Star) });
        shell.RowDefinitions.Add(new() { Height = GridLength.Auto });

        // Title bar: the label-maker strip from the web edition.
        var pulse = Dot(Yarn, 10);
        var blink = new DoubleAnimation
        {
            From = 1,
            To = .35,
            Duration = TimeSpan.FromSeconds(1.2),
            AutoReverse = true,
            RepeatBehavior = RepeatBehavior.Forever,
        };
        Storyboard.SetTarget(blink, pulse);
        Storyboard.SetTargetProperty(blink, "Opacity");
        var story = new Storyboard();
        story.Children.Add(blink);
        if (new Windows.UI.ViewManagement.UISettings().AnimationsEnabled)
            story.Begin();
        var brand = Display("Red String News", 19);
        brand.CharacterSpacing = 90;
        brand.Margin = new Thickness(0, 7, 0, 0);
        var date = Label(DateTime.Now.ToString("ddd d MMM yyyy"));
        date.VerticalAlignment = VerticalAlignment.Center;
        var bar = Split(Row(12, pulse, brand), date);
        bar.Background = Chrome;
        bar.Padding = new Thickness(20, 0, 160, 0);
        bar.BorderBrush = Edge;
        bar.BorderThickness = new Thickness(0, 0, 0, 1);
        shell.Children.Add(bar);
        titleStrip = bar;
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(bar);
        var caption = AppWindow.TitleBar;
        caption.PreferredHeightOption = TitleBarHeightOption.Tall;
        caption.ButtonBackgroundColor = Colors.Transparent;
        caption.ButtonInactiveBackgroundColor = Colors.Transparent;
        caption.ButtonForegroundColor = Tint(0xF0EADB);
        caption.ButtonInactiveForegroundColor = Tint(0xA1967F);
        caption.ButtonHoverBackgroundColor = Tint(0x2A241C);
        caption.ButtonHoverForegroundColor = Colors.White;

        var body = new Grid();
        body.ColumnDefinitions.Add(railColumn);
        body.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
        Grid.SetRow(body, 1);
        shell.Children.Add(body);

        var sidebar = new Grid
        {
            Background = Chrome,
            BorderBrush = Edge,
            BorderThickness = new Thickness(0, 0, 1, 0),
            Padding = new Thickness(10, 14, 10, 12),
        };
        sidebar.RowDefinitions.Add(new() { Height = new GridLength(1, GridUnitType.Star) });
        sidebar.RowDefinitions.Add(new() { Height = GridLength.Auto });
        sidebar.RowDefinitions.Add(new() { Height = GridLength.Auto });
        Grid.SetRow(updatesTile, 1);
        sidebar.Children.Add(updatesTile);
        sidebar.Children.Add(
            new ScrollViewer
            {
                Content = rail,
                VerticalScrollBarVisibility = ScrollBarVisibility.Hidden,
            }
        );
        engineCard = Tile(
            Row(10, engineDot, Column(2, engineTitle, engineState)),
            "Model engine",
            () => Go(ModelSection)
        );
        engineCard.Padding = new Thickness(11, 10, 8, 10);
        engineTitle.MaxWidth = engineState.MaxWidth = 144;
        Grid.SetRow(engineCard, 2);
        sidebar.Children.Add(engineCard);
        body.Children.Add(sidebar);
        sidePane = sidebar;

        Grid.SetColumn(workspace, 1);
        body.Children.Add(workspace);
        Grid.SetColumn(toast, 1);
        body.Children.Add(toast);

        var foot = new Grid
        {
            Background = Chrome,
            BorderBrush = Edge,
            BorderThickness = new Thickness(0, 1, 0, 0),
            MinHeight = 36,
        };
        BuildActivity(body, foot);
        Grid.SetRow(foot, 2);
        shell.Children.Add(foot);
        footStrip = foot;

        shell.SizeChanged += (_, e) =>
        {
            bool compact = e.NewSize.Width < 1020;
            if (compact == railCompact)
                return;
            railCompact = compact;
            if (!boardFull)
                railColumn.Width = new GridLength(compact ? 66 : 212);
            DrawRail();
        };

        // F11 puts the open board on the whole screen and takes it back; Esc takes it back.
        var f11 = new Microsoft.UI.Xaml.Input.KeyboardAccelerator { Key = Windows.System.VirtualKey.F11 };
        f11.Invoked += (_, e) =>
        {
            if (boardFull || (section == CaseSection && caseTab == 0 && desk.Cases().Any(c => c.Status != "Published")))
            {
                SetBoardFull(!boardFull);
                e.Handled = true;
            }
        };
        var esc = new Microsoft.UI.Xaml.Input.KeyboardAccelerator { Key = Windows.System.VirtualKey.Escape };
        esc.Invoked += (_, e) =>
        {
            if (!boardFull)
                return;
            SetBoardFull(false);
            e.Handled = true;
        };
        shell.KeyboardAccelerators.Add(f11);
        shell.KeyboardAccelerators.Add(esc);
        shell.KeyboardAcceleratorPlacementMode = Microsoft.UI.Xaml.Input.KeyboardAcceleratorPlacementMode.Hidden;
    }

    void QueueRefresh()
    {
        if (Interlocked.Exchange(ref refreshQueued, 1) == 1)
            return;
        DispatcherQueue.TryEnqueue(async () =>
        {
            await Task.Delay(80);
            Interlocked.Exchange(ref refreshQueued, 0);
            if (closing)
                return;
            DrawEngine();
            live?.Invoke();
        });
    }

    void DrawEngine()
    {
        var model = desk.Setting("model");
        var (dot, text) = models.State switch
        {
            EngineState.Ready => (Green, "Loaded"),
            EngineState.Loading => (Amber, "Loading"),
            _ when !File.Exists(model) => (Red, "No model"),
            _ => (Muted, "Standby"),
        };
        engineDot.Fill = dot;
        engineTitle.Text = File.Exists(model) ? Models.Name(model) : "Choose a model";
        engineState.Text = (text + " · " + (models.Backend == "cpu" ? "CPU" : Models.Label(models.Backend)))
            .ToUpperInvariant();
        ToolTipService.SetToolTip(engineCard, engineTitle.Text);
        AutomationProperties.SetName(engineCard, "Model engine: " + engineTitle.Text + ", " + text);
        engineTitle.Visibility = engineState.Visibility = railCompact
            ? Visibility.Collapsed
            : Visibility.Visible;
    }

    void DrawRail()
    {
        // Rebuilding must not throw keyboard focus back to the first item.
        var focused =
            shell.XamlRoot == null
                ? null
                : Microsoft.UI.Xaml.Input.FocusManager.GetFocusedElement(shell.XamlRoot) as Button;
        bool restore = focused != null && rail.Children.Contains(focused);
        var focus = focused?.FocusState ?? FocusState.Unfocused;
        rail.Children.Clear();
        var cases = desk.Cases();
        foreach (var (name, icon) in Sections)
        {
            bool chosen = section == name;
            int count = name switch
            {
                CaseSection => cases.Count(c => c.Status == "Review"),
                ArchiveSection => cases.Count(c => c.Status == "Published"),
                ModelSection => transfers.Count(t => t.Running),
                _ => 0,
            };
            var label = Text(name, 14, chosen ? Ink : Soft);
            if (chosen)
                label.FontWeight = Microsoft.UI.Text.FontWeights.SemiBold;
            var left = Row(12, Glyph(icon, 17, chosen ? Red : Muted), label);
            label.Visibility = railCompact ? Visibility.Collapsed : Visibility.Visible;
            UIElement badge =
                count > 0 && !railCompact
                    ? Chip(count.ToString(), chosen ? Red : Muted, chosen)
                    : new Border();
            var b = Tile(
                Split(left, badge, 4),
                name,
                () => Go(name),
                chosen ? Hex(0x2B1B17) : Clear,
                chosen ? Hex(0x33201B) : Hex(0x1C1813),
                chosen ? Hex(0x6A2A25) : Clear
            );
            b.Padding = new Thickness(12, 9, 10, 9);
            if (railCompact)
                ToolTipService.SetToolTip(b, name);
            rail.Children.Add(b);
            if (restore && chosen)
                b.Focus(focus);
        }
        rail.Children.Add(GuideTile());
        DrawEngine();
        DrawUpdatesTile();
    }

    // ---- Work, status and messages -------------------------------------------------

    Button Job(
        string title,
        Func<CancellationToken, Task> work,
        bool primary = false,
        string? icon = null,
        bool wait = true
    ) => Act(title, async () => await Work(work, title, wait), primary, icon);

    /// <summary>
    /// One long operation at a time. Pages stay usable while it runs. Asked for while another
    /// runs, it waits its turn in the activity drawer (ui.md 4.7); a job that opens a dialog
    /// passes <paramref name="wait"/> false and is refused instead.
    /// </summary>
    async Task Work(Func<CancellationToken, Task> run, string title = "", bool wait = true)
    {
        if (active != null || bench != null || line.Count > 0)
        {
            if (!wait)
            {
                Available();
                return;
            }
            var turn = new Queued(title);
            line.Add(turn);
            DrawActivity(true);
            // Taken out of line after its turn came: it never runs, and the next one goes.
            if (!await turn.Turn.Task || closing || !line.Remove(turn))
            {
                Next();
                return;
            }
        }
        active = new();
        activity.Clear();
        workTitle = title;
        workStart = DateTime.Now;
        var pieces = workPieces = new Pieces();
        pieces.Changed += ActivityChanged;
        Pieces.Current = pieces;
        var outcome = Step.Done;
        DrawActivity(true);
        try
        {
            await run(active.Token);
        }
        catch (OperationCanceledException) when (active.IsCancellationRequested)
        {
            Report("Stopped.");
            outcome = Step.Stopped;
        }
        catch (Exception e)
        {
            Fail(e);
            outcome = Step.Failed;
        }
        finally
        {
            Pieces.Current = null;
            pieces.Close();
            pieces.Changed -= ActivityChanged;
            workPieces = null;
            active.Dispose();
            active = null;
            if (closing)
            {
                hearing.Dispose();
                models.Dispose();
                desk.Dispose();
            }
            else
            {
                if (inTray)
                {
                    Balloon("Finished", status.Text, InfoBarSeverity.Success);
                    TrayStatus("");
                }
                var parts = pieces.All;
                int failed = parts.Count(p => p.State == Step.Failed);
                if (outcome == Step.Done && failed > 0)
                    outcome = Step.Failed;
                Remember(
                    workTitle.Length > 0 ? workTitle : "Job",
                    failed > 0 && outcome != Step.Stopped ? $"{status.Text} · {failed} of {parts.Count} need a look" : status.Text,
                    outcome,
                    parts
                );
                live?.Invoke();
                Next();
            }
        }
    }

    bool Available()
    {
        if (active == null && bench == null)
            return true;
        Notify(
            "Something is already running",
            "Let it finish, or cancel it first.",
            InfoBarSeverity.Informational
        );
        return false;
    }

    /// <summary>Immediate action with errors surfaced to the editor.</summary>
    void Try(Action action)
    {
        try
        {
            action();
        }
        catch (Exception e)
        {
            Fail(e);
        }
    }

    async void Open(string url)
    {
        try
        {
            await Windows.System.Launcher.LaunchUriAsync(Desk.WebUrl(url));
        }
        catch (Exception e)
        {
            Fail(e);
        }
    }

    void Fail(Exception e)
    {
        if (closing)
            return;
        if (e.GetBaseException() is RuntimeTooOldException old)
        {
            TooOld(old);
            return;
        }
        var message = e.GetBaseException().Message;
        // Needing a model is a step, not an error (guide.md 2.3).
        if (message == "Choose a model on the Models page first.")
        {
            status.Text = message;
            DrawActivity();
            Notify(
                "Choose a model first",
                "Investigations, connections and the sceptic run on a model on this computer. Models lists the ones that fit it.",
                InfoBarSeverity.Informational,
                Act("Open Models", () => { toast.IsOpen = false; Go(ModelSection); }, true)
            );
            return;
        }
        status.Text = message;
        DrawActivity();
        Notify("That didn't work", message, InfoBarSeverity.Error);
    }

    void Report(string s)
    {
        if (closing)
            return;
        if (!DispatcherQueue.HasThreadAccess)
        {
            DispatcherQueue.TryEnqueue(() => Report(s));
            return;
        }
        status.Text = s;
        TrayStatus(s);
        if (active != null)
        {
            if (workTitle.Length == 0)
                workTitle = s.TrimEnd('.', '…');
            activity.Add(s);
            live?.Invoke();
        }
        DrawActivity();
    }

    void Notify(
        string title,
        string message,
        InfoBarSeverity severity = InfoBarSeverity.Success,
        Button? action = null
    )
    {
        if (closing)
            return;
        toastTimer.Stop();
        toast.IsOpen = false;
        toast.Title = title;
        toast.Message = message;
        toast.Severity = severity;
        toast.ActionButton = action;
        toast.IsOpen = true;
        Balloon(title, message, severity);
        if (severity != InfoBarSeverity.Error && action == null)
            toastTimer.Start();
    }

    async Task<bool> Confirm(string title, string body, string yes)
    {
        var dialog = new ContentDialog
        {
            Background = Hex(0x1A1612),
            Resources = DialogPalette(),
            XamlRoot = shell.XamlRoot,
            Title = title,
            Content = Text(body, 14, Soft),
            PrimaryButtonText = yes,
            CloseButtonText = "Keep",
            DefaultButton = ContentDialogButton.Close,
        };
        return await dialog.ShowAsync() == ContentDialogResult.Primary;
    }

    // ---- Navigation ----------------------------------------------------------------

    /// <summary>
    /// Full screen for the board (ui.md 9.2): the window takes the whole screen and shows only the
    /// board; everything comes back as it was on leaving.
    /// </summary>
    void SetBoardFull(bool on, bool draw = true)
    {
        if (on == boardFull)
            return;
        boardFull = on;
        if (on)
            Did("fullscreen");
        var show = on ? Visibility.Collapsed : Visibility.Visible;
        if (titleStrip != null)
            titleStrip.Visibility = show;
        if (sidePane != null)
            sidePane.Visibility = show;
        if (footStrip != null)
            footStrip.Visibility = show;
        railColumn.Width = new GridLength(on ? 0 : railCompact ? 66 : 212);
        if (on)
        {
            beforeFull = AppWindow.Presenter.Kind;
            AppWindow.SetPresenter(Microsoft.UI.Windowing.AppWindowPresenterKind.FullScreen);
        }
        else
            AppWindow.SetPresenter(beforeFull == Microsoft.UI.Windowing.AppWindowPresenterKind.FullScreen
                ? Microsoft.UI.Windowing.AppWindowPresenterKind.Default
                : beforeFull);
        if (draw)
            Draw();
    }

    void Go(string name)
    {
        section = name;
        if (name == ArchiveSection)
            selected = 0;
        scroll = null;
        Draw();
    }

    void OpenCase(long id)
    {
        var file = desk.Cases().FirstOrDefault(c => c.Id == id);
        if (file == null)
            return;
        section = file.Status == "Published" ? ArchiveSection : CaseSection;
        selected = id;
        scroll = null;
        Draw();
    }

    void Draw()
    {
        if (closing)
            return;
        if (boardFull && (section != CaseSection || caseTab != 0))
            SetBoardFull(false, false);
        var offset = scroll?.VerticalOffset ?? 0;
        scroll = null;
        live = null;
        DrawRail();
        workspace.Content = section switch
        {
            WireSection => WirePage(),
            MemorySection => MemoryPage(),
            CaseSection => CasePage(),
            ArchiveSection => ArchivePage(),
            ModelSection => ModelPage(),
            LogSection => LogPage(),
            UpdatesSection => UpdatesPage(),
            GuideSection => GuidePage(),
            _ => DeskPage(),
        };
        if (offset > 0 && scroll is ScrollViewer target)
            target.Loaded += (_, _) => target.ChangeView(null, offset, null, true);
    }

    /// <summary>Scrolling page body.</summary>
    ScrollViewer Sheet(params UIElement[] children)
    {
        var stack = Column(18, children);
        stack.Padding = new Thickness(28, 24, 28, 36);
        scroll = new ScrollViewer
        {
            Content = stack,
            HorizontalScrollMode = ScrollMode.Disabled,
            // Measure the page at the window's width, never wider: a control that asks for more
            // (a stretched ComboBox, a long toggle header) must not push the page off screen.
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
        };
        // Cap the page at 1320 wide by widening its side padding, not with MaxWidth: inside a
        // ScrollViewer a capped, stretched page was drawn off center, past the right edge of a
        // maximized window.
        scroll.SizeChanged += (_, e) =>
        {
            var side = 28 + Math.Max(0, (e.NewSize.Width - 1320) / 2);
            stack.Padding = new Thickness(side, 24, side, 36);
        };
        return scroll;
    }

    static Grid PageTitle(string title, string subtitle, params UIElement[] actions)
    {
        var right = Row(actions);
        right.VerticalAlignment = VerticalAlignment.Bottom;
        return Split(Column(4, Display(title, 38), Text(subtitle, 14, Muted)), right);
    }

    /// <summary>Artwork banner with a fade for legible text.</summary>
    static Grid Banner(BitmapImage art, UIElement content, double minHeight)
    {
        var grid = new Grid
        {
            MinHeight = minHeight,
            BorderBrush = Edge,
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(8),
            Background = new ImageBrush
            {
                ImageSource = art,
                Stretch = Stretch.UniformToFill,
                AlignmentX = AlignmentX.Right,
            },
        };
        var fade = new LinearGradientBrush { EndPoint = new Windows.Foundation.Point(1, 0) };
        foreach (var (a, at) in new[] { (252, 0d), (236, .42), (130, .66), (20, 1) })
            fade.GradientStops.Add(
                new GradientStop { Color = Tint(0x120E0A, (byte)a), Offset = at }
            );
        grid.Children.Add(new Border { Background = fade });
        grid.Children.Add(
            new Border
            {
                Child = content,
                Padding = new Thickness(26, 22, 26, 22),
                VerticalAlignment = VerticalAlignment.Center,
            }
        );
        return grid;
    }
}
