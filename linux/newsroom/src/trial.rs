//! The test story (Trial.cs, `shared/spec/models.md` section 10): a short invented news story
//! with known facts, used to compare models on this computer on the work the newsroom asks of
//! them. The story, keys and families come from `shared/fixtures/test-story.json`.

use crate::desk::Article;
use crate::facts::{self, Found};
use crate::models::{self, Models};
use crate::{Cancel, Error, Result};
use std::sync::OnceLock;
use std::time::Instant;

/// One fact the story states. A model finds it when it names both parties with a fitting relation.
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    pub subject: String,
    pub object: String,
    pub families: Vec<String>,
    pub what: String,
}

/// The story and its keys.
#[derive(Clone, Debug)]
pub struct Story {
    pub title: String,
    pub date: String,
    pub url: String,
    pub body: String,
    pub keys: Vec<Key>,
}

/// The test story from the shared fixture, loaded once.
pub fn story() -> Result<&'static Story> {
    static STORY: OnceLock<Story> = OnceLock::new();
    if let Some(s) = STORY.get() {
        return Ok(s);
    }
    let v = crate::shared::fixture_json("test-story.json")?;
    let s = |x: &serde_json::Value| x.as_str().unwrap_or("").to_string();
    let a = &v["article"];
    let keys = v["keys"]
        .as_array()
        .ok_or_else(|| Error::InvalidData("test-story.json has no keys.".into()))?
        .iter()
        .map(|k| Key {
            subject: s(&k["subject"]),
            object: s(&k["object"]),
            families: k["families"].as_array().map(|f| f.iter().map(s).collect()).unwrap_or_default(),
            what: s(&k["what"]),
        })
        .collect();
    let story = Story { title: s(&a["title"]), date: s(&a["date"]), url: s(&a["url"]), body: s(&a["body"]), keys };
    Ok(STORY.get_or_init(|| story))
}

/// A model's result on the story (C# record `Trial.Result`).
#[derive(Clone, Debug, PartialEq)]
pub struct TrialResult {
    pub model: String,
    pub found: i32,
    pub total: i32,
    pub invented: i32,
    pub facts: i32,
    pub exact_quotes: i32,
    pub seconds: f64,
    pub when: String,
}

impl TrialResult {
    /// The share of facts quoted word for word, rounded half to even.
    pub fn exact_percent(&self) -> i32 {
        if self.facts == 0 { 0 } else { (100.0 * self.exact_quotes as f64 / self.facts as f64).round_ties_even() as i32 }
    }

    /// `Found|Total|Invented|Facts|ExactQuotes|Seconds (0.0)|When`.
    pub fn save(&self) -> String {
        format!(
            "{}|{}|{}|{}|{}|{}|{}",
            self.found,
            self.total,
            self.invented,
            self.facts,
            self.exact_quotes,
            models::fixed(self.seconds, 1),
            self.when
        )
    }

    /// Reads a saved result; `None` when it is not one.
    pub fn load(model: &str, saved: &str) -> Option<TrialResult> {
        let p: Vec<&str> = saved.split('|').collect();
        if p.len() < 7 {
            return None;
        }
        let found = p[0].trim().parse().ok()?;
        Some(TrialResult {
            model: model.to_string(),
            found,
            total: p[1].trim().parse().ok()?,
            invented: p[2].trim().parse().ok()?,
            facts: p[3].trim().parse().ok()?,
            exact_quotes: p[4].trim().parse().ok()?,
            seconds: p[5].trim().parse().ok()?,
            when: p[6].to_string(),
        })
    }
}

