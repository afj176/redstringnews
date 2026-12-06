# Know your desk

There is no tour and no score. A new newsroom opens on a finished, fictional case; the app says the
one next step of setting up; a tip appears once, when it is useful; and a page lists what the app can
do, ticked the first time the editor does each thing. Nothing done in the sample is kept.

Data: `shared/guide/guide.json` (`groups`, `items`, `tips`). Engine: `Guide` and `Desk`
(`windows/Newsroom/Guide.cs`). Checks: `checks.md` 3j.

## 1. The first start

`Desk.Welcome() → bool`: false when the setting `welcomed` is not empty. Else `welcomed` is set to
`yes`, and the result is whether the desk has no case and no article. So it is true once, for a
newsroom with no work, and a newsroom that had work before this feature is never given the sample.

At start, before the first draw: when `Welcome()`, `Sample.Load(desk)` and the app opens on that case
in Case files (its Board tab); no toast. Then `CatchUp()` (2.2). A database or file error here is
ignored: the app opens on the Desk.

## 2. What was done

### 2.1 The list

`Guide.Groups` (`id`, `name`, `done`), `Guide.Items` (`id`, `group`, `go`, `title`, `how`) and
`Guide.Tips` (`id`, `title`, `text`) are `guide.json`'s, in file order. `go` is one of `models`,
`beat`, `wire`, `sources`, `memory`, `collections`, `safekeeping`, `packs`, `cases`.

- `Desk.Done()`: the setting `guide-done` split on `,`, empty parts dropped, ids the guide does not
  have dropped, each once, in order.
- `Desk.Did(id) → bool`: false for an id the guide does not have or one already in `Done()`; else it
  is added last, `guide-done` saved as the ids joined by `,`, and true.
- `Desk.Proficiency()`: for each group in order, its items in order with whether each is in
  `Done()`; a group's `Count` is how many are, and it is `Complete` when all are.
- `Desk.NextStep()`: the first item of the first group (`setup`) not in `Done()`, or none.
- `Desk.Kept()`: the counts of rows in `articles`, `passages`, `facts`, `actors`.

### 2.2 Catching up

`Desk.CatchUp() → int`: ticks what the newsroom has plainly done, so an editor who was here before
the list does not start at nothing. In this order, `Did(id)` for each that holds; the result is how
many were newly ticked:

| id | holds when |
|---|---|
| `model` | the file of the setting `model` exists |
| `beat` | the setting `sources-setup` is `done` |
| `refresh` | an article exists whose URL is not the sample's (`LIKE '%.northbrook.example/%'`) |
| `investigate` | a case exists whose model is not `Fictional sample` |
| `judge` | a link exists whose status is not `new` |
| `learn` | a learned pattern exists |
| `enforcement` | `FollowsEnforcement()` |
| `topic` | `OwnTopics()` is not empty |
| `pack-import` | the `packs` table has a row |
| `backup` | the setting `last-backup` is not empty |
| `publish` | a case exists with status `Published` whose model is not `Fictional sample` |

It runs at start (1) and whenever the Know your desk page is drawn.

### 2.3 Where each is ticked

The app calls `Did(id)` when the editor does the thing, and draws the rail again when it was new:

| id | when |
|---|---|
| `model` | a model is chosen on the Models page |
| `beat` | the beat card's proposal is followed or the card is finished (`sources-setup` becomes `done`) |
| `refresh` | a wire refresh by hand has finished |
| `investigate` | an investigation has put its draft up for review |
| `source` | `Sources.Follow` followed at least one new source |
| `files` | Bring in files has brought files in |
| `search` | memory was searched with a query that is not empty |
| `board` | a board's layout was saved with at least one card moved |
| `fullscreen` | the board went full screen |
| `connections` | Find connections (or Look again) has finished |
| `judge` | a lead was marked Worth pursuing (or unmarked), or dismissed |
| `whynot` | Why not connected was asked of two names |
| `sceptic` | Ask the sceptic has finished |
| `learn` | marking a lead Worth pursuing stored a learned pattern |
| `enforcement` | Follow enforcement news |
| `topic` | an own or suggested topic was added |
| `export` | an export from Collections was written |
| `pack-import` | a pack was imported |
| `pack-export` | a pack was written (named patterns or harvested schemes) |
| `backup` | a backup was made |
| `publish` | a case that is not the sample was published |

