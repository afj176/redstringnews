//! What the board shows (Views.cs, `shared/spec/board.md`): the layers strings are drawn in, the
//! filters an editor puts on the connections list, and why two parties are not connected.

use crate::desk::Desk;
use crate::memory::{Fact, LINK_COLUMNS, Link};
use crate::patterns::Context;
use crate::{Error, Result, breakers, connections, ontology};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

/// One layer (board.md 1): its strings' colour, its label token and its relation families.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub id: String,
    pub name: String,
    pub string: String,
    pub text: String,
    pub families: Vec<String>,
}

fn load_layers() -> Result<Vec<Layer>> {
    let v: Value = serde_json::from_str(&crate::shared::text("design/layers.json")?)?;
    let str_of = |n: &Value, key: &str| n[key].as_str().map_or_else(|| n[key].to_string(), str::to_string);
    let layers: Vec<Layer> = v["layers"]
        .as_array()
        .ok_or_else(|| Error::InvalidData("Missing design/layers.json layers".into()))?
        .iter()
        .map(|n| Layer {
            id: str_of(n, "id"),
            name: str_of(n, "name"),
            string: str_of(n, "string"),
            text: str_of(n, "text"),
            families: n["families"].as_array().map(|a| a.iter().map(|f| f.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default(),
        })
        .collect();
    if layers.is_empty() {
        return Err(Error::InvalidData("design/layers.json has no layers".into()));
    }
    Ok(layers)
}

/// Every layer, in file order (`shared/design/layers.json`).
pub fn layers() -> Result<&'static [Layer]> {
    static LAYERS: OnceLock<std::result::Result<Vec<Layer>, String>> = OnceLock::new();
    LAYERS.get_or_init(|| load_layers().map_err(|e| e.to_string())).as_deref().map_err(|e| Error::InvalidData(e.clone()))
}

/// The layer of a relation, by its family; the last layer when none holds it.
pub fn layer_of(relation: &str) -> Result<&'static Layer> {
    let all = layers()?;
    let family = ontology::top(relation);
    Ok(all.iter().find(|l| l.families.contains(&family)).unwrap_or(&all[all.len() - 1]))
}

/// A link's layer: the one most of its facts are in, the earliest of those on a tie.
pub fn layer_of_facts<F: std::borrow::Borrow<Fact>>(facts: &[F]) -> Result<&'static Layer> {
    let all = layers()?;
    if facts.is_empty() {
        return Ok(&all[all.len() - 1]);
    }
    let of: Vec<&'static Layer> = facts.iter().map(|f| layer_of(&f.borrow().relation)).collect::<Result<_>>()?;
    let mut best = of[0];
    let mut most = 0;
    for l in &of {
        let n = of.iter().filter(|x| x.id == l.id).count();
        if n > most {
            (best, most) = (l, n);
        }
    }
    Ok(best)
}

/// A string's width on the board: confidence makes it heavier (`Math.Round(x, 1)`, half to even).
pub fn width(confidence: f64) -> f64 {
    ((1.2 + 2.4 * confidence.clamp(0.0, 1.0)) * 10.0).round_ties_even() / 10.0
}

/// What an editor asks the connections list to show (board.md 2); every field empty by default.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LinkFilter {
    pub layer: String,
    pub pattern: String,
    pub party: i64,
    pub from: i32,
    pub to: i32,
    pub confidence: f64,
    pub weak: bool,
    pub dismissed: bool,
}

impl LinkFilter {
    /// Below this score a link is a weak lead, shown only when asked for.
    pub const WEAK_SCORE: f64 = 0.5;