/// The settings key for a model's result: `trial:{file name}`.
pub fn setting_for(model_file: &str) -> String {
    format!("trial:{}", std::path::Path::new(model_file).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
}

/// The stored result for a model, if it was tested.
pub fn stored(desk: &crate::desk::Desk, model_file: &str) -> Result<Option<TrialResult>> {
    let key = setting_for(model_file);
    let saved = desk.setting(&key)?;
    Ok(TrialResult::load(&key["trial:".len()..], &saved))
}

/// Saves a result under `trial:{model}`.
pub fn save(desk: &crate::desk::Desk, result: &TrialResult) -> Result<()> {
    desk.set(&setting_for(&result.model), &result.save())
}

fn has(text_: &str, key: &str) -> bool {
    crate::text::contains_ignore_case(text_, key)
}

/// Scores what a model read from the story (`models.md` 10.4).
pub fn score(model: &str, found: &[Found], seconds: f64) -> Result<TrialResult> {
    let st = story()?;
    let article = Article::new(0, &st.title, &st.url, &st.body, &st.date);
    let whole = format!("{} {}", st.title, st.body);
    let found_keys = st
        .keys
        .iter()
        .filter(|k| {
            found.iter().any(|f| {
                k.families.iter().any(|x| x == facts::family(&f.relation))
                    && ((has(&f.subject, &k.subject) && (has(&f.object, &k.object) || has(&f.quote, &k.object)))
                        || (has(&f.object, &k.subject) && has(&f.subject, &k.object)))
            })
        })
        .count();
    let (mut invented, mut exact) = (0, 0);
    for f in found {
        let quote = crate::text::trim_chars(f.quote.trim(), &['"', '“', '”']);
        if crate::text::len16(quote) >= 12 && has(&whole, quote) {
            exact += 1;
        }
        let named = facts::named(&f.subject, &whole, f.subject_kind == "person")
            && (f.object_kind == "amount" || f.object_kind == "text" || facts::named(&f.object, &whole, f.object_kind == "person"));
        if !named || facts::snap(&f.quote, &format!("{} {}", f.subject, f.object), &article).is_none() {
            invented += 1;
        }
    }
    Ok(TrialResult {
        model: model.to_string(),
        found: found_keys as i32,
        total: st.keys.len() as i32,
        invented,
        facts: found.len() as i32,
        exact_quotes: exact,
        seconds,
        when: chrono::Local::now().format("%Y-%m-%d").to_string(),
    })
}

/// Runs the loaded model on the story and scores it. Loading is the caller's, first.
pub fn run(models: &Models, model: &str, cancel: &Cancel) -> Result<TrialResult> {
    let st = story()?;
    let clock = Instant::now();
    let found = facts::extract(models, &st.title, &st.date, &st.body, cancel)?;
    let name = std::path::Path::new(model).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    score(&name, &found, clock.elapsed().as_secs_f64())
}

/// The line the check runner prints for a result.
pub fn line(r: &TrialResult) -> String {
    format!(
        "TRIAL {}: {}/{} found, {} invented of {}, {}% exact, {}s",
        r.model,
        r.found,
        r.total,
        r.invented,
        r.facts,
        r.exact_percent(),
        models::fixed(r.seconds, 1)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoring_cases() {
        let v = crate::shared::fixture_json("test-story.json").unwrap();
        for case in v["scoringCases"].as_array().unwrap() {
            let s = |x: &serde_json::Value, k: &str| x[k].as_str().unwrap_or("").to_string();
            let found: Vec<Found> = case["facts"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| Found::new(&s(f, "Subject"), &s(f, "SubjectKind"), &s(f, "Relation"), &s(f, "Object"), &s(f, "ObjectKind"), &s(f, "Date"), &s(f, "Quote")))
                .collect();
            let r = score("x", &found, 1.0).unwrap();
            let e = &case["expected"];
            let got = (r.found, r.total, r.invented, r.facts, r.exact_quotes);
            let want = (
                e["found"].as_i64().unwrap() as i32,
                e["total"].as_i64().unwrap() as i32,
                e["invented"].as_i64().unwrap() as i32,
                e["facts"].as_i64().unwrap() as i32,
                e["exactQuotes"].as_i64().unwrap() as i32,
            );
            assert_eq!(got, want, "{}", case["name"]);
        }
        assert_eq!(story().unwrap().body.encode_utf16().count(), 1585);
    }

    #[test]
    fn saving() {
        let r = TrialResult { model: "m".into(), found: 4, total: 12, invented: 1, facts: 5, exact_quotes: 4, seconds: 37.25, when: "2026-12-04".into() };
        assert_eq!(r.save(), "4|12|1|5|4|37.3|2026-12-04");
        assert_eq!(r.exact_percent(), 80);
        let back = TrialResult::load("x", &r.save()).unwrap();
        assert_eq!((back.found, back.invented), (4, 1));
        assert!(TrialResult::load("x", "a|b").is_none());
    }
}
