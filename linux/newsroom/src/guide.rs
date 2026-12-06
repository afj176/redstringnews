//! Know your desk (Guide.cs, `shared/spec/guide.md`): the things the app can do, each ticked the
//! first time the editor does it, and the tips shown once, when they are useful. There is no tour
//! and no score; the list is what was done and what was not.

use crate::desk::Desk;
use crate::{sample, Error, Result};
use serde_json::Value;
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub done: String,
}

/// One thing the app can do: where it lives (`go`) and how to do it.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub group: String,
    pub go: String,
    pub title: String,
    pub how: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tip {
    pub id: String,
    pub title: String,
    pub text: String,
}

/// How far one group is: its items in order, with whether each was done.
#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    pub group: Group,
    pub items: Vec<(Item, bool)>,
}

impl Progress {
    pub fn count(&self) -> usize {
        self.items.iter().filter(|i| i.1).count()
    }

    pub fn complete(&self) -> bool {
        self.count() == self.items.len()
    }
}

/// `shared/guide/guide.json`, in file order.
pub struct Guide {
    pub groups: Vec<Group>,
    pub items: Vec<Item>,
    pub tips: Vec<Tip>,
}

/// The guide, read once.
pub fn guide() -> Result<&'static Guide> {
    static GUIDE: OnceLock<std::result::Result<Guide, String>> = OnceLock::new();
    GUIDE
        .get_or_init(|| {
            let load = || -> Result<Guide> {
                let root: Value = serde_json::from_str(&crate::shared::text("guide/guide.json")?)?;
                let s = |n: &Value, key: &str| n.get(key).and_then(Value::as_str).unwrap_or("").to_string();
                let list = |key: &str| root.get(key).and_then(Value::as_array).cloned().ok_or_else(|| Error::InvalidData(format!("guide.json has no {key}")));
                Ok(Guide {
                    groups: list("groups")?.iter().map(|g| Group { id: s(g, "id"), name: s(g, "name"), done: s(g, "done") }).collect(),
                    items: list("items")?.iter().map(|i| Item { id: s(i, "id"), group: s(i, "group"), go: s(i, "go"), title: s(i, "title"), how: s(i, "how") }).collect(),
                    tips: list("tips")?.iter().map(|t| Tip { id: s(t, "id"), title: s(t, "title"), text: s(t, "text") }).collect(),
                })
            };
            load().map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| Error::InvalidData(e.clone()))
}

/// How much the newsroom holds: its sources, passages, facts and parties.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Kept {
    pub sources: i64,
    pub passages: i64,
    pub facts: i64,
    pub parties: i64,
}

impl Desk {
    fn ids(&self, setting: &str) -> Result<Vec<String>> {
        Ok(self.setting(setting)?.split(',').filter(|s| !s.is_empty()).map(String::from).collect())
    }

    /// The ids of what the editor has done, in the order done (setting `guide-done`).
    pub fn done(&self) -> Result<Vec<String>> {
        let g = guide()?;
        let mut done: Vec<String> = Vec::new();
        for id in self.ids("guide-done")? {
            if g.items.iter().any(|i| i.id == id) && !done.contains(&id) {
                done.push(id);
            }
        }
        Ok(done)
    }

    /// Records that a thing was done. True the first time, for an id the guide has.
    pub fn did(&self, id: &str) -> Result<bool> {
        if !guide()?.items.iter().any(|i| i.id == id) {
            return Ok(false);
        }
        let mut done = self.done()?;
        if done.iter().any(|d| d == id) {
            return Ok(false);
        }
        done.push(id.to_string());
        self.set("guide-done", &done.join(","))?;
        Ok(true)
    }

    /// Every group in order, with its items and whether each was done.
    pub fn proficiency(&self) -> Result<Vec<Progress>> {
        let g = guide()?;
        let done = self.done()?;
        Ok(g.groups
            .iter()
            .map(|group| Progress { group: group.clone(), items: g.items.iter().filter(|i| i.group == group.id).map(|i| (i.clone(), done.contains(&i.id))).collect() })
            .collect())
    }

    /// The next step to offer: the first item of the first group that is not done, or `None`
    /// when set up.
    pub fn next_step(&self) -> Result<Option<Item>> {
        let g = guide()?;
        let done = self.done()?;
        let Some(first) = g.groups.first() else { return Ok(None) };
        Ok(g.items.iter().find(|i| i.group == first.id && !done.contains(&i.id)).cloned())
    }

