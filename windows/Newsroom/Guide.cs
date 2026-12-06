using System.Reflection;
using System.Text.Json.Nodes;

namespace Newsroom;

/// <summary>
/// Know your desk (guide.md): the things the app can do, each ticked the first time the editor
/// does it, and the tips shown once, when they are useful. There is no tour and no score; the
/// list is what was done and what was not.
/// </summary>
public static class Guide
{
    public sealed record Group(string Id, string Name, string Done);

    /// <summary>One thing the app can do: where it lives (<c>Go</c>) and how to do it.</summary>
    public sealed record Item(string Id, string Group, string Go, string Title, string How);

    public sealed record Tip(string Id, string Title, string Text);

    /// <summary>How far one group is: its items in order, with whether each was done.</summary>
    public sealed record Progress(Group Group, List<(Item Item, bool Done)> Items)
    {
        public int Count => Items.Count(i => i.Done);
        public bool Complete => Count == Items.Count;
    }

    public static readonly List<Group> Groups;
    public static readonly List<Item> Items;
    public static readonly List<Tip> Tips;

    static Guide()
    {
        using var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("guide.guide.json")
            ?? throw new InvalidOperationException("Missing guide.json");
        var root = JsonNode.Parse(new StreamReader(stream).ReadToEnd())!;
        string S(JsonNode? n, string key) => n![key]!.ToString();
        Groups = root["groups"]!.AsArray().Select(g => new Group(S(g, "id"), S(g, "name"), S(g, "done"))).ToList();
        Items = root["items"]!.AsArray().Select(i => new Item(S(i, "id"), S(i, "group"), S(i, "go"), S(i, "title"), S(i, "how"))).ToList();
        Tips = root["tips"]!.AsArray().Select(t => new Tip(S(t, "id"), S(t, "title"), S(t, "text"))).ToList();
    }
}

public sealed partial class Desk
{
    List<string> Ids(string setting) =>
        Setting(setting).Split(',', StringSplitOptions.RemoveEmptyEntries).ToList();

    /// <summary>The ids of what the editor has done, in the order done (setting <c>guide-done</c>).</summary>
    public List<string> Done() => Ids("guide-done").Where(id => Guide.Items.Any(i => i.Id == id)).Distinct().ToList();

    /// <summary>Records that a thing was done. True the first time, for an id the guide has.</summary>
    public bool Did(string id)
    {
        if (!Guide.Items.Any(i => i.Id == id))
            return false;
        var done = Done();
        if (done.Contains(id))
            return false;
        done.Add(id);
        Set("guide-done", string.Join(",", done));
        return true;
    }

    /// <summary>Every group in order, with its items and whether each was done.</summary>
    public List<Guide.Progress> Proficiency()
    {
        var done = Done().ToHashSet();
        return Guide.Groups
            .Select(g => new Guide.Progress(g, Guide.Items.Where(i => i.Group == g.Id).Select(i => (i, done.Contains(i.Id))).ToList()))
            .ToList();
    }

    /// <summary>The next step to offer: the first item of the first group that is not done, or null when set up.</summary>
    public Guide.Item? NextStep()
    {
        var done = Done().ToHashSet();
        var first = Guide.Groups[0].Id;
        return Guide.Items.FirstOrDefault(i => i.Group == first && !done.Contains(i.Id));
    }

    /// <summary>
    /// Ticks what the newsroom has plainly done already, so an editor who was here before the
    /// guide does not start at nothing (guide.md 2.2). Returns how many were newly ticked.
    /// </summary>
    public int CatchUp()
    {
        bool Any(string sql, params object[] args) => Read(sql, r => 1, args).Count > 0;
        var sample = "%." + Sample.Suffix + "/%";
        var found = new List<string>();
        if (File.Exists(Setting("model")))
            found.Add("model");
        if (Setting("sources-setup") == "done")
            found.Add("beat");
        if (Any("SELECT 1 FROM articles WHERE url NOT LIKE $p0 LIMIT 1", sample))
            found.Add("refresh");
        if (Any("SELECT 1 FROM cases WHERE model<>$p0 LIMIT 1", Sample.Model))
            found.Add("investigate");
        if (Any("SELECT 1 FROM links WHERE status<>'new' LIMIT 1"))
            found.Add("judge");
        if (Any("SELECT 1 FROM learned_patterns LIMIT 1"))
            found.Add("learn");
        if (FollowsEnforcement())
            found.Add("enforcement");
        if (OwnTopics().Count > 0)
            found.Add("topic");
        if (Any("SELECT 1 FROM packs LIMIT 1"))
            found.Add("pack-import");
        if (Setting("last-backup") != "")
            found.Add("backup");
        if (Any("SELECT 1 FROM cases WHERE status='Published' AND model<>$p0 LIMIT 1", Sample.Model))
            found.Add("publish");
        return found.Count(Did);
    }

    /// <summary>Whether tips are shown (setting <c>guide-tips</c>, <c>off</c> when not).</summary>
    public bool Tips() => Setting("guide-tips") != "off";

    public void SetTips(bool on) => Set("guide-tips", on ? "" : "off");

    /// <summary>
    /// The tip to show now, or null: null when tips are off, when the guide has no such tip, or
    /// when it was shown before. Taking a tip records it as shown (setting <c>guide-seen</c>).
    /// </summary>
    public Guide.Tip? TakeTip(string id)
    {
        if (!Tips() || Guide.Tips.FirstOrDefault(t => t.Id == id) is not { } tip)
            return null;
        var seen = Ids("guide-seen");
        if (seen.Contains(id))
            return null;
        seen.Add(id);
        Set("guide-seen", string.Join(",", seen));
        return tip;
    }

    /// <summary>
    /// The first start of a new newsroom. True once, when the desk was never welcomed and holds
    /// no case and no article: the app then opens the sample. Every call records the welcome
    /// (setting <c>welcomed</c>), so a newsroom that already has work is never given the sample.
    /// </summary>
    public bool Welcome()
    {
        if (Setting("welcomed") != "")
            return false;
        Set("welcomed", "yes");
        return Cases().Count == 0 && Articles().Count == 0;
    }

    /// <summary>How much the newsroom holds: its sources, passages, facts and parties.</summary>
    public (int Sources, int Passages, int Facts, int Parties) Kept()
    {
        int Count(string table) => Read($"SELECT COUNT(*) FROM {table}", r => r.GetInt32(0))[0];
        return (Count("articles"), Count("passages"), Count("facts"), Count("actors"));
    }

    /// <summary>Whether a case is the fictional sample: nothing done in it is learned or kept (guide.md 4).</summary>
    public bool IsSample(long caseId) =>
        Read("SELECT 1 FROM cases WHERE id=$p0 AND model=$p1", r => 1, caseId, Sample.Model).Count > 0;
}
