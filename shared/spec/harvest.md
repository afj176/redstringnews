# Harvest: schemes from the public record

Status: **built** (connections phase 7). This is the exact contract every engine follows for the
scheme harvester. `connections.md` B is the design.

Every scheme that was prosecuted, settled or audited is already written down by the people who
caught it. The **scheme harvester** reads such a record, as it reads any source, and turns the case
into a **scheme template**: its parties made roles, its acts in order, the warning signs, the
records that showed it, how it was caught and what the accused said. Templates of the same shape
merge, and how many real cases share a shape says how common the scheme is. The merged templates
run on every case as patterns, and each one names the cases behind it.

Only the reading is done by the model. Everything from its answer on is exact, so every platform
makes the same templates, the same merged schemes and the same patterns from the same answer.

"Lower case" is `ToLowerInvariant`. Comparisons are ordinal. Lengths are in UTF-16 code units, as
everywhere in these specs.

---

## 1. Files

| Path | What |
|---|---|
| `shared/harvest/sources.json` | `{"note": text, "domains": [host …], "feeds": [{"name", "url"} …]}`: the hosts of the public record (§2) and the feeds of enforcement news (§7.1) |
| `shared/prompts/harvest-system.txt` | the system prompt |
| `shared/prompts/harvest-extract.txt` | the user prompt, with `{{title}}`, `{{date}}` and `{{text}}` |
| `shared/prompts/harvest-schema.json` | the answer's JSON schema (§3.1) |
| `shared/fixtures/harvest/<name>.json` | a record and the model's answer to it, with the template expected (§9) |

---

## 2. The public record

A source is **from the public record** when its host (`Breakers.Domain(url)`, `breakers.md`) is not
empty and is one of `domains`, or ends with `.` and one of them. `justice.gov` and
`www.justice.gov` are; `justice.gov.example` and `notjustice.gov` are not.

The list holds prosecutors, regulators, inspectors general, auditors and sanctions authorities.
Court opinions, typologies and the archives the app already reads (`connections.md` B) are read as
any other source, and are not harvested.

---

## 3. A case's template

### 3.1 The answer

The model answers with one JSON object (the schema is `harvest-schema.json`):

- `Scheme`: `Name`, `Summary`, `Outcome` (one of `charged`, `convicted`, `pleaded`, `settled`,
  `fined`, `debarred`, `audited`, `other`), `Caught` (text), and the lists of texts `Flags`,
  `Records` and `Defences`;
- `Facts`: the scheme's acts, each with the fields of a fact (`research.md`, the facts schema).

### 3.2 Reading it

`Harvest.Read(answer)` gives a template, or none:

1. If the answer is not a JSON object, there is none. `Scheme` is its `Scheme` member when that is
   an object; a text field of it is its value when that is a JSON string, else `""`.
2. **Clean** a text to `n`: every run of whitespace (`\s`) one space, trimmed; if longer than `n`,
   its first `n` units with trailing whitespace trimmed. **Clean** a list to `each` and `most`: each
   member that is a JSON string cleaned to `each` (any other member is `""`); empty ones and ones
   equal, ignoring case (`OrdinalIgnoreCase`), to one kept before are dropped; at most `most` kept.
3. `name` = `Name` cleaned to 80. If it is `""`, there is none. `outcome` = `Outcome` cleaned to
   20, lower case; when it is not one of the outcomes above it is `other`.
4. The facts are `Facts.Parse(answer)` (`research.md`), in order. A **party name** is the name with
   every run of whitespace one space, trimmed, lower case. A fact becomes an **act** unless:
   its modality is `not` or `planned`; its subject kind is not one of `person`, `organization`,
   `place`, `thing`, `event` (a **party kind**); its subject's party name is `""`; its relation,
   mapped by `Ontology.Map(relation, family)`, is `other`; or its object is a party (party kind and
   party name not `""`) with the subject's party name. The act keeps the subject's party name, kind
   and finer kind (`Ontology.Fine(subject type, subject kind)`); the mapped relation; when the
   object is a party, its party name, kind and finer kind, else `""` for all three; and the date
   as `Facts.Day(date)`.
