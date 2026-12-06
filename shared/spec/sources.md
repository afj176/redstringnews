# Sources: finding, checking and following everything the newsroom reads

Reference implementation: `windows/Newsroom/Sources.cs` (the engine), `windows/Newsroom/Atlas.cs`
(the source atlas), the source rows in `windows/Newsroom/Desk.cs`, the refresh in
`windows/Newsroom/Wire.cs`, and the Sources tab in `windows/RedString/SourcesTab.cs`. Data files:
`shared/atlas/outlets.tsv`, `shared/atlas/countries.tsv`, `shared/atlas/topics.json`.

Conventions of `research.md` §0 apply (UTF-16 lengths, ordinal ignore-case comparisons, .NET
regex flavour, `Plain`, `E(s)`, `Short`, dates in `"O"` form). Every string in `code font` is
verbatim.

The idea: everything the newsroom reads is a **source**. A source is one row of the `feeds` table
with a **kind**:

| Kind | Tag shown | What it is | Refreshed by |
|---|---|---|---|
| `feed` | `Feed` | An RSS or Atom feed of an outlet or site | the wire client (`research.md` 1.2) |
| `records` | `Records` | A feed of public records (Federal Register, court opinions, SEC filings, GOV.UK) | the research client (`research.md` §2) |
| `search` | `Search` | A news search feed (GDELT) for a name, topic or place | the research client |
| `watch` | `Watch` | A web page with no feed, watched for changes | the research client |
| `doc` | `Doc` | A document kept once (PDF or page) | never |

The research client is used for every kind but `feed` because it refuses private addresses
(`research.md` 2.2), paces GDELT, and sends the SEC contact to sec.gov.

---

## 1. Stored sources

### 1.1 Columns

The `feeds` table gains five columns. On open, each one missing is added (same pattern as
`cases.meta`):

| Column | Definition | Meaning |
|---|---|---|
| `kind` | `TEXT DEFAULT 'feed'` | one of the kinds above |
| `name` | `TEXT DEFAULT ''` | display name; blank → the host (1.3) |
| `meta` | `TEXT DEFAULT '{}'` | JSON object (1.2) |
| `added` | `TEXT DEFAULT ''` | UTC `"O"` when added through `AddSource`; `''` for older rows |
| `seen` | `TEXT DEFAULT ''` | `watch` only: the page text last seen (≤ 18000 characters) |

### 1.2 `meta` JSON

An object with string values only, written with the keys in this order and only when non-empty:
`scope`, `place`, `country`, `language`, `owner`, `site`, `why`, `atlas`. Reading ignores unknown
keys; a missing key or a parse error reads as `''`.

- `scope` ∈ `local`, `regional`, `national`, `wire`, `records`, `search`, `watch`, `doc` (2.6).
- `place`: the place it covers (`Northbrook`); `country`: ISO 3166-1 alpha-2 (`US`).
- `language`: ISO 639-1 (`en`); `owner`: owner's name; `site`: the outlet's homepage URL.
- `why`: the short reason it was proposed (`covered it 23 times`, `its own site`).
- `atlas`: the Wikidata id of the atlas outlet (`Q1234`).

### 1.3 Operations (`Desk`)

| Operation | Behaviour |
|---|---|
| `AddSource(url, kind, name, meta) → bool` | `INSERT OR IGNORE INTO feeds(url,kind,name,meta,added) VALUES(?,?,?,?,?)` with `WebUrl(url.Trim()).AbsoluteUri`, the kind, the trimmed name, `Meta.Write(meta)` and now `"O"`. True when a row was inserted. |
| `Feeds()` | unchanged SQL; the row now carries `Kind`, `Name`, `Meta` (parsed), `Added`, `Seen`. |
| `WatchSeen(id, text)` | `UPDATE feeds SET seen=? WHERE id=?`. |
| `SourceName(feed)` | `Name` when non-blank, else the URL host with `www.` and `feeds.` removed (the old feed label). |
| `IsYours(url) → bool` | true when some row's URL equals `WebUrl(url).AbsoluteUri`, or some row of kind `feed`, `watch` or `doc` has the same host ignoring a leading `www.` (ordinal ignore-case) **and** the same path with any trailing `/` removed. |
| `FollowsHost(host) → bool` | true when some row of kind `feed` has that host or its `meta.site` has that host (both compared without a leading `www.` or `feeds.`, ordinal ignore-case). |

`AddFeed(url)` stays as it is (kind `feed`, no name or meta).

### 1.4 Settings

| Name | Value |
|---|---|
| `sources-setup` | `done` once the first-run proposal was used or dismissed (5.1). |
| `beat-topics` | topic keys (3.3, 3.3a) joined by `,` |
| `own-topics` | JSON array of the labels of the editor's own topics (3.3a), in the order added |
| `topic-ideas` | JSON array of `{"label", "why"}`: the topics the model suggested (3.3b), newest first |
| `beat-places` | JSON array of `{"Name":…,"Country":…,"Lat":…,"Lon":…}` (Lat/Lon numbers, `null` for a whole country) |
| `beat-languages` | no longer written or read: the wire is English-only for now, so the beat's languages are always `["en"]` (an old saved value is ignored) |

---

## 2. The engine (pure parts)

Everything in this section is offline and covered by checks (§7).

### 2.1 What was pasted: `Sources.Classify(text) → Paste`

`t = text.Trim()`. Blank → `ArgumentException("Paste a site, a feed, an article, a document or a name.")`.

