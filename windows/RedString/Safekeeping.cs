using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Newsroom;
using Windows.Security.Credentials.UI;
using Windows.Storage.Pickers;
using static RedString.Theme;

namespace RedString;

/// <summary>Bringing in a reporter's own files, and keeping the newsroom safe and portable.</summary>
public sealed partial class DeskWindow
{
    // ---- Bringing in files -----------------------------------------------------------

    async Task BringInFiles()
    {
        if (!Available())
            return;
        var paths = new List<string>();
        var list = Text("Nothing chosen yet.", 13, Muted);
        void Show() =>
            list.Text = paths.Count == 0 ? "Nothing chosen yet." : string.Join("\n", paths.Take(8).Select(Path.GetFileName)) + (paths.Count > 8 ? $"\n…and {paths.Count - 8} more" : "");
        nint hwnd = WinRT.Interop.WindowNative.GetWindowHandle(this);
        var files = Act("Choose files…", async () =>
        {
            var picker = new FileOpenPicker();
            foreach (var ext in Imports.Supported)
                picker.FileTypeFilter.Add(ext);
            WinRT.Interop.InitializeWithWindow.Initialize(picker, hwnd);
            foreach (var f in await picker.PickMultipleFilesAsync())
                if (!paths.Contains(f.Path))
                    paths.Add(f.Path);
            Show();
        }, icon: "");
        var folder = Act("Choose a folder…", async () =>
        {
            var picker = new FolderPicker();
            picker.FileTypeFilter.Add("*");
            WinRT.Interop.InitializeWithWindow.Initialize(picker, hwnd);
            if (await picker.PickSingleFolderAsync() is { } d && !paths.Contains(d.Path))
                paths.Add(d.Path);
            Show();
        }, icon: "");
        var secret = new CheckBox { Content = "Confidential: never sent to web research, left out of exports unless asked", IsChecked = true };
        var body = Column(12,
            Text("Documents, spreadsheets, email, notes, scans, photos of paper and recordings. Everything stays on this PC and becomes searchable with the rest of the memory.", 13.5, Soft),
            Row(8, files, folder),
            list,
            secret,
            Text("PDF, Word, OpenDocument, Excel, PowerPoint, email (.eml), web pages, text and subtitles. Scans and photos are read with Windows text recognition. Recordings need a model that hears audio. Folders are searched to any depth.", 12, Muted));
        var dialog = Dialog("Bring in files", body, "Bring in");
        dialog.IsPrimaryButtonEnabled = true;
        if (await dialog.ShowAsync() != ContentDialogResult.Primary || paths.Count == 0)
            return;
        bool confidential = secret.IsChecked == true;
        await Work(async ct =>
        {
            var readers = WindowsReaders.For(models, hearing, () => desk.Setting("model"), () => desk.Setting("speech"));
            var results = await Task.Run(() => Imports.Bring(desk, paths, confidential, readers, Report, ct), ct);
            Did("files");
            var added = results.Where(r => r.Added).ToList();
            Report($"Brought in {added.Count} of {results.Count} files.");
            memTab = "search";
            memQuery = "";
            memMode = "sources";
            memPick = null;
            if (section == MemorySection)
                Draw();
            await ShowBrought(results);
        });
    }

    async Task ShowBrought(List<Brought> results)
    {
        var added = results.Where(r => r.Added).ToList();
        var col = Column(8, Text($"{added.Count} added · {results.Count - added.Count} not added", 14));
        foreach (var r in results.Take(60))
        {
            var tone = r.Added ? Green : r.Source > 0 ? Muted : Amber;
            col.Children.Add(Column(1,
                Row(6, Dot(tone), Text(Path.GetFileName(r.Path), 13.5).Clamp(1)),
                r.Note.Length > 0 ? Text(r.Note, 12, Muted) : new Border()));
        }
        var dialog = Dialog("Brought in", col, added.Count > 0 && File.Exists(desk.Setting("model")) ? "Read them for facts" : "Done");
        dialog.CloseButtonText = added.Count > 0 && File.Exists(desk.Setting("model")) ? "Later" : "";
        if (await dialog.ShowAsync() != ContentDialogResult.Primary || added.Count == 0 || !File.Exists(desk.Setting("model")))
            return;
        await Work(async ct =>
        {
            var model = desk.Setting("model");
            await models.Ready(model, Report, ct);
            int n = 0, i = 0;
            foreach (var r in added)
            {
                Report($"Reading {++i} of {added.Count} for facts");
                if (desk.ArticleById(r.Source) is { } a)
                    n += await Facts.Read(desk, models, a, model, ct);
            }
            Report($"{n} new facts on file from your files.");
            Draw();
        });
    }

