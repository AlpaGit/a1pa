//! The approvals a CLI waits on while its call goes on reading it: each one the user's to answer,
//! however long they take, several at once, and any one withdrawn at once.

use std::collections::HashMap;

use alpaa_core::{BoxFuture, Decision};
use futures::future::{AbortHandle, Abortable};
use futures::stream::{FuturesUnordered, StreamExt};

/// A request's id, what answering it needs, and the user's answer.
type Answered<T> = (String, T, Decision);

pub(crate) struct Asking<T> {
    answers: FuturesUnordered<Abortable<BoxFuture<'static, Answered<T>>>>,
    /// The requests still waiting, by id.
    open: HashMap<String, AbortHandle>,
}

impl<T: Send + 'static> Asking<T> {
    pub(crate) fn new() -> Asking<T> {
        Asking {
            answers: FuturesUnordered::new(),
            open: HashMap::new(),
        }
    }

    /// Whether request `id` waits already: a CLI may deliver one twice, and it is asked once.
    pub(crate) fn is_open(&self, id: &str) -> bool {
        self.open.contains_key(id)
    }

    /// Waits on `answer` for request `id`; `tag` is what answering it needs. A request already
    /// waiting keeps its first wait.
    pub(crate) fn push(&mut self, id: String, tag: T, answer: BoxFuture<'static, Decision>) {
        if self.is_open(&id) {
            return;
        }
        let (handle, registration) = AbortHandle::new_pair();
        let key = id.clone();
        let waited: BoxFuture<'static, Answered<T>> =
            Box::pin(async move { (key, tag, answer.await) });
        self.answers.push(Abortable::new(waited, registration));
        self.open.insert(id, handle);
    }

    /// The CLI took request `id` back: its wait is dropped, so what shows it goes away.
    pub(crate) fn withdraw(&mut self, id: &str) {
        if let Some(handle) = self.open.remove(id) {
            handle.abort();
        }
    }

    /// Whether the user has requests to answer: the CLI waits on them, it is not stuck.
    pub(crate) fn waiting(&self) -> bool {
        !self.open.is_empty()
    }

    /// Whether `next` has anything to wait on (withdrawn waits end there too).
    pub(crate) fn busy(&self) -> bool {
        !self.answers.is_empty()
    }

    /// The next answer, past the waits withdrawn meanwhile (each dropped as it ends); None:
    /// nothing waits any more.
    pub(crate) async fn next(&mut self) -> Option<Answered<T>> {
        while let Some(ended) = self.answers.next().await {
            if let Ok((id, tag, decision)) = ended {
                self.open.remove(&id);
                return Some((id, tag, decision));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use tokio::sync::oneshot;

    /// Set when the wait it guards is dropped.
    struct Dropped(Arc<AtomicBool>);

    impl Drop for Dropped {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    /// Two requests wait; one is withdrawn, then the other answered later, while a call waits
    /// on `next` beside its other work, as the calls do: the answer still comes.
    #[tokio::test(start_paused = true)]
    async fn a_withdrawn_request_never_holds_the_answer_to_another() {
        let mut asking: Asking<u32> = Asking::new();
        let (tx_a, rx_a) = oneshot::channel();
        let (_tx_b, rx_b) = oneshot::channel::<Decision>();
        let gone = Arc::new(AtomicBool::new(false));
        let guard = Dropped(gone.clone());
        asking.push(
            "a".into(),
            1,
            Box::pin(async move { rx_a.await.unwrap_or(Decision::Deny) }),
        );
        asking.push(
            "b".into(),
            2,
            Box::pin(async move {
                let _guard = guard;
                rx_b.await.unwrap_or(Decision::Deny)
            }),
        );
        assert!(asking.waiting());
        asking.withdraw("b");
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            let _ = tx_a.send(Decision::AllowTurn);
        });
        let busy = asking.busy();
        let got = tokio::select! {
            Some(answer) = asking.next(), if busy => Some(answer),
            _ = tokio::time::sleep(std::time::Duration::from_secs(60)) => None,
        };
        assert_eq!(got, Some(("a".to_string(), 1, Decision::AllowTurn)));
        assert!(
            gone.load(Ordering::SeqCst),
            "the withdrawn wait was dropped"
        );
        assert!(!asking.waiting());
        assert!(!asking.busy());
    }

    #[tokio::test]
    async fn a_request_delivered_twice_is_asked_once() {
        let mut asking: Asking<u32> = Asking::new();
        let first = Arc::new(AtomicBool::new(false));
        let guard = Dropped(first.clone());
        asking.push(
            "a".into(),
            1,
            Box::pin(async move {
                let _guard = guard;
                std::future::pending().await
            }),
        );
        assert!(asking.is_open("a"));
        asking.push("a".into(), 2, Box::pin(async { Decision::Allow }));
        assert!(!first.load(Ordering::SeqCst), "the first wait stays");
        asking.withdraw("a");
        assert_eq!(asking.next().await, None);
        assert!(first.load(Ordering::SeqCst));
    }
}
