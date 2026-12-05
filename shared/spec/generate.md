# Generate: shapes nobody wrote, the network's structure, and patterns editors name

Status: **built** (connections phase 5). This is the exact contract every engine follows for the
`shape` and `network` operators (`patterns.md` §7), for the named patterns of the memory, and for
the order sets run in. `connections.md` A and §4.8 are the design.

A pattern library, however large, only finds what its authors thought of. The shape finder looks
at every small group of facts around a case and keeps the ones that are rare in this newsroom's
memory, whether or not anyone named them. The network measures look at the shape of the case's
web of parties as a whole. An editor can name any link, which turns its facts into a pattern the
newsroom keeps.

Rounding is to 3 places, halves to even, as everywhere. `rarity(p)` is `1 / log2(2 + facts touching
p)` (`patterns.md` §6). A **party fact** is a usable fact whose object is a party other than its
subject. Sets are lists of ids in ascending order unless said otherwise; "fact order" is the order
of the usable facts. `Name(p)` is the party's name, `?` when it has none. A link's signature is
`{kind}:{pattern name}:{ids}`, the ids ascending and joined by `-`; its detail is the pattern's `why`
(for shapes, the text below), then one line per fact as in `patterns.md` §5.

---

## 1. Unusual shapes (`shape`)

`shared/patterns/shapes.json` holds one pattern, `shape.unusual`, with the parameters `size` (4),
`least` (3), `hub` (60), `max` (20000), `bits` (8) and `gain` (2).

### 1.1 Growing shapes

1. **Region**: the case's parties, and the circle (`patterns.md` §4.1) of each. A shape grows only
   *through* a party of the region with at most `hub` facts.
2. **Seeds**: each case fact that is a party fact, in the order of the case's facts, as a shape of
   one fact. A shape's **key** is its fact ids ascending joined by `-`; a key is made once.
3. For `n` from 2 to `size`, while fewer than `max` shapes have been made: for each shape of the
   last round in order, for each of its parties (each fact's subject then object, in the shape's
   order, each party once) through which it may grow, for each party fact touching that party in
   fact order and not already in the shape: the shape plus that fact, appended at the end, is
   made if its key is new and fewer than `max` have been made. Shapes made in round `n` are the
   next round's; those of rounds `n ≥ least` are the candidates, in the order made.

### 1.2 What is ordinary

A fact's **type** as seen from one of its parties `x` is `out:` (when `x` is its subject) or `in:`,
then the relation's family, `:`, and the other party's kind (as `patterns.md` §4 `kind`). Over
every party fact of the memory, each party's **profile** counts the facts of each type it has.

`share(K, a, b)`: of the parties of kind `K` whose profile has type `a` at least once (`with`), the
number whose profile has type `b` at least once, or at least twice when `a = b` (`n`):
`(n + 0.5) / (with + 1)`.

### 1.3 Surprise

`bits(S)` for a list of facts: for each party with two or more of the facts, in ascending id: list
the facts' types as seen from it, sorted ordinally; for every type after the first, subtract
`log2(share(kind, first, type))` from a total that starts at 0, in that order. Shape bits are
rounded to 6 places before they are compared.

A candidate is dropped when its facts come from fewer than 2 sources, when two of its facts have
the same subject, relation and object, when every one of its facts is among the facts of one
link an earlier set made (§4), when its bits are below `bits`, or when it is **padded**: it has
more than `least` facts and for some fact, leaving that fact out leaves facts that are still
joined through their parties and whose bits (rounded to 6 places) exceed the shape's bits minus
`gain`.

### 1.4 Links

Candidates are ordered by bits, highest first, then by key (ordinal). In that order a candidate
is kept unless a kept shape holds all but at most one of its facts (`count in common ≥ count − 1`).
Each kept shape is a link:

* **Signature** `{kind}:shape.unusual:{key}`; **facts** the shape's facts by ascending id.
* **Title** `Unusual shape: ` then, for each fact by ascending id, `{subject name} {phrase}
  {object name}`, joined by `; `.
* **Detail**: `No pattern describes this, but parties like these rarely have ties like these
  together (rarer than 1 in {N}). Unusual is a reason to look, not a finding.`, where `N` is
  `2^min(62, floor(bits))` written with a comma between each group of three digits (`1,024`),
  then the fact lines.
* **Score** `min(1.5, bits / 16)`, rounded.

---

## 2. The network (`network`)

`shared/patterns/network.json` holds 13 patterns with `"operator": "network"` and a `measure`.
Every measure works on the **case network** with `hub` (60):

* **Nodes**: the case's parties, and every party one party fact away from one of them that is
  itself a case party or has at most `hub` facts.
