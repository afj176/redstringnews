using System.Diagnostics;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Newsroom;
using static RedString.Theme;

namespace RedString;

/// <summary>The Updates page, its rail tile and the update jobs behind them (updates.md 4-6).</summary>
public sealed partial class DeskWindow
{
    const string UpdatesSection = "Updates";

    /// <summary>One download or install, for the app or a runtime. Runs beside other work.</summary>
    sealed class UpdateJob(Offer offer)
    {
        public Offer Offer { get; } = offer;
        public CancellationTokenSource Cancel { get; } = new();
        public readonly Stopwatch Clock = Stopwatch.StartNew();
        public long Done;
        public long Total = offer.Bytes;
        public string Phase = "";
        public bool Running = true;
    }

    Latest latest = Latest.None;
    bool checkingUpdates;
    readonly Dictionary<string, UpdateJob> updateJobs = [];
    readonly Dictionary<string, string> updateErrors = [];
    readonly HashSet<string> notesOpen = [];
    readonly ContentControl updatesTile = new()
    {
        HorizontalContentAlignment = HorizontalAlignment.Stretch,
        IsTabStop = false,
        Margin = new Thickness(0, 0, 0, 8),
    };
    readonly DispatcherTimer updateTimer = new() { Interval = TimeSpan.FromHours(6) };
    int verdictStamp;

    static string Product(string kind) =>
        kind switch
        {
            "app" => "Red String News",
            "llama" => "llama.cpp",
            _ => "audio.cpp",
        };

    string InUse(string kind) =>
        kind switch
        {
            "app" => Updates.AppVersion,
            "llama" => Runtimes.Active,
            _ => AudioRuntimes.Active,
        };

    /// <summary>The offer for a kind when it should be shown: newer, not skipped, with a build for this PC.</summary>
    Offer? Pending(string kind) =>
        latest.Of(kind) is { Fits: true } o
        && Updates.Offered(kind, InUse(kind), o.Version, o.Build, desk.Setting("updates-skip-" + kind))
            ? o
            : null;

    int PendingCount => new[] { "app", "llama", "audio" }.Count(k => Pending(k) != null);

    /// <summary>Read the last check, then look again when it is due (updates.md 3.8).</summary>
    void StartUpdates()
    {
        latest = Updates.Load(home);
        DrawUpdatesTile();
        if (desk.Setting("updates-check") != "off" && Updates.Due(desk.Setting("updates-checked")))
            _ = CheckUpdates(true);
        updateTimer.Tick += (_, _) =>
        {
            if (desk.Setting("updates-check") != "off" && Updates.Due(desk.Setting("updates-checked")))
                _ = CheckUpdates(true);
        };
        updateTimer.Start();
    }

    async Task CheckUpdates(bool quiet)
    {
        if (checkingUpdates)
            return;
        checkingUpdates = true;
        RefreshUpdates();
        var before = latest;
        var pendingBefore = new[] { "app", "llama", "audio" }.Where(k => Pending(k) != null).Select(k => Pending(k)!.Version).ToHashSet();
        try
        {
            latest = await Task.Run(() => Updates.Check(home, before, CancellationToken.None));
            desk.Set("updates-checked", latest.Checked);
            Updates.Forget();
            verdictStamp++;
            var fresh = new[] { "app", "llama", "audio" }
                .Select(Pending)
                .Where(o => o != null && !pendingBefore.Contains(o.Version))
                .ToArray();
            if (fresh.Length > 0 && !closing)
                Notify(
                    "Updates ready",
                    fresh.Length > 1
                        ? $"{fresh.Length} updates are available."
                        : $"{Product(fresh[0]!.Kind)} {fresh[0]!.Version} is available.",
                    InfoBarSeverity.Informational,
                    Act("Review", () => { toast.IsOpen = false; Go(UpdatesSection); })
                );
            else if (!quiet && latest.Failed.Length == 0 && PendingCount == 0)
                Report("Everything is up to date.");
            _ = JudgeLibrary(announce: true);
        }
        catch (Exception e) when (!quiet)
        {
            Fail(e);
        }
        catch (Exception) { }
        finally
        {
            checkingUpdates = false;
            RefreshUpdates();
        }
    }

    /// <summary>Redraw what shows update state: the rail tile and, if open, the page.</summary>
    void RefreshUpdates()
    {
        if (closing)
            return;
        DrawUpdatesTile();
        if (section == UpdatesSection)
            Draw();
        else
            live?.Invoke();
    }

