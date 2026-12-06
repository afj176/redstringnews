using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;
using Newsroom;
using static RedString.Theme;

namespace RedString;

/// <summary>
/// The activity bar and the drawer it opens (ui.md 4.5): every job that is running, waiting or
/// just finished, each with its own stop, and the pieces of a job (one per source in a wire
/// refresh) with theirs.
/// </summary>
public sealed partial class DeskWindow
{
    /// <summary>One line in the drawer, rebuilt from the live jobs on every tick.</summary>
    sealed record Entry(
        string Key,
        string Title,
        string Meta,
        Step State,
        double? Share,
        Action? Stop,
        IReadOnlyList<Piece> Parts
    );

    /// <summary>A job asked for while another runs; it starts when that one ends.</summary>
    sealed class Queued(string title)
    {
        public readonly long Id = Interlocked.Increment(ref queuedIds);
        public string Title => title;
        public readonly TaskCompletionSource<bool> Turn = new(TaskCreationOptions.RunContinuationsAsynchronously);
    }

    static long queuedIds;
    readonly List<Queued> line = [];
    readonly List<Entry> finished = [];
    Pieces? workPieces;
    string workTitle = "";
    DateTime workStart;
    bool trayOpen;
    bool trouble;
    long doneAt;
    string shape = "";
    readonly Dictionary<string, Action<Entry>> trayUpdaters = [];
    readonly DispatcherTimer trayTimer = new() { Interval = TimeSpan.FromMilliseconds(400) };
    readonly Button trayToggle = new()
    {
        HorizontalAlignment = HorizontalAlignment.Stretch,
        HorizontalContentAlignment = HorizontalAlignment.Stretch,
        Padding = new Thickness(8, 4, 8, 4),
        MinHeight = 30,
    };
    readonly Button cancelAll = Act("Cancel all", () => { });
    readonly Button clearFinished = Act("Clear finished", () => { });
    readonly StackPanel trayList = new() { Spacing = 0 };
    readonly TextBlock traySummary = Text("", 13, Soft);
    readonly Grid veil = new() { Visibility = Visibility.Collapsed };
    readonly Border drawer = new()
    {
        Background = Chrome,
        BorderBrush = Edge,
        BorderThickness = new Thickness(0, 1, 0, 0),
        VerticalAlignment = VerticalAlignment.Bottom,
        RenderTransform = new TranslateTransform(),
    };
    readonly Border footEdge = new() { Height = 2, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(-8, -4, -12, 0) };

    static readonly SolidColorBrush WaitInk = Hex(0x5E5140);
    static readonly SolidColorBrush RunInk = Hex(0xE8594F);

