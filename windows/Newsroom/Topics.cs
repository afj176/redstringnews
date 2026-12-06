using System.Text.Json;
using System.Text.RegularExpressions;

namespace Newsroom;

/// <summary>
/// An editor's own topics, and the ones the newsroom's cases suggest (sources.md 3.3a). The topics
/// that come with the app are a short list; a beat is whatever its editor says it is.
/// </summary>
public static class Topics
{
    /// <summary>A label as it is kept: every run of whitespace one space, trimmed, at most 40 units.</summary>
    public static string Label(string text)
    {
        var s = Regex.Replace(text ?? "", @"\s+", " ").Trim();
        return s.Length > 40 ? s[..40].TrimEnd() : s;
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

    /// <summary>Topics this newsroom's facts suggest and it does not have yet (sources.md 3.3a).</summary>
    public List<Topic> SuggestedTopics() =>
        Topics.Suggest(
            Read(
                "SELECT CASE WHEN f.object<>0 THEN a.name ELSE f.value END FROM facts f LEFT JOIN actors a ON a.id=f.object "
                    + "WHERE f.relation='in_industry' AND f.status<>'rejected' "
                    + "AND f.source NOT IN (SELECT article FROM source_info WHERE confidential=1) ORDER BY f.id",
                r => r.IsDBNull(0) ? "" : r.GetString(0)
            ),
            AllTopics()
        );
}