    /// Whether the filter keeps a link, given its facts in its order (unknown ids dropped).
    pub fn keeps<F: std::borrow::Borrow<Fact>>(&self, link: &Link, facts: &[F]) -> Result<bool> {
        if link.status == "dismissed" && !self.dismissed {
            return Ok(false);
        }
        if link.score < Self::WEAK_SCORE && !self.weak {
            return Ok(false);
        }
        if link.confidence < self.confidence {
            return Ok(false);
        }
        if !self.pattern.is_empty() && link.pattern != self.pattern {
            return Ok(false);
        }
        if !self.layer.is_empty() && layer_of_facts(facts)?.id != self.layer {
            return Ok(false);
        }
        if self.party != 0 && !facts.iter().any(|f| f.borrow().subject == self.party || f.borrow().object == self.party) {
            return Ok(false);
        }
        if self.from != 0 || self.to != 0 {
            let fits = facts
                .iter()
                .filter_map(|f| connections::when(&f.borrow().date).map(|w| w.0))
                .any(|y| (self.from == 0 || y >= self.from) && (self.to == 0 || y <= self.to));
            if !fits {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The links the filter keeps, in their order.
    pub fn apply(&self, links: &[Link], facts: &HashMap<i64, Fact>) -> Result<Vec<Link>> {
        let mut kept = Vec::new();
        for l in links {
            let of: Vec<&Fact> = l.facts.iter().filter_map(|id| facts.get(id)).collect();
            if self.keeps(l, &of)? {
                kept.push(l.clone());
            }
        }
        Ok(kept)
    }
}

/// One path between two parties (board.md 3): its facts, its confidence and what stopped it.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    pub facts: Vec<i64>,
    pub confidence: f64,
    pub lines: Vec<String>,
}

/// Paths are at most this many facts long.
pub const DEPTH: usize = 4;

/// At most this many paths are shown.
pub const MOST: usize = 3;

/// A party tied by more facts than this is not followed through, as the chain finder does not.
pub const HUB: i32 = 60;

/// Why are two parties not connected? The nearest paths, each with what stopped it being shown;
/// none when `a` is `b`, either is not in the graph, or no chain of at most [`DEPTH`] facts joins them.
pub fn why_not(c: &Context, a: i64, b: i64) -> Result<Vec<Path>> {
    let g = &c.graph;
    if a == b || !g.names.contains_key(&a) || !g.names.contains_key(&b) {
        return Ok(Vec::new());
    }
    let mut paths = shortest(c, a, b, false);
    let mut through_hub = false;
    if paths.is_empty() {
        paths = shortest(c, a, b, true);
        through_hub = !paths.is_empty();
    }
    let degree = |p: i64| g.degree.get(&p).copied().unwrap_or(0);
    let mut result = Vec::new();
    for (parties, facts) in paths.into_iter().take(MOST) {
        let mut lines = Vec::new();
        if through_hub {
            for &p in &parties[1..parties.len() - 1] {
                if degree(p) > HUB {
                    lines.push(format!("{} is in {} facts, too many for a tie through it to say anything.", g.names[&p], degree(p)));
                }
            }
        }
        let signature = format!("why:{}", facts.iter().map(i64::to_string).collect::<Vec<_>>().join("-"));
        let link = Link { kind: "chain".into(), signature, facts: facts.clone(), score: 1.0, status: "new".into(), ..Link::default() };
        let (mut confidence, mut veto) = (1.0, false);
        if let Some(e) = &c.evidence
            && let Some((w, vetoed)) = breakers::weigh(link, c, e)?
        {
            (confidence, veto) = (w.confidence, vetoed);
            for line in w.against.split('\n').filter(|l| !l.is_empty()) {
                lines.push(line.split_once('\t').map_or(line, |(_, rest)| rest).to_string());
            }
        }
        lines.push(if veto {
            "A breaker rules it out.".to_string()
        } else if confidence < 0.25 {
            format!("Too weak to show: confidence {confidence:.3}.")
        } else if through_hub {
            "Only a party tied to everything joins them.".to_string()
        } else {
            "Nothing stops it: no pattern asks for this shape.".to_string()
        });
        result.push(Path { facts, confidence, lines });
    }
    Ok(result)
}

/// Every shortest path from a to b of at most [`DEPTH`] facts, each hop by its lowest fact id;
/// ordered by fact ids (one by one, then by length). Each is its parties and its facts.
pub(crate) fn shortest(c: &Context, a: i64, b: i64, hubs: bool) -> Vec<(Vec<i64>, Vec<i64>)> {
    let g = &c.graph;
    let mut near: HashMap<i64, BTreeMap<i64, i64>> = HashMap::new();
    let mut near_of = |p: i64| -> BTreeMap<i64, i64> {
        near.entry(p)
            .or_insert_with(|| {
                let mut s = BTreeMap::new();
                for f in g.around(p) {
                    let other = if f.subject == p { f.object } else { f.subject };
                    if other != p && s.get(&other).is_none_or(|&id| f.id < id) {
                        s.insert(other, f.id);
                    }
                }
                s
            })
            .clone()
    };
    let mut depth: HashMap<i64, usize> = HashMap::from([(a, 0)]);
    let mut before: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut frontier = vec![a];
    let mut d = 1;
    while d <= DEPTH && !frontier.is_empty() && !depth.contains_key(&b) {
        let mut next = Vec::new();
        for &p in &frontier {
            if p != a && !hubs && g.degree.get(&p).copied().unwrap_or(0) > HUB {
                continue;
            }
            for &q in near_of(p).keys() {
                if depth.get(&q).is_some_and(|&dq| dq < d) {
                    continue;
                }
                if !depth.contains_key(&q) {
                    depth.insert(q, d);
                    next.push(q);
                }
                before.entry(q).or_default().push(p);
            }
        }
        frontier = next;
        d += 1;
    }
    if !depth.contains_key(&b) {
        return Vec::new();
    }
    let mut parties_found: Vec<Vec<i64>> = Vec::new();
    fn walk(p: i64, a: i64, back: &mut Vec<i64>, before: &HashMap<i64, Vec<i64>>, found: &mut Vec<Vec<i64>>) {
        if p == a {
            found.push(std::iter::once(a).chain(back.iter().rev().copied()).collect());
            return;
        }
        let mut from: Vec<i64> = crate::text::distinct(before[&p].iter().copied());
        from.sort_unstable();
        back.push(p);
        for q in from {
            walk(q, a, back, before, found);
        }
        back.pop();
    }
    walk(b, a, &mut Vec::new(), &before, &mut parties_found);
    let mut paths: Vec<(Vec<i64>, Vec<i64>)> = parties_found
        .into_iter()
        .map(|parties| {
            let facts = parties.windows(2).map(|w| near_of(w[0])[&w[1]]).collect();
            (parties, facts)
        })
        .collect();
    // Fact ids compared one by one, then by length (a stable sort, as `OrderBy`).
    paths.sort_by(|x, y| x.1.iter().zip(&y.1).find(|(p, q)| p != q).map_or_else(|| x.1.len().cmp(&y.1.len()), |(p, q)| p.cmp(q)));
    paths
}

impl Desk {
    /// Every link of a case, dismissed ones too: accepted first, dismissed last, then by score.
    pub fn all_links(&self, case_id: i64) -> Result<Vec<Link>> {
        self.read(
            &format!("SELECT {LINK_COLUMNS} FROM links WHERE case_id=$p0 ORDER BY status='accepted' DESC, status='dismissed', score DESC"),
            &[&case_id],
            Link::from_row,
        )
    }

    /// Why two parties of the case are not connected (board.md 3), on everything on file, with
    /// the case's sources and the desk's evidence, rulings and breakers (packs' too).
    pub fn why_not_connected(&self, case_id: i64, a: i64, b: i64) -> Result<Vec<Path>> {
        let all = connections::usable(self)?;
        let sources: HashSet<i64> = self.case_sources(case_id)?.into_iter().collect();
        let mut context = connections::context(all, sources, &[], HashMap::new(), HashMap::new(), Some(self));
        let stored = self.all_facts()?;
        let confidential = self.confidential()?;
        let mut described = HashMap::new();
        for id in crate::text::distinct(stored.iter().map(|f| f.source)) {
            let source = match self.article_by_id(id)? {
                Some(art) => breakers::Source { id, title: art.title, url: art.url, date: crate::text::left16(&art.date, 10), confidential: confidential.contains(&id) },
                None => breakers::Source { id, title: format!("source {id}"), url: String::new(), date: String::new(), confidential: confidential.contains(&id) },
            };
            described.insert(id, source);
        }
        let fine = std::rc::Rc::new(breakers::cached_fine(move |id| self.fine(id).unwrap_or_default()));
        let shared = fine.clone();
        context.fine = Box::new(move |id| shared(id));
        context.evidence = Some(breakers::Evidence::new(stored, described, move |id| fine(id), self.rulings()?));
        let packs = self.all_packs()?;
        context.breaker_set = Some(breakers::all()?.iter().chain(packs.iter().flat_map(|p| p.breakers.iter())).cloned().collect());
        why_not(&context, a, b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fact(relation: &str) -> Fact {
        let s = |x: &str| x.to_string();
        Fact {
            id: 0,
            subject: 1,
            subject_name: s("A"),
            subject_kind: s("organization"),
            relation: s(relation),
            object: 2,
            object_name: s("B"),
            object_kind: s("organization"),
            value: String::new(),
            date: String::new(),
            source: 1,
            quote: s("q"),
            status: s("found"),
            origin: s("model"),
            modality: s("stated"),
            phrase: String::new(),
            amount: String::new(),
            role: String::new(),
            place: String::new(),
            until: String::new(),
        }
    }

    #[test]
    fn layers_hold_every_family_once() {
        let all = layers().unwrap();
        assert_eq!(all.len(), 6);
        assert!(ontology::families().iter().all(|f| all.iter().filter(|l| l.families.iter().any(|x| x == f)).count() == 1));
        assert_eq!(layer_of("paid").unwrap().id, "money");
        assert_eq!(layer_of("nonsense").unwrap().id, "work");
        assert_eq!(layer_of_facts(&[fact("works_for"), fact("paid"), fact("paid")]).unwrap().id, "money");
        assert_eq!(layer_of_facts(&[fact("works_for"), fact("paid")]).unwrap().id, "work");
        assert_eq!(layer_of_facts::<Fact>(&[]).unwrap().id, "work");
    }

    #[test]
    fn widths_round_half_to_even() {
        assert_eq!(width(0.0), 1.2);
        assert_eq!(width(0.5), 2.4);
        assert_eq!(width(1.0), 3.6);
        assert_eq!(width(2.0), 3.6);
        assert_eq!(width(-1.0), 1.2);
    }
}