    /// <summary>Builds the bar's parts and the drawer over the body (row 1, both columns).</summary>
    void BuildActivity(Grid body, Grid foot)
    {
        foreach (var name in new[] { "", "PointerOver", "Pressed" })
        {
            trayToggle.Resources["ButtonBackground" + name] = name == "" ? Clear : Surface;
            trayToggle.Resources["ButtonBorderBrush" + name] = Clear;
        }
        trayToggle.Click += (_, _) => SetTray(!trayOpen);
        cancelAll.Click += (_, _) => CancelEverything();
        cancelAll.Padding = new Thickness(10, 2, 10, 3);
        cancelAll.Resources["ButtonForeground"] = Red;
        cancelAll.Resources["ButtonForegroundPointerOver"] = Red;
        cancelAll.Resources["ButtonBorderBrush"] = Hex(0x6A2A25);
        cancelAll.Resources["ButtonBorderBrushPointerOver"] = Red;
        clearFinished.Click += (_, _) =>
        {
            finished.Clear();
            DrawActivity(true);
        };

        foot.Padding = new Thickness(8, 3, 12, 3);
        foot.Children.Add(footEdge);
        var row = Split(trayToggle, cancelAll, 8);
        foot.Children.Add(row);

        var dim = new Border { Background = Hex(0x080604, 140) };
        dim.Tapped += (_, _) => SetTray(false);
        veil.Children.Add(dim);
        var head = Split(Row(12, Label("Activity"), traySummary), Row(8, clearFinished), 12);
        head.Padding = new Thickness(20, 12, 16, 10);
        head.BorderBrush = Edge;
        head.BorderThickness = new Thickness(0, 0, 0, 1);
        var scroll = new ScrollViewer { Content = trayList, Padding = new Thickness(20, 0, 20, 12) };
        var inner = new Grid();
        inner.RowDefinitions.Add(new() { Height = GridLength.Auto });
        inner.RowDefinitions.Add(new() { Height = new GridLength(1, GridUnitType.Star) });
        inner.Children.Add(head);
        Grid.SetRow(scroll, 1);
        inner.Children.Add(scroll);
        drawer.Child = inner;
        drawer.KeyDown += (_, e) =>
        {
            if (e.Key == Windows.System.VirtualKey.Escape)
            {
                SetTray(false);
                trayToggle.Focus(FocusState.Keyboard);
                e.Handled = true;
            }
        };
        veil.Children.Add(drawer);
        Grid.SetColumnSpan(veil, 2);
        body.Children.Add(veil);
        // Toasts stay above the drawer.
        if (body.Children.Remove(toast))
            body.Children.Add(toast);
        // A fixed height: a scroller sized to its content cycles when its scroll bar comes and goes.
        body.SizeChanged += (_, e) => drawer.Height = Math.Min(460, e.NewSize.Height * .62);
        AutomationProperties.SetName(drawer, "Activity");

        trayTimer.Tick += (_, _) => DrawActivity();
        DrawActivity(true);
    }

    void SetTray(bool open)
    {
        if (open == trayOpen)
            return;
        trayOpen = open;
        if (open)
        {
            trouble = false;
            doneAt = 0;
        }
        var move = (TranslateTransform)drawer.RenderTransform;
        bool animate = new Windows.UI.ViewManagement.UISettings().AnimationsEnabled;
        if (open)
        {
            veil.Visibility = Visibility.Visible;
            DrawActivity(true);
        }
        if (!animate)
        {
            move.Y = 0;
            veil.Visibility = open ? Visibility.Visible : Visibility.Collapsed;
            DrawActivity(true);
            return;
        }
        drawer.UpdateLayout();
        double h = Math.Max(drawer.ActualHeight, 200);
        var slide = new DoubleAnimation
        {
            From = open ? h : 0,
            To = open ? 0 : h,
            Duration = TimeSpan.FromMilliseconds(180),
            EasingFunction = new CubicEase { EasingMode = open ? EasingMode.EaseOut : EasingMode.EaseIn },
        };
        Storyboard.SetTarget(slide, move);
        Storyboard.SetTargetProperty(slide, "Y");
        var fade = new DoubleAnimation { From = open ? 0 : 1, To = open ? 1 : 0, Duration = TimeSpan.FromMilliseconds(180) };
        Storyboard.SetTarget(fade, veil.Children[0]);
        Storyboard.SetTargetProperty(fade, "Opacity");
        var story = new Storyboard();
        story.Children.Add(slide);
        story.Children.Add(fade);
        story.Completed += (_, _) =>
        {
            if (!trayOpen)
                veil.Visibility = Visibility.Collapsed;
            DrawActivity(true);
        };
        story.Begin();
    }

    // ---- What is going on ------------------------------------------------------------------