    /// Ticks what the newsroom has plainly done already, so an editor who was here before the
    /// guide does not start at nothing (guide.md 2.2). Returns how many were newly ticked.
    pub fn catch_up(&self) -> Result<usize> {
        let any = |sql: &str, values: &[&dyn rusqlite::ToSql]| -> Result<bool> { Ok(!self.read(sql, values, |_| Ok(1))?.is_empty()) };
        let urls = format!("%.{}/%", sample::SUFFIX);
        let mut found = Vec::new();
        let model = self.setting("model")?;
        if !model.is_empty() && std::path::Path::new(&model).is_file() {
            found.push("model");
        }
        if self.setting("sources-setup")? == "done" {
            found.push("beat");
        }
        if any("SELECT 1 FROM articles WHERE url NOT LIKE $p0 LIMIT 1", &[&urls])? {
            found.push("refresh");
        }
        if any("SELECT 1 FROM cases WHERE model<>$p0 LIMIT 1", &[&sample::MODEL])? {
            found.push("investigate");
        }
        if any("SELECT 1 FROM links WHERE status<>'new' LIMIT 1", &[])? {
            found.push("judge");
        }
        if any("SELECT 1 FROM learned_patterns LIMIT 1", &[])? {
            found.push("learn");
        }
        if self.follows_enforcement()? {
            found.push("enforcement");
        }
        if !self.own_topics()?.is_empty() {
            found.push("topic");
        }
        if any("SELECT 1 FROM packs LIMIT 1", &[])? {
            found.push("pack-import");
        }
        if !self.setting("last-backup")?.is_empty() {
            found.push("backup");
        }
        if any("SELECT 1 FROM cases WHERE status='Published' AND model<>$p0 LIMIT 1", &[&sample::MODEL])? {
            found.push("publish");
        }
        let mut ticked = 0;
        for id in found {
            if self.did(id)? {
                ticked += 1;
            }
        }
        Ok(ticked)
    }

    /// Whether tips are shown (setting `guide-tips`, `off` when not).
    pub fn tips(&self) -> Result<bool> {
        Ok(self.setting("guide-tips")? != "off")
    }

    pub fn set_tips(&self, on: bool) -> Result<()> {
        self.set("guide-tips", if on { "" } else { "off" })
    }

    /// The tip to show now, or `None`: when tips are off, when the guide has no such tip, or
    /// when it was shown before. Taking a tip records it as shown (setting `guide-seen`).
    pub fn take_tip(&self, id: &str) -> Result<Option<Tip>> {
        if !self.tips()? {
            return Ok(None);
        }
        let Some(tip) = guide()?.tips.iter().find(|t| t.id == id) else { return Ok(None) };
        let mut seen = self.ids("guide-seen")?;
        if seen.iter().any(|s| s == id) {
            return Ok(None);
        }
        seen.push(id.to_string());
        self.set("guide-seen", &seen.join(","))?;
        Ok(Some(tip.clone()))
    }

    /// The first start of a new newsroom. True once, when the desk was never welcomed and holds
    /// no case and no article: the app then opens the sample. Every call records the welcome
    /// (setting `welcomed`), so a newsroom that already has work is never given the sample.
    pub fn welcome(&self) -> Result<bool> {
        if !self.setting("welcomed")?.is_empty() {
            return Ok(false);
        }
        self.set("welcomed", "yes")?;
        Ok(self.cases()?.is_empty() && self.articles()?.is_empty())
    }

    /// How much the newsroom holds: its sources, passages, facts and parties.
    pub fn kept(&self) -> Result<Kept> {
        let count = |table: &str| -> Result<i64> { Ok(self.read(&format!("SELECT COUNT(*) FROM {table}"), &[], |r| r.get::<_, i64>(0))?.into_iter().next().unwrap_or(0)) };
        Ok(Kept { sources: count("articles")?, passages: count("passages")?, facts: count("facts")?, parties: count("actors")? })
    }

    /// Whether a case is the fictional sample: nothing done in it is learned or kept (guide.md 4).
    pub fn is_sample(&self, case_id: i64) -> Result<bool> {
        Ok(!self.read("SELECT 1 FROM cases WHERE id=$p0 AND model=$p1", &[&case_id, &sample::MODEL], |_| Ok(1))?.is_empty())
    }
}
