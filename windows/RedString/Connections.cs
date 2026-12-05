using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Newsroom;
using static RedString.Theme;

namespace RedString;

public sealed partial class DeskWindow
{
    // ---- Connections ---------------------------------------------------------------

    static readonly (string Kind, string Title, string Explain, SolidColorBrush Color)[] linkKinds =
    [
        ("chain", "Possible links", "Chains of sourced facts that tie two subjects together through others.", Red),
        ("timing", "Order of events", "Money then a favor, a warning then a denial, a job then oversight.", Amber),
        ("elsewhere", "Also on file", "Subjects of this case that turn up in other cases and other reporting.", Blue),
        ("similar", "Similar findings", "Facts elsewhere in the newsroom that say nearly the same thing.", Green),
    ];

    /// <summary>
    /// What the connection finder proposes for a case, the follow-ups that would settle it,
    /// and the sourced facts it worked from. Every item is a lead for the editor to judge.
    /// </summary>
    UIElement ConnectionsTab(CaseFile c, Func<long, Article> article)
    {
        var links = desk.Links(c.Id);
        var followUps = desk.FollowUps(c.Id);
        var facts = desk.FactsFrom(desk.CaseSources(c.Id));
        var open = followUps.Count(f => f.Status == "open");
        string Model() =>
            File.Exists(desk.Setting("model")) ? desk.Setting("model") : throw new InvalidOperationException("Choose a model on the Models page first.");
        var find = Job(
            links.Count == 0 ? "Find connections" : "Look again",
            async ct =>
            {
                var found = await new Investigator(desk, models).Connect(c.Id, Model(), Report, ct);
                Report(found == 0 ? "No new connections." : $"{found} new possible connections.");
                Draw();
            },
            links.Count == 0,
            ""
        );
        var run = Job(
            $"Run {open} follow-up{(open == 1 ? "" : "s")}",
            async ct =>
            {
                var found = await new Investigator(desk, models).FollowUp(c.Id, Model(), Report, ct);
                Report(found == 0 ? "Follow-ups done. No new connections." : $"Follow-ups done. {found} new possible connections.");
                Draw();
            },
            links.Count > 0,
            ""
        );
        run.IsEnabled = open > 0;
        var page = Column(
            18,
            Split(
                Column(
                    4,
                    Text(
                        "Leads built only from sourced facts the newsroom has read. Each one needs checking: a shared name or a coincidence of dates is not proof of anything.",
                        13.5,
                        Muted
                    ),
                    Label($"{facts.Count} facts from this case's {desk.CaseSources(c.Id).Count} sources · {desk.Holdings().Facts} facts on file in the newsroom", Soft, 12)
                ),
                Row(find, run)
            )
        );
        if (links.Count == 0 && facts.Count == 0)
            page.Children.Add(
                Empty(
                    "",
                    "No connections looked for yet",
                    "Find connections reads this case's sources for facts, checks them against everything on file, and lists what ties together.",
                    find
                )
            );
        foreach (var (kind, title, explain, color) in linkKinds)
        {
            var group = links.Where(l => l.Kind == kind).ToList();
            if (group.Count == 0)
                continue;
            var section = Column(10, SectionTitle(title, Count(group.Count)), Text(explain, 13, Muted));
            foreach (var link in group)
                section.Children.Add(LinkCard(link, color, article));
            page.Children.Add(section);
        }
        page.Children.Add(FollowUpPanel(c, followUps));
        if (facts.Count > 0)
            page.Children.Add(FactPanel(facts, article));
        return page;
    }

    UIElement LinkCard(Link link, SolidColorBrush color, Func<long, Article> article)
    {
        var facts = desk.FactsByIds(link.Facts).ToDictionary(f => f.Id);
        var body = Column(6);
        var lines = link.Detail.Split('\n');
        if (lines.Length > 0 && !lines[0].Contains("[fact "))
            body.Children.Add(Text(lines[0], 13, Muted));
        foreach (var id in link.Facts)
        {
            if (!facts.TryGetValue(id, out var f))
                continue;
            var source = article(f.Source);
            var line = Column(
                2,
                Text(f.Sentence, 14, Ink),
                Text("“" + f.Quote + "”", 13, Soft).Selectable(),
                Label($"{source.Title} · {source.Domain}{(f.Origin == "record" ? " · official record" : "")}", Muted, 11.5)
            );
            var openSource = IconButton("", "Open source", () => Open(source.Url));
            body.Children.Add(Split(line, openSource));
        }
        var actions = Row(
            6,
            Act(
                link.Status == "accepted" ? "Worth pursuing ✓" : "Worth pursuing",
                () =>
                {
                    desk.JudgeLink(link.Id, link.Status == "accepted" ? "new" : "accepted");
                    Draw();
                },
                link.Status == "accepted",
                ""
            ),
            Act(
                "Dismiss",
                () =>
                {
                    desk.JudgeLink(link.Id, "dismissed");
                    Draw();
                },
                icon: ""
            )
        );
        var expander = new Expander
        {
            Header = Column(4, Text(link.Title, 15, Ink).Clamp(2), Label($"{link.Facts.Length} sourced facts · strength {Strength(link.Score)}", color, 11.5)),
            Content = Column(10, body, actions),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            IsExpanded = link.Status == "accepted",
        };
        AutomationProperties.SetName(expander, link.Title);
        return Spine(expander, color);
    }