* **Ties**: every party fact whose subject and object are both nodes, grouped by the pair, each
  pair's facts in fact order. `near(p)`: the nodes tied to `p`, ascending. `first(a, b)`: the first
  fact of the pair.
* **Parts after removing `x`** (from a neighbour function): for each neighbour of `x` in order not
  yet reached, the group reached from it without passing `x` (breadth first), in that order.

Each measure lists its links in the order below, then keeps its `most` (10) best: by score,
highest first, ties by signature (ordinal). Facts are capped at 9 unless said otherwise.
"Case parties" are taken in ascending id.

| Measure (id `net.…`) | Parameters | A link for | Ids | Title | Facts | Score |
|---|---|---|---|---|---|---|
| `cut-point` | `min` 2 | each case party `a` with at least two neighbours among the case parties, where removing it from the network of case parties alone leaves at least two parts of `min` or more | `a` | `Without {a}, the case's parties fall into {n} separate groups` (`n` big parts) | `first(a, n)` for each such neighbour | `0.5 × n × rarity(a)` |
| `bridge` | `min` 1 | each node `q` that is not a case party, has at least two case parties among its neighbours, and whose removal leaves at least two parts holding `min` or more case parties | `q` | `{q}, outside the case, alone joins {x} and {y}` and, with `m` more parts, ` and {m} more group(s)`; `x`, `y` the lowest-id case party of the first two such parts | for each such part, `first(q, n)` for `q`'s first neighbour in it | `parts × rarity(q)` |
| `clique` | `size` 4, `max` 200 | each maximal clique of at least `size` nodes holding a case party (below) | the members | `{n} parties all tied to one another: {names}` (by id, joined by `, `) | `first` of each pair of members, in order | `0.2 × n` |
| `star-of-shells` | `min` 4, `thin` 3 | each node `c` with at least `min` neighbours of kind `organization` with at most `thin` facts, when `c` or one of them is a case party | `c` | `{c} is at the centre of {n} organizations tied to little else` | `first(c, s)` for each such neighbour | `min(1.5, 0.25 × n)` |
| `hub-new` | `min` 5, `ratio` 3 | each case party whose dated facts (all facts touching it, with a readable date) give `recent` (year at least the latest year − 1) and `earlier` (the rest), with `recent ≥ min`, `earlier ≥ 1` and `recent ≥ ratio × earlier` | the party | `{p} has {recent} facts in {last − 1}–{last}, after {earlier} before` (an en dash) | the recent facts | `recent / dated` |
| `mirror` | `steps` 3 | each case party `a` and other party `q` that made the same `steps` moves in the same order (below) | `a`, `q` | `{a} and {q} made the same {steps} moves in the same order: {phrases}` (the relations' phrases, joined by `, `) | `a`'s moves, then `q`'s | `rarity(a) + rarity(q)` |
| `structural-hole` | `shared` 3 | each pair of case parties `a < b` with no tie between them and at least `shared` neighbours in common | `a`, `b` | `{a} and {b} share {n} contacts but are not tied to each other` | for the first 4 common neighbours `m`: `first(a, m)`, `first(b, m)` | `min(1.5, 0.25 × n)` |
| `community` | `min` 3, `rounds` 20 | each case party whose neighbours' groups (below) include at least two of `min` or more members | the party | `{p} moves between {n} groups in the case` | for each such group by label, `first(p, m)` for its first neighbour in it | `min(1.5, 0.3 × n)` |
| `homophily-break` | `min` 3, `rounds` 20 | each tied pair `a < b` (pairs ascending) in different groups of `min` or more members, with no other tie between those two groups, when `a` or `b` is a case party | `a`, `b` | `{a} and {b} are tied, though their groups otherwise never mix` | the pair's facts | `rarity(a) + rarity(b)` |
| `triangle-closure` | | for each node `b` with at most `hub` facts, its neighbours that have a dated tie with it (each with its first dated fact), each pair `x`, `z` in order whose own ties exist and are all certainly after both (`Before`), when `x`, `z` or `b` is a case party | the three facts | `{x} and {z} were both tied to {b} before they were tied to each other ({date})` (the first `x`–`z` fact's date) | `b`–`x`, `b`–`z`, first `x`–`z` | `2 × rarity(b)` |
| `ego-change` | `min` 3, `overlap` 0.2 | each case party `a`, at the first of its dated party facts whose relation's family is `scrutiny`, `harm` or `power` where the parties of its dated party facts certainly before (`was`) and certainly after (`now`) number `min` or more each and `both / (was + now − both) ≤ overlap` | `a` | `{a}'s ties changed after {sentence}: {was} parties before, {now} after, {both} in both` (the event's `Sentence`) | the event, then the first 4 facts before and the first 4 after | `1 − share` |
| `centrality-gap` | `min` 4, `share` 0.75 | each case party with at least `min` facts, at least `share` of them with status `record`, and at most one source among the rest | the party | `{p} is in {records} record lines but barely in the reporting` | the record facts | `min(1.5, records / 8)` |
| `coverage-gap` | `min` 5, `facts` 2 | each case party whose facts come from at least `min` sources but say at most `facts` different things (distinct subject, relation, object and value) | the party | `{p} is in {sources} sources, which say only {n} thing(s) about it` (`thing` when 1) | the first fact of each thing said | `min(1, sources / 10)` |

**Cliques.** Only nodes with at least `size − 1` neighbours take part. Starting with nothing
chosen, all such nodes as candidates and none excluded: when there are no candidates and none
excluded, the chosen nodes are a maximal clique; otherwise for each candidate `v` in ascending
order, recurse with `v` added, the candidates and the excluded each limited to `v`'s neighbours,
then move `v` from the candidates to the excluded. At most `max` cliques are kept, in the order
found; each is listed with its members ascending.

**Mirror.** A party's **moves** are the party facts it is the subject of with a readable date,
ordered by year, month and day (missing parts as 0), then fact order. A move's **step** is its
relation, `>`, and its object's kind; a run of `steps` moves is keyed by its steps joined by `|`.
Every party with at most `hub` facts has each of its runs indexed, parties ascending and runs by
start. For each case party `a` and each of its runs in order, each indexed party `q` with the same
key (in index order) gives a link when `q ≠ a`, the pair has not given one, `q` is not among
`a`'s run's objects, and none of `q`'s run's objects is `a` or one of `a`'s run's objects.

**Groups** (label propagation): every node starts labelled with its own id. In rounds (at most
`rounds`), each node in ascending id with neighbours takes the label most of its neighbours have,
the smallest label on a tie; the rounds stop after one that changes nothing. A group is a label's
nodes.

---

## 3. Named patterns

An editor names a link: its facts become a pattern of the newsroom's own library.
`Desk.NamePattern(link, name) → id` (`data.md`):

1. The link's facts, in the link's order; those from the case's own sources first, then the rest,
   each part keeping its order.
2. `Patterns.Generalise(name, facts)`:
   * `clean` = the name with `{` and `}` removed, trimmed. `slug` = `clean` lower-cased, each run of
     characters other than `a`–`z` and `0`–`9` made one `-`, `-` trimmed from both ends. No pattern
     when `slug` is empty or there are no facts.
   * Parties become roles `p1`, `p2`, … in order of first appearance (each fact's subject, then
     its object), each with the kind the fact gives it.
   * One slot per fact, `a1`, `a2`, …: its relation, subject role, and object role when the object
     is a party.
   * Tests: `kind(pN) is {kind}` for each role whose kind is one or more word characters; then
     for each pair of facts `i < j`, `a{i} before a{j}` when `i`'s date is certainly before `j`'s,
     or else `a{j} before a{i}` when `j`'s is certainly before `i`'s.
   * `id` and `name` `named.{slug}`; `title` `{clean}: ` then `{aN.subject} {aN.phrase} {aN.target}`
     for each slot, joined by `; `; `why` `A shape an editor named “{clean}”. Like every lead, it
     is a reason to look, not a finding.`; `strength` 1; `dated` when every fact's date has at
     least 4 characters.
3. Nothing is stored and the result is `""` when there is no such link, no pattern, or a pattern
   with that name is already stored. Otherwise the pattern is stored as JSON in `named_patterns`
   and its id returned.

`Desk.NamedPatterns()` lists the stored patterns, oldest first. They form one set (`chain`, limit
10, order `score`, `Patterns.Named`) that **runs before the library** when a case is searched.

## 4. Running the sets

`Connections.RunSets(sets, context)`: each set runs in order (`patterns.md` §1); after it, the fact
ids of each of its links (after weighing and its limit) are recorded, and the shape finder of a
later set skips shapes inside any of them. `Connections.Find` runs the named set (when there are
named patterns) and then every set of the index this way, then applies the cap.

## 5. Checks

The patterns of `network.json` and `shapes.json` print their `PASS Pattern …` lines like every
pattern (`checks.md` §3a). Section 3c adds, after the cap check:

* `An unusual shape is found without a pattern for it`: every set of the index runs on the fixture
  of `shape.unusual`; the last set is the shape finder, its first link's facts are 1, 2 and 3, and
  no link of any other set holds all three.
* `An editor names a shape, and the library runs it first`: on the check desk's "Port berth" case.
* `Connections among 100,000 facts are found in under 5 seconds`: the speed budget of
  `connections.md` §11, on generated facts.

The details are in `checks.md` §3c.
