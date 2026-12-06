# Track records, alerts, research tiles and sources that find sources

This is the second half of the Source wire design (screens 1, 2, 3 and 6, ideas I and L): every
source keeps score, the wire notices when one changes, the 18 research sources show how they are
doing, and the newsroom keeps finding sources through the ones it has. `sources.md` is the first
half; its conventions hold here (`E(s)`, `Short`, `Join`, `Ago`, `Language`, `"O"` dates,
`Index.Terms`). The Windows engine is `windows/Newsroom/Scores.cs`; the Sources and Stories tabs
are `windows/RedString/SourcesTab.cs` and `windows/RedString/Pages.cs`.

Everything here runs on this computer from what the desk already holds. Nothing is sent anywhere
to score a source.

## 1. Data

### 1.1 Articles remember their feed (extends `data.md`)

`articles` gains three columns, added on open when missing (as for `feeds` in `sources.md` 1.1):

| column | type | meaning |
|---|---|---|
| `feed` | `INTEGER DEFAULT 0` | the `feeds.id` whose refresh or backfill stored the row; 0 = unknown (older rows, research, imports) |
| `seen` | `TEXT DEFAULT ''` | UTC `"O"` when the row was first stored by a refresh or backfill; `''` otherwise |
| `links` | `TEXT DEFAULT ''` | outbound links of a wire item (1.2), joined by `\n` |

`Article` gains init properties `Feed` (long), `Seen` (string), `Links` (string). `Articles()`
reads them. `AddArticle(title, url, body, date, feed = 0, links = "")` stores them on insert —
`seen` = now only when `feed` ≠ 0, else `''` — and changes nothing on an existing URL.
`Wire.Refresh` (watched pages included) and `Sources.Backfill` pass the feed id and the item's
links.

### 1.2 Links in a wire item: `Wire.Links(html, itemUrl) → [string]`

`Wire.Parse` reads, before `Plain`, the first non-blank of the item's `encoded`, `content`,
`description`, `summary` (as for the body). In that HTML, every `<a ... href="...">` (double or
single quotes, case-insensitive), resolved against `itemUrl`, HTML-decoded; kept when the scheme is
`http` or `https` and the host without a leading `www.` differs from the item URL's host without
`www.` (ordinal ignore-case); fragment removed; distinct (ordinal); at most 20, in order. `Article`
from `Parse` carries them as `Links` joined by `\n`.

### 1.3 Feed health (extends `sources.md` 1.1)

`feeds` gains, added on open:

| column | type | meaning |
|---|---|---|
| `fails` | `INTEGER DEFAULT 0` | failed refreshes in a row |
| `since` | `TEXT DEFAULT ''` | UTC `"O"` of the first failure of the current run of failures |
| `ok` | `TEXT DEFAULT ''` | UTC `"O"` of the last successful refresh |
| `moved` | `TEXT DEFAULT ''` | a feed address that replaces this one (1.4), `''` when none |

`Feed` gains init properties `Fails`, `Since`, `Ok`, `Moved`. Desk:

- `FeedOk(id)`: `fails = 0`, `since = ''`, `ok = now`.
- `FeedFailed(id) → int`: `fails = fails + 1`, `since = since` when not `''` else now; returns the new count.
- `FeedMoved(id, url)`: sets `moved`.
- `MoveFeed(id, url)`: `url = WebUrl(url).AbsoluteUri`, `moved = ''`, `fails = 0`, `since = ''`, `status = 'Ready'`. When another row already has that URL, the row `id` is removed instead.

`Wire.Refresh` calls `FeedOk` after a success and `FeedFailed` after a failure (statuses as before).

### 1.4 A feed that moved

After a refresh, for every **enabled** `feed`-kind row with `fails >= 3` and `moved = ''` (when
the refresh was given a set of feeds, only those):
`Sources.Discover(site, others, false, _, ct)` where `site` = `meta.site` when present, else the
feed URL's scheme and authority plus `/`. The first candidate with state `proposed` whose URL
differs (ordinal ignore-case, trailing `/` removed) from the feed's own → `FeedMoved(id, url)`.
At most 3 such searches per refresh, in feed id order. Errors are ignored.

