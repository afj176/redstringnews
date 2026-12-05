# Patterns: the language connections are written in

Status: **built** (connections phases 2, 4, 5, 6 and 14). This is the exact contract every engine follows;
`connections.md` §3 is the design it grows toward. When the language gains a test, it is added
here first and to every engine in the same pull request.

A pattern says what a connection looks like. The engine finds every way the stored facts fit it
and makes a link for each. Patterns are data, in `shared/patterns/`; the engine is the same small
program on Windows, macOS and Linux, and fixture facts prove that all three read every pattern the
same way.

---

## 1. Files

* `shared/patterns/index.json` lists the pattern files in the order they run: the four of phase 2
  (`paths.json`, `timing.json`, `elsewhere.json`, `similar.json`), then the seed library of phase 4
  (`identity`, `ties`, `routes`, `share`, `exchange`, `revolving`, `knew`, `conceal`, `power`,
  `media`, `influence`, `harm`, `money`, `time`, `office`, `place`, `industry`, `claims`,
  `documents`, `absence`), about 200 patterns in all, then phase 5's `network.json` (13 network
  measures) and `shapes.json` (the unusual-shape finder), which come last (`generate.md`).
  `reach.json` (the three path operators of §7.1) runs right after `routes.json`.
* A case also runs the newsroom's **named patterns** first, as one more set (`generate.md` §3), then
  the sets of the **domain packs** (`packs.md` §4), then this library.
* Each file is one **set**: links of one kind, with a limit and an order. Until the board shows
  more kinds (phase 10), seed sets use `chain` for structure and `timing` for everything else.

```json
{
  "kind": "timing",
  "limit": 10,
  "order": "score",
  "patterns": [ … ]
}
```

| Field | Meaning |
|---|---|
| `kind` | the `Kind` of every link the set makes (`chain`, `timing`, `elsewhere`, `similar`) |
| `limit` | at most this many links from the set reach the case |
| `order` | `score`: links sorted by score, highest first, ties by signature (ordinal); `found`: the order the patterns produce them |
| `patterns` | the patterns, run in file order |

A set's links are every pattern's links in file order, each marked with its pattern's id; a link
whose signature was already made by the set is dropped; on a case (not in pattern fixtures) the
links are then weighed and some left out (`breakers.md` §4); then the set's `order` is applied, by
the weighed score, then its `limit`.

**Cap.** A case shows at most 60 links. From the sets' lists (each already ordered and limited),
links are kept round by round: every set's first link in index order, then every set's second,
and so on, until 60 are kept or none are left. The kept links keep their places: set by set in
index order, each set in its own order (`Connections.Capped`).

## 2. A pattern

```json
{
  "id": "timing.money-then-favor",
  "name": "money-favor",
  "title": "{m.subject} {m.phrase} {m.object} ({m.date}), then {f.subject} {f.phrase} {f.object} ({f.date})",
  "why": "Money, then a favor between the same circles. Timing alone proves nothing; look for who decided and why.",
  "strength": 2,
  "dated": true,
  "match": [
    { "as": "m", "relation": ["family:money"], "subject": "payer", "object": "payee", "party": true },
    { "as": "f", "relation": ["family:favor"], "party": true }
  ],
  "where": [
    "m before f",
    "within(m, f, 4)",
    { "any": [ ["circle(payee) has f.subject", "circle(payer) has f.object"],
               ["circle(payee) has f.object", "circle(payer) has f.subject"] ] }
  ],
  "fixture": "patterns/money-then-favor.json"
}
```

| Field | Meaning |
|---|---|
| `id` | unique across all files; the check runner names the pattern by it |
| `name` | the middle part of the link signature; patterns that are two halves of one idea share it; when left out, the `id` |
| `title`, `why` | templates (§5) |
| `strength` | the pattern's base score (§6) |
| `dated` | when true, every slot only takes facts whose date has at least 4 characters, and the score counts the time between them (§6) |
| `key` | role names: when given, a link is one per set of parties bound to them, not one per set of facts (§5) |
| `match` | 1 to 6 slots, each taking one fact (§3) |
| `where` | tests every match must pass (§4) |
| `operator` | instead of `match`, a named operator written in code (§7) |
| `fixture` | facts the pattern is proven on, relative to `shared/fixtures/` (§8) |

