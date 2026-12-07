//! A sense-reversing spin barrier for the lockstep driver
//! (`sim/par.rs`). `std::sync::Barrier` is futex-based: on a many-core box
//! each wait costs tens of microseconds in scheduler round-trips, which
//! dominates the per-delta lockstep exchange (measured 32–82us per round at
//! 3–6 threads). The partitions are CPU-bound and each round is short, so
//! spinning — with a `yield` fallback after a bounded spin count so an
//! oversubscribed run (`--jobs` > cores) still makes progress — is far
//! cheaper (sub-microsecond to a few microseconds per round).

use std::sync::atomic::{AtomicUsize, Ordering};

pub(super) struct SpinBarrier {
    n: usize,
    arrived: AtomicUsize,
    phase: AtomicUsize,
}

impl SpinBarrier {
    pub(super) fn new(n: usize) -> Self {
        SpinBarrier {
            n,
            arrived: AtomicUsize::new(0),
            phase: AtomicUsize::new(0),
        }
    }

    pub(super) fn wait(&self) {
        let phase = self.phase.load(Ordering::Acquire);
        if self.arrived.fetch_add(1, Ordering::AcqRel) + 1 == self.n {
            // Last arrival: reset for the next round and flip the phase.
            self.arrived.store(0, Ordering::Release);
            self.phase.fetch_add(1, Ordering::AcqRel);
        } else {
            // Rounds can last milliseconds (a partition may be pumping a
            // large batch), so spin for up to ~2ms before falling back to
            // `yield` — a short spin-then-yield loop degenerates into a
            // yield-syscall storm that costs more than the wait itself.
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(50);
            let mut spins = 0u32;
            while self.phase.load(Ordering::Acquire) == phase {
                // Wrapping: the counter only paces the yield check; a long
                // round (an oversubscribed box, a partition pumping a huge
                // batch) runs this loop past u32::MAX, and an overflow panic
                // here would kill the whole sim long after the deadline
                // fallback had taken over.
                spins = spins.wrapping_add(1);
                if spins & 0xFFF == 0 && std::time::Instant::now() >= deadline {
                    // Oversubscribed (`--jobs` > cores) or very long round:
                    // let the scheduler run the last arriver instead of
                    // burning the core.
                    std::thread::yield_now();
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
}