### 1.5 Research calls (extends `research.md`)

New table:

```sql
CREATE TABLE IF NOT EXISTS calls (
  id INTEGER PRIMARY KEY,
  tool TEXT NOT NULL,
  at TEXT NOT NULL,       -- UTC "O"
  ok INTEGER NOT NULL,    -- 1 answered, 0 failed
  note TEXT DEFAULT '',   -- '' | 'limit' | 'check' | 'down'
  run INTEGER DEFAULT 0   -- runs.id
);
```

`Desk.Call(tool, ok, note, run)` inserts one; `Desk.Calls(sinceUtc)` returns them, oldest first.
The investigator records every tool call — the first web search before the step loop and every
call in it (`Do`): `ok` = 1 unless the call threw;
for a throw, `note` = `Scores.Note(message)`:

- `limit` when the message contains `asked us to slow down` or `answered 429` (ordinal ignore-case);
- `check` when it contains `human check`;
- else `down`.

Calls older than 400 days are deleted on open.

`runs` gains `case_id INTEGER DEFAULT 0` (added on open). When an investigation saves a case, its
run's `case_id` is set (`Desk.RunCase(run, caseId)`).

### 1.6 Scores cache

The scores (§2) are computed by `Scores.Build(desk, now)` and kept in memory by the app; they are
rebuilt after each refresh and when the Sources or Stories tab opens and the cache is older than
10 minutes. Nothing about scores is stored except the dismissed alerts (§3.3) and the cited
sources (§5).

## 2. Track records: `Scores.Records(feeds, articles, now) → [Record]`

Input: the feeds, and the articles whose `feed` is not 0 and whose date parses (`Index` dates: UTC,
invariant, assume universal). Only articles dated at or after `now − 400 days` count (no upper
bound). Every "within the last N days" in this file means at or after `now − N days`.
Titles are reduced to `Index.Terms`; a title with fewer than 3 terms is never a copy and never
copied.

**Copy.** An article A is a *copy* when some article B from a *different* feed, dated at or before
A (ties: lower `id` first), has title Jaccard ≥ 0.6 with A (shared / union of term sets), and B
itself is not a copy. A's *source* is the earliest such B (date, then id). Computed in date order
(then id), using an inverted index of terms so the cost stays near linear.

**Story.** Articles grouped into *stories*: each non-copy article starts a story; a copy joins its
source's story. A story's *first* is its starting article; its *publishers* are the distinct feeds
in it; it is *confirmed* when, within 14 days after the first's date, it has at least 3 distinct
feeds, or any article from a feed of kind `records`.

A `Record` per feed, over the feed's articles in the window:

| field | value |
|---|---|
| `Feed` | the feed id |
| `Stories` | its articles in the last 400 days |
| `Today` | its articles whose `seen` is within the last 24 hours |
| `Own` | share of its articles that are not copies (0 when `Stories` = 0) |
| `Months` | 12 numbers, oldest first: for each of the last 12 calendar months (UTC, the current month last), the `Own` share of its articles dated in that month, or −1 when it has none |
| `First` | stories it started that reached at least 2 publishers |
| `Held` | of those, the confirmed ones |
| `CopiedFrom` | the feed most often the source of its copies in the last 30 days (ties: lower id), 0 when none |
| `Recent` | its share of non-copies in the last 21 days, and the count there |
| `Before` | its share of non-copies in the 90 days before those 21, and the count there |
| `Month` | its share of non-copies in the last 30 days, and the count there |

Records come back in feed id order. A record's **rank** (used to sort tiles and proposals):
`Held / First` when `First >= 3`, else `Own × 0.8` when `Stories >= 10`, else −1; higher first;
ties by name (ordinal ignore-case).