1. **OPML**: `t` starts with `<` and contains `<opml` (ignore case) → `Paste(Opml, [t])`.
2. Split `t` at runs of whitespace and commas into tokens. When there are at least 2 tokens and
   every token is an address (below) → `Paste(Many, addresses)` (distinct, in order, at most 500).
3. One token that is an address → `Paste(Url, [address])`.
4. Otherwise → `Paste(Name, [t with runs of whitespace collapsed to one space, cut to 120])`.

A token is an **address** when it matches `^https?://\S+$` (ignore case), giving the token itself;
or matches `^(?:[\p{L}\p{N}-]+\.)+\p{L}{2,}(?::\d+)?(?:[/?#]\S*)?$`, giving `https://` + token.

### 2.2 Feeds a page links to: `Sources.FeedLinks(html, pageUrl) → [(Url, Title)]`

1. Every `<link\b[^>]*>` (ignore case), in document order. Its attributes are read with
   `\b([\w:-]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+))` (ignore case; first value wins per
   name; names compared ignore case; values HTML-decoded). Keep it when `rel`, lower-cased and split
   at whitespace, contains `alternate`; `type`, trimmed and lower-cased, is one of
   `application/rss+xml`, `application/atom+xml`, `application/rdf+xml`, `application/xml`,
   `text/xml`; and `href` is non-blank. Title = `title` attribute trimmed (may be empty).
2. Then every `<a\b[^>]*>` (ignore case) with an `href`, title = `''`. Keep it when the resolved
   URL's path and query, lower-cased, match
   `(^|/)(feed|rss|atom)(/|\.xml|\.rss|$)|\.rss$|/(rss|feed|atom)\.xml$|[?&]feed=(rss2?|atom)`
   and its host, without a leading `www.`, equals the page host without a leading `www.`, or equals
   `feeds.` or `rss.` followed by it.
3. For both: resolve `href` against `pageUrl`; drop it unless the scheme is http/https; drop it
   when the absolute URL matches `comments|/wp-json/|oembed` (ignore case).
4. Distinct by absolute URL (first wins), at most 12.

### 2.3 Where feeds usually are: `Sources.Guesses(url) → [Url]`

The URL's scheme and authority followed by each of, in order: `/feed`, `/rss`, `/feed.xml`,
`/rss.xml`, `/atom.xml`, `/index.xml`, `/feeds/posts/default`, `/?feed=rss2`.

### 2.4 What a page is: `Sources.Facts(html, url) → PageFacts`

- `Title`: `Meta("og:title", "twitter:title")` (`research.md` 2.8 step 5), else `Plain` of the
  first `<title[^>]*>(.*?)</title>` (ignore case, singleline), else `''`.
- `Site`: `Meta("og:site_name", "application-name")`, else the host without a leading `www.`.
- `Published`: `Meta("article:published_time", "datePublished", "date", "dc.date", "pubdate")`
  parsed with offset → UTC `"O"`, else `''`.
- `Body`: `Wire.Readable(html)`. `Words`: number of `\S+` matches in `Body`.
- `IsArticle`: `Meta("og:type")` equals `article` (ignore case), or `Published` is non-empty, or the
  HTML matches `"@type"\s*:\s*"(NewsArticle|Article|ReportageNewsArticle|AnalysisNewsArticle|BlogPosting)"`,
  or (`Body` length ≥ 1500 and the HTML contains `<article` (ignore case)).
- `Language`: the first `<html\b[^>]*\blang\s*=\s*["']?([A-Za-z]{2,3})` (ignore case) group,
  lower-cased; else `''`.
- `Watch`: pages on the same site worth watching (2.5) with the default words.

### 2.5 Pages worth watching: `Sources.WatchLinks(html, url, words) → [(Url, Text)]`

Every `<a\b[^>]*?href\s*=\s*["']([^"']+)["'][^>]*>(.*?)</a>` (ignore case, singleline). Text =
`Plain(inner)`. Resolve the href against `url`, drop the fragment, keep http/https only, keep it
when its host without `www.` equals the page's host without `www.` and it is not the page itself.
Keep it when `(Text + " " + path)`, lower-cased, matches `words`, unless it looks like a story: the
path matches `/(19|20)\d{2}/\d{1,2}/` or its last non-empty segment has 4 or more `-`. Distinct by URL, at most 6, text
cut with `Short(text, 60)` (a blank text becomes the path).

Default `words` (used by `PageFacts` and when no topic adds more):
`\b(agendas?|minutes|meetings?|press|news ?releases?|notices?|bids?|procurement|tenders?|solicitations?|public notices?|council|board)\b`.
When topics are chosen (§3.3), `words` = the default alternatives plus each chosen topic's `watch`
words, in topic order, as one alternation inside the same `\b(…)\b`.

### 2.6 What a feed is: `Sources.Describe(xml, feedUrl, now) → FeedFacts`

Parse as in `research.md` 1.4 steps 1–2 (same errors). Then:

- `Title`: `Plain` of the first `title` element that is a direct child of the RSS `channel`, or of
  the root (Atom, RDF's `channel`); else `''`.
- `Site`: RSS: text of `channel/link`; Atom: `href` of the first root `link` with `rel` absent or
  `alternate`; resolved against `feedUrl`; else `''`.
- `Language`: text of `channel/language`, else the root's `xml:lang`; first 2 letters lower-cased;
  else `''`.
- `Items` = `Wire.Parse(xml, feedUrl)`; `Count` = number of items.
- `Dates`: for each item, its raw date field (`pubDate`, `published`, `updated`, `date`) parsed as
  in 1.4 step 8 **without** the "now" fallback; unparseable ones are skipped.
- `Newest` / `Oldest`: the latest / earliest of `Dates` (UTC), or none.
- `PerDay`: when at least 2 dates: `count(Dates) / max(1, (Newest − Oldest) in days)`; else 0.
- `Stale`: `Newest` exists and is more than 30 days before `now`.

`Sources.Cadence(perDay)`: ≥ 1 → `~{round(perDay)} a day`; ≥ 1/7 → `~{round(perDay × 7)} a week`;
> 0 → `now and then`; 0 → `''`. Rounding is half to even.

### 2.7 Copies: `Sources.Copies(titles, others) → (Share, Considered, Of)`

`others` = list of (title, label). For each title, terms = `Index.Terms(title)`; skip titles with
fewer than 3 terms (`Considered` counts the rest). A title is a **copy** when some other title with
at least 3 terms has Jaccard similarity `|A ∩ B| / |A ∪ B| ≥ 0.6`; its `Of` vote goes to the label of
the first such other title. `Share` = copies / Considered (0 when nothing is considered). `Of` = the
label with the most votes (first reached on ties), or `''`.

### 2.8 Watching a page: `Sources.Changed(old, now) → [string]`

Lines of `now` (split at `\n`, trimmed, non-empty) that are not among the trimmed lines of `old`
(ordinal), in order, distinct.

### 2.9 OPML: `Sources.Opml(xml) → [(Url, Title)]`

Parse as XML (DTD ignored, no resolver). Every `outline` element (any depth) with an `xmlUrl`
attribute that is an absolute http/https URL; title = `title` attribute, else `text`, trimmed.
Distinct by URL, at most 500. Not OPML or no outlines → `InvalidDataException("That file lists no feeds.")`.

### 2.10 Mix: `Sources.Mix(feeds) → [(Part, Count)]`

Enabled rows only. Part of a row = its `meta.scope`, with `''` → `national`, `search` → `records`,
`doc` → `watch`. Parts, always in this order (zero counts included): `local`, `regional`,
`national`, `wire`, `records`, `watch`. Legend labels: `{n} local`, `{n} regional`,
`{n} national and world`, `{n} wire`, `{n} records and searches`, `{n} watches and documents`.
Bar colours: red, amber, soft, muted, blue, tan (`#C98F5A`).

`Sources.Thin(mix) → Part`: the first of `local`, `records`, `regional`, `watch` whose count is 0;
else `''`. The Fill a gap button opens the first-run proposal focused on it (5.4).

---

## 3. The atlas

### 3.1 `shared/atlas/outlets.tsv`

Built by `shared/atlas/build.ps1` from Wikidata (CC0): news outlets that have an official website
and are not dissolved. UTF-8, tab-separated, a header row, then one outlet per row:

`id` (Wikidata id) · `name` · `site` (absolute URL) · `lat` · `lon` (decimal degrees, invariant,
may be empty) · `place` · `country` (ISO alpha-2, may be empty) · `languages` (ISO 639-1 codes
joined by `,`, may be empty) · `kind` (`paper`, `online`, `broadcast`, `channel`, `wire`,
`magazine`; `channel` is a television channel) · `owner` · `links` (integer: how many Wikipedias
have an article; a rough measure of prominence) · `located` (where the coordinates come from:
`published` for the place of publication P291, `headquarters` for P159, `in` for P131, or empty) ·
`feed` (the outlet's web feed address from Wikidata P1019, https preferred, may be empty; for a
large outlet whose site is a home page and whose host, without `www.`, is listed in the hand-kept
`shared/atlas/feeds.tsv`, that file's feed — applied by `shared/atlas/feeds.ps1`, which
`build.ps1` runs last).

The last two fields may be missing (older files): they read as empty. A `feed` that does not start
with `http` reads as empty.

An outlet **covers** a place (can be its local or regional news) unless its kind is `wire` or
`channel`, or its kind is `online` or `magazine` and `located` is `headquarters` (a site that is
only headquartered somewhere is not that place's news).

`shared/atlas/countries.tsv`: `iso` · `name` (English), from the same build.

`Atlas.Load()` reads both, embedded in the app. Rows with fewer than 11 fields are skipped.

### 3.2 Places: `Atlas.Places()` and `Atlas.FindPlaces(query)`

`Places()` = one entry per distinct (`place`, `country`) among outlets with coordinates and a
non-empty place, with the coordinates of its first outlet in file order and `Outlets` = how many
outlets share it. Then one entry per country in `countries.tsv` that has at least one outlet, with
no coordinates.

`FindPlaces(query)`: `q` = trimmed query; empty → none. Entries whose name starts with `q`
(ordinal ignore-case), then those whose name contains `q` elsewhere; within each group countries
first, then by `Outlets` descending, then name (ordinal); at most 8. A place is shown as
`{place}, {country name}`; a country as its name.

`Atlas.Home(region)`: the country entry for an ISO alpha-2 region code (the operating system's
region), or none.

### 3.3 Topics: `shared/atlas/topics.json`

An array, in display order, of objects: `key`, `label`, `terms` (search words, an array), `watch`
(watch-link words, a regex alternation without the outer group), `federal` (Federal Register
agency slugs, an array), `courts` (true when court opinions matter), `govuk` (GOV.UK search
keywords, a string or `""`).

### 3.3a Own and suggested topics

The app's topics are a short list; an editor adds their own, and the newsroom's cases suggest more.

- `Topics.Label(text)`: every run of whitespace (`\s`) one space, trimmed; when longer than 40
  UTF-16 units, its first 40 with trailing whitespace trimmed.
- `Topics.Slug(label)`: lower case (`ToLowerInvariant`), every run of characters other than `a`–`z`
  and `0`–`9` one `-`, trimmed of `-`.
- `Topics.Own(text) → Topic or none`: `label = Label(text)`, `slug = Slug(label)`. None when the
  slug is empty, or when one of the app's topics has the slug as its `key` or the label as its
  `label` ignoring case (ordinal). Otherwise the topic `key` `own-<slug>`, `label`, `terms`
  `[label]`, `watch` the slug with each `-` replaced by `\s+`, `federal` empty, `courts` false,
  `govuk` the label.
- `Desk.OwnTopics()`: `Own` of each label of the setting `own-topics` (not JSON, or not an array of
  texts: none), those that make a topic, each key once, in order. `Desk.AllTopics()`: the app's
  topics, then the own ones. Everything that takes the beat's topics (`Plans`, `WatchWords`, the
  saved `beat-topics`) takes them from `AllTopics()`.
- `Desk.AddOwnTopic(text)`: none when `Own(text)` is none; the topic already there when one of
  `OwnTopics()` has its key; else the topic, after `own-topics` is saved with its label added last.
- `Desk.RemoveOwnTopic(key)`: `own-topics` saved without the topic of that key, and `beat-topics`
  without the key.
- `Topics.Suggest(industries, have)`: `Own` of each text; those that make a topic whose key is
  not a key of `have`; grouped by key (the first of a group is kept, its count the size of the
  group); ordered by count, high first, then label (ordinal); the first 6.
- `Desk.SuggestedTopics()`: the model's ideas (3.3b: the topics of `TopicIdeas()`), then
  `Suggest` of the industries the newsroom's facts name, with `AllTopics()`; each key once; the
  first 6. The industries are, for every fact of relation `in_industry` that is not rejected
  and whose source is not confidential, in fact id order, the object's name when the fact has an
  object, else its value. (A confidential source never suggests a topic: a topic becomes a public
  search.)

### 3.3b Topics the model suggests

With a model chosen, the model is asked which topics the newsroom's cases and wire point to. Prompts:
`shared/prompts/topics-system.txt`, `topics-suggest.txt`, `topics-schema.json`.

- `Clean(text, most)`: as `Label`, with `most` in place of 40.
- `Topics.Question(have, cases, headlines)`: `topics-suggest.txt` with `{{have}}`, `{{cases}}` and
  `{{headlines}}` each replaced by its list: every item `Clean(item, 160)`, the empty ones left out,
  each as `- <item>`, joined by a line feed; `- (none)` when the list is empty.
- `Topics.Read(answer, have) → ideas`: the answer parsed as JSON; when it is not JSON, not an
  object, or its `topics` is not an array: none. Else for each item in order, until there are 6:
  skipped unless it is an object whose `label` is a text for which `Own(label)` makes a topic whose
  key is not a key of `have` and was not taken by an earlier item; the idea is that topic and `why`:
  `Clean(why, 160)` when `why` is a text, else empty.
- `Desk.TopicMaterial()`: `cases`, the titles of the first 20 of `Cases()`; `headlines`, the titles
  of the first 40 of `Articles()` that are not confidential.
- `Desk.TopicIdeas()`: the setting `topic-ideas`, a JSON array of `{"label", "why"}` (not JSON or
  not an array: none): for each object in order whose `label` is a text for which `Own` makes a
  topic whose key is not a key of `AllTopics()` and was not seen before, that topic and its `why`
  (a text, else empty). So an idea that has become a topic is no longer offered.
- `Desk.KeepTopicIdeas(ideas)`: `topic-ideas` saved as the first 12, each `{"label": the topic's
  label, "why"}`. `Desk.TopicReason(key)`: the `why` of the idea of that key in `TopicIdeas()`, else
  empty.
- `Topics.Ask(desk, models, log)`: nothing (no ideas) when `TopicMaterial()` has no cases and no
  headlines. Else the model is made ready, the log line `Looking for topics in your cases and wire…`,
  one chat with the system prompt, `Question(the labels of AllTopics(), cases, headlines)`, the
  schema and at most 600 tokens; `ideas = Read(answer, AllTopics())`; `fresh` = those whose key is
  not a key of `TopicIdeas()`; `KeepTopicIdeas(fresh, then TopicIdeas())`; returns `fresh`.
- The line that says so, `said(fresh)`: empty when there are none, else `<n> topic suggested for
  your beat: <labels joined by ", ">.` (`topics` when `n` is not 1).
- When it is asked:
  1. after an investigation has put its draft up for review (the model is still loaded): `Ask` with
     a log that shows nothing; the status line is then `Draft ready for review. <said>` when there
     are fresh ideas, else `Draft ready for review.`; a model or network error here is not shown and
     never fails the investigation;
  2. from the **Suggest topics** link of the beat card (5.1), as a job named `Suggest topics`: the
     status line ends as `said(fresh)`, or `No new topics to suggest.`; the Source wire page is
     drawn again.

### 3.4 Proposing outlets: `Atlas.Propose(places, languages) → [Pick]`

`distance` = haversine, Earth radius 6371.0088 km. An outlet **speaks** the beat when its
`languages` is empty or shares a code with `languages` (empty `languages` → every outlet speaks).
Only outlets that speak, and whose `site` is their own (`Atlas.OwnSite`: an absolute URL with no
query whose path does not end, ignoring case, in `.htm`, `.html`, `.php`, `.asp`, `.aspx`, `.cfm`,
`.jsp` or a `/`-segment of digits with an optional trailing `/` — those are catalogue and archive
entries), are considered. Each outlet is picked at most once (first scope wins).

For each place with coordinates, in order:
1. **local**: outlets that cover (3.1), distance ≤ 40 km. Order by kind (`paper`, `online`, `magazine`,
   `broadcast`), then distance ascending, then `links` descending, then id number ascending. At
   most 12 per place.
2. **regional**: outlets that cover, 40 km < distance ≤ 250 km. Order by `links` descending, then
   distance, then id number. At most 6 per place.

Then for each distinct country of the places (a place's country; a country entry's own code):
3. **national**: kind ≠ `wire`, same country, `links` ≥ 8. Order by `links` descending, then id
   number. At most 5 per country.
4. **wire**: kind `wire`, same country. The first by `links` descending, then id number.

Within one scope, a later outlet whose non-empty `owner` equals an earlier pick's owner in that
scope (ordinal ignore-case) is skipped. Output order: all local picks, regional, national, wire.
A pick carries the outlet, its scope and its distance (none for national and wire).

### 3.5 Records and searches for a beat: `Sources.Plans(places, topics) → [Plan]`

A **plan** is a source to propose that is not an outlet: (url, kind, name, why, scope). In order:

1. For each place, one GDELT search (kind `search`, scope `search`): name `News mentioning {place}`,
   why `worldwide news search`, url
   `https://api.gdeltproject.org/api/v2/doc/doc?mode=artlist&format=rss&maxrecords=50&sort=datedesc&timespan=1w&query={E(q)}`
   where `q` = `"{place}"` followed, when topics are chosen, by ` (` + the first 6 distinct terms of
   the chosen topics joined by ` OR ` + `)`. A country entry uses the country name as `{place}`.
2. When any place is in `US`: for each chosen topic's `federal` slug (distinct, in order, at most
   6): kind `records`, name `Federal Register: {slug with "-" → " ", each word's first letter upper-case}`,
   why `federal rules and notices`, url
   `https://www.federalregister.gov/api/v1/documents.rss?conditions%5Bagencies%5D%5B%5D={slug}`.
