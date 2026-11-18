//! Correlates a summary with its connector while polling, without changing any provider prompt.

use std::future::Future;

tokio::task_local! { static SUMMARY: u64; }

pub async fn summary<F: Future>(id: u64, call: F) -> F::Output {
    SUMMARY.scope(id, call).await
}

pub(crate) fn summary_id() -> Option<u64> {
    SUMMARY.try_with(|id| *id).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn concurrent_summary_ids_stay_with_their_calls() {
        let call = |id| {
            summary(id, async {
                tokio::task::yield_now().await;
                summary_id()
            })
        };
        assert_eq!(tokio::join!(call(11), call(22)), (Some(11), Some(22)));
        assert_eq!(summary_id(), None);
    }
}
