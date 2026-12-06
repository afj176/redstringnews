using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Newsroom;
using static RedString.Theme;

namespace RedString;

public sealed partial class DeskWindow
{
    // ---- Hypotheses ------------------------------------------------------------------

    /// <summary>
    /// The case's connections grouped into accounts (stories.md), each argued both ways: what the
    /// facts show, the innocent account, anyone else who gained, and what would settle it.
    /// </summary>
    UIElement HypothesesTab(CaseFile c, Func<long, Article> article)
    {
        var hypotheses = desk.Hypotheses(c.Id);
        string Model() =>
            File.Exists(desk.Setting("model")) ? desk.Setting("model") : throw new InvalidOperationException("Choose a model on the Models page first.");
        var sceptic = Job(
            "Ask the sceptic",
            async ct =>
            {
                await models.Ready(Model(), Report, ct);
                var added = await desk.Doubt(c.Id, models, ct);
                Did("sceptic");
                Report(added == 0 ? "The sceptic had nothing new to check." : $"{added} doubt{(added == 1 ? "" : "s")} about the hypotheses to check.");
                Draw();
            },
            icon: ""
        );
        sceptic.IsEnabled = hypotheses.Any(h => !desk.Doubted(c.Id, h.Key));
        var page = Column(
            18,
            Split(
                Text(
                    "Connections that share parties and fit in time, told as one account and argued both ways. A hypothesis is a question to settle, never a finding.",
                    13.5,
                    Muted
                ),
                Row(sceptic)
            )
        );
        if (hypotheses.Count == 0)
        {
            page.Children.Add(
                Empty(
                    "",
                    "No hypotheses yet",
                    "A hypothesis needs at least two connections that share a party. Find connections first, then come back.",
                    Act("Open connections", () =>
                    {
                        caseTab = 3;
                        Draw();
                    })
                )
            );
            return page;
        }
        var n = 0;
        foreach (var h in hypotheses)
            page.Children.Add(HypothesisCard(c, h, ++n, article));
        return page;
    }