    List<Entry> Gather()
    {
        var all = new List<Entry>();
        if (active != null)
        {
            var parts = workPieces?.All ?? [];
            double? share = parts.Count > 0 ? parts.Count(p => !p.Live) / (double)parts.Count : null;
            var meta = status.Text + " · " + Since(workStart);
            all.Add(new("work", workTitle.Length > 0 ? workTitle : "Working", meta, Step.Running, share, () => active?.Cancel(), parts));
        }
        if (bench != null)
            all.Add(new("bench", "Test run", "Writing a reply with the model in use", Step.Running, null, () => bench?.Cancel(), []));
        foreach (var t in transfers.Where(t => t.Running || t.Waits))
            all.Add(
                new(
                    "dl:" + t.Repo + "/" + t.Weight.Name,
                    "Download " + Models.Name(t.Weight.Name),
                    t.Note,
                    t.Running ? Step.Running : Step.Waiting,
                    t.Running && t.Weight.Bytes > 0 ? t.Done / (double)t.Weight.Bytes : null,
                    () => t.Cancel.Cancel(),
                    []
                )
            );
        foreach (var (kind, job) in updateJobs.Where(j => j.Value.Running))
            all.Add(
                new(
                    "up:" + kind,
                    $"Update {Product(kind)}",
                    job.Phase.Length > 0 ? job.Phase
                        : job.Done >= 0 && job.Total > 0 ? $"{Bytes(job.Done)} of {Bytes(job.Total)}"
                        : "Starting",
                    Step.Running,
                    job.Phase.Length == 0 && job.Done >= 0 && job.Total > 0 ? job.Done / (double)job.Total : null,
                    () => job.Cancel.Cancel(),
                    []
                )
            );
        foreach (var q in line)
            all.Add(new("q:" + q.Id, q.Title.Length > 0 ? q.Title : "Next job", "Starts when the job before it ends", Step.Waiting, null, () => Unqueue(q), []));
        all.AddRange(finished);
        return all;
    }

    static string Since(DateTime start)
    {
        var t = DateTime.Now - start;
        return t.TotalMinutes < 1 ? "just started" : t.TotalHours < 1 ? $"{(int)t.TotalMinutes} min" : $"{(int)t.TotalHours} h {t.Minutes} min";
    }

    /// <summary>Redraws the bar, and the drawer when it is open. Rebuilds only when the shape changed.</summary>
    void DrawActivity(bool rebuild = false)
    {
        if (closing)
            return;
        var all = Gather();
        bool live = all.Any(e => e.State is Step.Running or Step.Waiting);
        int failed = all.Where(e => e.State is Step.Running).Sum(e => e.Parts.Count(p => p.State == Step.Failed));
        if (live || trayOpen)
            trayTimer.Start();
        else
            trayTimer.Stop();
        if (doneAt > 0 && Environment.TickCount64 - doneAt > 60_000)
            doneAt = 0;

        cancelAll.Visibility = live ? Visibility.Visible : Visibility.Collapsed;
        clearFinished.Visibility = finished.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        footEdge.Background = trouble || failed > 0 ? Amber : doneAt > 0 && !live ? Green : Clear;
        trayToggle.Content = BarContent(all, failed);
        AutomationProperties.SetName(trayToggle, (trayOpen ? "Hide activity: " : "Show activity: ") + status.Text);
        int running = all.Count(e => e.State == Step.Running),
            waiting = all.Count(e => e.State == Step.Waiting);
        traySummary.Text = running + waiting == 0 ? "Nothing running"
            : string.Join(" · ", new[] { running > 0 ? $"{running} running" : "", waiting > 0 ? $"{waiting} waiting" : "", failed > 0 ? $"{failed} need a look" : "" }.Where(s => s.Length > 0));

        if (!trayOpen)
            return;
        var now = string.Join("|", all.Select(e => e.Key + e.State + (e.Stop != null) + ":" + string.Concat(e.Parts.Select(p => (int)p.State + (p.CanRetry ? "r" : "")))));
        if (!rebuild && now == shape)
        {
            foreach (var e in all)
                if (trayUpdaters.TryGetValue(e.Key, out var update))
                    update(e);
            return;
        }
        shape = now;
        FillTray(all);
    }

    void FillTray(List<Entry> all)
    {
        if (closing || !trayOpen)
            return;
        trayUpdaters.Clear();
        trayList.Children.Clear();
        if (all.Count == 0)
        {
            var empty = Text("Nothing is running. Refreshes, downloads, updates and investigations show here while they work.", 13.5, Muted);
            empty.Margin = new Thickness(0, 18, 0, 18);
            trayList.Children.Add(empty);
            return;
        }
        foreach (var e in all)
            trayList.Children.Add(JobRow(e));
    }

