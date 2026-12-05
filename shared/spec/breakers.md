# Breakers and scoring: how a connection is weighed

Status: **built** (connections phases 3, 4 and 6). The exact contract every engine follows;
`connections.md` §6 and §7 are the design it grows toward.

A pattern says a connection might be there. Breakers are the reasons it might not be: each looks
at the link's facts, sources, parties and the editors' past rulings, and either says nothing,
writes a line against the link and lowers its confidence, or vetoes it. Every link then carries
two separate numbers: **strength** (how much it would matter if real) and **confidence** (how well
the evidence holds it up), and two lists: **for** and **against**, in plain words.

---

## 1. Files

`shared/breakers/index.json` lists the breaker files in order; each file is one group. Domain packs
carry breaker files of the same form, every breaker in them a rule (§6), and their breakers weigh
links after these (`packs.md` §3–4):

```json
{ "group": "sources", "breakers": [
  { "id": "src.single-source", "weight": 0.6, "text": "Every fact here comes from one source: {source}." },
  { "id": "src.satire-or-fiction", "veto": true, "text": "{source} is satire.", "domains": ["theonion.com"] }
] }
```

| Field | Meaning |
|---|---|
| `id` | names the breaker; unique; without `each`, also the code that runs it |
| `each` | when present, the breaker is a **rule** written in the pattern language (§6), not code |
| `weight` | log-odds taken off confidence when it fires (before learning, §4) |
| `veto` | when true, a link it fires on is not shown at all |
| `text` | the template for each line it writes (§2) |
| anything else | the breaker's parameters, named below |

Breakers run in index then file order, every breaker on every link. A breaker fires when it
writes at least one line; its weight counts once however many lines it writes. An unknown id
without `each`, or an id listed twice, stops the files from loading.

The files: `identity`, `time`, `sources`, `facts`, `editors`, `safety` (phase 3, §3), then `norm`,
`alt`, `net`, `money`, `claims`, `analogy` and `specific` (phase 4: `connections.md` §6.5 to 6.10
and the pattern-specific ones), about 100 breakers in all.

## 2. What a breaker sees

* the link's facts, in the link's order; its **parties**: every subject and party object of its
  facts, in first-seen order;
* every stored fact (including those whose modality is `not`; never rejected ones);
* each source's title, URL, date (as stored, the first 10 characters) and whether it is
  confidential, and the case's own sources;
* each party's finer kind (`actors.fine`, phase 1);
* the editors' rulings: every link of any case an editor accepted or dismissed, with its pattern,
  its facts, its reason and the breakers that were against it.

Placeholders: `{party}` a party's name; `{fact}` a fact's sentence (`Fact.Sentence`); `{source}` a
source's title; `{domain}` its host, lower case, without `www.`; `{date}` a date; `{count}` a number;
`{amounts}` sums joined by `, `; `{reason}` a dismissal reason's text; `{parties}` names joined by
` and `. Words are compared lower case; "contains" is ordinal on the lower-case text.

## 3. The breakers

Identity (`identity.json`)

| id | weight | fires, for each party or fact in order |
|---|---|---|
| `id.single-word-name` | 0.4 | a person party (fact kind `person`) whose normalised name (`Ontology.Norm`) is one word |
| `id.common-name` | 0.3 | a person party whose normalised name has two or three words, the last in `surnames` |

Time (`time.json`)

| id | weight | fires |
|---|---|---|
| `time.uncertain` | 0.3 | link kind `timing`; for each fact whose date is exactly 4 characters |
| `time.reporting-date` | 0.3 | for each fact whose date is 10 characters and equals its source's date |
| `time.tie-ended` | 0.8 | for each pair of link parties joined by a *tie fact* (below), when every such fact has an `ends` date and each is certainly before the link's latest date (`Connections.Before`) |
| `time.before-tie` | 0.8 | for each pair of link parties joined by a tie fact, when every such fact's date is certainly after the link's latest date |

A *tie fact* is any stored fact, other than the link's own and other than those whose modality is
`not`, whose relation is a circle relation
(`patterns.md` §4.1) and that joins the two parties in either direction. The latest date is the
greatest of the link's fact dates under `Before`, scanning in order and replacing it only when
the next is certainly later; undated facts are skipped. Pairs are taken in party order (first
with each later one). `{date}` is the tie's `ends` (or date); `{fact}` the tie's sentence.

Sources (`sources.json`)

