# Checks: the behavioural test every app must pass

Reference: `windows/Checks/Program.cs` (run with `dotnet run --project windows/Checks -c Release`).
macOS and Linux each ship an equivalent check runner. All three print the same lines, in the same
order, for the same data. Fixture data lives in `shared/fixtures/checks/`; strings there are
verbatim copies of the literals in `Program.cs` and must be used byte for byte.

Contents

1. Runner contract
2. Shared state between checks
3. The 58 offline checks, in order
4. Optional live modes (command-line flags)
5. Ambiguities and notes for porters

---

## 1. Runner contract

1. **Fresh data root.** Before anything else the runner creates a new newsroom folder
   `<system temp dir>/redstring-check-<random GUID>` and opens a desk (the SQLite database
   `desk.sqlite3` and everything else) there. Nothing from the user's real data folder, from
   `REDSTRING_HOME` or from a previous run is read. On exit, success or failure, the runner closes
   every database connection and deletes that folder recursively.
2. **Other temporary paths**, all in the system temp dir, all deleted when the check that made them
   ends (success or failure): `rsn-pack-<32 hex>.zip` (check 37), `rsn-domain-pack-<32 hex>/`
   (the pack checks of 3c), `rsn-stores-<32 hex>/` (3f), `rsn-files-<32 hex>/`,
   `rsn-restore-<32 hex>/`, `rsn-backup-<32 hex>.zip` (checks 48-51). `Backup.Create` itself also
   uses and deletes `rsn-backup-<32 hex>.sqlite3` and `<backup>.partial`.
3. **Output.** For every check that passes, print exactly `PASS <name>` followed by a newline to
   standard output, where `<name>` is the check name below, byte for byte (all 58 offline names are
   plain ASCII; the apostrophe in check 29 is U+0027). In offline mode nothing else is printed to
   standard output. Output is UTF-8.
4. **Order.** Checks run and print in the order of section 3. Checks 1-57 always run first; then the
   pattern checks of section 3a, the breaker checks of 3b and the ten checks of 3c; then any
   live modes requested on the command line (section 4), in the fixed order given there; then
   check 58 (`Persistent archive`), 58a, the ten source checks of 3d, the score checks of 3e, the six model store checks of 3f, the five update checks of 3g, the two piece checks of 3h, the four checks of 3i, and the two checks of 3j last. `--trial`, `--advisor`, and `--pictures … --rest-wikidata`
   end the run early, so check 58 is not run in those modes.
5. **First failure stops the run.** When an assertion is false the runner stops at once (no later
   check runs), writes the failing check's name to standard error, cleans up (rule 1) and exits
   with a non-zero status. Ports print `FAIL <name>` on standard error and exit with status 1.
   (The Windows runner throws `new Exception(name)`, which .NET reports on standard error as
   `Unhandled exception. System.Exception: <name>` plus a stack trace, with a non-zero exit code;
   see section 5.)
6. **Expected rejections.** Some steps must be refused (marked **Reject** below). A refusal is a
   validation error: in C# one of `InvalidDataException`, `InvalidOperationException` or
   `ArgumentException`; ports use their equivalent validation-error type(s). Any other error type
   is not a refusal and stops the run. If the step is *not* refused, the run stops with the
   message `Expected rejection` (Windows prints no check name in this case; ports print
   `FAIL Expected rejection`).
7. **Any unexpected error** (database error, I/O error, a missing fixture) stops the run with a
   non-zero exit and its message on standard error.
8. **Timeout.** The whole run has a 15-minute cancellation budget, passed to every live-mode network
   and model call. Offline checks use no network.
9. **No network in offline mode.** Checks 1-58 must pass with networking disabled.
10. **Native component.** Check 22 requires the sqlite-vec extension (Windows bundles sqlite-vec
    0.1.9 as `native/vec0.dll`, entry point `sqlite3_vec_init`). Ports bundle the same version.

---

## 2. Shared state between checks

The checks share **one desk** opened at the data root, and each builds on what earlier ones stored.
Ports must perform every step in the order given, including steps between checks that print nothing,
or later checks will see different data. Opening a desk on an empty folder also seeds the four
default feeds (`https://feeds.npr.org/1001/rss.xml`, `https://www.pbs.org/newshour/feeds/rss/headlines`,
`https://www.propublica.org/feeds/propublica/main`, `https://www.icij.org/feed/`) and sets the
setting `feeds-seeded` = `yes`.

Names used below:

| Name | What it is | Id in the Windows run (for orientation only) |
|---|---|---|
| `a` | The single article parsed from the RSS fixture | - |
| `src` | The stored article whose URL is `https://gazette.example/bridge` | article 1 |
| `id` | The first case (draft "Bridge review") | case 1 |
| `memo` | Kept source `https://records.example/veolia` | article 4 |
| `tip` | Kept source `https://records.example/tip` | article 5 |
| `other` | Kept source `https://records.example/minutes` | article 6 |
| `caseId` | The third case (draft "Builder and mayor") | case 3 |

Cases at the end of the run: case 1 "Bridge review" (Published, notes `Reviewed copies`),
case 2 the grounded draft from check 10 (Review), case 3 "Builder and mayor" (Review).
Articles at the end: 1 RSS item, 1 Atom item, `records.example/a`, `memo`, `tip`, `other`,
`records.example/permit` and the three imported files: 10 in all.

`{src}`, `{tip}`, `{other}`, `{memo}` in the fixture files stand for these stored ids.

Records referred to (field names are the JSON names used in storage and fixtures):

- `Draft { Title, Summary, Claims: Claim[], OpenQuestion, Subjects: Subject[] | null }`
- `Claim { Text, Source (article id), Quote }`
- `Subject { Name, Kind, Role }`
- `CaseMeta { States: string[], People: Person[], Layout: {} }`, `Person { Name, Role, Legal }`
- `Picture { Url, Thumb, Title, Credit, License, Page, Origin }`
- `Facts.Found { Subject, SubjectKind, Relation, Object, ObjectKind, Date, Quote }`
- `RecordFact { Subject, SubjectKind, Relation, Object, ObjectKind, Date, Line }`
- `CaseFile.FactCheck` = 0 when the draft has no claims, else `100 * (claims i in 0..n-1 whose
  States[i] == "verified") / n` (integer division; a missing state counts as `unverified`).
- `Desk.ChecklistDone` = `(1 << 7) - 1` = **127** (seven checklist items).

---

## 3. The 58 offline checks

Fixtures: `wire.json`, `case.json`, `research.json`, `memory.json`, `holdings.json`,
`imports.json`, `import/*` (all under `shared/fixtures/checks/`). The trial story is `shared/fixtures/test-story.json` (keys there use lower-case field names).

### Setup before check 1

1. `rows = Wire.Parse(wire.rss.xml, wire.rss.feedUrl)`; `a = rows.Single()` (exactly one item; the
   run fails with an error otherwise). Parsed fields: Title `Rivergate bridge reopens after
   inspection`, Url `https://gazette.example/bridge`, Body `The Rivergate bridge reopened on Tuesday
   after inspectors completed a structural review.`, Date = the current UTC time in ISO 8601
   round-trip form (the item has no date element).

### 1. `Quantization names`

Operations and assertions (`Gguf.Quant`, fixture `research.json` → `quantizations`):

- `Quant("Qwen3-8B-UD-Q4_K_XL") == "UD-Q4_K_XL"`
- `Quant("gemma-BF16") == "BF16"`
- `Quant("Inkling-2-Mini-IQ4_NL") == "IQ4_NL"`

### 2. `RSS ingest`

- `db.AddArticle(a.Title, a.Url, a.Body, a.Date)` returns **true** (new row inserted; the article is
  also split into passages).

### 3. `Canonical URL deduplication`

- `db.AddArticle(a.Title, a.Url + "#top", a.Body, a.Date)` returns **false**: the fragment is
  stripped before storing, so the URL is the one already on file.

### 4. `Cross-publisher lead`

Setup: `atom = Wire.Parse(wire.atom.xml, "https://journal.example/atom").Single()` (Title
`Inspection clears Rivergate crossing`, Url `https://journal.example/inspection`, Body `City
engineers released the bridge inspection report on Monday.`, Date = now UTC);
`db.AddArticle(atom.Title, atom.Url, atom.Body, atom.Date)` (result ignored).

- `Index.Leads(db.Articles())` contains at least one lead whose `Sources` has exactly **2** articles.
  (Both headlines share the terms `rivergate` and `inspection` and come from two domains.)

### Setup before check 5

1. `src = db.Articles().Single(r => r.Url == a.Url)`.
2. `draft = case.json → draft` with every `{src}` replaced by `src.Id`:
   Title `Bridge review`, Summary `Inspectors completed the review.`, one claim
   (`The bridge reopened.`, `src.Id`, `The Rivergate bridge reopened on Tuesday`), OpenQuestion
   `When is the next inspection?`, Subjects null.