    /// <summary>The closed bar: a strip per running job, the status line and counts (ui.md 4.5).</summary>
    UIElement BarContent(List<Entry> all, int failed)
    {
        var parts = new List<UIElement>
        {
            Glyph(trayOpen ? "" : "", 11, Soft),
        };
        var running = all.Where(e => e.State == Step.Running).ToList();
        foreach (var e in running.Take(3))
        {
            var name = Text(Brief(e.Title), 12, Soft).Clamp(1);
            name.MaxWidth = 160;
            parts.Add(Row(7, name, Strip(e)));
        }
        int waiting = all.Count(e => e.State == Step.Waiting);
        string text = running.Count == 0 ? status.Text
            : (running.Count > 3 ? $"+{running.Count - 3} more · " : "") + (waiting > 0 ? $"+{waiting} waiting · " : "") + status.Text;
        if (running.Count == 0)
            parts.Add(
                doneAt > 0 ? Glyph("", 12, Green)
                : waiting > 0 ? Glyph("", 12, Muted)
                : Dot(WaitInk, 7)
            );
        if (failed > 0 || trouble)
        {
            var warn = Row(4, Glyph("", 12, Amber), Text(failed > 0 ? failed.ToString() : "", 12, Amber));
            parts.Add(warn);
        }
        var line = Text(text, 12.5, running.Count == 0 && doneAt == 0 ? Muted : Soft).Clamp(1);
        line.TextWrapping = TextWrapping.NoWrap;
        var g = new Grid { ColumnSpacing = 12 };
        g.ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        g.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
        var left = Row(14, [.. parts]);
        g.Children.Add(left);
        Grid.SetColumn(line, 1);
        line.VerticalAlignment = VerticalAlignment.Center;
        g.Children.Add(line);
        return g;
    }

    static string Brief(string title) =>
        title.StartsWith("Download ") ? title[9..] : title;

    /// <summary>A small progress strip: one block per piece, or a done/left share, or a spinner.</summary>
    static FrameworkElement Strip(Entry e, double width = 110, double height = 10)
    {
        var g = new Grid { Width = width, Height = height, ColumnSpacing = 2, VerticalAlignment = VerticalAlignment.Center };
        void Block(double weight, Brush color)
        {
            if (weight <= 0)
                return;
            g.ColumnDefinitions.Add(new() { Width = new GridLength(weight, GridUnitType.Star) });
            var b = new Border { Background = color, CornerRadius = new CornerRadius(2) };
            Grid.SetColumn(b, g.ColumnDefinitions.Count - 1);
            g.Children.Add(b);
        }
        if (e.Parts.Count is > 0 and <= 40)
            foreach (var p in e.Parts)
                Block(1, StepBrush(p.State));
        else if (e.Parts.Count > 40)
            foreach (var s in new[] { Step.Done, Step.Failed, Step.Running, Step.Stopped, Step.Waiting })
                Block(e.Parts.Count(p => p.State == s), StepBrush(s));
        else if (e.Share is double share)
        {
            Block(share, Green);
            Block(1 - share, Edge);
        }
        else
            return new ProgressRing { Width = 12, Height = 12, IsActive = true, VerticalAlignment = VerticalAlignment.Center };
        return g;
    }

    static Brush StepBrush(Step s) =>
        s switch
        {
            Step.Done => Green,
            Step.Running => RunInk,
            Step.Failed => Amber,
            Step.Stopped => Raised,
            _ => Edge,
        };

    static FrameworkElement StepIcon(Step s, double size)
    {
        if (s == Step.Running)
            return new ProgressRing { Width = size, Height = size, IsActive = true };
        var (glyph, color) = s switch
        {
            Step.Done => ("", Green),
            Step.Failed => ("", Amber),
            Step.Stopped => ("", Muted),
            _ => ("", Muted),
        };
        return Glyph(glyph, size - 1, color);
    }

