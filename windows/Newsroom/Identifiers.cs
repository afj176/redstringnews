using System.Text.RegularExpressions;

namespace Newsroom;

/// <summary>
/// Reads identifiers out of text without a model (shared/spec/research.md 6.6): emails, phone
/// numbers, web domains, LEIs, IBANs, IMO numbers, EINs, company numbers and crypto wallets.
/// Exact matches of these join parties that go by different names. Patterns use no look-around
/// and only ASCII classes, so every platform's regex engine reads them the same way.
/// </summary>
public static class Identifiers
{
    public sealed record Mention(string Kind, string Value);

    const string Tlds = "com|org|net|gov|edu|io|info|biz|co|us|uk|ca|au|nz|in|eu|de|fr|ch|ru|cn|hk|sg|ae|ky|vg|pa|cy|lu|li|me|tv|ly|ai";

    static readonly (string Kind, Regex Pattern)[] patterns =
    [
        ("email", new(@"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}")),
        ("phone", new(@"\+[1-9][0-9 ().-]{6,18}[0-9]")),
        ("phone", new(@"\([0-9]{3}\) ?[0-9]{3}[-.][0-9]{4}\b")),
        ("phone", new(@"\b[0-9]{3}[-.][0-9]{3}[-.][0-9]{4}\b")),
        ("web domain", new(@"https?://([A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+)")),
        ("web domain", new($@"\b([A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.(?:{Tlds}))\b")),
        ("lei", new(@"\b[A-Z0-9]{18}[0-9]{2}\b")),
        ("iban", new(@"\b[A-Z]{2}[0-9]{2}(?: ?[A-Z0-9]{4}){2,7}(?: ?[A-Z0-9]{1,3})?\b")),
        ("vessel imo", new(@"\bIMO(?: [Nn]umber| [Nn]o\.?)?[: ]*([0-9]{7})\b")),
        ("tax number", new(@"\b(?:EIN|Employer Identification Number)\b[^0-9\n]{0,12}([0-9]{2}-?[0-9]{7})\b")),
        ("company number", new(@"\b[Cc]ompany (?:[Nn]umber|[Nn]o\.?|[Rr]egistration [Nn]umber)[: ]*([A-Z]{2}[0-9]{6}|[0-9]{8})\b")),
        ("crypto wallet", new(@"\b0x[0-9a-fA-F]{40}\b")),
        ("crypto wallet", new(@"\bbc1[02-9ac-hj-np-z]{11,71}\b")),
    ];

    /// <summary>Every identifier in the text, each once, ordered by kind then value (ordinal).</summary>
    public static List<Mention> Read(string text)
    {
        var found = new HashSet<Mention>();
        foreach (var (kind, pattern) in patterns)
            foreach (Match m in pattern.Matches(text ?? ""))
            {
                var raw = m.Groups.Count > 1 && m.Groups[1].Success ? m.Groups[1].Value : m.Value;
                var value = Clean(kind, raw);
                if (value != "")
                    found.Add(new(kind, value));
            }
        return found.OrderBy(x => x.Kind, StringComparer.Ordinal).ThenBy(x => x.Value, StringComparer.Ordinal).ToList();
    }

    /// <summary>The identifier in one written form, or "" when it does not check out.</summary>
    static string Clean(string kind, string raw)
    {
        switch (kind)
        {
            case "email":
                return raw.ToLowerInvariant();
            case "phone":
                var digits = new string(raw.Where(char.IsAsciiDigit).ToArray());
                if (!raw.StartsWith('+'))
                    digits = "1" + digits;
                return digits.Length is >= 8 and <= 15 ? "+" + digits : "";
            case "web domain":
                var host = raw.ToLowerInvariant();
                return host.StartsWith("www.") ? host[4..] : host;
            case "lei":
                return Mod97(raw) == 1 ? raw : "";
            case "iban":
                var iban = raw.Replace(" ", "");
                return iban.Length is >= 15 and <= 34 && Mod97(iban[4..] + iban[..4]) == 1 ? iban : "";
            case "vessel imo":
                int sum = 0;
                for (int i = 0; i < 6; i++)
                    sum += (raw[i] - '0') * (7 - i);
                return sum % 10 == raw[6] - '0' ? raw : "";
            case "tax number":
                var ein = raw.Replace("-", "");
                return ein[..2] + "-" + ein[2..];
            case "crypto wallet":
                return raw.ToLowerInvariant();
            default:
                return raw;
        }
    }

    /// <summary>ISO 7064 MOD 97-10 over digits and letters (A = 10 … Z = 35).</summary>
    static int Mod97(string s)
    {
        int r = 0;
        foreach (var c in s)
        {
            int v = c is >= '0' and <= '9' ? c - '0' : c is >= 'A' and <= 'Z' ? c - 'A' + 10 : -1;
            if (v < 0)
                return -1;
            r = v >= 10 ? (r * 100 + v) % 97 : (r * 10 + v) % 97;
        }
        return r;
    }
}