3. **Reject** `db.SaveDraft(draft with Claims = [("Unsupported", src.Id, "An invented quotation")], "fixture", [src])`
   (the quote is not in the source's title + body).
4. `id = db.SaveDraft(draft, "fixture", [src])` (new case, status `Review`, checks 0, notes `''`).
5. **Reject** `db.Transition(id, "Published")` (checklist not complete: checks = 0).
6. `db.Review(id, "Reviewed copies", 127)`.
7. `db.SaveMeta(id, { People: [("A. Person", "Engineer", "pending")] })` (States empty).
8. **Reject** `db.Transition(id, "Published")` (a named person is not `cleared`).
9. `db.SaveMeta(id, { People: [("A. Person", "Engineer", "cleared")], States: ["verified"] })`.

### 5. `Claim rulings persist`

- `db.Cases().Single().FactCheck == 100` (exactly one case exists; its one claim is `verified`).

### 6. `Revision clears rulings and checks, keeps people`

Operation: `db.Revise(db.Cases().Single(), "Bridge review", "Revised.", "Next?", ["It reopened."])`.

- The single case now has `FactCheck == 0`, `Checks == 0`, and `Meta.People.Length == 1`.
  (Revision sets checks to 0 and `States` to `[]`, and keeps `People`.)

### 7. `Editorial publication gate`

Operations: `db.Review(id, "Reviewed copies", 127)`; `db.Transition(id, "Published")` (must not
throw).

- `db.Cases().Single().Status == "Published"`.

### 8. `Drafts saved before subjects still open`

- Deserialising the JSON `{"Title":"T","Summary":"S","Claims":[],"OpenQuestion":"Q"}` as a `Draft`
  succeeds and yields `Subjects == null` (absent, not an empty list).

### 9. `Subjects must be named in the evidence`

Operation: `named = Investigator.Subjects(draft with Subjects = case.json → subjects, [src])`, with
subjects (Name, Kind, Role):

| Name | Kind | Role |
|---|---|---|
| `Rivergate bridge` | `place` | `The crossing` |
| `Invented Person` | `person` | `Never in the sources` |
| `rivergate BRIDGE` | `place` | `Duplicate` |
| `Inspectors` | `robot` | `` (empty) |

- `named.Length == 2`
- `named[0].Name == "Rivergate bridge"`
- `named[1].Name == "Inspectors"` and `named[1].Kind == "thing"` (unknown kinds become `thing`;
  names not found case-insensitively in the sources' title + body or the claim texts are dropped;
  case-insensitive duplicates keep the first).

### 10. `Quotations are held to the sources word for word`

Operation: `grounded = Investigator.Ground(draft with Claims = case.json → groundClaims, [src])`:

| Text | Quote |
|---|---|
| `Exact` | `The Rivergate bridge reopened on Tuesday` |
| `Curly and spaced` | `“the  Rivergate bridge reopened on tuesday”` (U+201C/U+201D, two spaces after `the`) |
| `Paraphrased` | `inspectors completed the structural review of the bridge` |
| `Invented` | `The mayor resigned over budget fraud allegations` |

Assertions (all three):

- `grounded.Claims.Length == 2` (expected: `Exact` unchanged; `Curly and spaced` with its quote
  replaced by the whole source sentence; `Paraphrased` snaps to the same sentence and is removed as
  a duplicate (same source and quote); `Invented` dropped). See `case.json → groundExpected`.
- `grounded.Claims[1].Quote` starts with `The Rivergate bridge reopened on Tuesday after inspectors`.
- `db.SaveDraft(grounded, "fixture", [src]) > 0` (this creates case 2, status `Review`).

### 11. `Board subjects keep picture credits`

Operations (fixture `case.json → boardFigure`):

1. `db.AddFigure(id, "Rivergate bridge", "place", "The crossing")`
2. `db.AddFigure(id, "Rivergate bridge", "place", "")` (same name: an empty role keeps the old role)
3. `db.SetPicture(id, "Rivergate bridge", "C:/nowhere.jpg", Picture("u", "t", "Bridge", "A. Photographer", "CC BY-SA 4.0", "https://commons.example/p", "Wikimedia Commons"), confirmed: false)`
4. `pinned = db.Figures(id).Single()`
5. `db.ConfirmFigure(id, "Rivergate bridge")`

- `pinned.Role == "The crossing"`, `pinned.Credit == "A. Photographer"`, `pinned.Confirmed == false`
- `db.Figures(id).Single().Confirmed == true`

After the check: `db.RemoveFigure(id, "Rivergate bridge")`.

The path `C:/nowhere.jpg` is stored as a string on every OS; the file never exists and nothing reads it.

### 12. `Researched pages become citable sources`

Operations:

1. `kept = db.Keep("Page", "https://records.example/a#x", "short", "2026-01-01")`
2. `again = db.Keep("Page", "https://records.example/a", "a much longer reading of the page", "2026-01-01")`

- `kept.Id == again.Id` (fragment stripped, same URL) and `again.Body` starts with `a much`
  (a longer body replaces a shorter one).

### 13. `Web search results parse`

Operation: `ddg = Research.ParseDuckDuckGo(research.json → duckDuckGoHtml)`.

- `ddg.Count == 2`
- `ddg[0].Title == "Filing & record"` and `ddg[0].Snippet == "The county filing."`
- `ddg[1].Url == "https://news.example/story"` (the `//duckduckgo.com/l/?uddg=…` redirect is
  unwrapped; the `duckduckgo.com/y.js` ad is dropped).

### 14. `Research cannot reach this PC or the local network`

`Research.Public(ip)` is **false** for `127.0.0.1`, `192.168.1.10`, `10.2.3.4`, `169.254.169.254`,
`::1`, `fd00::1`, and **true** for `93.184.216.34`.

### 15. `Only real pictures are saved`

- `Research.Sniff([0xFF,0xD8,0xFF,0xE0,0,0,0,0,0,0,0,0]) == ".jpg"`
- `Research.Sniff(ASCII bytes of "<html><body>nope") == null`

### 16. `Pictures must be of the subject in the story, not a namesake`

`Research.Fits(label, description, subject, context)`:

| label | description | subject | context | result |
|---|---|---|---|---|
| `Flint River` | `river in Michigan, United States` | `Flint River` | `lead in Flint, Michigan's water` | true |
| `Flint River` | `river in Georgia, United States` | `Flint River` | `lead in Flint, Michigan's water` | false |
| `Flint` | `city in Genesee County, Michigan, United States` | `Flint, Michigan` | `water crisis` | true |
| `Rick Snyder` | `American politician` | `Rick Snyder` | `a bakery owner in Lyon` | false |

### 17. `Backup web search results parse`

Operation: `lite = Research.ParseDuckDuckGoLite(research.json → duckDuckGoLiteHtml)`.

- `lite.Count == 1` and `lite[0]` has Title `Filing & record`, Snippet `The county filing.`,
  Site `records.example`.

### 18. `Reworded repeat searches are caught`

`Investigator.Repeats(key, done)`:

| key | done | result |
|---|---|---|
| `web flint lead water` | [`web flint lead water`] | true |
| `web crisis flint lead water` | [`web flint lead water`] | true (Jaccard 3/4 >= 0.75) |
| `web emails governor` | [`web flint lead water`] | false |
| `news flint lead water` | [`web flint lead water`] | false (different tool group) |
| `open https://b.example/x` | [`open https://a.example/x`] | false (open/archive/domain only match exactly) |

### 19. `Old automatic pictures are held to the current rules`

Operations on case `id` (fixture `case.json → recheckFigures`):

1. `AddFigure(id, "Harbor Authority", "organization", "Owns the bridge")`;
   `SetPicture(id, "Harbor Authority", "C:/nowhere.jpg", Picture("u","t","Some other agency","X","CC BY 4.0","https://openverse.example/p","Openverse · Flickr"), false)`
2. `AddFigure(id, "Mara Quist", "person", "Inspector")`;
   `SetPicture(id, "Mara Quist", "C:/nowhere.jpg", Picture("u","t","Mara Quist","X","CC0","https://commons.example/q","Wikidata · inspector"), false)`
3. `AddFigure(id, "Old Mill", "place", "")`;
   `SetPicture(id, "Old Mill", "C:/nowhere.jpg", Picture("u","t","Unrelated","X","CC0","https://commons.example/m","Openverse"), true)`

(`·` is U+00B7 MIDDLE DOT, surrounded by single spaces.)

- `db.RecheckPictures() == 1`
- Harbor Authority's `File == ""` (an unconfirmed organization picture not from Wikidata/Wikipedia is taken down)
- Mara Quist's `File` is non-empty (Origin starts with `Wikidata`)
- Old Mill's `File` is non-empty (confirmed pictures are never rechecked)

After the check: `RemoveFigure(id, …)` for `Harbor Authority`, `Mara Quist`, `Old Mill`.

### 20. `Follow-up lookups get one name, and searches a short query`

`Desk.FollowUpArgument(tool, argument)`:

| tool | argument | result |
|---|---|---|
| `lobbying` | `Purdue Frederick Company, 1952` | `Purdue Frederick Company` |
| `spending` | `Purdue Pharma \| Sackler family` | `Purdue Pharma` |
| `filings` | `Purdue Pharma (1996)` | `Purdue Pharma` |
| `web` | `a, b \| c d e f g h i j k l` | `a b c d e f g h i j` |

(The pipe characters are literal `|`; escaped only for the table.)

### 21. `Every source is split into passages and searchable by words`

- `db.PassagesOfArticle(src.Id).Count > 0`
- `db.Find("Rivergate inspectors", vector: null)` contains a hit whose passage belongs to `src.Id`.

### 22. `The vector search extension loads`

- `db.CanSearchVectors == true`.

### 23. `Vectors are stored and searched by meaning`

Operations:

1. `db.PrepareVectors("check", 3)` (creates 3-dimension cosine vector tables; setting `vector-model` = `check`)
2. `passage = db.PassagesOfArticle(src.Id)[0].Id` (passage n = 0, the title)
3. `other` = the id of the first passage, in the order `db.PassagesOf(ids)` returns them, among the
   passages hit by `db.Find("Rivergate", null)`, whose id is not `passage`
4. `db.PutVectors(passages, [(passage, [1,0,0]), (other, [0,1,0])])`
5. `near = db.Nearest(passages, [0.9, 0.1, 0], 2)`

- `near.Count == 2`, `near[0].Id == passage`, `near[0].Distance < near[1].Distance`.

### 24. `Names, titles and acronyms resolve to one party`

Operations: `epa = Resolve("Environmental Protection Agency (EPA)", "organization")`,
`mdeq = Resolve("Michigan Department of Environmental Quality", "organization")`,
`gov = Resolve("Gov. Rick Snyder", "person")` (in this order; source 0).

- `Resolve("EPA", "organization") == epa`
- `Resolve("Environmental Protection Agency", "organization") == epa`
- `Resolve("MDEQ", "organization") == mdeq`
- `Resolve("Rick Snyder", "person") == gov`
- `Resolve("Rick Snyder's", "person") == gov`
- `Resolve("Rick Scott", "person") != gov`

### 25. `Facts are kept only when the source names both parties and states them`

Operations:

1. `memo = db.Keep("City hired Veolia", "https://records.example/veolia", "<memory.json → memo.body>", "2015-03-01")`
2. `stored = Facts.Store(db, memo, memory.json → memoFound)` (the four model-style `Found` facts)
3. `facts = db.FactsFrom([memo.Id])`

- `stored == 2`
- some fact has Relation `paid`, ObjectName `Veolia`, Date `2015-02`
- some fact has SubjectName `Dayne Walling` and Quote exactly `Mayor Dayne Walling praised the review.`
  (the paraphrased quote is replaced by the source sentence)

### Setup before check 26 (`Connected`)

1. `tip = db.Keep("Builder gave to mayor's campaign", "https://records.example/tip", "Acme Builders donated $25,000 to Friends of Jane Roe in March 2019.", "2019-04-01")`
2. `other = db.Keep("Harbor board minutes", "https://records.example/minutes", "<memory.json → other.body>", "2020-07-01")`
3. `Facts.Store(db, tip, memory.json → tipRecordFacts)` (record facts, status `record`)
4. `Facts.Store(db, other, memory.json → otherRecordFacts)`
5. `caseId = db.SaveDraft(memory.json → connectedDraft with {tip}, "fixture", [tip])`
   (Title `Builder and mayor`, Summary `A builder gave to a mayor's campaign.`, claim
   (`Donation`, tip, `Acme Builders donated $25,000 to Friends of Jane Roe`), OpenQuestion
   `Was the contract connected?`)
6. `db.AddCaseSources(caseId, [tip.Id])`
7. `db.AddFigure(caseId, "Acme Builders", "organization", "Donor")`
8. `db.AddFigure(caseId, "Jane Roe", "person", "Mayor")`
9. `links = Connections.Find(db, caseId)`

### 26. `Chains of sourced facts join subjects no single fact connects`

- some link has Kind `chain`, a Title containing `Friends of Jane Roe`, and exactly **2** fact ids
  (expected title: `Acme Builders ↔ Jane Roe through Friends of Jane Roe`).

### 27. `Money followed by a favor between the same circles is flagged`

- some link has Kind `timing` and a Title containing
  `then Harbor Authority had a contract with Acme Builders`
  (expected title: `Acme Builders donated to Friends of Jane Roe (2019-03), then Harbor Authority had a contract with Acme Builders (2020-06)`).

### 28. `Subjects found in reporting outside the case resurface`

- some link has Kind `elsewhere` and a Title starting with `Jane Roe also appears`
  (expected: `Jane Roe also appears in 1 other source`).

### 29. `Editors' rulings on links survive a new search`

Operations: `saved = db.SaveLinks(caseId, links)`; `db.JudgeLink(<id>, "dismissed")` for every link
in `saved` with Kind `chain`, in order; `again = db.SaveLinks(caseId, Connections.Find(db, caseId))`.

- `again.Count == 0` (nothing new) and no link in `db.Links(caseId)` has Kind `chain` (dismissed
  links are not listed and keep their ruling).

### 30. `Dates are only ordered when the order is certain`

- `Connections.Before("2019-03", "2020-06") == true`
- `Connections.Before("2019", "2019-06") == false`
- `Connections.Before("", "2020") == false`

### 31. `The memory finds parties, facts and sources in one search`

Operation: `all = db.Search("Acme Builders", vector: null, mode: "everything", narrow: default)`
(default narrow: no kind, year 0, case 0, Trusted false, Confidential **true**).

- some hit has Kind `party` and a Title containing `Acme`
- some hit has Kind `fact`
- some hit has Kind `source`

### 32. `Facts outside a case about its parties come back into view`

- `db.Resurfaced(10)` contains an entry whose case id is `caseId` and whose fact's Source is `other.Id`.

### 33. `Confidential sources stay out of research and exports unless asked for`

Operations: `db.SetConfidential(other.Id, true)`;
`b = Exports.Gather(db, "Acme", [("party", db.Known("Acme Builders").Id, "")], default options)`
(default `ExportOptions`: SourceText true, TrustedOnly false, Confidential **false**).

- `db.Shareable()` does not contain `other`
- `db.Search("dredging", null, "sources", narrow with Confidential = false)` is empty
- `db.Search("dredging", null, "sources", default narrow)` is not empty
- `b.LeftOut > 0` and no source in `b.Sources` is `other`

After the check: `db.SetConfidential(other.Id, false)`.

### 34. `Collections keep each thing once`

Operations: `col = db.AddCollection("Acme and the mayor")`; `acme = db.Known("Acme Builders").Id`;
`fact = db.FactsFrom([tip.Id]).First()` (the one tip fact, Acme Builders donated_to Friends of Jane Roe).

- `db.AddToCollection(col, [("party", acme), ("fact", fact.Id), ("source", other.Id)]) == 3`
- then `db.AddToCollection(col, [("fact", fact.Id)]) == 0`

### 35. `Collection items reorder and keep notes`

Operations: `items = db.Items(col)` (order: party, fact, source); `db.MoveItem(items[2].Id, -2)`
(source to the top); `db.NoteItem(items[0].Id, "Ask the clerk for the signed contract")` (note on
the party, using the list read *before* the move); `items = db.Items(col)`.

- `items[0].Kind == "source"` and `items[1].Note` starts with `Ask the clerk` (the party is now second).

### 36. `Exports cite numbered sources with exact quotes`

Operations: `bundle = Exports.Gather(db, "Acme and the mayor", items as (Kind, Ref, Note), default options)`;
`dossier = Exports.Dossier(db, bundle)`; `csv = Exports.FactsCsv(bundle)`;
`Exports.Json(db, bundle)` must parse as JSON; `Exports.GraphMl(bundle)` must parse as XML
(a parse failure stops the run).

- `dossier` contains `[1]`
- `dossier` contains `Acme Builders donated $25,000`
- the first line of `csv` (split on `\n`) starts with `date,subject,relation`
  (full header: `date,subject,relation,object,quote,source_number,source_title,source_url,status,note`)

### 37. `Evidence packs carry their sources and checksums that match`

Operation: `Exports.Write(db, bundle, "pack", <temp>/rsn-pack-<32 hex>.zip, default options)`; open the zip.

- the entry `checksums.sha256` read as text and split on `\n` (empty entries removed) has at least
  **8** lines;
- every line, trimmed and split at the first two-space separator `"  "`, is `<sha256 hex>  <entry
  name>`, the entry exists, and the SHA-256 of its bytes equals the hex (case-insensitive);
- some entry's full name starts with `sources/`.

Delete the zip afterwards. (Pack entries: `dossier.md`, `facts.csv`, `timeline.csv`, `citations.md`,
`data.json`, `network.graphml`, `sources/NNN-<slug>.txt` per source, `README.txt`, then
`checksums.sha256`, which lists every other entry.)

### 38. `Two names merge into one party`

Operations: `roe = db.Known("Jane Roe").Id`; `walling = db.Resolve("Jon Pike", "person", other.Id)`
(a new party); `db.Merge(roe, walling)`.

- `db.Aliases(roe)` contains `jon pike` and `db.ActorById(walling) == null`.

### 39. `A wrongly merged name splits back off`

Operation: `back = db.Split(roe, "jon pike")`.

- `back != roe`, `db.Aliases(back)` contains `jon pike`, and `db.Aliases(roe)` does not.

### Setup before check 40

1. **Reject** `db.AddEditorFact("Acme Builders", "organization", "paid", "Jane Roe", "person", "2019", tip, "Acme paid Jane Roe in cash")` (quote not in the source).
2. `mine = db.AddEditorFact("Acme Builders", "organization", "donated_to", "Friends of Jane Roe", "organization", "2019-03", tip, "Acme Builders donated $25,000 to Friends of Jane Roe in March 2019.")`
   (must not throw; it returns **0** here because the same subject/relation/object/source fact is
   already on file).
3. `db.EditFact(fact.Id, "funded", "Friends of Jane Roe", "organization", "2019-03-15")` (`fact` from check 34).
4. `after = db.FactsByIds([fact.Id]).First()`.

### 40. `Editors correct facts, and corrections count as checked`

- `after.Relation == "funded"`, `after.Date == "2019-03-15"`, `after.Status == "accepted"`.

### 41. `Editors add facts only with a quotation the source contains`

- `mine >= 0` (see setup step 2: effectively "the valid editor fact did not throw").

### 42. `A new watch starts with nothing new`

Operations: `db.AddWatch("dredging permit")`; `seen = db.Watches().Single()`.

- `db.Fresh(seen) == 0`.

### 43. `Watched searches count new sources that match`

Operation: `db.Keep("Permit filed", "https://records.example/permit", "The Harbor Authority filed a dredging permit for the east channel.", "2021-01-01")`.

- `db.Fresh(db.Watches().Single()) == 1`.

### 44. `The test story counts facts found and facts invented`

Operation: `score = Trial.Score("check", holdings.json → trialFound, seconds: 1)` (five facts; the
story is `../fixtures/test-story.json`).

- `score.Found == 4`, `score.Invented == 1`, `score.ExactQuotes >= 3`
  (Windows values: Found 4, Total 12, Invented 1, Facts 5, ExactQuotes 4).

### 45. `Test story results are kept`

- `Trial.Result.Load("x", score.Save())` is non-null with `Found == 4` and `Invented == 1`.
  (`Save()` = `Found|Total|Invented|Facts|ExactQuotes|Seconds as 0.0 invariant|When`, e.g.
  `4|12|1|5|4|1.0|2026-12-04`.)

### 46. `Model picks fit the PC and differ by tier`

With `gb = 1 << 30`: `big = Advisor.Pick(24*gb, 64*gb, gpu: true)`, `cpu = Advisor.Pick(0, 16*gb, gpu: false)`.

- `big["quick"].Billions < big["balanced"].Billions < big["best"].Billions`
- `big["balanced"].Billions >= 20`
- `Advisor.Estimate(big["best"]) <= 24*gb`
- `cpu["best"].Billions <= 15`
- `cpu["quick"].Billions <= cpu["balanced"].Billions`

(Windows picks: big = quick Qwen3 8B, balanced Mistral Small 3.2 24B, best Qwen3 32B;
cpu = quick Qwen3 4B, balanced Qwen3 4B, best Qwen3 8B.)

### 46a. `Settings are recommended for the model and the PC`

With `gb = 1 << 30`, `mistral = Gguf("llama", "", "24B", 131072, 40, 5120, 32, 8, false, true)`,
`qwen = Gguf("qwen3", "", "8B", 40960, 36, 4096, 32, 8, false, true)` (fields: Architecture, Name, SizeLabel, ContextLength, Layers, Embedding, Heads, KvHeads,
HasPooling, HasChatTemplate), all hold:

- `Tune(14_300_000_000, mistral, 900_000_000, gpu: true, 24*gb, 64*gb) == (32768, 999, true)`
- `Tune(14_300_000_000, mistral, 900_000_000, gpu: false, 0, 16*gb) == (4096, null, false)`
- `Tune(5_400_000_000, qwen, 0, gpu: true, 8*gb, 32*gb) == (8192, 999, false)`
- `Tune(5_400_000_000, qwen, 0, gpu: false, 0, 32*gb) == (16384, null, false)`
- `Tune(5_400_000_000, null, 0, gpu: true, 24*gb, 64*gb) == (65536, 999, false)`
- `Needed(1 << 30, null, 8192, 1 << 20) == (1 << 30) + (1 << 30) / 12 + (700 << 20) + (1 << 20)`

### 47. `A model tuned for code is pointed out`

- `Advisor.Caution("Qwen2.5-Coder-7B-Instruct-Q5_K_M.gguf", info: null)` contains `code`
- `Advisor.Caution("Qwen3-14B-Q4_K_M.gguf", null) == ""`

### Setup before check 48 (`BroughtIn`)

1. Create folder `<temp>/rsn-files-<32 hex>/` holding three files (exact bytes in `imports.json`
   and `import/`):
   - `notes.txt`: `Call with the harbor clerk: the dredging bid was reopened twice before Acme Builders won it.` (UTF-8, no BOM, no newline)
   - `tip.eml`: the CRLF email in `import/tip.eml` (quoted-printable body with a soft line break,
     subject `=?UTF-8?Q?Harbor_contract_=E2=80=94_minutes?=`)
   - `memo.docx`: generated, not copied: a ZIP archive with exactly one entry, `word/document.xml`,
     whose content is `import/memo.docx.document.xml` (UTF-8, no BOM). No `[Content_Types].xml`
     and no `docProps/core.xml`, so the title falls back to the file name `memo`.
2. `first = Imports.Bring(db, [folder], confidential: true, readers with no OCR or speech, no-op progress)`
3. `again = Imports.Bring(db, [folder], true, …)` (same arguments)
4. `mail = first` result whose path ends with `.eml`

### 48. `Files are brought in once: text, email and Word documents`

- exactly **3** results in `first` have `Added == true`
- every result in `again` has `Added == false` and `Source > 0` (recognised by SHA-256 fingerprint)
- `mail` exists, and `db.ArticleById(mail.Source)` exists with Title containing
  `Harbor contract — minutes` (U+2014) and Body containing `4 to 3`.

### 49. `Brought-in files are confidential and searchable`

- `db.IsConfidential(r.Source)` for every added result in `first`
- `db.Search("performance bond", null, "sources", default narrow)` is not empty.

### 50. `Backups describe and verify themselves`

Operation: `about = Backup.Create(db, <temp>/rsn-backup-<32 hex>.zip, no-op progress)`.

- `Backup.Inspect(backup).Sources == about.Sources` and `about.Sources > 0`
  (Inspect verifies every checksum; 10 sources in the Windows run).

### 51. `A backup restores the whole memory on another PC`

Operations: create the empty folder `<temp>/rsn-restore-<32 hex>/`; `Backup.Stage(restoreRoot, backup)`;
`kept = Backup.ApplyPending(restoreRoot)`; open a second desk at `restoreRoot`.

- `kept` is non-empty (the path of the `before-restore-<yyyyMMdd-HHmmss>` folder)
- the restored desk's `Articles().Count == about.Sources`
- the restored desk's `Search("performance bond", null, "sources", default)` is not empty.

Close the restored desk, then delete the files folder, the backup zip and the restore folder.

### Live modes run here (section 4), then:

### 52. `The relation tree keeps every old relation and places the new ones`

No setup. True when all of:
- every key of `Facts.Common` is a relation (`Ontology.Get`);
- `Phrase("paid") == "paid"`, `Phrase("works_for") == "works or worked for"`;
- `Family("lobbied") == "money"`, `Family("regulates") == "power"`, `Family("knew_of") == "warning"`;
- at least 250 relations, exactly 29 families, and every non-empty parent is a relation key;
- `Top("awarded_contract_to") == "favor"`, `Top("paid") == "money"`, `Top("nonsense") == "other"`;
- `Under("bribed", "money")` and not `Under("paid", "favor")`;
- `Fine("Organization/Shell Company", "organization") == "organization/shell company"`,
  `Fine("asset/vessel", "thing") == "asset/vessel"`, `Fine("asset/spaceship", "thing") == "asset"`,
  `Fine("person/lobbyist", "organization") == ""`, `Fine("", "person") == ""`.

### 53. `Relations in a source's own words find their place`

`Map(wording, family)` gives the key for every row:

| Wording | Family | Key |
|---|---|---|
| `steered the deal to` | `favor` | `awarded_contract_to` |
| `Was told about` | `knowledge` | `knew_of` |
| `went to` | `movement` | `travelled_to` |
| `went to` | `education` | `studied_at` |
| `went to` | (empty) | `studied_at` |
| `has allegedly wired money to` | `money` | `transferred_to` |
| `is the brother-in-law of` | `kinship` | `in_law_of` |
| `Sits on the board of` | (empty) | `board_member_of` |
| `did something unusual with` | `money` | `money` |
| (empty) | `harm` | `harm` |
| `paid` | (empty) | `paid` |
| `awarded_contract_to` | (empty) | `awarded_contract_to` |
| `zzz` | `nonsense` | `other` |

### 54. `Facts keep how sure the source is, sums, roles, places and end dates`

1. `deal = db.Keep("Harbor deal", "https://records.example/harbor-deal", "Kestrel Holdings, a shell company, wired $2 million to Marlow Dredging in May 2021, prosecutors allege. Ann Pike served as chair of the Harbor Authority from 2016 to 2022 in Port Ellis.", "2021-06-01")`
2. `stored = Facts.Store(db, deal, [A, B])` with (fields not listed are `""`, Modality `stated`):
   - A: Subject `Kestrel Holdings` (organization), Relation `wired money to`, Object `Marlow Dredging` (organization), Date `2021-05`, Quote `Kestrel Holdings, a shell company, wired $2 million to Marlow Dredging in May 2021, prosecutors allege.`, SubjectType `organization/shell company`, Family `money`, ObjectType `organization/company`, Amount `$2 million`, Modality `alleged`;
   - B: Subject `Ann Pike` (person), Relation `served as chair of`, Object `Harbor Authority` (organization), Date `2016`, Quote `Ann Pike served as chair of the Harbor Authority from 2016 to 2022 in Port Ellis.`, SubjectType `person/official`, Family `governance`, Until `2022`, Role `chair`, Place `Port Ellis`.
3. `wire` / `chair` = the fact of `db.FactsFrom([deal.Id])` whose SubjectName is `Kestrel Holdings` / `Ann Pike`.

- `stored == 2`, both found;
- wire: Relation `transferred_to`, Modality `alleged`, Amount `$2 million`, Phrase `wired money to`,
  Sentence `Kestrel Holdings transferred money to Marlow Dredging (2021-05) [alleged]`;
- chair: Relation `chairs`, Role `chair`, Place `Port Ellis`, Until `2022`, Date `2016`, Modality
  `stated`, Sentence `Ann Pike chairs Harbor Authority (2016)`;
- `db.Fine(wire.Subject) == "organization/shell company"`, `db.Fine(wire.Object) == "organization/company"`,
  `db.Fine(chair.Subject) == "person/official"`.

### 55. `Facts that did not happen join nothing`

1. `minutes = db.Keep("Meeting minutes", "https://records.example/no-meeting", "Ann Pike did not meet Kestrel Holdings in 2021, the minutes show.", "2021-07-01")`
2. `Facts.Store(db, minutes, [C])`, C: Subject `Ann Pike` (person), Relation `met`, Object `Kestrel Holdings` (organization), Date `2021`, Quote `Ann Pike did not meet Kestrel Holdings in 2021, the minutes show.`, Family `contact`, Modality `not`.
3. `never` = the first of `db.FactsFrom([minutes.Id])`; `usable = Connections.Usable(db)`.

- `never` exists, Modality `not`, Relation `met_with`, Sentence `Ann Pike met with Kestrel Holdings (2021) [did not happen]`;
- `usable` holds no fact with never's id, and holds check 54's `wire`.

### 56. `Identifiers are read exactly from text`

`Identifiers.Read(text)` with text = the concatenation of:

```
Write to Tips@Kestrel-Holdings.com or call +44 20 7946 0958. The US desk is on (212) 555-0187. 
See https://www.kestrel-holdings.com/about and marlowdredging.co.uk. LEI 5493001KJTIIGC8Y1R12; 
IBAN GB82 WEST 1234 5698 7654 32, not GB00 WEST 1234 5698 7654 32. The tanker IMO 9074729, not IMO 1234568. 
EIN 12-3456789, company number 01234567. Payments went to 0x52908400098527886E0F7030069857D2E4169EE7 
and bc1qar0srrr7xfkvy5l643lydnw9re59gtzzwf5mdq in 2019.
```

(every line but the last ends with one space, and the lines are joined with nothing between them), as
`{Kind} {Value}` lines, is exactly:

```
company number 01234567
crypto wallet 0x52908400098527886e0f7030069857d2e4169ee7
crypto wallet bc1qar0srrr7xfkvy5l643lydnw9re59gtzzwf5mdq
email tips@kestrel-holdings.com
iban GB82WEST12345698765432
lei 5493001KJTIIGC8Y1R12
phone +12125550187
phone +442079460958
tax number 12-3456789
vessel imo 9074729
web domain kestrel-holdings.com
web domain marlowdredging.co.uk
```

### 57. `Sources are scanned for identifiers once`

1. `filing = db.Keep("Kestrel filing", "https://records.example/kestrel-filing", "Kestrel Holdings (company number 01234567) lists tips@kestrel-holdings.com.", "2021-08-01")`
2. `again` = the same `Keep` call again.
3. `mentioned = db.Mentions(filing.Id)` as `{Kind} {Value}`; `sharing = db.SourcesMentioning("email", "tips@kestrel-holdings.com")`.
4. `db.Forget(filing.Id)`.

- `again.Id == filing.Id`;
- `mentioned` is exactly `company number 01234567`, `email tips@kestrel-holdings.com`, `web domain kestrel-holdings.com`;
- `sharing` is exactly `[filing.Id]`, and after step 4 `db.SourcesMentioning("email", "tips@kestrel-holdings.com")` is empty.

### 57a. `Unnamed people stay apart, and misspellings and pictures are read from what the desk keeps`

On a desk of its own, in a new temporary folder (deleted afterwards), so nothing reaches the checks
after it. `U` = `an unnamed senior official at the Northbrook Water Authority`, `W` = `Northbrook
Water Authority`; `Official(quote)` = Found(`U`, person, `works for`, `W`, organization, `2026-01`,
quote, Family `employment`, Role `senior official`).

1. Keep three sources:
   - `memo`: `Water memo`, `https://nbwater.example/memo-1`, `A senior official at the Northbrook Water Authority, who asked not to be named, said the report was pulled. Marcus Hale leads the Northbrook Water Authority. Staff will recieve bids.`, `2026-01-10`;
   - `brief`: `Water brief`, `https://courier.example/brief`, `A senior official at the Northbrook Water Authority said the vote was close.`, `2026-01-12`;
   - `note`: `Water note`, `https://pelican.example/note`, `A senior official at the Northbrook Water Authority, speaking on condition of anonymity, confirmed the award. Maintainance is seperate.`, `2026-01-15`.
2. `Facts.Store` into `memo`: `Official` of its first sentence, and Found(`Marcus Hale`, person, `leads`, `W`, organization, ``, its second sentence, Family `governance`). Into `brief`: `Official` of its sentence. Into `note`: `Official` of its first sentence.
3. `m`, `n` = the facts from `memo` and from `note` whose subject name is `U`. Read `db.Misspelt()` and `db.SourcesMisspelling("seperate")`, then `Forget(note)`.
4. Save a draft case from `memo`, `Water memo` / `An official spoke.` / one claim `The report was pulled.` quoting `said the report was pulled` / `Who pulled it?`. Write three files of the bytes `1 2 3` in the folder (`one.jpg`, `two.jpg`, `other.jpg`). Add the figures `Marcus Hale` (person), `W` (organization) and `Nobody Known` (person), and set their pictures to those files, in that order, as the editor's.
5. `portraits` = `db.Portraits()` as `{party name} {sha} {page}`, in ordinal order.

- the stores add 2, 0 (no word says the name is kept back) and 1 facts;
- `m` and `n` exist and have different subjects (an unnamed person is one party only within a source);
- `m`'s subject's finer kind is `person/unnamed`, and `Resolve(U, person, memo)` is `m`'s subject again;
- `Misspelt()` holds `memo` → `[recieve]` and `note` → `[maintainance, seperate]`;
- the sources misspelling `seperate` were `[note]`, and after the `Forget` there are none;
- `portraits` is exactly `Marcus Hale {sha} ` and `Northbrook Water Authority {sha} ` (`Nobody Known` is no party), where `{sha}` is `039058c6f2c0cb492c533b0a4d14ef77cc0f78abccced5287d84a1a2011cfb81`.

### 3a. Pattern checks

After check 57a, one check per pattern that names a fixture, in the order of
`shared/patterns/index.json` and then file order (`shared/spec/patterns.md` §8). Each runs the
pattern alone on its fixture in `shared/fixtures/patterns/` and passes when the links match the
fixture's `expect` exactly (count, and in order signature, title and score). Its name is
`Pattern <id>`. They start, in order:

- `Pattern path.chain`
- `Pattern timing.money-then-favor`
- `Pattern timing.warned-then-acted`
- `Pattern timing.knew-then-acted`
- `Pattern timing.revolving-door`
- `Pattern elsewhere.other-sources`

and go on with every pattern of the seed library (phase 4), file by file in index order, then the
13 network measures (`Pattern net.cut-point` … `Pattern net.coverage-gap`) and `Pattern
shape.unusual` (phase 5), then the patterns of the packs that come with the app, pack by pack in
`shared/packs/index.json` order (`Pattern shells.staffless-winner` … `Pattern
media-and-influence.same-script`), each on its fixture in the pack's `fixtures/patterns/` (`packs.md`
§1), 297 lines in all. The list is the pattern files themselves; no port lists them in code.