    static (string Word, Brush Tone) StepWord(Step s) =>
        s switch
        {
            Step.Running => ("Running", Red),
            Step.Waiting => ("Waiting", Muted),
            Step.Done => ("Done", Green),
            Step.Failed => ("Needs a look", Amber),
            _ => ("Stopped", Muted),
        };

    static Button StopButton(string what, Action stop, double size = 11)
    {
        var b = new Button
        {
            Content = new FontIcon { Glyph = "", FontSize = size },
            Padding = new Thickness(7),
            MinWidth = 30,
            MinHeight = 28,
        };
        b.Resources["ButtonBackground"] = Clear;
        b.Resources["ButtonBorderBrush"] = Clear;
        b.Resources["ButtonBackgroundPointerOver"] = Raised;
        b.Resources["ButtonBorderBrushPointerOver"] = Edge;
        b.Resources["ButtonForeground"] = Muted;
        b.Resources["ButtonForegroundPointerOver"] = Ink;
        AutomationProperties.SetName(b, "Stop " + what);
        ToolTipService.SetToolTip(b, "Stop " + what);
        b.Click += (_, _) => stop();
        return b;
    }

    UIElement JobRow(Entry e)
    {
        var title = Text(e.Title, 14, e.State is Step.Done or Step.Stopped ? Muted : Ink).Clamp(1);
        title.FontWeight = Microsoft.UI.Text.FontWeights.SemiBold;
        var meta = Text(e.Meta, 12.5, Muted).Clamp(1);
        var bar = new ProgressBar { Maximum = 1, Width = 420, HorizontalAlignment = HorizontalAlignment.Left, Margin = new Thickness(0, 6, 0, 0) };
        bar.Value = e.Share ?? 0;
        bar.Visibility = e.State == Step.Running && e.Share != null ? Visibility.Visible : Visibility.Collapsed;
        var (word, tone) = StepWord(e.State);
        var label = Label(word, tone, 10.5);
        label.VerticalAlignment = VerticalAlignment.Center;
        var g = new Grid { ColumnSpacing = 12 };
        g.ColumnDefinitions.Add(new() { Width = new GridLength(20) });
        g.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
        g.ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        g.ColumnDefinitions.Add(new() { Width = new GridLength(32) });
        var icon = StepIcon(e.State, 16);
        icon.VerticalAlignment = VerticalAlignment.Center;
        g.Children.Add(icon);
        var text = Column(2, title, meta, bar);
        Grid.SetColumn(text, 1);
        g.Children.Add(text);
        Grid.SetColumn(label, 2);
        g.Children.Add(label);
        if (e.Stop != null && e.State is Step.Running or Step.Waiting)
        {
            var stop = StopButton(e.Title, e.Stop);
            Grid.SetColumn(stop, 3);
            g.Children.Add(stop);
        }
        var column = Column(8, g);
        var pieceNotes = new List<(Piece Piece, TextBlock Note)>();
        var parts = e.State == Step.Running ? e.Parts : e.Parts.Where(p => p.State == Step.Failed).ToList();
        if (parts.Count > 0)
        {
            var grid = new Grid { ColumnSpacing = 28, Margin = new Thickness(32, 0, 0, 0), Padding = new Thickness(14, 0, 0, 0), BorderBrush = Edge, BorderThickness = new Thickness(1, 0, 0, 0) };
            grid.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
            grid.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
            for (int i = 0; i < parts.Count; i++)
            {
                if (i % 2 == 0)
                    grid.RowDefinitions.Add(new() { Height = new GridLength(32) });
                var (cell, note) = PieceRow(parts[i]);
                Grid.SetRow(cell, i / 2);
                Grid.SetColumn(cell, i % 2);
                grid.Children.Add(cell);
                pieceNotes.Add((parts[i], note));
            }
            column.Children.Add(grid);
        }
        trayUpdaters[e.Key] = now =>
        {
            meta.Text = now.Meta;
            bar.Value = now.Share ?? 0;
            foreach (var (piece, note) in pieceNotes)
                note.Text = piece.Note;
        };
        return new Border
        {
            Child = column,
            Padding = new Thickness(0, 10, 0, 10),
            BorderBrush = Raised,
            BorderThickness = new Thickness(0, 0, 0, 1),
        };
    }

