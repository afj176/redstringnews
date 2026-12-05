# Packs: domain packs, lenses and the questions they ask

Status: **built** (connections phase 6). This is the exact contract every engine follows for domain
packs, lenses and domains. `connections.md` C and D are the design.

A **domain pack** is a folder of data that teaches the app a field: its schemes (patterns), its
innocent explanations (breaker rules), its institutions (domains) and its questions (lenses). A
pack is only ever read. It names no code and runs none, so a newsroom can share one with another
as safely as a spreadsheet. Some packs come with the app; an editor can import more, and export
the newsroom's own named patterns as one.

A **lens** is an open question an investigator asks ("who really owns it?"). A **domain** is a
field a party can belong to: an industry, a kind of institution, a kind of ownership, a kind of
place. Crossing the lenses with the domains gives the questions worth asking about a case's
parties, and each becomes a research step naming the tool that can answer it.

"Lower case" is `ToLowerInvariant`. Comparisons are ordinal.

---

## 1. Files

| Path | What |
|---|---|
| `shared/lenses/lenses.json` | `{"lenses": [lens …]}` (§5.1), in the order a case asks them |
| `shared/lenses/domains.json` | `{"domains": [domain …]}` (§5.2): institutions, ownership, places |
| `shared/packs/index.json` | `{"packs": [id …]}`: the packs that come with the app, in order |
| `shared/packs/<id>/pack.json` | the pack's manifest (§2) |
| `shared/packs/<id>/<file>.json` | the pattern and breaker files the manifest names |
| `shared/packs/<id>/fixtures/patterns/<pattern id>.json` | a pattern's fixture (`patterns.md` §8) |
| `shared/packs/<id>/fixtures/breakers/<breaker id>.json` | a breaker's fixture (`breakers.md` §7) |
| `shared/fixtures/packs/<name>/` | sample folders the checks import (§9) |

Every engine carries the files of `shared/lenses` and `shared/packs` inside the app, as it does
`shared/patterns`.

## 2. `pack.json`

```json
{ "id": "shells", "name": "Shell and front companies", "version": "1", "author": "Red String News",
  "about": "Companies that exist on paper to hide who is behind a deal …",
  "sources": ["FATF and Egmont Group, Concealment of Beneficial Ownership (2018)"],
  "patterns": ["patterns.json"], "breakers": ["breakers.json"],
  "domains": [ … ], "lenses": [ … ] }
```

| Field | Meaning |
|---|---|
| `id` | lower-case letters and digits in words joined by single hyphens; the first part of every id in the pack |
| `name`, `version`, `author`, `about` | text, each required (trimmed, not empty) |
| `sources` | what the pack's knowledge rests on: a list of one or more texts, none empty |
| `patterns` | pattern files of the pack, each a file of `shared/patterns/` form (`patterns.md` §1) |
| `breakers` | breaker files of the pack, each a file of `shared/breakers/` form (`breakers.md` §1) |
| `domains`, `lenses` | as in `shared/lenses` (§5) |

`patterns`, `breakers`, `domains` and `lenses` may be left out, meaning none.

## 3. Reading a pack

A pack is read through one function, `file(path) → bytes or nothing`, where `path` is a path inside
the pack with `/` between folders. Only the files below are asked for; nothing else in the folder
is read or copied. The pack's **files** are those that were found, by path. Reading stops at the
first broken rule and the whole pack is refused (`InvalidDataException`; the message is for people
and differs between engines).

1. `pack.json` must exist and be a JSON object.
2. `id` must match `^[a-z0-9]+(-[a-z0-9]+)*$` and must not be **reserved**: `named`, or the part
   before the first `.` of any id of the app's own patterns (`shared/patterns`), breakers
   (`shared/breakers`), lenses or domains (§5).
3. `sources` must be a list of texts, at least one, none empty after trimming.
4. Each name in `patterns`, in order, must match `^[a-z0-9]+(-[a-z0-9]+)*\.json$` (a plain file name:
   no folder, no `..`), must be found, and is read as a pattern file. Every pattern's `id` and
   `name` start with `<id>.`, and no id is used twice in the pack. A pattern with a `fixture` names
   `patterns/<file>` with `<file>` matching `^[a-z0-9]+([.-][a-z0-9]+)*\.json$`, and
   `fixtures/<fixture>` must be found.
