# Learn: predicted ties, learned patterns and the brainstorm

Status: **built** (connections phase 8). This is the exact contract every engine follows.
`connections.md` E, F and G are the design.

Three ways the finder goes past the patterns it was given:

- **Learn** (§2): a connection an editor accepts becomes a pattern, and every later search looks
  for its twin.
- **Predict** (§3): two parties tied to the same others, but not to each other, are probably tied.
  A prediction is never a fact. It becomes a research step.
- **Brainstorm** (§4): the model imagines connections freely. Nothing it says reaches the board
  unless facts on record bear out every act of it; the rest become research steps.

How often each pattern's links were accepted or dismissed already moves its links up or down
(`breakers.md`, the editors' record), learned patterns, packs and harvested schemes included.

"Lower case" is `ToLowerInvariant`. Comparisons are ordinal. Lengths are in UTF-16 code units.
**Clean** a text to `n`: every run of whitespace (`\s`) one space, trimmed; if longer than `n`, its
first `n` units with trailing whitespace trimmed. A **name key** is a name with every run of
whitespace one space, trimmed, lower case.

---

## 1. Files

| Path | What |
|---|---|
| `shared/prompts/brainstorm-system.txt` | the brainstorm's system prompt |
| `shared/prompts/brainstorm-ask.txt` | its user prompt, with `{{title}}` and `{{facts}}` |
| `shared/prompts/brainstorm-schema.json` | the answer's JSON schema (§4.1) |
| `shared/fixtures/predict/<name>.json` | facts, a case, and the ties expected (§5) |
| `shared/fixtures/brainstorm/<name>.json` | facts, a case, the model's answer, and what is expected (§5) |

---

## 2. Learned patterns

When an editor accepts a link (`JudgeLink(id, "accepted")`), `Desk.Learn(id)` runs. When a link's
ruling becomes anything else, the pattern learned from it, if any, is deleted.

`Desk.Learn(id)` returns `""` and stores nothing when the link does not exist or is not accepted.
Otherwise:

1. The link's facts, as for a named pattern (`generate.md` §3, step 1).
2. `Learned.Pattern(link, facts, taken)`, where `taken` are the names of the learned patterns
   stored: `Patterns.Generalise("learned", facts)` (`generate.md` §3, step 2; none when there are
   no facts), then:
   * `from` = the link's pattern, or its kind when it has none; `slug` = `from` lower case, each run
     of characters other than `a`–`z` and `0`–`9` one `-`, trimmed of `-`, or `link` when empty;
   * `id` and `name` = `learned.<slug>`, or when taken `learned.<slug>-2`, `-3` … the first free;
   * `title` = `Like a connection editors accepted: ` then `{aN.subject} {aN.phrase} {aN.target}`
     for each slot, joined by `; `;
   * `why` = `Editors accepted a connection of this shape before. Like every lead, it is a reason
     to look, not a finding.`
3. Its **shape** is its `match` and its `where` as compact JSON (`ToJsonString`), joined by `|`.
   When a learned pattern of that shape is stored, nothing is stored and the result is `""`.
4. Otherwise it is stored in `learned_patterns` (`data.md`) and its id returned.

`Desk.LearnedPatterns()` lists them, oldest first, as one set (`Patterns.Named`). In
`Connections.Find` the sets run: the named patterns (when any), **the learned patterns (when
any)**, the packs', the harvested schemes (when any), the library; then the brainstorm's links
(§4.2, when the case has ideas) as one more set; then the cap (`connections.md`).

### 2.1 Saying so

Learning is not silent. `Learned.Origin(pattern, packs)` says where a link's pattern came from, for
the chip on its card (`ui.md` 9.12): `Learned here` when the pattern id starts `learned.`; `Named
here` for `named.`; `From the public record` for `harvest.`; else the `name` of the first of
`packs` whose id is the part of the pattern id before its first `.` (none when the id has no `.`
or starts with one); else `""` (the app's own library). And accepting a link that stores a learned
pattern shows a toast (`ui.md` 9.12).

The learned set's links whose facts, as a set, (sorted fact ids) are those of a link of the case that an editor
accepted or dismissed (`Desk.RuledLinks(case)`) are dropped: a learned pattern finding the link it
was learned from is not news.

---

## 3. Predicted ties

`Predict.Ties(context)` for a case (`Connections.Context`):

1. A party's **neighbours** are the other parties of the facts that touch it (subject or object,
   facts with an object only), as a set ordered by id. A **hub** is a party with more than 60
   neighbours.
2. The case's parties are those of the case's facts (`InCase`), each subject then object, in order
   of first appearance. Only parties of kind `person` or `organization` (`context.Kind`) predict.
3. For each such party `a`, in that order, the **candidates** are every neighbour of each
   neighbour `n` of `a`, skipping `n` when `n` is a hub (the candidate itself may be one), ascending
   by id. A candidate `b` is skipped when it is `a`,
   a neighbour of `a`, not a `person` or `organization`, or a pair of `a` and `b` (either way
   round) was considered before.
4. **Common** = the neighbours of `a` (ascending) that are neighbours of `b` and not hubs. With
   fewer than 2, no tie. **Score** = for each common party in that order, `1.0 / its number of
   neighbours`, added up as doubles, rounded to 3 places (`Math.Round`, to even).
5. Ties are ordered by score (high first), then `a`'s name, then `b`'s; the first 5 are kept.
6. The **span**: the years (`Connections.When`) of the dates of the facts that touch `a` or `b`
   and whose other party is common. None: `""`; one year `y`: ` (y)`; else ` (min–max)` with an
   en dash.
7. **Question**: `Is there a tie between <a> and <b><span>? Both are tied to <list>.` where `list`
   is the common parties' names in ordinal order: with up to 3, all but the last joined by `, `,
   then ` and ` and the last; with more, the first 3 joined by `, ` then ` and <n − 3> more`.
   **Argument**: `<a> <b>`.

`Desk.PredictTies(case)` builds the case's context from the usable facts of sources that are not
confidential, with the case's sources that are not confidential, adds each tie as a follow-up with
no link (`AddFollowUp(case, 0, question, "web", argument)`), and returns how many follow-ups were
added. `Connect` calls it after asking the lenses (`packs.md` §5.3) and logs `<n> predicted tie to
look for.` (`ties` when `n` is not 1) when any were added.

---

## 4. The brainstorm

### 4.1 Reading the answer

The model answers `{"Ideas": [{"Idea", "Acts": [{"Subject", "Relation", "Object"}], "Look":
{"Question", "Tool", "Argument"}}]}`. `Brainstorm.Read(answer)` gives the ideas, none when the
answer is not JSON, not an object, or its `Ideas` is not an array. For each member of `Ideas`, in
order, skipping any that is not an object (a field is its text when it is a JSON string, else
`""`):

- `text` = `Idea` cleaned to 200; skipped when `""` or the same as an idea kept before;
- its acts: each member of `Acts` (when an array) with `Subject` cleaned to 120, `Relation` to 80,
  `Object` to 120, kept when none is `""`, at most 4;
- `Question` = `Look.Question` cleaned to 200; `Tool` = `Look.Tool` cleaned to 20, lower case,
  or `web` when it is not one of the lens tools (`packs.md` §5.1); `Argument` = `Look.Argument`
  cleaned to 120.

At most 8 ideas are kept.

### 4.2 Proof

`Brainstorm.Proof(idea, context)` is the facts that bear an idea out, or none. None when the idea
has no acts. For each act in order: `relation = Ontology.Map(act relation, "")`; none when it is
`other`. The act's fact is, among the graph's facts with an object, not already used, whose
relation is under `relation` (`Ontology.Under`), and whose subject and object name keys are the
act's subject and object name keys either way round, the one with the lowest id; none when there
is no such fact. Last, none unless at least one of the facts is from the case's sources.

`Brainstorm.Links(ideas, context)`: for each idea with a proof, in order, a link of kind
`brainstorm`, pattern `brainstorm`, signature `brainstorm:` and the fact ids ascending joined by
`,` (an idea whose signature was made before is skipped), title `Imagined, then found on the
record: <text>`, detail the facts' sentences joined by `\n`, facts in proof order, score 0.5. They
are weighed like any link (`Breakers.Judge`, when the context has evidence), ordered by score (high
first) then signature, and the first 5 kept.

### 4.3 Asking

`Desk.BrainstormCase(case, models)` asks the model with `brainstorm-system.txt` and
`brainstorm-ask.txt` (`{{title}}` the case's title; `{{facts}}` the lines of §4.4), the schema, and
at most 2000 tokens, then `Desk.AddIdeas(case, Read(answer))`.

`Desk.AddIdeas(case, ideas)` keeps each idea whose text the case does not have yet in `ideas`
(`data.md`) as JSON (`{"Text","Acts":[{"Subject","Relation","Object"}],"Question","Tool",
"Argument"}`, compact, the default encoder, `json-encoding.md`). Each new idea without a proof in
the case's context (as for §3) and with a question becomes a follow-up with no link. It returns how
many follow-ups were added. `Desk.Ideas(case)` lists a case's ideas, oldest first.

`Connect` brainstorms after predicting ties and logs `<n> brainstormed idea to check.` (`ideas`
when `n` is not 1) when any follow-ups were added; when the model cannot be reached, `Ideas could
not be brainstormed: <message>`, and the case goes on.

### 4.4 What the model is shown

The case's facts, then every other usable fact that touches a party of the case (`Actors`), in
the graph's order, at most 60, each `- <sentence>` (the fact's sentence, which carries its date and modality), joined by
`\n`.

---

## 5. Checks

After the harvest checks, on the same desk (`checks.md` §3c):

- `Predict <name>` for each fixture of `shared/fixtures/predict/`, by name without `.json` in
  ordinal order: `{"facts", "case", "fine", "expect"}`. The context is that of a pattern fixture
  (`patterns.md` §8, no board); `Predict.Ties` as `<a name>|<b name>|<score, 3 places>|<question>|<argument>`
  equals `expect`.
- `Brainstorm <name>` for each fixture of `shared/fixtures/brainstorm/`: `{"facts", "case",
  "answer", "expect"}`; `ideas = Read(answer as compact JSON)`; `{"ideas": count, "links":
  Links(ideas, context) as <signature>|<title>|<score, 3 places>, "steps": each idea without a
  proof and with a question as <question>|<tool>|<FollowUpArgument(tool, argument)>}` equals
  `expect`; each idea written as JSON, read back and written again gives the same text; and
  `Read` gives no ideas for `[]`, `not json` and `{"Ideas": 3}`.

The section 3c checks after them are in `checks.md`.