    void DrawUpdatesTile()
    {
        int n = PendingCount;
        var job = updateJobs.Values.FirstOrDefault(j => j.Running);
        if (n == 0 && job == null)
        {
            updatesTile.Content = null;
            updatesTile.Visibility = Visibility.Collapsed;
            return;
        }
        updatesTile.Visibility = Visibility.Visible;
        var state = job == null
            ? $"{n} TO REVIEW"
            : job.Done < 0 || job.Phase.Length > 0
                ? "INSTALLING"
                : $"DOWNLOADING · {(job.Total > 0 ? job.Done * 100 / job.Total : 0)}%";
        var title = Text(n == 1 || job != null && n <= 1 ? "Update ready" : "Updates ready", 12.5).Clamp(1);
        var label = Label(state);
        var glyph = Glyph("", 16, Yarn);
        UIElement content = railCompact
            ? glyph
            : Row(10, glyph, Column(2, title, label));
        var tile = Tile(content, "Updates ready", () => Go(UpdatesSection), Hex(0x2B1B17), Hex(0x33201B), Hex(0x6A2A25));
        tile.Padding = new Thickness(11, 10, 8, 10);
        ToolTipService.SetToolTip(tile, "Updates ready");
        updatesTile.Content = tile;
    }

    // ---- Page -----------------------------------------------------------------------------

    UIElement UpdatesPage()
    {
        var check = Act(checkingUpdates ? "Checking…" : "Check now", () => _ = CheckUpdates(false), false, "");
        check.IsEnabled = !checkingUpdates;
        var checkedText =
            latest.Checked.Length > 0 ? "Checked " + Ago(latest.Checked) : "Not checked yet";
        if (latest.Failed.Length > 0)
            checkedText +=
                " · couldn't reach GitHub for "
                + string.Join(" and ", latest.Failed.Select(Product));
        var auto = new ToggleSwitch
        {
            Header = "Look for updates automatically",
            IsOn = desk.Setting("updates-check") != "off",
        };
        auto.Toggled += (_, _) => desk.Set("updates-check", auto.IsOn ? "" : "off");
        var cards = Column(14);
        foreach (var kind in new[] { "app", "llama", "audio" })
            cards.Children.Add(UpdateCard(kind));
        // Progress moves without rebuilding the page.
        live = () =>
        {
            if (updateJobs.Values.Any(j => j.Running))
                for (int i = 0; i < 3; i++)
                    cards.Children[i] = UpdateCard(new[] { "app", "llama", "audio" }[i]);
        };
        return Sheet(
            PageTitle(
                "Updates",
                "Red String News and the engines it runs on. Nothing installs until you say so.",
                check
            ),
            Text(checkedText, 13, Muted),
            cards,
            Column(
                4,
                auto,
                Text(
                    "The app asks GitHub once a day. It sends nothing about you or your newsroom.",
                    12.5,
                    Muted
                )
            )
        );
    }

