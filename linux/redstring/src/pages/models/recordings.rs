//! The Recordings setting beside the inference settings (ui.md 11.3.2), and the speech model
//! each Recommended pick works with (ui.md 11.8). The speech model runs on audio.cpp
//! (models.md 1.11).

use super::*;

/// UseForRecordings(path).
pub(super) fn use_for_recordings(path: &str) {
    if shell::busy() {
        shell::busy_toast();
        return;
    }
    core::hearing_stop();
    core::set_setting("speech", path);
    redraw();
    shell::notify("Recordings set", &core::speech_name(path), Severity::Success, None);
}

/// A short name for chips: the first word of the speech model's name.
pub(super) fn short_speech(path: &str) -> String {
    core::speech_name(path).split([' ', '-']).next().unwrap_or("").to_string()
}

/// The runtime line's speech part: which audio.cpp build runs recordings.
pub(super) fn recordings_runtime() -> String {
    if core::speech_route().0 != "audio.cpp" {
        return String::new();
    }
    let Some((version, label, bytes, installed)) = core::speech_build() else { return String::new() };
    let mut s = format!(" · recordings on audio.cpp {version} with {label}");
    if !installed {
        s.push_str(&format!(" · {} MB download on first recording", fmt::n0(bytes / 1_000_000)));
    }
    s
}

/// Where a found speech model is: `{origin} · {Bytes}`.
fn where_(path: &str) -> String {
    match in_library(path) {
        Some(m) => format!("{} · {}", origin_name(&m.origin), fmt::bytes(m.bytes)),
        None => String::new(),
    }
}

/// The origin as people read it: Red String's own downloads say so.
pub(super) fn origin_name(origin: &str) -> String {
    if origin == "Downloaded" { "Red String".into() } else { origin.to_string() }
}

/// The fourth inference setting: which speech model writes out recordings.
pub(super) fn recordings_setting() -> gtk::Widget {
    let setting = core::setting("speech");
    let found = core::speech_models();
    let runs = core::speech_runs();
    let mut options: Vec<(String, String)> = Vec::new();
    if runs {
        options.push((String::new(), match found.first() {
            Some(f) => format!("Automatic · {}", core::speech_name(f)),
            None => "Automatic · none found".into(),
        }));
        for path in &found {
            options.push((path.clone(), format!("{} · {}", core::speech_name(path), where_(path))));
        }
        for pick in core::speech_picks() {
            if !found.iter().any(|f| core::speech_pick_for(f) == Some(pick)) {
                options.push((format!("download:{}", pick.file), format!("Download {} · {} · {}", pick.name, pick.languages, fmt::bytes(pick.bytes))));
            }
        }
    } else {
        options.push((String::new(), "Automatic".into()));
    }
    options.push(("model".into(), "With the model itself".into()));
    options.push(("off".into(), "Off".into()));
    if !setting.is_empty() && !options.iter().any(|o| o.0 == setting) {
        options.push((setting.clone(), fmt::file_name(&setting)));
    }
    if runs {
        options.push(("browse".into(), "Choose a speech model file…".into()));
    }
    let items: Vec<String> = options.iter().map(|o| o.1.clone()).collect();
    let selected = options.iter().position(|o| o.0 == setting).unwrap_or(0);
    let keys: Vec<String> = options.iter().map(|o| o.0.clone()).collect();
    let current = setting.clone();
    let bx = combo(&items, selected, 220, "Recordings", move |i| {
        let Some(key) = keys.get(i).cloned() else { return };
        if key == current {
            return;
        }
        if let Some(file) = key.strip_prefix("download:") {
            if let Some(pick) = core::speech_picks().iter().find(|p| p.file == file) {
                let (repo, weight) = core::speech_weight(pick);
                fetch(&repo, &weight, None, true);
            }
            redraw();
            return;
        }
        if key == "browse" {
            open_files(&["gguf"], false, |paths| {
                let Some(p) = paths.first() else {
                    redraw();
                    return;
                };
                let path = p.to_string_lossy().to_string();
                if !core::gguf_read(&path).is_some_and(|i| i.is_speech) {
                    shell::fail("That file is not a speech model audio.cpp can run.");
                    redraw();
                    return;
                }
                let mut list = core::lines("imports");
                list.push(path.clone());
                core::set_lines("imports", &list);
                places::scan_library(false);
                choose(&path);
            });
            return;
        }
        choose(&key);
    });
    bx.set_tooltip_text(Some("The speech model writes out recordings you bring in, with times marked. It runs beside the investigation model on audio.cpp."));
    let bw = pane::clamp_min(&bx, 220, 340);
    let (route, path) = core::speech_route();
    let note = match route.as_str() {
        "audio.cpp" => text(&format!("Written out by {} on audio.cpp", core::speech_name(&path)), 12.5, "muted"),
        "model" => text("The investigation model hears recordings itself", 12.5, "muted"),
        _ if !runs => text("audio.cpp has no build for this computer; the model's audio projector is the way", 12.5, "muted"),
        _ => text("Recordings are not written out", 12.5, "amber"),
    };
    let nw = pane::clamp(&note, 340, false);
    column(6, &[with_header("Recordings", &bw).upcast(), nw.upcast()]).upcast()
}

fn choose(key: &str) {
    if shell::busy() {
        shell::busy_toast();
        redraw();
        return;
    }
    core::hearing_stop();
    core::set_setting("speech", key);
    shell::report("Saved.");
    redraw();
}

/// The speech pair line of a Recommended tier card.
pub(super) fn pair_line(mark: &str, tone: &str, name: &str, detail: &str) -> gtk::Widget {
    let l = text("", 12.5, "soft");
    l.set_markup(&format!(
        "Hears recordings with <span foreground=\"{}\" weight=\"600\">{}</span> · {}",
        hex("ink"),
        glib::markup_escape_text(name),
        glib::markup_escape_text(detail)
    ));
    let r = row(8, &[text(mark, 13.0, tone).nowrap().upcast(), l.upcast()]);
    let b = vbox(0);
    b.append(&r);
    add_dyn(&b, &format!("& {{ border-top: 1px solid {}; padding-top: 9px; }}", css("edge")));
    b.upcast()
}

/// The chat model first, then its speech model, which waits in the queue until then.
pub(super) fn fetch_both(repo: &str, weight: &Weight, pick: &'static core::SpeechPick, use_now: bool) {
    let (srepo, sweight) = core::speech_weight(pick);
    let waiting = new_transfer(&srepo, vec![sweight.clone()], false);
    *waiting.note.borrow_mut() = "Next, after the investigation model".into();
    waiting.waits.set(true);
    TRANSFERS.with(|t| t.borrow_mut().push(waiting.clone()));
    shell::live();
    crate::activity::changed();
    let Some(first) = fetch(repo, weight, None, use_now) else {
        TRANSFERS.with(|t| t.borrow_mut().retain(|x| x.id != waiting.id));
        shell::live();
        crate::activity::changed();
        return;
    };
    let wid = waiting.id;
    *first.then.borrow_mut() = Some(Box::new(move |ok: bool| {
        TRANSFERS.with(|t| t.borrow_mut().retain(|x| x.id != wid));
        shell::live();
        crate::activity::changed();
        // Dropped from the line (its stop, or Cancel all): it never starts.
        if ok && !waiting.cancel.borrow().is_cancelled() {
            fetch(&srepo, &sweight, None, core::setting("speech").is_empty());
        }
    }));
}