5. Each name in `breakers`, in order, follows the same file-name rule, must be found, and is read
   as a breaker file in which **every breaker is a rule** (has `each`, `breakers.md` §6): a pack
   cannot name a code breaker. Every breaker id starts with `<id>.` and is not used twice in the
   pack (patterns and breakers share the ids). For each, `fixtures/breakers/<breaker id>.json` is
   asked for and kept when found.
6. `domains`, then `lenses` (§5), with every id starting with `<id>.`.
7. `name`, `version`, `author` and `about` must be text, not empty after trimming.

Anything else that cannot be read (a pattern the engine cannot parse, a missing field) also
refuses the pack. Which rule is found broken first, when a pack breaks several, decides only the message.

## 4. How packs run

The packs of a desk are those that come with the app, in index order, then the imported ones
(§6), by id in ordinal order. `Connections.Find` runs, in order:

1. the newsroom's named patterns (`generate.md` §3);
2. each pack's pattern sets, pack by pack, file by file;
3. the library (`shared/patterns/index.json`).

The links are weighed by the library's breakers, then each pack's, in the same pack order
(`Context.BreakerSet`). A pack breaker that should only touch its own pack's links says so with
`patterns` (`breakers.md` §6). The cap of 60 (`patterns.md` §1) shares the links out across all
the sets.

## 5. Lenses and domains

### 5.1 Lens

```json
{ "id": "control", "ask": "Who controls {party} behind its {domain} structure?",
  "kinds": ["organization"], "groups": ["ownership"], "tool": "filings", "argument": "{party} beneficial owner" }
```

| Field | Meaning |
|---|---|
| `id` | matches `^[a-z0-9]+([.-][a-z0-9]+)*$`; unique |
| `ask` | the question; names `{party}`, `{domain}` or both |
| `kinds` | party kinds the lens fits; left out, every kind |
| `groups` | domain groups the lens fits (`industry`, `institution`, `ownership`, `place`); left out, every party whatever its domains |
| `tool` | the research tool that can answer it: one of `web`, `known`, `timeline`, `statements`, `mentions`, `courts`, `spending`, `donations`, `lobbying`, `companies`, `filings`, `offshore`, `sanctions`, `nonprofits`, `rules`, `government`, `documents`, `history`, `ties`, `wiki`, `profile`, `domain`, `place`, `papers`, `figures`, `quotes`, `coverage`, `leads` |
| `argument` | what to give the tool; may name `{party}` and `{domain}` |

A lens **uses the domain** when its `ask` or `argument` names `{domain}`.

### 5.2 Domain

```json
{ "id": "institution.port-authority", "group": "institution", "name": "port authority",
  "words": "port authorities", "when": ["name has port authority", "name has port council"] }
```

`id` as for a lens; `group` one of the four; `name` and `words` (the plural used in questions) not
empty; `when` one or more tests, of which any one is enough for a party to **belong**:

| Test | Holds when |
|---|---|
| `industry X` | a usable fact has the party as subject, relation `in_industry`, and object name or value equal to `X` ignoring case |
| `fine K` | the party's finer kind is `K` or starts with `K/` |
| `kind K` | the party's kind (`patterns.md` §4) is `K` |
| `name has W` | the party's name, **spaced**, contains `W` spaced: lower case, every run of characters other than letters and digits made one space, trimmed, with one space added at each end |

The domains are, in order: one per industry of `shared/ontology/industries.json`, in file order,
with id `industry.<slug>` (`<slug>`: lower case, every run of characters other than `a`–`z` and
`0`–`9` made `-`, trimmed of `-`), group `industry`, name the industry, words `<industry>
businesses`, and the one test `industry <industry>`; then those of `domains.json`; then each
pack's. Lenses are those of `lenses.json`, then each pack's.

**Crossing** is the number of (lens, domain) pairs in which the lens fits the domain's group (a
lens with no `groups` fits all): the questions the lenses ask across every domain.

### 5.3 A case's questions

`Lenses.Ask(context, lenses, domains)`, with at most **8** questions:

1. **Parties**: those of the case's facts, in fact order, subject then object, each once.
2. For each party, its **list**: its name; its kind; the domains it belongs to, in domain order.
   The lenses that have `groups` come first, in order, then those without, in order; a lens is
   skipped when it has `kinds` and the party's kind is not among them. A lens that uses the
   domain gives one question per domain of the party whose group it fits, in domain order. A lens
   that does not gives one question when it has no `groups`, or when at least one of the party's
   domains fits them. A question's text is `ask` and its argument is `argument`, each with
   `{party}'s` replaced by the possessive (the name with `'` when it ends in `s` or `S`, else with
   `'s`), then `{party}` by the name, then `{domain}` by the domain's words (empty when none).
