//! Checks 3j (checks.md 65.1-65.2): know your desk, and the sample that keeps nothing
//! (guide.md). Offline, on a desk of its own.

use super::{Run, pass};
use newsroom::desk::Desk;
use newsroom::guide::{self, Kept};
use newsroom::sample;

pub fn guide_checks() -> Run<()> {
    let root = std::env::temp_dir().join(format!("rsn-guide-{}", newsroom::guid_n()));
    let outcome = (|| -> Run<()> {
        let desk = Desk::open(&root)?;
        // 65.1
        let welcomed = desk.welcome()?;
        let again = desk.welcome()?;
        let go = ["models", "beat", "wire", "sources", "memory", "collections", "safekeeping", "packs", "cases"];
        let g = guide::guide()?;
        let mut ids: Vec<&str> = g.items.iter().map(|i| i.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        let sound = g.groups.len() == 5
            && g.items.len() == 21
            && g.tips.len() == 5
            && ids.len() == 21
            && g.items.iter().all(|i| g.groups.iter().any(|x| x.id == i.group) && go.contains(&i.go.as_str()) && !i.title.is_empty() && !i.how.is_empty());
        let first = desk.next_step()?.map(|i| i.id);
        let nothing = desk.catch_up()?;
        desk.add_own_topic("Port dredging")?;
        let caught = desk.catch_up()?;
        let once = desk.did("model")?;
        let twice = desk.did("model")?;
        let unknown = desk.did("nothing")?;
        let second = desk.next_step()?.map(|i| i.id);
        desk.did("refresh")?;
        let part = desk.proficiency()?.into_iter().next();
        let partly = part.is_some_and(|p| p.count() == 2 && !p.complete() && p.items.len() == 4);
        desk.did("investigate")?;
        desk.did("beat")?;
        let tip = desk.take_tip("board")?;
        let tip_again = desk.take_tip("board")?;
        desk.set_tips(false)?;
        let off = desk.take_tip("packs")?;
        desk.set_tips(true)?;
        let on = desk.take_tip("packs")?;
        let all = desk.proficiency()?;
        pass(
            "A new newsroom is welcomed once, and what it has done is ticked",
            welcomed
                && !again
                && sound
                && first.as_deref() == Some("model")
                && nothing == 0
                && caught == 1
                && once
                && !twice
                && !unknown
                && second.as_deref() == Some("beat")
                && partly
                && desk.done()?.join(",") == "topic,model,refresh,investigate,beat"
                && all.len() == 5
                && all[0].complete()
                && !all[1].complete()
                && desk.next_step()?.is_none()
                && tip.is_some_and(|t| t.title == "The board can fill the screen")
                && tip_again.is_none()
                && off.is_none()
                && on.is_some_and(|t| t.id == "packs")
                && desk.take_tip("nope")?.is_none(),
        )?;

        // 65.2
        let case = sample::load(&desk)?;
        let links = desk.all_links(case)?;
        for l in &links {
            desk.judge_link(l.id, "accepted", "")?;
        }
        let named = match links.first() {
            Some(l) => desk.name_pattern(l.id, "Water shape")?,
            None => "no link".into(),
        };
        let (cases, headlines) = desk.topic_material()?;
        let held = desk.kept()?;
        let later = desk.welcome()?;
        sample::remove(&desk)?;
        pass(
            "Nothing done in the sample is learned or kept",
            !desk.is_sample(case)?
                && links.len() == 13
                && named.is_empty()
                && desk.learned_patterns()?.is_empty()
                && desk.named_patterns()?.is_empty()
                && cases.is_empty()
                && headlines.is_empty()
                && desk.suggested_topics()?.is_empty()
                && held.sources == 4
                && held.facts == 8
                && held.passages > 0
                && held.parties > 0
                && !later
                && desk.kept()? == Kept::default()
                && desk.cases()?.is_empty(),
        )
    })();
    let _ = std::fs::remove_dir_all(&root);
    outcome
}
