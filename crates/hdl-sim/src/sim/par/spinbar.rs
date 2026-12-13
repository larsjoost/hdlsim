//! A sense-reversing spin barrier for the lockstep driver
//! (`sim/par.rs`). `std::sync::Barrier` is futex-based: on a many-core box
//! each wait costs tens of microseconds in scheduler round-trips, which
//! dominates the per-delta lockstep exchange (measured 32–82us per round at
//! 3–6 threads). The partitions are CPU-bound and each round is short, so
//! the fast path spins — sub-microsecond to a few microseconds per round.
//!
//! The fallback after a bounded spin is a parked wait, not `yield`: on an
//! oversubscribed box (`--jobs` > available cores, or another build running
//! beside the sim) spinners hold cores the last arriver needs, so yielding
//! forever keeps burning timeslices while making no progress. Parking after
//! ~2ms lets the scheduler run the last arriver. Fast rounds never reach
//! the deadline and pay nothing; a round long enough to hit it (>2ms) can
//! afford the park's tens-of-microseconds wakeup. Flip+notify happen under
//! the mutex so a waiter parking right after its predicate check cannot
//! miss the wakeup (the spin path needs no lock and is unaffected).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

pub(super) struct SpinBarrier {
    n: usize,
    arrived: AtomicUsize,
    phase: AtomicUsize,
    /// Parks the slow path (see module doc): all phase flips and notifies
    /// happen under this mutex.
    flip: Mutex<()>,
    parked: Condvar,
}

/// Spin phase budget before a waiter parks: long enough that fast lockstep
/// rounds (microseconds) never leave the lock-free path, short enough that
/// an oversubscribed box reclaims the core quickly.
const SPIN_DEADLINE: Duration = Duration::from_millis(2);

impl SpinBarrier {
    pub(super) fn new(n: usize) -> Self {
        SpinBarrier {
            n,
            arrived: AtomicUsize::new(0),
            phase: AtomicUsize::new(0),
            flip: Mutex::new(()),
            parked: Condvar::new(),
        }
    }

    pub(super) fn wait(&self) {
        let phase = self.phase.load(Ordering::Acquire);
        if self.arrived.fetch_add(1, Ordering::AcqRel) + 1 == self.n {
            // Last arrival: reset for the next round and flip the phase.
            // Under the mutex so a waiter that just decided to park cannot
            // miss the flip's wakeup.
            let _guard = self.flip.lock().expect("barrier mutex not poisoned");
            self.arrived.store(0, Ordering::Release);
            self.phase.fetch_add(1, Ordering::AcqRel);
            self.parked.notify_all();
        } else {
            // Rounds can last milliseconds (a partition may be pumping a
            // large batch): spin for a bounded slice, then park so an
            // oversubscribed run reclaims the core for the last arriver.
            let deadline = std::time::Instant::now() + SPIN_DEADLINE;
            let mut spins = 0u32;
            while self.phase.load(Ordering::Acquire) == phase {
                // Wrapping: the counter only paces the deadline check; a
                // long round runs this loop past u32::MAX, and an overflow
                // panic here would kill the whole sim long after the
                // parked fallback had taken over.
                spins = spins.wrapping_add(1);
                if spins & 0xFFF == 0 && std::time::Instant::now() >= deadline {
                    let mut guard = self.flip.lock().expect("barrier mutex not poisoned");
                    // Park until this round's flip (re-checked under the
                    // lock, so the flip's notify under the lock cannot be
                    // missed). Timed waits keep a defensive poll in case a
                    // wakeup is ever lost; the flipper always notifies, so
                    // they normally end immediately.
                    while self.phase.load(Ordering::Acquire) == phase {
                        let res = self
                            .parked
                            .wait_timeout(guard, Duration::from_millis(50))
                            .expect("barrier mutex not poisoned");
                        guard = res.0;
                    }
                    break;
                } else {
                    std::hint::spin_loop();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::SpinBarrier;
    use std::time::Duration;

    #[test]
    fn barrier_releases_all_threads_each_round() {
        let n = 4;
        let bar = SpinBarrier::new(n);
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        std::thread::scope(|s| {
            for _ in 0..n {
                let bar = &bar;
                let hits = &hits;
                s.spawn(move || {
                    for _ in 0..10_000 {
                        bar.wait();
                        hits.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        bar.wait();
                    }
                });
            }
        });
        assert_eq!(hits.load(std::sync::atomic::Ordering::Relaxed), n * 10_000);
    }

    /// Rounds slower than the spin deadline force every non-last waiter
    /// through the parked fallback; the barrier must still release exactly
    /// once per round (a premature `break` out of the parked wait would
    /// double-arrive and corrupt the arrival count).
    #[test]
    fn barrier_survives_rounds_longer_than_spin_deadline() {
        let n = 4;
        let bar = std::sync::Arc::new(SpinBarrier::new(n));
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        std::thread::scope(|s| {
            for _ in 0..n {
                let bar = &bar;
                let hits = &hits;
                s.spawn(move || {
                    for _ in 0..20 {
                        std::thread::sleep(Duration::from_millis(4));
                        bar.wait();
                        hits.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                });
            }
        });
        assert_eq!(hits.load(std::sync::atomic::Ordering::Relaxed), n * 20);
    }
}
