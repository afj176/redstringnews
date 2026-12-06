//! The pieces of a long job (`ui.md` 4.5.3; Pieces.cs): one source in a wire refresh, one source
//! in a history read. A piece can be stopped on its own while the rest of the job carries on, and
//! a failed piece can be put back in line.
//!
//! The app makes a [`Pieces`] for each work job and makes it *current* on the thread that runs the
//! job's blocking part (Windows uses `AsyncLocal`; here work runs synchronously on one thread, so
//! the current pieces are thread-local). Engine code that does a list of things one by one runs
//! them through [`each`] without passing anything through.

use crate::{Cancel, Error, Result};
use std::cell::RefCell;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};

/// Where one piece of a long job stands.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Waiting,
    Running,
    Done,
    Failed,
    Stopped,
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Step::Waiting => "Waiting",
            Step::Running => "Running",
            Step::Done => "Done",
            Step::Failed => "Failed",
            Step::Stopped => "Stopped",
        })
    }
}

struct Data {
    name: String,
    state: Step,
    note: String,
    stop: Option<Cancel>,
    stop_asked: bool,
    again: bool,
}

struct Gate {
    list: Vec<Data>,
    closed: bool,
}

type Handler = Arc<dyn Fn() + Send + Sync>;

struct Inner {
    gate: Mutex<Gate>,
    changed: Mutex<Vec<(u64, Handler)>>,
    next: Mutex<u64>,
}

/// The pieces a running job has reported. Cloning shares the same set.
#[derive(Clone)]
pub struct Pieces(Arc<Inner>);

/// One part of a long job (a handle into its [`Pieces`]).
#[derive(Clone)]
pub struct Piece {
    owner: Pieces,
    index: usize,
}

thread_local! {
    static CURRENT: RefCell<Option<Pieces>> = const { RefCell::new(None) };
}

impl Default for Pieces {
    fn default() -> Self {
        Pieces::new()
    }
}

impl Pieces {
    pub fn new() -> Pieces {
        Pieces(Arc::new(Inner { gate: Mutex::new(Gate { list: Vec::new(), closed: false }), changed: Mutex::new(Vec::new()), next: Mutex::new(0) }))
    }

    /// The pieces of the job running on this thread, if the app is watching.
    pub fn current() -> Option<Pieces> {
        CURRENT.with(|c| c.borrow().clone())
    }

    /// Makes `p` the current pieces of this thread (None clears it).
    pub fn set_current(p: Option<Pieces>) {
        CURRENT.with(|c| *c.borrow_mut() = p);
    }

    fn gate(&self) -> MutexGuard<'_, Gate> {
        self.0.gate.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Calls `f` (from any thread) whenever a piece is added or changes. Returns an id for
    /// [`Pieces::off_changed`].
    pub fn on_changed(&self, f: impl Fn() + Send + Sync + 'static) -> u64 {
        let mut n = self.0.next.lock().unwrap_or_else(|e| e.into_inner());
        *n += 1;
        self.0.changed.lock().unwrap_or_else(|e| e.into_inner()).push((*n, Arc::new(f)));
        *n
    }

    pub fn off_changed(&self, id: u64) {
        self.0.changed.lock().unwrap_or_else(|e| e.into_inner()).retain(|(i, _)| *i != id);
    }

    fn touch(&self) {
        let handlers: Vec<Handler> = self.0.changed.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(_, h)| h.clone()).collect();
        for h in handlers {
            h();
        }
    }

    /// The job has ended: nothing more can be retried.
    pub fn closed(&self) -> bool {
        self.gate().closed
    }

    pub fn all(&self) -> Vec<Piece> {
        let n = self.gate().list.len();
        (0..n).map(|index| Piece { owner: self.clone(), index }).collect()
    }

    /// True when both handles share one set.
    pub fn same(&self, other: &Pieces) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// Ends the job: anything still live becomes Stopped (`Stopped`) and nothing can be retried.
    pub fn close(&self) {
        {
            let mut g = self.gate();
            g.closed = true;
            for p in g.list.iter_mut() {
                if matches!(p.state, Step::Waiting | Step::Running) {
                    p.stop = None;
                    p.state = Step::Stopped;
                    p.note = "Stopped".into();
                }
            }
        }
        self.touch();
    }

    fn add(&self, name: String) -> Piece {
        let index = {
            let mut g = self.gate();
            g.list.push(Data { name, state: Step::Waiting, note: String::new(), stop: None, stop_asked: false, again: false });
            g.list.len() - 1
        };
        self.touch();
        Piece { owner: self.clone(), index }
    }
}