    // ---- Lock ------------------------------------------------------------------------

    Grid? lockLayer;
    bool locked;

    bool LockWanted => desk.Setting("lock") == "on";

    void BuildLock()
    {
        var title = Display("Locked", 40);
        title.HorizontalAlignment = HorizontalAlignment.Center;
        var note = Text("The newsroom is locked. Unlock with Windows Hello or your Windows PIN.", 14, Muted);
        note.TextAlignment = TextAlignment.Center;
        var unlock = Act("Unlock", () => _ = Unlock(), true, "");
        unlock.HorizontalAlignment = HorizontalAlignment.Center;
        var stack = Column(14, Glyph("", 40, Red), title, note, unlock);
        stack.HorizontalAlignment = HorizontalAlignment.Center;
        stack.VerticalAlignment = VerticalAlignment.Center;
        lockLayer = new Grid { Background = Bg, Visibility = Visibility.Collapsed };
        lockLayer.Children.Add(stack);
        Grid.SetRow(lockLayer, 1);
        Grid.SetRowSpan(lockLayer, 2);
        shell.Children.Add(lockLayer);
    }

    void Lock()
    {
        if (lockLayer == null)
            return;
        locked = true;
        workspace.Visibility = Visibility.Collapsed;
        lockLayer.Visibility = Visibility.Visible;
    }

    async Task Unlock()
    {
        if (!locked)
            return;
        try
        {
            var available = await UserConsentVerifier.CheckAvailabilityAsync();
            if (available != UserConsentVerifierAvailability.Available)
            {
                Notify("Windows Hello is not set up", "Set up a PIN or Windows Hello in Windows Settings › Accounts › Sign-in options. The lock is turned off until then.", InfoBarSeverity.Warning);
                desk.Set("lock", "off");
            }
            else
            {
                var hwnd = WinRT.Interop.WindowNative.GetWindowHandle(this);
                var result = await UserConsentVerifierInterop.RequestVerificationForWindowAsync(hwnd, "Unlock Red String News");
                if (result != UserConsentVerificationResult.Verified)
                    return;
            }
        }
        catch (Exception e)
        {
            Fail(e);
            return;
        }
        locked = false;
        workspace.Visibility = Visibility.Visible;
        lockLayer!.Visibility = Visibility.Collapsed;
    }

    // ---- Safekeeping -----------------------------------------------------------------