| id | weight | fires |
|---|---|---|
| `src.single-source` | 0.6 | the link has 2 or more facts and all come from one source |
| `src.not-independent` | 0.5 | 2 or more distinct sources, all with the same domain |
| `src.opinion` | 0.5 | for each source whose lower-case URL contains one of `paths` or title contains one of `titles` |
| `src.satire-or-fiction` | veto | for each source whose domain is in `domains` or ends with `.` + one, or whose title contains `satire` |
| `src.aggregator` | 0.3 | for each source whose domain is in `domains` or ends with `.` + one |
| `src.anonymous-only` | 0.6 | for each fact whose quote contains one of `markers` |
| `src.quote-weak` | 0.4 | for each fact and each of its parties (subject, then party object) whose normalised name has words of 3 or more characters (UTF-16 code units), when none of them is a word of the normalised quote |

Sources are taken in the order their facts first appear.

Facts (`facts.json`)

| id | weight | fires, for each fact |
|---|---|---|
| `fact.alleged` | 0.8 | modality `alleged` |
| `fact.contradicted` | 0.8 | modality `disputed` (`text`), or a stored fact from another source with the same subject, relation, object and value has modality `not` (`text-other`, `{source}` that source) |
| `fact.planned-not-done` | 1.0 | modality `planned` |
| `fact.hedged` | 0.4 | modality `reported`, or modality `stated` and the quote contains one of `markers` |
| `fact.rumoured` | 0.6 | the quote contains one of `markers` |
| `fact.amount-mismatch` | 0.5 | stored facts with the same subject, relation, object and value carry two or more different non-empty amounts (`{amounts}` in first-seen order) |

Editors (`editors.json`)