## 3. Slots

A slot takes one fact. Its fields:

* `as`: the slot's name, used by tests and templates. Names are unique in a pattern.
* `relation`: a list; the fact's relation must fit one entry. An entry is a relation key
  (`paid`), `family:x` (the relation's `family` in `relations.json` is `x`), `under:x` (the
  relation is `x` or anywhere beneath `x` in the tree), or `any`.
* `subject`, `object`: role names. The first slot that names a role binds it to that fact's
  party id; a later slot naming the same role must have the same party there. An `object` role
  only matches a fact whose object is a party (object id above 0).
* `party`: when true, the fact's object must be a party.
* `either`: when true, the slot's roles may also bind the other way round: subject role to the
  fact's object and object role to its subject (only for facts whose object is a party other than
  the subject). The fact itself stays as written for tests and templates.
* `absent`: when true, the slot is a fact that must **not** exist (below). Absent slots come last,
  after at least one other slot.

Facts are the usable facts (`research.md` §7: every fact but those whose modality is `not`).
Matching is exhaustive and ordered: slot 1 takes each fact in the order of the usable list, slot
2 each fact in that order, and so on; each fact is tried as written, then (with `either`)
reversed; no fact fills two slots of one match. **Slot 1 is anchored**: its fact's subject or
object must be one of the case's parties (the parties in the case's facts and on its board).

When every present slot is filled, the tests that name no absent slot must pass. Then, for each
absent slot in order, the match is dropped if any usable fact, other than the present slots' facts,
fits the slot (relation, `party`, `dated`, its roles agreeing with those bound, either way round
with `either`) and passes every test that names that slot. A test may name at most one absent
slot. Roles an absent slot binds are not kept.

An engine may skip facts that cannot fit as long as it finds the same matches in the same order.
The Windows engine (and so the ports) does, to keep within the speed budget of `connections.md`
§11:

* each test runs as soon as every slot it names is filled and every role it names is bound, not
  only at the end (tests are pure, so this changes nothing but the time);
* a slot whose subject or object role is already bound looks only at the facts touching that party;
* a slot with neither bound, when a test says one of its ends `is` a party known before it, or is
  in the circle of a bound role (the circle at no date when the test's date is the slot's own,
  since the circle at any date lies within it), looks only at the facts touching those parties;
  an `any` group narrows this way when each of its branches has such a test;
* any other slot looks only at the facts whose relation fits it;
* a pattern with a test that names a slot it has no fact for (a breaker rule's `l3` on a two-fact
  link) matches nothing, without searching.

## 4. Tests

