using System.Reflection;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

namespace Newsroom;

/// <summary>
/// An editor's own topics, and the ones the newsroom's cases suggest (sources.md 3.3a). The topics
/// that come with the app are a short list; a beat is whatever its editor says it is.
/// </summary>
public static class Topics
{
    /// <summary>A topic the model suggested, and its one sentence of why (sources.md 3.3b).</summary>
    public sealed record Idea(Topic Topic, string Why);

    static string Clean(string? text, int most)
    {
        var s = Regex.Replace(text ?? "", @"\s+", " ").Trim();
        return s.Length > most ? s[..most].TrimEnd() : s;
    }

    static string Resource(string name)
    {
        using var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream("prompts." + name)
            ?? throw new InvalidOperationException("Missing " + name);
        return new StreamReader(stream).ReadToEnd();
    }

    /// <summary>A label as it is kept: every run of whitespace one space, trimmed, at most 40 units.</summary>
    public static string Label(string text) => Clean(text, 40);

    static string Lines(IEnumerable<string> items)
    {
        var lines = items.Select(i => Clean(i, 160)).Where(i => i != "").Select(i => "- " + i).ToList();
        return lines.Count == 0 ? "- (none)" : string.Join("\n", lines);
    }

    /// <summary>What the model is asked: the topics followed, the cases and the wire's headlines, each a list.</summary>
    public static string Question(IEnumerable<string> have, IEnumerable<string> cases, IEnumerable<string> headlines) =>
        Resource("topics-suggest.txt")
            .Replace("{{have}}", Lines(have))
            .Replace("{{cases}}", Lines(cases))
            .Replace("{{headlines}}", Lines(headlines));

    /// <summary>
    /// The model's answer, read with care: each label that makes a topic not among
    /// <paramref name="have"/>, once, with its why (at most 160 units); at most 6. An answer that
    /// is not the JSON asked for gives none.
    /// </summary>
    public static List<Idea> Read(string answer, IReadOnlyCollection<Topic> have)
    {
        var ideas = new List<Idea>();
        JsonNode? root;
        try
        {
            root = JsonNode.Parse(answer);
        }
        catch (JsonException)
        {
            return ideas;
        }
        if (root is not JsonObject o || o["topics"] is not JsonArray list)
            return ideas;
        var keys = have.Select(t => t.Key).ToHashSet(StringComparer.Ordinal);
        foreach (var item in list)
        {
            if (ideas.Count == 6)
                break;
            if (item is not JsonObject i || i["label"] is not JsonValue l || !l.TryGetValue<string>(out var label))
                continue;
            if (Own(label) is not { } topic || !keys.Add(topic.Key))
                continue;
            ideas.Add(new Idea(topic, Clean(i["why"] is JsonValue w && w.TryGetValue<string>(out var why) ? why : "", 160)));
        }
        return ideas;
    }

    /// <summary>
    /// Asks the model which topics the newsroom's cases and wire point to (sources.md 3.3b), and
    /// keeps them. Returns the ideas that were not kept before.
    /// </summary>
    public static async Task<List<Idea>> Ask(Desk desk, Models models, Action<string> log, CancellationToken ct)
    {
        var (cases, headlines) = desk.TopicMaterial();
        if (cases.Count == 0 && headlines.Count == 0)
            return [];
        await models.Ready(desk.Setting("model"), log, ct);
        log("Looking for topics in your cases and wire…");
        var have = desk.AllTopics();
        var answer = await models.Chat(
            Resource("topics-system.txt"),
            Question(have.Select(t => t.Label), cases, headlines),
            ct,
            JsonNode.Parse(Resource("topics-schema.json")),
            600
        );
        var ideas = Read(answer, have);
        var before = desk.TopicIdeas();
        var known = before.Select(i => i.Topic.Key).ToHashSet(StringComparer.Ordinal);
        var fresh = ideas.Where(i => !known.Contains(i.Topic.Key)).ToList();
        desk.KeepTopicIdeas([.. fresh, .. before]);
        return fresh;
    }

    /// <summary>A label's slug: lower case, every run of characters other than a–z and 0–9 one hyphen, trimmed of hyphens.</summary>
    public static string Slug(string label) =>
        Regex.Replace(label.ToLowerInvariant(), "[^a-z0-9]+", "-").Trim('-');

    /// <summary>
    /// The topic an editor's own label makes, or null when it has no letters or digits or is one
    /// of the app's topics (by key or by label, ignoring case). Its key is <c>own-</c> and the
    /// slug; it is searched for as the label, watched for as the slug's words with any whitespace
    /// between them, and names no agency.
    /// </summary>
    public static Topic? Own(string text)
    {
        var label = Label(text);
        var slug = Slug(label);
        if (slug == "")
            return null;
        if (Atlas.Topics.Any(t => t.Key == slug || string.Equals(t.Label, label, StringComparison.OrdinalIgnoreCase)))
            return null;
        return new Topic("own-" + slug, label, [label], slug.Replace("-", @"\s+"), [], false, label);
    }