    UIElement UpdateCard(string kind)
    {
        var offer = latest.Of(kind);
        var pending = Pending(kind);
        var skipped = desk.Setting("updates-skip-" + kind);
        updateJobs.TryGetValue(kind, out var job);
        var ready = kind == "app" && pending != null ? Updates.Downloaded(home, pending) : null;
        var (chip, tone, filled) =
            job is { Running: true } ? (job.Phase.Length > 0 || job.Done < 0 ? "Installing" : "Downloading", Amber, false)
            : ready != null ? ("Ready to install", Green, true)
            : pending != null ? ("Update available", Red, true)
            : offer != null && skipped == offer.Version && Updates.Offered(kind, InUse(kind), offer.Version, offer.Build, "") ? ("Skipped", Muted, false)
            : ("Up to date", Green, false);
        var stack = Column(
            10,
            Split(Head(Product(kind), 22), Chip(chip, tone, filled)),
            Text(
                kind switch
                {
                    "app" => "The newsroom app",
                    "llama" => "Runs the investigation and search models",
                    _ => "Turns recordings into text",
                },
                13,
                Soft
            )
        );
        var inUse = InUse(kind);
        if (kind == "llama" && offer != null && offer.Build == inUse)
            inUse += $" ({offer.Version})";
        var facts = Column(4, Label("In use  " + inUse, Soft, 12));
        if (pending != null || job is { Running: true })
        {
            var o = pending ?? job!.Offer;
            facts.Children.Add(
                Label(
                    "Available  "
                        + o.Version
                        + (kind == "llama" ? " · build " + o.Build : "")
                        + $" · {Bytes(o.Bytes)} download"
                        + (o.Published.Length > 0 ? " · " + Ago(o.Published) : ""),
                    Ink,
                    12
                )
            );
        }
        stack.Children.Add(facts);

        if (updateErrors.TryGetValue(kind, out var error))
            stack.Children.Add(
                Row(10, Text(error, 13, Red).Clamp(3), Act("Try again", () => { updateErrors.Remove(kind); RefreshUpdates(); }))
            );

        if (job is { Running: true })
            stack.Children.Add(JobProgress(job));
        else if (pending != null)
        {
            if (pending.Notes.Length > 0)
                stack.Children.Add(Notes(kind, pending));
            var actions = Row(8);
            if (kind == "app" && Updates.Development)
                actions.Children.Add(Act("Open download page", () => Open(pending.Page), true, ""));
            else if (ready != null)
            {
                stack.Children.Add(Text("Verified against the release's checksum.", 13, Green));
                actions.Children.Add(Act("Restart and install", () => InstallApp(pending, ready), true, ""));
            }
            else
                actions.Children.Add(
                    Act(kind == "app" ? "Download update" : "Update", () => _ = RunUpdate(pending), true, "")
                );
            actions.Children.Add(
                Act("Skip this version", () => { desk.Set("updates-skip-" + kind, pending.Version); RefreshUpdates(); })
            );
            stack.Children.Add(actions);
        }
        else
        {
            var note = offer is { Fits: false } && Updates.Offered(kind, InUse(kind), offer.Version, offer.Build, "")
                ? $"{offer.Version} has no build for this computer yet."
                : "You have the latest version.";
            stack.Children.Add(Text(note, 13, Muted));
            if (chip == "Skipped")
                stack.Children.Add(Act("Undo", () => { desk.Set("updates-skip-" + kind, ""); RefreshUpdates(); }));
        }
        if (kind != "app")
        {
            var previous = Updates.Previous(home, desk, kind);
            if (previous.Length > 0 && job is not { Running: true })
                stack.Children.Add(Act("Go back to " + previous, () => GoBack(kind, previous), false, ""));
            var pinned = kind == "llama" ? Runtimes.Build : AudioRuntimes.Version;
            if (InUse(kind) != pinned)
                stack.Children.Add(Text($"The app was tested with {pinned}.", 12, Muted));
        }
        var card = Card(stack, 22);
        AutomationProperties.SetName(card, Product(kind) + ": " + chip);
        return card;
    }

    UIElement Notes(string kind, Offer offer)
    {
        var lines = offer.Notes.Split('\n').Select(l => l.TrimStart().TrimStart('#', '*', '`').TrimStart()).ToArray();
        bool open = notesOpen.Contains(kind);
        var body = Text(string.Join("\n", open ? lines : lines.Take(8)), 13.5, Soft).Selectable();
        var links = Row(14);
        if (lines.Length > 8)
            links.Children.Add(
                Act(open ? "Show less" : "Show all", () =>
                {
                    if (!notesOpen.Remove(kind))
                        notesOpen.Add(kind);
                    RefreshUpdates();
                })
            );
        if (offer.Page.Length > 0)
            links.Children.Add(Act("Release page", () => Open(offer.Page), false, ""));
        return Column(6, Label("What's new"), body, links);
    }

    /// <summary>Bar and "x of y · speed · time left" for a running job (updates.md 4.2).</summary>
    UIElement JobProgress(UpdateJob job)
    {
        var bar = new ProgressBar
        {
            Height = 6,
            Maximum = Math.Max(1, job.Total),
            Value = Math.Max(0, job.Done),
            IsIndeterminate = job.Done < 0 || job.Phase.Length > 0,
            MaxWidth = 560,
            HorizontalAlignment = HorizontalAlignment.Left,
            MinWidth = 420,
        };
        string text;
        if (job.Phase.Length > 0)
            text = job.Phase;
        else if (job.Done < 0)
            text = "Unpacking…";
        else
        {
            var seconds = job.Clock.Elapsed.TotalSeconds;
            var speed = seconds > 0 ? job.Done / seconds : 0;
            text = $"{Bytes(job.Done)} of {Bytes(job.Total)} · {speed / 1_000_000:0.0} MB/s";
            if (seconds >= 2 && speed > 0)
            {
                var left = (job.Total - job.Done) / speed;
                text += left >= 60 ? $" · about {Math.Ceiling(left / 60):0} min" : $" · about {Math.Ceiling(left):0} s";
            }
        }
        var pause = Act("Pause", () => job.Cancel.Cancel());
        pause.Visibility = job.Done < 0 || job.Phase.Length > 0 ? Visibility.Collapsed : Visibility.Visible;
        return Column(6, bar, Split(Text(text, 12.5, Soft), pause));
    }