    /// <summary>Chains the editor has not dismissed whose two ends are both on the board, by card name.</summary>
    List<(string A, string B, string Title)> Leads(long caseId)
    {
        var onBoard = new Dictionary<long, string>();
        var names = desk.Figures(caseId).Select(f => f.Name)
            .Concat(desk.Cases().FirstOrDefault(c => c.Id == caseId)?.Meta.People.Select(p => p.Name) ?? []);
        foreach (var name in names)
            if (desk.Known(name) is { } actor)
                onBoard.TryAdd(actor.Id, name);
        var leads = new List<(string, string, string)>();
        foreach (var link in desk.Links(caseId).Where(l => l.Kind == "chain"))
        {
            var ends = link.Signature.Split(':')[1].Split('-');
            if (ends.Length == 2 && long.TryParse(ends[0], out var a) && long.TryParse(ends[1], out var b)
                && onBoard.TryGetValue(a, out var x) && onBoard.TryGetValue(b, out var y))
                leads.Add((x, y, link.Title));
        }
        return leads;
    }

    static string Strength(double score) => score >= 1 ? "strong" : score >= .5 ? "moderate" : "weak";

    UIElement FollowUpPanel(CaseFile c, List<FollowUp> followUps)
    {
        var panel = Column(10, SectionTitle("Follow-ups", Count(followUps.Count(f => f.Status == "open"))));
        panel.Children.Add(
            Text(
                "Facts that would confirm or rule out the links above, and where to look. Run them, and anything found joins the case.",
                13,
                Muted
            )
        );
        foreach (var f in followUps)
        {
            var row = Column(
                3,
                Text(f.Question, 14, f.Status == "open" ? Ink : Muted),
                Label($"{f.Tool} · {f.Argument}{(f.Status == "done" ? " · done" : "")}", f.Status == "open" ? Amber : Muted, 11.5)
            );
            if (f.Result.Length > 0)
                row.Children.Add(Text(f.Result.Length > 300 ? f.Result[..300] + "…" : f.Result, 12, Muted).Clamp(4));
            panel.Children.Add(
                Card(
                    Split(
                        row,
                        IconButton(
                            "",
                            "Remove follow-up",
                            () =>
                            {
                                desk.DropFollowUp(f.Id);
                                Draw();
                            }
                        )
                    ),
                    12
                )
            );
        }
        // An editor's own line of inquiry, run alongside the proposed ones.
        var question = new TextBox { PlaceholderText = "What do you want to find out?", MinWidth = 260 };
        var tool = new ComboBox
        {
            ItemsSource = Investigator.Tools.Keys.Where(k => k != "images").ToArray(),
            SelectedItem = "donations",
            MinWidth = 140,
        };
        var argument = new TextBox { PlaceholderText = "Name or search words", MinWidth = 200 };
        AutomationProperties.SetName(question, "Follow-up question");
        AutomationProperties.SetName(tool, "Tool");
        AutomationProperties.SetName(argument, "Tool argument");
        panel.Children.Add(
            Flow(
                8,
                question,
                tool,
                argument,
                Act(
                    "Add",
                    () =>
                    {
                        if (string.IsNullOrWhiteSpace(argument.Text))
                            return;
                        desk.AddFollowUp(
                            c.Id,
                            0,
                            string.IsNullOrWhiteSpace(question.Text) ? $"{tool.SelectedItem}: {argument.Text}" : question.Text,
                            tool.SelectedItem?.ToString() ?? "web",
                            argument.Text
                        );
                        Draw();
                    },
                    icon: ""
                )
            )
        );
        return panel;
    }

    UIElement FactPanel(List<Fact> facts, Func<long, Article> article)
    {
        var list = Column(6);
        foreach (var f in facts.OrderBy(f => f.Date.Length == 0).ThenBy(f => f.Date).Take(80))
        {
            var source = article(f.Source);
            var status = f.Status switch
            {
                "accepted" => ("checked", Green),
                "record" => ("record", Blue),
                _ => ("read by model", Muted),
            };
            var text = Column(
                2,
                Text(f.Sentence, 13.5, Ink),
                Text("“" + f.Quote + "”", 12.5, Soft).Selectable().Clamp(3),
                Label($"{source.Domain} · {status.Item1}", status.Item2, 11)
            );
            var actions = Row(
                4,
                IconButton(
                    "",
                    "The source says this",
                    () =>
                    {
                        desk.JudgeFact(f.Id, true);
                        Draw();
                    }
                ),
                IconButton(
                    "",
                    "The source does not say this",
                    () =>
                    {
                        desk.JudgeFact(f.Id, false);
                        Draw();
                    }
                ),
                IconButton("", "Open source", () => Open(source.Url))
            );
            list.Children.Add(Card(Split(text, actions), 10));
        }
        return new Expander
        {
            Header = Column(2, Text("Facts on file for this case", 15, Ink), Label($"{facts.Count} sourced facts · rejecting one removes it from every connection", Muted, 11.5)),
            Content = list,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
        };
    }
}