5. If there are no acts, there is none.
6. **Joined to the first act**: start with the first act's subject and object (when not `""`) and
   the first act kept. Repeat until nothing changes: every act not yet kept, from the second on,
   whose subject or (non-empty) object is among the names joined so far, is kept and adds its
   names. The kept acts are taken in their order in the answer. Each act whose (relation, subject,
   object) was seen before is dropped. At most the first 6 stay.
7. **Roles**: walking the acts in order, the subject then the object (when not `""`), each party
   name the first time it appears becomes the next role, numbered from 1, with that act's kind and
   finer kind for it. An act's subject and object become role numbers (`0` for no object).
8. If fewer than 2 acts or fewer than 2 roles remain, there is none.
9. **Order**: for each pair of acts `i < j` (numbered from 1), `a{i} before a{j}` when
   `Connections.Before(date i, date j)` (`connections.md`), else `a{j} before a{i}` when
   `Connections.Before(date j, date i)`, else nothing. Pairs come `i` ascending, then `j`.
10. **Key**: the acts as `relation(p{subject},p{object})` (`p{object}` is empty when there is no
   object) joined by `;`, then `|`, the roles as `p{n}:{kind}` joined by `,`, then `|`, the order
   joined by `,`.

The template is `Name` (`name`), `Summary` (cleaned to 300), `Outcome`, `Caught` (cleaned to 200),
`Flags` (to 120 and 8), `Records` (to 120 and 6), `Defences` (to 120 and 6), `Roles` (each
`Kind`, `Fine`), `Acts` (each `Relation`, `Subject`, `Object`, `Date`), `Order` and `Key`.

Two cases of the same scheme in different words get the same key: who paid whom and in what
order, never the names.

---

## 4. Merging

`Harvest.Library(harvests)` merges the templates kept for sources (§5) into **schemes**:

1. Take the templates in order of their source's id, ascending. Group them by key; groups come in
   the order their first template does.
2. A group's **slug** is its first template's name, lower case, every run of characters other than
   `a`–`z` and `0`–`9` one `-`, trimmed of `-`; when longer than 60, its first 60 trimmed of `-`
   again; `scheme` when empty. Its id is `harvest.<slug>`, or, when an earlier group has it,
   `harvest.<slug>-2`, `-3` … the first free.
3. A scheme has its id, its first template, its **sources** (each source once, in order), its
   **count** (how many sources), the unions of its templates' `Flags` (at most 12), `Records` (12),
   `Defences` (12) and non-empty `Caught` (6) — each in order, dropping a text equal ignoring case to
   one before — and its outcomes, each with how many templates have it, in ordinal order.

---

## 5. Keeping

The `harvests` table (`data.md`) keeps one row per source read: `template` is the template as JSON,
or `""` when the source gave none (so it is not read again), and `key` its key or `""`.

The JSON is compact, with the default encoder (`json-encoding.md`) and these members in this
order: `Name`, `Summary`, `Outcome`, `Caught`, `Flags`, `Records`, `Defences`, `Roles` (each
`{"Kind","Fine"}`), `Acts` (each `{"Relation","Subject","Object","Date"}`, the role numbers as
integers), `Order`, `Key`.

| Desk | What |
|---|---|
| `AddHarvest(source, template or none)` | keeps the source's row, replacing any it had |
| `Harvested(source)` | whether the source has a row |
| `Harvests()` | `(source, template)` for every row with a template, by source |
| `HarvestLibrary()` | `Harvest.Library(Harvests())` |
| `ExportHarvest(folder, id, name, author, about) → pack` | §8 |

---

## 6. As patterns

`Harvest.Pattern(scheme)` is a pattern (`patterns.md`) of the scheme's first template `t`, with
`cases` = `1 case` when the count is 1, else `<count> cases`:

- `id` and `name`: the scheme's id;
- `title`: `<t.Name> (<cases> on the record): ` then, for each act `i` from 1,
  `{a<i>.subject} {a<i>.phrase} {a<i>.target}`, joined by `; `;
- `why`: `t.Summary` and a space when it is not empty, then `A scheme seen in <cases> on the public
  record. Like every lead, it is a reason to look, not a finding.`;
