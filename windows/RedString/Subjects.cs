using System.Runtime.InteropServices.WindowsRuntime;
using System.Security.Cryptography;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Newsroom;
using Windows.Storage.Streams;
using static RedString.Theme;

namespace RedString;

public sealed partial class DeskWindow
{
    // ---- Subjects and their pictures ------------------------------------------------

    /// <summary>
    /// A subject's picture with its credit, a confirmation step for automatic matches, and a
    /// finder that searches freely licensed collections and the case's own sources.
    /// </summary>
    UIElement SubjectPanel(
        CaseFile c,
        string name,
        string kind,
        string role,
        Func<long, Article> article,
        Action changed,
        Action close,
        CancellationToken ct
    )
    {
        Figure? Current() =>
            desk.Figures(c.Id)
                .FirstOrDefault(f => f.Name.Equals(name, StringComparison.OrdinalIgnoreCase));
        void Ensure()
        {
            if (Current() == null)
                desk.AddFigure(c.Id, name, kind, role);
        }
        var noun = Board.KindName(kind).ToLowerInvariant();
        var shown = new ContentControl
        {
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            IsTabStop = false,
        };
        var note = Text("", 13, Muted);
        var results = Flow(8);
        void Refresh()
        {
            var f = Current();
            var col = Column(8);
            if (f?.HasPicture == true)
            {
                var image = new Image
                {
                    Source = new BitmapImage(new Uri(f.File)) { DecodePixelWidth = 900 },
                    MaxHeight = 320,
                    Stretch = Stretch.Uniform,
                    HorizontalAlignment = HorizontalAlignment.Left,
                };
                AutomationProperties.SetName(image, "Picture of " + name);
                col.Children.Add(image);
                var credit = string.Join(
                    " · ",
                    new[] { f.Credit, f.License, f.Origin }.Where(x => x.Length > 0)
                );
                if (credit.Length > 0)
                    col.Children.Add(Text(credit, 12.5, Soft).Selectable());
                if (f.Page.StartsWith("http"))
                {
                    var page = f.Page;
                    col.Children.Add(Act("Image source and license", () => Open(page), icon: ""));
                }
                if (!f.Confirmed)
                {
                    col.Children.Add(
                        Text(
                            $"Matched automatically. Check that this really is the {noun} in the story before publishing.",
                            13,
                            Amber
                        )
                    );
                    col.Children.Add(
                        Act(
                            $"This is the right {noun}",
                            () =>
                            {
                                desk.ConfirmFigure(c.Id, name);
                                changed();
                                Refresh();
                            },
                            true,
                            ""
                        )
                    );
                }
                col.Children.Add(
                    Act(
                        "Remove picture",
                        () =>
                        {
                            desk.SetPicture(c.Id, name, "", null, false);
                            changed();
                            Refresh();
                        },
                        icon: ""
                    )
                );
            }
            else
                col.Children.Add(Text("No picture yet. Pick one below, or choose a file.", 14, Muted));
            shown.Content = col;
        }

        async Task Pin(Picture p, Func<Task<string>> save)
        {
            try
            {
                note.Text = "Saving the picture…";
                var path = await save();
                Ensure();
                desk.SetPicture(c.Id, name, path, p, true);
                changed();
                Refresh();
                note.Text = "Pinned to the board.";
            }
            catch (Exception e) when (!ct.IsCancellationRequested)
            {
                note.Text = "That picture couldn't be saved: " + e.GetBaseException().Message;
            }
        }

        Button Thumb(Picture p)
        {
            var bitmap = new BitmapImage { DecodePixelWidth = 260 };
            var image = new Image
            {
                Source = bitmap,
                Stretch = Stretch.UniformToFill,
                Width = 132,
                Height = 98,
            };
            _ = Load(bitmap, p.Thumb, ct);
            var free = !p.License.Contains("rights reserved", StringComparison.OrdinalIgnoreCase);
            var tag = Label(free ? p.License : "Reference only", free ? Soft : Amber, 9.5).Clamp(1);
            tag.MaxWidth = 132;
            var button = new Button
            {
                Content = Column(4, image, tag),
                Padding = new Thickness(3),
                Background = Hex(0x17130F),
            };
            var described = $"{p.Title}\n{p.License}{(p.Credit.Length > 0 ? " · " + p.Credit : "")}\n{p.Origin}";
            ToolTipService.SetToolTip(button, described);
            AutomationProperties.SetName(button, "Use picture: " + p.Title);
            button.Click += async (_, _) =>
                await Pin(p, () => Research.Download(p, desk.Root, ct));
            return button;
        }

        var query = new TextBox { Text = name, MinWidth = 260 };
        AutomationProperties.SetName(query, "Picture search");
        bool searching = false;
        async Task Find()
        {
            if (searching || string.IsNullOrWhiteSpace(query.Text))
                return;
            searching = true;
            results.Children.Clear();
            note.Text = "Searching Wikidata, Wikimedia Commons" + (kind == "person" ? "" : ", Openverse") + " and the case's sources…";
            try
            {
                var problems = new List<string>();
                var found = await Research.Pictures(query.Text, kind, c.Draft.Title + " " + c.Draft.Summary + " " + role, ct, problems);
                var mentioned = c
                    .Draft.Claims.Select(x => x.Source)
                    .Distinct()
                    .Select(article)
                    .Where(a =>
                        (a.Title + " " + a.Body).Contains(name, StringComparison.OrdinalIgnoreCase)
                    )
                    .Take(3);
                foreach (var a in mentioned)
                    try
                    {
                        if (await Research.LeadImage(a, ct) is { } lead)
                            found.Add(lead);
                    }
                    catch (Exception) when (!ct.IsCancellationRequested) { }
                foreach (var p in found)
                    results.Children.Add(Thumb(p));
                note.Text =
                    found.Count == 0
                        ? problems.Count > 0 ? "The picture services are busy: " + problems[0] : "Nothing found. Try other words."
                        : "Freely licensed pictures first. Publisher photos are for reference and need permission to publish.";
            }
            catch (Exception e) when (!ct.IsCancellationRequested)
            {
                note.Text = "Search failed: " + e.GetBaseException().Message;
            }
            finally
            {
                searching = false;
            }
        }
        query.KeyDown += async (_, e) =>
        {
            if (e.Key == Windows.System.VirtualKey.Enter)
                await Find();
        };
        var file = Act(
            "Choose file…",
            async () =>
            {
                var picked = await Pick(".png", ".jpg", ".jpeg", ".gif", ".webp");
                if (picked == null)
                    return;
                await Pin(
                    new("", "", picked.Name, "", "", "", "Added by the editor"),
                    async () =>
                    {
                        var bytes = await File.ReadAllBytesAsync(picked.Path, ct);
                        var ext = Research.Sniff(bytes) ?? throw new InvalidDataException("That file is not a picture.");
                        var folder = Path.Combine(desk.Root, "media");
                        Directory.CreateDirectory(folder);
                        var path = Path.Combine(folder, Convert.ToHexString(SHA256.HashData(bytes)) + ext);
                        if (!File.Exists(path))
                            await File.WriteAllBytesAsync(path, bytes, ct);
                        return path;
                    }
                );
            },
            icon: ""
        );
        var finder = Column(
            10,
            SectionTitle("Find a picture"),
            Split(query, Row(Act("Search", async () => await Find(), true, ""), file), 8),
            note,
            results
        );
        var panel = Column(14, shown);
        if (role.Length > 0)
            panel.Children.Insert(0, Text(role, 15, Soft));
        panel.Children.Add(finder);
        if (kind != "person")
            panel.Children.Add(
                Act(
                    "Remove from board",
                    () =>
                    {
                        desk.RemoveFigure(c.Id, name);
                        changed();
                        close();
                    },
                    icon: ""
                )
            );
        Refresh();
        if (Current()?.HasPicture != true)
            panel.Loaded += async (_, _) => await Find();
        return panel;
    }

