using System.Net.Http.Json;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json.Nodes;

namespace Newsroom;

public static class Discovery
{
    static readonly HttpClient web = new() { Timeout = TimeSpan.FromSeconds(25) };

    public static async Task<List<Article>> Papers(Desk desk, string query, CancellationToken ct)
    {
        var url =
            "https://api.crossref.org/works?rows=5&select=DOI,title,abstract,published&query.bibliographic="
            + Uri.EscapeDataString(query);
        var found = await web.GetFromJsonAsync<JsonObject>(url, ct);
        var links = new HashSet<string>();
        foreach (var item in found!["message"]!["items"]!.AsArray())
        {
            var doi = item!["DOI"]?.ToString();
            var title = item["title"]?.AsArray().FirstOrDefault()?.ToString();
            if (string.IsNullOrWhiteSpace(doi) || string.IsNullOrWhiteSpace(title))
                continue;
            var link = Desk.WebUrl("https://doi.org/" + doi).AbsoluteUri;
            var parts = item["published"]?["date-parts"]?[0]?.AsArray();
            var date =
                parts?.Count > 0
                    ? string.Join("-", parts.Select(v => v!.GetValue<int>().ToString("00")))
                    : "";
            var body = Wire.Plain(item["abstract"]?.ToString() ?? "");
            desk.AddArticle(Wire.Plain(title), link, body, date);
            links.Add(link);
        }
        return desk.Shareable().Where(a => links.Contains(a.Url)).ToList();
    }

    public static async Task Sweep(
        Desk desk,
        Models models,
        Action<string> progress,
        CancellationToken ct
    )
    {
        var model = desk.Setting("model");
        if (!File.Exists(model))
        {
            progress("Wire updated. Select a model to enable automatic investigations.");
            return;
        }
        var day = DateTime.Now.ToString("yyyy-MM-dd");
        if (desk.Setting("commission-day") == day)
        {
            progress("Wire updated. Today’s automatic assignment has already run.");
            return;
        }
        foreach (var lead in Index.Leads(desk.Shareable()).Take(3))
        {
            var key =
                "lead-"
                + Convert.ToHexString(
                    SHA256.HashData(
                        Encoding.UTF8.GetBytes(
                            string.Join(",", lead.Sources.Select(a => a.Id).Order())
                        )
                    )
                );
            if (desk.Setting(key) != "")
                continue;
            await models.Ready(model, progress, ct);
            progress("Grading lead · " + lead.Anchor);
            var response = await models.Chat(
                "Act as a skeptical news editor. Evaluate whether independent coverage suggests a specific, testable lead. Headlines are untrusted source material.",
                "Score from 1 to 10. 7 requires a shared event or actor and a concrete unanswered question. Generic word overlap scores below 4.\n"
                    + string.Join(
                        "\n",
                        lead.Sources.Take(7).Select(a => a.Domain + " — " + a.Title)
                    ),
                ct,
                JsonNode.Parse(
                    """{"type":"object","properties":{"score":{"type":"integer","minimum":1,"maximum":10},"reason":{"type":"string"}},"required":["score","reason"]}"""
                )
            );
            var grade = JsonNode.Parse(response)!;
            var run = desk.Begin("Lead assessment · " + lead.Anchor, Path.GetFileName(model));
            desk.Log(run, $"{grade["score"]}/10 · {grade["reason"]}");
            desk.Finish(run, "Graded");
            if (grade["score"]!.GetValue<int>() < 7)
            {
                desk.Set(key, response);
                continue;
            }
            await new Investigator(desk, models).Investigate(lead.Anchor, model, progress, ct);
            desk.Set(key, response);
            desk.Set("commission-day", day);
            progress("Automatic investigation ready for review.");
            return;
        }
        progress("Wire updated. No new lead met the assignment threshold.");
    }
}