`Scores.Bucket(share)` for a month cell: `share < 0` → `empty`; `< 0.15` → `none`; `< 0.4` → `little`; `< 0.65` → `some`; `< 0.85` →
`most`; else `nearly all`.

## 3. Alerts: `Scores.Alerts(feeds, records, articles, now, offset, dismissed) → [Alert]`

`offset` is the local time's offset from UTC at `now` (the checks pass zero); `dismissed` is the
set of dismissed keys (3.2). **`Scores.When(utc, now, offset)`**: the local time `utc + offset`
as `HH:mm` when its date equals the date of `now + offset`, else `d MMM HH:mm` (invariant).

`Alert(Kind, Key, Feed, Title, Detail, Action)`; `Key` identifies it for dismissing. Only enabled
feeds raise alerts. In this order, each feed at most once over all kinds (the first kind wins):

1. **`changed`** — `Changed hands`: a `feed`-kind record with `Before.count >= 10`,
   `Recent.count >= 10`, `Before.share >= 0.3` and `Recent.share <= Before.share / 2`.
   Title `{name} now reads like {copied from name}` (when `CopiedFrom` ≠ 0) else
   `{name} now mostly repeats other sources`. Detail `Own reporting fell from {round(Before×100)}%
   to {round(Recent×100)}% in three weeks.` Action `Pause it`. Key `changed:{id}:{yyyy-MM}` of now.
