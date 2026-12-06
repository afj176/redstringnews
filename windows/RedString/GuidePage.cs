using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Newsroom;
using static RedString.Theme;

namespace RedString;

/// <summary>
/// Know your desk (guide.md): the list of what the app can do, ticked as the editor does each
/// thing; the one next step; the tips shown once; and the banner on the fictional sample.
/// </summary>
public sealed partial class DeskWindow
{
    const string GuideSection = "Know your desk";

    /// <summary>Records that the editor did a thing; the rail's count follows.</summary>
    void Did(string id)
    {
        if (closing)
            return;
        if (!DispatcherQueue.HasThreadAccess)
        {
            DispatcherQueue.TryEnqueue(() => Did(id));
            return;
        }
        if (Attempt(() => desk.Did(id)))
            DrawRail();
    }

    /// <summary>Shows a tip the first time its moment comes (guide.md 3).</summary>
    void Tip(string id)
    {
        if (closing || desk.TakeTip(id) is not { } tip)
            return;
        Notify(
            tip.Title,
            tip.Text,
            InfoBarSeverity.Informational,
            Act(
                "No more tips",
                () =>
                {
                    desk.SetTips(false);
                    toast.IsOpen = false;
                }
            )
        );
    }

    bool Attempt(Func<bool> act)
    {
        try
        {
            return act();
        }
        catch (Exception e)
        {
            Fail(e);
            return false;
        }
    }

    /// <summary>Takes the editor to where a thing is done.</summary>
    void Show(Guide.Item item)
    {
        switch (item.Go)
        {
            case "models":
                Go(ModelSection);
                break;
            case "wire":
                wireTab = "stories";
                Go(WireSection);
                break;
            case "sources":
                wireTab = "sources";
                Go(WireSection);
                break;
            case "beat":
                wireTab = "sources";
                section = WireSection;
                scroll = null;
                OpenBeat("");
                Draw();
                break;
            case "memory":
            case "collections":
            case "safekeeping":
            case "packs":
                memTab = item.Go == "memory" ? "search" : item.Go;
                memParty = 0;
                Go(MemorySection);
                break;
            default:
                Go(CaseSection);
                break;
        }
    }

    /// <summary>The one next step of setting up, or null once set up (guide.md 2.3).</summary>
    UIElement? NextStepCard()
    {
        if (desk.NextStep() is not { } step)
            return null;
        var go = Act(step.Title, () => Show(step), true);
        go.VerticalAlignment = VerticalAlignment.Center;
        return Card(Split(Column(3, Label("Next step", Amber), Text(step.Title, 16), Text(step.How, 13, Muted)), go));
    }

    /// <summary>What the sample is, on the sample case itself (guide.md 4).</summary>
    UIElement SampleBanner()
    {
        var actions = Row(8);
        if (desk.NextStep() is { } step)
            actions.Children.Add(Act(step.Title, () => Show(step), true));
        actions.Children.Add(Act("Remove sample", RemoveSample));
        actions.VerticalAlignment = VerticalAlignment.Center;
        return new Border
        {
            Background = Hex(0x221A10),
            BorderBrush = Hex(0x4A3A1C),
            BorderThickness = new Thickness(0, 0, 0, 1),
            Padding = new Thickness(24, 12, 24, 12),
            Child = Split(
                Column(
                    3,
                    Label("Fictional sample", Amber),
                    Text("Northbrook is made up, for looking around. Nothing you do in it is kept, and it teaches the app nothing.", 13.5, Soft)
                ),
                actions
            ),
        };
    }

    /// <summary>The rail's entry: the name and how much has been done.</summary>
    Button GuideTile()
    {
        var all = desk.Proficiency();
        int done = all.Sum(g => g.Count), total = all.Sum(g => g.Items.Count);
        bool chosen = section == GuideSection;
        var label = Text(GuideSection, 14, chosen ? Ink : Soft);
        if (chosen)
            label.FontWeight = Microsoft.UI.Text.FontWeights.SemiBold;
        label.Visibility = railCompact ? Visibility.Collapsed : Visibility.Visible;
        var count = Label($"{done} of {total} done");
        count.Visibility = label.Visibility;
        var b = Tile(
            Row(12, Glyph("", 17, chosen ? Red : Muted), Column(1, label, count)),
            $"{GuideSection}, {done} of {total} done",
            () => Go(GuideSection),
            chosen ? Hex(0x2B1B17) : Clear,
            chosen ? Hex(0x33201B) : Hex(0x1C1813),
            chosen ? Hex(0x6A2A25) : Clear
        );
        b.Padding = new Thickness(12, 9, 10, 9);
        if (railCompact)
            ToolTipService.SetToolTip(b, $"{GuideSection} · {done}/{total}");
        return b;
    }

    UIElement GuidePage()
    {
        Attempt(() => desk.CatchUp() > 0);
        var all = desk.Proficiency();
        int done = all.Sum(g => g.Count), total = all.Sum(g => g.Items.Count);
        var page = Column(22);
        if (NextStepCard() is { } next)
            page.Children.Add(next);
        foreach (var g in all)
        {
            var group = Column(8, SectionTitle(g.Group.Name, Label($"{g.Count} of {g.Items.Count}", g.Complete ? Green : Muted)));
            if (g.Complete)
                group.Children.Add(Text(g.Group.Done, 13, Green));
            foreach (var (item, did) in g.Items)
            {
                UIElement trailing = did ? Label("Done", Green) : Act("Show me", () => Show(item));
                if (trailing is FrameworkElement f)
                    f.VerticalAlignment = VerticalAlignment.Center;
                if (trailing is Button show)
                    AutomationProperties.SetName(show, "Show me: " + item.Title);
                var mark = Glyph(did ? "" : "", 15, did ? Green : Muted);
                mark.VerticalAlignment = VerticalAlignment.Top;
                mark.Margin = new Thickness(0, 3, 0, 0);
                group.Children.Add(
                    Card(
                        Split(
                            Row(12, mark, Column(3, Text(item.Title, 14.5, did ? Soft : Ink), Text(item.How, 13, Muted))),
                            trailing
                        ),
                        12
                    )
                );
            }
            page.Children.Add(group);
        }
        var tips = new ToggleSwitch { Header = "Show a tip the first time something becomes useful", IsOn = desk.Tips() };
        tips.Toggled += (_, _) => desk.SetTips(tips.IsOn);
        page.Children.Add(tips);
        return Sheet(
            PageTitle(
                GuideSection,
                $"{done} of {total} done. This is not a test: it is what the desk can do, ticked the first time you do each thing."
            ),
            page
        );
    }
}
