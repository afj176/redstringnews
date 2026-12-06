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
6. `name`, `version`, `author` and `about` must be text, not empty after trimming.
7. `domains`, then `lenses` (§5), with every id starting with `<id>.`.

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
| `lobbying-and-influence` Lobbying and influence | `hired-insider` (a firm lobbies an office through someone who used to work there), `funded-witness` (a group that testifies is funded by a firm lobbying the same body), `foreign-client` (a local firm lobbies while paid by a foreign client) | `on-the-register` | lobbying and public affairs firms; which clients pay it and which officials it meets for them |
| `charities-and-nonprofits` Charities and nonprofits | `gift-then-decision` (a gift to an official's charity, then a decision for the giver), `passed-on` (a charity hands half or more of a gift to a body it is tied to), `family-payroll` (the founder's relatives are paid by the charity) | `at-arms-length` | fundraising appeals and relief funds; who sits on the board and whether it pays them |
| `markets` Stock markets and insider dealing | `paid-tout` (a company pays someone who recommends its stock, with no disclosure on record), `tip-before-deal` (a relative or friend of an insider buys in within 60 days before a takeover), `traded-before-award` (someone inside a public body buys shares within 90 days before that body awards or approves something for the company) | `trading-plan` | brokers, traders and investment firms; which trades came just before big news |
| `buyouts` Buyouts and roll-ups | `stripped-then-failed` (an owner buys a company, takes $1 million or more out, and the company then fails), `sale-and-rent-back` (a bought company sells its property to a firm tied to its owner and rents it back), `rivals-under-one-owner` (one owner buys two competing businesses through two companies) | `deal-cleared` | buyout firms and their holding companies; what it bought, the debt it added and what it took out |
| `digital-currency` Digital currency | `insiders-sold` (someone who runs a coin or exchange sells within 90 days before it freezes withdrawals or fails), `customers-money` (an exchange moves customers' money to a firm with the same person behind it), `fresh-wallet` (money goes into a wallet used once and straight out again within a week) | `own-wallets` | crypto exchanges and coin issuers; who holds the customers' money |
| `sanctions-and-trade` Sanctions and trade evasion | `new-middleman` (a company set up within 2 years after a ban trades with the banned party), `paper-owner` (a banned person's company passes to a relative, friend or nominee within a year), `renamed-after-listing` (a ship or company is renamed or reincorporated within a year after being banned) | `licensed` | trading houses, shippers and freight agents; whether it, its owners or its ships are listed |
| `tech-infrastructure` Technology infrastructure | `hidden-behind-llc` (a subsidy, permit or rezoning for a data centre or plant goes to a company set up within the year before and owned by a larger firm), `approver-joined` (an official approves a project, then joins the firm or its owner within 3 years), `power-deal` (a company lobbies or gives to someone inside a utility, then gets a water or power deal from it) | `standing-programme` | data centre, cloud and telecoms operators; what tax breaks, land, water or power it was given |
| `data-and-surveillance` Data brokers and surveillance | `free-trial` (a free trial or gift of a tool, then a paid contract from the same body), `app-to-agency` (a public body buys from a broker that gets its data from an app), `official-to-vendor` (someone who worked for a public body later works for the firm selling it tracking or data tools) | `with-consent` | data brokers and sellers of tracking tools; which public bodies buy from it |
| `energy-and-utilities` Energy and utilities | `paid-voice` (a utility pays a group that testifies before or lobbies its regulator), `sister-company-deal` (a regulated utility buys from a company with the same parent), `paid-the-other-side` (a company pays the representative of the people it is dealing with) | `member-dues` | utility regulators; who spoke for and against price rises and who pays them |
| `pollution-and-permits` Pollution and permits | `let-off-after-lobbying` (an owner lobbies or gives to a body that within two years waives rules for, or permits, its plant), `pays-its-own-checker` (a polluter pays the body that cleared, certified or inspected it), `permit-from-former-staff` (a permit from an agency where a former worker of the applicant now sits) | `public-hearing` | environment agencies; which permits and waivers it gave and which breaches it left unpunished |
| `land-and-housing` Land, zoning and housing | `bought-before-rezoning` (land bought within a year before rezoning, by a buyer tied to a member of the rezoning body), `gift-then-tax-break` (a builder gives to someone in the grantor's circle, then gets a tax break within three years), `one-owner-many-evictions` (two companies with one owner both evict tenants) | `open-to-all` | landlords and property companies; how many evictions it filed and under which names |
| `farming-and-food` Farming and food | `aid-at-one-address` (one body gives farm aid to two companies at one address), `buyers-bought-up` (one company buys two buyers that the same farmers sell to), `contractor-after-penalty` (a labour contractor is punished, then supplies workers to a farm within three years) | `deal-cleared` | farms and ranches; what farm aid it received and who else collects it at the same address |
| `drugs-and-devices` Drug makers and medical devices | `paid-prescriber` (a maker pays a doctor or researcher who recommends a product it makes), `reviewer-joined-maker` (a person approves a product, then within three years works for its maker), `paid-the-rival-it-sued` (a maker sues a rival, then pays that rival) | `declared` | drug and medical device makers; which doctors and researchers it paid |
| `health-billing` Healthcare billing | `paid-for-patients` (a provider pays someone who sends it patients), `owner-pays-own-company` (a provider that bills a public programme pays a company with the same owner), `barred-then-billing` (a provider is banned or punished, and its owner's other company later bills a programme) | `ban-lifted` | clinics, care homes and other care providers; what it billed public health programmes |
| `work-and-supply-chains` Work and supply chains | `through-a-middleman` (a brand buys through a go-between from a supplier penalised over its workers), `new-name-same-owner` (a firm is penalised over pay, then its owner appears behind a new firm), `one-owner-chain` (two links of a subcontracting chain have one owner) | `put-right` | labour brokers and staffing agencies; which suppliers and brokers it uses and whether any was penalised |
| `policing-and-courts` Policing and courts | `moved-on` (an officer removed by one force is taken on by another), `paid-out-kept-on` (two or more settled claims over one officer and no discipline on record), `paid-by-party` (a judge or prosecutor rules on a party that pays them or someone close to them) | `cleared` | police and court oversight bodies; what it paid to settle claims against its own staff |
| `schools-and-universities` Schools and universities | `founder-paid` (a publicly funded school pays a company owned by a person who runs it), `gift-then-place` (a giver's relative gets a place or job within two years of a gift), `owner-and-watchdog` (a college owner has a role at the body that approves it or lends to it) | `declared` | school chains and academy trusts; who owns the buildings and management companies it pays |
| `media-and-influence` Media and influence operations | `one-hand` (one owner or operator behind three or more outlets), `paid-praise` (praise from someone the praised party pays, with no disclosure on record), `same-script` (two outlets run the same wording and share a backer) | `agency-copy` | local news sites; which outlets and commentators it paid or owned |

Each pattern and breaker carries its fixture, so the checks run them like the library's. A pack id must not be one the library already uses (§3), which is why two carry longer names (`lobbying` and `charities` are taken). The Windows check runner has a developer mode for writing a pack, `Checks --pack <folder> [--fix]`: it reads one pack folder, runs each pattern and breaker on its fixture, prints `PASS`, `DIFF` or `FAIL` per id with what was found, and with `--fix` writes what was found into `expect`; it is a tool, not a check.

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