3. When `courts` is true for a chosen topic and a place is in `US`: for each place with
   coordinates: kind `records`, name `Court opinions mentioning {place}`, why `court opinions`, url
   `https://www.courtlistener.com/feed/search/?type=o&q={E("\"" + place + "\"")}`.
4. When any place is in `GB`: for each chosen topic with non-empty `govuk`: kind `records`, name
   `GOV.UK: {topic label}`, why `government announcements`, url
   `https://www.gov.uk/search/news-and-communications.atom?keywords={E(govuk)}`.

Distinct by URL.

### 3.6 Plans for a name: `Sources.NamePlans(name, cik, secContact) → [Plan]`

`q` = `"{name}"` when the name has a space and no `"`, else the name.
1. kind `search`, name `News mentioning {name}`, why `worldwide news search`, url as in 3.5 step 1
   with this `q`.
2. kind `records`, name `Federal Register mentions of {name}`, why `federal rules and notices`, url
   `https://www.federalregister.gov/api/v1/documents.rss?conditions%5Bterm%5D={E(q)}`.
3. kind `records`, name `Court opinions mentioning {name}`, why `court opinions`, url
   `https://www.courtlistener.com/feed/search/?type=o&q={E(q)}`.
4. When `cik` is non-empty: kind `records`, name `SEC filings by {name}`, url
   `https://www.sec.gov/cgi-bin/browse-edgar?action=getcompany&CIK={cik}&type=&dateb=&owner=include&count=40&output=atom`,
   why `company filings`; when `secContact` is blank the plan is marked **needs** with why
   `Add an SEC contact in Settings to follow filings`.