3. **Rounds**: in round `r` = 0, 1, …, for each party in order, its list's question `r`, if it has
   one, is asked unless `Desk.FollowUpArgument(tool, argument)` (`data.md` §7.7) is shorter than 2,
   or the same tool with the same normalised argument (ignoring case), or the same text, was asked
   already. Rounds go on while a list has a question `r` and fewer than 8 are asked.

`Desk.AskLenses(case)` builds the context of the case as `Connections.Find` does but from the
case's sources that are not confidential (a party named only in confidential sources is never
asked about), with every pack's lenses and domains, and adds each question with
`AddFollowUp(case, 0, text, tool, argument)`. It returns how many follow-ups were added (0 when
all were there already). Looking for connections (`Investigator.Connect`) calls it after saving
the links and logs `{n} research question(s) to follow up.` when `n > 0`.

## 6. Import and remove

The `packs` table (`data.md`) indexes the imported packs; their files stay the master copy, in the
memory folder under `packs/<id>/` (and go into backups with it).

`Desk.ImportPack(folder)`: read the pack from the folder (§3). Refuse a pack whose id is that of a
pack that comes with the app. Write the pack's files to `packs/<id>.partial/` (removed first if it
is there), remove `packs/<id>/` if it is there, rename the one to the other, then
`INSERT INTO packs(id,name,version,author,about,sources) … ON CONFLICT(id) DO UPDATE` (every field,
and `imported` to now), `sources` as a JSON array. Return the pack. A newer version replaces the
older one.

`Desk.ImportedPacks()`: for each `SELECT id FROM packs ORDER BY id`, the pack read from its folder;
a folder that no longer reads is skipped. `Desk.AllPacks()`: the packs that come with the app,
then the imported ones.

`Desk.RemovePack(id)`: `DELETE FROM packs WHERE id=?`, and the folder `packs/<id>/` when the id is
not empty and has no `.`, `/` or `\`.

## 7. Export

`Desk.ExportPack(folder, id, name, author, about)` writes the newsroom's named patterns as a pack:

* each named pattern (`NamedPatterns()`, in order) with `id` and `name` both `<id>.<rest>`, where
  `<rest>` follows `named.` in its id, and without `fixture`;
* `pack.json`: `id`, `name`, `version` `"1"`, `author`, `about`, `sources` `["Patterns named by the
  editors of <author>"]`, and `patterns` `["patterns.json"]` (empty when there are no named
  patterns);
* `patterns.json`: `{"kind": "chain", "limit": 10, "order": "score", "patterns": […]}` when there are
  any.

Files are UTF-8 without a byte-order mark, indented JSON, ending with a newline. The folder is
created if needed. The pack is then read back from the folder (§3) and returned, so a name that
breaks a rule is refused there.

## 8. The packs that come with the app

| Pack | Patterns | Breaker | Domain, lens |
|---|---|---|---|
| `shells` Shell and front companies | `staffless-winner` (a firm with no staff or products wins a large contract), `officer-of-many` (an officer of four or more companies, one of which wins public money), `secret-owner` (an owner registered in a secrecy jurisdiction) | `has-staff` | registered agents; who signs for the company |
| `public-contracts` Public procurement fraud | `loser-paid` (a winner subcontracts to the bidder it beat), `taking-turns` (bidders who bid together win one after the other), `emergency-again` (one firm's repeated emergency contracts) | `open-tender` | contracting authorities; who else bid |
| `campaign-money` Campaign money | `shared-vendor` (a campaign and a PAC pay one vendor within a month), `gift-returned` (a campaign pays a donor five times its gift) | `refunded` | outside spending groups; who the vendors are |

Each pattern and breaker carries its fixture, so the checks run them like the library's.

## 9. Checks

`checks.md` §3a and §3b run every pack pattern and breaker on its fixture after the library's, and
§3c imports the sample packs of `shared/fixtures/packs/`:

| Folder | What it is |
|---|---|
| `harbour` | a good pack: one pattern with a fixture, a domain and a lens, and a file it does not name (`notes.txt.json`) |
| `bad-reserved` | id `money` |
| `bad-code` | a breaker without `each` |
| `bad-path` | a pattern file named `../patterns.json` |
| `bad-prefix` | a pattern whose id does not start with the pack's |
