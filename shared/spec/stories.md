# Stories: hypotheses, the sceptic, settling and watching

Status: **built** (connections phase 9). This is the exact contract every engine follows.
`connections.md` §8 is the design.

A link is one connection. A story is several that hang together. The app groups a case's links
into **hypotheses**, and argues both sides of each: what the facts show, the best innocent account
the breakers found, anyone else who gained, what a sceptic doubts, and the steps that would settle
it. An editor can watch a hypothesis and is told when it grows stronger or weaker.

"Lower case" is `ToLowerInvariant`. Comparisons are ordinal. Lengths are in UTF-16 code units.
**Clean** a text to `n` as in `learn.md`. A fact's **year** is `Connections.When(date).Year`, or
none. A fact's **family** is `Ontology.Top(relation)`.

---

## 1. Files

| Path | What |
|---|---|
| `shared/stories/settle.json` | the settle step templates (§5) |
| `shared/prompts/sceptic-system.txt`, `sceptic-ask.txt` | the sceptic's prompts (`{{account}}`, `{{facts}}`, `{{against}}`) |
| `shared/prompts/sceptic-schema.json` | the sceptic's answer schema (§4) |
| `shared/fixtures/stories/<name>.json` | facts, links and a sceptic's answer, with the hypotheses and doubts expected (§8) |

---

## 2. Hypotheses

`Stories.Build(links, facts, context)`; for a desk, `Desk.Hypotheses(case)` gives it the case's
links that are not dismissed (`Links(case)`, in that order), their facts, and the case's context
(`Connections.Context` of the usable facts and the case's sources).

1. Each link with at least one fact found among `facts` (its facts in the link's order, unknown
   ids dropped) takes part; others do not.
2. Two links **join** when they share a party (a subject, or an object other than 0) and fit in
   time: unless both have dated facts and `max(min₁, min₂) − min(max₁, max₂) > 5`, over their
   facts' years. Joined links, and links joined to them, form one group (union–find; groups in
   the order of their first link).
3. Each group of at least 2 links and at least 2 parties is a hypothesis (§3). Hypotheses are
   ordered by score (high first), then key; a hypothesis whose key an earlier one has is dropped;
   the first 5 are kept.

---

## 3. A hypothesis

For a group, its links in input order and their facts:

- **Cast**: each party in order of first appearance (each link's facts' subjects and objects, each
  party once per link), with its name, kind (`context.Kind`) and how many of the group's links it
  is in; ordered by that count (high first), then first appearance.
- **Key**: `h:` and the ids of the first two of the cast, ascending, joined by `,`.
- **Timeline**: every fact once; dated facts by year, month, day, then id; then the undated, by id.
- **Score**: the links' scores added up, rounded to 3 places.
- **Account**: `<cast 1> and <cast 2>: <n> connections, <span>. Strongest: <title>` where `n` is
  the number of links, `span` the years of the timeline (`y`, `min–max` with an en dash, or
  `undated`), and `title` the title of the link with the highest score (then the lowest signature).
- **Money, motive, means, opportunity**: the timeline's facts whose family is, respectively,
  `money`; `favor` or `politics`; `office`, `governance` or `regulation`; `kinship`, `social`,
  `employment`, `membership`, `ownership` or `contact`. Empty means the facts do not show it.
- **Innocent account**: for each link in order, each of its against lines (`breakers.md`) whose
  breaker id starts `alt.` or `norm.`: the text after the tab, each text once. The facts of every
  link with such a line are **explained**.
- **Rival**: for each timeline fact with an object whose family is `favor`: the other facts with
  the same subject, an object not in the cast, family `favor`, and years at most 2 apart (or either
  undated). When there are any, the line `<subject> also favoured <names>: someone else may have
  gained.` with their object names, each once, in ordinal order, the first 3 joined by `, ` and
  ` and <n − 3> more` when there are more; each line once. Such a fact is **rival-backed**.
- **Matrix** (analysis of competing hypotheses): one row per timeline fact, with three cells:
  guilty `for`; innocent `for` when explained, else `against` when the fact's status is `record` or
  `accepted`, else `neutral`; rival `for` when rival-backed, else `neutral`.
- **Settle**: the steps of §5 for each link, links by score (high first) then signature, each tool
  and `FollowUpArgument` (lower case) once, at most 6.

---

## 4. The sceptic

