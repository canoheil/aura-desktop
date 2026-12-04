//! One cancellable background job of a kind at a time (a model download, a personality test): starting a
//! new one cancels the running one, and a finished job only clears the slot if it is still the current one.

use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex,
};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub struct TaskSlot {
    current: Mutex<Option<(u64, CancellationToken)>>,
    seq: AtomicU64,
}

impl TaskSlot {
    /// Registers a new job (cancelling the running one) and returns its id and token.
    pub fn begin(&self) -> (u64, CancellationToken) {
        let id = self.seq.fetch_add(1, Ordering::Relaxed);
        let token = CancellationToken::new();
        if let Ok(mut cur) = self.current.lock() {
            if let Some((_, old)) = cur.replace((id, token.clone())) {
                old.cancel();
            }
        }
        (id, token)
    }

    pub fn cancel(&self) {
        if let Ok(mut cur) = self.current.lock() {
            if let Some((_, t)) = cur.take() {
                t.cancel();
            }
        }
    }

    pub fn finish(&self, id: u64) {
        if let Ok(mut cur) = self.current.lock() {
            if cur.as_ref().is_some_and(|(cur_id, _)| *cur_id == id) {
                *cur = None;
            }
        }
    }

    #[cfg(test)]
    pub fn is_running(&self) -> bool {
        self.current.lock().map(|c| c.is_some()).unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_job_cancels_the_old_one() {
        let slot = TaskSlot::default();
        let (a, ta) = slot.begin();
        assert!(slot.is_running());
        let (b, tb) = slot.begin();
        assert_ne!(a, b);
        assert!(ta.is_cancelled());
        assert!(!tb.is_cancelled());
        // The old job finishing late must not clear the new one.
        slot.finish(a);
        assert!(slot.is_running());
        slot.finish(b);
        assert!(!slot.is_running());
    }

    #[test]
    fn cancel_stops_the_running_job() {
        let slot = TaskSlot::default();
        let (_, t) = slot.begin();
        slot.cancel();
        assert!(t.is_cancelled());
        assert!(!slot.is_running());
        slot.cancel(); // nothing running: no-op
    }
}
