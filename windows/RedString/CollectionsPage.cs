using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Newsroom;
using Windows.Storage.Pickers;
using static RedString.Theme;

namespace RedString;

/// <summary>Collections gathered from the memory, and taking them out with citations.</summary>
public sealed partial class DeskWindow
{
    /// <summary>The collection shown: positive for one of the editor's, negative for a case's own.</summary>
    long memCollection;

    sealed record Shown(string Kind, long Ref, string Title, string Text, string Cite, Brush Tone);

    Shown? Describe(string kind, long id)
    {
        switch (kind)
        {
            case "source":
                return desk.ArticleById(id) is { } a
                    ? new(kind, id, a.Title, SourceKinds.Label(SourceKinds.Of(a)).TrimEnd('s'), $"{a.Domain} · {(a.Date.Length > 0 ? Ago(a.Date) : "undated")}", Green)
                    : null;
            case "passage":
                if (desk.PassagesOf([id]).FirstOrDefault() is not { } p || desk.ArticleById(p.Article) is not { } pa)
                    return null;
                return new(kind, id, "“" + Clip(System.Text.RegularExpressions.Regex.Replace(p.Text, @"\s+", " "), 260) + "”", "Passage", $"{pa.Title} · {pa.Domain} · passage {p.Number}", Soft);
            case "fact":
                if (desk.FactsByIds([id]).FirstOrDefault() is not { } f)
                    return null;
                var fa = desk.ArticleById(f.Source);
                return new(kind, id, f.Sentence, f.Status switch { "record" => "Fact · record", "accepted" => "Fact · checked", _ => "Fact" }, $"“{Clip(f.Quote, 160)}” · {fa?.Domain}", Blue);
            case "party":
                return desk.Party(id) is { } party
                    ? new(kind, id, party.Name, "Party", $"{party.Facts} facts from {party.Sources} sources", Red)
                    : null;
            case "link":
                return desk.LinkById(id) is { } l
                    ? new(kind, id, l.Title, "Possible link", l.Detail, Amber)
                    : null;
        }
        return null;
    }