---

## 4. Looking things up (network)

All fetches below use the research client (`research.md` §2: address guard, pacing, retries, SEC
contact). A "fetch" reads the response like `Read` (`research.md` 2.8) but keeps the raw text: final
URL, media type and the body decoded as UTF-8. Discovery fetches run at most **6 at a time**. Any
error of one candidate marks that candidate and never stops the others.

### 4.1 Candidates

A **candidate** is one proposed row: url, kind, name, detail (grey text after the name), metric
(right column) with a tone (`good` green, `warn` amber, `bad` red, `plain`), state, checked, why,
meta, and for stories and documents the page to keep.

States: `checking` (shown with a small progress ring), `proposed`, `yours` (already followed;
never checked; gathered into one row), `left` (left out, with the reason as its detail),
`needs` (cannot be added until a setting is made; unchecked, disabled).

### 4.2 Checking a feed: `Sources.CheckFeed(url, others)`

Fetch; `Describe`; then:

Every discovery fetch (feeds, home pages, guesses, a place's site) waits for a slot — at most 6
at once in the whole app — and is given up after 12 seconds, which counts as a network error.
A feed check is given `Sources.Patience(url)` seconds instead: 90 when the host is
`api.gdeltproject.org` (ordinal ignore-case), which answers slowly and one request at a time;
else 12.
- error → state `left`, detail `didn't answer` (network/HTTP error) or `not a feed` (parse error).
- `Count` = 0 → `left`, `no stories in it`.
- `Stale` → `left`, `last story {Ago(Newest)}`.
- `Language` set and not `en` → `left`, `not in English` (checked after the two above).
- else `proposed`; detail `Cadence(PerDay)`; metric `newest {Ago(Newest)}` tone `plain`.

`others` (titles of articles already on the desk from other hosts, at most 500, newest first, and
for first run the titles of earlier proposed picks) feeds `Copies`; when `Share ≥ 0.5` and
`Considered ≥ 5`, metric becomes `{round(Share × 100)}% copies of {Of}`, tone `warn`.

### 4.3 Finding a site's feeds: `Sources.Discover(siteUrl, knownFeed)`

0. When `knownFeed` is given (an atlas outlet's `feed`, 3.1): check it (4.2); when it is proposed it
   is the one result (checked).
1. Fetch `siteUrl`. If it is a feed → that feed.
2. `FeedLinks(html, final URL)`. If empty and the URL path is not `/`: fetch the site root and use
   its `FeedLinks`.
3. Still empty — or the page answered with an HTTP error (many news sites turn programs away
   from their front page but serve their feeds to feed readers): try `Guesses(siteUrl)` in waves
   of 4 at once; the first of a wave, in guess order, whose text is a feed wins and ends the
   search. When the page gave no answer at all (a timeout, or no connection: no HTTP status),
   the guesses are skipped.
4. Check each found link (4.2), at most 6.
5. The **best** feed: among proposed ones, the lowest copy share, then the most items per day, then
   link order. Only the best is checked; the others are proposed unchecked with why `another feed
   on the same site`.
6. No feed at all: when the page did not answer, one `left` candidate `didn't answer`; else, when a
   watch is wanted (the paste was this site), one candidate of kind `watch` for the page (detail
   `no feed, so the page is watched for changes`, checked); else one `left` candidate
   `no feed found`.

Atlas outlets (4.4 Neighbours and Name 2b, 4.5 step 1) pass their `feed` as `knownFeed`.

### 4.4 The add box: `Sources.Resolve(text)`

`Classify(text)`, then by kind. Progress is reported as it goes (`Reading harbordaily.com…`,
`Checking 4 feeds…`, `Asking Wikidata about “Northbrook Water Authority”…`,
`Asking GDELT who covered it…`). Header line shown above the rows (§5.3) in bold.
When the lookup ends, every `proposed` row of kind `feed`, `records`, `search` or `watch` whose URL
`IsYours` becomes `yours`, unchecked, with detail `you already follow this`. The progress text
then reads `checked live just now`.

**Url.** When `IsYours(url)` → one `yours` row. Else fetch it. When that first fetch fails (an
HTTP error, a timeout, an unreadable answer): header `That address didn't answer.` and one `left`
row (name = host, detail = the error's message), and nothing else.
- PDF (media type `application/pdf` or body starts `%PDF`): `research.Open(url)` → one `doc`
  candidate (checked): name = page title, detail `kept as a primary document · {words} words`.
  Header `A document.`
- A feed: `CheckFeed`; header `A feed.`
- HTML: `PageFacts`.
  - `IsArticle`: header `An article.`; a candidate of kind `story` (checked): name = title, detail
    `{site} · {date as yyyy-MM-dd when known} · {words} words`; then `Discover` on the site root,
    all its candidates unchecked unless the site is not followed yet, in which case the best feed is
    checked with why `the site this story is from`.
  - Not an article: header `A site.` when the path is `/`, else `A page.`; `Discover(url)` (best
    checked); then the first 3 `Watch` links not already yours, each as an unchecked `watch` candidate, detail = its text.
  - **Neighbours**: when the host matches an atlas outlet's site host (without `www.`), up to 3
    local picks of `Atlas.Propose([that outlet's place], beat languages)` other than itself, each
    discovered (best feed only, unchecked), why `also covers {place}`.

**Many / Opml**: header `{n} addresses.` / `A feed list with {n} feeds.`; each address is checked
as a feed, or discovered when it is not one; all proposed ones checked.

**Name**:
1. `first` = the text up to its first `,`, trimmed. When `Atlas.FindPlaces(first)` has an entry
   whose name equals `first` (ignore case): header
   `A place.` and one `place` row: `Build a wire for {place}` (opens 5.4 with that place added).
2. Wikidata: `wbsearchentities` (`language=en&uselang=en&limit=3`), first hit; `wbgetentities`
   (`props=labels|descriptions|claims&languages=en`) for it. Read: description, `P856` official
   website (first), `P625` coordinates, `P5531` CIK, `P31` ids.
   When Wikidata or (in step b) GDELT fails or times out, that step is skipped and the lookup goes on.
   - A place (has `P625` and description matches
     `\b(city|town|village|county|state|province|municipality|country|region|borough|district|capital|parish|township)\b`):
     header `A place.`; the `place` row (when step 1 gave none: the Wikidata label and coordinates,
     with the country of the nearest atlas place within 25 km, else no country); then its official
     website as in 4.5 step 3: its best feed as a checked `records` row `{label}: {title}`, and its
     `WatchLinks` (default words, at most 4) as checked `watch` rows `{label}: {link text}`, all with
     why `{label}'s own site` and `meta.place` = the label.
   - Anything else: header `{label}: {description}.` (or `{label}.`).
     a. Official website → `Discover` (best checked, why `its own site`) and its `WatchLinks`
        (unchecked).
     b. **Who covers it** — GDELT:
        `https://api.gdeltproject.org/api/v2/doc/doc?mode=artlist&format=json&maxrecords=250&sort=datedesc&timespan=3m&query={E(q)}`
        (`q` as 3.6). Count articles per `domain`, only those whose `language` is `English`
        (or empty); keep domains with ≥ 2 articles not followed (`FollowsHost`), most
        first (ties: first seen), at most 8. `Discover` each domain's root (`https://{domain}/`,
        known feed from `Atlas.ByHost`), best feed only, added as soon as it is checked, named
        after the atlas outlet when the feed has no title; why `covered it {n} times`, metric
        `covered it {n} times` tone `good` (unless the copy warning holds the metric); checked
        when it is among the 3 domains that covered it most and n ≥ 3.
     c. `NamePlans(label, cik, sec-contact)`, each checked as a feed; proposed ones are checked,
        empty ones are proposed unchecked with detail `nothing yet; would watch for new ones`.
     d. One `yours` row: `Investigators already check {list}`, where list depends on `P31`:
        a human (`Q5`) → `campaign donations, LittleSis, Wikidata`; with a CIK or described as a
        company → `company registries, SEC filings, offshore leaks`; otherwise → `federal spending,
        federal rules, court opinions`.
3. No Wikidata hit: header `A topic.`; steps 2b and 2c with the text as the name.

**Following**: `Follow with {n} source(s)` adds every checked candidate in order: kinds `feed`,
`records`, `search`, `watch` → `AddSource`; `doc` → `desk.Keep(page)` then `AddSource(url, "doc", …)`
with `enabled` 0; `story` → `AddArticle(title, url, body, date or now)`; `place` rows are not added
(they open the proposal). Then the new sources are refreshed (4.6) and the report is
`Following {n} new sources.` (or `Following 1 new source.`), plus ` Added the story.` when a story
was added.

### 4.5 The first-run proposal: `Sources.Propose(beat)`

Every pick and plan is added at once as a `checking` row (name and, for picks, the scope detail
below) and filled in when its check ends, so the list grows and settles in front of the editor.
Progress: `Checking {n} sources…`, then `Checking sources… {i} of {n}`. A row already checked for an
earlier answer (same outlet site or plan URL) is reused as it is.

1. Picks = `Atlas.Propose(places, languages)`. A pick whose site host is followed (`FollowsHost`) is
   `yours` (`you already follow it`). Else `Discover(outlet.site)`, keeping only the best feed:
   name = the outlet's name, detail = `{scope word} · {place or country}`
   (`scope word` ∈ `local`, `regional`, `national`, `wire`) plus its cadence when proposed, meta
   from the outlet (scope, place, country, language, owner, site, atlas id). No feed → `left`,
   `no feed found` (or `didn't answer`).
2. `Plans(places, topics)`: each checked as in 4.4 Name 2c; a plan URL already followed is `yours`.
3. **The places' own sites**: for each place with coordinates, Wikidata `wbsearchentities` for the
   place name (`limit=5`); the first hit whose `P625` is within 30 km and has `P856`:
   - `Discover(P856)`; its best feed, when found and not followed, becomes a checked `records` row
     named `{place}: {feed title}` (or `{place}: news and notices` when the title is blank, the
     host, or has the word `rss`, `feed` or `atom`, ignore case), scope `records`, why `{place}'s own site`;
   - `WatchLinks(home page, words of the beat)`, at most 4: checked `watch` rows named
     `{place}: {link text}`, detail `watched for changes · {place}'s own site`.
   Progress `Looking for {place}'s own site…`.
4. **Copies among picks**, once every pick is checked: in pick order, a proposed pick whose titles
   are ≥ 80% copies (`Considered ≥ 5`) of an earlier kept pick's titles is moved to `left` with
   detail `{pct}% copies of {that pick's name}`.

The list's header shows `Proposed: {n} sources` (checked count) and the mix of the checked rows
(2.10 parts), live as checks finish.

### 4.6 After following: refresh and history

`Sources.Backfill(ids)`:
1. Refresh only those sources (4.7).
2. For each new source of kind `feed`, `records` or `search`, in order: the Wayback index
   `https://web.archive.org/cdx/search/cdx?url={E(url)}&output=json&from={yyyyMMdd of now − 30 days}&filter=statuscode:200&collapse=digest&limit=6`;
   for each listed capture timestamp, fetch `https://web.archive.org/web/{timestamp}id_/{url}`,
   `Wire.Parse` it and `AddArticle` the items dated within the last 30 days. Progress
   `History for {name} ({i} of {n})`. Each source is a piece named `History: {name}`
   (`ui.md` 4.5.3) with note `{n} older stories`. HTTP, timeout, I/O, invalid-data, JSON and
   XML errors fail only that piece; any other error ends the job.
3. Report `{n} stories from the last 30 days.`

### 4.7 Refresh by kind (extends `research.md` 1.3)

The loop is unchanged except:
- `doc` rows are skipped.
- `records` and `search`: GET with the research client, parse and add as for `feed`.
- `watch`: `research.Open(url)` → body. If `seen` is empty: `WatchSeen(id, body)`, status
  `Watching since {time}`. Else `lines = Changed(seen, body)`; when body differs from seen:
  `WatchSeen(id, body)`; when `lines` is non-empty add the article title
  `{SourceName}: {Short(lines[0], 90)}`, URL = the page URL plus `rsn-change={yyyyMMddHHmm UTC}` as
  an extra query parameter (`?` or `&`), body = lines joined by `\n` cut to 18000, date now; status
  `{time} · changed`; with no new lines status `{time} · nothing new`.
- Success counting and the final error are unchanged.

---

## 5. The Sources tab (screens)

### 5.1 When the first-run proposal shows

On the Sources tab when `sources-setup` ≠ `done`, and whenever **Your beat**, Fill a gap or a
`place` row opens it. **Your beat** is a link to the left of Fill a gap in the add card (Row(16) of
the two; tooltip `The topics and places you cover, and sources proposed for them`): it opens the
card with no focus, so the beat is always one click away. **Not now** sets `sources-setup` = `done` and closes it; **Start** does too.

### 5.2 Layout

```
SOURCE WIRE                                                    [Settings] [⟳ Refresh wire]
31 sources you follow · 18 research sources built in
 Stories    Sources
+-- Add card ------------------------------------------------------------------------------+
| [Paste a site, feed, article, PDF or a name                     ] [📄] [Look it up]       |
| ███████▒▒▒▒▓▓░░░░  9 local · 6 regional · … · 12 watches and documents  Your beat  Fill a gap |
| (results panel, 5.3, when a lookup is open)                                               |
+------------------------------------------------------------------------------------------+
(first-run card, 5.4, when it shows)
Your sources · 31                                                   paused ones are dimmed
[tile][tile][tile][tile][tile]...
Research sources · 18, built in, no account
[chip][chip]...
```

### 5.3 Results panel (the add box)

Under the box inside the same card. Top line: header (bold) and, right-aligned, the progress text
with a progress ring while working (`checked live just now` when done). Then the rows (5.5).
Bottom: help text at left (`Track records start from the first refresh.` — or for many rows,
`{n} found, {m} left out.`), and at right **Close** and **Follow with {n} sources** (primary,
disabled at 0). Enter in the box looks it up; Escape closes the panel. Choose a file (📄) opens a
picker for `.opml`, `.xml`, `.pdf`; an OPML file is looked up as its text; a PDF is kept like a
pasted PDF address with a `file:` URI through the existing import path.

### 5.4 First-run card

Two columns, 380 and the rest:
The beat starts from the saved settings (1.4); with none saved, topics `local-government` and
`contracts`, and the operating system's country. The beat's languages are always `["en"]`.
- **What do you cover?** — Topics: chips of `AllTopics()` (toggle); an own topic's chip is followed
  by an IconButton U+E711 `Remove the topic {label}` → `RemoveOwnTopic`, redraw, propose again.
  Under them a text box `Add your own topic` (at most 40 characters; Enter adds) with an IconButton
  U+E710 `Add this topic` → `AddOwnTopic(text)`: the topic is chosen, the card redrawn and the
  proposal run again; when it makes none and the label is not empty, the informational toast **That
  topic is already there** / `Pick it from the list above.` Then, when `SuggestedTopics()` is not
  empty or the chosen model's file exists, Label 11 muted `Suggested by your cases` and a Flow(8)
  of Acts (U+E710, the label; accessible name `Add the suggested topic {label}`; tooltip
  `TopicReason(key)` when it is not empty), each adding it the same way; and last in the Flow, when
  the chosen model's file exists, the link **Suggest topics** (tooltip `The model reads your case
  titles and the wire's headlines and suggests topics to follow`) → 3.3b. Places: chips of chosen places
  (× removes) and a search box (`Add a town, region or country`) that suggests `FindPlaces`; when
  no place is chosen yet the operating system's country (`Atlas.Home`) is chosen. There is no
  language choice. Or start from something you have: a box like the add box, whose
  results join this list.
- **Proposed: {n} sources** — the mix bar and legend, then rows grouped by kind headers
  (`Outlets`, `Records and searches`, `Pages to watch`, `Left out`), then the help text
  `Each one was checked live: it answers, it published this month, and it isn't a copy of another pick.`
  and **Start with these {n}** (primary) and **Not now**.

Changing an answer re-runs the proposal after 600 ms without changes (debounced); rows already
checked are reused by URL. **Start**: saves the beat settings (1.4), follows every checked row (as
4.4), sets `sources-setup` = `done`, closes the card and runs Backfill (4.6) as a job.

### 5.5 A row

`[checkbox] {name} · {detail}            {metric}   [Kind tag]` — checkbox hidden for `yours`,
`left` and `needs` rows; `left` rows muted; a `checking` row shows a progress ring in place of the
metric.

### 5.6 A tile

Fixed width 236. Status dot (green: status `Ready`, `Watching…` or contains `new`/`changed`/
`nothing new`; red: anything else; grey: paused), `SourceName` (1 line), status line (12, muted;
red when failed), detail line `{scope word} · {place}` from meta (empty parts dropped)
and the kind tag at the right. Clicking opens a menu: **Pause** / **Resume**, **Open site**
(`meta.site`, else the URL), **Remove** (the existing confirmation).

---

## 6. Strings

All text above in `code font` is verbatim. Kind tags: `Feed`, `Records`, `Search`, `Watch`, `Doc`,
`Story`, `Place`.

Language names (`Sources.Language(code)`): `en` English; any other code is shown as itself. The
wire is English-only for now: no other language is offered, proposed or translated.

`Sources.Cadence`, `Sources.Join(parts)` (non-empty parts joined by ` · `), `Sources.Short(s, n)`
(`s` when at most `n` long, else its first `n` characters with trailing whitespace removed, plus
`…`) and `Sources.Ago(then, now)` (`just now` under a minute, `{m}m ago` under an hour, `{h}h ago`
under a day, `{d}d ago` under 30 days, else `d MMM yyyy` invariant) are used in rows.

`Sources.Plainly(title, url)`: null when the title is blank after trimming, equals the URL's host
(ordinal ignore-case), or matches `(rss|feed|atom)` ignoring case; else the trimmed title. Used
for a public body's feed name (4.4, 4.5 step 3), falling back to `news and notices`.

## 7. Checks

See `checks.md` §59 (offline): Classify, FeedLinks, Guesses, PageFacts and WatchLinks, Describe and
Cadence, Copies, Changed, Opml, Mix and Thin, Atlas load and Propose, Plans and NamePlans, the new
columns and `AddSource`/`IsYours`/`FollowsHost`.