    UIElement SafekeepingTab()
    {
        var root = desk.Root;
        var secret = desk.Confidential().Count;

        var lockSwitch = new ToggleSwitch { Header = "Ask for Windows Hello when the newsroom opens or comes back from the notification area", IsOn = LockWanted };
        lockSwitch.Toggled += async (_, _) =>
        {
            if (lockSwitch.IsOn && await UserConsentVerifier.CheckAvailabilityAsync() != UserConsentVerifierAvailability.Available)
            {
                Notify("Windows Hello is not set up", "Set up a PIN or Windows Hello in Windows Settings › Accounts › Sign-in options first.", InfoBarSeverity.Warning);
                lockSwitch.IsOn = false;
                return;
            }
            desk.Set("lock", lockSwitch.IsOn ? "on" : "off");
        };
        var lockCard = Card(Column(10,
            SectionTitle("Lock", Act("Lock now", Lock, icon: "")),
            Text("Someone using this PC while you are away cannot open your sources. Locking hides everything until you unlock with your face, fingerprint or Windows PIN.", 13, Muted),
            lockSwitch));

        bool encrypted = Protection.Encrypted(root);
        var pending = Protection.Pending(root);
        var encryptState = pending switch
        {
            "encrypt" => ("Encryption is turned on at the next start.", Amber),
            "decrypt" => ("Encryption is turned off at the next start.", Amber),
            _ => encrypted ? ("Encrypted for this Windows account.", Green) : ("Not encrypted by Red String News.", Muted),
        };
        var encrypt = Act(encrypted ? "Turn encryption off" : "Encrypt the newsroom's files", () =>
        {
            Protection.Request(root, !encrypted);
            Notify("Set for the next start", "Close and reopen Red String News to finish. The memory cannot be changed while it is open.");
            Draw();
        }, !encrypted && pending.Length == 0, "");
        var cancelEncrypt = pending.Length > 0 ? Act("Undo", () => { Protection.Cancel(root); Draw(); }) : null;
        var encryptCard = Card(Column(10,
            SectionTitle("Encryption"),
            Text("Windows file encryption makes the memory, pictures and kept copies readable only when you are signed in to this Windows account, even if the drive is taken out. Models are left as they are. Needs Windows Pro or higher; BitLocker protects the whole drive and works alongside.", 13, Muted),
            Row(8, Dot(encryptState.Item2), Text(encryptState.Item1, 13.5)),
            cancelEncrypt == null ? encrypt : Row(8, encrypt, cancelEncrypt),
            Text("Deleted sources are overwritten inside the memory, not just unlinked.", 12, Muted)));

        var keepCited = new ToggleSwitch { Header = "Keep a dated copy of every page a story cites", IsOn = desk.Setting("keep-cited") != "off" };
        keepCited.Toggled += (_, _) => desk.Set("keep-cited", keepCited.IsOn ? "on" : "off");
        var copiesCard = Card(Column(10,
            SectionTitle("Copies of cited pages"),
            Text("Pages change and disappear. A copy is kept on this PC with a SHA-256 fingerprint when an investigation cites a page, so you can show what it said. Copies never leave this PC. You can also keep a copy of any source from its reading pane.", 13, Muted),
            keepCited));

        var backupCard = Card(Column(10,
            SectionTitle("Backup and moving to another PC"),
            Text("One file holds the whole memory, pictures and kept copies, with checksums. Back up here and restore there to move. Models are not included; download them again on the new PC.", 13, Muted),
            Flow(8,
                Act("Back up everything…", async () =>
                {
                    var picker = new FileSavePicker { SuggestedFileName = $"Red String News backup {DateTime.Now:yyyy-MM-dd}" };
                    picker.FileTypeChoices.Add("Backup", new List<string> { ".zip" });
                    WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(this));
                    var file = await picker.PickSaveFileAsync();
                    if (file == null)
                        return;
                    await Work(async ct =>
                    {
                        var about = await Task.Run(() => Backup.Create(desk, file.Path, Report, ct), ct);
                        desk.Set("last-backup", DateTime.UtcNow.ToString("O"));
                        Did("backup");
                        Report($"Backed up {about.Sources:N0} sources, {about.Facts:N0} facts and {about.Cases} cases ({Bytes(about.Bytes)}).");
                        Draw();
                    });
                }, true, ""),
                Act("Restore from a backup…", async () =>
                {
                    var picker = new FileOpenPicker();
                    picker.FileTypeFilter.Add(".zip");
                    WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(this));
                    var file = await picker.PickSingleFileAsync();
                    if (file == null)
                        return;
                    try
                    {
                        var about = await Task.Run(() => Backup.Inspect(file.Path));
                        if (!await Confirm("Restore this backup?", $"Made {Ago(about.Created)}: {about.Sources:N0} sources, {about.Facts:N0} facts, {about.Cases} cases. It replaces the memory at the next start. What is here now is moved to a before-restore folder, not deleted.", "Restore at next start"))
                            return;
                        Backup.Stage(root, file.Path);
                        Notify("Ready to restore", "Close and reopen Red String News to finish.");
                        Draw();
                    }
                    catch (Exception e)
                    {
                        Fail(e);
                    }
                }, icon: "")),
            Text(Backup.Staged(root) ? "A restore is waiting for the next start."
                : desk.Setting("last-backup") is { Length: > 0 } last ? $"Last backup {Ago(last)}." : "No backup made yet.", 12.5, Backup.Staged(root) ? Amber : Muted),
            Backup.Staged(root) ? Act("Cancel the restore", () => { Backup.Unstage(root); Draw(); }) : new Border()));

        var secretCard = Card(Column(10,
            SectionTitle("Confidential sources"),
            Text($"{secret:N0} sources are marked confidential. They are searched and read here, but never sent to web research or search engines, never offered to the investigator, and left out of exports unless you include them. Mark any source from its reading pane; files you bring in are confidential unless you say otherwise.", 13, Muted)));

        var grid = new Grid { ColumnSpacing = 16, RowSpacing = 16 };
        grid.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
        var left = Column(16, lockCard, encryptCard, secretCard);
        var right = Column(16, backupCard, copiesCard);
        grid.Children.Add(left);
        Grid.SetColumn(right, 1);
        grid.Children.Add(right);
        grid.SizeChanged += (_, e) =>
        {
            bool narrow = e.NewSize.Width < 820;
            grid.ColumnDefinitions[1].Width = narrow ? new GridLength(0) : new GridLength(1, GridUnitType.Star);
            grid.RowDefinitions.Clear();
            grid.RowDefinitions.Add(new() { Height = GridLength.Auto });
            grid.RowDefinitions.Add(new() { Height = GridLength.Auto });
            Grid.SetColumn(right, narrow ? 0 : 1);
            Grid.SetRow(right, narrow ? 1 : 0);
        };
        return grid;
    }
}