    UIElement CollectionsTab()
    {
        var mine = desk.Collections();
        var cases = desk.Cases();
        if (memCollection > 0 && mine.All(c => c.Id != memCollection))
            memCollection = 0;
        if (memCollection < 0 && cases.All(c => c.Id != -memCollection))
            memCollection = 0;
        if (memCollection == 0)
            memCollection = mine.FirstOrDefault()?.Id ?? (cases.Count > 0 ? -cases[0].Id : 0);

        var nav = Column(6, Label("Your collections"));
        foreach (var c in mine)
            nav.Children.Add(CollectionTile(c.Name, c.Count, c.Id));
        nav.Children.Add(Act("New collection", async () =>
        {
            var name = await AskText("New collection", "Name", "");
            if (name.Length > 0)
            {
                memCollection = desk.AddCollection(name);
                Draw();
            }
        }, icon: ""));
        if (cases.Count > 0)
        {
            nav.Children.Add(new Border { Height = 8 });
            nav.Children.Add(Label("Each case's sources"));
            foreach (var c in cases)
                nav.Children.Add(CollectionTile($"RSN-{c.Id:000} {Clip(c.Draft.Title, 30)}", desk.CaseSources(c.Id).Count, -c.Id));
        }

        if (memCollection == 0)
            return Empty("", "No collections yet", "Choose things on the Search tab, then add them to a collection. Each case also has one of its own, kept in step with its sources.",
                Act("Search the memory", () => { memTab = "search"; Draw(); }, true));

        // Items, with notes that stay with them and keyboard-friendly reordering.
        var items = Column(8);
        string title;
        List<(string Kind, long Ref, string Note)> exportable = [];
        if (memCollection > 0)
        {
            var c = mine.First(x => x.Id == memCollection);
            title = c.Name;
            var kept = desk.Items(c.Id);
            for (int i = 0; i < kept.Count; i++)
            {
                var k = kept[i];
                var shown = Describe(k.Kind, k.Ref);
                if (shown == null)
                {
                    items.Children.Add(Card(Split(Text("This item is no longer on file.", 13, Muted), Act("Remove", () => { desk.RemoveItem(k.Id); Draw(); })), 12));
                    continue;
                }
                exportable.Add((k.Kind, k.Ref, k.Note));
                items.Children.Add(ItemCard(shown, k, i == 0, i == kept.Count - 1));
            }
            if (kept.Count == 0)
                items.Children.Add(Empty("", "Nothing here yet", "Choose facts, passages, sources or parties on the Search tab and add them here.", Act("Search the memory", () => { memTab = "search"; Draw(); })));
        }
        else
        {
            var c = cases.First(x => x.Id == -memCollection);
            title = $"RSN-{c.Id:000} {c.Draft.Title}";
            foreach (var id in desk.CaseSources(c.Id))
                if (Describe("source", id) is { } shown)
                {
                    exportable.Add(("source", id, ""));
                    items.Children.Add(ItemCard(shown, null, true, true));
                }
            foreach (var l in desk.Links(c.Id).Where(l => l.Status == "accepted"))
                if (Describe("link", l.Id) is { } shown)
                {
                    exportable.Add(("link", l.Id, ""));
                    items.Children.Add(ItemCard(shown, null, true, true));
                }
            if (exportable.Count == 0)
                items.Children.Add(Text("This case has no sources yet.", 13, Muted));
        }

        var heading = SectionTitle(title, memCollection > 0
            ? Row(6,
                IconButton("", "Rename collection", async () =>
                {
                    var name = await AskText("Rename collection", "Name", title);
                    if (name.Length > 0)
                    {
                        desk.RenameCollection(memCollection, name);
                        Draw();
                    }
                }),
                IconButton("", "Delete collection", async () =>
                {
                    if (await Confirm($"Delete “{title}”?", "The collection and its notes go. What it points to stays in the memory.", "Delete"))
                    {
                        desk.DeleteCollection(memCollection);
                        memCollection = 0;
                        Draw();
                    }
                }))
            : new Border());

        var main = Column(10, heading, items);
        var export = ExportPanel(title, exportable);
        var grid = new Grid { ColumnSpacing = 20 };
        grid.ColumnDefinitions.Add(new() { Width = new GridLength(250) });
        grid.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
        nav.VerticalAlignment = VerticalAlignment.Top;
        grid.Children.Add(nav);
        var right = MainSide(main, (FrameworkElement)export, 360);
        Grid.SetColumn(right, 1);
        grid.Children.Add(right);
        grid.SizeChanged += (_, e) =>
        {
            bool narrow = e.NewSize.Width < 900;
            grid.ColumnDefinitions[0].Width = new GridLength(narrow ? 0 : 250);
            nav.Visibility = narrow ? Visibility.Collapsed : Visibility.Visible;
        };
        // On a narrow window the list of collections becomes a drop-down above the items.
        var picker = new ComboBox { MinWidth = 260, Header = "Collection" };
        var choices = mine.Select(c => (c.Name, c.Id)).Concat(cases.Select(c => ($"RSN-{c.Id:000} {Clip(c.Draft.Title, 30)}", -c.Id))).ToList();
        foreach (var (name, _) in choices)
            picker.Items.Add(name);
        picker.SelectedIndex = choices.FindIndex(x => x.Item2 == memCollection);
        picker.SelectionChanged += (_, _) => { if (picker.SelectedIndex >= 0) { memCollection = choices[picker.SelectedIndex].Item2; Draw(); } };
        picker.Visibility = Visibility.Collapsed;
        grid.SizeChanged += (_, e) => picker.Visibility = e.NewSize.Width < 900 ? Visibility.Visible : Visibility.Collapsed;
        return Column(12, picker, grid);
    }

    Button CollectionTile(string name, int count, long id)
    {
        bool on = memCollection == id;
        var b = Tile(Split(Text(name, 14, on ? Ink : Soft).Clamp(1), Label(count.ToString())), $"{name}, {count} items",
            () => { memCollection = id; Draw(); },
            on ? Hex(0x2B1B17) : null, null, on ? Hex(0x6A2A25) : null);
        b.Padding = new Thickness(12, 9, 12, 9);
        return b;
    }