Checks 26-29 run through the same engine: `Connections.Find` is every set of
`shared/patterns/index.json` run on the case (`patterns.md` §1), after the packs' (`packs.md` §4).

### 3b. Breaker checks

After the pattern checks, one check per breaker in the order of `shared/breakers/index.json` and
then file order, named `Breaker <id>`: it runs the breaker alone on each link of
`shared/fixtures/breakers/<id>.json` and passes when the lines it writes equal the fixture's
`expect` for every link (`breakers.md` §7). A breaker without a fixture stops the run. About 100
lines, from `Breaker id.single-word-name` to `Breaker industry.trade-association`, then the breakers of
the packs that come with the app, pack by pack, each on `fixtures/breakers/<id>.json` in its pack
(`Breaker shells.has-staff` … `Breaker media-and-influence.agency-copy`, 21 lines).

### 3c. Weighing on a desk

Data (on the check desk, after 3b):

1. `grant = db.Keep("Port grant record", "https://records.example/port-grant", "Tern Logistics donated $40,000 to Friends of Orrin Marsh in April 2021.", "2021-05-01")`
2. `minutes = db.Keep("Port council minutes", "https://council.example/minutes-2022", "Orrin Marsh chairs the Port Council. The Port Council awarded Tern Logistics a berth contract in January 2022. Orrin Marsh leads Friends of Orrin Marsh.", "2022-02-01")`
3. `column = db.Keep("Dock talk", "https://news.example/opinion/dock-talk", "Tern Logistics donated to Friends of Orrin Marsh in April 2021, and look what happened.", "2022-03-01")`
4. Record facts (`Facts.Store` with record facts): from `grant`, `(Tern Logistics, organization, donated_to, Friends of Orrin Marsh, organization, "2021-04", <grant body>)`; from `minutes`, `(Orrin Marsh, person, leads, Port Council, organization, "2019", "Orrin Marsh chairs the Port Council.")`, `(Port Council, organization, contracted_with, Tern Logistics, organization, "2022-01", "The Port Council awarded Tern Logistics a berth contract in January 2022.")`, `(Orrin Marsh, person, leads, Friends of Orrin Marsh, organization, "", "Orrin Marsh leads Friends of Orrin Marsh.")`; from `column`, `(Tern Logistics, organization, donated_to, Friends of Orrin Marsh, organization, "2021-04", <column body>)`.
5. A case `("Port berth", "A shipper gave to a council chair's group.", [("Donation", grant.Id, "Tern Logistics donated $40,000")], "Was the berth connected?")` with model `fixture` and sources `[grant]`; `AddCaseSources(case, [grant.Id])`; figures `Tern Logistics` (organization, Donor) and `Orrin Marsh` (person, Chair).

`Timed(links, source)` = the first link with pattern `timing.money-then-favor` one of whose facts
is the `donated_to` fact from `source`.

#### `Links carry strength, confidence and the case for and against them`

`found = Connections.Find(db, case)`; `plain = Timed(found, grant)`; `opinion = Timed(found, column)`;
`db.SaveLinks(case, found)`; `stored = Timed(db.Links(case), grant)`.

- `plain`, `opinion` and `stored` exist; `0 < plain.Strength ≤ 1`;
- `plain.Confidence > opinion.Confidence` and `plain.Confidence < 1`;
- `plain.Support` has the line `2 independent sources` and a line ending in `: also in 1 other source`;
- `opinion.Against` has the line `src.opinion<TAB>Dock talk is opinion, not reporting.`, and `plain.Against` has no `src.opinion` line;
- `stored` has the same Confidence, Strength, Support and Against as `plain`.

#### `Editors' reasons for dismissing teach the finder`

`db.JudgeLink(<Timed(db.Links(case), column).Id>, "dismissed", "identity")`;
`again = Timed(Connections.Find(db, case), grant)`; then `db.JudgeLink(stored.Id, "dismissed", "not a reason")`
and read its reason; then `db.JudgeLink(stored.Id, "new")`.