2. **`failing`** — `Not answering`: `fails >= 3`. Title `{name}, since {When(since)}`.
   When `moved` ≠ '': detail `Moved to {where}` (`where` = the moved URL's path and query when its
   host equals the feed's, else the whole moved URL), action `Follow the move`. Else detail = the
   status, action `Pause it`. Key `failing:{id}:{since}`.
3. **`quiet`** — `Went quiet`: from `Scores.Quiet(articles, now)` (3.1), the first result. Title
   `Nobody has mentioned “{term}” in {days} days`; detail `{n} sources covered it most weeks
   before.`; action `Open as a lead`. Key `quiet:{term}:{yyyy-MM-dd of last mention}`. Feed 0.
4. **`copies`** — `Adds nothing new`: a `feed`-kind record with `Month.count >= 20` and
   `Month.share <= 0.1`. Title `{name} adds nothing new`; detail
   `{round((1 − Month.share)×100)}% copies of {copied from name}` (or `… copies` alone when
   `CopiedFrom` = 0). Action
   `Pause it`. Key `copies:{id}:{yyyy-MM}`.
5. **`right`** — `Proved right`: records of feeds not already alerted with `First >= 5` and
   `Held / First >= 0.8`; only the one with the most `Held` (ties: lower id). Title `{name}: {Held} of {First} scoops held up`; detail
   `When it reports something first, others and the record agree {round(pct)}% of the time.`;
   action `See them`. Key `right:{id}:{yyyy-MM}`.

`{name}` is `Desk.SourceName(feed)`. Alerts whose key is in the dismissed set are left out.
**To look at** = alerts other than `right`.

### 3.1 Went quiet: `Scores.Quiet(articles, now) → [(Term, Days, Sources, Last)]`

Over articles with a parseable date in the last 9 weeks + 9 days: for each term of each title
(`Index.Terms`, terms of at least 4 letters, not all digits), the weeks (7-day windows counting
back from `now − 9 days`, 8 of them) in which it appears, and the distinct feeds (non-zero) or,
for `feed = 0`, distinct domains that used it in those weeks. A term **went quiet** when it
appears in at least 6 of the 8 weeks, from at least 3 distinct sources, and in no article in the
last 9 days. `Days` = whole days since its last mention, `Sources` = that source count, `Last` =
the last mention's date. Sorted by `Sources` descending, then weeks descending, then term
(ordinal). At most 5.

### 3.2 Showing alerts

The Sources tab shows the first two alerts as cards to the right of the add box (screen 3); the
Stories tab's side column lists the first three under **Noticed about your sources** with
**Open Sources**. The Sources tab label reads `Sources · {n} to look at` when n > 0.

Actions: `Pause it` → `FeedEnabled(id, false)`; `Follow the move` → `MoveFeed(id, moved)` then a
refresh of that feed only; `Open as a lead` → opens the Stories tab searching the term; `See them`
→ the feed's history (§4.3). Every card has a dismiss (×): the key joins setting
`dismissed-alerts` (keys joined by `\n`, the last 200 kept).

## 4. Tiles

### 4.1 One tile for every source (screen 3)

Each followed source is one tile, 236 wide (as now), in this shape: status dot · name; line 1 what
it did lately; line 2 its track record or where it was used; the kind tag. Order: failing tiles
(`fails >= 3`, enabled) first, then the other enabled ones, then paused ones; within each, by rank
(§2) descending, then name (ordinal ignore-case). The first 9 show; then a dashed tile `+ {n} more`
that shows all.

- Dot: red when `fails >= 3`; amber when it raises a `changed` or `copies` alert or
  `1 <= fails < 3`; grey when paused; else green.
- Line 1, the first that applies: `doc` → `Kept as a document`; paused → `Paused`; `moved` ≠ '' →
  `Moved to {where}` (red, `where` as in §3) with `Follow the move` as line 2; failing → the status
  (red); a `changed` or `copies` alert → `Own reporting {round(Before×100)}% → {round(Recent×100)}%`
  (amber); watch → its status; else `{Today} new` plus ` · first on {First} stories` when
  `First > 0`.
- Line 2: `First >= 3` → `Held up {Held} of {First}` (green when ≥ 80%); else `Stories >= 10` →
  `{round(Own×100)}% own reporting`; else `Track record starts with its first stories`.
- Click: the history (4.3). Right-click (secondary click, long press): the menu History,
  Pause/Resume, Open site, Remove.

### 4.2 Research tiles (idea I): `Scores.Research(calls, runCases, now, offset) → [ResearchTile]`

`runCases` maps a run id to its `case_id`. `ResearchTile(Name, Dot, Line1, Line2)`, `Dot` one of
`red`, `amber`, `green`.

The 18 research sources map to investigator tools:

| name | tools |
|---|---|
| Web search | `web` |
| Worldwide news | `news` |
| Federal spending | `spending` |
| Campaign donations | `donations` |
| Lobbying | `lobbying` |
| Company registries | `companies` |
| SEC filings | `filings` |
| Offshore leaks | `offshore` |
| Sanctions lists | `sanctions` |
| Nonprofit filings | `nonprofits` |
| Court opinions | `courts` |
| Federal rules | `rules` |
| DocumentCloud | `documents` |
| Internet Archive | `archive`, `history` (pages) |
| Historic newspapers | `history` |
| Research papers | `papers` |
| LittleSis | `ties` |
| Wikidata | `wiki`, `profile` |

(`history` counts for both.) For each, over its calls:

- `Week` = answered calls in the last 7 days.
- `Down` = when its last 3 calls all failed with note `down`: the time of the first of them.
- `Limited` = failed calls with note `limit` or `check` in the last 7 days.
- `Case` = the highest `case_id` of a run with an answered call of it (0 when none).

Tile: dot red when `Down`, amber when `Limited > 0`, else green. Line 1: `Down` →
`Not answering since {When(Down)}` (red); `Limited > 0` → `Web search`: `Asked for a human check
{n} time(s)`, others `Shared limit hit {n} time(s)` (amber); else `{Week} answer this week` / `{Week} answers this week`
(`No questions this week` at 0). Counts read `{n} time` / `{n} times`. Line 2: when `Limited > 0` and the source takes a key —
`Web search` → `Add a Brave key`; `Campaign donations`, `Court opinions`, `Federal rules` (they use
the data.gov key) → `Add a free key` — that link; else `In RSN-{case:000}` when `Case > 0`; else
`Nothing in cases yet`.
Kind tag `Records`. A key link opens Wire settings at the research keys.

Order: red, then amber, then by `Week` descending, then name. The first 5 show; the rest are named
in one line `+ {n} more working normally: {names joined by ", "}` with **Show all**.

### 4.3 A source's history

A dialog titled with the source name: kind, site, added date, status; the 12-month strip (a cell
per month, colour by `Bucket`, `empty` cells outlined) with its legend `Share of its reports with
own reporting: none · little · some · most · nearly all`; the numbers (`Stories`, `First`, `Held`,
own share); for a research source, its calls of the last 30 days, newest first, `{time} · answered`
or `{time} · {note}`; for a feed, its 10 newest stories (title, `Ago`), each opening the story.

## 5. Sources your sources use (screen 6): `Scores.Cited(feeds, articles, now) → [Cited]`

Over articles with `feed` ≠ 0 seen or dated in the last 30 days, their `Links`: for each link host
without `www.` that no given feed follows (the `FollowsHost` rule applied to `feeds`: kind `feed` rows by URL host or `meta.site` host) and that is not a platform (`Scores.Platforms`:
`facebook.com twitter.com x.com instagram.com youtube.com youtu.be tiktok.com linkedin.com
t.co bit.ly google.com apple.com amazon.com wikipedia.org reddit.com pinterest.com
whatsapp.com threads.net bsky.app archive.org` and their subdomains), the distinct citing
feeds and the link count. Kept when at least 3 distinct feeds cite it. Sorted by feeds, then
links, both descending, then host. At most 8. `Cited(Host, Feeds, Links, Url)` where `Url` is the
most frequent link's scheme and authority plus `/`.

Once a local day, after a refresh (setting `cited-day` = local `yyyy-MM-dd`), the app checks the
top 5 with `Discover` (no watch) and keeps those with a proposed feed as candidates
(why `cited {Links} times by {Feeds} of your sources`, checked), saved as setting `cited` (JSON
array of `{url, name, why, site, kind}`). The Sources tab shows them as a group **Your sources
keep citing** with the proposal rows of `sources.md` 5.5 and **Follow {n}** — when the list is
not empty and none of its rows is followed yet. Each row in the setting is
`{"url","name","why","site","kind"}`.

## 6. Cases leave sources behind (screen 6): `Scores.CasePages(caseId, read, isYours) → [Candidate]`

When an investigation saves a case, its read sources (`CaseSources(caseId)`, their articles, in
that order) are looked at: an article whose URL is `http(s)`, whose host is not a platform and
which `isYours(url)` does not match becomes a `watch` candidate (state `proposed`) named
`Short(title.Trim(), 60)` (or the host without `www.` when the title is blank), detail
`watched for changes`, why `RSN-{caseId:000} relied on it`, checked; one per host. At most
3, in source order. When the list is not empty it is saved as setting `case-pages`
(`{"case": id, "rows": [rows as in §5]}`, replacing any earlier one) and shown on the Sources tab
as **RSN-{id} leaned on these pages** with **Watch {n}** and **Not now** (which clears it).

## 7. The Stories tab (screen 2)

- Subtitle: `{n} stories today from {m} sources · checked {Ago(latest ok)}` where n = articles
  whose `seen` is within 24 hours, m = enabled feeds; without any `ok` yet, `{followed} sources
  you follow · not checked yet`.
- The tab label `Sources · {n} to look at` (3.2).
- Each story's source line: the feed's name (`SourceName`) when `feed` ≠ 0, else the domain; then
  `· scoops hold up {Held} of {First}` (green) when its record has `First >= 3`; a `Watch` tag for
  a watch feed's story.
- A side column 340 wide (stacks under the list below 900): **Add a source** (a box that, on
  Enter, switches to Sources and looks the text up), **Noticed about your sources** (3.2), and
  **Your mix** (the mix bar, then `Balanced.` when `Thin` is empty else `Thin on {part}.`).

## 8. Checks

See `checks.md` §60 (offline).