impl Piece {
    fn with<R>(&self, f: impl FnOnce(&mut Data, bool) -> R) -> R {
        let mut g = self.owner.gate();
        let closed = g.closed;
        f(&mut g.list[self.index], closed)
    }

    pub fn name(&self) -> String {
        self.with(|d, _| d.name.clone())
    }

    pub fn state(&self) -> Step {
        self.with(|d, _| d.state)
    }

    pub fn note(&self) -> String {
        self.with(|d, _| d.note.clone())
    }

    /// Waiting or running, and so can still be stopped.
    pub fn live(&self) -> bool {
        matches!(self.state(), Step::Waiting | Step::Running)
    }

    /// A failed piece of a job that is still going can be tried again.
    pub fn can_retry(&self) -> bool {
        self.with(|d, closed| d.state == Step::Failed && !closed)
    }

    /// Waiting: Stopped at once (`Skipped`). Running: cancels its token.
    pub fn stop(&self) {
        let changed = self.with(|d, _| {
            if !matches!(d.state, Step::Waiting | Step::Running) {
                return false;
            }
            d.stop_asked = true;
            if d.state == Step::Waiting {
                d.state = Step::Stopped;
                d.note = "Skipped".into();
            } else if let Some(c) = &d.stop {
                c.cancel();
            }
            true
        });
        if changed {
            self.owner.touch();
        }
    }

    /// Puts a failed piece back in line (while the job has not ended).
    pub fn retry(&self) {
        let changed = self.with(|d, closed| {
            if d.state != Step::Failed || closed {
                return false;
            }
            d.again = true;
            d.stop_asked = false;
            d.state = Step::Waiting;
            d.note = String::new();
            true
        });
        if changed {
            self.owner.touch();
        }
    }

    fn stop_asked(&self) -> bool {
        self.with(|d, _| d.stop_asked)
    }

    fn begin(&self, stop: &Cancel) -> bool {
        let ok = self.with(|d, _| {
            if d.state != Step::Waiting {
                return false;
            }
            d.again = false;
            d.stop = Some(stop.clone());
            d.state = Step::Running;
            d.note = String::new();
            true
        });
        if ok {
            self.owner.touch();
        }
        ok
    }

    fn end(&self, state: Step, note: String) {
        self.with(|d, _| {
            d.stop = None;
            d.state = state;
            d.note = note;
        });
        self.owner.touch();
    }

    fn take_retry(&self) -> bool {
        self.with(|d, _| {
            if !d.again {
                return false;
            }
            d.again = false;
            d.state == Step::Waiting
        })
    }
}

/// Every error fails only its piece (`when = any`).
pub fn any(_: &Error) -> bool {
    true
}

/// `Pieces.Each(items, name, ct, body, failed, when)` (`ui.md` 4.5.3): runs `body` for each item
/// as its own piece, in order. A piece that is stopped is skipped and the rest carry on. An error
/// that `when` accepts fails only that piece: `failed` records it and gives the note shown. Failed
/// pieces put back in line run again at the end. Stopping the whole job (`cancel`) returns the
/// error as usual, as does an error `when` refuses.
pub fn each<T>(
    items: &[T],
    name: impl Fn(&T) -> String,
    cancel: &Cancel,
    mut body: impl FnMut(&T, &Cancel) -> Result<String>,
    mut failed: impl FnMut(&T, &Error) -> String,
    when: impl Fn(&Error) -> bool,
) -> Result<()> {
    let owner = Pieces::current().unwrap_or_default();
    let pieces: Vec<Piece> = items.iter().map(|i| owner.add(name(i))).collect();
    let mut line: std::collections::VecDeque<usize> = (0..items.len()).collect();
    while !line.is_empty() {
        while let Some(i) = line.pop_front() {
            cancel.check()?;
            let piece = &pieces[i];
            let stop = cancel.linked();
            if !piece.begin(&stop) {
                continue;
            }
            match body(&items[i], &stop) {
                Ok(note) => piece.end(Step::Done, note),
                Err(e) => {
                    let whole = cancel.is_cancelled();
                    if !whole && piece.stop_asked() {
                        piece.end(Step::Stopped, "Stopped".into());
                    } else if !whole && when(&e) {
                        let note = failed(&items[i], &e);
                        piece.end(Step::Failed, note);
                    } else {
                        if whole {
                            piece.end(Step::Stopped, "Stopped".into());
                        } else {
                            piece.end(Step::Failed, e.to_string());
                        }
                        return Err(e);
                    }
                }
            }
        }
        for (i, p) in pieces.iter().enumerate() {
            if p.take_retry() {
                line.push_back(i);
            }
        }
    }
    Ok(())
}