    UIElement ItemCard(Shown s, Kept? k, bool first, bool last)
    {
        var col = Column(5, Label(s.Text, s.Tone), Text(s.Title, 15).Selectable(), Text(s.Cite, 12.5, Muted).Clamp(2));
        if (k != null)
        {
            var note = new TextBox { Text = k.Note, PlaceholderText = "Add a note: what to ask, what this proves…", AcceptsReturn = true, TextWrapping = TextWrapping.Wrap };
            AutomationProperties.SetName(note, "Note for " + s.Title);
            note.LostFocus += (_, _) =>
            {
                if (note.Text.Trim() != k.Note)
                    desk.NoteItem(k.Id, note.Text);
            };
            note.Resources["TextControlForeground"] = Amber;
            col.Children.Add(note);
            var tools = Row(4,
                IconButton("", "Move up", () => { desk.MoveItem(k.Id, -1); Draw(); }),
                IconButton("", "Move down", () => { desk.MoveItem(k.Id, 1); Draw(); }),
                IconButton("", "Open", () => OpenThing(s.Kind, s.Ref)),
                IconButton("", "Remove from collection", () => { desk.RemoveItem(k.Id); Draw(); }));
            ((Button)tools.Children[0]).IsEnabled = !first;
            ((Button)tools.Children[1]).IsEnabled = !last;
            return Spine(Split(col, tools), s.Tone);
        }
        return Spine(Split(col, IconButton("", "Open", () => OpenThing(s.Kind, s.Ref))), s.Tone);
    }

    void OpenThing(string kind, long id)
    {
        memTab = "search";
        switch (kind)
        {
            case "party":
                memParty = id;
                break;
            case "source":
                if (desk.ArticleById(id) is { } a)
                    memPick = new Hit("source", a.Id, a.Id, a.Title, a.Body, a.Date, 0);
                break;
            case "passage":
                if (desk.PassagesOf([id]).FirstOrDefault() is { } p && desk.ArticleById(p.Article) is { } pa)
                    memPick = new Hit("passage", p.Id, p.Article, pa.Title, p.Text, pa.Date, 0);
                break;
            case "fact":
                if (desk.FactsByIds([id]).FirstOrDefault() is { } f)
                    memPick = new Hit("fact", f.Id, f.Source, f.Sentence, f.Quote, f.Date, 0);
                break;
            case "link":
                if (desk.LinkById(id) is { } l)
                {
                    OpenCase(l.Case);
                    return;
                }
                break;
        }
        section = MemorySection;
        Draw();
    }

    // ---- Taking it out ---------------------------------------------------------------

    string exportFormat = "pack";
    ExportOptions exportOptions = new();