- the dismissed link's Reason is `identity`; the unknown reason was stored as `''`; after the last step the reason is `''`;
- `again.Confidence < plain.Confidence`;
- `again.Against` has the lines `ruling.reason<TAB>An editor dismissed a link between Tern Logistics and Friends of Orrin Marsh and Port Council: Same name, different party.` and `ruling.record<TAB>Editors dismissed 1 of 1 links like this`.

#### `No more than 60 links show, shared out across the sets`

No desk. `sets` = 24 lists of links, list `i` holding links with signatures `s{i}:0` … `s{i}:4`
(kind `timing`, no facts, score 1), except list 1, which holds only `s1:0`.
`kept = Connections.Capped(sets)`.

- `kept` has 60 links; their signatures in order are, for each list `i` from 0 to 23, `s{i}:0` …
  up to `s{i}:{n-1}`, with `n` = 1 for list 1, 3 for lists 0 and 2 to 13, and 2 for lists 14 to 23.

#### `An unusual shape is found without a pattern for it`

No desk. The facts, case and board of `shared/fixtures/patterns/shape.unusual.json` (source titles
`source {id}`, no finer kinds); `sets = Connections.RunSets(<every set of the index>, context)`
without breakers.

- the index's last set is one pattern with operator `shape`;
- the last list's first link has the facts 1, 2 and 3 (in any order);
- no link of any other list holds all of 1, 2 and 3.

#### `An editor names a shape, and the library runs it first`

On the "Port berth" case of the checks above: `link` = the first of `db.Links(case)` with pattern
`timing.money-then-favor`; `id = db.NamePattern(link.Id, "Berth for {donations}!")`;
`taken = db.NamePattern(link.Id, "berth for donations")`; `empty = db.NamePattern(link.Id, " !! ")`;
`found = Connections.Find(db, case)`.

- `id` is `named.berth-for-donations`; `taken` and `empty` are `""`; `db.NamedPatterns()` has 1;
- `found`'s first link has pattern `id`, kind `chain`, the same facts as `link` (in any order) and
  a title starting `Berth for donations!: Tern Logistics donated to Friends of Orrin Marsh; Port
  Council had a contract with Tern Logistics`;
- exactly 2 links of `found` have pattern `id` (the grant's donation and the column's).

#### `A domain pack written as data alone finds its cases`

On the "Port berth" case. `SamplePack(name)` writes every file of `shared/fixtures/packs/<name>/`
(with its folders) to a new folder `rsn-domain-pack-<32 hex>` and returns it.
`folder = SamplePack("harbour")`; `pack = db.ImportPack(folder)`, then the folder is deleted;
`copy` = `<desk root>/packs/harbour`; `imported = db.ImportedPacks()`; `found` = the links of
`Connections.Find(db, case)` with pattern `harbour.donor-contractor`; `db.RemovePack("harbour")`;
`after = Connections.Find(db, case)`.

- `pack.Id` is `harbour`; `copy` holds `pack.json`, `patterns.json` and
  `fixtures/patterns/harbour.donor-contractor.json`, and not `notes.txt.json`;
- `imported` has 1 pack, author `Harbour Desk`, version `2`;
- `found` has 2 links, each titled `Tern Logistics gave to Friends of Orrin Marsh (2021-04), then won
  a contract from Port Council (2022-01)`;
- no link of `after` has that pattern, `copy` is gone and `db.ImportedPacks()` is empty.

#### `A pack that would run code or break a rule is refused`

The folders `SamplePack` gives for `bad-reserved`, `bad-code`, `bad-path` and `bad-prefix`, and one
holding the files of the first pack that comes with the app (`shells`), each given to
`db.ImportPack`; then every folder is deleted.

