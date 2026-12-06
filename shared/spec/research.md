# Research: the wire, web research, public records, the investigator, facts, connections and discovery

Reference implementation: `windows/Newsroom/Wire.cs`, `Research.cs`, `Records.cs`, `Investigator.cs`, `Facts.cs`, `Connections.cs`, `Discovery.cs`, with the helpers they call in `Desk.cs`, `Memory.cs`, `Holdings.cs`, `Semantic.cs`, `Snapshots.cs` and `Models.cs`, and their callers in `windows/RedString/*.cs`.

Every string in `code font` below is verbatim. `{name}` inside a quoted string is an interpolation point. Model prompts are **not** repeated here; they live in `shared/prompts/` and each section names the file and lists its placeholders.

---

## 0. Conventions that apply everywhere

These are .NET behaviours the other apps must reproduce, because they change what a model sees or what is stored.

1. **String lengths, slices and caps count UTF-16 code units**, not bytes, scalars or graphemes. "First 18000 characters" means the first 18000 UTF-16 units (C# `s[..n]`). A cut can split a surrogate pair; Windows does not guard against that.
2. **Case-insensitive comparisons** (`Contains`, `IndexOf`, `Equals`, `DistinctBy`) are *ordinal ignore-case*: compare char by char after invariant upper-casing. No culture rules, no normalisation (NFC/NFD are different strings).
3. **`ToLowerInvariant` / `ToUpperInvariant`** = Unicode invariant simple case mapping.
4. **Regular expressions** are .NET flavour. `\d` matches any Unicode decimal digit, `\w` and `\b` are Unicode-aware, `\p{L}`, `\p{N}`, `\p{Lu}` are Unicode categories. `RegexOptions.Singleline` makes `.` match `\n`. Unless a regex below says "ignore case", it is case-sensitive.
5. **Sets keep insertion order.** Wherever the code builds a `HashSet`/`Dictionary` and later enumerates it, the enumeration order is insertion order (nothing is removed from those sets). Tie-breaking in every "order by" is *stable* (LINQ `OrderBy` is stable): equal keys keep their input order. `MaxBy` returns the *first* element with the maximum.
6. **Sorting strings** with LINQ's default comparer (`OrderBy(a => a.Date)`, `.Order()` of terms) is culture-aware on Windows (en-US). For the ASCII digits, letters, `-`, `:`, `.`, `T`, `Z` that appear in dates and lowercase terms this gives the same result as ordinal order except that culture order ignores hyphens at first pass; implementations should use ordinal order and record this as the only known difference.
7. **JSON written into prompts** (the evidence lines and the draft packet) is produced by `System.Text.Json` with its *default* encoder. Reproduce it byte for byte as described in `json-encoding.md` (verified against .NET 10).
8. **`Environment.NewLine` on Windows is `\r\n`.** It appears only where the code uses `AppendLine` (noted below: the draft packet, PDF text, the property lines of a Wikidata profile's facts (3.6), and the lines of an "elsewhere" link's detail). Everything else joins with `\n`.
9. **"Plain" text** (`Wire.Plain(html)`): replace every match of `<[^>]+>` with one space, HTML-decode entities (named, decimal, hex; `WebUtility.HtmlDecode`), replace every run of `\s+` with one space, trim.
10. **`E(s)`** = `Uri.EscapeDataString(s.Trim())`: UTF-8, percent-encode everything except `A–Z a–z 0–9 - _ . ~`, uppercase hex, space is `%20`.
11. **Money** (`Money(n)`): parse the JSON value as an invariant double; format as en-US currency with no decimals: `$1,234`, negative `-$1,234`. Unparseable → empty string.
12. **`Short(s, n)`**: `s` if its length ≤ n, else `s[..n].TrimEnd() + "…"` (U+2026).
13. **`Title(s)`** (records in capitals): only when `s == s.ToUpperInvariant()`; then lower-case it, apply .NET `TextInfo.ToTitleCase` (invariant culture: first letter of each word upper-case, the rest lower; words are split at spaces and punctuation, so `SMITH-JONES` → `Smith-Jones`, `O'BRIEN` → `O'brien`), then replace whole words matching `\b(Llc|Inc|Lp|Llp|Usa|Us|Pac|Na|Ii|Iii|Iv)\b` (case-sensitive) with their upper-case form. Otherwise return `s` unchanged.
14. **`Natural(name)`**: trim; split at the first comma into two trimmed parts; if there are two parts, the second is non-empty and does not match `^(inc|llc|ltd|jr|sr|corp|co|lp)\.?$` (ignore case), the name becomes `second + " " + first`. Then `Title(...)`. `SNYDER, RICHARD D.` → `Richard D. Snyder`.
15. **`Bare(name)`**: remove every `\s*\([^)]*\)`, then trim. `Agency (EPA)` → `Agency`.
16. **Dates.** `"O"` format means .NET round-trip UTC: `yyyy-MM-ddTHH:mm:ss.fffffffZ` (seven fractional digits, `Z`). Article dates are stored as text and sorted as text, so the exact format matters.
17. **Rounding.** `Math.Round(x, 3)` rounds half to even.
18. **`Article.Domain`**: `"your files"` when the URL starts with `file:` (ignore case); otherwise the URL's IDN host (punycode decoded to Unicode) with *every* occurrence of `www.` removed.
19. **Exception messages** that the app writes itself are verbatim below. Messages produced by the HTTP stack or parsers (timeouts, DNS failures, XML errors) are platform text and may differ; they appear in tool output and feed status only as `{message}`.

---

## 1. The wire

### 1.1 Default feeds

Seeded once, the first time a desk is opened, in this order, then the setting `feeds-seeded` is set to `yes` so deleted defaults never come back. The defaults are American (NPR, PBS NewsHour, ProPublica, ICIJ); anyone elsewhere adds their own and removes these. A newsroom seeded with the older UK defaults has them swapped once (`data.md` 5.2, setting `feeds-us`). Feeds have no names: the interface shows the host.

| # | URL |
|---|---|
| 1 | `https://feeds.npr.org/1001/rss.xml` |
| 2 | `https://www.pbs.org/newshour/feeds/rss/headlines` |
| 3 | `https://www.propublica.org/feeds/propublica/main` |
| 4 | `https://www.icij.org/feed/` |

`AddFeed(url)`: `WebUrl(url.Trim())` (below), stored as its normalised absolute URI, `INSERT OR IGNORE` (feed URLs are unique). New feeds are enabled with status `Ready`.

`WebUrl(value)`: must parse as an absolute URI with scheme `http` or `https` and no user-info, else throw `ArgumentException("Enter an HTTP or HTTPS address.")`. Normalisation is .NET `Uri.AbsoluteUri`: scheme and host lower-cased, default port removed, empty path becomes `/`, unreserved percent-escapes decoded, non-ASCII escaped.

### 1.2 Wire HTTP client

A separate client from research (no address guard):

- User-Agent: `RedStringNews/1.0`
- Timeout: 22 seconds. Maximum response size: 3,000,000 bytes.
- No automatic decompression, default redirect handling (.NET: up to 50 redirects, never HTTPS → HTTP), system proxy.
- Text is decoded with the `charset` of the Content-Type, else a BOM, else UTF-8.

### 1.3 Refresh

`Refresh(desk, progress, only = all)`: sources of every kind are refreshed by kind as `sources.md` 4.7 extends below (documents skipped, records and searches through the research client, watched pages diffed); `only`, when given, limits it to those source ids.

1. For each feed with `enabled`, in feed-ID order, each as its own piece named `SourceName(feed)`
   (`ui.md` 4.5.3: stopping one skips it and the rest carry on; a failed one can be retried):
   - progress `"Reading " + host` (host of the feed URL).
   - GET the feed URL; parse (1.4); for each parsed article call `AddArticle(title, url, body, date)` and count the ones that were new.
   - success: feed status = `"{time} · {added} new"`, where `{time}` is the local short time (en-US `t`, e.g. `3:05 PM`); the piece's note is `{added} new`.
   - any error (unless the job or the piece was stopped): feed status = the error message; remember it; the piece fails with that message as its note.
   - a stopped piece changes nothing about the feed.
2. If no feed succeeded and at least one failed: throw `IOException("Feed refresh failed. " + firstErrorMessage)`.
3. Return the total of new articles. (No enabled feeds → 0.)

Callers: the Desk page "Refresh wire" button (reports `1 new article.` / `{n} new articles.`), and the automatic timer (every 30 minutes, first tick 30 minutes after launch, only when no other job runs and setting `automatic` = `yes`; reports `{n} new articles`, then runs Discovery when setting `commission` = `yes`).

### 1.4 Feed parsing (RSS 0.9x/2.0, RSS 1.0 RDF, Atom)

JSON Feed is **not** supported.

1. Parse as XML with DTD processing ignored, no external resolver, at most 3,000,000 characters.
2. The root element's local name must be `rss`, `feed` or `RDF`; else throw `InvalidDataException("Expected an RSS or Atom feed.")`.
3. Items: every descendant element (document order, any namespace) whose local name is `item` or `entry`; only the first 60.
4. For each item, `Field(k1, k2, ...)` = the text value (all descendant text concatenated, CDATA included) of the first *direct child* whose local name is `k1`, if non-blank; else `k2`; ...; else empty.
5. Link: the first direct child with local name `link` whose `rel` attribute is absent or equals `alternate`. URL = its `href` attribute if present, else its text, resolved relative to the feed URL. Skip the item if there is no such element, it does not resolve, or the scheme is not http/https.
6. Title = `Plain(Field("title"))`; skip the item if empty.
7. Body = `Plain(Field("encoded", "content", "description", "summary"))`, cut to 18000.
8. Date = `Field("pubDate", "published", "updated", "date")` parsed as a date-time with offset (RFC 822/1123 and ISO 8601 forms; a value with no offset is local time); unparseable or missing → now. Stored as the UTC instant in `"O"` format.

### 1.5 Storing and deduplication

`AddArticle(title, url, body, date)`: URL = `WebUrl(url)` with the fragment removed, normalised `AbsoluteUri`. `INSERT OR IGNORE` into `articles` (URL is unique). Returns true only when a row was inserted; then the article is split into passages for search (see the data spec). So the same URL (with or without `#fragment`) is stored once; the first copy wins, later copies are ignored. There is no title-based dedupe at storage time.

`Keep(title, url, body, date)` (used by research): same URL normalisation; insert, or if the URL exists replace **only the body**, and only when the new body is longer. Title stored is the trimmed title, or the URL when the title is blank. Returns the stored row. Re-chunks passages when anything changed.

### 1.6 Adding one story by hand: `Wire.Extract(url)`

GET `WebUrl(url)` with the wire client, `Readable(html)`; if the result is shorter than 50 → `InvalidDataException("This page has no readable article text.")`. The caller stores it with the typed headline and date = now (`"O"`).

### 1.7 Article text extraction: `Readable(html)`

1. Remove every match of `<(script|style|header|footer|nav|aside|form)\b[^>]*>.*?</\1>` (ignore case, singleline), replacing with one space.
2. If `<article\b[^>]*>(.*?)</article>` (ignore case, singleline; first, lazy match) exists and its inner content is longer than 500, work inside that content; else the whole document.
3. Take every match of `<(p|li|h[1-4]|td|blockquote)\b[^>]*>(.*?)</\1>` (ignore case, singleline), in order. For each, `Plain(inner)`, then remove matches of `\[\s*(\d+|[a-z]|edit|citation needed)\s*\]` (case-sensitive).
4. Keep paragraphs longer than 35 that contain neither `{{` nor `[[`. Remove exact duplicates (keep first).
5. Join with `\n`; cut to 18000.

### 1.8 Terms (`Index.Terms`)

Lower-case invariant, then every match of `[\p{L}\p{N}][\p{L}\p{N}-]{2,}` (so at least three characters, may contain hyphens but not start with one), dropping stop words, as an insertion-ordered set. Stop words (verbatim, space separated):

```
about after again against all also amid and any are around article back been before being but can could did does down each first for former friday from had has have her his how into its just latest like made make many may monday more most much new news not now off one only other our out over people report reports said says she should since some still such sunday than that the their them then there these they this those through thursday today too tuesday under update very was way wednesday were what when where which while who why will with world would year years yet you your saturday
```

### 1.9 Keyword search (`Index.Search(rows, q, limit = 12)`)

`terms = Terms(q)`. For each row: `score = |Terms(title) ∩ terms| × 4 + |Terms(body) ∩ terms|`. Keep rows where `terms` is empty or `score > 0`. Order by score descending, then by `Date` string descending; take `limit`. Input order (articles by `date DESC, id DESC`) breaks remaining ties.

### 1.10 Story grouping across publishers (`Index.Leads(rows)`)

Input: articles in `date DESC, id DESC` order (the Desk page passes all articles; Discovery passes shareable ones).

1. Corpus: the first 500 rows; for each, `Terms(title)` and `Time` = the date parsed invariantly, assuming and adjusting to UTC (unparseable → 1970-01-01). Drop rows with fewer than 2 title terms. If fewer than 2 remain → no leads.
2. `df[t]` = number of corpus rows whose title terms contain `t`. `N` = corpus size. `idf(t) = ln(1 + N / df[t])`.
3. `norm[i] = sqrt(Σ idf(t)²)` over **all** of row i's terms.
4. Postings: for each term with `df > 1`, the ascending list of row indexes that contain it.
5. For each row `i` (index order):
   - For each of its terms with `df > 1` (term order), for each `j` in that term's postings, `j ≠ i`: `count[j] += 1`, `dot[j] += idf(t)²` (`j` entries kept in first-seen order).
   - `similarity(j) = dot[j] / (norm[i] × norm[j])`.
   - Members: `j` with `count ≥ 2`, `similarity ≥ 0.22`, and `|Time[j] − Time[i]| ≤ 14 days`; ordered by similarity descending.
   - Sources: row i's article followed by the members' articles, removing later ones whose title equals an earlier one (ordinal ignore-case).
   - Publishers = number of distinct `Domain` among sources. Skip when < 2.
   - Anchor: row i's terms that at least one member also has, ordered by `idf(t) × (number of members having t)` descending, first 4, joined with one space.
   - `age` = days between the newest corpus time and row i's time.
   - `score = mean(member similarity) × log2(1 + publishers) × (1 + 0.5 × e^(−age / 3))`.
   - Candidate lead: (anchor, sources, score).
6. Selection: candidates by score descending; skip a candidate when any already chosen lead shares at least half of its sources (`sharedCount × 2 ≥ candidateSourceCount`, by article ID); stop at 16 leads.

`Lead.Publishers` = distinct domains among sources.

---

## 2. Research HTTP client

All web research and public-records lookups (and picture downloads, snapshots) go through one client.

### 2.1 Client settings

| Setting | Value |
|---|---|
| User-Agent | `RedStringNews/1.0 (desktop investigative newsroom)` |
| Accept-Language | `en` |
| Timeout | 45 seconds per request |
| Max response size | 10,000,000 bytes |
| Decompression | gzip, deflate, brotli |
| Redirects | followed automatically, at most 6; never from HTTPS to HTTP (.NET rule; such a redirect is returned as the 3xx response, which then fails as non-success) |
| Proxy | none (system proxy ignored) |
| Connection pool lifetime | 5 minutes |

**SEC contact.** Setting `sec-contact` (plain text, editor-supplied, loaded at start and whenever saved). When non-empty and the request host ends with `sec.gov` (case-sensitive suffix test, so `efts.sec.gov` and `www.sec.gov` match), the request's User-Agent is replaced by `RedStringNews/1.0 ` + contact. It is sent to no other host.

### 2.2 Address guard

Every connection resolves the host itself. If DNS returns no address, or **any** returned address is not public, the connection is refused with `HttpRequestException("{host} is on a private or local network, which research may not reach.")` (.NET appends ` ({host}:{port})` when it wraps a connect failure). Otherwise it connects to the returned addresses in order. Because redirects reconnect, a redirect into a private network is refused too.

`Public(address)`: IPv4-mapped IPv6 addresses are first converted to IPv4. Loopback is never public.

IPv4 — not public when:
- first octet 0, 10 or 127, or ≥ 224 (multicast, reserved, broadcast)
- 169.254.0.0/16 (link-local)
- 172.16.0.0/12
- 192.168.0.0/16
- 100.64.0.0/10 (carrier-grade NAT)
- 198.18.0.0/15 (benchmarking)

IPv6 — not public when: `::` (unspecified), `::1` (loopback), link-local `fe80::/10`, site-local `fec0::/10`, multicast `ff00::/8`, unique-local `fc00::/7`.

Test vectors: 127.0.0.1, 192.168.1.10, 10.2.3.4, 169.254.169.254, ::1, fd00::1 are refused; 93.184.216.34 is public.

### 2.3 Pacing (minimum interval between requests to the same host)

| Host | Interval |
|---|---|
| `api.gdeltproject.org` | 5.5 s |
| `nominatim.openstreetmap.org` | 1.1 s |
| `html.duckduckgo.com` | 2 s |
| `lite.duckduckgo.com` | 2 s |
| `api.openverse.org` | 1 s |
| `www.wikidata.org` | 1 s |
| `commons.wikimedia.org` | 0.35 s |
| `en.wikipedia.org` | 0.35 s |
| `upload.wikimedia.org` | 0.5 s |
| `web.archive.org` | 1 s |

Every other host is unthrottled. Mechanism: one global lock for all paced hosts. Holding the lock, wait until `lastCall[host] + interval` (if in the future), then set `lastCall[host] = now` and release. Because the lock is held while waiting, paced requests to different hosts are also serialised. Exact host match (so `query.wikidata.org`, `api.www.documentcloud.org` are unthrottled).

`api.gdeltproject.org` also goes one request at a time (a lock of its own, held from before the wait
until the answer is read or fails), and when its answer is in, `lastCall[host] = now` again, so its
interval counts from the previous answer: GDELT answers can take over 15 seconds and it refuses a
request sent less than 5 seconds after the last answer.

### 2.4 Sending, retries and back-off (`Send`)

For attempt = 0, 1, 2, ...:

1. Build the request. If the host is **resting** (2.5), throw `HttpRequestException("{host} asked us to slow down. It will be tried again after {until}.")` carrying status 429, `{until}` = local short time.
2. Apply the SEC contact header, wait for pacing, send, read the whole body.
3. If `attempt < 2` and the status is 429 or ≥ 500: wait `Retry-After` (delta seconds, or HTTP date minus now); without one, 6.5 s when the host contains `gdelt`, otherwise `2 + attempt × 3` s (2 s, then 5 s). Clamp the wait to 1–12 s. Retry.
4. Any other non-2xx (including the third 429/5xx): if it is 429, rest the host for `Retry-After` (as above; default 2 minutes) clamped to **60–600 s**. Throw `HttpRequestException("{host} answered {status}.")` (numeric status, e.g. `answered 403.`) carrying that status, so callers can tell a refusal from no answer (`sources.md` 4.3).
5. 2xx: return the response.

So a request is tried at most three times. A timeout is not retried and surfaces as a cancellation-type error, not as an HTTP error (Windows `TaskCanceledException`); code paths below that catch only HTTP errors do **not** catch a timeout.

### 2.5 Resting

`Rest(host, span)` sets `resting[host] = now + span`. `Resting(host)` is true while that time is in the future. Used for: HTTP 429 (60–600 s, above) and DuckDuckGo human checks (30 minutes). In memory only.

### 2.6 Caching (one hour)

In-memory, per process. Key → (time, text). Fresh for 1 hour. When 400 entries exist before a new insert, the 100 oldest are removed first.

- `Get(url)` (GET returning text): returns the cached text if fresh; else `Send`, decode text (Content-Type charset, else BOM, else UTF-8), cache it if non-blank, return.
- `Json(url)`: `Get(url)`; if non-blank and parses as JSON, return it. Otherwise (blank, `null`, or a parse error on the first try): remove the cache entry, wait 1.5 s, and try once more. Second try: blank or `null` → `InvalidDataException("No usable answer from {host}.")`; a parse error on the second try propagates as a JSON error.
- Web search results are cached under `"web:" + query.Trim().ToLowerInvariant()` as the JSON list of hits, only when non-empty.
- Not cached: POST requests, `Open` page fetches (except the DocumentCloud / Internet Archive / Wikipedia API calls it makes through `Json`/`Get`), raw bytes (pictures, snapshots, sanctions files).

### 2.7 Opening a page (`Open(address)`)

1. `url = WebUrl(address.Trim())`.
2. **Document viewers** (errors that are HTTP or invalid-data errors are swallowed and fall through to step 4):
   - URL matches `documentcloud\.org/documents/(\d+)`: `Json("https://api.www.documentcloud.org/api/documents/{id}/")`; text = `Get("{asset_url}documents/{id}/{slug}.txt")`. Page: title = `title`, URL = the original URL, body = `Clean(text)`, date = `created_at`, image empty.
   - URL matches `archive\.org/details/([^/?#]+)`: `Json("https://archive.org/metadata/{id}")`. File = first name in `files[].name` ending `.txt` (ignore case), preferring names ending `_djvu.txt`. Title = `metadata.title`; description = `Plain(metadata.description)`. Text = description when there is no file, else `Get("https://archive.org/download/{id}/{E(file)}")`. If trimmed text < 50 → not handled (fall through). Page: title (or `{id}` when blank), original URL, `Clean(text)`, `metadata.date`, no image.
   - `Clean(text)`: remove `\r`, collapse `[ \t]+` to one space, collapse `\n{3,}` to `\n\n`, trim, cut to **60000**.
3. **Wikipedia**: host `en.wikipedia.org` or `en.m.wikipedia.org` and path starting `/wiki/` → `WikipediaPage(unescape(path after "/wiki/") with "_" → " ")`; if it returns a page, use it.
4. **Normal fetch**: `Send(GET url)` then `Read` (2.8).
5. **Wayback fallback**: if step 4 throws an HTTP error whose message matches the regex `answered (401|403|429|451)|slow down`, fetch `https://web.archive.org/web/{current UTC year}id_/{url.AbsoluteUri}` and `Read` it (the final URL is reported as the original). Title gets ` (Wayback Machine copy)` appended; URL = original. If that also fails with an HTTP or invalid-data error: throw `HttpRequestException("{original message} No archived copy could be read either.")`.

### 2.8 Reading a response (`Read`)

1. Media type = Content-Type without parameters (may be empty). Final URL = the URL after redirects, except when it is on `web.archive.org`, then the requested URL.
2. **PDF** when media type is `application/pdf` or the body starts with the bytes `%PDF` → 2.9.
3. If the media type is non-empty and contains neither `html` nor `xml` and does not start with `text/` → `InvalidDataException("That address is {type}, not a readable page.")`.
4. Decode the bytes as UTF-8 (the charset header is ignored here).
5. `Meta(names...)`: for each name in order, find the first `<meta[^>]+(?:property|name|itemprop)=["']{name}["'][^>]*>` (ignore case; name regex-escaped), take `content=["']([^"']*)["']` (ignore case) inside that tag; first non-blank value, HTML-decoded and trimmed, wins.
6. Title = `Meta("og:title", "twitter:title")`, else `Plain` of the first `<title[^>]*>(.*?)</title>` (ignore case, singleline).
7. Date = `Meta("article:published_time", "datePublished", "date", "dc.date", "pubdate")`, parsed with offset → UTC `"O"`; else now `"O"`.
8. Image = `Meta("og:image", "twitter:image")`, resolved against the final URL.
9. Body = `Readable(html)`. If shorter than 50: `Meta("og:description", "description")` if that is at least 50 long, else `InvalidDataException("This page has no readable text.")`.
10. Page = (title, or the final host when blank; final absolute URL; body; date; image).

### 2.9 PDF text extraction

Windows uses PdfPig's `ContentOrderTextExtractor` per page. Pages: the first 60. For each page: collapse `[ \t]+` to one space, trim, append followed by `\r\n` (Windows newline); stop after the page that takes the text past 18000. Then collapse `\n{3,}` to `\n\n` (note: with `\r\n` line ends this rarely matches) and trim. If the result is shorter than 50 → `InvalidDataException("This PDF has no text layer. It may be a scan.")`. Title = the document information Title, or else the URL's file name without extension, percent-decoded, with `_` and `-` replaced by spaces; then trimmed and suffixed ` (PDF)`. Body cut to 18000. Date = now. No image.

macOS/Linux will use a different PDF library (PDFKit / poppler); text order and spacing may differ. Keep every rule above; this is a recorded unavoidable difference.

### 2.10 Raw bytes

`Raw(url)`: `Send(GET)`, return (bytes, media type). Used for cited-page snapshots. `Bytes(url)`: `Send(GET WebUrl(url))`, return bytes. Used for pictures and the sanctions files.

---

## 3. Web search and reference tools

`WebHit` = (Title, Url, Snippet, Date, Site).

### 3.1 General web search (`Web(query, braveKey)`)

1. Cache key `web:` + lowercased trimmed query (2.6).
2. **Brave**, when setting `brave-key` is non-empty: GET `https://api.search.brave.com/res/v1/web/search?count=10&q={E(query)}` with headers `X-Subscription-Token: {key}` and `Accept: application/json`. Hits from `web.results[]`: Title `Plain(title)`, Url `url`, Snippet `Plain(description)`, Date `page_age`, Site `meta_url.hostname`; keep URLs starting `http`. If any → return. An HTTP error falls through to DuckDuckGo (other errors propagate). The key is sent to `api.search.brave.com` only.
3. **DuckDuckGo**, in order:
   - `html.duckduckgo.com`: POST `https://html.duckduckgo.com/html/`
   - `lite.duckduckgo.com`: POST `https://lite.duckduckgo.com/lite/`
   
   Form body (`application/x-www-form-urlencoded`): `q` = the query (not trimmed), `kl` = `wt-wt`. Parse (3.2). If results were found **or** the page is not a challenge, return them (possibly empty). A challenge page = contains `anomaly` or `challenge-form` (ignore case). On a challenge with no results: rest that host 30 minutes, remember `DuckDuckGo asked for a human check.`, try the next. An HTTP error is remembered and the next is tried.
4. Both failed: throw `HttpRequestException({last message, or "Web search failed."} + " Searching again later should work, or add a Brave Search key under Source wire → Web research.")`.

### 3.2 DuckDuckGo result parsing

**HTML front end** (`ParseDuckDuckGo`): split the page before every `<a[^>]*class="result__a"` (lookahead split), drop the first piece. In each block: link = `class="result__a"[^>]*href="([^"]+)"[^>]*>(.*?)</a>` (singleline); skip if missing. **Lite front end** (`ParseDuckDuckGoLite`): split before every `<a[^>]*class=['"]result-link['"]`; link = `href="([^"]+)"[^>]*class=['"]result-link['"][^>]*>(.*?)</a>`, else `class=['"]result-link['"][^>]*href="([^"]+)"[^>]*>(.*?)</a>` (singleline).

Then for both: href = HTML-decoded; `//` prefix → `https:`; if it matches `[?&]uddg=([^&]+)`, href = the percent-decoded capture. Skip unless absolute http/https and host not ending `duckduckgo.com`. Snippet: HTML `class="result__snippet"[^>]*>(.*?)</a>`, Lite `class=['"]result-snippet['"][^>]*>(.*?)</td>` (singleline), `Plain`. Hit = (`Plain(link text)`, absolute URL, snippet, "", host with `www.` removed). Remove duplicate URLs (keep first), first 10.

Test vectors (from `windows/Checks/Program.cs`): the HTML fixture yields 2 hits, the first `Filing & record` / `The county filing.`, the second URL `https://news.example/story`; the Lite fixture yields 1 hit with Site `records.example`.

### 3.3 Encyclopedia search (fallback index)

GET `https://en.wikipedia.org/w/api.php?action=query&list=search&srlimit=8&srprop=snippet|timestamp&format=json&srsearch={E(query)}`. Hits from `query.search[]`: Title `title`; Url `https://en.wikipedia.org/wiki/` + `E`-style escape of title with spaces → `_`; Snippet `Plain(snippet)`; Date first 10 chars of `timestamp` (if ≥ 10 long, else empty); Site `en.wikipedia.org`.

### 3.4 News (GDELT)

1. `words` = query with every character that is not a letter, digit, whitespace, `'` or `-` replaced by a space, split on spaces (empties removed).
2. Search terms: the query unchanged if it contains `"`; else if 2–3 words, `"` + words joined by a space + `"`; else the first 8 words joined by a space.
3. GET `https://api.gdeltproject.org/api/v2/doc/doc?mode=artlist&format=json&maxrecords=15&sort=datedesc&timespan=3m&query={E(terms + " sourcelang:english")}`.
4. Hits from `articles[]`: Title `Plain(title)`, Url `url`, Snippet `sourcecountry`, Date `seendate` as `YYYY-MM-DD` (first 8 digits; shorter values unchanged), Site `domain`. Keep URLs starting `http`.

### 3.5 Wikipedia article (`Wikipedia(subject)`, `WikipediaPage(title)`)

`Wikipedia`: GET `https://en.wikipedia.org/w/api.php?action=query&list=search&srlimit=1&format=json&srsearch={E(subject)}`; no hit → null; else `WikipediaPage(first title)`.

`WikipediaPage`: GET `https://en.wikipedia.org/w/api.php?action=query&prop=extracts|pageimages&explaintext=1&exsectionformat=plain&redirects=1&piprop=original&format=json&titles={E(title)}`. Page = first value of `query.pages`. Empty `extract` → null. Text: collapse `\n{2,}` to `\n`. Title = page `title` if non-empty. Page = (`{title} — Wikipedia`, `https://en.wikipedia.org/wiki/` + escaped title with `_`, text cut to 18000, now `"O"`, `original.source`).

### 3.6 Wikidata profile (`Profile(subject)`)

GET `https://www.wikidata.org/w/api.php?action=wbsearchentities&language=en&uselang=en&limit=1&format=json&search={E(subject)}`; first `search[].id`; none → null; else `Describe(id)`.

`Describe(id)`: GET `https://www.wikidata.org/w/api.php?action=wbgetentities&props=labels|descriptions|claims&languages=en&format=json&ids={id}`. For each property in this order (name shown):

| Property | Name | Property | Name | Property | Name |
|---|---|---|---|---|---|
| P31 | Is a | P22 | Father | P488 | Chair |
| P106 | Occupation | P25 | Mother | P35 | Head of state |
| P39 | Position held | P17 | Country | P6 | Head of government |
| P108 | Employer | P131 | Located in | P127 | Owned by |
| P102 | Political party | P159 | Headquarters | P749 | Parent organization |
| P463 | Member of | P571 | Founded | P355 | Subsidiary |
| P27 | Citizenship | P576 | Dissolved | P452 | Industry |
| P569 | Born | P112 | Founded by | P1128 | Employees |
| P19 | Birthplace | P169 | Chief executive | P2139 | Revenue |
| P570 | Died | P69 | Educated at | P1082 | Population |
| P26 | Spouse | | | P625 | Coordinates |
| | | | | P856 | Website |

(Exact order: P31, P106, P39, P108, P102, P463, P27, P569, P19, P570, P69, P26, P22, P25, P17, P131, P159, P571, P576, P112, P169, P488, P35, P6, P127, P749, P355, P452, P1128, P2139, P1082, P625, P856.)

For each claim (rank not `deprecated`, first 6), value by `mainsnak.datavalue.type`:
- `wikibase-entityid` → `@{value.id}`
- `time` → `WDate(value.time)`
- `quantity` → `amount` without leading `+`, plus ` @Q…` (the unit's last path segment) when the unit contains `/entity/Q`
- `globecoordinate` → `{latitude}, {longitude}` (raw JSON numbers)
- `monolingualtext` → `value.text`; `string` → the value; anything else → empty

Qualifiers P580 (start) and P582 (end): if either date is non-empty append ` ({from}–{to})` (en dash). Empty values are dropped. `WDate(t)`: match `^[+-]?(\d{4})-(\d{2})-(\d{2})`; month `00` → `YYYY`; day `00` → `YYYY-MM`; else `YYYY-MM-DD`; no match → empty.

Every `@Q…` is replaced by its English label (looked up 50 IDs at a time: `https://www.wikidata.org/w/api.php?action=wbgetentities&props=labels&languages=en&format=json&ids={id|id|...}`), or by the bare ID when it has none.

Facts text: `{label}: {description}.\n` then one line per property with values, `{Name}: {v1}; {v2}`, each followed by `\r\n` (Windows `AppendLine`), whole text trimmed (so the first line ends in `\n` and every property line but the last in `\r\n`). Entity = (id, label, description, facts, first P18 value (image file), first P154 value (logo file)); URL `https://www.wikidata.org/wiki/{id}`.

### 3.7 Place (OpenStreetMap)

GET `https://nominatim.openstreetmap.org/search?format=jsonv2&limit=3&q={E(name)}`. Lines `{display_name} ({addresstype}, {type}) at {lat}, {lon}` joined with `\n`, then `\nMap data © OpenStreetMap contributors.`. No rows → `No place found by that name.`

### 3.8 Domain registration (RDAP)

1. host = trimmed input; if it parses as an absolute URI, its host. Trim `/`, lower-case, strip a leading `www.`.
2. Must match `^[a-z0-9-]+(\.[a-z0-9-]+)+$`, else `ArgumentException("Give a domain name such as example.com.")`.
3. GET `https://rdap.org/domain/{host}`.
4. Lines: `Domain: {host}`; for each `events[]` with non-empty `eventAction` and `eventDate` ≥ 10 long: `{Action with first letter upper-cased}: {first 10 of date}`; for each `entities[]`: roles joined `, `; in `vcardArray[1]` the first field whose first element is `fn` or `org`, its 4th element is the name; if non-empty and not containing `REDACTED` (ignore case): `{roles}: {name}`; `Status: {status joined ", "}` if any; `Name servers: {ldhName lower-cased, joined ", "}` if any.
5. Page = (`Domain registration record for {host}`, `https://rdap.org/domain/{host}`, lines joined `\n`, now `"O"`, "").

### 3.9 Internet Archive captures (`Archive(address)`)

Target = trimmed address. `Cdx(n)` = `https://web.archive.org/cdx/search/cdx?output=json&fl=timestamp,original,statuscode&filter=statuscode:200&limit={n}&url={E(target)}`. First = `Cdx(1)`, last = `Cdx(-1)`. If first has fewer than 2 rows → `The Internet Archive has no capture of that address.` Date of a row = timestamp as `YYYY-MM-DD`; link = `https://web.archive.org/web/{timestamp}/{original}`. Output lines: `First capture: {date} · {link}`; if last has ≥ 2 rows `Latest capture: {date} · {link}` (its last row); `Open a capture link to read the page as it was then.`

### 3.10 Pictures

`Pictures(subject, kind, context, problems?)` collects candidates; each step's HTTP, invalid-data, JSON and timeout errors are added to `problems` and skipped.

1. **Wikidata's own image**: `Match(subject, context)`. If Wikidata answers with an HTTP error, add it to problems and use `WikipediaLead(subject, context)` instead. No entity → nothing. File = entity image, or for `organization` the logo; none → nothing. Else `Commons("titles=" + E("File:" + file))` with Origin `Wikidata · {entity description}`.
2. subject = `Bare(subject)`. `Commons("generator=search&gsrnamespace=6&gsrlimit=10&gsrsearch=" + E(subject + " filetype:bitmap"))`.
3. Unless kind is `person`: `Openverse(subject)`.
4. Remove duplicate URLs, first 18.

`Commons(selector)`: GET `https://commons.wikimedia.org/w/api.php?action=query&format=json&prop=imageinfo&iiprop=url|mime|extmetadata&iiurlwidth=960&iiextmetadatafilter=Artist|LicenseShortName|ObjectName&{selector}`. For each page with `imageinfo[0]` whose `mime` starts `image/`: title = `Plain(extmetadata.ObjectName.value)` or the page title without `File:` and without extension; Picture(Url `url`, Thumb `thumburl` or `url`, Title, Credit `Plain(Artist)`, License `Plain(LicenseShortName)`, Page `descriptionurl`, Origin `Wikimedia Commons`). Ordered by page `index` (missing = 0).

`Openverse(subject)`: GET `https://api.openverse.org/v1/images/?page_size=10&mature=false&license_type=commercial&q={E(subject)}`. Picture(Url `url`, Thumb `thumbnail` or `url`, Title `Plain(title)`, Credit `creator`, License = `"CC " + upper(license) + " " + license_version` then `CC PDM` → `Public domain`, `CC CC0` → `CC0`, trimmed; Page `foreign_landing_url`, Origin `Openverse · {source}`); URLs starting `http` only.

`Match(subject, context)` (namesake guard): subject = `Bare`. GET `https://www.wikidata.org/w/api.php?action=wbsearchentities&language=en&uselang=en&limit=5&format=json&search={E(subject)}`. For each hit (label, description): skip unless `Covers`; if `Fits(label, description)` → `Describe(id)`; else, for at most 3 such hits, `Describe(id)` and accept if `Fits(label, entity.Facts)`. None → null.

`WikipediaLead(subject, context)`: GET `https://en.wikipedia.org/w/api.php?action=query&format=json&redirects=1&generator=search&gsrlimit=5&prop=pageimages|description|extracts&piprop=name&exintro=1&explaintext=1&exsentences=3&exlimit=5&gsrsearch={E(Bare(subject))}`; pages ordered by `index` (missing = 99). For each: skip unless `Covers(title, description)`; skip unless `Fits(title, description)` or `Fits(title, description + " " + extract)`; no `pageimage` → nothing; else `Commons("titles=" + E("File:" + pageimage))` with Origin `Wikipedia · {description or title}`. Only the first passing page is used.

`generic` words: `united states america american human country national government state city county public people person organization company male female`.

`Covers(label, description, subject)`: `name = Terms(Bare(subject))` non-empty, `Terms(label)` overlaps `name`, and every name term is in `Terms(label)` or `Terms(description)`.

`Fits(label, description, subject, context)`: false unless `Covers`. True if context is blank or not every name term is in `Terms(label)`. Otherwise `story = Terms(context) − name − generic`; true when some term of `Terms(description) − name` is in `story`.

Test vectors: `Fits("Flint River","river in Michigan, United States","Flint River","lead in Flint, Michigan's water")` true; same with `Georgia` false; `Fits("Flint","city in Genesee County, Michigan, United States","Flint, Michigan","water crisis")` true; `Fits("Rick Snyder","American politician","Rick Snyder","a bakery owner in Lyon")` false.

`Ranked(candidates, kind, subject, context)` — automatic choices, best first:
1. Every candidate whose Origin starts `Wikidata` or `Wikipedia`.
2. Stop here for `person` and `organization`.
3. `story = Terms(context) − Terms(Bare(subject)) − generic`. Then candidates that are not encyclopedic, whose License does not contain `rights reserved` (ignore case), that are not Openverse unless kind is `thing` or `event`, and whose `Terms(title) − name` shares a term with `story`.

`Download(picture, root)`: bytes of Thumb; on an HTTP error, if Url is non-empty and differs, bytes of Url. Type by `Sniff`; none → `InvalidDataException("That address did not return a picture.")`. Saved as `{root}/media/{SHA-256 uppercase hex}{ext}` unless it exists.

`Sniff(bytes)`: fewer than 12 bytes → none; `FF D8` → `.jpg`; `89 50 4E 47` → `.png`; `GIF` → `.gif`; `RIFF` + bytes 8–11 `WEBP` → `.webp`; else none.

`LeadImage(article)`: `Open(article.Url)`; if the page image starts `http`: Picture(image, image, article title, article domain, `Publisher's image, rights reserved`, article URL, article domain).

---

## 4. Public records

A `Finding` = (Title, Url, Summary, Date, Origin, Body = "", Facts = none). A finding **with a Body** is stored as a citable source and its record facts are stored with it; a finding without one is a pointer listed like a web result.

`Sheet(title, url, summary, origin, rows, note = "")`: Body = `note` (if non-empty) followed by each row's line, joined `\n`; Date = today UTC `yyyy-MM-dd`; Facts = all rows' facts. A row's facts quote that row's line exactly.

`RecordFact` = (Subject, SubjectKind, Relation, Object, ObjectKind, Date, Line).

api.data.gov key: setting `data-gov-key`; when blank the public key `DEMO_KEY` is used (about 30 requests an hour per address). Sent as `api_key=` to `api.open.fec.gov`, `api.regulations.gov` and `api.govinfo.gov` only.

### 4.1 `spending` — USAspending.gov

Two POSTs to `https://api.usaspending.gov/api/v2/search/spending_by_award/` with JSON body (in this order):
```json
{"filters":{"keywords":["{query}"],"award_type_codes":["A","B","C","D"]},"fields":["Award ID","Recipient Name","Award Amount","Awarding Agency","Awarding Sub Agency","Start Date","Description","generated_internal_id"],"limit":8,"sort":"Award Amount","order":"desc"}
```
first with contract codes `A,B,C,D`, then with grant codes `02,03,04,05`. For each result with non-empty `Title(Awarding Agency)` and `Title(Recipient Name)`:

Line: `{agency}{ (Title(sub))}{ granted| awarded a contract to} {recipient}: {Money(Award Amount)} from {Start Date}. {Short(Title(Description), 220)} Award {Award ID}, usaspending.gov/award/{generated_internal_id}` — the sub-agency part ` ({Title(sub)})` only when the sub-agency is non-empty and differs from the agency text; verb `granted` for grants, `awarded a contract to` for contracts.

Fact: (agency, organization, `funded` for grants / `contracted_with` for contracts, recipient, organization, Start Date, line).

Result: none → empty; else one Sheet: title `Federal contracts and grants: {query}`, URL `https://www.usaspending.gov/search/?keywords={E(query)}`, summary `{n} awards`, origin `USAspending.gov`.

### 4.2 `donations` — FEC

Company test: name (trimmed) has no space, or matches `\b(inc|llc|ltd|corp|corporation|company|co|group|holdings|partners|lp|bank|associates)\b\.?` (ignore case). Fields searched in order: companies `contributor_employer` then `contributor_name`; others `contributor_name` then `contributor_employer`. For each field: GET `https://api.open.fec.gov/v1/schedules/schedule_a/?{field}={E(name)}&per_page=20&sort=-contribution_receipt_date&api_key={key}`. For each result: donor = `Natural(contributor_name)`; place = `Title(contributor_city)`, `contributor_state` (non-empty ones, joined `, `); committee = `Title(committee.name)`; skip if donor or committee empty. Work = `Title(contributor_employer)`, `Title(contributor_occupation)` (non-empty, not containing `Not Employed` ignore case), joined `, `. who = `{donor} of {place}` (or donor). Line: `{who}{ ({work})} gave {Money(contribution_receipt_amount)} to {committee} on {first 10 of date}.` Fact: (who, person, `donated_to`, committee, organization, date, line). After a field, stop when 5 or more rows exist.

Sheet: title `Campaign contributions (FEC): {name}`, URL `https://www.fec.gov/data/receipts/individual-contributions/?contributor_name={E(name)}`, summary `{n} contributions`, origin `Federal Election Commission`, note `Donors who share a name may be different people; check the town and employer.`

### 4.3 `lobbying` — lda.gov

For field `client_name` then `registrant_name`: GET `https://lda.gov/api/v1/filings/?{field}={E(name)}&page_size=15&ordering=-dt_posted`; stop after the first field that yields rows. Per filing: client = `Title(client.name)`, firm = `Title(registrant.name)`, year = `filing_year`; from `lobbying_activities[]`: issues `general_issue_code_display`, offices `government_entities[].name`, people `Title("{first_name} {last_name}".Trim())` of `lobbyists[].lobbyist`. Offices: non-empty, distinct, first 6. Income = `Money(income)`. self = `NameKey(firm) == NameKey(client)`.

Line: `{client} lobbied on its own behalf` (self) or `{firm} lobbied for {client}`, then ` in {year} ({filing_period_display})`, then `, paid {income}` if any, `; issues: {distinct non-empty, first 4, ", "}` if any, `; contacted: {offices ", "}` if any, `; lobbyists: {distinct non-empty, first 5, ", "}` if any, then `.`.

Facts: if firm and client non-empty: (client, organization, `lobbied` if self else `paid`, `Congress` if self else firm, organization, year, line); plus for each office (client, organization, `lobbied`, `Title(office)`, organization, year, line).

Sheet: `Lobbying disclosures: {name}`, `https://lda.gov/filings/public/filing/search/?client={E(name)}`, `{n} filings`, origin `Lobbying Disclosure Act filings (lda.gov)`.

### 4.4 `companies` — GLEIF and SEC EDGAR

1. `wanted = Terms(name)`. GET `https://api.gleif.org/api/v1/lei-records?page%5Bsize%5D=10&filter%5Bfulltext%5D={E(name)}`. Keep records whose `Terms(attributes.entity.legalName.name)` ⊇ wanted; order by that name's length ascending; first 5.
2. Per record: legal = `Title(name)`, lei = `id`. Line: `{legal} (LEI {lei}) is {category} registered in {jurisdiction}, {status lower-case}, with its legal address in {Title(legalAddress.city)}, {legalAddress.country}.` where category is `an entity` when `entity.category` is `GENERAL` or empty, else `a ` + lower-cased category with `_` → space.
3. For (`direct-parent`, `direct parent`) then (`ultimate-parent`, `ultimate parent`): link = `relationships.{rel}.links.related`; if present, `Json(link)` (HTTP errors skipped); parentName = `Title(data.attributes.entity.legalName.name)`; skip if empty or equal to legal; sentence `{legal} reports {parentName} (LEI {data.id}) as its {label}.` appended to the line with a space; fact (parentName, organization, `owns`, legal, organization, "", sentence).
4. SEC (HTTP errors skipped): GET `https://efts.sec.gov/LATEST/search-index?keysTyped={E(name)}`; first 5 `hits.hits[]`: company = `Title(_source.entity)`; if non-empty a row `{company} files with the US Securities and Exchange Commission (CIK {_id}).` with no facts.
5. Sheet: `Company registers: {name}`, `https://search.gleif.org/#/search/simpleSearch={E(name)}`, `{n} entities`, origin `GLEIF and SEC EDGAR`.

### 4.5 `filings` — SEC full-text search

GET `https://efts.sec.gov/LATEST/search-index?q={E(query if it contains '"' else "\"" + query + "\"")}`. First 10 `hits.hits[]`: id = `_id` split on `:` (must be 2 parts); cik = `_source.ciks[0]` without leading zeros (must be non-empty). URL `https://www.sec.gov/Archives/edgar/data/{cik}/{part0 without "-"}/{part1}`. Finding (`{form}: {display_names[0]}`, URL, `file_description`, `file_date`, `SEC EDGAR`) — no body.

### 4.6 `offshore` — ICIJ Offshore Leaks

POST `https://offshoreleaks.icij.org/api/v1/reconcile`, form field `queries` = `{"q0":{"query":{JSON string of name},"limit":8}}` (the name JSON-encoded with the default escaping of §0.7). Rows from `q0.result[]` with `score ≥ 55`: `{Title(name)}: {description} offshoreleaks.icij.org/nodes/{id}`, no facts. Sheet: `Offshore Leaks names: {name}`, `https://offshoreleaks.icij.org/search?q={E(name)}`, `{n} similar names`, origin `ICIJ Offshore Leaks`, note `These are name matches only. A shared name is not proof that this is the same party; open the record to check addresses, dates and connections.`

### 4.7 `sanctions` — OFAC SDN list

- Files: `{root}/records/sdn.csv` from `https://sanctionslistservice.ofac.treas.gov/api/PublicationPreview/exports/SDN.CSV` and `{root}/records/alt.csv` from `.../ALT.CSV`. Downloaded when missing or older than 7 days (file modification time); if a download fails with an HTTP error and an old file exists, the old file is used. Read as Latin-1.
- Parsed rows are kept in memory and rebuilt when older than 1 day.
- CSV: split on `\n`, strip a trailing `\r`; a `"` toggles quoting (and is dropped); `,` outside quotes separates fields; rows with fewer than 2 fields are ignored.
- Field value `F(r, i)`: trimmed, empty when missing or `-0-`.
- SDN rows (≥ 4 fields): listed = F1. Line `{F1} is on the OFAC Specially Designated Nationals list ({F2 or "entity"}; program {F3}).` plus ` {Short(F11, 300)}` when F11 non-empty. Indexed by F0 (entity number).
- ALT rows (≥ 4 fields) whose F0 is a known entity: name F3, line = that entity's line + ` Also known as {F3}.`
- Match: `wanted` = words of `NameKey(name)`; a row matches when wanted is non-empty and is a subset of the words of `NameKey(row name)`. Distinct lines, first 12.
- Always returns one Sheet: title `Sanctions check (OFAC): {name}`, URL `https://sanctionssearch.ofac.treas.gov/?name={E(name)}`, summary `no match` or `{n} possible matches`, origin `US Treasury OFAC`. With no match the only row is `No name matching {name} is on the OFAC Specially Designated Nationals list as checked on {yyyy-MM-dd UTC}.` and no note; with matches the note is `A listed name can belong to someone else; compare dates of birth, places and identifiers.`

### 4.8 `nonprofits` — ProPublica Nonprofit Explorer

GET `https://projects.propublica.org/nonprofits/api/v2/search.json?q={E(name)}`; an HTTP error whose message contains `404` → no findings. First 5 `organizations[]`: line `{Title(name)} (EIN {strein}) is a nonprofit in {Title(city)}, {state}. projects.propublica.org/nonprofits/organizations/{ein}`. For the first two rows only, GET `https://projects.propublica.org/nonprofits/api/v2/organizations/{ein}.json` (HTTP errors skipped) and for the first 3 `filings_with_data[]` append ` Tax year {tax_prd_yr}: revenue {Money(totrevenue)}, expenses {Money(totfuncexpns)}, assets {Money(totassetsend)}.` No facts. Sheet: `Nonprofit filings: {name}`, `https://projects.propublica.org/nonprofits/search?q={E(name)}`, `{n} organizations`, origin `ProPublica Nonprofit Explorer (IRS Form 990)`.

### 4.9 `rules` — Federal Register and regulations.gov

GET `https://www.federalregister.gov/api/v1/documents.json?per_page=6&order=relevance&fields%5B%5D=title&fields%5B%5D=type&fields%5B%5D=abstract&fields%5B%5D=html_url&fields%5B%5D=publication_date&fields%5B%5D=agencies&conditions%5Bterm%5D={E(query)}`. Per result: agencies = non-empty `agencies[].name` joined `, `; Finding(title, `html_url`, `Short(abstract, 200)`, `publication_date`, `Federal Register`, Body `{type} published in the Federal Register on {publication_date} by {agencies}.\n{abstract}`).

Then (HTTP errors skipped) GET `https://api.regulations.gov/v4/documents?filter%5BsearchTerm%5D={E(query)}&page%5Bsize%5D=5&sort=-postedDate&api_key={key}`; per `data[]`: Finding(`attributes.title`, `https://www.regulations.gov/document/{id}`, `{documentType} in docket {docketId} ({agencyId})`, first 10 of `postedDate`, `regulations.gov`) — no body.

### 4.10 `courts` and `government` — GovInfo

POST `https://api.govinfo.gov/search?api_key={key}` with `{"query":"{q}","pageSize":10,"offsetMark":"*","sorts":[{"field":"score","sortOrder":"DESC"}]}`; `q` = `{query} collection:USCOURTS` for courts, the query for government. For each result (government skips `collectionCode` = `USCOURTS`): URL `https://www.govinfo.gov/content/pkg/{packageId}/pdf/{granuleId or packageId}.pdf`; Finding(`title`, URL, `{Collection(code)}{ · {governmentAuthor joined ", "}}`, `dateIssued`, `GovInfo`) — no body.

Collection names: `USCOURTS` Federal court opinion; `CHRG` Congressional hearing; `CRPT` Congressional report; `CREC` Congressional Record; `BILLS` Bill; `PLAW` Public law; `GAOREPORTS` GAO report; `FR` Federal Register; `CFR` Code of Federal Regulations; `CPRT` Committee print; other codes as-is.

### 4.11 `documents` — DocumentCloud and the Internet Archive

(Each half skips HTTP errors.) GET `https://api.www.documentcloud.org/api/documents/search/?per_page=8&q={E(query)}`: Finding(`title`, `canonical_url`, `{page_count} pages{ · {source}}. {Short(description, 220)}`, first 10 of `created_at`, `DocumentCloud`).

GET `https://archive.org/advancedsearch.php?rows=6&output=json&fl%5B%5D=identifier&fl%5B%5D=title&fl%5B%5D=date&fl%5B%5D=description&q={E("(" + query + ") AND mediatype:texts")}`: per `response.docs[]`: Finding(`title`, `https://archive.org/details/{identifier}`, `Short(Plain(description, or its first element when an array), 220)`, first 10 of `date`, `Internet Archive`). No bodies.

### 4.12 `papers` — OpenAlex, PubMed, arXiv

(Each half skips HTTP errors; arXiv also skips XML errors.)

- GET `https://api.openalex.org/works?per-page=6&select=id,doi,title,publication_date,authorships,primary_location,abstract_inverted_index&search={E(query)}`. Authors = first 4 non-empty `authorships[].author.display_name`; venue = `primary_location.source.display_name`; abstract = inverted index rebuilt (each word placed at each of its positions, positions sorted, joined by spaces). Body = `{authors ", "}{". " if authors}{venue + ", " if venue}{publication_date}.\n{abstract}` — only when the abstract is non-empty. Finding(`title`, `doi` if it starts `http` else `id`, `Short(abstract, 200)`, `publication_date`, `OpenAlex`, body).
- GET `https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esearch.fcgi?db=pubmed&retmode=json&retmax=5&term={E(query)}`; if IDs: GET `https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esummary.fcgi?db=pubmed&retmode=json&id={ids joined ","}`; per ID: Finding(`title`, `https://pubmed.ncbi.nlm.nih.gov/{id}/`, `{fulljournalname} · {sortfirstauthor}`, first 10 of `sortpubdate` with `/` → `-`, `PubMed`).
- GET `https://export.arxiv.org/api/query?max_results=4&search_query={E("all:" + query)}` (Atom): per entry: Finding(title whitespace-collapsed, `id`, `Short(summary whitespace-collapsed, 200)`, first 10 of `published`, `arXiv`).
- Keep findings with non-empty title and URL starting `http`.

### 4.13 `history` — Chronicling America

GET `https://www.loc.gov/collections/chronicling-america/?fo=json&c=8&at=results&q={E(query)}`. Per result with non-empty `id`: text = `description[0]` whitespace-collapsed; paper = `partof_title[0]` or `title`; named = `ToTitleCase(paper)` (without lower-casing first, so all-capital words stay); Finding(`{named}, {date}`, `id`, `Short(text, 220)`, `date`, `Library of Congress, Chronicling America`, Body `{named}, {date} (newspaper page text, read by machine):\n{text}` only when text is longer than 80).

### 4.14 `ties` — LittleSis and Wikidata

**LittleSis** (HTTP errors skipped): GET `https://littlesis.org/api/entities/search?q={E(name)}`; the first `data[]` entity whose `NameKey(attributes.name) == NameKey(name)`. GET `https://littlesis.org/api/entities/{id}/relationships`; first 60 `data[]`: parties from the `entity` and `related` URLs via `/(person|org)/\d+-([^/?#]+)` → (unescaped slug with `_` → space, `person` or `organization`); skip if either empty. when = non-empty `start_date`, `end_date` joined `–`. Line = description whitespace-collapsed, trimmed, trailing `.` removed, + `, {Money(amount)}` if any + ` ({when})` if any + `.`. Relation by `category_id` (missing = 12): 1 `works_for`, 2 `member_of`, 3 `member_of`, 4 `related_to`, 5 `donated_to`, 6 `paid`, 7 `lobbied`, 8 `associate_of`, 9 `associate_of`, 10 `owns`, 11 `part_of`, 12 `other`, else `other`. Fact (first, kind, relation, second, kind, start_date, line). Sheet: `Relationships on LittleSis: {label}`, `https://littlesis.org/entities/{id}`, `{n} relationships`, origin `LittleSis (CC BY-SA 4.0)`, note = `attributes.blurb`.

**Wikidata** (HTTP and invalid-data errors skipped): entity = `Match(name, brief)`. SPARQL GET `https://query.wikidata.org/sparql?format=json&query={E(sparql)}` with:
```
SELECT ?p ?s ?sLabel ?o ?oLabel WHERE { VALUES ?p { wdt:P108 wdt:P39 wdt:P463 wdt:P102 wdt:P127 wdt:P1830 wdt:P749 wdt:P355 wdt:P112 wdt:P169 wdt:P488 wdt:P3320 wdt:P26 wdt:P40 wdt:P22 wdt:P25 wdt:P3373 wdt:P1038 wdt:P69 } { wd:{QID} ?p ?o . BIND(wd:{QID} AS ?s) } UNION { ?s ?p wd:{QID} . BIND(wd:{QID} AS ?o) } SERVICE wikibase:label { bd:serviceParam wikibase:language "en". } } LIMIT 80
```
Ties (property, relation, reverse, from-kind, to-kind):

| P | relation | reverse | from | to |
|---|---|---|---|---|
| P108 | works_for | no | person | organization |
| P39 | works_for | no | person | thing |
| P463 | member_of | no | thing | organization |
| P102 | member_of | no | person | organization |
| P127 | owns | yes | thing | thing |
| P1830 | owns | no | thing | thing |
| P749 | owns | yes | organization | organization |
| P355 | owns | no | organization | organization |
| P112 | founded | yes | person | organization |
| P169 | leads | yes | person | organization |
| P488 | leads | yes | person | organization |
| P3320 | member_of | yes | person | organization |
| P26, P40, P22, P25, P3373, P1038 | related_to | no | person | person |
| P69 | member_of | no | person | organization |

Per binding: property = last `/` segment of `p.value`; s = `sLabel.value`, o = `oLabel.value`; skip unknown property, empty labels, or when `s + o` matches `^Q\d+|\bQ\d+$`. (from, to) = reverse ? (o, s) : (s, o). Line `{from} {Phrase(relation)} {to} (Wikidata {property}).`; fact (from, fromKind, relation, to, toKind, "", line). Rows de-duplicated by line. Sheet: `Relationships on Wikidata: {label}`, entity URL, `{n} relationships`, origin `Wikidata (CC0)`, note = entity description.

### 4.15 Unused: Crossref papers (`Discovery.Papers`)

Present but not called anywhere. GET (own client, 25 s timeout, no UA) `https://api.crossref.org/works?rows=5&select=DOI,title,abstract,published&query.bibliographic={EscapeDataString(query)}`; stores `https://doi.org/{DOI}` articles with `Plain(title[0])`, `Plain(abstract)`, date = `published.date-parts[0]` two-digit-padded parts joined `-`. Port it only if a caller is added on Windows.

---

## 5. The investigator

### 5.1 Tools

The kit (group, key, description) is `shared/prompts/investigator-tools.txt`, already rendered as the menu the model sees: lines `{Group}:` followed by `- {key}: {description}` lines, groups and tools in order. Parse that file for the key list and descriptions.

Tool key order (this is `Tools.Keys`): web, news, open, fetch, archive, search, known, read, related, timeline, quotes, statements, mentions, figures, compare, leads, coverage, media, courts, spending, donations, lobbying, companies, filings, offshore, sanctions, nonprofits, rules, government, documents, history, ties, wiki, profile, domain, place, papers, images.

**Searchable** tools (follow-up proposals) = all keys except images, media, compare, read, related.

`Menu(only)` = for each group: `{Group}:\n` + its tools in `only` as `- {key}: {description}` joined `\n`; groups joined `\n`. A group with no tools in `only` still prints its header followed by `\n` (so the searchable menu ends `Imagery:\n`).

The planning menu = full menu + `\n` + `shared/prompts/investigator-tool-draft.txt`.

`Use` also understands hidden keys `semantic` (same as `search`), `recent`, `entities`; they are not in the kit, the schemas never allow them, and any other unknown key returns `Evidence(Found())`.

### 5.2 State held by one investigator

- `corpus`: list of articles the investigation may see (`Shareable()` = all articles except confidential ones, in `date DESC, id DESC` order). Newly stored sources are moved to the front.
- `seen`: map source ID → notes text (what the model has been shown of that source); insertion-ordered.
- `order`: source IDs, most recently shown last.
- `hits`: the latest numbered result list (for "open 3").
- `offered`: every web/record hit ever listed, unique by URL, in first-offered order.
- `pictures`: name → pictures found by the `images` tool.
- `brief`: the investigation topic (or the case title + summary for follow-ups, the name for a lookup).

`Show(article, text)`: append `text` to that source's notes (separated by `\n`) unless the notes already contain it (ordinal); move the ID to the end of `order`.

`Stored(title, url, body, date)` = `Keep(...)`, then move the kept article to the front of `corpus`.

### 5.3 Shared output formats (all sent back to the model)

`Evidence(rows, cap = 720)`: if `rows` is empty → `shared/prompts/investigator-evidence-empty.txt`. Else for the first 6: excerpt = body cut to `cap`; `Show(article, excerpt)`; one JSON line `{"source":{id},"Title":"…","Domain":"…","Date":"…","excerpt":"…"}` (encoding §0.7). Lines joined `\n`.

`Listing(found)`: `hits = found`; add new URLs to `offered`. Empty → `No results. Try different words.` Else for each (1-based i):
```
{i}. {Title} — {Site}[ · {Date}]
   {Url}
   [{Snippet cut to 240}]
```
(snippet line only when non-empty; date part only when non-empty), entries joined `\n`, then `\nOpen a result to read it and make it citable.`

`Findings(found, empty)`: no findings → `empty`. Each finding with a body: `Stored(title, url, body, date)`; if it has facts, `Facts.Store(record facts)` (§6.4) and count them. Text = `Evidence(kept, 1600)` if any kept; then `\n({n} facts from these records are now on file.)` if n > 0; then findings without a body become hits (Title, Url, Summary as snippet, Date, Origin as site) and `Listing(...)` is appended (preceded by `\n` if text is non-empty).

`Address(arg)`: trimmed; an integer (optionally prefixed `#`) from 1 to `hits.Count` → that hit's URL; else an integer that is a corpus article ID → its URL; else the text.

### 5.4 Each tool's behaviour (`Use(tool, arg)`)

`source` = the corpus article whose ID is `arg` (as an integer), if any. `Found()` = `Index.Search(corpus, arg)` (limit 12).

| Tool | Output |
|---|---|
| read | `Unknown source ID.` or `Evidence([source], 2400)` |
| related | `Unknown source ID.` or `Evidence(Index.Search(corpus without source, source.Title))` |
| search / semantic | `Semantic.Search(arg)` (words + meaning, confidential excluded, up to 10 articles); refresh corpus; `Evidence(results)` or `Evidence(Found())` when none |
| timeline | `Evidence(Found() ordered by Date ascending)` |
| coverage | `Found()` grouped by domain (first-seen order) as `{domain}: {count}` joined `, `; none → `Nothing stored matches.` |
| recent (hidden) | `Evidence(corpus where Domain contains arg, ignore case)` |
| quotes | `Evidence(corpus where Body contains arg.Trim(), ignore case)` |
| leads | `Index.Leads(corpus)` as lines `{anchor} · sources {first 4 IDs joined ","}`; none → `No shared threads yet.` |
| statements | name = trimmed arg; surname = last space-separated word. For each article in `Index.Search(corpus, name, 30)`, each sentence (§5.10 `Sentences`) that contains the surname (ignore case) and matches `[“"]|\b(said|says|told|stated|according to|wrote|denied|declined)\b` (ignore case): `Show(article, sentence)`, line `[source {id}, {domain}] {sentence cut to 400}`; return at 14 lines. None → `No quoted statements found.` |
| mentions | names = arg split on `|`, `&`, `,` (trimmed, empties removed); fewer than 2 → split on `\s+and\s+` (ignore case), trimmed; still fewer → `Give two names separated by |.` Articles whose `Title + " " + Body` contains every name (ignore case): none → `No stored report names both {n1} and {n2}.`; else `{count} reports name both.\n` + `Evidence(those)` |
| figures | regex (ignore case) `([$€£¥]\s?\d[\d,.]*\s?(million|billion|trillion|bn|m|k)?\b|\b\d[\d,.]*\s?(%|percent|per cent|million|billion|trillion|dollars|euros|pounds|people|deaths|victims|jobs|homes|tonnes|tons|acres|votes|years|months|cases|patients|residents|workers|children)\b)`. For each `Found()` article, its first 3 matching sentences: `Show`, line `[source {id}, {domain}] {sentence cut to 360}`; return at 18 lines. None → `No figures found in matching reports.` |
| entities (hidden) | names matching `\b[A-Z][a-z]+(?: (?:of |de |van |von )?[A-Z][a-z]+)+` in `Found()` titles+bodies, counted, top 24 as `{name} ({count})` joined `, `; none → `No recurring names.` |
| compare | every `\d+` in arg; fewer than 2, or either ID not in corpus → `Give two stored source IDs, such as 12 | 15.`; else `Evidence([a, b], 1800)` |
| media | exhibits for source ID `arg` (newest first, first 5) as `Unverified model observation: {description}` lines; none → `No exhibits attached to that source.` |
| web | `WebSearch(arg)` (below) |
| news | `Listing(News(arg))`; on an HTTP error: `The news index is unavailable ({message}) Web results instead:\n` + `WebSearch(arg + " news")` |
| open | `page = Open(Address(arg))`; `Evidence([Stored(page)], 2400)` |
| fetch | if `arg` is not a corpus ID: same as open. Else `page = Open(source.Url)`; `Stored(source.Title, source.Url, page.Body, source.Date)`; `Evidence([that], 2400)` |
| archive | `Archive(Address(arg))` text |
| wiki | `Wikipedia(arg)`; null → `No encyclopedia article found.`; else `Evidence([Stored(page)], 2400)` |
| profile | `Profile(arg)`; null → `No structured record found under that name.`; else `Stored("{label} — Wikidata profile", entity URL, facts text, now "O")`, `Evidence([that], 3000)` |
| domain | `Domain(Address(arg))` stored; `Evidence([that], 2000)` |
| place | `Place(arg)` text |
| papers | `Findings(Papers(arg), "No papers found.")` |
| courts | `Findings(GovInfo(arg, courts), "No court opinions found.")` |
| government | `Findings(GovInfo(arg, not courts), "No government publications found.")` |
| spending | `Findings(Spending(arg), "No federal contracts or grants found.")` |
| donations | `Findings(Donations(arg, key), "No FEC contributions found under that name.")` |
| lobbying | `Findings(Lobbying(arg), "No lobbying filings found.")` |
| companies | `Findings(Companies(arg), "No registered company found under that name.")` |
| filings | `Findings(Filings(arg), "No SEC filings mention that.")` |
| offshore | `Findings(Offshore(arg), "No similar names in the Offshore Leaks database.")` |
| sanctions | `Findings(Sanctions(arg), "The sanctions list could not be checked.")` |
| nonprofits | `Findings(Nonprofits(arg), "No nonprofit found.")` |
| rules | `Findings(Rules(arg, key), "No federal rules or dockets found.")` |
| documents | `Findings(Documents(arg), "No public documents found.")` |
| history | `Findings(History(arg), "No historic newspaper pages found.")` |
| ties | `Findings(Ties(arg, brief), "No documented relationships found.")` |
| known | `Known(arg)` (5.5) |
| images | name = trimmed arg; `Pictures(name, "thing", brief)`; remember under `pictures[name]`. None → `No freely licensed pictures of {name} found.` Else `{n} pictures of {name} found. They go on the board if {name} is listed in Subjects.\n` + first 5 as `{i}. {title} — {license}, {credit} ({origin})` joined `\n` |

`WebSearch(query)`: `Listing(Web(query, setting "brave-key"))`. On an HTTP error: hits = `News(query)` (HTTP errors ignored), then `Encyclopedia(query)` results inserted **before** them (errors here propagate); return `Web search is unavailable right now ({message}) Results from Wikipedia and the news index instead:\n` + `Listing(hits)`.

### 5.5 `known`: what the newsroom already holds

1. If `Known(name)` resolves to a party: its facts (not rejected, ordered by date), first 16. For each, the source from the corpus, else the stored article **unless confidential**; skip if none. `Show(source, quote)`; line `[source {id}, {domain}{, {date}}] {fact sentence}: “{quote}”`.
2. Word-only passage search for the name (top 10). Skip once 24 lines exist, or when the passage does not name it (`Facts.Named(name, text)`, person rules). Source as above (confidential skipped). `Show(source, passage)`; line `[source {id}, {domain}] {passage cut to 360}`.
3. Cases (newest first) that use any of those sources: first 5 as `RSN-{id:000} “{title}”`, inserted as the first line `Already part of: {joined "; "}`.
4. Nothing → `Nothing on file about {name} yet.`; else lines joined `\n`.

### 5.6 Repeats and keys

`Key(tool, arg)`: group = `open` for `fetch`, else the tool. For open/archive/domain: `{group} {Address(arg) trimmed, trailing "/" removed, lower-cased}`. If arg (trimmed) is an integer: `{group} {n}`. Else `{group} {Terms(arg) sorted, joined " "}`.

`Repeats(key, done)`: true when `done` contains the key exactly; or when some done key has the same group, the group is not open/archive/domain, both word sets are non-empty, and `|A ∩ B| / |A ∪ B| ≥ 0.75`.

Test vectors: `web flint lead water` repeats itself and `web crisis flint lead water`; `web emails governor` and `news flint lead water` do not; `open https://b.example/x` does not repeat `open https://a.example/x`.

### 5.7 `NextBest(done)`: what a reporter would do next

1. read = the articles in `seen` (corpus lookups; missing ones skipped), sites = their domains (ignore case). urls = their URLs without trailing `/`.
2. story = `Terms(brief)`. Unopened hits = `offered` whose URL (without trailing `/`, ignore case) is not read and whose `Key("open", url)` is not a repeat; shared = number of `Terms(title + " " + snippet)` in story; keep those with `shared ≥ min(|story|, max(2, (|story| + 1) / 2))` (integer division); order by shared descending.
3. names = matches of `\b\p{Lu}[\p{L}\p{N}-]+` in brief, lower-cased, that are story terms. `Named(hit, titleOnly)` = names is empty, or `Terms(title)` (titleOnly) / `Terms(title + " " + snippet)` overlaps names.
4. In order, return the first that applies:
   - `("open", url)` of the first unopened hit whose `Site(url)` (IDN host without `www.`) is not in sites and `Named(hit, false)`;
   - gist = first 5 story terms joined by a space; `("news", gist)` unless it repeats; `("web", gist + " records documents")` unless it repeats;
   - `("open", url)` of the first unopened hit with `Named(hit, true)`;
   - `("wiki", gist)` unless it repeats;
   - nothing.

### 5.8 `Investigate(topic, model)` — the research loop

1. corpus = Shareable; brief = topic.
2. Seeds: `Semantic.Search(topic)` first 5, then refresh corpus. On an HTTP, I/O or invalid-operation error, or when it returns nothing: `Index.Search(corpus, topic, 5)`.
3. Run record: `Begin(topic, model file name)`. `Log(line)` appends the line to the run trace and reports it as progress.
4. Load the model.
5. Notebook (`history`) starts as `Evidence(seeds)` (cap 720 — the seeds count as read), or `investigator-notebook-empty.txt` when there are none.
6. Menu = full kit menu + `\n` + draft line.
7. If fewer than 3 seeds: `Log("web · " + topic)`; append `"\nweb " + topic + " returned:\n" + WebSearch(topic)`; on any error append `"\nweb search unavailable: " + message`.
8. steps = setting `research-steps` as an integer clamped to 3–40, default **12** (the UI offers 6, 12, 20, 30).
9. Notebook budget = `clamp((Context − 1800) × 3 − menu length, 4000, 120000)` characters. `Context` = the model context (setting `context`, default 8192).
10. `done = [Key("web", topic)]` (always, even when step 7 did not run). `repeats = 0`, `nudges = 0`.
11. `Do(tool, arg, why)`: add `Key(tool, arg)` to done; `Log("{tool} · {arg}")`; if why non-empty `Log("Why: " + why)`; output = `Use(tool, arg)`, or on any error (not cancellation) `{tool} unavailable: {message}`; append `"\n{tool} {arg} returned:\n{output}"` to the notebook; write the first 1600 characters of output to the run trace (not progress).
12. For i = 0 … steps−1, left = steps − i:
    1. `Log("Research step {i+1} of {steps}")`.
    2. If the notebook is longer than the budget, keep only its last `budget` characters.
    3. Status (`investigator-status.txt`): see 5.9.
    4. Ask the model: system `investigator-system.txt`, user `investigator-plan.txt`, schema `investigator-plan-schema.json`, max tokens **400**. The reply is the JSON object (constrained decoding; it is parsed directly — a parse error or a missing `tool` fails the whole investigation). tool = `tool`; arg = trimmed `argument` (missing → empty); why = trimmed `why`.
    5. tool = `draft`: if fewer than 3 sites read, `left > 1`, `nudges < 3` and `NextBest(done)` gives something: nudges += 1, `Log("Only {n} site{s} read. Reading more before the draft.")`, `Do(next, "Confirm the story in another independent source.")`, continue. Otherwise stop researching.
    6. If `Repeats(Key(tool, arg), done)`: if `NextBest(done)` gives something, `Log("Repeat of {tool} · {arg}. Doing something new instead.")`, `Do(next, "Follow an unread lead instead of repeating a step.")`, continue. Else append `"\n"` + `investigator-repeat-note.txt` (tool, argument), `Log("Skipped a repeat: {tool} · {arg}")`; repeats += 1; at 3 `Log("Research is repeating itself. Moving on to the draft.")` and stop; else continue.
    7. Otherwise `Do(tool, arg, why)`.
13. If nothing was seen: throw `The research found nothing citable. Add sources, or try a more specific brief.`

### 5.9 Plan prompt placeholders

`investigator-plan.txt`:
- `{{topic}}` — the brief.
- `{{left}}` — steps left (integer); `{{left_plural}}` — empty when left = 1, else `s`.
- `{{menu}}` — planning menu (5.1).
- `{{done}}` — the done keys joined `; `.
- `{{status}}` — rendered `investigator-status.txt`.
- `{{history}}` — the notebook.

`investigator-status.txt`:
- `{{read_count}}`, `{{read_plural}}` (empty when 1, else `s`), `{{site_count}}`, `{{site_plural}}` (same rule).
- `{{site_list}}` — when sites exist, ` (` + first 8 sites joined `, ` + `)`; else empty.
- `{{unread_block}}` — the first 6 offered hits whose URL is not read: `\nResults not opened yet:\n` + lines `- {title} — {url}` joined `\n`; empty when none.

`investigator-repeat-note.txt`: `{{tool}}`, `{{argument}}` (the model's argument as given, trimmed). Appended to the notebook as `"\n"` + rendered text.

### 5.10 The draft

1. Packet budget = `clamp((Context − 3400) × 3, 4000, 120000)`.
2. Order: `newest` = `order` reversed (most recent first). `firsts` = the first ID of each domain in that order. Iterate `firsts`, then the rest of `newest`.
3. For each: text = that source's notes cut to 3000; line = `{"Source":{id},"Title":"…","Domain":"…","Text":"…"}` (§0.7). If the packet length plus the line length exceeds the budget and at least one source is selected, stop. Append the line followed by `\r\n` (Windows `AppendLine`); select the article with its body replaced by `text`.
4. Prompt = `investigator-draft.txt` with `{{topic}}` = the brief and `{{packet}}` = the packet (ends with `\r\n`).
5. Attempts 0, 1, 2: `Log("Drafting cited findings")` on the first, `Log("Correcting source quotations")` after. Ask: system `investigator-system.txt`, schema `investigator-draft-schema.json`, max tokens **2600**. Deserialise as `{Title, Summary, Claims[{Text, Source, Quote}], OpenQuestion, Subjects[{Name, Kind, Role}]}` (exact, case-sensitive property names; a JSON error fails the investigation).
   - `Ground` (5.11). If claims were dropped: `Log("Dropped {n} claim(s) whose quotation is not in the sources.")`. None left → invalid draft `No claim quoted its source exactly.`
   - `Subjects` (5.12); `SaveDraft` (requires a non-blank title and summary, 1–12 claims, each with text, a quote of at least 12 characters (trimmed) contained in `Title + " " + Body` of a selected source (ignore case); else invalid `The draft needs a headline, summary and one to twelve cited claims.` / `A claim needs an exact supporting quotation from a retrieved source.`).
   - An invalid draft on attempts 0 and 1 appends `"\n"` + `investigator-draft-retry.txt` (`{{error}}` = the message) to the prompt (cumulatively) and retries; on attempt 2 it fails the investigation.
6. After saving: `Pin` (5.13); add every seen source to the case's sources; unless setting `keep-cited` is `off`, keep a dated copy of each cited web source with no copy yet (`Log("Kept a dated copy of {n} cited page(s).")` when n > 0); `Connect` (5.15; errors logged as `Connections could not be worked out: {message}`); finish the run `Completed`; return the case ID.
7. Any failure: log the message to the trace, finish the run `Cancelled` (if cancelled) or `Failed`, rethrow.

Run states: `Working` (initial), `Completed`, `Failed`, `Cancelled`, `Graded` (discovery), `Interrupted` (set at start-up for runs still `Working`).

`Sentences(text)` (investigator): split on `\n`, then each line on `(?<=[.!?”"])\s+(?=[A-Z“"])` (ASCII capitals only), trim, keep length > 20.

### 5.11 Citation grounding (`Ground(draft, evidence)`)

For each claim:
1. quote = trimmed, then `"`, `“`, `”` trimmed from both ends. cited = the evidence article with that ID. Text(a) = `Title + " " + Body` (Body = the notes the model saw).
2. If cited exists, quote ≥ 12 and Text(cited) contains the quote (ignore case): keep the claim with this quote (the model's casing is kept).
3. Else wanted = `Terms(quote)` (or `Terms(claim text)` when the quote is empty); empty → drop.
4. `Best(a)` = over `Sentences(a.Body)` then `a.Title`: score = (number of the sentence's terms in wanted) / |wanted|; first maximum.
5. match = `Best(cited)` (or none). If its score < 0.6: the best over all evidence; use it if ≥ 0.75.
6. Drop if score < 0.6 or the sentence is shorter than 12. Sentence cut to 320. If Text(source) contains it (ignore case), keep the claim with `Source` = that article and `Quote` = the sentence.
7. Finally remove duplicate (Source, Quote) pairs (ordinal), keeping the first.

Test vector: against `The Rivergate bridge reopened on Tuesday after inspectors completed a structural review.`, the quotes `The Rivergate bridge reopened on Tuesday` (exact) and `inspectors completed the structural review of the bridge` (paraphrase → the full sentence) survive; `“the  Rivergate bridge reopened on tuesday”` is snapped to the full sentence too and then de-duplicated; `The mayor resigned over budget fraud allegations` is dropped. Result: 2 claims, the second quoting the sentence starting `The Rivergate bridge reopened on Tuesday after inspectors`.

### 5.12 Subjects

Text = every selected source's `Title + " " + Body` and every claim text, joined `\n`. For each model subject: name whitespace-collapsed and trimmed; kind kept if one of person, organization, place, thing, event, else `thing`; role trimmed. Keep when the name is longer than 1, starts with a letter, and the text contains it (ignore case). Remove duplicate names (ignore case), first 8. (Test: `Rivergate bridge` kept, `Invented Person` dropped, `rivergate BRIDGE` a duplicate, `Inspectors`/`robot` → `thing`.)

### 5.13 Pinning subjects

1. People (kind person) replace the case's named-individuals list, each with legal status `pending`.
2. context = draft title + " " + summary + " " + claim texts joined by spaces.
3. For each subject: add it to the board (`AddFigure`); `Log("Finding a picture of {name}")`; pictures = those the `images` tool found under a name with the same term set, else `Pictures(name, kind, context + " " + role)`; try the first 3 `Ranked(...)` choices in order, download the first that works, pin it (unconfirmed). If none: `Log("No picture for {name} yet: {first problem} Search again from the board later.")` when problems were reported, else `Log("No safe match for {name}. Choose one on the board.")`. Unexpected errors: `Log("No picture for {name}: {message}")`.

### 5.14 Registers (party file lookups)

| Tool | What | People | Organizations | Host |
|---|---|---|---|---|
| spending | federal contracts and grants | no | yes | usaspending.gov |
| donations | federal campaign contributions | yes | yes | fec.gov |
| lobbying | federal lobbying filings | no | yes | lda.gov |
| companies | company registrations | no | yes | gleif.org |
| nonprofits | nonprofit tax filings | no | yes | propublica.org |
| filings | SEC filings | yes | yes | sec.gov |
| sanctions | sanctions lists | yes | yes | treas.gov |
| offshore | the Offshore Leaks database | yes | yes | icij.org |

A party file lists, under "Not checked yet", each register suited to the party's kind (person → People column; anything else → Organizations column) unless setting `looked:{tool}:{partyId}` is set or one of the party's fact sources has a host equal to `Host` or ending `.{Host}`. "Look up" runs `Lookup(tool, party name)` and sets `looked:{tool}:{partyId}` = local date `yyyy-MM-dd`.

`Lookup(tool, argument)`: corpus = Shareable; brief = argument; `Use(tool, FollowUpArgument(tool, argument))`.

### 5.15 Connect, follow-ups and reading the wire

`Connect(caseId, model)`:
1. brief = the case title if empty. Load the model.
2. For each case source (all of them, confidential included — facts stay on this machine): `Log("Reading source {i} of {n} for facts")`; `Facts.Read` (§6); HTTP / invalid-data / JSON errors: `Log("Could not read that source for facts: {message}")`.
3. If any facts were added: `Log("{n} new sourced facts on file.")`.
4. Index for meaning; failure: `Log("Search by meaning is unavailable, so similar findings are skipped: {message}")`.
5. `Log("Looking for connections")`; `SaveLinks(caseId, Connections.Find(caseId))`; `Log("No new connections.")` or `Log("{n} new possible connection{s} to review.")`.
6. `MissingPieces` (below); HTTP / invalid-data / JSON errors: `Log("Follow-ups could not be worked out: {message}")`.
7. Return the number of new links.

`MissingPieces(caseId)`: links already asked about = the `link` of existing follow-ups. For the case's links (not dismissed; accepted first, then score descending) of kind `chain`, `timing` or `elsewhere` not yet asked, first 6: **skip a link if any of its facts comes from a confidential source**. `Log("Working out what would confirm or rule out: {link title}")`. Ask: system `investigator-system.txt`, user `investigator-missing-pieces.txt`, schema `investigator-missing-pieces-schema.json`, max tokens **700**. For each piece with a known tool, a trimmed question longer than 8 and a trimmed argument longer than 1: `AddFollowUp(caseId, link, question, tool, argument)`.

Placeholders of `investigator-missing-pieces.txt`: `{{brief}}`, `{{link_title}}`, `{{link_detail}}`, `{{menu}}` = `Menu(Searchable)`.

`AddFollowUp`: argument = `FollowUpArgument(tool, argument)`; skip if shorter than 2; skip if the case already has a follow-up with the same tool and the same argument (lower-case compare); insert (unique per case and question; status `open`). Editors can add their own (link 0; question defaults to `{tool}: {argument}`).

`FollowUpArgument(tool, argument)`: text = whitespace-collapsed, trimmed, then `"`, `“`, `”` trimmed. For the named-register tools (spending, donations, lobbying, companies, filings, offshore, sanctions, nonprofits, ties, profile, wiki, known, domain, place, images): split on `,` `|` `;` `/` (trimmed, empties removed), take the first part that is not a bare 4-digit year, remove `\s*\(?\b(1[89]|20)\d{2}\b\)?`, trim. For open, fetch, archive: the text. Otherwise: replace `|` and `,` with spaces, first 10 words. Test vectors: (`lobbying`, `Purdue Frederick Company, 1952`) → `Purdue Frederick Company`; (`spending`, `Purdue Pharma | Sackler family`) → `Purdue Pharma`; (`filings`, `Purdue Pharma (1996)`) → `Purdue Pharma`; (`web`, `a, b | c d e f g h i j k l`) → `a b c d e f g h i j`.

`FollowUp(caseId, model)`: brief = case title + " " + summary; corpus = Shareable. For the first 8 open follow-ups: `Log("{tool} · {argument}")`; clear `hits`; output = `Use(tool, FollowUpArgument(tool, argument))`; if that produced hits and `NextBest([])` says `open`, append `"\n"` + `Use("open", url)`. Errors → `{tool} unavailable: {message}`. Mark done with the first 900 characters of output. Then add every seen source to the case and run `Connect`.

`ReadWire(limit = 25, model)`: load the model; up to `limit` stored articles never read for facts with body longer than 200, newest first; `Log("Reading report {i} of {n} for facts")`; `Facts.Read` (errors skipped); index for meaning (`Search by meaning is unavailable: {message}` on failure). Returns facts added.

### 5.16 Confidential-source exclusions (summary)

- Investigations, lookups and follow-ups see only `Shareable()` sources; meaning search excludes confidential sources; `known` skips confidential sources.
- Follow-up questions are never generated from a link that uses any fact from a confidential source (so nothing confidential becomes a web search).
- Discovery grades leads from shareable sources only.
- Facts are read from confidential sources (local model only) and those facts take part in connection finding for the case.

### 5.17 Model call (shared by every prompt here)

POST `{local runtime}/v1/chat/completions` with `{"model":"newsroom","messages":[{"role":"system","content":system},{"role":"user","content":prompt}],"temperature":0.15,"max_tokens":N,"chat_template_kwargs":{"enable_thinking":false},"response_format":{"type":"json_schema","json_schema":{"name":"newsroom","schema":schema}}}`; the reply is `choices[0].message.content`. Default `max_tokens` is 1400 (used by the discovery grade). Non-2xx → `Inference failed: {body}`.

---

## 6. Facts

### 6.1 Relations, phrases and families

Relations come from `shared/ontology/relations.json` (one per line: `key`, `phrase`, `parent`,
`family`), loaded once in file order. Relations with an empty parent are the 29 top-level
**families of the tree** (identity, kinship, social, education, employment, governance, ownership,
membership, office, money, politics, favor, regulation, scrutiny, knowledge, concealment,
statement, contact, movement, place, production, harm, response, influence, coordination,
dependence, opposition, topic, other); each is also a relation in its own right (a generic one).
`family` is the older grouping today's connection finder uses (tie, power, money, favor, scrutiny,
warning, denial, statement, contact, place, harm, other).

The 30 relations below keep exactly these phrases and families:

| Key | Phrase | Family |
|---|---|---|
| works_for | works or worked for | tie |
| leads | leads or led | tie |
| member_of | is or was a member of | tie |
| appointed | appointed | power |
| owns | owns or owned | tie |
| founded | founded | tie |
| related_to | is family of | tie |
| associate_of | is an associate of | tie |
| paid | paid | money |
| funded | funded | money |
| donated_to | donated to | money |
| lobbied | lobbied | money |
| contracted_with | had a contract with | favor |
| approved | approved | favor |
| decided | decided on | favor |
| regulates | regulates or oversees | power |
| investigated | investigated | scrutiny |
| sued | sued | scrutiny |
| charged | charged | scrutiny |
| warned | warned | warning |
| knew_of | knew of | warning |
| denied | denied | denial |
| said | said | statement |
| met_with | met with | contact |
| communicated_with | communicated with | contact |
| located_in | is located in | place |
| part_of | is part of | tie |
| affected | affected | harm |
| caused | caused | harm |
| other | is connected to | other |

These 30, in this order, are `Facts.Common`: the relations an editor picks from when adding or
correcting a fact. `Picker(current)` = Common, plus `current` at the end when it is a known
relation not among them (so correcting a fact never silently changes its relation).

`Phrase(unknown)` = the key with `_` → space; `Family(unknown)` = `other`.

Tree operations (`Ontology`):
* `Get(key)`: the relation or none. `Families`: keys with an empty parent, in file order.
* `Top(key)`: follow parents to the top; unknown → `other`.
* `Under(key, ancestor)`: true when key is the ancestor or any parent above it is.
* `Norm(s)`: lower case (invariant), runs of `[^\p{L}\p{N}]+` → one space, trimmed.
* `Map(wording, family)`: `w = Norm(wording)`; up to two passes while `w` is not empty:
  1. if `w` with spaces → `_` is a relation key, return it;
  2. if `shared/ontology/synonyms.json` has `w` (a key, or a list of keys): one key → it; a list →
     the first whose `Top` equals `family`, else the first;
  3. remove leading words while more than one word remains and the first is one of `has have had
     was were is are been be being the a an allegedly reportedly apparently also later then
     previously formerly once publicly secretly quietly repeatedly personally directly
     indirectly`.

  Then: `family` when it is a top-level family, else `other`.

Kinds (`shared/ontology/kinds.json`): each kind has a `base` (person, organization, place, thing,
event) and sub-kinds. `Fine(type, partyKind)`: `type` trimmed, lower case (invariant), split at the
first `/`; the kind (trimmed) must be in the file **and** its base must equal `partyKind`, else
`""`. Then `kind/sub` when the trimmed sub-kind is one of its sub-kinds, else `kind`.
`shared/ontology/industries.json` lists sectors; nothing reads it yet.

Party kinds: person, organization, place, thing, event. Object kinds add `amount` and `text` (a value, not a party).

Fact sentence: `"{subject} {phrase} {target}".Trim()` + ` ({date})` when dated; target = object name, or the value.

### 6.2 Extraction (`Facts.Read(source, model)`)

1. digest = first 24 hex characters (uppercase) of SHA-256 of UTF-8 `Title + "\n" + Body`. Skip (0 facts) when this source was already read with this digest, or the body is shorter than 120.
2. window = `clamp((Context − 2200) × 3, 3000, 24000)`. Up to 3 passes over consecutive windows of the body (start 0, window, 2×window).
3. Each pass: ask with system `facts-system.txt`, user `facts-extract.txt`, schema `facts-schema.json`, max tokens **2800**; parse; store (6.3).
4. Record the source as read (digest, model file name); return how many facts were new.

`facts-extract.txt` placeholders: `{{title}}` (source title), `{{date}}` (source date as stored), `{{text}}` (the window of body text).

Expected reply: `{"Facts":[{"Subject","SubjectKind","SubjectType","Relation","Family","Object","ObjectKind","ObjectType","Date","Until","Amount","Role","Place","Modality","Quote"}…]}`, at most 14. `Relation` is the source's own wording; `Family` one of the 29 families. Parsing: missing fields default to Subject "", SubjectKind `thing`, Relation `other`, Object "", ObjectKind `text`, Date "", Quote "", Modality `stated`, the others ""; every field but SubjectKind, Relation and ObjectKind is trimmed. Invalid JSON → no facts.

### 6.3 Validation and storage of model facts

`whole = Title + "\n" + Body`. For each found fact, in order:
1. person = SubjectKind is `person`. Skip unless `Named(subject, whole, person)` and subject length ≥ 2.
2. party = ObjectKind is a party kind. A party object must be `Named(object, whole, ObjectKind is person)`; a non-party object must be non-empty.
3. quote = `Snap(quote, subject + " " + object, source)`; skip if none.
4. near = the 240 characters of `whole` before the quote's first occurrence (ignore case) through the quote's end (or just the quote if not found). Both parties must be `Named` in `near` (subject always; object when it is a party).
5. subject ID = `Resolve(subject, kind or thing, source)`; object ID = `Resolve(object, ObjectKind, source)` for parties, else 0. Skip when the subject ID is 0 or **equals the object ID** (a party does not pay, fund or lead itself).
6. relation = `Map(Relation, Family)` (6.1). detail = (Phrase = `Cut(Relation.Trim(), 80)`, Modality = the given one when it is one of `stated alleged disputed planned reported not`, else `stated`, Amount = `Cut(Amount, 60)`, Role = `Cut(Role, 80)`, Place = `Cut(Place, 90)`, Until = `Day(Until)`). `AddFact(subject, relation, object, value = object text for non-parties, Day(date), source, quote, origin "model", detail)`; status `found`. Duplicate (subject, relation, object, value, source) is ignored.
7. Whether or not the fact was new: `SetFine(subject ID, Fine(SubjectType, SubjectKind if a party kind else thing))`, and for a party object `SetFine(object ID, Fine(ObjectType, ObjectKind))`.

**Unnamed people.** The prompt lets a subject or object be a person the source describes without
naming, written as the source describes them and starting with "an unnamed" ("an unnamed senior
official at the Water Authority"), with the post in Role. Such a person is *veiled*: the kind is
`person` and `Ontology.Unnamed(name)` (`patterns.md` §4.4). Wherever the steps above ask for
`Named`, a veiled party is asked to be `Described` instead: the lower-case text contains one of
`unnamed`, `anonymous`, `anonymity`, `not named`, `not be named`, `not to be named`, `not
authorized`, `not authorised`, `declined to be identified`, `declined to be named`, `not
identified`, `familiar with` (a source that does not say it keeps a name back is not describing
someone unnamed), and it holds, as a whole word, a word of `Norm(name)` longer than 2 letters other
than `a an one the two three several some unnamed anonymous unidentified at of for and in on with
from who`. In step 7 a veiled party's finer kind is `person/unnamed`. `Resolve` keeps each veiled
person to its source (data spec §7.2), so two unnamed officials in two sources stay two parties;
`identity.unnamed-official` asks whether one may be a named person, and never says so.

`Cut(s, n)` = `s` trimmed; if longer than n, the first n characters with trailing white space removed.

`Named(name, text, person = true)`: trimmed name shorter than 2 → false. True when text contains `Bare(name)` (ignore case); or the name has `(...)` and text contains that content (case-sensitive); or text contains `NameKey(name)` (ignore case, key longer than 1); or `Initials(key)` has ≥ 3 letters and text matches `\b{INITIALS}\b` (upper-case, case-sensitive); or, for people only, the key has more than one word, the last word is longer than 3, and text matches `\b{last}\b` (ignore case).

`Snap(quote, hint, source)`: quote trimmed and stripped of `"` `“` `”`; whole = `Title + " " + Body`. If quote ≥ 12 and whole contains it (ignore case): return the source's own text at that position (source casing). Else wanted = `Terms(quote)` or `Terms(hint)` when the quote is empty; none → null. Best over `Sentences(body)` + title by the share of wanted terms (first maximum); score < 0.6 or sentence < 12 → null; else the sentence cut to 400.

`Sentences` (facts): like the investigator's but the lookahead is `(?=[\p{Lu}“"])` (any upper-case letter).

`Day(date)`: match `^(\d{4})(?:-(\d{2}))?(?:-(\d{2}))?`; no match or year outside 1700–2100 → empty; else the match with any trailing `-` removed (`2019-3-5` → `2019`).

`NameKey(name)`: `Bare`, lower-case; remove `['’]s\b`; replace runs of `[^\p{L}\p{N}&]+` with a space, trim; repeatedly remove a leading title (ignore case) `^(the|mr|mrs|ms|miss|dr|prof|professor|sir|dame|gov|governor|former|sen|senator|rep|representative|congressman|congresswoman|president|vice president|mayor|judge|justice|ceo|chairman|chairwoman|chair|director|secretary|minister|commissioner|attorney general|lt|col|gen|general|sgt|capt|captain|rev|reverend)\s+` until nothing changes; remove a trailing `\s+(inc|llc|ltd|corp|corporation|co|plc|sa|ag|gmbh|lp|llp|company)$`; trim. `Initials(key)` = first letters of the words not in {of, the, and, for, on, in, at, to, &}.

`Resolve(name, kind, source)` is specified in the data spec (aliases, acronyms, surname-in-same-source rule).

### 6.4 Record facts

For each `RecordFact`: skip when the trimmed subject is shorter than 2, the trimmed object is empty, or the stored source body does not contain the line (ordinal, exact). Subject = `Resolve(subject, kind, source)`; object resolved when its kind is a party kind, else stored as a value. Relation is stored as given. Origin `record`, status `record`. `Date` through `Day`.

### 6.5 Storage

Table `facts(id, subject, relation, object (0 = none), value, date, source, quote, status, origin, embedded, created)`, unique on (subject, relation, object, value, source). Status `found` (model), `record` (official record), `accepted`/`rejected` (editor). Rejected facts are excluded from everything below except `FactsByIds` (used by "similar" links). `facts_read(source, digest, model)` records what was read.

### 6.6 Identifiers (`Identifiers.Read(text)`)

Identifiers are read without a model, from every source when it is stored (data.md `Chunk`), so
exact matches can later join parties that go by different names. Each pattern is applied to the
whole text; when it has a group 1 that matched, that group is the raw value, else the whole
match. Then the raw value is cleaned (below); an empty result is dropped. The result is the
distinct (kind, value) pairs, ordered by kind then value, ordinal.

| Kind | Pattern | Clean |
|---|---|---|
| `email` | `[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}` | lower case |
| `phone` | `\+[1-9][0-9 ().-]{6,18}[0-9]` | `+` and its ASCII digits; kept when 8–15 digits |
| `phone` | `\([0-9]{3}\) ?[0-9]{3}[-.][0-9]{4}\b` | `+1` and its digits (8–15 digits) |
| `phone` | `\b[0-9]{3}[-.][0-9]{3}[-.][0-9]{4}\b` | `+1` and its digits (8–15 digits) |
| `web domain` | `https?://([A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+)` | lower case; a leading `www.` removed |
| `web domain` | `\b([A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.(?:com\|org\|net\|gov\|edu\|io\|info\|biz\|co\|us\|uk\|ca\|au\|nz\|in\|eu\|de\|fr\|ch\|ru\|cn\|hk\|sg\|ae\|ky\|vg\|pa\|cy\|lu\|li\|me\|tv\|ly\|ai))\b` | as above |
| `lei` | `\b[A-Z0-9]{18}[0-9]{2}\b` | kept when `Mod97(value) == 1` |
| `iban` | `\b[A-Z]{2}[0-9]{2}(?: ?[A-Z0-9]{4}){2,7}(?: ?[A-Z0-9]{1,3})?\b` | spaces removed; kept when 15–34 long and `Mod97(value[4..] + value[..4]) == 1` |
| `vessel imo` | `\bIMO(?: [Nn]umber\| [Nn]o\.?)?[: ]*([0-9]{7})\b` | kept when the sum of the first six digits × 7, 6, 5, 4, 3, 2, mod 10, is the seventh |
| `tax number` | `\b(?:EIN\|Employer Identification Number)\b[^0-9\n]{0,12}([0-9]{2}-?[0-9]{7})\b` | `-` removed, then written `NN-NNNNNNN` |
| `company number` | `\b[Cc]ompany (?:[Nn]umber\|[Nn]o\.?\|[Rr]egistration [Nn]umber)[: ]*([A-Z]{2}[0-9]{6}\|[0-9]{8})\b` | as found |
| `crypto wallet` | `\b0x[0-9a-fA-F]{40}\b` | lower case |
| `crypto wallet` | `\bbc1[02-9ac-hj-np-z]{11,71}\b` | lower case |

(`\|` in the table is a plain `|` in the pattern.) Patterns use no look-around and only ASCII
classes, so .NET, the Rust `regex` crate and ICU read them the same way.

`Mod97(s)` (ISO 7064 MOD 97-10): r = 0; for each character, v = its digit value (`0`–`9`) or
letter value (`A` = 10 … `Z` = 35), any other character → the result is −1; r = (r × 100 + v)
mod 97 when v ≥ 10, else (r × 10 + v) mod 97. The result is r.

---

## 7. Connections

`Find(caseId)` builds links from stored facts only. Inputs:
- case sources = the case's recorded sources plus every source its claims cite;
- all usable facts in id order → the graph: `Usable()` = all facts (not rejected) except those with Modality `not` (the source says it did not happen);
- in-case facts = facts whose source is a case source;
- actors = subjects and (non-zero) objects of in-case facts (insertion order), plus the board's subjects that resolve to a known party;
- titles: source → `{title} ({domain})`, or `source {id}` if missing;
- other cases: for every other case (newest first), each of its sources maps to `case RSN-{id:000} “{title}”` (first case wins).

Results: every set of `shared/patterns/index.json` in order (`patterns.md`): chains (`path.chain`, first 12), timing (first 10, by score), elsewhere (first 10, in actor order), similar (first 8, in fact order), each link weighed by the breakers first (`breakers.md`; 7.8). All get the case ID. `Line(fact)` = `{sentence}. “{quote}” — {title} [fact {id}]`.

### 7.1 Graph

Degree of a party = number of facts naming it as subject or object (facts without an object count for the subject). Edges: only facts with an object, listed under both parties in fact order. `Rarity(p) = 1 / log2(2 + degree(p))`.

### 7.2 Chains

Ends: the board's party IDs, then in-case parties ordered by how often they appear in in-case facts (descending, first-seen order for ties), distinct, only parties with edges, first 14.

For each start in ends: breadth-first search up to 4 levels, remembering the fact path that first reached each party. A party other than the start with degree > 60 is reached but not expanded. From each expanded party, at most its first 200 edges are followed.

For each end in ends with `end > start` (numeric ID) that was reached: path = facts; skip when the path has fewer than 2 facts. Middle = the parties passed through (excluding the end). sources = distinct sources in the path; skip when sources = 1 and the path has exactly 2 facts. outside = any path fact from a non-case source.

```
score = Π over middle m of (Rarity(m) × 1.6)
        × (0.5 + 0.5 × sources / pathLength)
        × (outside ? 1.3 : 1)
        × mean over path facts of (status is accepted or record ? 1.2 : 1)
        / sqrt(pathLength − 1)
```
rounded to 3 places.

Link: kind `chain`; signature `chain:{min(start,end)}-{max(start,end)}:{middle IDs joined ","}`; title `{start name} ↔ {end name} through {middle names joined ", "}`; detail `{n} sourced facts from {s} source{s}{, some from outside this case}:\n` + path lines joined `\n`; facts = path fact IDs.

Then: order by score descending, group by the middle-ID part of the signature, keep the best 3 of each group, order by score descending again.

### 7.3 Timing, and every other pattern

`When(date)`: split on `-`; year must parse and be ≥ 1700; month and day default to 0. `Before(a, b)` is true only when the order is certain: different years → by year; same year and both months known and different → by month; same year and month → only if both days are known, by day; any unknown month (with the same year) → false. (Test: `Before("2019-03","2020-06")` true; `Before("2019","2019-06")` false; `Before("","2020")` false.)

`Years(a, b) = |b.year − a.year + (b.month − a.month) / 12|` (unknown months are 0); 9 when either date is missing.

`Circle(p)`: p, plus every party linked to p by a fact whose relation is works_for, leads, member_of, owns, part_of or founded (either direction), plus — for each of those near parties with degree ≤ 60 — every object of their own works_for or leads facts (where they are the subject).

The timing links (money then a favor, warned or knew then acted, the revolving door) are patterns in `shared/patterns/timing.json`, matched by the engine of `patterns.md`.

### 7.4 Elsewhere

For each actor (actor order): outside = all facts naming it whose source is not a case source; skip if none or the actor has no name in the graph. cases = distinct other-case labels of those sources (first-seen order). Detail: an `Also in {cases joined "; "}.` line if any, then up to 8 fact lines ordered by (source belongs to another case first, then date string descending); every line, including the "Also in" line, ends in a newline (`\r\n` on Windows), and the whole detail has trailing whitespace trimmed. Score = `min(|outside|, 8) × Rarity(actor) × (cases ? 1.5 : 1) / 4`, rounded. Title `{name} also appears in {n} other source{s}{, including {c} other case{s}}` (n = distinct outside sources). Signature `elsewhere:{actor}`. Facts = the first 8 outside facts in fact order.

### 7.5 Similar

For each in-case fact with a stored vector: the 10 nearest fact vectors, keeping distance < 0.2 and a different ID; those facts (rejected included, Modality `not` excluded) from non-case sources not already used by an earlier similar link. None → skip. where = their distinct other-case labels. Title `Similar finding elsewhere: {sentence}`. Detail `In {where joined "; "}.\n` (if any) + `This case: {Line(f)}\n` + first 4 as `Elsewhere: {Line}` joined `\n`. Facts = f then the first 4. Score = `0.4 + 0.2 × count + (where ? 0.5 : 0)`, rounded. Signature `similar:{fact id}`.

### 7.6 Saving links and editor rulings

`SaveLinks`: delete the case's `new` links whose signature is not in the fresh set; upsert every fresh link by (case, signature), updating title, detail, facts, score, pattern, strength, confidence, for and against but **keeping status and reason**. Returns links (not dismissed) whose signature was not present before. Status values `new`, `accepted`, `dismissed`. Listing order: accepted first, then score descending. Interface strength: score ≥ 1 `strong`, ≥ 0.5 `moderate`, else `weak`.

### 7.8 Weighing

Every link a pattern or operator makes is weighed before it is kept (`breakers.md`): it carries
its pattern id, a strength (the pattern's score capped at 1), a confidence (0–1, from its facts'
standing, independent sources, the editors' record with its pattern, and the breakers that fire),
and lines for and against. A breaker veto, or confidence under 0.25, leaves the link out. The
score that orders links is the pattern's score × confidence. An editor's dismissal may carry a
reason (`identity`, `ordinary`, `sources`, `timing`, `explained`, `other`), which later links
sharing two or more of its parties are weighed by.

### 7.7 Resurfacing ("Back in play")

For each case in `Review` (newest first): parties = subjects and objects of facts from its sources; up to 3 facts (highest fact ID first) from sources that **no case uses** and that name one of those parties. All results ordered by fact ID descending, first `limit` (the memory page shows 5). Confidentiality is not filtered here.

---

## 8. Discovery: the daily automatic assignment

`Sweep()` runs after an automatic wire refresh when setting `commission` = `yes`.

1. If the chosen model file (setting `model`) does not exist: progress `Wire updated. Select a model to enable automatic investigations.`; stop.
2. day = local date `yyyy-MM-dd`. If setting `commission-day` = day: progress `Wire updated. Today’s automatic assignment has already run.` (typographic apostrophe); stop. **One commissioned case a day.**
3. For the first 3 of `Index.Leads(Shareable())`:
   - key = `lead-` + uppercase hex SHA-256 of the UTF-8 text of the lead's source IDs sorted ascending and joined with `,`. Skip a lead whose key setting is non-empty (each lead is graded once, ever).
   - Load the model; progress `Grading lead · {anchor}`.
   - Ask: system `discovery-grade-system.txt`, user `discovery-grade.txt`, schema `discovery-grade-schema.json`, default max tokens (1400). `{{headlines}}` = the first 7 sources as `{domain} — {title}` joined `\n`.
   - Run record `Lead assessment · {anchor}` with the trace line `{score}/10 · {reason}`, finished `Graded`.
   - score < 7: store the raw reply under the key; next lead.
   - score ≥ 7: `Investigate(anchor, model)`; then store the reply under the key, set `commission-day` = day, progress `Automatic investigation ready for review.`; stop. (If the investigation fails, neither setting is written and the error propagates.)
4. No lead qualified: progress `Wire updated. No new lead met the assignment threshold.`

---

## 9. Settings keys used in this area

| Key | Meaning |
|---|---|
| `feeds-seeded` | `yes` once the default feeds were added |
| `feeds-us` | `yes` once the old UK defaults were swapped for US ones (or a newsroom was seeded with US ones) |
| `automatic` | `yes` → refresh the wire every 30 minutes |
| `commission` | `yes` → run Discovery after an automatic refresh |
| `commission-day` | local date of the last automatic investigation |
| `lead-{SHA256}` | the grading reply for a lead (graded leads are never graded again) |
| `model` | path of the investigation model |
| `context` | model context size (default 8192) |
| `embedding` | path of the embedding model |
| `research-steps` | steps per investigation (3–40, default 12) |
| `brave-key` | Brave Search API key (optional) |
| `data-gov-key` | api.data.gov key (optional; `DEMO_KEY` otherwise) |
| `sec-contact` | contact text added to the User-Agent for sec.gov |
| `keep-cited` | `off` disables dated copies of cited pages |
| `looked:{tool}:{partyId}` | date a register was searched for a party |

---

## 10. Prompt files

| File | Used by | Placeholders |
|---|---|---|
| `investigator-system.txt` | plan, draft, missing pieces (system) | none |
| `investigator-tools.txt` | the kit / menus | none (data) |
| `investigator-tool-draft.txt` | planning menu, last line | none |
| `investigator-plan.txt` | each research step (user) | `topic`, `left`, `left_plural`, `menu`, `done`, `status`, `history` |
| `investigator-plan-schema.json` | each research step | none |
| `investigator-status.txt` | inside the plan prompt | `read_count`, `read_plural`, `site_count`, `site_plural`, `site_list`, `unread_block` |
| `investigator-notebook-empty.txt` | notebook start without seeds | none |
| `investigator-evidence-empty.txt` | `Evidence([])` tool output | none |
| `investigator-repeat-note.txt` | notebook note after a skipped repeat | `tool`, `argument` |
| `investigator-draft.txt` | the draft (user) | `topic`, `packet` |
| `investigator-draft-retry.txt` | appended after a failed draft | `error` |
| `investigator-draft-schema.json` | the draft | none |
| `investigator-missing-pieces.txt` | follow-up proposals (user) | `brief`, `link_title`, `link_detail`, `menu` |
| `investigator-missing-pieces-schema.json` | follow-up proposals | none |
| `facts-system.txt` | fact extraction (system) | none |
| `facts-extract.txt` | fact extraction (user) | `title`, `date`, `text` |
| `facts-schema.json` | fact extraction | none |
| `discovery-grade-system.txt` | lead grading (system) | none |
| `discovery-grade.txt` | lead grading (user) | `headlines` |
| `discovery-grade-schema.json` | lead grading | none |

Files are UTF-8 without BOM and have no trailing newline; substitute `{{name}}` literally (values are not escaped). Placeholders never occur in the schemas. The tool outputs in §5.3–5.5 are also sent to the model (inside the notebook) and are specified verbatim there.

---

## 11. Known ambiguities and platform differences

1. **PDF text** order and spacing depend on the PDF library (§2.9).
2. **Platform error messages** (timeouts, DNS, TLS, XML) appear inside tool output and feed status; only the app's own messages are fixed.
3. **CRLF**: the draft packet lines, PDF page lines, Wikidata profile property lines and "elsewhere" detail lines end with `\r\n` on Windows (`AppendLine`). To give the model identical bytes, macOS and Linux must emit `\r\n` in exactly those places.
4. **String ordering** of terms and dates (§0.6).
5. **Feed date parsing** uses .NET's lenient parser; dates without an offset are read as local time.
6. **Timeouts are not HTTP errors**: a Brave timeout does not fall back to DuckDuckGo, a page timeout does not try the Wayback Machine, a web-search timeout does not fall back to Wikipedia/GDELT (the step reports `{tool} unavailable: {message}`). Reproduce this, do not "fix" it, unless Windows changes too.
7. **Redirects HTTPS → HTTP** are not followed (.NET rule).
8. The wire client (§1.2) has no private-address guard, unlike research.

## 12. Editorial copilot (case dossier)

The Windows source is `windows/RedString/Cases.cs`, `Copilot` → `Ask`.

1. An empty question is refused with "Enter a question first." While waiting, the answer area reads "Reading the case…".
2. Load the model from setting `model`.
3. Call `Chat` with no schema and the default token limit:
   - System prompt: `prompts/copilot-system.txt`.
   - User message: `prompts/copilot-user.txt`. `{{draftJson}}` is the case's draft object serialised with the .NET default encoder (compact, escaped as in `json-encoding.md`). `{{question}}` is the editor's text, as typed. The two are joined by a literal LF.
4. Report "Copilot answered." The answer is kept per case and cleared when another case is opened.