    /// <summary>The export controls: format, what to include, a live preview, and save.</summary>
    UIElement ExportPanel(string title, List<(string Kind, long Ref, string Note)> things, Action? saved = null)
    {
        var col = Column(12, Head("Take it out as", 20));
        var preview = Text("", 12, Soft);
        preview.FontFamily = Mono;
        preview.IsTextSelectionEnabled = true;
        var counts = Text("", 12.5, Muted);
        var formats = new RadioButtons();
        foreach (var f in Exports.Formats)
            formats.Items.Add(new RadioButton { Content = $"{f.Name} ({f.Extension})", Tag = f.Key });
        formats.MaxColumns = 2;
        var what = Text("", 12.5, Soft);
        formats.SelectedIndex = Math.Max(0, Array.FindIndex(Exports.Formats, f => f.Key == exportFormat));
        AutomationProperties.SetName(formats, "Format");
        var text = new CheckBox { Content = "A copy of each source (evidence pack)", IsChecked = exportOptions.SourceText };
        var trusted = new CheckBox { Content = "Only checked facts and records", IsChecked = exportOptions.TrustedOnly };
        var secret = new CheckBox { Content = "Include confidential sources", IsChecked = exportOptions.Confidential };
        var save = Act("Save", () => { }, true, "");
        Bundle? bundle = null;
        void Refresh()
        {
            exportFormat = Exports.Formats[Math.Max(0, formats.SelectedIndex)].Key;
            exportOptions = new(text.IsChecked == true, trusted.IsChecked == true, secret.IsChecked == true);
            text.IsEnabled = exportFormat == "pack";
            try
            {
                bundle = Exports.Gather(desk, title, things, exportOptions);
                counts.Text = $"{bundle.Facts.Count} facts, {bundle.Sources.Count} sources, {bundle.Parties.Count} parties"
                    + (bundle.LeftOut > 0 ? $" · {bundle.LeftOut} confidential left out" : "");
                var sample = exportFormat switch
                {
                    "facts" => Exports.FactsCsv(bundle),
                    "timeline" => Exports.TimelineCsv(bundle),
                    "citations" => Exports.Citations(desk, bundle),
                    "json" => Exports.Json(desk, bundle),
                    "graph" => Exports.GraphMl(bundle),
                    _ => Exports.Dossier(desk, bundle),
                };
                var lines = sample.Split('\n').Take(10).Select(l => l.Length > 110 ? l[..110] + "…" : l);
                preview.Text = string.Join("\n", lines).TrimEnd();
                var f = Exports.Formats.First(x => x.Key == exportFormat);
                what.Text = f.What;
                ((TextBlock)((StackPanel)save.Content).Children[1]).Text = $"Save {f.Name.ToLowerInvariant()} ({f.Extension})";
                save.IsEnabled = bundle.Facts.Count + bundle.Sources.Count + bundle.Parties.Count + bundle.Links.Count > 0;
            }
            catch (Exception e)
            {
                preview.Text = e.Message;
            }
        }
        formats.SelectionChanged += (_, _) => Refresh();
        foreach (var c in new[] { text, trusted, secret })
            c.Click += (_, _) => Refresh();
        save.Click += async (_, _) =>
        {
            if (bundle == null)
                return;
            var f = Exports.Formats.First(x => x.Key == exportFormat);
            var picker = new FileSavePicker { SuggestedFileName = SafeName(title) + (exportFormat == "pack" ? " evidence" : "") };
            picker.FileTypeChoices.Add(f.Name, new List<string> { f.Extension });
            WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(this));
            var file = await picker.PickSaveFileAsync();
            if (file == null)
                return;
            try
            {
                var b = bundle;
                var o = exportOptions;
                await Task.Run(() => Exports.Write(desk, b, f.Key, file.Path, o));
                Did("export");
                Notify("Saved", $"{f.Name} saved to {file.Path}.", InfoBarSeverity.Success, Act("Show", () => Open(new Uri(Path.GetDirectoryName(file.Path)!).AbsoluteUri)));
                saved?.Invoke();
            }
            catch (Exception e)
            {
                Fail(e);
            }
        };
        col.Children.Add(formats);
        col.Children.Add(what);
        col.Children.Add(Column(6, Label("Include"), text, trusted, secret));
        col.Children.Add(counts);
        col.Children.Add(new Border { Background = Hex(0x110F0D), BorderBrush = Edge, BorderThickness = new Thickness(1), CornerRadius = new CornerRadius(6), Padding = new Thickness(12), Child = preview });
        col.Children.Add(save);
        col.Children.Add(Text("Every fact keeps its exact quotation and a numbered source. Confidential sources stay out unless you include them.", 12, Muted));
        Refresh();
        return Card(col, 18);
    }

    static string SafeName(string s)
    {
        var bad = Path.GetInvalidFileNameChars();
        var clean = new string(s.Select(ch => bad.Contains(ch) ? ' ' : ch).ToArray()).Trim();
        return clean.Length == 0 ? "Red String News" : clean.Length > 60 ? clean[..60].Trim() : clean;
    }

    /// <summary>Export from anywhere: the memory tray, a party file.</summary>
    async Task ShowExport(string title, List<(string Kind, long Ref, string Note)> things)
    {
        ContentDialog? dialog = null;
        var panel = ExportPanel(title, things, () => dialog?.Hide());
        dialog = new ContentDialog
        {
            Background = Hex(0x1A1612),
            Resources = DialogPalette(),
            XamlRoot = shell.XamlRoot,
            Title = "Take out: " + Clip(title, 60),
            Content = new ScrollViewer { Content = panel, MaxHeight = 620 },
            CloseButtonText = "Close",
        };
        dialog.Resources["ContentDialogMaxWidth"] = 720.0;
        await dialog.ShowAsync();
    }
}
