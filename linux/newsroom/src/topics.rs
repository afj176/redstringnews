//! An editor's own topics, and the ones the newsroom's cases suggest (Topics.cs,
//! `shared/spec/sources.md` 3.3a). The topics that come with the app are a short list; a beat is
//! whatever its editor says it is.

use crate::atlas::{self, Topic};
use crate::desk::Desk;
use crate::dotnet_json::Json;
use crate::text::{self, re};
use crate::{Cancel, Result};
use serde_json::Value;
use std::collections::HashSet;

/// A label as it is kept: every run of whitespace one space, trimmed, at most 40 UTF-16 units.
pub fn label(text: &str) -> String {
    clean(text, 40)
}

/// A topic the model suggested, and its one sentence of why (sources.md 3.3b).
#[derive(Clone, Debug, PartialEq)]
pub struct Idea {
    pub topic: Topic,
    pub why: String,
}

/// Every run of whitespace one space, trimmed, cut to `most` UTF-16 units with trailing
/// whitespace trimmed.
fn clean(text: &str, most: usize) -> String {
    let s = text::squash(text);
    if text::len16(&s) > most { text::left16(&s, most).trim_end().to_string() } else { s }
}

fn lines<S: AsRef<str>>(items: &[S]) -> String {
    let lines: Vec<String> = items.iter().map(|i| clean(i.as_ref(), 160)).filter(|i| !i.is_empty()).map(|i| format!("- {i}")).collect();
    if lines.is_empty() { "- (none)".into() } else { lines.join("\n") }
}

/// What the model is asked: the topics followed, the cases and the wire's headlines, each a list.
pub fn question<A: AsRef<str>, B: AsRef<str>, C: AsRef<str>>(have: &[A], cases: &[B], headlines: &[C]) -> Result<String> {
    Ok(crate::shared::prompt("topics-suggest.txt")?.replace("{{have}}", &lines(have)).replace("{{cases}}", &lines(cases)).replace("{{headlines}}", &lines(headlines)))
}

/// The model's answer, read with care: each label that makes a topic not among `have`, once,
/// with its why (at most 160 units); at most 6. An answer that is not the JSON asked for gives
/// none.
pub fn read(answer: &str, have: &[Topic]) -> Vec<Idea> {
    let mut ideas = Vec::new();
    let Ok(root) = serde_json::from_str::<Value>(answer) else { return ideas };
    let Some(list) = root.as_object().and_then(|o| o.get("topics")).and_then(Value::as_array) else { return ideas };
    let mut keys: HashSet<String> = have.iter().map(|t| t.key.clone()).collect();
    for item in list {
        if ideas.len() == 6 {
            break;
        }
        let Some(i) = item.as_object() else { continue };
        let Some(topic) = i.get("label").and_then(Value::as_str).and_then(own) else { continue };
        if !keys.insert(topic.key.clone()) {
            continue;
        }
        ideas.push(Idea { topic, why: clean(i.get("why").and_then(Value::as_str).unwrap_or(""), 160) });
    }
    ideas
}

/// Asks the model which topics the newsroom's cases and wire point to (sources.md 3.3b), and
/// keeps them. Returns the ideas that were not kept before.
pub fn ask(desk: &Desk, models: &mut dyn crate::llm::Chat, log: &dyn Fn(&str), cancel: &Cancel) -> Result<Vec<Idea>> {
    let (cases, headlines) = desk.topic_material()?;
    if cases.is_empty() && headlines.is_empty() {
        return Ok(Vec::new());
    }
    models.ready(&desk.setting("model")?, log, cancel)?;
    log("Looking for topics in your cases and wire…");
    let have = desk.all_topics()?;
    let labels: Vec<&str> = have.iter().map(|t| t.label.as_str()).collect();
    let answer = models.chat(&crate::shared::prompt("topics-system.txt")?, &question(&labels, &cases, &headlines)?, cancel, Some(&crate::llm::schema("topics-schema.json")?), 600)?;
    let ideas = read(&answer, &have);
    let before = desk.topic_ideas()?;
    let fresh: Vec<Idea> = ideas.into_iter().filter(|i| !before.iter().any(|b| b.topic.key == i.topic.key)).collect();
    desk.keep_topic_ideas(fresh.iter().chain(before.iter()))?;
    Ok(fresh)
}

