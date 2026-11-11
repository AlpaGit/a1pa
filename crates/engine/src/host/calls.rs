//! What clients asked, call by call. A call can reach the engine twice: its answer was lost with
//! a client dropped for falling behind, a terminal hands on its outbox while its own link sent the
//! same calls (`outbox`). It runs once; the second gets the first's answer. A message is never
//! logged twice, a queued message never taken back twice.
//!
//! In RAM only: keeping a mark on disk for every call would cost bytes forever (docs/STORAGE.md).
//! A call asked again of another engine (its host went between running it and answering) says
//! so, with when it was first sent (`wire::Call::again`). A message a client sends is found by
//! its call's name in its conversation (its queue, its way to the journal, the calls whose
//! messages were logged) and runs once all the same, said again or not (`chat::again`); one that
//! names a queued message by its id does nothing there (ids are each process's own). Said again:
//! an edit gives the branch made at that place since it was first sent, an account of the same
//! kind and name is not added twice, a question aside the side chat answered since is not asked
//! twice, and a login opens nothing (`commands::At`). The phone says it as the window and the
//! terminal do (`web/state.js`). A call the phone kept across a reload of its page does not say
//! it (none of those four is kept there), nor does an outbox taken in: a question aside or an
//! account a closed terminal left in its outbox may then take effect twice (nothing lost).

use std::collections::{HashMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};

use parking_lot::{Condvar, Mutex};
use serde_json::Value;

/// Answers kept: far more than the calls a client may ask again (those sent and not answered).
const KEPT: usize = 1024;

/// A call's name: the front end that asked it (`drafts::Writer`), and its number there.
pub(crate) type CallId = (u64, u64);

/// A call's answer; Err: it broke (a bug), and answers nothing.
pub(crate) type Answered = Result<Value, ()>;

#[derive(Default)]
pub(crate) struct Calls {
    st: Mutex<Kept>,
    done: Condvar,
}

#[derive(Default)]
struct Kept {
    /// None: running now.
    answers: HashMap<CallId, Option<Answered>>,
    order: VecDeque<CallId>,
}

impl Calls {
    /// Runs call `id` with `run`, unless it ran already (its answer then) or runs now (waits for
    /// it). A panic in `run` is caught: the call answers Err, the engine goes on.
    pub(crate) fn once(&self, id: CallId, run: impl FnOnce() -> Value) -> Answered {
        {
            let mut st = self.st.lock();
            loop {
                match st.answers.get(&id) {
                    Some(Some(answer)) => return answer.clone(),
                    Some(None) => self.done.wait(&mut st),
                    None => break,
                }
            }
            st.answers.insert(id, None);
        }
        let answer = caught(run);
        let mut st = self.st.lock();
        st.answers.insert(id, Some(answer.clone()));
        st.order.push_back(id);
        while st.order.len() > KEPT {
            if let Some(old) = st.order.pop_front() {
                st.answers.remove(&old);
            }
        }
        drop(st);
        self.done.notify_all();
        answer
    }
}

/// `run`'s answer, or Err if it panicked (logged).
pub(crate) fn caught(run: impl FnOnce() -> Value) -> Answered {
    catch_unwind(AssertUnwindSafe(run)).map_err(|e| {
        let why = e
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| e.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        tracing::error!("host: a command broke: {why}");
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn a_call_asked_twice_runs_once_and_a_panic_answers_err() {
        let calls = Arc::new(Calls::default());
        let runs = Arc::new(AtomicUsize::new(0));
        let ask = |calls: &Calls, runs: &AtomicUsize| {
            calls.once((7, 1), || {
                runs.fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(std::time::Duration::from_millis(50));
                Value::from("logged")
            })
        };
        let (c, r) = (calls.clone(), runs.clone());
        let other = std::thread::spawn(move || ask(&c, &r));
        let first = ask(&calls, &runs);
        assert_eq!(other.join().unwrap(), first);
        assert_eq!(first, Ok(Value::from("logged")));
        assert_eq!(runs.load(Ordering::SeqCst), 1, "never run twice");
        assert_eq!(calls.once((7, 2), || panic!("a bug")), Err(()));
        assert_eq!(calls.once((7, 2), || Value::Null), Err(()), "answered once");
        assert_eq!(calls.once((8, 1), || Value::Null), Ok(Value::Null));
    }
}