Each entry of `where` is a test string or a group. A match is kept when every entry passes. Below,
`a`, `b` and `s` are slot names; `r` is a role name; `x` and `y` are a role name, `s.subject` or
`s.object` (the party at that end of slot `s`'s fact; 0 when the object is not a party). A date
is "full" when it has 10 characters. Text tests lower-case the field and look for each word
(the list split on ` or `) as an ordinal substring.

| Test | Passes when |
|---|---|
| `a before b` | slot `a`'s date is certainly before slot `b`'s (`Connections.Before`) |
| `a after b` | `b before a` |
| `within(a, b, n)` | the years between the two dates (`Years`, which is 9 when either date is missing) are at most `n` |
| `within-days(a, b, n)` | both dates are full and at most `n` days apart |
| `a same-day b` | `a`'s date is full and equal to `b`'s |
| `a during b` | both dated; `a` is not certainly before `b`'s date, and `b` has no `until` or `b`'s `until` is not certainly before `a`'s date |
| `a ended-before b` | `a` has an `until` certainly before `b`'s date |
| `since-end(a, b) >= n` / `<= n` | `a` has an `until` certainly before `b`'s date, and `Years(a.until, b.date)` is at least / at most `n` |
| `weekend(a)` | `a`'s date is full and a Saturday or Sunday |
| `friday(a)` | `a`'s date is full and a Friday |
| `s.relation is k` | slot `s`'s relation key is `k` |
| `s.relation in e or e` | the relation fits one entry, as a slot's `relation` does (`any` fits all) |
| `a.relation is b.relation` | the two slots' relation keys are equal |
| `s.modality is m`, `s.status is t` | the fact's modality / status is that word |
| `s.F has w or w` | field `F` (`role`, `phrase`: the source's wording, `quote`, `value`, `place`, `amount`) contains one of the words |
| `a.place is b.place` | `a`'s place is not empty and equals `b`'s after `Ontology.Norm` |
| `s has party` | slot `s`'s object is a party |
| `amount(s) round` | the sum is at least 1,000 and a whole multiple of 1,000 |
| `amount(s) >= n`, `amount(s) <= n` | the sum compared with `n` |
| `amount(s) under n` | the sum is below `n` and at least 0.9 × `n` |
| `amount(a) near amount(b)` | both sums above 0 and at most 10% of the larger apart |
| `amount(a) >= n x amount(b)` | `b`'s sum is above 0 and `a`'s is at least `n` times it |
| `currency(a) is not currency(b)` | both sums name a currency and they differ |
| `circle(r) has x` | `x` is in the circle (§4.1) of the party bound to role `r` |
| `circle(r at s) has x` | `x` is in the wide circle (§4.2) of the party bound to `r`, at slot `s`'s date |
| `x is y` | both are the same party, above 0 |
| `x is not y` | they differ |
| `kind(x) is k` | the party's kind is `k` (from the first usable fact naming it, as subject kind or object kind) |
| `kind(x) is kind(y)` | both kinds are known and equal |
| `fine(x) is k` | the party's finer kind (`actors.fine`) is `k` or starts with `k/` |
| `name(x) fits name(y)` | both are parties above 0, they differ, and their names fit (§4.3) |
| `s.source is k or k` | the kind of slot `s`'s source (`SourceKinds.Of`, `data.md` §11) is one of the words |
| `unnamed(x)` | the party is above 0, and its name describes a person without naming them, or its finer kind is `person/unnamed` (§4.4) |
| `role(a) fits role(b)` | the two slots' roles could be one post (§4.4) |
| `a same-source b` | the two slots' facts come from the same source |
| `x in case` | the party is one of the case's parties |
| `x on board` | the party is on the case's board |
| `degree(x) >= n`, `degree(x) <= n` | the number of usable facts touching the party |
| `count(e, x, y, what) >= n` (or `<=`) | of the usable facts whose relation fits `e` (`=s` means slot `s`'s relation key), with subject `x` and object `y` (`any` for either end), the number of facts, distinct `dates` (non-empty), `families`, `relations`, `subjects`, `objects` (parties) or `sources` |
| `either(e, x, y, what) …` | as `count`, also counting facts the other way round |
| `{"any": [[…], […]]}` | every test of at least one inner list passes |
| `{"not": […]}` | not every test of the list passes |

A sum is the first number in the fact's `amount` (commas dropped), times a thousand, million or
billion when `thousand`/`k`, `million`/`m` or `billion`/`bn`/`b` follows (`Patterns.Amount`);
a test on a fact with no number fails. A currency is the earliest of these, as a substring of the
lower-case amount: `$` usd, `€` eur, `£` gbp, `¥` jpy, `₹` inr, `₽` rub, the codes `usd eur gbp jpy
chf cny inr rub`, and the words dollar, euro, pound, sterling, yen, franc, yuan, renminbi, rupee,
rouble, ruble (`Patterns.Currency`; ties keep the first in this list).

Tokens are separated by single spaces; inside parentheses the arguments are separated by a
comma and a space. A test the engine cannot read, or one that names a slot the pattern does not
have, stops the pattern files from loading. When a test names a slot that has no fact (a breaker
rule's `l3` on a two-fact link, `breakers.md` §6), it fails.

A source's kind is read from the source as the desk keeps it, or, in a fixture, from its `sources`
(§8). A source known neither way is read with an empty URL and date, so it is `web`.

### 4.1 Circle

The circle of a party: the party; every party joined to it by a usable fact whose relation is
`works_for`, `leads`, `member_of`, `owns`, `part_of` or `founded` (either direction); and, for each
of those parties with at most 60 facts, every party it `works_for` or `leads` (as subject).

### 4.2 Wide circle

The circle of a party at a date (`Connections.WideCircle`): the party; every party joined to it by
a usable fact under `identity`, `kinship`, `governance`, `ownership`, `employment` or `membership`
that **held** at the date (either direction); and from each of those parties with at most 60
facts, every party joined to it by a usable fact under `identity` or `ownership` that held at the
date. A tie holds at a date when the date is empty, or the tie is not dated certainly after it and
has no `until` certainly before it (`Connections.Held`).

### 4.3 Names that fit

`Ontology.NamesFit(a, b)`. Each name is split into words after `Ontology.Norm`, so dots and hyphens
separate words. The two names fit when:
- each has at least two words;
- their last words (the surnames) are equal;
- the word lists are not equal;
- the given names agree: the first given name of the name with fewer words (the first name, on a
  tie) agrees with the other's first given name, and each of its further given names agrees with a
  later given name of the other, in order (each one searched for from just after the last agreed).

Two given names agree when they are equal, when one is a single letter that begins the other, or
when some group of `shared/ontology/nicknames.json` (`{"nicknames": [[names…], …]}`) holds both. A
name may be in more than one group.

### 4.4 Unnamed people and roles that fit

`Ontology.Unnamed(name)`: after `Ontology.Norm`, the name's first word, or its second when the first
is `a`, `an`, `one`, `the`, `two`, `three`, `several` or `some`, is `unnamed`, `anonymous` or
`unidentified`. Extraction writes a person a source describes without naming that way ("an unnamed
senior official at the Water Authority", `research.md` §7).

`Ontology.RolesFit(a, b)`. Each role is split into words after `Ontology.Norm`, dropping the fillers
`a an the of at for and in to on with from its his her their unnamed anonymous unidentified`. The
roles do not fit when either has no word left. They fit when either has only *vague* words
(`senior junior high ranking top official officials officer staff staffer employee member
executive person source insider aide figure worker`): "a senior official" could be any post. Else
they fit when they share a word that is not vague: "engineer" fits "senior engineer", "director"
does not fit "compliance analyst".

## 5. Templates

`{s.subject}`, `{s.object}`, `{s.target}` (the object's name, or its value when the object is not a
party), `{s.phrase}` (the relation's phrase), `{s.date}`, `{s.until}`, `{s.amount}`, `{s.place}`,
`{s.role}`, `{s.value}` for slot `s` (empty for a slot with no fact); `{r}` for the name of the
party bound to role `r`. Nothing else in braces is replaced.

A link made by a pattern:

* **Kind**: the set's kind.
* **Signature**: `{kind}:{name}:{ids}`, the match's fact ids sorted ascending and joined by `-`;
  with `key`, the party ids bound to the key's roles instead, sorted ascending. A pattern makes
  each signature once, from its first match.
* **Title**: the `title` template.
* **Detail**: the `why` template, then one line per slot in slot order, each
  `{sentence}. “{quote}” — {source title} [fact {id}]`, joined by `\n`.
* **Facts**: the fact ids in slot order.
* **Score**: §6, rounded to 3 places.

## 6. Score

`time × sources × rarity(subject of the first slot) × strength`, where `time` is
`1 / (1 + years(first, last))` for a `dated` pattern and 1 otherwise, computed
left to right in that order in double precision, where `first` and `last` are the first and last
slots; `sources` is 1.3 when the pattern has two or more slots and every slot's fact comes from a
different source, else 1; and `rarity(p) = 1 / log2(2 + facts touching p)`. Rounding is to 3
places, halves to even. On a case this is then weighed (`breakers.md` §4).

## 7. Operators

A pattern with `operator` instead of `match` runs code that the language does not express. Its
other fields are the operator's parameters. Operators keep their output order and signatures.

| Operator | Parameters | What it does |
|---|---|---|
| `chain` | `depth` (4), `hub` (60) | paths of 2 to `depth` facts between the case's ends, not through parties with more than `hub` facts (`Connections.Chains`) |
| `elsewhere` | | case parties that appear in sources outside the case (`Connections.Elsewhere`) |
| `similar` | `distance` (0.2) | facts elsewhere whose meaning vector is within `distance` of a case fact (`Connections.Similar`); needs the vector index, so it has no fixture |
| `network` | `measure`, `hub` (60), `most` (10) and the measure's own | the structure of the case network: brokers, linchpins, cliques, shell stars and the rest of `connections.md` §4.8 (`generate.md` §2, `Network.cs`) |
| `shape` | `size` (4), `least` (3), `hub` (60), `max` (20000), `bits` (8), `gain` (2) | small groups of facts around the case that are rare in the memory, whether or not a pattern describes them (`generate.md` §1, `Shapes.cs`) |
| `routes` | `most` (3) | pairs of ends joined by two or more shortest routes (§7.1, `Reach.Routes`) |
| `crosscase` | `most` (3) | for each end, the nearest parties only other cases' sources name (§7.1, `Reach.CrossCase`) |
| `closure` | `most` (3) | for board parties no path joins, a source that names a party near each (§7.1, `Reach.Closure`) |
| `samephoto` | | two parties shown with the same picture (§7.2, `Traces.SamePhoto`) |
| `typo` | `rare` (4) | a case source and a source from another site that share rare known misspellings (§7.2, `Traces.Typo`) |

### 7.1 Paths

All three use the shortest paths of board.md's "why not connected" (`WhyNot.Shortest`): at most 4
facts, never through a party other than the start with more than 60 facts, each hop by its lowest
fact id, paths ordered by their fact ids one by one, then by length. `distance(a, p)` is the number
of facts from a to p by the same rule, neighbours taken in id order.

**`routes`.** For each pair of ends `a`, `b` (`a` before `b` in the case's end order), the shortest
paths of 2 or more facts. With fewer than 2 there is no link. Otherwise one link:
signature `{kind}:routes:{min id}-{max id}`; title `{A} ↔ {B}: {n} routes of {len} facts, through
{routes}`, where `{routes}` is the first `most` paths' middle parties (each path's joined by
` and `, paths by `; `), then `; and {n − most} more` when there are more; facts the shown paths'
facts, each once; detail `Every shortest route between them:` and their lines; score
`min(n, most) / (2 × len)`. The `net.long-path` breaker skips it (`except`): its facts are several short
routes, not one long one.

**`crosscase`.** A party is *of another case* when every fact naming it comes from a source that
is not the case's and that another case holds (`cases` in a fixture, `CaseOfSource` on a desk); its
label is that case's label from the first such fact. For each end `a`, in end order, the parties of
another case at distance 1 to 4, ordered by distance, then id, the first `most` of them. Each `b`
gives one link on the first shortest path: signature `{kind}:cross-case:{a}-{b}`; title
`{A} is tied directly to {B}, of {label}` for one fact, else `{A} reaches {B}, of {label}, through
{middle parties joined by ", "}`; detail `Only other cases' sources name {B}, first {label}:` and
the path's lines; score `1.5 × rarity(b) / facts`.

**`closure`.** For each pair of board parties in the graph, in id order, that no shortest path
joins, until `most` links are made: `x` ranges over parties at distance 0 to 2 from `a`, `y` over
those at distance 0 to 2 from `b`, and `s` over sources that name both, where `x ≠ y`, no fact joins
`x` and `y`, and `distance(a, x) + 1 + distance(y, b) ≤ 4`. The least (`distance(a, x) +
distance(y, b)`, `s`, `x`, `y`) is chosen; with none there is no link. Facts: the first shortest path
a→x, the lowest fact of `s` naming `x`, the one naming `y`, the first shortest path y→b, each once.
Signature `{kind}:closure:{a}-{b}`; title `No sourced path joins {A} and {B}; {X} and {Y} are both
named in {source title}, and a tie between them would close the gap`; detail `Read {source title}
for a tie between {X} and {Y}; nothing on file joins them yet.` and the lines; score
`0.6 / (1 + distance(a, x) + distance(y, b))`. It never adds the missing tie (`connections.md`
§13); it says where to read for one.

### 7.2 Traces

Both read what a party or a source leaves besides facts. `lowest(p)` is the lowest id of a usable
fact naming party `p` (as subject or object); `lowest(s)` the lowest id of a usable fact from source
`s`. Detail lines for facts are as in §5.

**`samephoto`.** The pictures are the board's: every figure with a picture file that exists, as the
party its name resolves to (`Desk.Known`) and the file's SHA-256 in lower-case hex, with the page
it came from (`""` when the editor added it), in figure id order (`Desk.Portraits`); a fixture's
`pictures` (§8) instead. Only parties with a usable fact count. Pictures are grouped by checksum, in
ordinal order; in a group, each party's first picture, parties in id order. Each pair `a < b` makes
a link unless neither is a case party, or their names are equal after `Ontology.Norm` or fit
(§4.3), since that is one name written two ways. Facts: `lowest(a)`, then `lowest(b)` when it
differs. Signature `{kind}:same-photo:{a}-{b}`; title `{A} and {B} are shown with the same picture`;
detail `One picture under two names: either it is pinned to the wrong subject, or one persona goes
by both. Compare where each came from.`, then for each `{name}: picture {first 12 hex digits}`
followed by `, from {page}` or `, added by the editor`, then the fact lines; score
`1.2 × min(rarity(a), rarity(b))`.

**`typo`.** `shared/ontology/misspellings.json` (`{"misspellings": {"recieve": "receive", …}}`)
lists known misspellings, each a word of lower-case letters that is not itself a word.
`Ontology.Misspelt(text)` is the listed words among the text's runs of ASCII letters, lower-cased,
each once, in ordinal order. A source's misspellings are those of its title, a newline, and its
body: the desk keeps them as it stores the source (`data.md`), a fixture reads them from its
`sources`. `count(w)` is the number of sources containing `w`; a word *tells* when `2 ≤ count(w) ≤
rare`. A source's site is its URL's host, lower-cased, without `www.`, or `your files` for a
`file:` URL; a source with no host has none (`Traces.Site`). For each case source `s` in id order
that has misspellings, a usable fact and a site, and each other source `o` in id order with a usable
fact and a site other than `s`'s (a case source `o` only when `o > s`), the telling words of `s`
that `o` also contains, in ordinal order, make a link when there is at least one. Facts:
`lowest(s)`, `lowest(o)`. Signature `{kind}:typo:{s}-{o}`; title `{S} and {O} share the misspelling
“w”` (`misspellings “w”, “x”` for more than one); detail `The same misspelling in documents from
separate sites: one hand may have written both, or one copied the other.`, then per word `“w” for
“{meant}”, in {count} sources on file`, then the fact lines; score `1.2 × min(1, Σ 1 / (count(w) −
1))`. A common misspelling tells little; one that only these two share tells most.

## 8. Fixtures and checks

A fixture is JSON:

```json
{
  "facts": [ { "id": 1, "subject": 1, "subjectName": "…", "subjectKind": "organization",
               "relation": "donated_to", "object": 2, "objectName": "…", "objectKind": "organization",
               "value": "", "date": "2019-03", "source": 1, "quote": "…", "status": "proposed",
               "modality": "stated", "amount": "", "role": "", "place": "", "until": "" } ],
  "case": [1],
  "board": [1, 3],
  "fine": { "3": "organization/campaign" },
  "expect": [ { "signature": "timing:money-favor:1-3", "title": "…", "score": 0.315 } ]
}
```

`case` is the case's source ids, `board` the party ids on its board, `fine` the finer kinds of
parties by id. An optional `sources`, `[{"id", "title", "url", "date", "body"}]`, gives the sources
the `source` test and `typo` read; an optional `cases`, `{"<source id>": "<case label>"}`, says which
other case holds a source (`crosscase` reads it); and an optional `pictures`, `[{"party", "sha256",
"page"}]`, gives the pictures `samephoto` reads. Fields left out take `""`, `0` or `"stated"`; other fields (the seed library's
`intend`, the signatures its author meant) are ignored. The fixture holds facts that should match and facts that should not (the
wrong order, too far apart, outside the circle).

For every pattern with a fixture, in index and file order, the check runner runs that pattern
alone on the fixture's facts (source titles are `source {id}`) and compares the links it makes
with `expect`: the same count, and in order the same signature, title and score. It then prints
`PASS Pattern {id}`. These lines come after check 57 and before check 58 (`checks.md` §3a).