### 2.4 The next step

While `NextStep()` is an item, a card says it: Label amber `Next step`, Text 16 the item's `title`,
Text 13 muted its `how`, and a primary Act with the title → **Show** (2.5). The card is on the Desk
page, under the banner, and first on the Know your desk page. The same Act is on the sample's banner
(4). So the first thing a new editor is pointed to is **Choose a model**.

Needing a model is a step, not an error: when an action fails with `Choose a model on the Models
page first.`, in place of the error toast: informational toast **Choose a model first** /
`Investigations, connections and the sceptic run on a model on this computer. Models lists the ones
that fit it.` with the primary Act **Open Models** → the Models page.

### 2.5 Show

`Show(item)` goes to where the thing is done, by `go`: `models` → Models; `wire` → Source wire,
Stories; `sources` → Source wire, Sources; `beat` → Source wire, Sources, with the beat card open
(`sources.md` 5.1); `memory`, `collections`, `safekeeping`, `packs` → Memory on that tab (`memory`
is Search); `cases` → Case files.

### 2.6 The page and the rail

- Rail: after the sections, a tile: glyph U+E82D, Text `Know your desk`, under it Label `{done} of
  {total} done` (hidden like the other labels when the rail is compact; then the tooltip `Know your
  desk · {done}/{total}`); accessible name `Know your desk, {done} of {total} done`; chosen like a
  section. → the Know your desk page.
- Page: title `Know your desk`, subtitle `{done} of {total} done. This is not a test: it is what the
  desk can do, ticked the first time you do each thing.` Then the next-step card (2.4) when there is
  one; then for each group: section title the group's `name` with Label `{count} of {n}` (green
  when complete); when complete, Text 13 green the group's `done`; then a card per item: a glyph
  (U+E73E green when done, U+EA3A muted when not), Text 14.5 the `title`, Text 13 muted the `how`,
  and at the right Label green `Done`, or an Act **Show me** (accessible name `Show me: {title}`) →
  Show. Last, a switch `Show a tip the first time something becomes useful`, on when `Tips()`.

## 3. Tips

`Desk.Tips()`: the setting `guide-tips` is not `off`. `Desk.SetTips(on)`: `guide-tips` empty, or
`off`. `Desk.TakeTip(id)`: none when tips are off, when the guide has no such tip, or when the id is
in the setting `guide-seen` (ids joined by `,`); else the id is added to `guide-seen` and the tip is
returned. So a tip is shown at most once.

A tip is an informational toast of its `title` and `text` with the Act **No more tips** →
`SetTips(false)` and the toast closes. Moments:

| tip | when |
|---|---|
| `board` | the first time a board's layout was saved with a card moved |
| `sample-judged` | a lead of the sample was marked Worth pursuing |
| `suggested` | after a wire refresh by hand, when `SuggestedTopics()` is not empty |
| `refreshed` | after a wire refresh by hand, else, when not `FollowsEnforcement()` |
| `packs` | the Packs tab of Memory is drawn |

## 4. The sample keeps nothing

`Desk.IsSample(case)`: the case's model is `Fictional sample`.

- `Desk.Learn(link)` and `Desk.NamePattern(link, name)` give `""` and store nothing for a link of the
  sample. So judging its leads teaches the app nothing.
- `TopicMaterial()` leaves out the sample's case and the articles whose URL contains
  `.northbrook.example/`; the industries behind `SuggestedTopics()` leave out facts from those
  articles (`sources.md` 3.3a, 3.3b).
- `RemoveSample` (`data.md` 5.4) removes everything the sample brought and everything done in it:
  learned and named patterns of its links, its links, follow-ups, hypotheses and ideas, its facts,
  the parties those facts named that no other fact names (with their aliases), and its articles'
  passages, read marks, mentions, misspellings, source details, snapshots and vectors.
- On the sample's case page, above the case: a banner, Label amber `Fictional sample`, Text 13.5
  `Northbrook is made up, for looking around. Nothing you do in it is kept, and it teaches the app
  nothing.`, and at the right the next step's Act (2.4) when there is one, then Act **Remove sample**
  (the confirmation of `ui.md` 6.x, as on the Desk).

What the editor did while looking around still counts in the list (2.3): it is what they know.