/// A label's slug: lower case, every run of characters other than a–z and 0–9 one hyphen,
/// trimmed of hyphens.
pub fn slug(label: &str) -> String {
    re!("[^a-z0-9]+").replace_all(&text::lower(label), "-").trim_matches('-').to_string()
}

/// The topic an editor's own label makes, or `None` when it has no letters or digits or is one
/// of the app's topics (by key or by label, ignoring case). Its key is `own-` and the slug; it
/// is searched for as the label, watched for as the slug's words with any whitespace between
/// them, and names no agency.
pub fn own(text: &str) -> Option<Topic> {
    let label = label(text);
    let slug = slug(&label);
    if slug.is_empty() || atlas::topics().iter().any(|t| t.key == slug || text::eq_ignore_case(&t.label, &label)) {
        return None;
    }
    Some(Topic { key: format!("own-{slug}"), terms: vec![label.clone()], watch: slug.replace('-', r"\s+"), federal: Vec::new(), courts: false, govuk: label.clone(), label })
}

/// Topics a newsroom's own facts suggest: `own` of each industry; those that are already a topic
/// (by key) or make none are left out; most named first, then by label in ordinal order; at
/// most 6.
pub fn suggest<S: AsRef<str>>(industries: impl IntoIterator<Item = S>, have: &[Topic]) -> Vec<Topic> {
    let keys: HashSet<&str> = have.iter().map(|t| t.key.as_str()).collect();
    let mut groups: Vec<(Topic, usize)> = Vec::new();
    for t in industries.into_iter().filter_map(|i| own(i.as_ref())) {
        if keys.contains(t.key.as_str()) {
            continue;
        }
        match groups.iter_mut().find(|g| g.0.key == t.key) {
            Some(g) => g.1 += 1,
            None => groups.push((t, 1)),
        }
    }
    groups.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.label.encode_utf16().cmp(b.0.label.encode_utf16())));
    groups.into_iter().take(6).map(|g| g.0).collect()
}

/// The labels as the setting keeps them: a JSON array, as .NET's serializer writes it.
fn stored<'a>(topics: impl IntoIterator<Item = &'a Topic>) -> String {
    Json::Array(topics.into_iter().map(|t| Json::from(&t.label)).collect()).to_compact()
}

impl Desk {
    /// The editor's own topics, in the order they were added (setting `own-topics`, a JSON array
    /// of labels).
    pub fn own_topics(&self) -> Result<Vec<Topic>> {
        // As `JsonSerializer.Deserialize<List<string>>`: anything but an array of texts (or
        // nulls, which make no topic) reads as none.
        let labels: Vec<String> = match serde_json::from_str::<Value>(&self.setting_or("own-topics", "[]")?) {
            Ok(Value::Array(items)) if items.iter().all(|v| v.is_string() || v.is_null()) => items.iter().map(|v| v.as_str().unwrap_or("").to_string()).collect(),
            _ => Vec::new(),
        };
        let mut seen = HashSet::new();
        Ok(labels.iter().filter_map(|l| own(l)).filter(|t| seen.insert(t.key.clone())).collect())
    }

    /// The app's topics, then the editor's own.
    pub fn all_topics(&self) -> Result<Vec<Topic>> {
        let mut all = atlas::topics().to_vec();
        all.extend(self.own_topics()?);
        Ok(all)
    }

    /// Adds an own topic; returns it, the one already there with its key, or `None` when the
    /// label makes none.
    pub fn add_own_topic(&self, text: &str) -> Result<Option<Topic>> {
        let Some(topic) = own(text) else { return Ok(None) };
        let mut mine = self.own_topics()?;
        if let Some(there) = mine.iter().find(|t| t.key == topic.key) {
            return Ok(Some(there.clone()));
        }
        mine.push(topic.clone());
        self.set("own-topics", &stored(&mine))?;
        Ok(Some(topic))
    }

    /// Removes an own topic, from the beat too.
    pub fn remove_own_topic(&self, key: &str) -> Result<()> {
        self.set("own-topics", &stored(self.own_topics()?.iter().filter(|t| t.key != key)))?;
        let beat = self.setting("beat-topics")?;
        self.set("beat-topics", &beat.split(',').filter(|k| !k.is_empty() && *k != key).collect::<Vec<_>>().join(","))
    }

