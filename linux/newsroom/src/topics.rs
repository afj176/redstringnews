//! An editor's own topics, and the ones the newsroom's cases suggest (Topics.cs,
//! `shared/spec/sources.md` 3.3a). The topics that come with the app are a short list; a beat is
//! whatever its editor says it is.

use crate::atlas::{self, Topic};
use crate::desk::Desk;
use crate::dotnet_json::Json;
use crate::text::{self, re};
use crate::Result;
use serde_json::Value;
use std::collections::HashSet;

/// A label as it is kept: every run of whitespace one space, trimmed, at most 40 UTF-16 units.
pub fn label(text: &str) -> String {
    let s = text::squash(text);
    if text::len16(&s) > 40 { text::left16(&s, 40).trim_end().to_string() } else { s }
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

    /// Topics this newsroom's facts suggest and it does not have yet (sources.md 3.3a).
    pub fn suggested_topics(&self) -> Result<Vec<Topic>> {
        let industries = self.read(
            "SELECT CASE WHEN f.object<>0 THEN a.name ELSE f.value END FROM facts f LEFT JOIN actors a ON a.id=f.object \
             WHERE f.relation='in_industry' AND f.status<>'rejected' \
             AND f.source NOT IN (SELECT article FROM source_info WHERE confidential=1) ORDER BY f.id",
            &[],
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
