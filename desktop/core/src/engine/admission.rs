//! One decoder, at most fifteen waiters. Cancellation drops the ticket.
use crate::*;
use tokio::sync::Notify;
#[derive(Default)]
pub struct Gate {
    queue: Mutex<Queue>,
    changed: Notify,
}
#[derive(Default)]
struct Queue {
    normal: VecDeque<u64>,
    tools: VecDeque<u64>,
    next: u64,
    streak: u8,
    last_active: Option<Instant>,
    active: bool,
    closed: bool,
    peak: usize,
    rejected: u64,
}
impl Queue {
    fn count(&self) -> usize {
        self.normal.len() + self.tools.len() + usize::from(self.active)
    }
    fn next(&self) -> Option<u64> {
        if !self.tools.is_empty() && (self.normal.is_empty() || self.streak < 2) {
            self.tools.front().copied()
        } else {
            self.normal.front().copied()
        }
    }
}
pub struct Ticket {
    gate: Arc<Gate>,
    id: u64,
    active: bool,
}
impl Gate {
    pub fn stats(&self) -> Value {
        let q = self.queue.lock().unwrap();
        json!({"active_requests":usize::from(q.active),"queued_requests":q.normal.len()+q.tools.len(),
            "admission_peak":q.peak,"admission_rejected":q.rejected,"admission_capacity":16})
    }
    // Caller holds the worker lock. A later arrival must wait for any release
    // to finish and then acquire a newly verified endpoint.
    pub(super) fn idle(&self, interval: Duration) -> bool {
        let mut q = self.queue.lock().unwrap();
        !q.closed
            && q.count() == 0
            && q.last_active.get_or_insert_with(Instant::now).elapsed() >= interval
    }
    pub fn pause(&self) -> bool {
        let mut q = self.queue.lock().unwrap();
        if q.closed || q.count() != 0 {
            return false;
        }
        q.closed = true;
        true
    }
    // The owner serializes lifecycle changes. Already admitted tickets may
    // finish, including queued ones. The caller resumes on timeout or cancel.
    pub(super) async fn drain(&self) {
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            {
                let mut q = self.queue.lock().unwrap();
                q.closed = true;
                if q.count() == 0 {
                    return;
                }
            }
            changed.await;
        }
    }
    pub fn resume(&self) {
        let mut q = self.queue.lock().unwrap();
        q.last_active = Some(Instant::now());
        q.closed = false;
    }
    pub fn register(self: &Arc<Self>, tool: bool) -> Result<Ticket, Fault> {
        let mut q = self.queue.lock().unwrap();
        if q.closed || q.count() >= 16 {
            q.rejected += 1;
            return Err(Fault(
                StatusCode::SERVICE_UNAVAILABLE,
                "Server busy or restarting",
            ));
        }
        let id = q.next;
        q.next += 1;
        if tool {
            q.tools.push_back(id)
        } else {
            q.normal.push_back(id)
        }
        q.peak = q.peak.max(q.count());
        Ok(Ticket {
            gate: self.clone(),
            id,
            active: false,
        })
    }
}
impl Ticket {
    pub async fn enter(mut self) -> Self {
        loop {
            let change = self.gate.changed.notified();
            tokio::pin!(change);
            change.as_mut().enable();
            {
                let mut q = self.gate.queue.lock().unwrap();
                if !q.active && q.next() == Some(self.id) {
                    if q.tools.front() == Some(&self.id) {
                        q.tools.pop_front();
                        q.streak = q.streak.saturating_add(1);
                    } else {
                        q.normal.pop_front();
                        q.streak = 0;
                    }
                    q.active = true;
                    self.active = true;
                    break;
                }
            }
            change.await;
        }
        self
    }
}
impl Drop for Ticket {
    fn drop(&mut self) {
        let mut q = self.gate.queue.lock().unwrap();
        if self.active {
            q.active = false;
            q.last_active = Some(Instant::now());
        } else {
            q.normal.retain(|id| *id != self.id);
            q.tools.retain(|id| *id != self.id);
        }
        drop(q);
        self.gate.changed.notify_waiters();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn drain_preserves_waiters_and_excludes_new_calls() {
        let gate = Arc::new(Gate::default());
        let ticket = gate.register(false).unwrap().enter().await;
        let queued = gate.register(true).unwrap();
        let drain = gate.drain();
        tokio::pin!(drain);
        assert!(futures_util::poll!(&mut drain).is_pending());
        assert!(gate.register(true).is_err());
        drop(ticket);
        let second = queued.enter().await;
        assert!(futures_util::poll!(&mut drain).is_pending());
        drop(second);
        drain.await;
        assert!(gate.register(false).is_err());
        gate.resume();
        assert!(gate.register(false).is_ok());
    }
    #[tokio::test]
    async fn bounded_queue_priority_cancellation_and_restart() {
        let gate = Arc::new(Gate::default());
        let live = gate.register(false).unwrap().enter().await;
        let normal = gate.register(false).unwrap();
        let a = gate.register(true).unwrap();
        let cancel = gate.register(true).unwrap();
        let b = gate.register(true).unwrap();
        let c = gate.register(true).unwrap();
        let others: Vec<_> = (0..10).map(|_| gate.register(false).unwrap()).collect();
        assert!(gate.register(true).is_err());
        assert!(!gate.pause());
        drop((others, cancel, live));
        for ticket in [a, b, normal, c] {
            drop(
                tokio::time::timeout(Duration::from_millis(500), ticket.enter())
                    .await
                    .unwrap(),
            );
        }
        assert!(gate.pause());
        assert!(gate.register(true).is_err());
        gate.resume();
        assert!(gate.register(false).is_ok());
        assert_eq!(gate.stats()["admission_peak"], 16);
    }
}