- `strength`: `1.0 + 0.1 × min(count − 1, 5)`;
- `dated`: whether every act's date has at least 4 characters;
- `match`: for each act `i`, `{"as": "a<i>", "relation": [r], "subject": "p<subject>"}`, with
  `"object": "p<object>"` when it has one; `r` is `under:<relation>` when the relation is a family
  (a relation with no parent, `Ontology`), else the relation;
- `where`: `kind(p<n>) is <kind>` for each role whose kind is one word (`^\w+$`), then the order.

`Harvest.Set(schemes)` is these patterns as one set, as the newsroom's named patterns are
(`Patterns.Named`, `generate.md` §3). `Connections.Find` runs the newsroom's named patterns, then
the packs' (`packs.md` §4), then, when there is at least one scheme, `Harvest.Set(db.HarvestLibrary())`,
then the library.

---

## 7. Reading the record

Before it looks for connections, `Connect` gives the case's sources to `Harvest.Run`. Each source
from the public record (§2) not yet `Harvested` is read once:

- the log line `Reading the scheme in: <title>`;
- the text is the source's body, its first `clamp((context − 2400) × 3, 3000, 24000)` characters
  when longer (`context` the model's context length);
- the model is asked with `harvest-system.txt` and `harvest-extract.txt` (`{{title}}`, `{{date}}`
  and `{{text}}` replaced), the schema, and at most 3000 tokens;
- `AddHarvest(source, Read(answer))`.

When any template was kept, the log line `<n> scheme harvested from the public record.` (`schemes`
when `n` is not 1). When the model cannot be reached, `Schemes could not be read: <message>`, and
the case goes on.

### 7.1 Following enforcement news

`Harvest.Feeds` are the `feeds` of `sources.json`, in order, each a name and an address on a host
of the public record: the Justice Department's press releases, the SEC's press releases and the
CFTC's enforcement releases.

- `Desk.FollowsEnforcement()`: every feed's address (as `AddFeed` stores it: `WebUrl(url)`'s
  absolute form) is among the desk's feeds.
- `Desk.FollowEnforcement()`: for each feed in order whose address is not among the desk's feeds,
  `AddFeed(address)` and its `name` set when the row's name is empty; returns how many were added.

### 7.2 Reading the wire

Records also teach their schemes without a case. `Harvest.Waiting(desk, most = 5)`: the desk's
articles (`Articles()`, newest first) that are from the public record (§2) and not yet `Harvested`,
the first `most`.

After every wire refresh (by hand or on the timer), once the refresh has said how many articles it
brought in (so the reading's own lines are what stay on the status line), when the chosen model's
file exists and `Waiting(desk)` is not empty, `Harvest.Wire` reads them: the model is made ready
first (`models.Ready`, as an investigation does); a wire item often holds only a summary, so for a body under 1500
characters the page is opened (`Research.Open`) and its text is used when it is longer (a page that
does not open leaves the body as it is; nothing is stored); then each is read as in §7. When any
template was kept: the same log line as §7, and the toast **A scheme was harvested** (or **{n}
schemes were harvested**) / `Read from enforcement records on the wire. Every case is now checked
for the same shape.` When none was kept, the log line `<n> enforcement record read. None described
a new scheme.` (`records` when `n`, the number that were waiting, is not 1). When the model cannot
be reached, `Schemes could not be read: <message>`.
At most 5 records are read after one refresh; the rest wait for the next.

---

## 8. Export

`ExportHarvest(folder, id, name, author, about)` writes the harvested schemes as a pack
(`packs.md` §7), version `1`, one pattern file of kind `chain`: each scheme's pattern with `id` and
`name` both `<id>.<scheme id without "harvest.">`. Its sources are, for each source of any scheme
(each once, by id), `<title> (<url>)`; with none, `Schemes harvested by <author>`. A newsroom that
imports the pack gets the schemes, and can see which cases each came from.

---

## 9. Checks

Each fixture in `shared/fixtures/harvest/`, by file name without `.json` in ordinal order, is `{"title", "url",
"date", "text", "answer", "expect"}`: a record (fictional, at an example address), the model's
answer to it, and the template expected, or `null` when it gives none. Its PASS line is `Harvest
<name>`: `Read(answer as compact JSON)`, written as JSON (§5) and parsed, equals `expect` as JSON,
and writing the template read back from that JSON gives the same text. The section 3c checks are in
`checks.md`.