| id | weight | fires |
|---|---|---|
| `ruling.dismissed-similar` | 0.7 | for each link party: at least `count` dismissed links of the same pattern include that party |
| `ruling.reason` | 1.0 | for each dismissed link with a reason that shares 2 or more parties with this one (`{parties}` the shared ones, in this link's order); a reason in `stronger` doubles the weight |

Safety (`safety.json`)

| id | weight | fires |
|---|---|---|
| `safe.private-individual` | 0.7 | for each party whose finer kind is `person/private individual` |
| `safe.victim` | veto | for each fact in family `harm` whose subject's finer kind is in `kinds` |
| `safe.confidential-source` | veto | for each fact whose source is confidential and not one of the case's sources |
| `safe.protected-traits` | veto | the link has 2 or more facts and every one touches a party whose finer kind is in `kinds` (`{party}` the first such party) |
| `safe.guilt-by-association` | 0.8 | every fact's relation is under one of `branches` |

Code breakers of phase 4 (the rest of phase 4 are rules, §6):

| id | file | weight | fires |
|---|---|---|---|
| `norm.base-rate` | norm | 0.5 | with `kind` the subject kind of the link's first fact: of the distinct subjects of that kind among usable facts (`total`), at least `min` (5) and at least `share` (0.3) × `total` are subjects of a usable fact with the first fact's relation (`count`) |
| `net.hub-only` | net | 0.7 | link kind `chain`, 3 or more link parties, and every party but the first and last has at least `degree` (25) usable facts (`{parties}` those, joined by ` and `) |
| `net.community-internal` | net | 0.5 | link kind `chain`, 3 or more link parties, and the circles (`patterns.md` §4.1) of the first and last party share at least `shared` (3) parties that are not link parties (`{parties}` the two, `{count}`) |
| `net.size-artifact` | net | 0.5 | every link fact comes from one source, and that source has at least `facts` (25) stored facts (`{source}`, `{count}`) |
| `net.random-baseline` | net | 0.5 | link kind `chain`, 2 or more link parties; with `total` the graph's named parties less one, `total` is at least `min` (20) and the parties within two steps of the first party (not itself; `count`) are at least `share` (0.5) × `total` |

`norm.base-rate` fills `{count}`, `{total}`, `{party}` (the first fact's subject name) and
`{phrase}` (its relation's phrase). `net.random-baseline` fills `{party}`, `{count}` and `{total}`.

**Dismissal reasons** (`editors.json`, `reasons`): `identity` "Same name, different party",
`ordinary` "Ordinary for parties like these", `sources` "The sources do not hold it up",
`timing` "The timing does not work", `explained` "There is a good explanation", `other` "Not
relevant". `JudgeLink` stores a reason only with `dismissed`, and only one of these keys.

## 4. Confidence

All in double precision, in this order:

1. Each fact's **support**: `record` 2.0, `accepted` 1.5, anything else 0.5; plus 0.5 when a
   stored fact from another source has the same subject, relation, object and value, a modality
   other than `not`, and is not rejected (a **for** line: `{fact}: also in {count} other
   source(s)`, `source` when one).
2. **Evidence** = the smallest support (the weakest fact caps the link), plus 0.25 for each
   distinct source beyond the first, at most 0.75 (**for**: `{count} independent sources`, when 2
   or more).
3. **Record**: with `a` accepted and `d` dismissed rulings of the same pattern, when `a + d > 0`,
   add `0.5 × ln((1 + a) / (1 + d))` (**for** when positive: `Editors accepted {a} of {a+d} links
   like this`; **against** when negative: `Editors dismissed {d} of {a+d} links like this`).
4. **Breakers**: subtract each fired breaker's weight × its learned factor, where the factor is
   `(1 + right) / (1 + wrong)` clamped to [0.5, 2]: `right` counts dismissed rulings whose against
   list has the breaker, `wrong` accepted ones.
5. **Confidence** = `1 / (1 + exp(−x))`, rounded to 3 places (halves to even).

**Strength** = the pattern's score (`patterns.md` §6, or the operator's) capped at 1, rounded to 3
places. The link's **score**, which orders it, is `round(pattern score × confidence, 3)`, where the
pattern score is the already rounded one.

A link is kept when no breaker vetoes it and its confidence is at least 0.25. Each set then
orders and limits as in `patterns.md` §1, by this score.

**Lines.** For lines come in the order above. Against lines are `{id}\t{text}`, breakers in
order, each breaker's lines in the order it writes them, then the record line when negative.
Stored with the link (`links.support`, `links.against`, each joined by `\n`).

## 6. Rules: breakers as data

A breaker with `each` is a small search, written in the pattern language (`patterns.md` §3–§5):

```json
{ "id": "alt.opposite-acts", "weight": 0.6, "each": "fact",
  "text": "{s} also acted against {o}: {g.phrase} it ({g.date}).",
  "match": [ { "as": "g", "relation": ["family:scrutiny", "voted_against"], "subject": "s", "object": "o", "party": true } ],
  "where": [ "f.relation in family:favor" ] }
```

| Field | Meaning |
|---|---|
| `each` | `link` (once), `fact` (each link fact in order), `pair` (each two link facts, in order: first with each later) or `party` (each link party in order, §2) |
| `match` | extra slots, searched over all usable facts; may be empty; may end with absent slots |
| `where` | tests, as for patterns |
| `kinds` | when given, the rule only runs on links of these kinds |
| `patterns` | when given, the rule only runs on links whose pattern id starts with one of these |
| `except` | when given, the rule never runs on links whose pattern id starts with one of these |
| `none` | when true, the rule fires when the search finds nothing |

What the search is given: slots `l1` … `l9`, the link's facts in order (as many as it has, at most
9); with `fact`, slot `f` and roles `s` (its subject) and `o` (its object, when a party); with
`pair`, slots `f` and `f2` and roles `s`, `o`, `s2`, `o2`; with `party`, role `p`. Given slots
hold their fact and are never anchored or checked against each other; a `match` slot never takes
a link fact. The search is not anchored to the case and its slots ignore `dated`. The given slots
come first (`l1` …, then `f`, `f2`), then the rule's own, so `match` slots may not use those names.

For each item the rule runs the search and stops at the first match. It writes one line, the
`text` filled as a pattern title is (`patterns.md` §5) from that match, when a match is found (or,
with `none`, from the given slots and roles alone when none is). Lines come in item order.

## 7. Fixtures and checks

`shared/fixtures/breakers/<id>.json` for every breaker:

```json
{
  "facts": [ … as in patterns.md §8, plus "amount", "until" … ],
  "sources": [ { "id": 1, "title": "…", "url": "https://…", "date": "2019-04-01", "confidential": false } ],
  "fine": { "3": "person/private individual" },
  "case": [1],
  "rulings": [ { "pattern": "timing.money-then-favor", "status": "dismissed", "reason": "identity",
                 "facts": [1, 2], "against": ["src.single-source"] } ],
  "links": [ { "kind": "timing", "pattern": "timing.money-then-favor", "facts": [1, 2] } ],
  "expect": [ ["line written for link 1", "…"], [] ]
}
```

For each breaker in order the runner runs it alone on each fixture link and compares the lines it
writes with `expect` (an empty list: it must not fire), then prints `PASS Breaker {id}`. These
lines follow the pattern checks (`checks.md` §3b). Fixtures may give `fine` (finer kinds by party
id), used by rules' `fine(…)` tests and by the evidence; other fields (`intend`) are ignored. Three
more checks (§3c) weigh whole links on a desk, test that an editor's dismissal reason is learned,
and test the cap of 60 links (`patterns.md` §1).