    // ---- Jobs -----------------------------------------------------------------------------

    /// <summary>Download (and for runtimes, install) an update beside whatever else runs.</summary>
    async Task RunUpdate(Offer offer)
    {
        var kind = offer.Kind;
        if (updateJobs.TryGetValue(kind, out var running) && running.Running)
            return;
        var job = updateJobs[kind] = new UpdateJob(offer);
        updateErrors.Remove(kind);
        RefreshUpdates();
        ActivityChanged();
        var outcome = Step.Done;
        long shown = 0;
        void Progress(long done, long total)
        {
            job.Done = done;
            job.Total = total;
            if (done < 0 || Environment.TickCount64 - Interlocked.Read(ref shown) > 250)
            {
                Interlocked.Exchange(ref shown, Environment.TickCount64);
                DispatcherQueue.TryEnqueue(() =>
                {
                    DrawUpdatesTile();
                    live?.Invoke();
                });
            }
        }
        try
        {
            if (kind == "app")
            {
                await Task.Run(() => Updates.DownloadApp(home, offer, Progress, job.Cancel.Token));
                if (section != UpdatesSection && !closing)
                    Notify(
                        "Update ready to install",
                        $"Red String News {offer.Version} is downloaded and verified.",
                        InfoBarSeverity.Success,
                        Act("Restart and install", () => { toast.IsOpen = false; InstallApp(offer, Updates.Downloaded(home, offer)!); })
                    );
            }
            else
            {
                await Task.Run(() =>
                    Updates.InstallRuntime(
                        home,
                        desk,
                        offer,
                        Progress,
                        phase => DispatcherQueue.TryEnqueue(() => { job.Phase = phase; live?.Invoke(); DrawUpdatesTile(); }),
                        job.Cancel.Token
                    )
                );
                // The engine reloads with the new build the next time it is needed.
                if (kind == "llama")
                    models.Stop();
                else
                    hearing.Stop();
                verdictStamp++;
                Notify(
                    $"Now using {Product(kind)} {offer.Build}",
                    kind == "llama" ? "Models load with it from now on." : "Recordings use it from now on.",
                    InfoBarSeverity.Success,
                    Updates.Previous(home, desk, kind) is { Length: > 0 } previous
                        ? Act("Go back", () => { toast.IsOpen = false; GoBack(kind, previous); })
                        : null
                );
            }
        }
        catch (OperationCanceledException)
        {
            Report("Update paused. It picks up where it stopped.");
            outcome = Step.Stopped;
        }
        catch (Exception e)
        {
            updateErrors[kind] = e.GetBaseException().Message;
            outcome = Step.Failed;
        }
        finally
        {
            job.Running = false;
            updateJobs.Remove(kind);
            if (!closing)
            {
                Remember(
                    $"Update {Product(kind)}",
                    outcome switch
                    {
                        Step.Done => kind == "app" ? "Downloaded, ready to install" : $"Now using {offer.Build}",
                        Step.Stopped => "Paused. It picks up where it stopped",
                        _ => updateErrors[kind],
                    },
                    outcome
                );
                RefreshUpdates();
                if (section == ModelSection)
                    Draw();
            }
        }
    }

    void GoBack(string kind, string previous)
    {
        if (kind == "llama" && !Available())
            return;
        Updates.Switch(home, desk, kind, previous);
        if (kind == "llama")
            models.Stop();
        else
            hearing.Stop();
        verdictStamp++;
        Notify(
            $"Now using {Product(kind)} {previous}",
            kind == "llama" ? "Models load with it from now on." : "Recordings use it from now on."
        );
        RefreshUpdates();
        if (section == ModelSection)
            Draw();
    }