    static async Task Load(BitmapImage bitmap, string url, CancellationToken ct)
    {
        try
        {
            var bytes = await Research.Bytes(url, ct);
            using var stream = new InMemoryRandomAccessStream();
            await stream.WriteAsync(bytes.AsBuffer());
            stream.Seek(0);
            await bitmap.SetSourceAsync(stream);
        }
        catch (Exception) when (!ct.IsCancellationRequested) { }
        catch (OperationCanceledException) { }
    }

    /// <summary>Adds a person, organization, place, thing or event to a case board.</summary>
    async void AddSubject(long caseId)
    {
        try
        {
            var name = new TextBox { Header = "Name", PlaceholderText = "As the sources write it" };
            var kind = new ComboBox
            {
                Header = "Kind",
                ItemsSource = Desk.Kinds.Select(Board.KindName).ToArray(),
                SelectedIndex = 0,
                MinWidth = 200,
            };
            var role = new TextBox
            {
                Header = "Role in the story",
                PlaceholderText = "For example: contractor that won the bid",
            };
            var dialog = new ContentDialog
            {
                Background = Hex(0x1A1612),
                Resources = DialogPalette(),
                XamlRoot = shell.XamlRoot,
                Title = "Add to the board",
                Content = Column(12, name, kind, role),
                PrimaryButtonText = "Add",
                CloseButtonText = "Cancel",
                DefaultButton = ContentDialogButton.Primary,
            };
            if (await dialog.ShowAsync() != ContentDialogResult.Primary || string.IsNullOrWhiteSpace(name.Text))
                return;
            var who = name.Text.Trim();
            var what = Desk.Kinds[Math.Max(0, kind.SelectedIndex)];
            desk.AddFigure(caseId, who, what, role.Text);
            var file = desk.Cases().First(x => x.Id == caseId);
            if (what == "person" && !file.Meta.People.Any(p => p.Name.Equals(who, StringComparison.OrdinalIgnoreCase)))
                desk.SaveMeta(
                    caseId,
                    file.Meta with { People = [.. file.Meta.People, new(who, role.Text.Trim(), "pending")] }
                );
            Draw();
            OpenEvidence(caseId, (what == "person" ? "p" : "f") + who, Sources(), desk.Exhibits());
        }
        catch (Exception e)
        {
            Fail(e);
        }
    }
}