    UIElement HypothesisCard(CaseFile c, Stories.Hypothesis h, int n, Func<long, Article> article)
    {
        var watched = desk.Watched(c.Id, h.Key);
        var doubted = desk.Doubted(c.Id, h.Key);
        var asked = desk.FollowUps(c.Id).Select(f => (f.Tool, f.Question)).ToHashSet();
        var settled = h.Settle.All(s => asked.Contains((s.Tool, s.Question)));
        var watch = Act(
            watched ? "Watching ✓" : "Watch",
            () =>
            {
                if (watched)
                    desk.UnwatchHypothesis(c.Id, h.Key);
                else
                    desk.WatchHypothesis(c.Id, h.Key);
                Draw();
            },
            watched,
            ""
        );
        var steps = Act(
            settled ? "Steps added" : "Add these steps",
            () =>
            {
                var added = desk.AddSettle(c.Id, h.Key);
                Report(added == 0 ? "Those steps are already follow-ups." : $"{added} follow-up{(added == 1 ? "" : "s")} added.");
                Draw();
            },
            icon: settled ? "" : ""
        );
        steps.IsEnabled = !settled && h.Settle.Count > 0;
        var chips = Flow(6, Chip($"Hypothesis {n:00}", Amber), Chip($"score {h.Score:0.000}"), Chip($"{h.Links.Count} connections"));
        if (watched)
            chips.Children.Add(Chip("Watched", Green));
        if (doubted)
            chips.Children.Add(Chip("Sceptic asked", Blue));
        var head = Split(Column(8, chips, Head(h.Account, 18).Selectable()), Row(6, watch, steps));

        var cast = Flow(6);
        foreach (var m in h.Cast)
            cast.Children.Add(Chip($"{m.Name} · {m.Kind} · {m.Links}", m == h.Cast[0] || m == h.Cast.ElementAtOrDefault(1) ? Red : Soft));

        var timeline = Column(4);
        foreach (var f in h.Timeline)
            timeline.Children.Add(
                Split(
                    Column(1, Text(f.Sentence, 13.5, Ink), Label($"{(f.Date == "" ? "undated" : f.Date)} · {article(f.Source).Domain}", Muted, 11)),
                    new Border()
                )
            );

        var byId = h.Timeline.ToDictionary(f => f.Id);
        UIElement Means(string title, long[] ids)
        {
            var col = Column(3, Label(title.ToUpperInvariant(), ids.Length > 0 ? Amber : Muted, 11));
            foreach (var id in ids)
                col.Children.Add(Text(byId[id].Sentence, 12.5, Soft));
            if (ids.Length == 0)
                col.Children.Add(Text("The facts do not show it.", 12.5, Muted));
            return Card(col, 10);
        }
        var four = new Grid { ColumnSpacing = 8 };
        UIElement[] cells = [Means("Money", h.Money), Means("Motive", h.Motive), Means("Means", h.Means), Means("Opportunity", h.Opportunity)];
        for (var i = 0; i < cells.Length; i++)
        {
            four.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
            Grid.SetColumn((FrameworkElement)cells[i], i);
            four.Children.Add(cells[i]);
        }

        UIElement Lines(string title, List<string> lines, SolidColorBrush tone, string none)
        {
            var col = Column(4, Label(title, tone, 11.5));
            foreach (var line in lines)
                col.Children.Add(Text("· " + line, 13, Soft));
            if (lines.Count == 0)
                col.Children.Add(Text(none, 13, Muted));
            return col;
        }

        var settle = Column(6, Label("WHAT WOULD SETTLE IT", Amber, 11.5));
        foreach (var s in h.Settle)
            settle.Children.Add(Column(2, Text(s.Question, 13.5, Ink), Label($"{s.Tool} · {s.Argument}", Muted, 11)));
        if (h.Settle.Count == 0)
            settle.Children.Add(Text("No step is known for these connections yet.", 13, Muted));

        var brief = Stories.Brief(h, h.Timeline.Select(f => f.Source).Distinct().ToDictionary(id => id, id => article(id).Title));
        var briefBox = new Expander
        {
            Header = Text("Brief for the drafting desk", 14, Ink),
            Content = Text(brief, 12.5, Soft).Selectable(),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
        };
        AutomationProperties.SetName(briefBox, "Brief for the drafting desk");

        return Spine(
            Column(
                16,
                head,
                Column(6, Label("CAST", Muted, 11.5), cast),
                Column(6, Label("TIMELINE", Muted, 11.5), timeline),
                four,
                Lines("THE INNOCENT ACCOUNT", h.Innocent, Green, "No breaker found an innocent account on record yet."),
                Lines("SOMEONE ELSE GAINED", h.Rival, Blue, "No one else is on record as gaining."),
                Column(6, Label("EVIDENCE AGAINST EACH ACCOUNT", Muted, 11.5), Matrix(h, byId)),
                settle,
                briefBox
            ),
            Amber
        );
    }

    /// <summary>The competing-hypotheses matrix: facts down the side, accounts across.</summary>
    static UIElement Matrix(Stories.Hypothesis h, Dictionary<long, Fact> facts)
    {
        var g = new Grid { ColumnSpacing = 12, RowSpacing = 6 };
        g.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
        for (var i = 0; i < 3; i++)
            g.ColumnDefinitions.Add(new() { Width = new GridLength(92) });
        void Put(UIElement e, int row, int col)
        {
            Grid.SetRow((FrameworkElement)e, row);
            Grid.SetColumn((FrameworkElement)e, col);
            g.Children.Add(e);
        }
        g.RowDefinitions.Add(new() { Height = GridLength.Auto });
        Put(Label("Fact", Muted, 11), 0, 0);
        Put(Label("Guilty", Muted, 11), 0, 1);
        Put(Label("Innocent", Muted, 11), 0, 2);
        Put(Label("Someone else", Muted, 11), 0, 3);
        var r = 1;
        foreach (var row in h.Matrix)
        {
            g.RowDefinitions.Add(new() { Height = GridLength.Auto });
            Put(Text(facts[row.Fact].Sentence, 12.5, Soft).Clamp(2), r, 0);
            Put(Cell(row.Guilty), r, 1);
            Put(Cell(row.Innocent), r, 2);
            Put(Cell(row.Rival), r, 3);
            r++;
        }
        return g;
    }

    static UIElement Cell(string value) =>
        Chip(value, value switch
        {
            "for" => Green,
            "against" => Red,
            _ => Muted,
        });
}