    /// <summary>
    /// Topics a newsroom's own facts suggest: the industries its sources name (facts of relation
    /// <c>in_industry</c> that are not rejected, from sources that are not confidential), most
    /// named first, then by label in ordinal order; those that are already a topic (by key) or
    /// make none are left out; at most 6.
    /// </summary>
    public static List<Topic> Suggest(IEnumerable<string> industries, IReadOnlyCollection<Topic> have)
    {
        var keys = have.Select(t => t.Key).ToHashSet(StringComparer.Ordinal);
        return industries
            .Select(Own)
            .Where(t => t != null && !keys.Contains(t.Key))
            .GroupBy(t => t!.Key, StringComparer.Ordinal)
            .Select(g => (Topic: g.First()!, Count: g.Count()))
            .OrderByDescending(x => x.Count)
            .ThenBy(x => x.Topic.Label, StringComparer.Ordinal)
            .Take(6)
            .Select(x => x.Topic)
            .ToList();
    }
}

public sealed partial class Desk
{
    /// <summary>The editor's own topics, in the order they were added (setting <c>own-topics</c>, a JSON array of labels).</summary>
    public List<Topic> OwnTopics()
    {
        List<string> labels;
        try
        {
            labels = JsonSerializer.Deserialize<List<string>>(Setting("own-topics", "[]")) ?? [];
        }
        catch (JsonException)
        {
            labels = [];
        }
        return labels.Select(Topics.Own).Where(t => t != null).Select(t => t!).DistinctBy(t => t.Key).ToList();
    }

    /// <summary>The app's topics, then the editor's own.</summary>
    public List<Topic> AllTopics() => [.. Atlas.Topics, .. OwnTopics()];

    /// <summary>Adds an own topic; returns it, the one already there with its key, or null when the label makes none.</summary>
    public Topic? AddOwnTopic(string text)
    {
        if (Topics.Own(text) is not { } topic)
            return null;
        var own = OwnTopics();
        if (own.FirstOrDefault(t => t.Key == topic.Key) is { } there)
            return there;
        own.Add(topic);
        Set("own-topics", JsonSerializer.Serialize(own.Select(t => t.Label)));
        return topic;
    }

    /// <summary>Removes an own topic, from the beat too.</summary>
    public void RemoveOwnTopic(string key)
    {
        Set("own-topics", JsonSerializer.Serialize(OwnTopics().Where(t => t.Key != key).Select(t => t.Label)));
        Set("beat-topics", string.Join(",", Setting("beat-topics").Split(',', StringSplitOptions.RemoveEmptyEntries).Where(k => k != key)));
    }

    /// <summary>
    /// What the model reads to suggest topics (sources.md 3.3b): the titles of the first 20 cases,
    /// and of the first 40 articles that are not confidential. The sample is left out of both.
    /// </summary>
    public (List<string> Cases, List<string> Headlines) TopicMaterial()
    {
        var secret = Read("SELECT article FROM source_info WHERE confidential=1", r => r.GetInt64(0)).ToHashSet();
        return (
            Cases().Where(c => c.Model != Sample.Model).Select(c => c.Draft.Title).Take(20).ToList(),
            Articles().Where(a => !secret.Contains(a.Id) && !a.Url.Contains("." + Sample.Suffix + "/", StringComparison.Ordinal)).Select(a => a.Title).Take(40).ToList()
        );
    }

    /// <summary>The model's ideas still on offer (setting <c>topic-ideas</c>): those that make a topic the desk does not have, each once.</summary>
    public List<Topics.Idea> TopicIdeas()
    {
        var ideas = new List<Topics.Idea>();
        JsonNode? root;
        try
        {
            root = JsonNode.Parse(Setting("topic-ideas", "[]"));
        }
        catch (JsonException)
        {
            return ideas;
        }
        if (root is not JsonArray list)
            return ideas;
        var keys = AllTopics().Select(t => t.Key).ToHashSet(StringComparer.Ordinal);
        foreach (var item in list)
            if (item is JsonObject i
                && i["label"] is JsonValue l && l.TryGetValue<string>(out var label)
                && Topics.Own(label) is { } topic && keys.Add(topic.Key))
                ideas.Add(new Topics.Idea(topic, i["why"] is JsonValue w && w.TryGetValue<string>(out var why) ? why : ""));
        return ideas;
    }

    /// <summary>Keeps the model's ideas, the first 12.</summary>
    public void KeepTopicIdeas(IEnumerable<Topics.Idea> ideas) =>
        Set("topic-ideas", new JsonArray([.. ideas.Take(12).Select(i => (JsonNode)new JsonObject { ["label"] = i.Topic.Label, ["why"] = i.Why })]).ToJsonString());

    /// <summary>Why a suggested topic was suggested: the model's sentence, or empty.</summary>
    public string TopicReason(string key) => TopicIdeas().FirstOrDefault(i => i.Topic.Key == key)?.Why ?? "";

    /// <summary>
    /// Topics suggested and not followed yet: the model's ideas (sources.md 3.3b), then those the
    /// facts suggest (3.3a), each once, at most 6.
    /// </summary>
    public List<Topic> SuggestedTopics() =>
        TopicIdeas().Select(i => i.Topic).Concat(FactTopics()).DistinctBy(t => t.Key).Take(6).ToList();

    List<Topic> FactTopics() =>
        Topics.Suggest(
            Read(
                "SELECT CASE WHEN f.object<>0 THEN a.name ELSE f.value END FROM facts f LEFT JOIN actors a ON a.id=f.object "
                    + "WHERE f.relation='in_industry' AND f.status<>'rejected' "
                    + "AND f.source NOT IN (SELECT article FROM source_info WHERE confidential=1) "
                    + "AND f.source NOT IN (SELECT id FROM articles WHERE url LIKE $p0) ORDER BY f.id",
                r => r.IsDBNull(0) ? "" : r.GetString(0),
                "%." + Sample.Suffix + "/%"
            ),
            AllTopics()
        );
}