    /// What the model reads to suggest topics (sources.md 3.3b): the titles of the first 20
    /// cases, and of the first 40 articles that are not confidential. The sample is left out of
    /// both.
    pub fn topic_material(&self) -> Result<(Vec<String>, Vec<String>)> {
        let secret: HashSet<i64> = self.read("SELECT article FROM source_info WHERE confidential=1", &[], |r| r.get::<_, i64>(0))?.into_iter().collect();
        Ok((
            self.cases()?.into_iter().filter(|c| c.model != crate::sample::MODEL).take(20).map(|c| c.draft.title).collect(),
            self.articles()?.into_iter().filter(|a| !secret.contains(&a.id) && !a.url.contains(&format!(".{}/", crate::sample::SUFFIX))).take(40).map(|a| a.title).collect(),
        ))
    }

    /// The model's ideas still on offer (setting `topic-ideas`): those that make a topic the
    /// desk does not have, each once.
    pub fn topic_ideas(&self) -> Result<Vec<Idea>> {
        let mut ideas = Vec::new();
        let Ok(Value::Array(list)) = serde_json::from_str::<Value>(&self.setting_or("topic-ideas", "[]")?) else { return Ok(ideas) };
        let mut keys: HashSet<String> = self.all_topics()?.into_iter().map(|t| t.key).collect();
        for item in &list {
            let Some(i) = item.as_object() else { continue };
            let Some(topic) = i.get("label").and_then(Value::as_str).and_then(own) else { continue };
            if keys.insert(topic.key.clone()) {
                ideas.push(Idea { topic, why: i.get("why").and_then(Value::as_str).unwrap_or("").to_string() });
            }
        }
        Ok(ideas)
    }

    /// Keeps the model's ideas, the first 12.
    pub fn keep_topic_ideas<'a>(&self, ideas: impl IntoIterator<Item = &'a Idea>) -> Result<()> {
        let list: Vec<Json> = ideas.into_iter().take(12).map(|i| Json::object().with("label", &i.topic.label).with("why", &i.why)).collect();
        self.set("topic-ideas", &Json::Array(list).to_compact())
    }

    /// Why a suggested topic was suggested: the model's sentence, or empty.
    pub fn topic_reason(&self, key: &str) -> Result<String> {
        Ok(self.topic_ideas()?.into_iter().find(|i| i.topic.key == key).map(|i| i.why).unwrap_or_default())
    }

    /// Topics suggested and not followed yet: the model's ideas (sources.md 3.3b), then those
    /// the facts suggest (3.3a), each once, at most 6.
    pub fn suggested_topics(&self) -> Result<Vec<Topic>> {
        let mut seen = HashSet::new();
        Ok(self.topic_ideas()?.into_iter().map(|i| i.topic).chain(self.fact_topics()?).filter(|t| seen.insert(t.key.clone())).take(6).collect())
    }

    fn fact_topics(&self) -> Result<Vec<Topic>> {
        let industries = self.read(
            "SELECT CASE WHEN f.object<>0 THEN a.name ELSE f.value END FROM facts f LEFT JOIN actors a ON a.id=f.object \
             WHERE f.relation='in_industry' AND f.status<>'rejected' \
             AND f.source NOT IN (SELECT article FROM source_info WHERE confidential=1) \
             AND f.source NOT IN (SELECT id FROM articles WHERE url LIKE $p0) ORDER BY f.id",
            &[&format!("%.{}/%", crate::sample::SUFFIX)],
            |r| Ok(r.get::<_, Option<String>>(0)?.unwrap_or_default()),
        )?;
        Ok(suggest(industries, &self.all_topics()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_and_slugs() {
        assert_eq!(label("  Data \t\n centers "), "Data centers");
        assert_eq!(label(&"x".repeat(50)).len(), 40);
        assert_eq!(label(&format!("{} b", "a".repeat(39))), "a".repeat(39));
        assert_eq!(slug("Data  Centers & AI!"), "data-centers-ai");
        assert_eq!(slug("!!!"), "");
        assert_eq!(own("Water  rights").map(|t| t.watch), Some(r"water\s+rights".to_string()));
    }
}