    async void InstallApp(Offer offer, string package)
    {
        try
        {
            var running = active != null ? status.Text + " is still running. " : "";
            if (
                !await Confirm(
                    $"Install Red String News {offer.Version}?",
                    running + "The app closes, installs the update and opens again. Anything running now stops; downloads resume later.",
                    "Restart and install"
                )
            )
                return;
            Updates.StartInstall(home, package);
            Quit();
        }
        catch (Exception e)
        {
            updateErrors["app"] = e.GetBaseException().Message;
            RefreshUpdates();
        }
    }

    // ---- Models llama.cpp can't read (updates.md 4.3) --------------------------------------

    /// <summary>Judge every chat or embedding model in the library, then redraw the Models page.</summary>
    async Task JudgeLibrary(bool announce = false)
    {
        var models = library?.Where(m => m.Info != null && !m.IsSpeech).ToArray() ?? [];
        var blockedBefore = models
            .Select(m => (m, v: Updates.Known(Newsroom.Header.Of(m.Info!))))
            .Where(p => p.v is { Ready: false, Offer: null })
            .Select(p => p.m.Path)
            .ToHashSet();
        bool changed = false;
        foreach (var header in models.Select(m => Newsroom.Header.Of(m.Info!)).Distinct())
        {
            if (closing)
                return;
            var before = Updates.Known(header);
            var after = await Judge(header);
            changed |= before != after;
        }
        if (!changed || closing)
            return;
        verdictStamp++;
        if (section == ModelSection)
            Draw();
        if (!announce)
            return;
        // A model that no release could read before, and one can now.
        var current = desk.Setting("model");
        foreach (var m in models.Where(m => blockedBefore.Contains(m.Path)))
            if (Updates.Known(Newsroom.Header.Of(m.Info!)) is { Ready: false, Offer: { } offer })
            {
                Notify(
                    $"{m.Title} can run now",
                    $"llama.cpp {offer.Version} can read it.",
                    InfoBarSeverity.Informational,
                    Act("Update llama.cpp", () => { toast.IsOpen = false; _ = RunUpdate(offer); })
                );
                break;
            }
    }

    Task<Verdict> Judge(Header header) => Task.Run(() => Updates.Judge(home, header, latest, CancellationToken.None));

    /// <summary>The card that blocks a model (or weights on Discover), or null when llama.cpp can read it.</summary>
    UIElement? BlockedCard(string name, Verdict? verdict, bool weights, Action retry)
    {
        if (verdict == null || verdict.Ready)
            return null;
        var need = verdict.Need!;
        updateJobs.TryGetValue("llama", out var job);
        if (verdict.Unsupported)
            return Spine(
                Column(
                    8,
                    Head(weights ? "No llama.cpp release can read these weights yet" : "No llama.cpp release can read this model yet", 17),
                    Text(
                        $"{name} uses the {need.Name} {need.Kind}. Support usually arrives within days of a new model; the app will tell you when an update can read it.",
                        13.5,
                        Soft
                    )
                ),
                Red
            );
        var text = $"{name} uses the {need.Name} {need.Kind}, which llama.cpp {Runtimes.Active} can't read.";
        var actions = Row(8);
        if (verdict.Offer is { } offer)
        {
            text += Updates.BuildNumber(offer.Version) >= 0
                ? $" The newest llama.cpp build, {offer.Build}, can. It is newer than the latest stable release."
                : $" llama.cpp {offer.Version} ({offer.Build}) can.";
            if (job is not { Running: true })
                actions.Children.Add(Act("Update llama.cpp", () => _ = RunUpdate(offer), true, ""));
            actions.Children.Add(Act("See updates", () => Go(UpdatesSection)));
        }
        else
        {
            text += " Couldn't reach GitHub to find an update.";
            actions.Children.Add(Act("Try again", retry));
        }
        var stack = Column(
            8,
            Head(weights ? "These weights need a newer llama.cpp" : "This model needs a newer llama.cpp", 17),
            Text(text, 13.5, Soft)
        );
        if (job is { Running: true })
            stack.Children.Add(JobProgress(job));
        stack.Children.Add(actions);
        return Spine(stack, Amber);
    }

    /// <summary>The toast for a load that failed because llama.cpp is too old (updates.md 4.3).</summary>
    void TooOld(RuntimeTooOldException e)
    {
        status.Text = e.Message;
        Notify(
            "That didn't work",
            e.Message,
            InfoBarSeverity.Error,
            Act("Find an update", () =>
            {
                toast.IsOpen = false;
                Updates.Forget();
                Go(ModelSection);
                _ = JudgeLibrary();
            })
        );
    }
}
