# Connections: how Red String News joins and separates the threads

Status: **design**, with phase 1 (the ontology) built (research.md 6 and data.md) and phase 2 (the
pattern engine) built (patterns.md), phase 3 (breakers and scoring) built (breakers.md), and phase 4
(the seed library: about 200 patterns and 100 breakers, circles with time, base rates) built
(patterns.md, breakers.md), phase 5 (unusual shapes, the network measures of §4.8 and named
patterns) built (generate.md), and phase 6 (domain packs, lenses and domains) built (packs.md).
Today's finder is described in §0. The rest is the
target, built in the phases of §12. When a phase lands, the parts of this document it covers move
into `data.md`, `research.md` and `checks.md` like every other spec, and this file keeps the parts
still to come.

The goal: given everything the newsroom has read, find the connections a great investigative
editor would find, plus the ones nobody would find by hand. Then try just as hard to break each one
before an editor sees it. A connection the app shows must have survived its own sceptic, and must
say plainly what it rests on, what argues against it and what would settle it.

Three rules hold throughout:

1. **Every thread is made of sourced facts.** A connection is built only from facts that quote
   their source word for word, from record lines, or from facts an editor entered with a quotation
   (as today). Patterns, statistics and models suggest where to look. They never add a fact.
2. **Possible, not proven.** Connections are leads for an editor, worded as such ("possible",
   "worth checking", "timing alone proves nothing"). Nothing is published from them without an
   editor's ruling.
3. **One definition, three apps.** Kinds, relations, patterns, breakers and their weights are
   data files in `shared/`, read by one engine per platform. A new way of connecting is a data
   file, not three pieces of code, so the Windows, macOS and Linux apps always agree. The checks
   prove it (§11).

---

## Why no list is the engine

Any list written by hand (40 schemes or 400) is capped by what its authors thought of. A good
investigator holds a few hundred schemes in mind, across the beats they know. They hold maybe
seven facts at once, anchor on the first story that fits, and tire. The app beats that not with a
longer list but with six things a brain cannot do. The catalogues of §4 and §6 are only the
**seed**: hand-written, tested, explained. Everything below grows the library past them, without
a ceiling.

### A. Generate: every combination, not every idea

Patterns are built from parts, and the engine enumerates the combinations instead of waiting for
someone to write them:

* **Parts:** about 400 relations × 24 kinds and their sub-kinds × roles × time tests (before,
  within, overlapping, same day, just under a deadline) × shape tests (path, cycle, star, mirror,
  burst) × qualifiers (amount, place, modality).
* **Enumeration:** for every case, the engine lists every small shape of up to 5 facts among the
  case's parties and their circles (a *motif*), and keeps the shapes that are **surprising**: rare
  against the base rates of §5.4 for parties of those kinds, in those sectors, in that place.
  "Money, then a favor" is one motif among millions. So are "a permit, then a change of owner,
  then a fire, then an insurance claim" and "a foreign fund buys a stake, then a board seat, then a
  licence application", whether or not anyone ever wrote them down.
* **Surprise is the filter, not imagination.** A shape nobody named still surfaces when it is
  unusual. It arrives as an *unnamed pattern*, with its facts, its surprise score and the breakers
  that apply to any connection (§6.1–6.4). An editor can name it, which turns it into a pattern
  in the library.

That is the combinatorial space a brain cannot search: hundreds of relations, thousands of
parties and every ordering, checked exhaustively on every case.

### B. Harvest: thousands of real schemes, from the public record

Every scheme that has been prosecuted, audited or exposed is already written down, in the
government's own words, mostly in the public domain:

* US Department of Justice press releases and indictments, SEC and CFTC litigation releases,
  Inspectors General reports (every federal agency), GAO fraud and improper-payment reports,
  FinCEN advisories and red-flag lists, Treasury OFAC actions, the FBI's public typologies, state
  attorneys general, court opinions;
