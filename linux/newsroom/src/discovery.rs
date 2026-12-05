//! Discovery: the daily automatic assignment (Discovery.cs, `shared/spec/research.md`
//! section 8). After an automatic wire refresh, the strongest new leads are graded by the model
//! and the first that scores 7 or more becomes an investigation; one a day.

use crate::desk::Desk;
use crate::investigator::{fill, Investigator};
use crate::llm::{self, Chat};
use crate::research::s;
use crate::{wire, Cancel, Error, Result};
use std::path::Path;

/// Grades the day's leads and investigates the first good one.
pub fn sweep(desk: &Desk, models: &mut dyn Chat, progress: &dyn Fn(&str), cancel: &Cancel) -> Result<()> {
    let model = desk.setting("model")?;
    if !Path::new(&model).is_file() {
        progress("Wire updated. Select a model to enable automatic investigations.");
        return Ok(());
    }
    let day = chrono::Local::now().format("%Y-%m-%d").to_string();
    if desk.setting("commission-day")? == day {
        progress("Wire updated. Today’s automatic assignment has already run.");
        return Ok(());
    }
    let system = crate::shared::prompt("discovery-grade-system.txt")?;
    let schema = llm::schema("discovery-grade-schema.json")?;
    let file = Path::new(&model).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    for lead in wire::leads(&desk.shareable()?).into_iter().take(3) {
        let mut ids: Vec<i64> = lead.sources.iter().map(|a| a.id).collect();
        ids.sort();
        let key = format!("lead-{}", crate::sha256_hex(ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",").as_bytes()).to_uppercase());
        if !desk.setting(&key)?.is_empty() {
            continue;
        }
        models.ready(&model, progress, cancel)?;
        progress(&format!("Grading lead · {}", lead.anchor));
        let headlines = lead.sources.iter().take(7).map(|a| format!("{} — {}", a.domain(), a.title)).collect::<Vec<_>>().join("\n");
        let response = models.chat(&system, &fill("discovery-grade.txt", &[("headlines", &headlines)])?, cancel, Some(&schema), llm::DEFAULT_MAX_TOKENS)?;
        let grade = crate::research::parse_json(&response)?;
        let run = desk.begin(&format!("Lead assessment · {}", lead.anchor), &file)?;
        desk.log(run, &format!("{}/10 · {}", s(&grade["score"]), s(&grade["reason"])))?;
        desk.finish(run, "Graded")?;
        let score = grade["score"].as_i64().ok_or_else(|| Error::InvalidOperation("The grade has no whole-number score.".into()))?;
        if score < 7 {
            desk.set(&key, &response)?;
            continue;
        }
        Investigator::new(desk, models).investigate(&lead.anchor, &model, progress, cancel)?;
        desk.set(&key, &response)?;
        desk.set("commission-day", &day)?;
        progress("Automatic investigation ready for review.");
        return Ok(());
    }
    progress("Wire updated. No new lead met the assignment threshold.");
    Ok(())
}
