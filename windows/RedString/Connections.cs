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
        ("brainstorm", "Ideas the facts bear out", "Imagined by the model, then found on the record. Check them like any other lead.", Green),
        ("", "Other leads", "Found by patterns from packs and from what the newsroom learned.", Soft),
    ];

    static readonly (string Label, double Value)[] confidenceSteps =
    [
        ("Any confidence", 0),
        ("At least 50%", .5),
        ("At least 65%", .65),
        ("At least 80%", .8),
    ];

    LinkFilter linkFilter = new();
    long linkFilterCase;
    long whyCase, whyA, whyB;
    List<WhyNot.Path>? whyPaths;

    /// <summary>A layer's string colour as a brush.</summary>
    internal static SolidColorBrush LayerBrush(Layers.Layer layer, byte alpha = 255) =>
        Hex(Convert.ToUInt32(layer.String[1..], 16), alpha);

    /// <summary>
    /// What the connection finder proposes for a case, the follow-ups that would settle it,
    /// and the sourced facts it worked from. Every item is a lead for the editor to judge.
    /// </summary>
    UIElement ConnectionsTab(CaseFile c, Func<long, Article> article)
    {
        if (linkFilterCase != c.Id)
        {
            (linkFilter, linkFilterCase) = (new(), c.Id);
            (whyCase, whyA, whyB, whyPaths) = (c.Id, 0, 0, null);
        }
        var all = desk.AllLinks(c.Id);
        var linkFacts = desk.FactsByIds(all.SelectMany(l => l.Facts).Distinct().ToList()).ToDictionary(f => f.Id);
        var links = linkFilter.Apply(all, linkFacts);
        var followUps = desk.FollowUps(c.Id);
        var facts = desk.FactsFrom(desk.CaseSources(c.Id));
        var open = followUps.Count(f => f.Status == "open");
        string Model() =>
            File.Exists(desk.Setting("model")) ? desk.Setting("model") : throw new InvalidOperationException("Choose a model on the Models page first.");
        var find = Job(
            all.Count == 0 ? "Find connections" : "Look again",
            async ct =>
            {
                var found = await new Investigator(desk, models).Connect(c.Id, Model(), Report, ct);
                Did("connections");
                Report(found == 0 ? "No new connections." : $"{found} new possible connections.");
                Draw();
            },
            all.Count == 0,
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
            all.Count > 0,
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
        if (all.Count == 0 && facts.Count == 0)
            page.Children.Add(
                Empty(
                    "",
                    "No connections looked for yet",
                    "Find connections reads this case's sources for facts, checks them against everything on file, and lists what ties together.",
                    find
                )
            );
        if (all.Count > 0)
            page.Children.Add(FilterBar(all, linkFacts, links.Count));
        var known = linkKinds.Select(k => k.Kind).Where(k => k != "").ToHashSet();
        foreach (var (kind, title, explain, color) in linkKinds)
        {
            var group = links.Where(l => kind == "" ? !known.Contains(l.Kind) : l.Kind == kind).ToList();
            if (group.Count == 0)
                continue;
            var section = Column(10, SectionTitle(title, Count(group.Count)), Text(explain, 13, Muted));
            foreach (var link in group)
                section.Children.Add(LinkCard(c, link, linkFacts, article));
            page.Children.Add(section);
        }
        if (all.Count > 0)
            page.Children.Add(WhyNotPanel(c, linkFacts.Values.Concat(facts)));
        page.Children.Add(FollowUpPanel(c, followUps));
        if (facts.Count > 0)
            page.Children.Add(FactPanel(facts, article));
        return page;
    }

    /// <summary>What the editor asks the list to show (board.md 2). Each change redraws.</summary>
    UIElement FilterBar(List<Link> all, Dictionary<long, Fact> facts, int shown)
    {
        void Set(LinkFilter f)
        {
            if (f == linkFilter)
                return;
            linkFilter = f;
            Draw();
        }
        ComboBox Pick<T>(string name, (string Label, T Value)[] items, T current, Func<T, LinkFilter> with, double width)
        {
            var box = new ComboBox
            {
                ItemsSource = items.Select(i => i.Label).ToArray(),
                SelectedIndex = Math.Max(0, Array.FindIndex(items, i => Equals(i.Value, current))),
                MinWidth = width,
            };
            AutomationProperties.SetName(box, name);
            box.SelectionChanged += (_, _) =>
            {
                if (box.SelectedIndex >= 0)
                    Set(with(items[box.SelectedIndex].Value));
            };
            return box;
        }
        (string, string)[] layers = [("All layers", ""), .. Layers.All.Select(l => (l.Name, l.Id))];
        (string, string)[] patterns = [("All patterns", ""), .. all.Select(l => l.Pattern).Where(p => p != "").Distinct().Order(StringComparer.Ordinal).Select(p => (p, p))];
        (string, long)[] parties =
        [
            ("Anyone", 0L),
            .. facts.Values.SelectMany(f => f.Object == 0 ? [(f.SubjectName, f.Subject)] : new[] { (f.SubjectName, f.Subject), (f.ObjectName, f.Object) })
                .DistinctBy(p => p.Item2).OrderBy(p => p.Item1, StringComparer.Ordinal),
        ];
        TextBox Year(string name, int value, Func<int, LinkFilter> with)
        {
            var box = new TextBox { PlaceholderText = name, Text = value == 0 ? "" : value.ToString(), Width = 92 };
            AutomationProperties.SetName(box, name);
            void Apply() => Set(with(int.TryParse(box.Text.Trim(), out var y) && y is >= 1700 and <= 2100 ? y : 0));
            box.LostFocus += (_, _) => Apply();
            box.KeyDown += (_, e) =>
            {
                if (e.Key == Windows.System.VirtualKey.Enter)
                    Apply();
            };
            return box;
        }
        CheckBox Tick(string label, bool value, Func<bool, LinkFilter> with)
        {
            var box = new CheckBox { Content = label, IsChecked = value, MinWidth = 0 };
            box.Click += (_, _) => Set(with(box.IsChecked == true));
            return box;
        }
        var hidden = all.Count - shown;
        return Column(
            8,
            Flow(
                8,
                Pick("Layer", layers, linkFilter.Layer, v => linkFilter with { Layer = v }, 150),
                Pick("Pattern", patterns, linkFilter.Pattern, v => linkFilter with { Pattern = v }, 150),
                Pick("Party", parties, linkFilter.Party, v => linkFilter with { Party = v }, 150),
                Year("From year", linkFilter.From, v => linkFilter with { From = v }),
                Year("To year", linkFilter.To, v => linkFilter with { To = v }),
                Pick("Confidence", confidenceSteps, linkFilter.Confidence, v => linkFilter with { Confidence = v }, 140),
                Tick("Show weak leads", linkFilter.Weak, v => linkFilter with { Weak = v }),
                Tick("Show dismissed", linkFilter.Dismissed, v => linkFilter with { Dismissed = v })
            ),
            Label(
                hidden == 0 ? $"Showing all {all.Count} connections" : $"Showing {shown} of {all.Count} connections · {hidden} hidden by the filters",
                Muted,
                11.5
            )
        );
    }

    UIElement LinkCard(CaseFile c, Link link, Dictionary<long, Fact> known, Func<long, Article> article)
    {
        var facts = link.Facts.Where(known.ContainsKey).Select(id => known[id]).ToList();
        var layer = Layers.Of(facts);
        var tone = LayerBrush(layer);
        var dismissed = link.Status == "dismissed";
        var body = Column(6);
        var lines = link.Detail.Split('\n');
        if (lines.Length > 0 && lines[0].Length > 0 && !lines[0].Contains("[fact "))
            body.Children.Add(Text(lines[0], 13, Muted));
        foreach (var f in facts)
        {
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
        static IEnumerable<string> Reasons(string lines) =>
            lines.Split('\n', StringSplitOptions.RemoveEmptyEntries).Select(l => l[(l.IndexOf('\t') + 1)..]);
        FrameworkElement Side(string title, IEnumerable<string> reasons, SolidColorBrush color, string none)
        {
            var col = Column(4, Label(title, color, 11.5));
            var any = false;
            foreach (var r in reasons)
            {
                col.Children.Add(Text("· " + r, 13, Soft));
                any = true;
            }
            if (!any)
                col.Children.Add(Text(none, 13, Muted));
            return col;
        }
        var sides = new Grid { ColumnSpacing = 16 };
        sides.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
        sides.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
        var forSide = Side("FOR", Reasons(link.Support), Green, "Nothing on record speaks for it beyond the facts.");
        var againstSide = Side("AGAINST", Reasons(link.Against), Red, "Nothing on record argues against it yet.");
        Grid.SetColumn(againstSide, 1);
        sides.Children.Add(forSide);
        sides.Children.Add(againstSide);
        var settle = Column(6, Label("WHAT WOULD SETTLE IT", Amber, 11.5));
        var steps = Stories.Settle(link, facts);
        var asked = desk.FollowUps(c.Id).Select(f => (f.Tool, f.Question)).ToHashSet();
        foreach (var step in steps)
        {
            var added = asked.Contains((step.Tool, step.Question));
            var add = Act(
                added ? "Added" : "Add as follow-up",
                () =>
                {
                    desk.AddFollowUp(c.Id, link.Id, step.Question, step.Tool, step.Argument);
                    Draw();
                },
                icon: added ? "" : ""
            );
            add.IsEnabled = !added;
            settle.Children.Add(Split(Column(2, Text(step.Question, 13.5, Ink), Label($"{step.Tool} · {step.Argument}", Muted, 11)), add));
        }
        if (steps.Count == 0)
            settle.Children.Add(Text("No step is known for this kind of connection yet.", 13, Muted));
        var actions = Row(6);
        if (dismissed)
            actions.Children.Add(
                Act(
                    "Restore",
                    () =>
                    {
                        desk.JudgeLink(link.Id, "new");
                        Draw();
                    },
                    icon: ""
                )
            );
        else
        {
            actions.Children.Add(
                Act(
                    link.Status == "accepted" ? "Worth pursuing ✓" : "Worth pursuing",
                    () =>
                    {
                        var before = desk.LearnedPatterns().Count;
                        desk.JudgeLink(link.Id, link.Status == "accepted" ? "new" : "accepted");
                        Did("judge");
                        // The sample teaches nothing, and says so once (guide.md 4).
                        if (link.Status != "accepted" && desk.IsSample(link.Case))
                            Tip("sample-judged");
                        if (desk.LearnedPatterns().Count > before)
                            Did("learn");
                        // Learning is said out loud (learn.md 2.1).
                        if (desk.LearnedPatterns().Count > before)
                            Notify("Pattern learned", "Connections of this shape are now looked for on every case. See Memory, Packs.");
                        Draw();
                    },
                    link.Status == "accepted",
                    ""
                )
            );
            var menu = new MenuFlyout { Placement = Microsoft.UI.Xaml.Controls.Primitives.FlyoutPlacementMode.BottomEdgeAlignedLeft };
            foreach (var (key, text) in Breakers.Reasons)
            {
                var item = new MenuFlyoutItem { Text = text };
                item.Click += (_, _) =>
                {
                    desk.JudgeLink(link.Id, "dismissed", key);
                    Did("judge");
                    Draw();
                };
                menu.Items.Add(item);
            }
            var dismiss = new DropDownButton
            {
                Content = Row(8, new FontIcon { Glyph = "", FontSize = 13 }, new TextBlock { Text = "Dismiss" }),
                Flyout = menu,
                Padding = new Thickness(12, 6, 12, 7),
            };
            AutomationProperties.SetName(dismiss, "Dismiss, with a reason");
            actions.Children.Add(dismiss);
        }
        var status = dismissed
            ? "Dismissed" + (Breakers.Reasons.TryGetValue(link.Reason, out var why) ? ": " + why.ToLowerInvariant() : "")
            : $"strength {Strength(link.Score)} · {Math.Round(link.Confidence * 100):0}% confidence";
        var origin = Learned.Origin(link.Pattern, desk.AllPacks());
        var expander = new Expander
        {
            Header = Column(
                4,
                Text(link.Title, 15, dismissed ? Muted : Ink).Clamp(2),
                origin == ""
                    ? Flow(6, Chip(layer.Name, tone), Label($"{facts.Count} sourced fact{(facts.Count == 1 ? "" : "s")} · {status}", dismissed ? Muted : tone, 11.5))
                    : Flow(6, Chip(layer.Name, tone), Chip(origin, Amber), Label($"{facts.Count} sourced fact{(facts.Count == 1 ? "" : "s")} · {status}", dismissed ? Muted : tone, 11.5))
            ),
            Content = Column(14, body, sides, settle, actions),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            IsExpanded = link.Status == "accepted",
        };
        AutomationProperties.SetName(expander, link.Title);
        return Spine(expander, dismissed ? Edge : tone);
    }

    /// <summary>Why are two parties not connected? (board.md 3): the nearest paths and what stopped each.</summary>
    UIElement WhyNotPanel(CaseFile c, IEnumerable<Fact> facts)
    {
        var parties = facts
            .SelectMany(f => f.Object == 0 ? [(f.SubjectName, f.Subject)] : new[] { (f.SubjectName, f.Subject), (f.ObjectName, f.Object) })
            .DistinctBy(p => p.Item2)
            .OrderBy(p => p.Item1, StringComparer.Ordinal)
            .ToArray();
        var panel = Column(
            10,
            SectionTitle("Why not?"),
            Text("Pick two parties to see the nearest chains of facts between them, and what kept each one off the list.", 13, Muted)
        );
        ComboBox Party(string name, long current)
        {
            var box = new ComboBox
            {
                ItemsSource = parties.Select(p => p.Item1).ToArray(),
                SelectedIndex = Array.FindIndex(parties, p => p.Item2 == current),
                PlaceholderText = name,
                MinWidth = 220,
            };
            AutomationProperties.SetName(box, name);
            return box;
        }
        var a = Party("First party", whyA);
        var b = Party("Second party", whyB);
        var ask = Act(
            "Ask",
            () =>
            {
                if (a.SelectedIndex < 0 || b.SelectedIndex < 0)
                    return;
                (whyA, whyB) = (parties[a.SelectedIndex].Item2, parties[b.SelectedIndex].Item2);
                Try(() =>
                {
                    whyPaths = desk.WhyNotConnected(c.Id, whyA, whyB);
                    Did("whynot");
                    Draw();
                });
            },
            icon: ""
        );
        panel.Children.Add(Flow(8, a, b, ask));
        if (whyPaths is { } paths && whyCase == c.Id)
        {
            var known = desk.FactsByIds(paths.SelectMany(p => p.Facts).Distinct().ToList()).ToDictionary(f => f.Id);
            if (paths.Count == 0)
                panel.Children.Add(Text("No chain of four facts or fewer joins them on file.", 13.5, Soft));
            foreach (var path in paths)
            {
                var col = Column(6, Label($"{path.Facts.Length} fact{(path.Facts.Length == 1 ? "" : "s")} · {Math.Round(path.Confidence * 100):0}% confidence", Amber, 11.5));
                foreach (var id in path.Facts)
                    if (known.TryGetValue(id, out var f))
                        col.Children.Add(Text(f.Sentence, 14, Ink));
                foreach (var line in path.Lines)
                    col.Children.Add(Text("· " + line, 13, line == path.Lines[^1] ? Soft : Muted));
                panel.Children.Add(Card(col, 12));
            }
        }
        return panel;
    }

    /// <summary>
    /// Links the editor has not dismissed whose ends are both on the board, by card name, with
    /// the colour of their layer and the weight of their confidence (board.md 1).
    /// </summary>
    List<Board.Lead> Leads(long caseId)
    {
        var onBoard = new Dictionary<long, string>();
        var names = desk.Figures(caseId).Select(f => f.Name)
            .Concat(desk.Cases().FirstOrDefault(c => c.Id == caseId)?.Meta.People.Select(p => p.Name) ?? []);
        foreach (var name in names)
            if (desk.Known(name) is { } actor)
                onBoard.TryAdd(actor.Id, name);
        var links = desk.Links(caseId);
        var facts = desk.FactsByIds(links.SelectMany(l => l.Facts).Distinct().ToList()).ToDictionary(f => f.Id);
        var leads = new List<Board.Lead>();
        foreach (var link in links)
        {
            var mine = link.Facts.Where(facts.ContainsKey).Select(id => facts[id]).ToList();
            var ends = mine.SelectMany(f => new[] { f.Subject, f.Object }).Where(onBoard.ContainsKey).Distinct().ToList();
            if (ends.Count < 2)
                continue;
            var layer = Layers.Of(mine);
            leads.Add(new(onBoard[ends[0]], onBoard[ends[^1]], link.Title, Convert.ToUInt32(layer.String[1..], 16), Layers.Width(link.Confidence), link.Status == "accepted"));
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
            Header = Column(2, Text("Facts on file for this case", 15, Ink), Label($"{facts.Count} sourced fact{(facts.Count == 1 ? "" : "s")} · rejecting one removes it from every connection", Muted, 11.5)),
            Content = list,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
        };
    }
}
