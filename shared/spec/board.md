# The board: layers, filters, why not

Status: **built** (connections phase 10). This is the exact contract every engine follows.
`connections.md` §10 is the design; `ui.md` says where each piece sits on screen.

"Lower case" is `ToLowerInvariant`. Comparisons are ordinal. A fact's **family** is
`Ontology.Top(relation)` and its **year** `Connections.When(date).Year`, or none. Numbers are
printed with `0.000` and the invariant culture.

---

## 1. Layers

`shared/design/layers.json` is `{"layers": [{"id", "name", "string", "text", "families"}]}`: six
layers, in this order, each with the colour of its strings (`string`, `#RRGGBB`), the label token
its text takes (`text`, a `design/tokens.json` colour name) and the relation families in it. Every
family of the ontology is in exactly one layer.

| id | name | string | families |
|---|---|---|---|
| `power` | Power | `#C8302A` | office, governance, regulation, politics, favor, influence |
| `money` | Money | `#E8A33A` | money |
| `people` | People and kin | `#5B8FD6` | identity, kinship, social, education |
| `knowledge` | Knowledge | `#3E9E6A` | knowledge, statement, scrutiny, concealment, response |
| `place` | Places and contact | `#8A6BBE` | place, movement, contact |
| `work` | Work and ownership | `#B8AE9C` | employment, membership, ownership, production, dependence, coordination, opposition, harm, topic, other |

- `Layers.Of(relation)`: the layer whose families hold the relation's family; the last layer
  (`work`) when none does.
- `Layers.Of(facts)`: the layer most of the facts are in; on a tie, the one of the earliest of
  those facts; `work` for no facts. This is a link's layer.
- `Layers.Width(confidence) = round(1.2 + 2.4 × clamp(confidence, 0, 1), 1)`: a string's width in
  device-independent pixels.

On the board a lead string (a link that is not dismissed) takes its layer's colour and its
confidence's width; it is dashed unless the link is accepted. Strings an editor pinned by hand keep
the red of `ui.md`.

---

## 2. Filters

`LinkFilter(layer, pattern, party, from, to, confidence, weak, dismissed)`, every field empty (`""`,
0 or false) by default. `Keeps(link, facts)` with the link's facts, in its order, unknown ids
dropped:

1. a dismissed link only when `dismissed`;
2. a link with score below `WeakScore` (0.5) only when `weak`;
3. not when its confidence is below `confidence`;
4. when `pattern` is set, only a link of that pattern;
5. when `layer` is set, only a link of that layer (§1);
6. when `party` is set, only a link with a fact whose subject or object is that party;
7. when `from` or `to` is set, only a link with a fact whose year is at least `from` (when set) and
   at most `to` (when set).

`Apply(links, facts by id)` keeps the links the filter keeps, in their order.
`Desk.AllLinks(case)` gives every link of a case, dismissed ones too: accepted first, dismissed
last, then by score (high first).

---

## 3. Why not?

`WhyNot.Ask(context, a, b)` tells an editor why two parties are not connected: the nearest paths of
facts between them and what stopped each one. None when `a` is `b` or either is not in the graph.

1. **Paths.** A breadth-first search from `a` over the graph's facts, up to `Depth` (4) facts. A
   party's neighbours are the other parties of its facts (`Graph.Around`), each by the fact with
   the lowest id. A party other than `a` with more than `Hub` (60) facts is not passed through. The
   search stops at the first depth that reaches `b`; every shortest path is kept, ordered by its
   fact ids (compared one by one, then by length).
2. **Through a hub.** When there is no path, the search is repeated passing through hubs. Then each
   path's lines start, for each party on it other than `a` and `b` with more than `Hub` facts,
   `<name> is in <n> facts, too many for a tie through it to say anything.`
3. **Weighing.** The first `Most` (3) paths are each weighed as a link of kind `chain`
   (`Breakers.Weigh`, `breakers.md` §4) with the case's evidence: its confidence, whether a breaker
   vetoed it, and its against lines (the text after the tab), which are added to its lines.
   Without evidence the confidence is 1 and there are no against lines.
4. **Verdict.** The last line is the first that holds of: vetoed, `A breaker rules it out.`;
   confidence below 0.25, `Too weak to show: confidence <c>.`; through a hub, `Only a party tied to
   everything joins them.`; else `Nothing stops it: no pattern asks for this shape.`

A path is `(facts, confidence, lines)`. `Breakers.Weigh(link, context, evidence)` is what `Judge`
uses for each link: `Judge` keeps a weighed link when it is not vetoed and its confidence is at
least 0.25.

`Desk.WhyNotConnected(case, a, b)` asks on every usable fact on file, with the case's sources and
the desk's evidence, rulings and breakers (packs' too), as `Connections.Find` does.

---

## 4. On screen

- **Connections tab** (`ui.md` §9.12): a filter bar (layer, pattern, party, years, confidence, show
  weak leads, show dismissed) over `AllLinks`; each link a card with its layer, confidence, the
  facts, the lines for and against, the steps that would settle it (`Stories.Settle`, each with
  *Add as follow-up*), *Accept*, *Dismiss* with a reason from `Breakers.Reasons`, and *Restore* for
  a dismissed link. Below, *Why not?*: two party pickers and the paths `WhyNotConnected` gives.
- **Hypotheses tab**: one card per hypothesis (`Stories.Build`): its account, cast, timeline, the
  money, motive, means and opportunity, the innocent and rival lines, the matrix, the settle steps
  with *Add these steps* (`AddSettle`), *Watch* (`WatchHypothesis`, `UnwatchHypothesis`) and *Ask
  the sceptic*.
- **Packs** (a Memory tab): the built-in and imported packs with import, export and remove; the
  learned patterns and the harvested schemes.

---

## 5. Checks

`Why not <name>` for each fixture of `shared/fixtures/whynot/`, by name without `.json` in ordinal
order: `{"facts", "case", "fine", "sources", "rulings", "ask", "expect"}`. The context is that of a
pattern fixture (`patterns.md` §8, no board) with the evidence of a breaker fixture (`breakers.md`
§8) and no rulings. For each pair of party names in `ask` (a name not in the graph is party 0), the
paths as `<fact ids joined by ->|<confidence>|<lines joined by " / ">`; the lists equal `expect`.

The section 3c checks `Strings take the colour of their layer and the weight of their confidence`
and `Filters show only the links an editor asks for` are in `checks.md`.
