//! Checks 3h (checks.md 63.1-63.2): the pieces of a long job stop, fail and retry on their own
//! (ui.md 4.5.3). Offline; no files are written.

use super::{Run, pass};
use newsroom::pieces::{self, Pieces};
use newsroom::{Cancel, Error};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// `{Name}:{State}:{Note}` for each piece, joined by ` | `.
fn show(p: &Pieces) -> String {
    p.all().iter().map(|x| format!("{}:{}:{}", x.name(), x.state(), x.note())).collect::<Vec<_>>().join(" | ")
}

pub fn piece_checks() -> Run<()> {
    // 63.1
    let job = Pieces::new();
    Pieces::set_current(Some(job.clone()));
    let changes = Arc::new(AtomicUsize::new(0));
    let c = changes.clone();
    job.on_changed(move || {
        c.fetch_add(1, Ordering::SeqCst);
    });
    let mut failed_once = false;
    let items = ["a", "b", "c", "d"].map(String::from);
    let first = pieces::each(
        &items,
        |s| s.clone(),
        &Cancel::none(),
        |s, token| {
            std::thread::yield_now();
            match s.as_str() {
                "a" => {
                    job.all()[1].stop();
                    Ok("1 new".into())
                }
                "c" if !failed_once => {
                    failed_once = true;
                    Err(Error::Io(std::io::Error::other("timed out")))
                }
                "c" => Ok("3 new".into()),
                _ => {
                    job.all()[2].retry();
                    job.all()[3].stop();
                    token.check()?;
                    Ok("never".into())
                }
            }
        },
        |_, e| e.to_string(),
        pieces::any,
    );
    job.close();
    let late = job.all()[1].can_retry();
    pass(
        "A stopped piece is skipped and the rest carry on",
        first.is_ok() && show(&job) == "a:Done:1 new | b:Stopped:Skipped | c:Done:3 new | d:Stopped:Stopped" && changes.load(Ordering::SeqCst) > 0 && !late,
    )?;

    // 63.2
    let whole = Pieces::new();
    Pieces::set_current(Some(whole.clone()));
    let stop = Cancel::new();
    let items = ["x", "y"].map(String::from);
    let thrown = matches!(
        pieces::each(
            &items,
            |s| s.clone(),
            &stop,
            |_, token| {
                std::thread::yield_now();
                stop.cancel();
                token.check()?;
                Ok(String::new())
            },
            |_, e| e.to_string(),
            pieces::any,
        ),
        Err(Error::Cancelled)
    );
    whole.close();
    let odd = Pieces::new();
    Pieces::set_current(Some(odd.clone()));
    let items = ["z".to_string()];
    let rethrown = matches!(
        pieces::each(&items, |s| s.clone(), &Cancel::none(), |_, _| Err(Error::InvalidData("bad".into())), |_, e| e.to_string(), |e| matches!(e, Error::Io(_))),
        Err(Error::InvalidData(ref m)) if m == "bad"
    );
    Pieces::set_current(None);
    pass(
        "Stopping the whole job stops every piece",
        thrown && show(&whole) == "x:Stopped:Stopped | y:Stopped:Stopped" && rethrown && show(&odd) == "z:Failed:bad",
    )?;
    Ok(())
}
