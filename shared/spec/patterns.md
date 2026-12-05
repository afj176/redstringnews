# Patterns: the language connections are written in

Status: **built** (connections phase 2). This is the exact contract every engine follows;
`connections.md` §3 is the design it grows toward. When the language gains a test, it is added
here first and to every engine in the same pull request.

A pattern says what a connection looks like. The engine finds every way the stored facts fit it
and makes a link for each. Patterns are data, in `shared/patterns/`; the engine is the same small
program on Windows, macOS and Linux, and fixture facts prove that all three read every pattern the
same way.

---

## 1. Files

* `shared/patterns/index.json` lists the pattern files in the order they run:
  `{"files": ["paths.json", "timing.json", "elsewhere.json", "similar.json"]}`.
* Each file is one **set**: links of one kind, with a limit and an order.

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
| `name` | the middle part of the link signature; patterns that are two halves of one idea share it |
| `title`, `why` | templates (§5) |
| `strength` | the pattern's base score (§6) |
| `dated` | when true, every slot only takes facts whose date has at least 4 characters |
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

Facts are the usable facts (`research.md` §7: every fact but those whose modality is `not`).
Matching is exhaustive and ordered: slot 1 takes each fact in the order of the usable list, slot
2 each fact in that order, and so on; no fact fills two slots of one match. **Slot 1 is
anchored**: its fact's subject or object must be one of the case's parties (the parties in the
case's facts and on its board).

## 4. Tests

Each entry of `where` is a test string or a group. A match is kept when every entry passes.

| Test | Passes when |
|---|---|
| `a before b` | slot `a`'s date is certainly before slot `b`'s (`Connections.Before`) |
| `within(a, b, n)` | the years between the two dates (`Years`, which is 9 when either date is missing) are at most `n` |
| `circle(r) has x` | `x` is in the circle (§4.1) of the party bound to role `r` |
| `s.relation is k` | slot `s`'s relation key is `k` |
| `s has party` | slot `s`'s object is a party |
| `{"any": [[…], […]]}` | every test of at least one inner list passes |
| `{"not": […]}` | not every test of the list passes |

In `circle(r) has x`, `x` is a role name, `s.subject` or `s.object` (a slot's party id).

Tokens are separated by single spaces; inside `within( , , )` the arguments are separated by a
comma and a space. A test the engine cannot read, or one that names a slot the pattern does not
have, stops the pattern files from loading.

### 4.1 Circle

The circle of a party: the party; every party joined to it by a usable fact whose relation is
`works_for`, `leads`, `member_of`, `owns`, `part_of` or `founded` (either direction); and, for each
of those parties with at most 60 facts, every party it `works_for` or `leads` (as subject). Phase 4
replaces this with circles that know when each tie held.

## 5. Templates

`{s.subject}`, `{s.object}`, `{s.target}` (the object's name, or its value when the object is not a
party), `{s.phrase}` (the relation's phrase), `{s.date}` for slot `s`; `{r}` for the name of the
party bound to role `r`. Nothing else in braces is replaced.

A link made by a pattern:

* **Kind**: the set's kind.
* **Signature**: `{kind}:{name}:{ids}`, the match's fact ids sorted ascending and joined by `-`.
* **Title**: the `title` template.
* **Detail**: the `why` template, then one line per slot in slot order, each
  `{sentence}. “{quote}” — {source title} [fact {id}]`, joined by `\n`.
* **Facts**: the fact ids in slot order.
* **Score**: §6, rounded to 3 places.

## 6. Score

`1 / (1 + years(first, last)) × sources × rarity(subject of the first slot) × strength`, computed
left to right in that order in double precision, where `first` and `last` are the first and last
slots; `sources` is 1.3 when the pattern has two or more slots and every slot's fact comes from a
different source, else 1; and `rarity(p) = 1 / log2(2 + facts touching p)`. Rounding is to 3
places, halves to even. Phase 3 replaces this with strength and
confidence kept apart.

## 7. Operators

A pattern with `operator` instead of `match` runs code that the language does not express. Its
other fields are the operator's parameters. Operators keep their output order and signatures.

| Operator | Parameters | What it does |
|---|---|---|
| `chain` | `depth` (4), `hub` (60) | paths of 2 to `depth` facts between the case's ends, not through parties with more than `hub` facts (`Connections.Chains`) |
| `elsewhere` | | case parties that appear in sources outside the case (`Connections.Elsewhere`) |
| `similar` | `distance` (0.2) | facts elsewhere whose meaning vector is within `distance` of a case fact (`Connections.Similar`); needs the vector index, so it has no fixture |

## 8. Fixtures and checks

A fixture is JSON:

```json
{
  "facts": [ { "id": 1, "subject": 1, "subjectName": "…", "subjectKind": "organization",
               "relation": "donated_to", "object": 2, "objectName": "…", "objectKind": "organization",
               "value": "", "date": "2019-03", "source": 1, "quote": "…", "status": "proposed",
               "modality": "stated" } ],
  "case": [1],
  "board": [1, 3],
  "expect": [ { "signature": "timing:money-favor:1-3", "title": "…", "score": 0.315 } ]
}
```

`case` is the case's source ids, `board` the party ids on its board. Fields left out take
`""`, `0` or `"stated"`. The fixture holds facts that should match and facts that should not (the
wrong order, too far apart, outside the circle).

For every pattern with a fixture, in index and file order, the check runner runs that pattern
alone on the fixture's facts (source titles are `source {id}`) and compares the links it makes
with `expect`: the same count, and in order the same signature, title and score. It then prints
`PASS Pattern {id}`. These lines come after check 57 and before check 58 (`checks.md` §3a).