* international typologies (FATF, Egmont, OECD and the World Bank's debarment decisions), and
  investigative archives the app already reads (ICIJ, LittleSis), cited and summarised, never
  copied.

The **scheme harvester** reads these as it reads any source. The local model turns each case into
a scheme template: roles, the order of acts, the records that showed it, the red flags, how it was
caught, and the innocent explanations the defence raised. Templates with the same shape merge, and
their count says how common a scheme is. A newsroom that runs the harvester has thousands of
schemes, each traceable to the real cases behind it, and the library grows every week as new cases
are announced. This replaces "about 40 known schemes" in §4.20: those 40 are the tested seed.

Built in phase 7: `harvest.md` is the contract.

### C. Ask: every question an investigator asks, in every domain

A brain asks the questions of its own beat. The app crosses a library of **lenses** with every
**domain**:

* **Lenses**, about 60 open questions: who benefits; who paid; who decided; who knew and when;
  who is missing; who owns it really; where did the money come from and where did it go; what
  moved (goods, data, people, permits); what changed hands just before or after; who was
  protected; who was punished; what was hidden or deleted; what does not add up; what happened
  before somewhere else; who else has this shape …
* **Domains**: every industry (§1.4), every kind of institution (city council, school board, port
  authority, police force, hospital, pension fund, sports body, church …), every kind of
  ownership (family firm, private equity, foreign fund, state company, trust, cooperative), every
  type of place.
* The crossing gives tens of thousands of concrete questions ("who really owns the towing
  companies the city contracts with?"). For each case, the questions that touch its parties
  become research steps and pattern searches.

### D. Domain packs: the whole field's knowledge, shareable

A **domain pack** is a folder of data that teaches the app a field: its sub-kinds, its records
(and how to read them), its schemes, its red flags, its normal baselines, its breakers, its lenses
and its questions. For example a pack for shell and front companies, one for organized-crime
ownership of small businesses, one for foreign investment in companies and land, one for
government benefit and procurement fraud, one for campaign money, one for local government. These
are examples, not the list: packs are open, and there can be hundreds.

Packs are plain files in the same format as `shared/patterns/`, so they:

* run identically on all three apps and carry their own fixtures (§11);
* can be written by any newsroom, journalist or researcher, exported, shared and imported, with
  their author and sources shown;
* never run code: a pack is data the engine reads, so sharing one is safe.

This is the part no single human matches: every specialist's knowledge in one place, applied to
every case at once.

### E. Predict: the ties that are probably there

From the shape of the whole graph, the engine predicts missing ties (link prediction over the
facts): two parties whose neighbourhoods, sectors, addresses and timing say they should be tied
but are not on record. A prediction is never a fact. It becomes a question and a research step
("look for a contract between X and Y in 2019–2021") and, once found and sourced, a fact.

### F. Learn: the newsroom's own judgement becomes patterns

* An accepted connection is generalised into a template (names replaced by roles, dates by
  gaps) and added to the newsroom's library as a learned pattern.
* Dismissals, with their reasons, train the breakers (§7).
* Patterns and packs carry counts of how often they led to accepted findings, so the useful
  ones rise and the noisy ones sink, case after case.

### G. Brainstorm, then make it prove itself

Last, the model is allowed to think freely: given a case's subgraph, list every connection or
scheme it can imagine, however odd. Nothing from this step reaches the board directly. Each idea
must either be matched by facts through the engine (and so pass the breakers), or becomes a
research step. Free association widens the search; evidence decides what is shown.

E, F and G were built in phase 8: `learn.md` is the contract.

### What makes it better than a brain

| A brain | The app |
|---|---|
| knows its own beat | every domain pack, every harvested case |
| holds a few facts at once | every fact in the memory, every time |
| tries the shapes it remembers | every shape up to 5 facts, ranked by surprise |
| anchors on the first story | competing hypotheses side by side (§8) |
| forgets the counter-evidence | runs every breaker on every lead |
| learns slowly, alone | learns from every ruling, and packs share what others learned |
| gets tired | does it again on every new source |

The editor still judges. The app does the exhaustive part: it thinks of everything, then argues
against all of it.

---

## 0. What the finder does today

From `windows/Newsroom/Facts.cs` and `Connections.cs`:

* **5 kinds of party:** person, organization, place, thing, event.
* **30 relations in 13 families:** tie, power, money, favor, scrutiny, warning, denial, statement,
  contact, place, harm, other. For example `paid`, `works_for`, `approved`, `warned`, `met_with`.
* **4 detectors:**
  * `chain`: up to 4 sourced facts joining two parties on the board or in the case. Parties with
    more than 60 ties are not followed through.
  * `timing`: three patterns only: money then a favor between the same circles within 4 years; a
    warning then a statement or decision within 5 years; a job and oversight of the same party
    within 6 years.
  * `elsewhere`: a case's party appears in other sources or cases.
  * `similar`: a fact whose meaning vector is very close to one outside the case.
* **2 ways to break a connection:** the over-connected-party cut-off, and an editor dismissing it.

It is sound but narrow. It mostly finds money, jobs and timing, and it finds them the same way
every time.

---

## 1. The model of the world

### 1.1 Kinds of thing (from 5 to 24, each with sub-kinds)

A connection can only be as rich as the things it can join. Every party has one **kind** and
optionally a **sub-kind**. The list lives in `shared/ontology/kinds.json`.

| Kind | Sub-kinds (examples) | Why it matters |
|---|---|---|
| person | official, executive, lawyer, lobbyist, journalist, donor, whistleblower, judge, police officer, academic, family member | roles change what a tie means |
| organization | company, shell company, trust, foundation, nonprofit, agency, ministry, court, police force, military unit, political party, campaign, PAC, union, trade association, think tank, university, hospital, church, media outlet, law firm, accounting firm, bank, fund, criminal group, militia | each sub-kind has its own normal behaviour (§9) |
| office | mayor of X, CEO of Y, chair of a committee, seat on a board | an office persists while holders change; it joins successive holders |
| place | country, region, city, district, building, port, border crossing, site | proximity and jurisdiction |
| address | street address, PO box, registered-agent address, suite | shared addresses are one of the strongest hidden ties |
| identifier | phone, email, web domain, IP, company number, tax number, licence number, vessel IMO, aircraft tail, bank account (masked), crypto wallet | exact matches join parties that use different names |
| asset | property, land parcel, vessel, aircraft, vehicle, artwork, shareholding, intellectual property, licence, permit, concession | who holds what, and how it moves |
| money | a sum with currency and date | sizes, splits and round numbers |
| event | meeting, vote, hearing, election, accident, disaster, protest, raid, transaction, conference, trip, death, launch | anchors in time |
| program | grant program, procurement, project, bailout, subsidy scheme, sanctions program | many parties draw on one program |
| contract | a specific contract, tender or award | the unit of public money |
| law | statute, bill, amendment, regulation, rule, licence condition, treaty | who wrote, changed, waived or broke it |
| case | lawsuit, prosecution, inquiry, arbitration, complaint | scrutiny and its outcomes |
| document | report, memo, filing, email, minutes, audit, leak | who wrote, saw, hid or removed it |
| product | drug, device, chemical, weapon, food, software, financial product | harms and approvals follow products |
| industry | standard sectors (§1.4) | joins stories across companies |
| topic | water safety, election integrity, opioids, surveillance … (open) | joins stories across industries |
| claim | a public assertion: "the water is safe" | statements compared against facts |
| harm | illness, death, loss, pollution, eviction, fraud loss | effects that need causes |
| group | a family, a cohort, a class of victims, a community, an alumni network | collective parties |
| platform | social network, forum, app, marketplace | where speech and trade happen |
| ideology | a movement, a doctrine, a campaign line | shared narratives and coordination |
| time span | a term in office, a fiscal year, a window of a contract | what overlaps what |
| unknown | a party a source mentions but does not name ("a senior official") | kept so a later source can name it |

### 1.2 Relations (from 30 to about 300 in phase 1, growing in layers)

Relations form a tree in `shared/ontology/relations.json`. Each node has a key, a sentence phrase,
a reverse phrase, its parent, the kinds it joins, whether it has a direction, and its qualifiers.
Patterns can match any level: `family:exchange` matches every relation under it.

The top level and examples of what sits beneath:

| Family | Examples |
|---|---|
| **identity** | is the same as, is also known as, formerly named, renamed to, uses alias, shares identifier with, is a front for |
| **kinship** | parent of, child of, sibling of, spouse of, ex-spouse of, in-law of, partner of, godparent of, household member of |
| **social** | friend of, roommate of, classmate of, mentor of, protégé of, best man at, attended wedding of, neighbour of, follows, endorsed |
| **education** | studied at, graduated with, taught at, funded chair at, fellow of, alumni of the same class |
| **employment** | works for, worked for, hired, fired, resigned from, consulted for, contracted staff to, seconded to, interned at, advised |
| **governance** | leads, sits on board of, chairs, is officer of, is trustee of, is director of, is registered agent of, is nominee for, signs for |
| **ownership** | owns, owned, beneficial owner of, holds shares in, acquired, sold, merged with, spun off, subsidiary of, parent company of, controls, nominee shareholder for, leases, mortgaged |
| **membership** | member of, founded, co-founded, joined, left, expelled from, sponsored membership of |
| **office** | holds office, held office, appointed, nominated, confirmed, elected, ran against, succeeded, preceded, deputised for, impeached |
| **money** | paid, received from, funded, donated to, lent to, borrowed from, invested in, guaranteed, forgave debt of, bailed out, paid fine to, settled with, paid bribe to (alleged), billed, refunded, transferred to, laundered through (alleged) |
| **politics** | lobbied, campaigned for, endorsed, voted for, voted against, sponsored bill, amended, blocked, filibustered, drafted for, testified before |
| **favor** | awarded contract to, approved, granted licence to, granted permit to, waived rule for, rezoned for, pardoned, dropped case against, delayed action on, exempted, chose, recommended, pushed for, fast-tracked |
| **regulation** | regulates, inspected, audited, licensed, certified, fined, sanctioned, suspended, banned, recalled, cleared |
| **scrutiny** | investigated, sued, charged, prosecuted, convicted, acquitted, subpoenaed, raided, complained about, audited, exposed, reported on |
| **knowledge** | warned, knew of, was told, was copied on, attended briefing on, read, commissioned report on, received complaint about, flagged |
| **concealment** | denied, withheld, deleted, shredded, redacted, sealed, settled confidentially, gagged (NDA), removed report, took down page, backdated, misreported |
| **statement** | said, claimed, promised, contradicted, retracted, corrected, apologised, praised, criticised, threatened |
| **contact** | met with, called, emailed, messaged, travelled with, dined with, hosted, visited, stayed at property of, flew on aircraft of, attended event with |
| **movement** | travelled to, relocated to, fled to, entered, left, was at (place, time) |
| **place** | located in, registered in, headquartered at, operates in, has address, incorporated in, banks in |
| **production** | makes, supplies, distributes, sells to, buys from, imports from, exports to, ships through, subcontracts to, licenses technology to |
| **harm** | affected, caused, injured, killed, polluted, defrauded, evicted, displaced, exposed to, endangered |
| **response** | compensated, cleaned up, retaliated against, protected, whistleblew on, resigned over, reformed |
| **influence** | owns media, advertises with, sponsored research by, ghost-wrote for, placed op-ed in, funded think tank, astroturfed |
| **coordination** | acted with, shared talking points with, co-signed, filed jointly with, used same lawyer as, used same consultant as, bid alongside |
| **dependence** | depends on, is main customer of, is sole supplier to, is regulated by, is licensed by |
| **opposition** | competes with, opposes, sued, outbid, blacklisted, campaigned against |
| **topic** | is about, is in industry, works on topic, specialises in |
| **other** | is connected to (kept, never matched by a pattern except `family:any`) |

**Qualifiers.** A fact can carry: amount and currency, role or title, start and end date, date
precision, place, share or percent, quantity, the means (cash, wire, in kind), attribution (who
says so), modality (stated, alleged, denied, planned, rumoured), and negation ("did not meet").
Alleged and negated facts are kept and never used as if they were stated (§6.4).

**Old facts.** The 30 relations of today map one to one onto keys in the tree, so the memory needs
no rereading. `paid` stays `paid`, now under `money` under `exchange`.

### 1.3 Reading more out of each source

* **The model names relations in its own words.** A synonym table
  (`shared/ontology/synonyms.json`, thousands of phrases such as "steered the deal to" → `favor`,
  "is the brother-in-law of" → `in_law_of`) maps them onto the tree. Nothing falls into `other`
  just because the list was short. Phrases no synonym covers are kept with their words and counted,
  so the table can grow from real use.
* **Two passes per source (to try).** The first would find parties, with kind, sub-kind, roles
  and identifiers; the second, facts between them, with qualifiers. Small local models may do
  better with two narrow questions than one wide one, but it doubles the reading time. Phase 1
  reads in one pass with the richer schema; two passes are adopted only if the test story
  (`--trial`) shows more facts found without more invented.
* **Deterministic readers** run before the model and need no model: addresses, phone numbers,
  emails, web domains, company and tax numbers, IMO and tail numbers, sums of money, dates and date
  ranges, percentages. They find identifiers exactly, even where the model misses them.
* **Records stay records.** Structured sources (FEC, USAspending, LDA, EDGAR, GLEIF, OFAC, IRS 990,
  LittleSis, Wikidata, ICIJ) map field by field onto relations, as today, and gain the new
  relations they support: officers, addresses, registered agents, subsidiaries, sub-awards.
* **Facets.** Each party gains industry, topics, jurisdiction and sub-kind from its facts, its
  records and Wikidata. Facets are what let a story about a hospital join a story about a
  lobbying firm through their shared topic.

### 1.4 Industries and topics

Industries use a fixed list of about 150 sectors (`shared/ontology/industries.json`, after the
public NAICS 2-to-4-digit groups, in plain words). Topics are open: a short phrase, normalised,
with near-duplicates merged by meaning. A source, a fact and a party can each carry topics.

---

## 2. Connections and their life

A **connection** is a pattern matched on facts, with:

* **id**: a stable signature, as `links.signature` today;
* **pattern**: which of the §4 patterns found it, and its layer;
* **roles**: which party plays which part (payer, official, warned party …);
* **facts**: the fact ids it rests on, in order;
* **for**: the reasons it might be real, each pointing at facts or statistics;
* **against**: what the breakers of §6 found, each pointing at facts or statistics;
* **strength**: how notable it would be if real (0–1);
* **confidence**: how well the evidence supports it, after the breakers (0–1);
* **settle**: what would confirm or refute it, as concrete research steps (§8);
* **status**: `new`, `accepted`, `dismissed`, plus the editor's reason for a dismissal.

Strength and confidence are kept apart on purpose. A shocking connection with thin evidence and a
dull one that is certain are different things, and the board shows both (§10).

---

## 3. How a pattern is written

The built language, exactly as every engine reads it, is `patterns.md`; this section is where it
grows. Phase 2 has slots, roles, `before`, `within`, `circle … has`, `any` and `not` groups, and
the `chain`, `elsewhere` and `similar` operators.

Patterns are JSON files in `shared/patterns/`, one file per family. One pattern:

```json
{
  "id": "exchange.money-then-favor",
  "layer": "sequence",
  "title": "{payer} {m.phrase} {payee} ({m.date}), then {giver} {f.phrase} {taker} ({f.date})",
  "why": "Money, then a favor between the same circles. Timing alone proves nothing; look for who decided and why.",
  "match": [
    { "as": "m", "relation": "family:money", "subject": "payer", "object": "payee" },
    { "as": "f", "relation": "family:favor", "subject": "giver", "object": "taker" }
  ],
  "where": [
    "circle(giver) meets circle(payee)",
    "circle(taker) meets circle(payer)",
    "m before f",
    "within(m, f, P4Y)"
  ],
  "strength": 0.7,
  "breakers": ["base-rate", "routine-procurement", "competitive-award", "ubiquitous-party", "date-uncertain"],
  "settle": ["who signed {f}", "bid records for {f}", "other bidders", "disclosure of {m}"],
  "examples": [ { "facts": "fixtures/patterns/money-then-favor.json", "expect": 1 } ],
  "counterexamples": [ { "facts": "fixtures/patterns/money-then-favor-reversed.json", "expect": 0 } ]
}
```

The language is deliberately small, so three engines stay identical:

* **match**: up to 6 fact slots. Each names a relation (a key, `family:x`, or `any`), and binds
  or reuses role variables for subject and object. A slot may instead match a **party** by kind,
  sub-kind or facet, or a **path** (`path(a, b, ≤3)`) through sourced facts.
* **where**: a fixed set of tests: `before`, `after`, `overlaps`, `within(x, y, duration)`,
  `same`, `different`, `circle(a) meets circle(b)` (the circle of §5.1), `kind(a) is …`,
  `facet(a) shares facet(b)`, `amount(x) ≥ …`, `amount(x) round`, `count(…) ≥ n`,
  `degree(a) ≤ n`, `distinct sources ≥ n`, `not exists (slot …)`.
* **strength**: the pattern's base notability, scaled by rarity and size (§7).
* **breakers**: which §6 breakers to run on every match, beyond the ones every pattern runs.
* **settle**: templates for the research steps of §8.
* **examples / counterexamples**: fixtures every engine must match exactly (§11).

Anything the language cannot express is a named **operator** written once per platform and
checked like the rest (for example `burst`, `community`, `bridge`, `outlier`). Operators are
kept few, and each is specified in `shared/spec/connections-operators.md` when built.

---

## 4. Ways to connect

The seed: about 260 hand-written patterns in 20 layers, each tested on every platform. Generated,
harvested, packed and learned patterns (A–F above) grow from these. Each line is one pattern: what it looks for, and in italics why
an investigator would care. The ids are `layer.name`.

### 4.1 Identity: is this the same party?

1. `identity.shared-identifier`: two parties share a phone, email, company number or wallet. *Different names, one hand.*
2. `identity.shared-address`: two organizations registered at the same street address. *Shells and fronts cluster.*
3. `identity.registered-agent`: many companies share one registered agent or formation agent. *Mass-formation factories.*
4. `identity.shared-officer`: two companies share a director, secretary or signatory. *Common control.*
5. `identity.nominee-officer`: one person is officer of an unusual number of companies. *A professional nominee hides the owner.*
6. `identity.rename-chain`: an organization renamed, reincorporated or re-domiciled. *Old reputation, new name.*
7. `identity.alias-match`: an alias, transliteration or maiden name matches a party. *The same person under another spelling.*
8. `identity.initials-match`: initials, nicknames or a middle name tie two mentions together. *Partial names in leaks.*
9. `identity.domain-registrant`: two web domains share a registrant, name server or analytics id. *Linked websites.*
10. `identity.same-photo`: the same portrait used under two names (picture checksum). *Fake personas.*
11. `identity.same-signature-text`: identical boilerplate, disclaimers or typos across documents. *One author behind "independent" voices.*
12. `identity.successor-office`: a new holder of an office inherits its open matters. *Responsibility outlives the person.*
13. `identity.unnamed-official`: an "unnamed senior official" in one source fits a named party in another (role, date, place). *Naming the anonymous.*
14. `identity.phoenix-company`: a company dissolves and a near-identical one appears with the same people or address. *Debts left behind.*
15. `identity.vessel-reflag`: a vessel changes name or flag. *Sanctions evasion.*
16. `identity.aircraft-reregistration`: an aircraft changes tail number or registered owner. *Hidden travel.*

### 4.2 Direct ties

17. `tie.direct`: a single fact joins two parties of the case. *The plain thread, shown first.*
18. `tie.multiplex`: two parties joined by three or more different kinds of relation. *Business, family and politics at once.*
19. `tie.reciprocal`: A did something for B and B for A. *Mutual benefit.*
20. `tie.repeated`: the same relation between the same pair across many dates. *A standing relationship, not one event.*
21. `tie.first-contact`: the earliest dated fact between two parties. *Where the relationship began.*
22. `tie.last-contact`: the latest fact, and whether it falls before a key event. *Did they part before it went wrong?*
23. `tie.hidden-direction`: a tie stated by one side only, absent from the other side's disclosures. *What one party prefers not to say.*

### 4.3 Paths and chains

24. `chain.shortest`: the shortest path of sourced facts between two board parties (today's chain, kept). *How they are joined.*
25. `chain.all-short`: every distinct path of up to 4 facts, grouped by the middle parties. *All the routes, not just one.*
26. `chain.through-rare`: paths whose middle parties are rare (low degree). *A rare intermediary means more than a famous one.*
27. `chain.through-family`: a path that passes through a family tie. *Business routed through relatives.*
28. `chain.through-office`: a path through an office rather than a person. *Institutional, not personal, ties.*
29. `chain.through-address`: a path through a shared address or identifier. *Hidden common control.*
30. `chain.through-lawyer`: a path through the same law firm, accountant or consultant. *Gatekeepers.*
31. `chain.money-only`: a path made only of money facts. *Funds that move in hops.*
32. `chain.circular-money`: money leaving A and returning to A through others. *Round-tripping.*
33. `chain.layered-money`: money through 3+ hops in a short time with similar sums. *Layering.*
34. `chain.time-respecting`: a path where every fact is later than the one before. *Something could actually have passed along it.*
35. `chain.cross-jurisdiction`: a path that crosses borders or secrecy jurisdictions. *Offshore routing.*
36. `chain.cross-case`: a path joining a party of this case to a party of another case. *Two stories are one.*
37. `chain.board-closure`: two board parties with no path, and the single missing fact that would join them. *What to look for next.*

### 4.4 Shared footprint

38. `share.address`: parties of the case share an address at overlapping times. *Same roof, same desk.*
39. `share.phone-email`: parties share contact details. *Same switchboard.*
40. `share.agent`: same registered agent or nominee. *Same factory.*
41. `share.auditor`: same small auditor. *Same eyes signing off.*
42. `share.lawyer`: same law firm on both sides of a deal. *Conflict of interest.*
43. `share.lobbyist`: same lobbyist for parties on both sides. *Brokered outcomes.*
44. `share.consultant`: same political consultant or PR firm. *Coordinated messaging.*
45. `share.donor`: two officials share an unusual donor set. *Who funds whom.*
46. `share.bank`: same small bank or branch. *Where the money sits.*
47. `share.board`: interlocking directorates. *Who sits on whose boards.*
48. `share.school-cohort`: same school and years. *Old networks.*
49. `share.military-unit`: same unit and years. *Old loyalties.*
50. `share.employer-history`: worked at the same employer at the same time. *Former colleagues.*
51. `share.event`: attended the same small event. *Who was in the room.*
52. `share.trip`: travelled to the same place on the same dates. *Meetings no one announced.*
53. `share.aircraft`: flew on the same aircraft. *Private access.*
54. `share.property`: owned or stayed at the same property. *Hospitality as currency.*
55. `share.club`: members of the same exclusive club or society. *Private networks.*
56. `share.religious-body`: same congregation or order. *Trust networks.*
57. `share.website-infrastructure`: same host, tracking id or template. *Linked campaigns.*
58. `share.wording`: same unusual phrases in public statements on the same days. *Talking points from one source.*
59. `share.bill-text`: bill text copied from a model bill or a company's draft. *Who wrote the law.*
60. `share.typo`: the same typo in documents from supposedly separate parties. *Copy and paste gives the game away.*

### 4.5 Sequences: one thing, then another

61. `exchange.money-then-favor`: money, then a favor between the same circles (today's, kept). *Quid pro quo.*
62. `exchange.favor-then-money`: a favor, then money back to the giver's circle. *Payment after the fact.*
63. `exchange.favor-then-job`: a favor, then a job for the giver or a relative. *Deferred reward.*
64. `exchange.job-then-favor`: a hire from a party's circle, then a favor to that party. *Buying access.*
65. `exchange.gift-then-vote`: gifts, travel or hospitality, then a vote. *Soft money.*
66. `exchange.donation-then-appointment`: donations, then an appointment. *Pay to play.*
67. `exchange.donation-then-contract`: donations, then a contract award. *Contracts for contributors.*
68. `exchange.lobbying-then-amendment`: lobbying, then an amendment matching the lobby's ask. *Purchased wording.*
69. `exchange.loan-then-forgiveness`: a loan, then forgiveness or a write-off. *A gift dressed as a loan.*
70. `exchange.speech-fee-then-decision`: speaking fees, then a decision for the payer. *Paid talks.*
71. `exchange.book-deal-then-favor`: bulk book purchases or a book deal, then a favor. *Indirect payment.*
72. `exchange.relative-hired`: a relative of an official hired by a party the official deals with. *Family as a channel.*
73. `exchange.contract-to-relative`: a contract to a relative's company. *Nepotism.*
74. `revolving.job-then-oversight`: a job with a party and oversight of it close in time (today's, kept). *Revolving door.*
75. `revolving.regulator-to-regulated`: leaves a regulator, joins a company it regulated. *Exit reward.*
76. `revolving.regulated-to-regulator`: leaves a company, joins its regulator. *Regulatory capture.*
77. `revolving.staffer-to-lobbyist`: a legislative staffer becomes a lobbyist before their old committee. *Selling access.*
78. `revolving.prosecutor-to-defence`: a prosecutor joins the firm defending a party they handled. *Switching sides.*
79. `revolving.cooling-off-breach`: a move inside a legal cooling-off period. *A rule broken.*
80. `knew.warning-then-denial`: a warning, then a public denial (today's, kept). *They knew.*
81. `knew.warning-then-silence`: a warning, then no action within the period a rule requires. *Inaction.*
82. `knew.warning-then-harm`: a warning, then the harm warned about. *Foreseeable.*
83. `knew.complaint-then-retaliation`: a complaint or whistleblow, then firing, transfer or a lawsuit against the complainant. *Retaliation.*
84. `knew.report-then-removal`: a report, then it is taken down, sealed or edited. *Concealment.*
85. `knew.inspection-then-pass`: failed inspection, then a pass without a recorded fix. *Paper compliance.*
86. `knew.sell-before-news`: an insider sells or buys before news becomes public. *Insider trading.*
87. `knew.prepared-before-event`: a party prepared (bought, registered, hired) before an event it claimed was a surprise. *Foreknowledge.*
88. `conceal.deletion-after-request`: records deleted after a request, subpoena or inquiry. *Destruction of evidence.*
89. `conceal.backdating`: a document dated before it could have existed. *Backdating.*
90. `conceal.settle-before-trial`: confidential settlement just before testimony. *Buying silence.*
91. `conceal.nda-then-silence`: an NDA, then a witness withdraws. *Gagged.*
92. `conceal.restructure-before-liability`: assets moved or a company split just before liability. *Judgment-proofing.*
93. `conceal.resign-before-finding`: a resignation just before an inquiry reports. *Escaping accountability.*
94. `harm.cause-then-effect`: a decision, product or release, then harm to the parties it reaches. *Causation worth testing.*
95. `harm.cluster-after-change`: a cluster of harms after a change in process, supplier or rule. *A common cause.*
96. `harm.cleanup-by-cause`: the party that caused harm wins the contract to fix it. *Profit twice.*
97. `power.vote-then-reward`: a vote, then a reward to the voter's circle from the beneficiary. *Reward.*
98. `power.appointment-then-ruling`: an appointment, then rulings for the appointer's circle. *Loyalty.*
99. `power.pardon-then-gain`: a pardon or dropped case, then a gain for the pardoner's circle. *Clemency for sale.*
100. `power.rezoning-then-sale`: rezoning, then an insider buys or sells land in the zone. *Land profits.*
101. `power.emergency-then-award`: an emergency declared, then no-bid awards. *Crisis as cover.*
102. `power.rule-change-then-entry`: a rule changes, then a connected party enters the market it opens. *Built for one.*
103. `power.retaliation`: criticism, then an audit, raid or loss of contract for the critic. *Punishing opponents.*
104. `media.coverage-then-ad`: favorable coverage, then advertising or purchase by the subject. *Paid narratives.*
105. `media.acquisition-then-tone`: an outlet bought, then its coverage of the buyer changes. *Ownership influence.*
106. `influence.research-funding-then-finding`: funding a study, then a finding that helps the funder. *Bought science.*
107. `influence.think-tank-then-bill`: think-tank funding, then a bill on its paper's lines. *Laundered policy.*
108. `influence.astroturf`: a grassroots group appears, funded by an interested party. *Fake grassroots.*

### 4.6 Timing and coincidence

109. `time.burst`: an unusual cluster of facts about the same parties in a short window. *Something happened then.*
110. `time.just-before-deadline`: actions just before a reporting, election or legal deadline. *Beating the clock.*
111. `time.just-after-deadline`: actions just after disclosure periods close. *Hiding in the gap.*
112. `time.weekend-holiday`: decisions or filings late on Fridays or holidays. *Burying news.*
113. `time.same-day`: two related facts on the same day. *Coordination.*
114. `time.overlap-terms`: a contract or tie overlapping a term in office. *Conflict while in office.*
115. `time.after-departure`: a reward or tie starting soon after someone leaves office. *Deferred payment.*
116. `time.lead-lag`: one party's actions regularly follow another's. *Who leads whom.*
117. `time.anniversary`: recurring dated payments or meetings. *A standing arrangement.*
118. `time.dormant-revival`: a dormant company revived just before use. *Shelf companies.*
119. `time.gap`: an unexplained silence in an otherwise regular record. *Something missing.*
120. `time.retroactive`: a contract, rule or approval made retroactive. *Covering what already happened.*

### 4.7 Money shapes

121. `money.round-sums`: round, repeated amounts. *Arranged, not earned.*
122. `money.just-under-threshold`: amounts just under a reporting or approval limit. *Structuring.*
123. `money.split-payments`: one obligation split across parties or dates. *Avoiding limits.*
124. `money.straw-donors`: many donations at the cap from one employer or address on one day. *Straw donors.*
125. `money.bundling`: one person collecting many donations. *Hidden influence.*
126. `money.price-outlier`: a contract price far from comparable ones. *Overpayment.*
127. `money.change-orders`: a low bid, then large change orders. *Bid low, bill high.*
128. `money.sole-source-repeat`: repeated sole-source awards to one vendor. *Captured procurement.*
129. `money.pass-through`: money in and out of an intermediary with little kept. *A conduit.*
130. `money.dark-pool`: money entering an entity that does not disclose donors, then political spending. *Dark money.*
131. `money.debt-dependence`: a party heavily indebted to another. *Leverage.*
132. `money.unexplained-wealth`: assets beyond known income. *Where did it come from?*
133. `money.subsidy-and-donation`: a subsidy recipient donating to the subsidy's champions. *Recycled public money.*
134. `money.fine-small-vs-gain`: a fine much smaller than the gain. *Crime that pays.*
135. `money.charity-self-dealing`: a charity paying its trustees' companies. *Self-dealing.*

### 4.8 Structure of the network

136. `net.bridge`: a party that alone joins two otherwise separate groups. *The broker.*
137. `net.hub-new`: a party whose ties grew sharply in a short time. *A rising player.*
138. `net.clique`: a tight group where nearly everyone is tied to everyone. *An inner circle.*
139. `net.star-of-shells`: one party at the centre of many thin companies. *A shell network.*
140. `net.mirror`: two groups with the same shape (same roles, same order). *A repeated playbook.*
141. `net.cut-point`: a party whose removal splits the case. *The linchpin.*
142. `net.structural-hole`: two groups that should be tied (shared interests) but are not. *Deliberate distance?*
143. `net.community`: the case's parties fall into communities; who crosses between them. *Factions and their go-betweens.*
144. `net.homophily-break`: a tie between parties that otherwise never mix. *Unusual pairing.*
145. `net.triangle-closure`: A–B and B–C are tied, and A–C appears later. *Introductions.*
146. `net.ego-change`: a party's whole network changes after an event. *Before and after.*
147. `net.centrality-gap`: a party central to the facts but absent from coverage. *The overlooked.*
148. `net.coverage-gap`: a party prominent in coverage but thin in facts. *Noise, or protected?*

### 4.9 Offices, institutions and rules

149. `office.holder-conflict`: an office holder's private ties to parties the office decides on. *Conflict of interest.*
150. `office.recusal-missing`: a decision by an official with a tie to a party and no recusal on record. *Should have stepped aside.*
151. `office.successor-continuity`: successive holders give the same party the same favor. *Institutional capture.*
152. `office.vacancy-exploit`: decisions made while an oversight office stood vacant. *No one watching.*
153. `rule.waiver-pattern`: a rule waived repeatedly for one party. *The rule does not apply to them.*
154. `rule.selective-enforcement`: a rule enforced against rivals and not allies. *Weaponised regulation.*
155. `rule.author-beneficiary`: whoever drafted a rule benefits from it. *Self-written rules.*
156. `rule.loophole-users`: parties using a new loophole soon after it opened. *Who knew it was coming.*
157. `rule.licence-transfer`: a scarce licence moving to a connected party. *Allocated privilege.*

### 4.10 Place and movement

158. `place.co-location`: parties in the same place at the same time. *They met.*
159. `place.near-harm`: a facility near a cluster of harms. *Proximity.*
160. `place.jurisdiction-shopping`: a party registered where rules are weakest for its business. *Regulatory arbitrage.*
161. `place.secrecy-jurisdiction`: a tie passing through a secrecy jurisdiction. *Hidden owners.*
162. `place.route`: goods or money on a route that avoids a border, sanction or tax. *Evasion routing.*
163. `place.dark-period`: a vessel or aircraft goes dark near a place of interest. *Off the record.*
164. `place.property-cluster`: an official's or relative's properties near public projects. *Insider land.*
165. `place.same-venue`: repeated use of the same private venue by both parties. *A meeting place.*

### 4.11 Industry and topic

166. `industry.cross-sector-actor`: a party active in sectors that rarely mix. *A connector between worlds.*
167. `industry.supply-chain`: case parties joined through supply relations. *Upstream and downstream.*
168. `industry.concentration`: one party dominates a market a decision touched. *Who gained most.*
169. `industry.cartel-signals`: bids that rotate, mirror or never compete. *Bid rigging.*
170. `industry.trade-association-voice`: companies acting through one association. *Collective influence.*
171. `topic.same-topic-other-industry`: the same topic in another industry's story. *The same problem elsewhere.*
172. `topic.topic-migration`: a topic moving between industries over time with the same parties. *A playbook moving on.*
173. `topic.issue-network`: everyone in the memory working on one topic, by side. *The whole field at once.*
174. `topic.converging-topics`: two topics that start sharing parties. *A new story forming.*

### 4.12 Statements against facts

175. `claim.contradicted-by-fact`: a public claim contradicted by a sourced fact. *They said otherwise.*
176. `claim.changing-story`: a party's account changes over time. *Which version is true?*
177. `claim.denial-before-proof`: a denial later contradicted by a record. *The denial is the story.*
178. `claim.promise-broken`: a promise, then a contrary act. *Broken word.*
179. `claim.echo`: several parties make the same claim, all traceable to one origin. *Manufactured consensus.*
180. `claim.timeline-impossible`: a party's account requires being in two places at once. *An alibi that fails.*
181. `claim.numbers-dont-add`: figures in statements that disagree with records. *Cooked numbers.*
182. `claim.missing-disclosure`: a tie a party was required to disclose and did not. *Hidden by omission.*

### 4.13 Documents and knowledge

183. `doc.authorship`: who wrote, edited or approved a document. *Responsibility for words.*
184. `doc.recipients`: who received a warning, memo or report. *Who knew.*
185. `doc.version-drift`: two versions of a document differ on the key point. *What was changed.*
186. `doc.citation-loop`: documents citing each other with no independent base. *Circular evidence.*
187. `doc.leak-match`: a leaked record matching a public filing. *Corroboration.*
188. `doc.redaction-pattern`: what is consistently redacted, by whom. *What they protect.*

### 4.14 Harm and victims

189. `harm.same-victims`: the same victims harmed by several parties of the case. *A coordinated harm.*
190. `harm.unequal`: harm falling on one group while another benefits. *Who pays, who gains.*
191. `harm.repeat-offender`: a party with prior harms of the same kind elsewhere. *A pattern of conduct.*
192. `harm.compensation-gap`: harm without compensation, or compensation to the wrong parties. *Unremedied.*
193. `harm.silenced-victims`: victims who settled, recanted or were retaliated against. *Silenced.*

### 4.15 Absence: what should be there and is not

194. `absent.disclosure`: a required filing missing for a party and period. *Not reported.*
195. `absent.recusal`: (see 150).
196. `absent.bid-record`: an award with no bid record. *No competition.*
197. `absent.minutes`: a meeting with no minutes. *Off the record.*
198. `absent.expected-tie`: parties who should know each other (same office, same deal) with no recorded contact. *Too careful?*
199. `absent.coverage`: a significant fact no source covered. *Under-reported.*
200. `absent.follow-up`: an inquiry that never concluded. *Dropped.*
201. `absent.party`: an unnamed party implied by the facts (money arrives from somewhere). *The missing person.*

### 4.16 Analogy: the same playbook elsewhere

202. `analogy.same-sequence`: the case's sequence of relation families repeats in another case or another party's history. *They have done this before.*
203. `analogy.same-roles`: another story with the same roles (payer, official, vendor) but different names. *A template.*
204. `analogy.same-shape`: another network with the same shape (§4.8, 140). *A franchise of the scheme.*
205. `analogy.known-scheme`: the case matches a named scheme from the library (§4.20). *A known method.*
206. `analogy.same-vendor-elsewhere`: a vendor's pattern in this city repeats in another. *A roving operator.*

### 4.17 Similar meaning (today's, kept and widened)

207. `similar.fact`: a fact elsewhere that says nearly the same thing (today's). *Echoes.*
208. `similar.claim`: a claim elsewhere with nearly the same meaning. *Coordinated lines.*
209. `similar.source`: a source elsewhere about the same events. *Coverage to compare.*
210. `similar.party-profile`: a party with a near-identical profile of facets and ties. *A twin.*

### 4.18 People and roles

211. `role.dual-role`: one person on both sides of a decision. *Self-dealing.*
212. `role.gatekeeper`: a person every route passes through (lawyer, clerk, banker). *The key witness.*
213. `role.fixer`: a person tied to many parties across unrelated cases, never central. *The fixer.*
214. `role.front`: a person with no wealth or history holding major assets. *A front.*
215. `role.proxy-relative`: assets or roles held by a relative of the real party. *Family as cover.*
216. `role.silent-partner`: a party paid by a venture with no visible role in it. *Hidden owner.*
217. `role.whistleblower-path`: who could know, by role and access. *Who might talk.*
218. `role.witness-overlap`: the same person witness to several events. *Someone who saw it all.*

### 4.19 Sources and the record itself

219. `source.independent-corroboration`: the same fact from two or more independent sources (§6.3). *Stronger ground.*
220. `source.record-vs-reporting`: a record line agreeing or disagreeing with reporting. *Check the paper.*
221. `source.first-reporter`: who first reported a fact, and their ties to the parties. *Who wanted it out.*
222. `source.quiet-change`: a source edited after publication on the key point. *Stealth edits.*
223. `source.archive-drift`: the kept copy differs from today's page. *What was removed.*

### 4.20 Named schemes (the library)

The hand-written seed: known schemes, each a composite of the patterns above with its own
explanation and checklist, for example bid rotation; kickback through a subcontractor; ghost
employees; invoice inflation; shell-company procurement; straw donors; dark-money conduit;
regulatory capture; sweetheart lease; land flip on rezoning; trade-based laundering; sanctions
evasion by reflagging; charity self-dealing; astroturf campaign; manufactured scientific doubt;
SLAPP suit against a critic; phoenix company; ownership through nominees. About 40 (224–263),
each with a fixture. They prove the scheme format. The real library is harvested from thousands
of prosecuted and audited cases (B), carried in domain packs (D) and learned from the newsroom's
own findings (F), with no upper limit.

---

## 5. Building blocks the patterns share

### 5.1 Circles

A party's **circle** is the party plus those tied to it by `identity`, `kinship`, `governance`,
`ownership`, `employment` (at the same time), and `membership` of small groups, one step out, two
steps for `identity` and `ownership`. Circles are time-aware: an employee in 2012 is not in the
circle in 2020. Today's circle (works_for, leads, member_of, owns, part_of, founded) is the start.

### 5.2 Time

Dates keep their precision (`YYYY`, `YYYY-MM`, `YYYY-MM-DD`, ranges). `before` holds only when
the order is certain at both precisions, as today's `Before`. A fact with no date can join a
pattern only where the pattern says time does not matter.

### 5.3 Rarity

A party's weight falls as its ties grow (today's `1 / log2(2 + degree)`), now measured within the
party's sub-kind: a ministry with 200 ties is ordinary, a two-person company with 200 is not.

### 5.4 Base rates

The engine counts how often each pattern occurs across the whole memory and, when records allow,
in public data (for example how many contractors in a sector donate at all). A pattern that is
everywhere is weak evidence anywhere. These counts drive the `base-rate` breaker.

---

## 6. Ways to disconnect

Every match runs the general breakers of 6.1 to 6.6, plus those its pattern names. A breaker
can lower confidence, lower strength, or veto. These ~130 are the seed. Domain packs add their
own breakers, and harvested cases add the innocent explanations their defences raised. Each one leaves a plain-language line in the
connection's **against** list, so the editor sees why it was weakened. About 130 breakers in 12
groups.

### 6.1 Wrong identity: it is not the same party

1. `id.common-name`: the name is common (frequency table by country). *Many people share it.*
2. `id.different-birth-year`: birth years or ages disagree.
3. `id.different-middle-name`: middle names or initials disagree.
4. `id.different-place`: home cities or countries disagree at the same time.
5. `id.different-role`: roles incompatible at the same time (a teenager and a CEO).
6. `id.different-identifier`: a company number, tax number or phone that differs.
7. `id.lifespan`: a fact dated after the party's death or before birth or founding.
8. `id.company-dissolved`: a company acting after its dissolution (unless the pattern is phoenix).
9. `id.name-collision-org`: same name, different jurisdiction or sector.
10. `id.translit-only`: matched only through a loose transliteration.
11. `id.merge-disputed`: an editor split this party before (today's split).
12. `id.homonym-in-source`: the source itself distinguishes two people with the name.
13. `id.weak-alias`: an alias found once, in a weak source.

### 6.2 Time breaks it

14. `time.wrong-order`: the effect comes before the cause.
15. `time.too-far`: the gap is longer than the pattern's window, or than plausible for the kind.
16. `time.uncertain`: precision too coarse to order the facts.
17. `time.before-tie`: the favor came before the parties were connected.
18. `time.after-tie`: the tie ended before the favor.
19. `time.out-of-office`: the official was not in office at the decision date.
20. `time.scheduled-earlier`: the favor was scheduled or required before the money.
21. `time.regular-cycle`: the "timed" event is on a fixed calendar (annual budget, quarterly report).
22. `time.reporting-date`: a fact's date is its publication date, not when it happened.

### 6.3 The sources do not hold it up

23. `src.single-source`: only one source supports a key fact.
24. `src.not-independent`: the sources share an origin (wire copy, a press release, one another).
25. `src.circular`: the sources cite each other in a loop.
26. `src.retracted`: a source was retracted or corrected on the point.
27. `src.opinion`: the fact came from an opinion piece or a quote of an opinion.
28. `src.interested`: the only source is a party with a stake (a rival, a litigant).
29. `src.anonymous-only`: rests only on anonymous sourcing.
30. `src.low-trust-domain`: a source from a domain the editor marked untrusted.
31. `src.satire-or-fiction`: satire, fiction, a hypothetical or a scenario.
32. `src.machine-translated`: read from a machine translation where the meaning is close.
33. `src.quote-weak`: the quote does not clearly state the relation (re-checked word by word).
34. `src.stale-copy`: the kept copy differs from the page and the fact is only in the old copy.
35. `src.aggregator`: an aggregator or content farm with no original reporting.

### 6.4 What the facts actually say

36. `fact.alleged`: the fact is an allegation, not a finding.
37. `fact.denied-with-evidence`: denied, and the denial cites a record.
38. `fact.negated`: the source says it did not happen.
39. `fact.planned-not-done`: planned or proposed, not done.
40. `fact.rumoured`: rumour or speculation.
41. `fact.hedged`: "may have", "reportedly", "according to".
42. `fact.rejected`: an editor rejected the fact (today's).
43. `fact.contradicted`: another fact of equal standing contradicts it.
44. `fact.amount-mismatch`: sums disagree between sources.
45. `fact.direction-unclear`: who paid whom is not clear from the quote.

### 6.5 It is ordinary

46. `norm.base-rate`: the pattern is common for parties of this kind (§5.4).
47. `norm.ubiquitous-party`: the party is tied to nearly everything (today's cut-off, now graded).
48. `norm.industry-practice`: routine in the industry (all contractors in the sector lobby).
49. `norm.small-sum`: the sum is trivial against the favor or the payer's normal giving.
50. `norm.everyone-donates`: the payer gave to all sides.
51. `norm.public-event`: the "meeting" was a public event with hundreds present.
52. `norm.official-duty`: the contact was part of the official's normal duties (a regulator meets those it regulates).
53. `norm.big-city`: co-location in a large city, or a busy venue.
54. `norm.same-school-large`: a large school or a large cohort.
55. `norm.common-address`: a shared address that is a known registered-agent address or a big office tower.
56. `norm.common-lawyer`: a dominant firm used by most of the market.
57. `norm.common-phrase`: shared wording that is standard legal or industry language.
58. `norm.public-information`: "foreknowledge" of something already public.
59. `norm.market-wide`: insider trading that matches a market-wide move.

### 6.6 There is a good explanation

60. `alt.competitive-award`: the award followed open competition with several bidders, and the winner was cheapest.
61. `alt.formula-grant`: a grant allocated by formula, not discretion.
62. `alt.legal-requirement`: the action was legally required.
63. `alt.court-order`: a court ordered it.
64. `alt.prior-commitment`: it was committed before the tie existed.
65. `alt.independent-body`: an independent body decided, not the tied party.
66. `alt.unanimous`: a unanimous vote, where the tied official's vote changed nothing.
67. `alt.recused`: the official recused.
68. `alt.disclosed`: the tie was properly disclosed and approved.
69. `alt.cooling-off-respected`: the move respected the cooling-off rule.
70. `alt.qualified`: the hire was the best qualified by the public record.
71. `alt.market-price`: the price is in line with comparables.
72. `alt.other-cause`: the harm has a documented other cause.
73. `alt.coincident-trend`: the change matches a regional or national trend.
74. `alt.policy-consistent`: the official acted this way before the tie existed (consistency over time).
75. `alt.opposite-acts`: the official also acted against the payer's interests.
76. `alt.benefit-elsewhere`: the favor mostly benefited someone else.

### 6.7 The structure does not hold

77. `net.hub-only`: the path runs only through hubs.
78. `net.long-path`: the path is long compared to typical paths between random parties.
79. `net.weak-links`: the path has a weak link (alleged, single-sourced, uncertain identity).
80. `net.time-violating-path`: the path cannot carry anything in time order.
81. `net.random-baseline`: random pairs of comparable parties are joined just as often.
82. `net.community-internal`: a "bridge" that sits inside one community.
83. `net.size-artifact`: a burst or clique that comes from one big source listing many names.

### 6.8 Money that is not what it seems

84. `money.refund`: the transfer was a refund or a repayment.
85. `money.salary`: an ordinary salary or published fee.
86. `money.public-rate`: paid at a published rate.
87. `money.different-currency`: a sum comparison across currencies or decades without adjustment.
88. `money.aggregated`: a total of many small items presented as one payment.
89. `money.declared`: properly declared and taxed.

### 6.9 Statements that are not contradictions

90. `claim.different-scope`: the claim and the fact are about different things or times.
91. `claim.updated-in-good-faith`: the change followed new information, said openly.
92. `claim.paraphrase`: the "contradiction" is a paraphrase difference.
93. `claim.quoted-out-of-context`: the full quote reverses the meaning.

### 6.10 Analogy that does not fit

94. `analogy.surface-only`: the match is on relation names, not roles and order.
95. `analogy.different-scale`: orders of magnitude apart.
96. `analogy.different-law`: different legal setting, so the same act means something else.

### 6.11 Editors

97. `ruling.dismissed-before`: the editor dismissed this connection or its signature (today's).
98. `ruling.dismissed-similar`: the editor dismissed many of this pattern with these parties.
99. `ruling.reason`: a dismissal reason that applies here ("same name, different person").
100. `ruling.protected-party`: a party the editor marked as not to be connected without review (minors, victims, sources).

### 6.12 Safety and fairness

101. `safe.private-individual`: a private person with no public role; confidence must be higher to show.
102. `safe.minor`: anyone under 18 is never a pattern role, only a victim.
103. `safe.victim`: a victim is never cast as a perpetrator by a pattern.
104. `safe.confidential-source`: confidential sources stay out unless asked (today's rule).
105. `safe.protected-traits`: race, religion, ethnicity, sexuality or health are never a connector by themselves (shared religion as a trust network needs another tie).
106. `safe.guilt-by-association`: a link built only from social ties is never shown as wrongdoing.
107. `safe.defamation-language`: the wording stays "possible" and names the uncertainty.

The remaining breakers (108–130) are the pattern-specific ones the library needs: for example
`procurement.framework-call-off` (a call-off from an existing framework is not a new award),
`lobbying.registered-generic` (registered on a broad issue, not the decision),
`trading.pre-planned-10b5-1` (a pre-planned trading plan), `vessel.ais-coverage-gap` (a known
blind spot, not going dark), `donation.matched-employee-program`.

---

## 7. Scoring

* **Strength** = the pattern's base strength × rarity of its parties (§5.3) × size (sums, the
  number of facts, the office's power) × novelty (not already in the case's draft), capped at 1.
* **Confidence** starts from the facts: each fact contributes by its status (record, accepted,
  found), independent sources (§6.3), identity certainty and date precision. It is combined in
  log-odds so many weak supports do not add up to certainty, and the weakest link caps a chain.
  Each breaker then subtracts a fixed amount in log-odds (its **weight**), or vetoes.
* **Learned weights.** Each pattern and breaker keeps a count of editor acceptances and
  dismissals, as a Beta(1+accepted, 1+dismissed) adjustment to its weight. The update rule is
  fixed and the same on all platforms, so the checks can test it. The newsroom tunes the engine
  to its own judgement without any training run.
* **Shown when** confidence ≥ 0.25 and strength ≥ 0.2, or the editor turns on "show weak leads".
  Each case keeps at most 60 new connections at once, best first in each layer, so the board
  never floods.

---

## 8. From connections to stories

This is where the app should be better than any single human: it keeps every thread in mind at
once and argues both sides of each.

1. **Hypotheses.** Connections that share parties and fit in time are grouped into hypotheses:
   a short account ("The contract followed the donations, through the councillor's brother-in-
   law"). Each lists its cast, timeline, the connections it rests on, and the money, motive,
   means and opportunity the facts show or do not show.
2. **Competing hypotheses.** For each hypothesis the engine also builds the best innocent
   account from the breakers that fired (§6.6), and any rival guilty account (someone else
   benefited). They are laid out side by side in a matrix of evidence: facts down the side,
   hypotheses across, each cell for, against or neutral. This is the Analysis of Competing
   Hypotheses method intelligence analysts use, applied to sourced facts.
3. **The sceptic.** A model pass is given the hypothesis and its facts and asked only one thing:
   what would make this wrong? Its answers become research steps, never facts.
4. **Settle it.** Every connection and hypothesis lists the steps that would confirm or refute
   it, made from its pattern's `settle` templates: which record to pull (a bid file, a donor
   filing, a company register entry), who to ask, which date to pin down. Steps that the app's
   own research legs can do (§research.md) are offered as one click.
5. **Watch it.** A hypothesis can be watched: new sources that touch its parties rerun its
   patterns and breakers, and the editor sees when it gets stronger or weaker.
6. **Draft from it.** An accepted hypothesis feeds the drafting desk with its cited facts and its
   against list, so the draft states the uncertainty as well as the claim.

Built in phase 9: `stories.md` is the contract. The hypotheses tab, with its one-click settle
steps and watching, came with phase 10 (`board.md`).

---

## 9. Normal behaviour

Breakers of §6.5 need to know what is ordinary. The engine keeps, per sub-kind and per sector,
counts of relations, typical sums, typical gaps in time and typical degrees, from the memory and
from bulk public records where the app already reads them. A pattern's surprise is measured
against these. A newsroom that has read a lot knows more about what is normal, and finds fewer
false leads.

---

## 10. On the board and in the app

* **Strings by layer.** Each string's colour and style says its layer (identity, money, power,
  knowledge, place …) and its line weight says confidence. Dashed strings are hypotheses.
* **For and against.** Every connection opens to its facts with their quotes, the reasons for,
  the reasons against, and the steps to settle it.
* **Filters.** By layer, by pattern, by party, by time window, by confidence; "show weak leads";
  "show what was dismissed".
* **Why not?** An editor can pick two parties and ask why they are not connected. The answer
  shows the nearest paths and the breakers that stopped each one.
* **Dismiss with a reason.** Dismissals take a reason from a short list (same name, different
  person; ordinary; wrong timing; weak source; explained), which trains §7.
* **Hypotheses page.** A case tab with the hypotheses, the competing-hypotheses matrix and the
  research steps.

---

## 10a. Where things live

* **Definitions are files.** Kinds, relations, synonyms, industries, patterns, breakers, lenses,
  seed schemes and domain packs are JSON in `shared/` (and pack folders the editor imports). They
  are knowledge: reviewed in pull requests, compared between versions, shared as folders, and
  each carries its own fixtures. An imported pack is copied into the memory folder and indexed in
  the database for speed, but its files stay the master copy.
* **What the newsroom learns is in the memory database.** Parties, facts, identifiers, base-rate
  counts, generated shapes, harvested templates, learned patterns, connections and rulings are
  tables in the encrypted SQLite memory, as facts and links are today. Learned and harvested
  patterns can be exported as a pack.
* **Vectors suggest, the engine decides.** Meaning vectors (already used by `similar`) find
  candidates: the relation a free phrase most resembles, harvested schemes like this case, cases
  with the same playbook, names that may be one party, topics to merge. A connection is still made
  only by the exact engine from sourced facts, so small floating-point differences between
  platforms never change what reaches the board.

---

## 11. Checks and parity

* Every pattern and breaker file ships its own example and counterexample facts. The check runner
  loads all of them and prints one PASS line per pattern and per breaker, so the parity job
  compares hundreds of lines across Windows, macOS and Linux. A pattern that one engine reads
  differently fails CI.
* Today's checks 26–29 (chain, timing, elsewhere, dismissed stays dismissed) must pass unchanged
  when the old detectors become patterns: the new engine is first proven to reproduce the old one.
* Scoring is deterministic: fixed weights, fixed rounding (3 places, as today), stable ordering
  by score then signature.
* Speed budget: finding connections for a case over a memory of 100,000 facts in under 5 seconds
  on the recommended machine; patterns are indexed by relation family so most never run. The
  check for it allows 8 seconds, as it runs on shared build machines (`checks.md` §3c).

---

## 12. Phases

Each phase is its own PR with a `version:minor` label, and ends with all three apps passing the
same checks.

| Phase | What lands | Done when |
|---|---|---|
| **1. Ontology** (built) | `kinds.json`, `relations.json` (tree), `synonyms.json`, `industries.json`; old relations unchanged; facts gain the source's wording, modality (including "did not happen") and qualifiers; parties gain finer kinds; identifier reader; one-pass extraction with the richer schema | checks 52–57 pass on all three platforms; old memories open unchanged |
| **2. Engine** (built) | pattern language and engine; today's 4 detectors rewritten as patterns | checks 26–29 pass through the engine; pattern fixture PASS lines match on all platforms |
| **3. Breakers and scoring** (built) | §6.1–6.4 and 6.11–6.12 breakers; strength and confidence; for and against lists | each breaker's fixture passes; dismissed-reason learning tested |
| **4. Seed library** (built) | §4.1–4.7 and 4.9–4.15 patterns; circles with time; base rates; §6.5–6.10 breakers | ~200 pattern and ~100 breaker PASS lines identical across platforms |
| **5. Generate** (built) | motif enumeration ranked by surprise (A); unnamed patterns; naming one adds it to the library; network operators (§4.8) | a planted unusual shape is found without a pattern for it; speed budget met |
| **6. Domain packs and lenses** (built) | pack format, import and export, authorship; lens × domain questions (C, D); the first packs | a pack written as data alone finds its fixture cases on all platforms |
| **7. Harvest** (built) | the scheme harvester over public enforcement records (B); merging templates; counts | harvested templates from fixture press releases match on all platforms |
| **8. Predict, learn, brainstorm** (built) | link prediction to research steps (E); learned patterns from accepted links (F); free brainstorm that must prove itself (G) | an accepted link becomes a pattern that finds its twin in another case |
| **9. Stories** (built) | hypotheses, competing-hypotheses matrix, sceptic pass, settle steps, watching | hypothesis fixtures produce the expected accounts and steps |
| **10. Board and app** (built) | layered strings, for/against panel, filters, why-not, dismissal reasons, hypotheses tab, packs page | screens match across platforms (the temporary Mac pipeline, or a Mac) |
| **11. Website** (built) | the site describes the engine as it now is | copy only claims what the app does |
| **12. Deferred patterns: the language as it is** (built) | `time.gap`, `office.vacancy-exploit`, `topic.topic-migration`, `doc.leak-match`, written in the phase 2 language with no engine change | each pattern's fixture, with its near misses, passes on all platforms |
| **13. Deferred patterns: new relations** (built) | `due_by`, `uses_exemption`, `disclosed`, `cites`, `version_of`, `went_dark` in `relations.json` with their wordings; `time.just-before-deadline`, `time.just-after-deadline`, `place.dark-period`, `doc.citation-loop`, `doc.version-drift`, `tie.hidden-direction`, `rule.loophole-users`; the `time.regular-cycle` breaker (§6.2) | each fixture passes on all platforms; the tree still has 29 families |
| **14. Deferred patterns: names and source kinds** (built) | the tests `name(x) fits name(y)` (with `nicknames.json`) and `s.source is k`; `identity.initials-match`, `absent.coverage`; fixtures may give their sources | both fixtures pass on all platforms |
| **15. Deferred patterns: paths** (built) | the operators `routes`, `crosscase`, `closure` (`patterns.md` §7.1) in `reach.json`: `chain.all-short`, `chain.cross-case`, `chain.board-closure`; fixtures may say which other case holds a source | the three fixtures pass on all platforms |
| **16. Deferred patterns: traces** (built) | unnamed people kept by extraction, one party per source; the tests `unnamed(x)`, `role(a) fits role(b)`, `a same-source b` (`patterns.md` §4.4); the operators `samephoto` and `typo` (§7.2) over the board's picture checksums and the misspellings the desk keeps (`misspellings.json`); `identity.unnamed-official`, `identity.same-photo`, `share.typo`; fixtures may give pictures and source bodies | the three fixtures and check 57a pass on all platforms |

Phase 4 built most of §4.1–4.7 and 4.9–4.15 under the ids listed there, plus a few more of its
own (`shared/patterns/`). It left 19 for later, because they needed what the app did not yet read.
Phase 12 found four of them expressible after all:
- `time.gap`: absent slots can say "no record in between".
- `office.vacancy-exploit`: a holder's `until` and an absent holder at the decision's date.
- `topic.topic-migration`: six slots are enough.
- `doc.leak-match`: the finer kinds `document/leak` and `document/filing`.

Phase 13 added six relations, so that seven more could be written:
- `due_by` (a deadline: the fact's date, with what was due as its value):
  `time.just-before-deadline`, `time.just-after-deadline`.
- `went_dark` (a vessel or aircraft reported to stop transmitting): `place.dark-period`. It reads
  what sources report; it does not read position data.
- `cites`: `doc.citation-loop`.
- `version_of`: `doc.version-drift`. It reads a reported revision; it does not compare kept copies.
- `disclosed`: `tie.hidden-direction`.
- `uses_exemption`: `rule.loophole-users`.

Phase 14 gave the language two tests (`patterns.md` §4):
- `name(x) fits name(y)`: `identity.initials-match`, two person parties tied to one organization
  whose names fit by initials or nicknames.
- `s.source is k`: `absent.coverage`, a large sum, favor or harm from a public record that no news or
  web source on file covers.

Phase 15 added three path operators (`patterns.md` §7.1):
- `routes`: `chain.all-short`, two ends joined by two or more shortest routes, named together.
- `crosscase`: `chain.cross-case`, a case party's shortest route to a party that only other cases'
  sources name, with that case's label.
- `closure`: `chain.board-closure`, two board parties nothing joins, and one source that names a
  party near each. It never adds the missing tie (§13); it says which source to read for one.

Phase 16 read what the earlier phases could not, and built the last three:
- Extraction keeps people a source describes without naming ("an unnamed senior official at …"),
  each one party within its source (`research.md` §7). Three tests (`patterns.md` §4.4):
  `unnamed(x)`, `role(a) fits role(b)` and `a same-source b`. `identity.unnamed-official`: an
  unnamed person at a body may be a named person in a post that fits at the same body, from another
  source, not gone before. A fit is a question for a source, never a name to print (§6.12).
- `samephoto`: `identity.same-photo`, two parties shown with the same picture, by the checksum of
  the board's picture files (`patterns.md` §7.2).
- `typo`: `share.typo`, rare known misspellings shared by a case source and a source from another
  site. The desk keeps each source's misspellings, from a list in `shared/ontology/misspellings.json`
  rather than a whole dictionary, so a word is only flagged when it is certainly wrong.

§6.5–6.10 are built as breakers, most as rules in the pattern language (breakers.md §6).

Phase 1 and 2 are the foundation, and nothing in them is visible to an editor except better
facts. Phases 5 to 8 are what take it past any list, and past any one person.

---

## 13. What this will not do

* It will not state a connection as fact. It will not invent a fact to complete a pattern.
* It will not treat protected traits, social ties alone or proximity alone as wrongdoing.
* It will not send any of this anywhere: patterns run on the computer, like everything else.
* It will not replace the editor. It does the exhaustive part, so the editor can do the judging.