The sceptic is asked one thing: what would make the account wrong. Its answer is `{"Doubts":
[{"Doubt", "Question", "Tool", "Argument"}]}`. `Stories.Doubts(answer)`: none when the answer is
not JSON, not an object, or its `Doubts` is not an array; for each member that is an object (a
field is its text when a JSON string, else `""`): `Doubt` cleaned to 200 and `Question` to 200, the
member skipped when either is `""` or the doubt is the same as one kept; `Tool` cleaned to 20, lower
case, `web` when not a lens tool (`packs.md` §5.1); `Argument` cleaned to 120. At most 5.

`Stories.Ask(models, h)` asks with `sceptic-system.txt` and `sceptic-ask.txt` (`{{account}}` the
account; `{{facts}}` the timeline as `- <sentence>` lines; `{{against}}` the innocent and rival
lines as `- <line>`, or `- (none on record)`), the schema, at most 1500 tokens.

`Desk.AddDoubts(case, key, doubts)` adds each doubt's question as a follow-up with no link
(`AddFollowUp(case, 0, question, tool, argument)`), marks the hypothesis doubted in `hypotheses`,
and returns how many follow-ups were added. Doubts are never facts. `Desk.Doubted(case, key)`.
`Desk.Doubt(case, models)` asks the sceptic about the case's hypotheses not yet doubted, the first
3, and returns the follow-ups added. `Connect` calls it after the brainstorm and logs `<n> doubt
about the hypotheses to check.` (`doubts` when `n` is not 1); when the model cannot be reached,
`The sceptic could not be asked: <message>`.

---

## 5. Settle steps

`settle.json` is `{"default": [step …], "families": {family: [step …]}, "patterns": {pattern id:
[step …]}}`, each step `{"ask", "tool", "argument"}`; every list is an array (a family with no
steps is left out, and then uses `default`). In a template, `{fN.subject}`,
`{fN.phrase}` (`Facts.Phrase(relation)`), `{fN.target}` and `{fN.year}` (`""` when undated) name
the Nth of the facts given (`""` when there is none); after filling, every run of whitespace is one
space, trimmed.

`Stories.Settle(link, facts)`: the steps of `patterns[link.Pattern]` filled with the link's facts;
then, for each fact in order, the steps of `families[its family]`, or of `default` when the family
has none, filled with that fact alone. Each step carries the link's id.

`Desk.AddSettle(case, key)` adds the hypothesis's settle steps as follow-ups, each with its link,
and returns how many were added (0 when there is no such hypothesis). This is the one click the
board offers (phase 10).

---

## 6. Watching

`hypotheses` (`data.md`) keeps, per case and key, whether it is watched or doubted and the score
last told.

- `Desk.WatchHypothesis(case, key)`: watched, with the hypothesis's score now (0 when there is
  none). `Desk.UnwatchHypothesis(case, key)`.
- `Desk.Rewatch(case)`: for each watched hypothesis of the case (oldest first) whose score now
  (0 when it is gone) differs from the score kept: `(key, "stronger" or "weaker", before, after)`,
  and the new score is kept.

`Connect`, right after saving the case's links, logs `A watched hypothesis grew <change>: <before>
to <after>.` (scores with up to 3 decimals) for each.

---

## 7. Drafting

`Stories.Brief(h, titles)` is what the drafting desk is given for an accepted hypothesis: the
lines `Account: <account>`, `Facts:`, each timeline fact as `- <sentence> [<title of its source,
or source <id>>]`, `Against:`, each innocent and rival line as `- <line>`, or `- Nothing on record
argues against it yet; say what is not known.` when there are none; joined by `\n`.

---

## 8. Checks

`Story <name>` for each fixture of `shared/fixtures/stories/`, by name without `.json` in ordinal
order: `{"facts", "case", "links", "sceptic", "expect"}`. The context is that of a pattern fixture
(`patterns.md` §8, no board); the links are made in order with ids from 1, case 0, and their
`kind`, `signature`, `title`, `facts`, `score`, `pattern`, status `new` and the `against` lines
joined by `\n`. The result is `{"hypotheses": [...], "doubts": [...]}`, each hypothesis
`{"key", "account", "score" (3 decimals), "cast" (<name>|<kind>|<links>), "links" (signatures),
"timeline", "money", "motive", "means", "opportunity" (fact ids), "innocent", "rival", "matrix"
(<fact>|<guilty>|<innocent>|<rival>), "settle" (<link>|<question>|<tool>|<FollowUpArgument>)}`,
and each doubt `<doubt>|<question>|<tool>|<argument>`; it equals `expect` as JSON, and `Doubts`
gives none for `[]`, `not json` and `{"Doubts": {}}`. The section 3c checks are in `checks.md`.