- all 5 are refused (`InvalidDataException`, or the port's equivalent);
- `db.ImportedPacks()` is empty and `<desk root>/packs/bad-code` does not exist;
- the packs that come with the app are the 21 of `shared/packs/index.json`, in its order: `shells`, `public-contracts`, `campaign-money`, `lobbying-and-influence`, `charities-and-nonprofits`, `markets`, `buyouts`, `digital-currency`, `sanctions-and-trade`, `tech-infrastructure`, `data-and-surveillance`, `energy-and-utilities`, `pollution-and-permits`, `land-and-housing`, `farming-and-food`, `drugs-and-devices`, `health-billing`, `work-and-supply-chains`, `policing-and-courts`, `schools-and-universities`, `media-and-influence`.

#### `The newsroom's named patterns travel as a pack`

On the "Port berth" case, after the named-pattern check (one named pattern,
`named.berth-for-donations`). `pack = db.ExportPack(folder, "port-desk", "Port desk", "Port Desk",
"Shapes our editors named.")` with `folder` a new `rsn-domain-pack-<32 hex>`; `imported =
db.ImportPack(folder)`, then the folder is deleted; `found = Connections.Find(db, case)`;
`db.RemovePack("port-desk")`.

- `pack` has 1 set of 1 pattern, id `port-desk.berth-for-donations`, and sources exactly `Patterns
  named by the editors of Port Desk`;
- `imported.Author` is `Port Desk`;
- exactly 2 links of `found` have pattern `port-desk.berth-for-donations`.

#### `Lenses cross every domain, and a case's questions become research steps`

`crossing` = the crossing (`packs.md` §5.2) of every lens and every domain, the packs' that come with
the app included; `added = db.AskLenses(case)`; `again = db.AskLenses(case)`; `asked` = the case's
follow-ups with link 0, in `FollowUps` order.

- `crossing` is 12942; `added` is 8 and `again` is 0;
- `asked`, as `tool|argument|question`, is exactly:
  1. `companies|Tern Logistics|Who really owns Tern Logistics?`
  2. `filings|Friends of Orrin Marsh beneficial owner|Who controls Friends of Orrin Marsh behind its nonprofits and charities structure?`
  3. `donations|Tern Logistics|Whom has Tern Logistics given political money to?`
  4. `web|Friends of Orrin Marsh registered address|Which other nonprofits and charities share Friends of Orrin Marsh's owners, address or agent?`
  5. `ties|Tern Logistics|Who are Tern Logistics' documented partners, relatives and boards?`
  6. `documents|Friends of Orrin Marsh accounts|Where did the money in Friends of Orrin Marsh come from, and where did it go?`
  7. `spending|Tern Logistics|What public money has Tern Logistics received?`
  8. `web|Friends of Orrin Marsh foreign investor|Is there foreign money behind Friends of Orrin Marsh?`

#### Harvested schemes

After the lens check, on the same desk. For each fixture of `shared/fixtures/harvest/` (`harvest.md`
§9), by file name in ordinal order, `t = Harvest.Read(answer)`, then `a = db.Keep(title, url, text,
date)` and `db.AddHarvest(a.Id, t)`. Then one PASS line per fixture, `Harvest <name>` (§9 of
`harvest.md`): `Harvest kickbacks-paving-a`, `Harvest kickbacks-paving-b`, `Harvest shell-vendor`,
`Harvest single-act`, `Harvest straw-donors`. `library = db.HarvestLibrary()`.

#### `Harvested templates of one shape merge and count their cases`

- `db.Harvests()` has 4, and every fixture's source is `Harvested`;
- `library` is exactly `harvest.kickbacks-for-county-paving-contracts`,
  `harvest.hidden-ownership-of-a-supplier-by-a-purchasing-official`,
  `harvest.straw-donors-reimbursed-by-an-employer`;
- the first has count 2, sources the two kickback fixtures' in order, outcomes
  `convicted=1,pleaded=1`, 3 flags and 2 texts for how it was caught.

#### `A harvested scheme finds its twin in a case`

`Twin(award, paid)`: a context (`Connections.Context`, case sources 1 and 2, no board) of the facts
`1: Dunmore City (organization) awarded_contract_to Kell Builders (organization), date award, source 1`,
`2: Kell Builders (organization) paid Ray Ashe (person), date paid, source 1` and
`3: Ray Ashe (person) works_for Dunmore City (organization), no date, source 2` (parties 1, 2, 3;
status `found`); `RunSets([Harvest.Set(library)])`; the first link with pattern
`harvest.kickbacks-for-county-paving-contracts`, or none.

- `Twin("2022-01", "2022-03")` has facts 1, 2, 3 and the title `Kickbacks for county paving
  contracts (2 cases on the record): Dunmore City awarded a contract to Kell Builders; Kell Builders
  paid Ray Ashe; Ray Ashe works or worked for Dunmore City`;
- `Twin("2022-03", "2022-01")` is none: the same acts in the other order are not the scheme.

#### `Only the public record of enforcement is harvested`

`Harvest.IsRecord` is true for `https://www.justice.gov/opa/pr/x`, `https://oig.hhs.gov/fraud/x` and
`https://sec.gov/x`, and false for `https://justice.gov.example/x`, `https://notjustice.gov/x`,
`https://records.example/press/x` and `not a url`.

#### `Harvested schemes travel as a pack that names their cases`

`pack = db.ExportHarvest(folder, "harvest-desk", "Harvested schemes", "Harvest Desk", "Schemes from
the public record.")` with `folder` a new `rsn-domain-pack-<32 hex>`; `imported =
db.ImportPack(folder)`; `db.RemovePack("harvest-desk")`; the folder is deleted.

- `pack` has 1 set, its pattern ids `harvest-desk.` and each scheme id of `library` without
  `harvest.`, in order;
- `pack.Sources` has 4, the first `<first fixture's title> (<its url>)`;
- `imported.Id` is `harvest-desk`.

#### Predicted ties, brainstormed ideas and learned patterns

After the harvest checks, on the same desk. One PASS line per fixture (`learn.md` §5): `Predict
harbor`, `Predict hub`, `Brainstorm harbor`.

#### `An accepted link becomes a pattern that finds its twin in another case`

On the "Port berth" case: `link` = the first of `db.Links(case)` with pattern
`timing.money-then-favor`; `db.JudgeLink(link.Id, "accepted")`; `learned = db.LearnedPatterns()`;
`same` = the links of `Connections.Find(db, case)` whose pattern starts `learned.`. Then:

1. `gift = db.Keep("Dock fund record", "https://records.example/dock-fund", "Gannet Shipping donated $25,000 to Friends of Ivo Lund in March 2020.", "2020-04-01")`
2. `board = db.Keep("Dock board minutes", "https://board.example/minutes-2021", "Ivo Lund chairs the Dock Board. The Dock Board contracted with Gannet Shipping in May 2021.", "2021-06-01")`
3. Record facts: from `gift`, `(Gannet Shipping, organization, donated_to, Friends of Ivo Lund, organization, "2020-03", <gift body>)`; from `board`, `(Ivo Lund, person, leads, Dock Board, organization, "2018", "Ivo Lund chairs the Dock Board.")`, `(Dock Board, organization, contracted_with, Gannet Shipping, organization, "2021-05", "The Dock Board contracted with Gannet Shipping in May 2021.")`, `(Ivo Lund, person, leads, Friends of Ivo Lund, organization, "", "Ivo Lund chairs the Dock Board.")`.
4. A case `dock` = `("Dock board", "A shipper gave to a board chair's group.", [("Donation", gift.Id, "Gannet Shipping donated $25,000")], "Was the contract connected?")` with model `fixture` and sources `[gift]`; `AddCaseSources(dock, [gift.Id])`.

`twins` = the links of `Connections.Find(db, dock)` with pattern `learned.timing-money-then-favor`;
`twice = db.Learn(link.Id)`; then `db.JudgeLink(link.Id, "new")`.

- `learned` has 1, id `learned.timing-money-then-favor`; `same` is empty; `twice` is `""`;
- `twins` has 1, titled `Like a connection editors accepted: Gannet Shipping donated to Friends of
  Ivo Lund; Dock Board had a contract with Gannet Shipping`;
- `db.LearnedPatterns()` is then empty.

#### `Predicted ties become research steps`

`added = db.PredictTies(dock)`; `again = db.PredictTies(dock)`; `asked` = the follow-ups of `dock`
added by them, in `FollowUps` order, as `tool|argument|question`.

- `added` is 2 and `again` is 0;
- `asked` is exactly:
  1. `web|Friends of Ivo Lund Dock Board|Is there a tie between Friends of Ivo Lund and Dock Board (2018–2021)? Both are tied to Gannet Shipping and Ivo Lund.`
  2. `web|Gannet Shipping Ivo Lund|Is there a tie between Gannet Shipping and Ivo Lund (2018–2021)? Both are tied to Dock Board and Friends of Ivo Lund.`

#### `Brainstormed ideas reach the board only when the facts bear them out`

`thought` = two ideas: `("The shipper gave to the chair's group and won a contract.", [(Gannet
Shipping, donated to, Friends of Ivo Lund), (Dock Board, contracted with, Gannet Shipping)], "Did
the chair vote on the contract?", documents, "Dock Board vote Gannet Shipping")` and `("The chair
owns part of the shipper.", [(Ivo Lund, owns, Gannet Shipping)], "Does Ivo Lund own shares in
Gannet Shipping?", companies, "Gannet Shipping")`. `steps = db.AddIdeas(dock, thought)`; `again =
db.AddIdeas(dock, thought)`; `shown` = the links of `Connections.Find(db, dock)` with pattern
`brainstorm`.

- `steps` is 1, `again` is 0, and `db.Ideas(dock)` has 2;
- `shown` has 1, titled `Imagined, then found on the record: The shipper gave to the chair's group
  and won a contract.`, with 2 facts;
- `dock` has a follow-up with question `Does Ivo Lund own shares in Gannet Shipping?` and tool
  `companies`.

#### Hypotheses

After the learn checks, on the same desk. One PASS line per fixture (`stories.md` §8): `Story
harbor`. Then `db.SaveLinks(dock, Connections.Find(db, dock))` and `hypotheses = db.Hypotheses(dock)`;
`first` = the first.

#### `Connections that share parties and fit in time become hypotheses`

- `hypotheses` has 1; `first` rests on 6 links, its score is `1.772`, and its account is
  `Friends of Ivo Lund and Dock Board: 6 connections, 2018–2021. Strongest: Gannet Shipping
  donated to Friends of Ivo Lund (2020-03), then Dock Board had a contract with Gannet Shipping
  (2021-05)`;
- `Stories.Brief(first, {})` starts `Account: <account>\nFacts:\n- `.

#### `A watched hypothesis says when it grows stronger or weaker`

`db.WatchHypothesis(dock, first.Key)`; `quiet = db.Rewatch(dock)`; the link of `first` with the
lowest score (the first such) is dismissed, `weaker = db.Rewatch(dock)`; it is made new again,
`stronger = db.Rewatch(dock)`; `db.UnwatchHypothesis(dock, first.Key)`.

- `quiet` is empty; `weaker` is `(first.Key, weaker, 1.772, 1.662)`; `stronger` is one change,
  `stronger`, back to `1.772`; a further `Rewatch` is empty.

#### `The sceptic's doubts become research steps, never facts`

`doubts` = `("The contract may have been the lowest bid.", "Was Gannet Shipping the lowest bid for
the Dock Board contract?", documents, "Dock Board Gannet Shipping bids")` and `("Ivo Lund may have
stood aside.", "Did Ivo Lund vote on the Gannet Shipping contract?", government, "Ivo Lund Dock
Board vote 2021")`. `db.AddDoubts(dock, first.Key, doubts)` gives 2 and a second time 0;
`Doubted(dock, first.Key)` and not `Doubted(dock, "h:0")`; the number of facts is unchanged.

#### `Every hypothesis says what would settle it`

`settled = db.AddSettle(dock, first.Key)`; `steps` = the follow-ups of `dock` with a link.

- `settled` and `steps` are 6, each step's link one of `first`'s;
- the first step asks `Ask Dock Board whether the money from Gannet Shipping was known when the
  decision on Gannet Shipping was taken.`; the sixth is tool `companies`, argument `Friends of Ivo
  Lund`;
- `AddSettle` again, and for `h:0`, gives 0.

#### Layers, filters and why not

After the hypotheses checks, on the same desk. One PASS line per fixture (`board.md` §5): `Why not
harbor`.

#### `Strings take the colour of their layer and the weight of their confidence`

No desk. `F(relation)` = an undated fact `(A, organization, relation, B, organization)`.

- `Layers.All` has 6, and every family of `Ontology.Families` is in exactly one layer;
- `Layers.Of` gives `money` for `paid`, `power` for `awarded_contract_to`, `people` for
  `related_to`, `knowledge` for `knew_of`, `place` for `located_in`, `work` for `works_for` and
  for `nonsense`;
- `Layers.Of([F(works_for), F(paid), F(paid)])` is `money`; `Layers.Of([F(works_for), F(paid)])`
  is `work`;
- `Layers.Width` gives 1.2 for 0, 2.4 for 0.5, 3.6 for 1 and 3.6 for 2.

#### `Filters show only the links an editor asks for`

`links = db.AllLinks(dock)`; `facts` their facts by id; `ivo` the party `Ivo Lund`. With
`LinkFilter` applied to `links`: `shown` (no fields), `weak` (weak), and, each also with weak:
`money` (layer `money`), `party` (party `ivo`), `years` (from 2021 to 2021), `sure` (confidence
0.8), `pattern` (pattern `brainstorm`). Then the first of `shown` is dismissed; `after` (no fields)
and `dismissed` (dismissed) on `db.AllLinks(dock)`; it is made new again.

- `links` has 6, `shown` 1, `weak` 6, `money` 3, `party` 2, `years` 4, `sure` 5, `pattern` 1,
  `after` 0, and `dismissed` 1, the link dismissed.

#### `Connections among 100,000 facts are found in under 8 seconds`

No desk. Facts made by a generator every port writes the same way: `x` an unsigned 64-bit number,
first 1; `R(m)`: `x = x × 6364136223846793005 + 1442695040888963407` (wrapping), then
`(x >> 33) mod m`. With 20,000 parties, for `i` from 1 to 100,000, in this order: `s = 1 +
R(R(20000) + 1)`; `o = 1 + R(20000)`, and `o = s mod 20000 + 1` when it equals `s`; the relation
`Facts.Common[R(29)]`; the year `2005 + R(18)`; the month `1 + R(12)`. The fact has id `i`, subject
`s` named `Party {s}`, object `o` named `Party {o}`, kinds `person, organization, person,
organization, organization, place, thing` by id mod 7, no value, date `{year}-{month, 2 digits}`,
source `1 + (i − 1) / 4` (integer division), quote `q`, status `record` when `i` is a multiple of
3 and `found` otherwise, origin `model`, modality `stated`.

Timed from here: the context of those facts with case sources 1 to 10 and no board (source titles
`source {id}`), evidence of every fact with source `{id, "source {id}", "", "", false}`, no finer
kinds and no rulings; `kept = Connections.Capped(Connections.RunSets(<every set of the index>,
context))`.

- `kept` is not empty, and the time is under 8 seconds. The budget (`connections.md` §11) is 5 seconds on the recommended machine; the check allows 8 because it runs on shared build machines, whose speed varies (Windows ones have taken from 3.8 to just over 5 seconds).

### 58. `Persistent archive`

Operations: close the check desk; open a new desk at the same data root.

- some case has Status `Published` and Notes `Reviewed copies`.

### 58a. `Picture reader settings read the same on every system`

Operations: on the reopened desk set `projector:old.gguf` = `off`, `projector:picked.gguf` = `/models/mmproj-picked.gguf`,
`projector:/Users/ana/Library/Application Support/RedStringNews/models/a.gguf` = `""`,
`projector:C:\Users\ana\models\b.gguf` = `""`, `projector:/home/ana/.local/share/RedStringNews/models/c.gguf` = `""`,
and `projector-format` = `""`; close it; open a new desk at the same data root.

- `Setting("projector:old.gguf", "auto") == ""`; `projector:picked.gguf` is unchanged.
- The `/Users/…` setting is `auto`; the `C:\…` and `/home/…` settings are still `""`.
- `projector-format == "2"`.

### 3d. Source checks (`sources.md`)

After 58a, ten checks of finding, checking and following sources, all offline. `Rows(list)` = each
(Url, Title) as `{Url} {Title}` with trailing spaces trimmed, joined by ` | `.

### 59.1 `Pastes are told apart`

- `Classify("  https://example.com/feed ")` is Url `[https://example.com/feed]`; `Classify("example.com")` is Url `[https://example.com]`.
- `Classify("a.example/x, b.example\na.example/x")` is Many `[https://a.example/x, https://b.example]`.
- `Classify("Northbrook   Water Authority")` is Name `[Northbrook Water Authority]`; `Classify("Acme Corp.")` is Name.
- `Classify("<?xml version=\"1.0\"?><opml version=\"2.0\"></opml>")` is Opml. **Reject** `Classify("   ")`.

### 59.2 `Feeds are found on a page and where they usually are`

`FeedLinks` of this page at `https://www.example.org/news` (line breaks as written):

```html
<html><head><link rel="alternate" type="application/rss+xml" title="News" href="/feed/">
<link rel="alternate" type="application/rss+xml" href="/comments/feed/"><link rel="stylesheet" href="/s.css">
<LINK REL="Alternate" TYPE="application/atom+xml" HREF="https://www.example.org/atom.xml"></head>
<body><a href="https://rss.example.org/rss.xml">RSS</a><a href="/about">About</a>
<a href="https://other.example/feed">Theirs</a><a href='/news/?feed=rss2'>Posts</a><a href="/feed/">Again</a></body></html>
```

- `Rows` is `https://www.example.org/feed/ News | https://www.example.org/atom.xml | https://rss.example.org/rss.xml | https://www.example.org/news/?feed=rss2`.
- `Guesses("https://www.example.org/news?x=1")` joined by spaces is the eight paths of 2.3 after `https://www.example.org`.

### 59.3 `Pages are read for what they are and what to watch`

`Facts` of this page at `https://www.example.org/story/1`:

```html
<html lang="en-GB"><head><title>Ignored | Site</title><meta property="og:title" content="Council &amp; the water deal">
<meta property="og:site_name" content="Northbrook Courier"><meta property="article:published_time" content="2026-03-04T05:00:00-05:00"></head>
<body><article><p>The council voted on Tuesday to award the water contract to Kestrel.</p></article>
<a href="/agendas">Meeting agendas</a><a href="/minutes/2026#top">Minutes</a><a href="/sports">Sports</a>
<a href="https://other.example/agendas">Theirs</a><a href="/story/1">Council</a></body></html>
```

- Title `Council & the water deal`, Site `Northbrook Courier`, Published starts `2026-03-04T10:00:00`, Words 12, IsArticle, Language `en`.
- `Rows(Watch)` is `https://www.example.org/agendas Meeting agendas | https://www.example.org/minutes/2026 Minutes`.
- `Facts("<html><head><title> Northbrook  Village </title></head><body><p>Welcome</p></body></html>", "https://www.example.org/")`: Title `Northbrook Village`, Site `example.org`, not an article, Language and Published empty.
- With `town` = `<a href="/court/calendar">Calendar</a><a href="/sports">Sports</a><a href="/court/calendar">Again</a><a href="/news">Press room</a>` at `https://town.example/`: `Rows(WatchLinks(town, url, WatchWords([])))` is `https://town.example/news Press room`; with the `courts` topic's words it is `https://town.example/court/calendar Calendar | https://town.example/news Press room`.

### 59.4 `Feeds are described: name, site, language and how often`

`now` = 2026-03-05 00:00 UTC. `Describe` of this RSS at `https://courier.example/feed`:

```xml
<rss version="2.0"><channel><title>Northbrook &lt;b&gt;Courier&lt;/b&gt;</title><link>https://courier.example/</link><language>en-us</language>
<item><title>Council approves water contract</title><link>https://courier.example/a</link><pubDate>Tue, 03 Mar 2026 10:00:00 GMT</pubDate></item>
<item><title>School board meets</title><link>/b</link><pubDate>Sun, 01 Mar 2026 10:00:00 GMT</pubDate></item>
<item><title>Undated note</title><link>https://courier.example/c</link></item>
</channel></rss>
```

- Title `Northbrook Courier`, Site `https://courier.example/`, Language `en`, 3 items (the second's URL `https://courier.example/b`), 2 dated, Newest 2026-03-03 10:00 UTC, Oldest 2026-03-01 10:00 UTC, PerDay 1, not stale; stale with `now` 60 days later.
- The Atom feed `<feed xmlns="http://www.w3.org/2005/Atom" xml:lang="fr-FR"><title>Le Fil</title><link rel="self" href="/atom.xml"/><link href="/"/><entry><title>Un</title><link href="https://fil.example/1"/><updated>2026-03-04T00:00:00Z</updated></entry></feed>` at `https://fil.example/atom.xml`: Title `Le Fil`, Site `https://fil.example/`, Language `fr`, 1 dated, PerDay 0.
- `Judge` (no others) of a new candidate for each: the Courier is `proposed`, named `Northbrook Courier`, detail `~1 a day`; Le Fil is `left`, named `Le Fil`, detail `not in English`.
- `Cadence`: 1 → `~1 a day`, 2.5 → `~2 a day`, 0.5 → `~4 a week`, 0.1 → `now and then`, 0 → empty.
- `Plainly`: `evanstonil - RSS` (url `https://city.example/rss.xml`), ` City Feed `, `city.example` and `  ` (url `https://city.example/rss` for the last three, `https://city.example/` for ` City Feed `) are null; ` Feedback and News ` is `Feedback and News`.
- `Patience`: `https://API.gdeltproject.org/api/v2/doc/doc?query=x` → 90, `https://city.example/rss` → 12.

### 59.5 `Copies, changes and feed lists are read`

- `Copies(["Council approves new water contract with Kestrel", "School board meets Tuesday night downtown", "Hi there"], [("Mayor resigns after budget dispute", "Gazette"), ("Council approves new water contract for Kestrel firm", "Courier")])` is (0.5, 2, `Courier`); `Copies(["Hi"], [])` is (0, 0, ``).
- `Changed("a\nb\n c ", "b\nc\nd\n\n d\ne")` is `[d, e]`.
- `Rows(Opml(...))` of `<opml version="2.0"><body><outline text="News"><outline text="Courier" xmlUrl="https://courier.example/feed"/><outline title="Gazette" text="g" xmlUrl=" https://gazette.example/rss "/><outline text="Dup" xmlUrl="https://courier.example/feed"/><outline text="Bad" xmlUrl="ftp://x.example/f"/></outline></body></opml>` is `https://courier.example/feed Courier | https://gazette.example/rss Gazette`. **Reject** `Opml("<html><body></body></html>")` and `Opml("not a list")`.
- `Wire.ChangeUrl("https://x.example/a?b=1", 2026-03-05 14:07 UTC)` is `https://x.example/a?b=1&rsn-change=202603051407`; without a query it adds `?rsn-change=202603051407`.

### 59.6 `Sources keep their kind, name and details`

On a new desk in a new temporary folder (deleted afterwards; it starts with the four default feeds):
`courier` = `AddSource(" https://courier.example/feed ", "feed", " Northbrook Courier ", {site: https://www.courier.example/, country: US, place: Northbrook, scope: local, owner: ""})`;
`search` = `AddSource(Gdelt("\"Northbrook\""), "search", "News mentioning Northbrook", {scope: search})`;
`watch` = `AddSource("https://www.northbrook.example/agendas", "watch", "Northbrook: Agendas", {scope: watch})`;
`again` = `AddSource("https://courier.example/feed", "feed", "Again", {})`; `WatchSeen(watch, "line one\nline two")`.

- `courier`, `search` are ids, `again` is none. The courier row: kind `feed`, name `Northbrook Courier`, enabled, status `Ready`, 4 meta keys with `site` = `https://www.courier.example/`, `Added` parses as a date. The BBC default row: kind `feed`, name, added and seen empty, no meta. The watch row's `Seen` is `line one\nline two`.
- `SourceName`: `Northbrook Courier`; the NPR row → `npr.org`.
- `WriteMeta({why: its own site, owner: "", scope: local, atlas: Q10, place: Zürich})` is `{"scope":"local","place":"Zürich","why":"its own site","atlas":"Q10"}` (non-ASCII written as is); `ReadMeta("{\"scope\":\"wire\",\"n\":3,\"x\":\"y\"}")` has 2 keys with scope `wire`; `ReadMeta("not json")` is empty.
- `IsYours`: true for `https://courier.example/feed`, `http://www.courier.example/feed/`, the same GDELT search, `https://northbrook.example/agendas/`; false for `https://courier.example/other` and `Gdelt("\"Glenview\"")`.
- `FollowsHost`: true for `courier.example`, `WWW.courier.example`, `npr.org`; false for `northbrook.example` (a watch) and `api.gdeltproject.org` (a search).

### 59.7 `The wire's mix shows what is thin`

Then pause the BBC row. `Mix(Feeds())` as `Legend` lines joined by `, ` is `1 local, 0 regional, 3 national and world, 0 wire, 1 records and searches, 1 watches and documents`; `Thin` of it is `regional`; `Thin` with every part 1 is empty, with every part 0 is `local`.

### 59.8 `The atlas proposes local, regional, national and wire outlets`

`Atlas.Read(outlets, "iso\tname\nDE\tGermany\nFR\tFrance\nUS\tUnited States\n")` where `outlets` is a header row and these tab-separated rows (empty fields between tabs; `Q20` has 3 fields; `Q10`, `Q21`, `Q22` have 13):

| id | name | site | lat | lon | place | country | languages | kind | owner | links | located | feed |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Q10 | Northbrook Courier | https://courier.example/ | 42.1275 | -87.8290 | Northbrook | US | en | paper | Courier Group | 2 | published | https://courier.example/rss |
| Q11 | Northbrook Online | https://nbonline.example/ | 42.13 | -87.83 | Northbrook | US | | online | | 0 | | |
| Q12 | WNBK Radio | https://wnbk.example/ | 42.12 | -87.84 | Northbrook | US | en | broadcast | | 1 | | |
| Q13 | Glenview Gazette | https://gazette.example/ | 42.07 | -87.79 | Glenview | US | en | paper | courier group | 1 | | |
| Q14 | Milwaukee Journal | https://journal.example/ | 43.0389 | -87.9065 | Milwaukee | US | en | paper | | 12 | | |
| Q15 | Le Quotidien | https://quotidien.example/ | 48.85 | 2.35 | Paris | FR | fr | paper | | 60 | | |
| Q16 | National Daily | https://national.example/ | | | Capital | US | en | paper | | 30 | | |
| Q17 | Small National | https://small.example/ | | | | US | en | paper | | 5 | | |
| Q18 | US Wire | https://wire.example/ | | | | US | en | wire | | 20 | | |
| Q19 | Semanal | https://semanal.example/ | 42.128 | -87.829 | Northbrook | US | es | paper | | 3 | | |
| Q20 | Short row | https://short.example/ | | | | | | | | | | |
| Q21 | Headquartered Here | https://hq.example/ | 42.1275 | -87.8290 | Northbrook | US | en | online | | 9 | headquarters | not a feed |
| Q22 | Northbrook Movies | https://movies.example/ | 42.1275 | -87.8290 | Northbrook | US | en | channel | | 1 | published | |

`places = MakePlaces(outlets, countries)`, `northbrook` = its Northbrook entry.

- 12 outlets (Q20 skipped); Q10 located `published`, feed `https://courier.example/rss`, covers; Q11 located and feed empty, covers; Q21 feed empty (not http), does not cover; Q22 does not cover; Q16 has no coordinates.
- `northbrook` is US, 42.1275, -87.829, 6 outlets. Places as `{name} {country} {outlets}` joined by ` | `: `Northbrook US 6 | Glenview US 1 | Milwaukee US 1 | Paris FR 1 | France FR 1 | United States US 11`.
- `FindPlaces(places, "north")` is `[Northbrook]`; `"an"` is `[France]`; `"  "` is empty.
- `Distance(42.1275, -87.829, 43.0389, -87.9065)` is between 100 and 103.
- `Propose(outlets, [northbrook], ["en"])` as `{id}:{scope}`: `Q10:local Q11:local Q12:local Q14:regional Q16:national Q21:national Q18:wire` (Q13 shares Q10's owner; Q19 is Spanish; Q21 and Q22 do not cover); the regional pick's distance is over 100, the national and wire ones have none.
- With no languages: `Q10 Q19 Q11 Q12 Q14 Q16 Q21 Q18`. For the France entry with `["fr"]`: `Q15:national`.
- `OwnSite` is true for `https://news.example/` and `https://www.bbc.co.uk/radiokent/`, false for `https://archive.example/papers/19132`, `http://lists.example/ethnic.HTM`, `https://news.example/?id=4` and `not a url`.

### 59.9 `Records and searches are planned for a beat and a name`

- `Plans([northbrook], topics contracts and courts)` as `{kind} {name}`: `search News mentioning Northbrook | records Federal Register: General Services Administration | records Federal Register: Small Business Administration | records Federal Register: Justice Department | records Court opinions mentioning Northbrook`; the search URL ends `query=%22Northbrook%22%20%28contract%20OR%20procurement%20OR%20bid%20OR%20tender%20OR%20no-bid%20OR%20court%29` (full URL as 3.5); the second is `…documents.rss?conditions%5Bagencies%5D%5B%5D=general-services-administration`; the last is `https://www.courtlistener.com/feed/search/?type=o&q=%22Northbrook%22`; scopes `search`/`records`, why `worldwide news search`.
- `Plans([London GB 51.5072 -0.1276], [courts])` names: `News mentioning London | GOV.UK: Courts`, the second `https://www.gov.uk/search/news-and-communications.atom?keywords=courts`.
- `Plans([the United States entry], [])` is one plan whose URL ends `query=%22United%20States%22`.
- `NamePlans("Kestrel Holdings", "0001234567", "")` names: `News mentioning Kestrel Holdings | Federal Register mentions of Kestrel Holdings | Court opinions mentioning Kestrel Holdings | SEC filings by Kestrel Holdings`; the second URL `https://www.federalregister.gov/api/v1/documents.rss?conditions%5Bterm%5D=%22Kestrel%20Holdings%22`; the fourth needs a contact (why `Add an SEC contact in Settings to follow filings`) with URL `https://www.sec.gov/cgi-bin/browse-edgar?action=getcompany&CIK=0001234567&type=&dateb=&owner=include&count=40&output=atom`.
- `NamePlans("Kestrel", "", "desk@example.org")` has 3 plans, the third `https://www.courtlistener.com/feed/search/?type=o&q=Kestrel`.

### 59.10 `The atlas ships with the app`

The embedded atlas: more than 10,000 outlets, each site starting `http` and each kind one of the six;
more than 150 countries; `Home("us")` is the country entry `United States`; topic keys in order
`local-government,contracts,courts,environment,health,labor,elections,education,policing,housing,business,technology,transport,energy`.

### 3e. Score checks (`scores.md`)

Run after §59. `now` = `2026-06-15T12:00:00Z`, offset zero. `A(id, feed, date, title)` is an
`Article(id, title, "https://f{feed}.example/{id}", "", date)` with `Feed = feed`;
`F(id, kind, name)` is a `Feed(id, "https://f{id}.example/rss", true, "Ready")` with that `Kind`
and `Name`. `R(...)` renders a record as `{Feed}:{Stories}/{round(Own×100)}/{First}/{Held}/{CopiedFrom}`
(half to even), records joined by a space.

### 60.1 `Wire items keep their outbound links`

`Wire.Parse` of an RSS 2.0 feed (`https://news.example/feed`) with one item, link
`https://news.example/story`, title `Story`, description
`<p>See <a href="https://other.example/a#x">this</a>, <a href='/local'>that</a>,
<a HREF="http://www.city.gov/notice">the notice</a>, <a href="mailto:x@y.z">mail</a> and
<a href="https://other.example/a">again</a>.</p>` (HTML-escaped in the XML): its `Links` is
`https://other.example/a\nhttp://www.city.gov/notice`; its body is the plain text as before.
`Wire.Links("", "https://a.example/")` is empty.

### 60.2 `Articles remember their feed, feeds their health, and research calls are kept`

On a new desk: `f = AddSource("https://courier.example/rss", "feed", "Courier", {})`;
`AddArticle("A story here", "https://courier.example/1", "b", "2026-06-15T10:00:00.0000000Z", f, "https://x.example/")`
is true; the stored row has `Feed = f`, a non-empty `Seen`, `Links = "https://x.example/"`.
`FeedFailed(f)` three times returns 1, 2, 3 and `since` is set and kept; `FeedOk(f)` → fails 0,
since `''`, `ok` set. `FeedMoved(f, "https://courier.example/rss.xml")` sets `moved`;
`MoveFeed(f, "https://courier.example/rss.xml")` → that URL, `moved = ''`, status `Ready`.
`Call("web", true, "", 1)`, `Call("web", false, "check", 1)` → `Calls(now − 1 day)` has 2, the
second `ok = false`, note `check`. `RunCase` on a new run sets its `case_id`.
`Scores.Note`: `x asked us to slow down. It will…` → `limit`; `api.example answered 429.` →
`limit`; `DuckDuckGo asked for a human check.` → `check`; `The operation timed out.` → `down`.

### 60.3 `Copies, stories and track records are counted`

Feeds `F(1,"feed","Courier")`, `F(2,"feed","Wire")`, `F(3,"records","Records")`; articles:

| id | feed | date | title |
|---|---|---|---|
| 1 | 1 | 2026-06-01T08:00:00Z | Water authority awards pipe contract to former board member firm |
| 2 | 2 | 2026-06-01T10:00:00Z | Water authority awards pipe contract to former board member firm |
| 3 | 3 | 2026-06-02T09:00:00Z | Authority awards pipe contract former board member firm notice |
| 4 | 1 | 2026-06-03T09:00:00Z | Mayor opens library branch downtown today |
| 5 | 2 | 2026-06-04T09:00:00Z | Ferry service cancelled after storm damage harbor |
| 6 | 1 | 2026-06-05T09:00:00Z | Ferry service cancelled after storm damage harbor |
| 7 | 2 | 2026-06-05T10:00:00Z | Ok |
| 8 | 1 | 2024-01-01T00:00:00Z | Too old to count anything here |

Article 4 has `Seen = 2026-06-15T11:00:00.0000000Z`. `R(Records(...))` is
`1:3/67/1/1/2 2:3/67/1/0/1 3:1/0/0/0/1`; record 1's `Today` is 1, `Months[11]` rounds (×100) to 67
and `Months[10]` is −1; record 1's rank is −1. `Bucket`: −1 `empty`, 0.1 `none`, 0.3 `little`,
0.5 `some`, 0.7 `most`, 0.9 `nearly all`.

### 60.4 `Alerts say when a source changes hands, stops answering or adds nothing`

Feeds (kind `feed`, enabled unless said): `F(10,"Harbor Daily")`, `F(11,"Pelican Wire")`,
`F(12,"Bayside Ledger")` with URL `https://bayside.example/feed`, fails 4, since
`2026-06-15T09:40:00.0000000Z`, moved `https://bayside.example/rss.xml`, status `answered 404`;
`F(13,"Coastline Today")`; `F(14,"Quiet Paused")` disabled with fails 5. Records (all other
fields zero, `Months` all −1): 10 with `Before = (0.4, 40)`, `Recent = (0.09, 22)`,
`CopiedFrom = 11`; 11 with `First = 6`, `Held = 5`; 13 with `Month = (0.03, 30)`, `CopiedFrom = 11`.
`Alerts(feeds, records, [], now, 0, {})` as `{Kind}|{Title}|{Detail}|{Action}`:

1. `changed|Harbor Daily now reads like Pelican Wire|Own reporting fell from 40% to 9% in three weeks.|Pause it`
2. `failing|Bayside Ledger, since 09:40|Moved to /rss.xml|Follow the move`
3. `copies|Coastline Today adds nothing new|97% copies of Pelican Wire|Pause it`
4. `right|Pelican Wire: 5 of 6 scoops held up|When it reports something first, others and the record agree 83% of the time.|See them`

Keys: `changed:10:2026-06`, `failing:12:2026-06-15T09:40:00.0000000Z`, `copies:13:2026-06`,
`right:11:2026-06`. With dismissed `{copies:13:2026-06}` there are 3. `When(2026-06-14T09:40:00Z)`
is `14 Jun 09:40`.

### 60.5 `A subject that went quiet is noticed`

For w = 0..7, article `A(100 + w, 1 + w % 3, now − 9 days − (7w + 3) days, "Authority audit delayed week")`;
plus `A(200, 1, now − 2 days, "Week ahead in council")`. `Quiet(articles, now)` as
`{Term} {Days} {Sources}` joined by `|`: `audit 12 3|authority 12 3|delayed 12 3`. `Alerts` with
these articles and no feeds/records gives one alert:
`quiet|Nobody has mentioned “audit” in 12 days|3 sources covered it most weeks before.|Open as a lead`.

### 60.6 `Research tiles show answers, limits, failures and cases`

Calls (`tool`, `at`, `ok`, `note`, `run`): `web` answered at now − 1, − 2, − 3 days (run 1); `web`
failed `check` at now − 1 h and − 2 h; `courts` failed `down` at `2026-06-15T09:40:00Z`, `10:40`,
`11:40`; `companies` answered at now − 1 day twice (run 2); `donations` failed `limit` at now − 3 h;
`history` answered at now − 1 day; `spending` answered at now − 20 days. `runCases = {2: 14}`.
`Research(calls, runCases, now, 0)` has 18 tiles; as `{Name}|{Dot}|{Line1}|{Line2}`, the first six:

1. `Court opinions|red|Not answering since 09:40|Nothing in cases yet`
2. `Web search|amber|Asked for a human check 2 times|Add a Brave key`
3. `Campaign donations|amber|Shared limit hit 1 time|Add a free key`
4. `Company registries|green|2 answers this week|In RSN-014`
5. `Historic newspapers|green|1 answer this week|Nothing in cases yet`
6. `Internet Archive|green|1 answer this week|Nothing in cases yet`

and the seventh is `DocumentCloud|green|No questions this week|Nothing in cases yet`.

### 60.7 `Sources your sources cite are found`

Feeds `F(1,"feed","A")`, `F(2,"feed","B")`, `F(3,"feed","C")`, and `F(4,"feed","D")` with URL
`https://courier.example/rss`. Articles dated now − 1 day, feeds 1, 2, 3 each with `Links`
`https://city.gov/notice\nhttps://www.youtube.com/watch?v=1\nhttps://courier.example/x`; feed 1
also `https://city.gov/other`; feeds 1 and 2 also `https://blog.example/p`.
`Cited(feeds, articles, now)` as `{Host} {Feeds} {Links} {Url}`: `city.gov 3 4 https://city.gov/`
only.

### 60.8 `Cases leave pages worth watching`

`CasePages(14, read, url => url.Contains("courier.example"))` where `read` is articles with URLs
(titles): `file:///C:/x.pdf` (X), `https://www.youtube.com/watch?v=2` (Video),
`https://county.example/agenda` (`Board agenda`), `https://courier.example/story` (Ours),
`https://www.state.example/procurement` (blank), `https://county.example/minutes` (Minutes),
`https://a.example/1` (A), `https://b.example/2` (B). As `{Name}|{Url}|{Why}`:
`Board agenda|https://county.example/agenda|RSN-014 relied on it`,
`state.example|https://www.state.example/procurement|RSN-014 relied on it`,
`A|https://a.example/1|RSN-014 relied on it`; all `watch`, checked.

### 3f. Model store and speech checks (`models.md` 1.11, 2.6, 2.7)

After 3e, six checks of finding the models already on a computer and of routing recordings, all
offline, on a folder tree built from **`shared/fixtures/checks/stores.json`**.

**Setup.** `tmp` = `<system temp dir>/rsn-stores-<32 hex>`, deleted when the section ends (success
or failure). `slash` = `tmp` with `\` replaced by `/`. For each item of `files`, in order:
- `dir`: create that folder;
- `gguf`: create the file (and its folders) with `GgufBytes(kv)`;
- `text`: write the text with `{tmp}` replaced by `slash`, as UTF-8 without a BOM (a leading U+FEFF
  in the text is written as its UTF-8 bytes).

Then set the last-write time of every file and every folder below `tmp`, and of `tmp` itself, to
`stamp` (2026-01-01T00:00:00Z). `env` = the fixture's `env` with `{tmp}` filled in; `home` =
`tmp/home`.

`GgufBytes(kv)`, little-endian: `GGUF`, u32 3, u64 0 (tensors), u64 count of pairs; per pair: u64
byte length and the UTF-8 key; then a string value as u32 8, u64 length, bytes; a number as u32 4
and a u32. The writer must produce the same bytes everywhere, because model sizes are checked.

`Rel(path)` = path relative to `tmp`, with `/` separators. `Places(list)` = each place as `{Kind}
{Rel(Path)}`, plus ` ({Why})` unless Why starts with `found in `, joined by ` | `; Kind is the enum
name (`Ollama`, `LMStudio`, `HuggingFace`, `Unsloth`, `Library`, `Folder`, `Imported`).
`Blob(c)` = `home/.ollama/models/blobs/sha256-` + 64 × c.

Sorting "ordinal ignoring case" is .NET `OrdinalIgnoreCase`: compare UTF-16 code units after
upper-casing each (so `_` sorts after letters). Use that comparison wherever 2.6 sorts.

### 61.1 `Model stores are read where each app keeps them`

`known = Known(env, home, [])` (no system Ollama folders); `library = tmp/rsn/models`;
`plan = Plan(library, known, [], [tmp/added, "  ", slash + "/hf/hub"], [])`;
`hidden = Plan(library, known, [], [], [slash + "/lmdl/"])`.

- `Places(plan)` is `Ollama home/.ollama/models (default) | LMStudio lmdl (LM Studio settings) | HuggingFace hf/hub (HF_HOME) | Unsloth home/.unsloth/studio/exports (Unsloth Studio) | Library rsn/models (Red String downloads) | Folder added (added)`.
  (`OLLAMA_MODELS` is blank, so unset; the LM Studio home comes from the pointer file and its
  downloads folder from `settings.json`, which starts with a BOM; `LLAMA_CACHE` does not exist; the
  added `hf/hub` repeats an automatic place.)
- `Places(hidden)` is the same without the LMStudio place and the Folder.
- The names start `Ollama,LM Studio,Hugging Face,Unsloth,Red String,`; Auto is true for the first
  five and false for the Folder.

### 61.2 `Ollama names come from its manifests and point at the weights`

`ollama = Ollama(tmp/home/.ollama/models, dirs)` with an empty `dirs`.

- Each as `{Title} {Rel(Path)} [{Publisher}] {Rel of each projector joined by ","}` (trailing
  spaces trimmed), joined by ` | `: `gemma:4b {Blob('0')} [] | llava:7b {Blob('a')} [] {Blob('b')} | localhost:11434/team/qwen:8b {Blob('e')} [team]`.
  (`gemma:4b` is a manifest list whose GGUF child is a blob; `llava:latest` repeats `llava:7b`'s
  weights; `cloudy` is a cloud model; `acme/split` has two weight layers; `st` is safetensors;
  `notgguf` points at a blob that is not GGUF.)
- 14 folders were recorded in `dirs`; every item's kind is Ollama.

### 61.3 `Speech models are told apart by their header`

Read the headers of the fixture's Parakeet file, its Kokoro file and `single/picked-Q5_K_M.gguf`.

- Parakeet: IsAudio, IsSpeech, Family `parakeet_tdt`, not IsEmbedding.
- Kokoro: IsAudio, not IsSpeech, Family `kokoro_tts`.
- picked: not IsAudio, not IsSpeech, Family `""`, HasChatTemplate, ContextLength 4096.
- `Speech.Families` has 41 names.
- `Rank(["x/zeta.gguf", "y/moonshine-streaming-tiny-q8_0.gguf", "w/Alpha.gguf", "z/parakeet-tdt-0.6b-v3-q8_0.gguf"])` joined by spaces is `z/parakeet-tdt-0.6b-v3-q8_0.gguf y/moonshine-streaming-tiny-q8_0.gguf w/Alpha.gguf x/zeta.gguf`.
- `Speech.Name("/m/QWEN3-ASR-1.7B-Q8_0.gguf")` is `Qwen3-ASR 1.7B`.

### 61.4 `A second look only rereads what changed`

`cache = tmp/rsn/models-found.json`; `finder = ModelFinder(cache)`, `Load()`; `imports` =
[`tmp/single/picked-Q5_K_M.gguf`, `tmp/nothing.gguf`, `slash + "/lmdl/lmstudio-community/gemma-3-4b-it-GGUF/gemma-3-4b-it-Q4_K_M.gguf"`];
`first = Look(plan, imports, patient = [])`. `Rows(list)` = each model as `{Origin}: {Title}
[{Publisher}] {Quant} {Bytes} {projector count}` + ` speech` when IsSpeech, joined by ` | `.

- `Rows(first)` is `Ollama: gemma:4b []  164 0 | Ollama: llava:7b []  199 1 | Ollama: localhost:11434/team/qwen:8b [team]  162 0 | LM Studio: gemma-3-4b-it-Q4_K_M [lmstudio-community] Q4_K_M 164 1 | Hugging Face cache: parakeet-tdt-0.6b-v3-q8_0 [audio-cpp] Q8_0 130 0 speech | Hugging Face cache: Phi-4-Q4_K_M [bartowski] Q4_K_M 171 0 | Unsloth: Qwen3-4B-Q4_K_M [unsloth] Q4_K_M 162 0 | Unsloth: my_model.Q8_0 [] Q8_0 162 0 | Added folder: old-model-Q4_0 [] Q4_0 105 0 | Imported: picked-Q5_K_M [] Q5_K_M 166 0`
  (two spaces where an Ollama name has no quant; the Kokoro voice model, the incomplete `Gone`
  split, the helper `imatrix_…`, the `.unsloth_gguf_convert_1` folder and the projector files are
  left out; the imported LM Studio file is already listed under LM Studio, with `/` and `\`
  mixed in its path).
- PlacesRead 6, HeadersRead 12, New 0; the reports' `{State}/{Models}/{New}` joined by spaces are
  `ok/3/0 ok/1/0 ok/3/0 ok/1/0 ok/0/0 ok/1/0`.
- `again = ModelFinder(cache)`, `Load()`: `Rows(again.Remembered(plan, imports))` equals `Rows(first)`;
  `again.Look(...)` gives the same rows with PlacesRead 0, HeadersRead 0, New 0.
- Write `tmp/added/notes/new-model-Q6_K.gguf` with the same `gguf` keys as `single/picked-Q5_K_M.gguf`
  (now, so its folder's last-write time changes); `third = again.Look(...)`: PlacesRead 1,
  HeadersRead 1, New is [`added/notes/new-model-Q6_K.gguf`] (by Rel), 11 models, the ninth (index 8)
  titled `new-model-Q6_K`.
- `Models.Name(ollama[0].Path)` is `gemma:4b`; `ProjectorsFor(ollama[1].Path)` is [`Blob('b')`];
  `SpeechModels()` is [the Parakeet file].

### 61.5 `Drive sweeps find stores and skip system folders`

`swept = Sweep(tmp/drive, 4)`, no budget.

- Complete; 13 folders counted.
- `Places(swept.Places)` is `LMStudio drive/backup/.lmstudio/models | HuggingFace drive/stuff/hub | Ollama drive/tools/store`.
- Suggestions as `{Rel(Path)} {Files} {Bytes}` joined by ` | `: `drive/a/b/c/d 1 162 | drive/Work/models 1 166`
  (`Windows`, `node_modules` and `.secret` are skipped; `a/b/c/d/e` is too deep; `Work/models`
  counts its weight, not its projector, and is not entered further).
- `Places(Plan(library, known, swept.Places, [], []))` is `Ollama home/.ollama/models (default) | Ollama drive/tools/store | LMStudio lmdl (LM Studio settings) | LMStudio drive/backup/.lmstudio/models | HuggingFace hf/hub (HF_HOME) | HuggingFace drive/stuff/hub | Unsloth home/.unsloth/studio/exports (Unsloth Studio) | Library rsn/models (Red String downloads)`.

### 61.6 `Recordings go to audio.cpp when a speech model is there`

`found` = [`/m/moonshine-streaming-tiny-q8_0.gguf`, `/m/parakeet-tdt-0.6b-v3-q8_0.gguf`].
`Route(r)` = `{Route} {Path}`, or Route alone when Path is empty.

- `Choose` with (setting, models, runtimeAvailable, hearing) = (`""`, found, true, true), (`""`,
  found, false, true), (`""`, [], true, false), (`model`, found, true, true), (`model`, found, true,
  false), (`off`, found, true, true), (`/x/mine.gguf`, found, true, false), (`/x/mine.gguf`, found,
  false, true), as Route joined by ` | `: `audio.cpp /m/parakeet-tdt-0.6b-v3-q8_0.gguf | model | none | model | none | none | audio.cpp /x/mine.gguf | model`.
- `Pair` names for (`best`, 12 GiB), (`best`, 12 GiB − 1), (`balanced`, 24 GiB), (`quick`, 0),
  joined by `, `: `Qwen3-ASR 1.7B, Parakeet TDT 0.6B v3, Parakeet TDT 0.6B v3, Parakeet TDT 0.6B v3`.
- `AudioRuntimes.Pick` as `{Asset} {Bytes} {first 8 of Sha} {Folder} {Backend}` (or `none`):
  - windows x64 cpu → `audio-v0.9.7-bin-windows-x64-cpu-portable.zip 38205663 d6eb194a audio-v0.9.7-cpu cpu`;
  - windows x64 cuda, and vulkan → `audio-v0.9.7-bin-windows-x64-vulkan-portable.zip 55515226 8adbafdc audio-v0.9.7-vulkan vulkan`;
  - windows arm64 cpu → `none`;
  - linux x64 cpu → `audio-v0.9.7-bin-ubuntu-x64-cpu-portable.tar.gz 73750946 32b0e038 audio-v0.9.7-cpu cpu`;
  - linux x64 cuda → `audio-v0.9.7-bin-ubuntu-x64-vulkan-portable.tar.gz 87567326 31b238ae audio-v0.9.7-vulkan vulkan`;
  - linux arm64 vulkan → `none`;
  - macos arm64 metal → `audio-v0.9.7-bin-macos-arm64-metal.tar.gz 42090031 10a56675 audio-v0.9.7-metal metal`;
  - macos x64 cpu → `audio-v0.9.7-bin-macos-x64-metal.tar.gz 44567786 0f9a802e audio-v0.9.7-metal cpu`.
- `Args(Pick(linux, x64, vulkan), 8123, "/m/p.gguf", "parakeet_tdt")` joined by spaces is
  `--host 127.0.0.1 --port 8123 --backend vulkan --no-ui --model /m/p.gguf --family parakeet_tdt --model-id speech --task asr --mode offline --max-loaded-models 1`.
- The macOS arm64 build's Url is `https://github.com/0xShug0/audio.cpp/releases/download/v0.9.7/audio-v0.9.7-bin-macos-arm64-metal.tar.gz`.
- `Speech.Memory(915735472)` is 1144669340. Parakeet's weight is one part of 915735472 bytes with
  sha256 `50d4acd0c99b71cd16a8521c3ffc14aa95fc7363b85df8e7cb5dae0c6c5c1b06`, revision
  `680397a54fcb7164b8bbcbb6c124b15f225f0806`.

### 3g. Update and compatibility checks (`updates.md`)

After 3f, five offline checks on **`shared/fixtures/checks/updates.json`** (`fx`). No files are
written. A Need prints as `{Kind} {Name}`; none prints as `ok`.

### 62.1 `Versions compare by build and by release`

- `BuildNumber` of `b12977`, `b0012`, `v1.1.1`, `b`, `B12`, joined by `,`: `12977,12,-1,-1,-1`.
- `Version` of `v1.2`, `0.16.0-check`, ` V2 `, `1.2.3+abc`, `1.x`, `1.2.3.4`, `""`, `1..2`, each as
  `{major}.{minor}.{patch}` or `none`, joined by `,`:
  `1.2.0,0.16.0,2.0.0,1.2.3,none,none,none,none`.
- `Newer` of (`v0.16.0`, `0.15.1`), (`1.0`, `1.0.0`), (`x`, `1`), (`0.15.10`, `0.15.9`), (`1`, `x`), as
  `T`/`F`: `TFFTF`.

### 62.2 `Support lists are read from llama.cpp's source`

`s = Support.Parse(fx.arch, fx.vocab)`.

- Architectures joined by `,`: `(unknown),gemma4,llama,qwen4exp`.
- Tokenizers: `gpt2,llama,no_vocab,none`.
- Pretokenizers: `default,llama-bpe,llama3,qwen2,qwen35`.
- `Support.Parse(fx.arch, "")` and `Support.Parse("", fx.vocab)` are none.

### 62.3 `Models that need a newer llama.cpp are told apart`

With `s` from 62.2, each of `fx.headers` (Architecture, Tokenizer, Pretokenizer):

- `Check(header, s)` joined by ` | `: `pre-tokenizer qwen4 | ok | ok | ok | ok | architecture mamba9 | tokenizer plamo9 | ok | ok`.
- `Check(first header, none)` is none.
- `FromConsole` of each of `fx.console` joined by ` | `: `pre-tokenizer qwen4 | architecture mamba9 | tokenizer plamo9 | ok`.
- `Reason(fx.console[0])` is its second line; `Reason(fx.console[3])` is its first line;
  `Reason([])` is none.

### 62.4 `A cut-off header still names its tokenizer`

`full = GgufBytes([["general.architecture", "qwen4exp"], ["tokenizer.ggml.model", "gpt2"],
["tokenizer.ggml.pre", "qwen4"]])` (3f). A peek prints as `{Architecture}/{Tokenizer}/{Pretokenizer}`.

- `Gguf.Peek(full)` is `qwen4exp/gpt2/qwen4`.
- `Gguf.Peek(full without its last 3 bytes)` is `qwen4exp/gpt2/`.
- `Gguf.Peek(first 40 bytes of full)` is `//`.
- `Gguf.Peek(first 23 bytes)` is none; `full` with its first byte changed to `X` is none.

### 62.5 `Updates are offered once, for this computer, with checksums`

- `Updates.Packages(p, "b12716", fx.release)` for each `p` of `fx.pinned`: `none`, or each package
  as `{Name}:{Bytes}:{first 8 of Sha}` joined by `,`; all joined by ` | `:
  `llama-b12977-bin-win-cuda-13.5-x64.zip:234979953:1d39d900,cudart-llama-bin-win-cuda-13.5-x64.zip:426314199:c2bf4cc2 | none | llama-b12977-bin-ubuntu-x64.tar.gz:23818051:a0a13d30 | none`.
  The first package's Url is `https://github.com/ggml-org/llama.cpp/releases/download/b12977/llama-b12977-bin-win-cuda-13.5-x64.zip`.
- `Updates.Sums(fx.sums)`, sorted by name (ordinal), as `{name}={last 4 of hash}` joined by ` | `:
  `RedStringNews-linux-x86_64.AppImage=1111 | RedStringNews-macos-universal.dmg=0000 | RedStringNews-windows-x64-setup.exe=a3b3`.
- `Offered(kind, current, version, build, skipped)` for (llama, `b12716`, `v1.1.1`, `b12977`, `""`),
  (llama, `b12977`, `v1.1.1`, `b12977`, `""`), (llama, `b12716`, `v1.1.1`, `b12977`, `v1.1.1`),
  (audio, `v0.9.7`, `v0.9.8`, `v0.9.8`, `""`), (audio, `v0.9.7`, `v0.9.8`, `v0.9.8`, `v0.9.8`),
  (app, `0.15.1`, `v0.16.0`, `v0.16.0`, `""`), (app, `0.16.0`, `v0.16.0`, `v0.16.0`, `""`),
  (app, `1.0.0`, `v0.16.0`, `v0.16.0`, `""`), as `T`/`F`: `TFFTFTFF`.



### 3h. Piece checks (`ui.md` 4.5.3)

After 3g, two offline checks. No files are written. A pieces set prints as
`{Name}:{State}:{Note}` for each piece, joined by ` | `.

### 63.1 `A stopped piece is skipped and the rest carry on`

Make a new Pieces current and count its `Changed` events. `Each` over `a`, `b`, `c`, `d` (name =
item, no cancellation, `failed` returns the error message). Each body first yields once, then:
`a` stops piece 2 (`b`) and returns `1 new`; `c` throws an I/O error `timed out` the first time
and returns `3 new` the second; `d` retries piece 3 (`c`), stops itself (piece 4), then throws if
its token is cancelled (else returns `never`). Then close the set.

- Printed: `a:Done:1 new | b:Stopped:Skipped | c:Done:3 new | d:Stopped:Stopped`.
- At least one change was raised; after closing, piece 2 cannot be retried.

### 63.2 `Stopping the whole job stops every piece`

- New current Pieces; `Each` over `x`, `y` with a cancellation source whose body yields, cancels
  the source and throws if its token is cancelled. `Each` throws a cancellation error. After
  closing: `x:Stopped:Stopped | y:Stopped:Stopped`.
- New current Pieces; `Each` over `z` whose body throws a format/parse error `bad`, with `when`
  accepting only I/O errors. The format error comes out of `Each`; printed: `z:Failed:bad`.
- Clear the current pieces afterwards.

### 3i. Harvest, origin and topic checks (`harvest.md` 7.1–7.2, `learn.md` 2.1, `sources.md` 3.3a)

After 3h, four offline checks on a new desk in a new temporary folder `rsn-learning-<32 hex>`
(deleted afterwards; it starts with the four default feeds).

### 64.1 `Enforcement records on the wire wait to be read`

`AddArticle(title, url, "A record.", date)` for, in order: `Contractor pleads guilty`,
`https://www.justice.gov/opa/pr/a`, `2026-01-03`; `Council meets`, `https://gazette.example/council`,
`2026-01-04`; `SEC charges adviser`, `https://www.sec.gov/news/press-release/b`, `2026-01-05`; then
`Record c` … `Record g` at `https://www.justice.gov/opa/pr/c` … `/g`, dated `2026-01-06` …
`2026-01-10`. `waiting = Harvest.Waiting(desk)`; `AddHarvest(<Record g's id>, none)`; `next =
Harvest.Waiting(desk, 2)`; `before = FollowsEnforcement()`; `added = FollowEnforcement()`; `again =
FollowEnforcement()`.

- `waiting` titles are `Record g`, `Record f`, `Record e`, `Record d`, `Record c`; `next` is
  `Record f`, `Record e`;
- `Harvest.Feeds` has 3, the first named `Justice Department press releases`, and every feed's
  address is from the public record (`IsRecord`);
- `before` is false, `added` 3, `again` 0, and then `FollowsEnforcement()` is true;
- the desk has 7 feeds, and the one at the third feed's address is named `CFTC enforcement`.

### 64.2 `A link says where its pattern came from`

`Learned.Origin(p, <the packs that come with the app>)` is `Learned here` for
`learned.timing-money-then-favor`, `Named here` for `named.berth-for-donations`, `From the public
record` for `harvest.kickbacks-for-county-paving-contracts`, `Shell and front companies` for
`shells.staffless-winner`, and `""` for `money.round-sums` and for `path`.

### 64.3 `Editors add their own topics, and cases suggest more`

On the same desk. `own = Topics.Own("  Data   centers ")`; `suggested = Topics.Suggest(["Shipping",
"Dredging", "shipping", "Health", "Dredging", "Dredging", ""], <the app's topics>)`; `first =
AddOwnTopic("Data centers")`; `second = AddOwnTopic("data  centers")`; `all = AllTopics()`; set
`beat-topics` to `contracts,own-data-centers`; `firm = Resolve("Gull Marine", "organization")`; on
the source `Council meets`, `AddFact(firm, "in_industry", 0, "Dredging", "2026", source, "Gull
Marine is a dredging firm.", "model")` and the same with value `Data centers` and quote `Gull Marine
also runs data centers.`; `offered = SuggestedTopics()`; `RemoveOwnTopic("own-data-centers")`.

- `own`: key `own-data-centers`, label `Data centers`, terms exactly `Data centers`, watch
  `data\s+centers`, no federal slugs, courts false, govuk `Data centers`;
- `Topics.Own` of `Courts`, of `health` and of `!!!` is none; `Topics.Label` of 50 `x` has 40;
- `suggested` labels are `Dredging`, `Shipping`;
- `first` has key `own-data-centers`; `second` has label `Data centers` (the one already there);
- `all` has 15, the last with key `own-data-centers`;
- `offered` keys are exactly `own-dredging`;
- afterwards `OwnTopics()` is empty and `beat-topics` is `contracts`.

### 64.4 `The model's topic ideas are read with care`

On the same desk, after 64.3 (`sources.md` 3.3b). `have` = the app's topics. `ideas = Topics.Read(A,
have)` with `A` exactly:

```
{"topics":[{"label":"  Port   dredging ","why":"Three cases turn on  dredging contracts."},{"label":"Health","why":"x"},{"label":"port dredging","why":"again"},{"label":"!!!","why":""},{"label":7,"why":"no"},"loose",{"label":"Shipping lines"}]}
```

`question = Topics.Question(["Courts"], [], ["  Council\n meets "])` (the headline has a line feed
in it); `(cases, headlines) = TopicMaterial()`; `KeepTopicIdeas(ideas)`; `mixed` = the keys of
`SuggestedTopics()`; `reason = TopicReason("own-port-dredging")`; `none =
TopicReason("own-dredging")`; `AddOwnTopic("Port dredging")`.

- `ideas`, as `label=why`, are `Port dredging=Three cases turn on dredging contracts.` and
  `Shipping lines=`;
- `Topics.Read` of `not json`, of `[]` and of `{"topics":{}}` gives none;
- `question` ends, byte for byte, with `Topics it follows:⏎- Courts⏎⏎Its cases:⏎- (none)⏎⏎Recent
  headlines:⏎- Council meets⏎` (⏎ a line feed) and holds no `{{`;
- `cases` is empty; `headlines` has 8, the first `Record g`;
- `mixed` is `own-port-dredging`, `own-shipping-lines`, `own-data-centers`, `own-dredging`;
- `reason` is `Three cases turn on dredging contracts.` and `none` is empty;
- afterwards the keys of `TopicIdeas()` are exactly `own-shipping-lines`.

### 3j. Guide checks (`guide.md`)

After 3i, two offline checks on a new desk in a new temporary folder `rsn-guide-<32 hex>` (deleted
afterwards).

### 65.1 `A new newsroom is welcomed once, and what it has done is ticked`

`welcomed = Welcome()`; `again = Welcome()`; `first = NextStep()`; `nothing = CatchUp()`;
`AddOwnTopic("Port dredging")`; `caught = CatchUp()`; `once = Did("model")`; `twice = Did("model")`;
`unknown = Did("nothing")`; `second = NextStep()`; `Did("refresh")`; `part = Proficiency()[0]`;
`Did("investigate")`; `Did("beat")`; `tip = TakeTip("board")`; `tipAgain = TakeTip("board")`;
`SetTips(false)`; `off = TakeTip("packs")`; `SetTips(true)`; `on = TakeTip("packs")`.

- `welcomed` is true and `again` false;
- the guide has 5 groups, 21 items with 21 different ids, and 5 tips; every item's group is a
  group, its `go` is one of `models`, `beat`, `wire`, `sources`, `memory`, `collections`,
  `safekeeping`, `packs`, `cases`, and its title and how are not empty;
- `first` is `model`; `nothing` is 0 and `caught` 1; `once` is true, `twice` and `unknown` false;
  `second` is `beat`;
- `part` has 4 items, 2 done, and is not complete;
- `Done()` is `topic`, `model`, `refresh`, `investigate`, `beat`; the first group is then complete,
  the second is not, and `NextStep()` is none;
- `tip` has the title `The board can fill the screen` and `tipAgain` is none; `off` is none; `on` is
  the tip `packs`; `TakeTip("nope")` is none.

### 65.2 `Nothing done in the sample is learned or kept`

On the same desk. `sample = Sample.Load(desk)`; `links = AllLinks(sample)`; every link
`JudgeLink(id, "accepted")`; `named = NamePattern(links[0].Id, "Water shape")`; `(cases, headlines) =
TopicMaterial()`; `held = Kept()`; `later = Welcome()`; `Sample.Remove(desk)`.

- `links` has 13; `named` is `""`; there are no learned and no named patterns;
- `cases` and `headlines` are empty, and `SuggestedTopics()` is empty;
- `held` has 4 sources and 8 facts, and some passages and parties; `later` is false;
- afterwards `Kept()` is 0, 0, 0, 0, the desk has no case, and `IsSample(sample)` is false.



---

## 4. Optional live modes

Flags may be combined. After check 57, the runner handles them in this fixed order, each only if its
flag is present: `--pictures`, `--records`, `--open`, `--research`, `--online`, `--machine`,
`--embedding`, `--model`, `--trial`, `--advisor`, `--followup-case`, `--media`. Unless noted, they
use the check desk (`db`) and data root. A flag's value is the next argument. Ports accept the same
flags with the same positional arguments and print the same lines. Lines below are format strings:
`{x}` is a value; `·` is U+00B7, `—` U+2014, `“ ”` U+201C/U+201D, `↔` U+2194. Booleans print as
`True`/`False`; a null value prints as empty. Live checks that print `PASS` use the same runner
rule (failure stops the run) unless stated.

### `--pictures <who> <kind> <context> [--rest-wikidata]`

1. If `--rest-wikidata`: mark `www.wikidata.org` as resting for 5 minutes (so the fallbacks are used).
2. `Research.Pictures(who, kind, context, problems)`; for each picture:
   `{Origin} | {Title} | {License} | ranked {True|False}` (ranked = `Research.Ranked([p], kind, who, context)` is non-empty)
3. `problems: {problems joined with " / "}`
4. If `--rest-wikidata`: stop here (no check 58).
5. `e = Research.Profile(who)`: `entity {Id} {Label} | {Description} | image {Image}`
6. `Research.Pictures(who, kind, context)` again; per picture `{Origin} | {Title} | {License} | {Credit} | {Thumb}`,
   then `  saved {path}` after downloading it into the data root, or `  download failed: {message}`.

### `--records`

Runs 15 public-record lookups; for each prints
`{name}: {count} findings, {total facts} facts | {first.Title} | {first.Url} | {line}`
where `line` is the first two lines of the first finding's Body joined by ` / `, or its Summary when
the Body is empty (all empty when there is no finding), or `{name}: FAILED {innermost error message}`.
Failures do not stop the run.

| name | call |
|---|---|
| `courts` | `GovInfo("Flint water lead", courts: true, key: "")` |
| `government` | `GovInfo("Flint water crisis", courts: false, key: "")` |
| `spending` | `Spending("Veolia")` |
| `donations` | `Donations("Veolia", key: "")` |
| `lobbying` | `Lobbying("Veolia")` |
| `companies` | `Companies("Veolia Environnement")` |
| `filings` | `Filings("Flint water")` |
| `offshore` | `Offshore("Mossack Fonseca")` |
| `sanctions` | `Sanctions("Viktor Bout", root)` |
| `nonprofits` | `Nonprofits("Flint Community Schools")` |
| `rules` | `Rules("lead service lines", key: "")` |
| `documents` | `Documents("Flint water")` |
| `history` | `History("Flint river")` |
| `papers` | `Papers("Flint lead water children")` |
| `ties` | `Ties("Rick Snyder", "Michigan governor Flint water")` |

### `--sources <text>` and `--propose <place> <topic keys>`

Live: `Sources.Resolve(text)` with languages `[en]`, or `Sources.Propose` for the first
`Atlas.FindPlaces(place)` and the comma-separated topic keys (first printing `Beat: {place shown} ·
{topic labels}`). Prints `== {header}`, then one line per row
`[x| ] {state} {kind} {name} · {detail} · {metric} · {why} · {url}` and the seconds taken. No check.

### `--open <url>`

`page = Research.Open(url)`: `{Title} | {Url} | {Body length} chars | {first 300 characters of Body}`.

### `--research`

Eleven live probes. Each prints `PASS {name}`, or `FAIL {name}: {innermost error message}` on
standard output (a false result reports the name as the message, e.g. `FAIL Web search: Web search`);
a failure sets the exit status to 1 but the run continues.

| name | passes when |
|---|---|
| `Web search` | `Research.Web("ProPublica nursing home inspections", braveKey: "")` returns more than 3 hits |
| `Worldwide news` | `Research.News("climate")` returns at least one hit |
| `Open a page` | `Research.Open("https://www.propublica.org/about")` Body is longer than 200 characters |
| `Wikipedia` | `Research.Wikipedia("Flint water crisis")` Body contains `Flint` |
| `Wikidata profile` | `Research.Profile("Rick Snyder")` Facts contain `Governor of Michigan`; first prints `  ` + Facts with each newline followed by two spaces |
| `Domain record` | `Research.Domain("propublica.org")` Body contains `Registration` |
| `Archive history` | `Research.Archive("propublica.org")` contains `First capture` |
| `Place lookup` | `Research.Place("Flint, Michigan")` contains `43.` |
| `Pictures of a place` | `Research.Best(Research.Pictures("Golden Gate Bridge", "place", "bridge in San Francisco"), "place", "Golden Gate Bridge", "bridge in San Francisco")` is not null and its download into the data root is larger than 10,000 bytes; first prints `  {found count} found · best {Title} · {License} · {Credit} · {Origin}` |
| `Portrait needs a matching description` | Best for `Rick Snyder` / `person` with story `Michigan governor and politician during the Flint water crisis` is not null, and Best with context `a bakery owner in Lyon` is null; first prints `  {right.Title} · {right.Origin}` |
| `Local addresses refused` | `Research.Open("http://127.0.0.1:8080/")` fails with the HTTP-request error that private addresses raise (any other outcome fails) |

### `--online`

1. `Live Hub search`: `Models.Search("unsloth")` returns at least one repository.
2. `Revision, hash and weight sizes`: `Models.Files("bartowski/Qwen2.5-1.5B-Instruct-GGUF").Weights` is non-empty.
3. `Live wire intake`: `Wire.Refresh(db, print)` over the four seeded feeds adds more than 0
   articles. Progress lines (`Reading {host}`) are printed as they happen.

### `--machine`

Prints what the hardware detection found (values are platform-specific; the line shapes are shared):

```
{Arch} {Backend} {Api} {Toolkit} · {RAM MiB} MB RAM
use {gpu name} · {memory MiB} MB · integrated {True|False}        (one per GPU used)
skip {gpu name} · {memory MiB} MB · integrated {True|False}       (one per GPU not used)
{runtime package names for this machine, joined with ", "}
cpu {Name} | {Performance}P+{Efficient}E {Threads}T | L3 {cache MiB} MB | {features joined with " "} | RAM {installed GiB} GB
cpu {usage:0.0}% ram {used MiB}/{total MiB} MB                    (read 1.5 s after sensors start)
{Kind} {Name} | luid {luid hex} | {dedicated MiB} MB own {shared MiB} MB shared | integrated {True|False} | driver {Driver} | {live reading for that adapter}
nvml {name} {cards joined with " "}                                (one per NVIDIA library reading)
```

### `--embedding`

Installs `ggml-org/bge-small-en-v1.5-Q8_0-GGUF` (its first weight file, verified download) into a
model library at the data root, sets the setting `embedding` to the installed path, runs
`Semantic.Search(db, "bridge inspection", print)` (progress printed), then check
`Verified Hub weight download and local vector retrieval`: some returned article's Title contains
`Rivergate`.

### `--model <model.gguf> [--runtime-root <dir>] [--desk <dir>] [--brief <text>] [--trace] [--follow]`

Runs a real investigation. `--runtime-root` (default: the data root) is the folder whose runtime and
models are reused; `--desk` writes the case into that existing app folder instead of the check desk;
`--brief` defaults to `Rivergate bridge inspection`.

1. `Investigator.Investigate(brief, model, log)`; each log line prints as `  > {line}`. With
   `--trace`, the newest run's trace is printed afterwards (even if the investigation failed).
2. Then prints:

```

# {Title}
{Summary}
- {claim Text}
    “{claim Quote}” — {cited article Domain}                 (per claim)
Open question: {OpenQuestion}
subject {Kind} {Name} ({Role}) · picture {file name · Credit · License · Origin | none}   (per board subject)
people {names of Meta.People joined with ", "}

memory: {sources} sources, {passages} passages, {embedded} embedded, {facts} facts, {actors} parties
case facts: {count of facts from the case's sources}
link {Kind} {Score:0.00} {Title}
    {Detail, each newline followed by four spaces}           (per link)
follow-up [{Status}] {Tool}({Argument}) — {Question}          (per follow-up)
```

3. With `--follow`: runs the follow-ups (`  > ` log lines), prints a blank line,
   `follow-ups found {n} new links`, then the memory/links/follow-ups block again.
4. Check `Live model, tool loop and citation validation`: the draft has at least one claim.

### `--trial <model.gguf> --runtime-root <dir>`

Context 8192; prepares the model (progress lines printed as they come), runs the test story
(`../fixtures/test-story.json`) and prints
`TRIAL {model file name}: {Found}/{Total} found, {Invented} invented of {Facts}, {ExactPercent}% exact, {Seconds:0.0}s`.
Ends the run (no check 58).

### `--advisor [--install <quick|balanced|best> --runtime-root <dir>]`

Picks families for this machine with `Advisor.Pick(GpuMemory, Ram, gpu: Backend != "cpu" and not
all-integrated)`; for each tier in the order `best`, `balanced`, `quick`, resolves a repository and
prints `{tier}: {family Name} -> {repo} / {weight name} {size MiB} MB`, or `{tier}: {family Name} -> none`.
With `--install <tier>` for that tier (when resolved): installs it (context 8192), printing
`  {done MiB} / {total MiB} MB` at most once every 15 seconds, then `installed {path}`, prepares it
(progress printed) and prints the `TRIAL` line as in `--trial`. Ends the run (no check 58).

### `--followup-case <case id> --runtime-root <dir> --desk <dir> --followup-model <model.gguf>`

Runs the follow-ups of that case in the desk at `--desk` (`  > ` log lines), then per follow-up
`[{Status}] {Tool}({Argument}) => {first line of Result}`, then
`{n} new links · ({sources}, {passages}, {embedded}, {facts}, {actors})`.

### `--media <model.gguf> <mmproj.gguf> <file> [<file> …]`

Loads the model with that projector (library at the data root). For each file (media type
`audio/wav` when the name ends in `.wav`, else `image/png`), describes it, then check
`Local media inference · {file name}` (the description is not blank), then prints the description.

---

## 5. Ambiguities and notes for porters

1. **Failure output on Windows.** The Windows runner does not print `FAIL <name>`; it lets the
   exception escape, so .NET prints `Unhandled exception. System.Exception: <name>` and a stack
   trace to standard error and exits with a runtime-specific non-zero code (0xE0434352 on Windows).
   CI should key on the exit status and on the presence of the name in standard error, not on the
   exact text. Ports use `FAIL <name>` on standard error and exit code 1.
2. **Rejections do not name a check.** A step marked **Reject** that is accepted stops the run with
   the message `Expected rejection`, not with the following check's name.
3. **Check 41 asserts less than its name.** `mine >= 0` always holds when no error is thrown. The
   real requirement is that `AddEditorFact` with a quotation the source contains does not throw,
   and that a duplicate fact returns 0 instead of failing. Keep the assertion as written.
4. **Check 23's second passage** is whichever `Find("Rivergate")` passage comes first in
   `PassagesOf` order (SQLite `WHERE id IN (…)`, no ORDER BY, so in practice ascending id) and is
   not the `src` title passage. Any such passage satisfies the assertion; ports must still pick
   one that is not `passage`.
5. **Undated feed items** get the parse-time UTC clock as their date (check 4 relies on both items
   being within 14 days of each other).
6. **Line breaks.** The HTML fixtures (checks 13, 17) are CRLF on Windows because `Program.cs` is a
   CRLF file; parsers must behave identically with LF. Windows writes `checksums.sha256` (pack and
   backup) with CRLF (`AppendLine`); readers trim each line, so ports may write LF, but the backup
   and pack formats are specified elsewhere and should match Windows byte for byte if that spec
   says so.
7. **`C:/nowhere.jpg`** is a fixed string, used on every OS; the file must not exist.
8. **`--pictures`** indexes `<context>` unconditionally in its first loop, so the context argument
   is required even though the second loop tolerates its absence.
9. **`--trial` seconds formatting** uses the current culture on Windows (`{Seconds:0.0}`); ports
   print with a `.` decimal separator. `Trial.Result.Save` always uses the invariant culture.
10. **Live check order.** Live `PASS` lines appear between the checks of §3c and check 58 in flag order;
    `--research` failures continue, all other live failures stop the run.
11. **Trial story:** resolved. The single copy is `shared/fixtures/test-story.json`.
