using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Newsroom;
using Windows.Storage.Pickers;
using static RedString.Theme;

namespace RedString;

public sealed partial class DeskWindow
{
    // ---- Packs -------------------------------------------------------------------------

    /// <summary>
    /// What the connection finder knows (board.md 4): the packs that come with the app and those
    /// imported, the patterns learned from editors' rulings and the schemes harvested from the record.
    /// </summary>
    UIElement PacksTab()
    {
        Tip("packs");
        var builtin = Packs.Builtin.Select(p => p.Id).ToHashSet();
        var packs = desk.AllPacks();
        var learned = desk.LearnedPatterns();
        var schemes = desk.HarvestLibrary();
        var named = desk.NamedPatterns();
        var page = Column(
            18,
            Split(
                Text(
                    "Packs teach the connection finder the shapes of wrongdoing in one field. Every pack is data only: patterns, breakers and the questions to ask. Import one a colleague shares, or share what this newsroom has learned.",
                    13.5,
                    Soft
                ),
                Row(Act("Import a pack…", () => _ = ImportPackFolder(), true, ""))
            )
        );

        var list = Column(10, SectionTitle("Packs", Count(packs.Count)));
        foreach (var p in packs)
        {
            var info = Column(
                3,
                Head(p.Name, 16),
                Label($"{p.Id} · version {p.Version} · {p.Author}", Muted, 11.5),
                Text(p.About, 13, Soft).Clamp(3),
                Label(
                    $"{Many(p.Sets.Sum(s => s.Patterns.Count), "pattern")} · {Many(p.Breakers.Count, "breaker")} · {Many(p.Lenses.Count, "lens", "lenses")} · {Many(p.Domains.Count, "domain")}",
                    Blue,
                    11.5
                )
            );
            UIElement side = builtin.Contains(p.Id)
                ? Chip("Comes with the app", Green)
                : IconButton(
                    "",
                    $"Remove {p.Name}",
                    () =>
                    {
                        Try(() => desk.RemovePack(p.Id));
                        Draw();
                    }
                );
            list.Children.Add(Card(Split(info, side), 14));
        }
        page.Children.Add(list);

        var mine = Column(
            10,
            SectionTitle("Learned by this newsroom", Count(learned.Count + named.Count)),
            Text("Shapes taken from connections your editors accepted, and shapes they named. They run on every case.", 13, Muted)
        );
        foreach (var p in named.Concat(learned))
            mine.Children.Add(
                Card(Column(2, Text(p["why"]?.ToString() ?? "", 13.5, Ink).Clamp(2), Label(p["id"]?.ToString() ?? "", Muted, 11)), 12)
            );
        if (learned.Count + named.Count == 0)
            mine.Children.Add(Text("Nothing yet. Accept a connection on a case and its shape is learned.", 13, Muted));
        var exportNamed = Act("Export as a pack…", () => _ = ExportPackFolder(false), icon: "");
        exportNamed.IsEnabled = named.Count > 0;
        mine.Children.Add(Row(exportNamed));
        page.Children.Add(mine);

        var harvested = Column(
            10,
            SectionTitle("Harvested schemes", Count(schemes.Count)),
            Text("Schemes read from the public record of enforcement: how others were caught, and what gave them away.", 13, Muted)
        );
        foreach (var s in schemes)
            harvested.Children.Add(
                Card(
                    Column(
                        3,
                        Head(s.First.Name, 15),
                        Text(s.First.Summary, 13, Soft).Clamp(3),
                        Label($"{s.Count} case{(s.Count == 1 ? "" : "s")} · {string.Join(", ", s.Flags.Take(4))}", Amber, 11.5)
                    ),
                    12
                )
            );
        var follows = desk.FollowsEnforcement();
        if (schemes.Count == 0)
            harvested.Children.Add(
                Text(
                    follows
                        ? "None yet. After each refresh, with a model chosen, enforcement press releases on the wire are read for the scheme they describe."
                        : "None yet. Follow enforcement news and, after each refresh, its press releases are read for the scheme they describe. Cases that use such a record teach its scheme too.",
                    13,
                    Muted
                )
            );
        var exportHarvest = Act("Export as a pack…", () => _ = ExportPackFolder(true), icon: "");
        exportHarvest.IsEnabled = schemes.Count > 0;
        var followAct = Act(
            "Follow enforcement news",
            () =>
            {
                var n = desk.FollowEnforcement();
                Did("enforcement");
                Notify("Following enforcement news", $"{Many(n, "source")} added to the wire: {string.Join(", ", Harvest.Feeds.Select(f => f.Name))}.");
                Draw();
            },
            !follows && schemes.Count == 0,
            ""
        );
        harvested.Children.Add(follows ? Row(exportHarvest) : Row(8, followAct, exportHarvest));
        page.Children.Add(harvested);
        return page;
    }

    static string Many(int n, string one, string? many = null) => $"{n} {(n == 1 ? one : many ?? one + "s")}";

    async Task ImportPackFolder()
    {
        var picker = new FolderPicker();
        picker.FileTypeFilter.Add("*");
        WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(this));
        if (await picker.PickSingleFolderAsync() is not { } folder)
            return;
        try
        {
            var pack = desk.ImportPack(folder.Path);
            Did("pack-import");
            Notify("Pack imported", $"{pack.Name} now runs on every case.");
        }
        catch (InvalidDataException e)
        {
            Notify("That pack was refused", e.Message, InfoBarSeverity.Error);
        }
        Draw();
    }

    /// <summary>Asks for the pack's id and names, then a folder, and writes the pack there.</summary>
    async Task ExportPackFolder(bool harvest)
    {
        TextBox Box(string header, string text)
        {
            var box = new TextBox { Header = header, Text = text, MinWidth = 360 };
            AutomationProperties.SetName(box, header);
            return box;
        }
        var id = Box("Pack id (lower case, words joined by -)", harvest ? "harvested" : "our-patterns");
        var name = Box("Name", harvest ? "Harvested schemes" : "Our named patterns");
        var author = Box("Author", "");
        var about = Box("About", "");
        if (await Dialog("Export as a pack", Column(12, id, name, author, about), "Choose a folder…").ShowAsync() != ContentDialogResult.Primary)
            return;
        var picker = new FolderPicker();
        picker.FileTypeFilter.Add("*");
        WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(this));
        if (await picker.PickSingleFolderAsync() is not { } folder)
            return;
        try
        {
            var target = Path.Combine(folder.Path, id.Text.Trim());
            var pack = harvest
                ? desk.ExportHarvest(target, id.Text.Trim(), name.Text.Trim(), author.Text.Trim(), about.Text.Trim())
                : desk.ExportPack(target, id.Text.Trim(), name.Text.Trim(), author.Text.Trim(), about.Text.Trim());
            Notify("Pack written", $"{pack.Name} is in {target}.");
            Did("pack-export");
        }
        catch (InvalidDataException e)
        {
            Notify("The pack could not be written", e.Message, InfoBarSeverity.Error);
        }
    }
}