    (FrameworkElement Cell, TextBlock Note) PieceRow(Piece p)
    {
        var name = Text(p.Name, 13, p.State is Step.Done or Step.Stopped ? Muted : Ink).Clamp(1);
        name.TextWrapping = TextWrapping.NoWrap;
        name.MaxWidth = 220;
        var note = Text(p.Note, 12, Muted).Clamp(1);
        note.TextWrapping = TextWrapping.NoWrap;
        var g = new Grid { ColumnSpacing = 10 };
        g.ColumnDefinitions.Add(new() { Width = new GridLength(14) });
        g.ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        g.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
        g.ColumnDefinitions.Add(new() { Width = GridLength.Auto });
        var icon = StepIcon(p.State, 13);
        icon.VerticalAlignment = VerticalAlignment.Center;
        g.Children.Add(icon);
        name.VerticalAlignment = note.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetColumn(name, 1);
        g.Children.Add(name);
        Grid.SetColumn(note, 2);
        g.Children.Add(note);
        var acts = Row(4);
        if (p.CanRetry)
        {
            var retry = new HyperlinkButton { Content = "Retry", Padding = new Thickness(6, 2, 6, 2), Foreground = Red };
            retry.Click += (_, _) => { p.Retry(); DrawActivity(); };
            AutomationProperties.SetName(retry, "Retry " + p.Name);
            acts.Children.Add(retry);
        }
        if (p.Live)
            acts.Children.Add(StopButton(p.Name, () => { p.Stop(); DrawActivity(); }, 10));
        Grid.SetColumn(acts, 3);
        g.Children.Add(acts);
        return (g, note);
    }

    // ---- Starting, queueing and stopping ---------------------------------------------------

    /// <summary>Called when a job (work, test run, download, update) starts or ends.</summary>
    void ActivityChanged()
    {
        if (DispatcherQueue.HasThreadAccess)
            DrawActivity();
        else
            DispatcherQueue.TryEnqueue(() => DrawActivity());
    }

    void Remember(string title, string note, Step state, IReadOnlyList<Piece>? parts = null)
    {
        finished.Insert(0, new("f:" + Interlocked.Increment(ref queuedIds), title, $"{note} · {DateTime.Now:t}", state, null, null, parts ?? []));
        if (finished.Count > 8)
            finished.RemoveAt(finished.Count - 1);
        if (state == Step.Failed && !trayOpen)
            trouble = true;
        bool live = active != null || bench != null || line.Count > 0 || transfers.Any(t => t.Running) || updateJobs.Values.Any(j => j.Running);
        if (!live && !trouble && !trayOpen)
            doneAt = Environment.TickCount64;
        DrawActivity(true);
    }

    /// <summary>
    /// Tells the first waiting job it is its turn once nothing else holds the engine. It stays in
    /// line until it starts, so a job asked for meanwhile still queues behind it.
    /// </summary>
    void Next()
    {
        if (closing || active != null || bench != null || line.Count == 0)
            return;
        line[0].Turn.TrySetResult(true);
    }

    void Unqueue(Queued q)
    {
        if (line.Remove(q))
            q.Turn.TrySetResult(false);
        Next();
        DrawActivity(true);
    }

    void CancelEverything()
    {
        foreach (var q in line.ToList())
            Unqueue(q);
        active?.Cancel();
        bench?.Cancel();
        foreach (var t in transfers)
            t.Cancel.Cancel();
        foreach (var j in updateJobs.Values.Where(j => j.Running))
            j.Cancel.Cancel();
        DrawActivity(true);
    }
}
