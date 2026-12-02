//! Lockstep parallel simulation (`--jobs N`).
//!
//! The kernel is a single shared-memory `Simulator` and is `!Sync` (RefCell /
//! Cell caches), so threads cannot share one instance. Instead the design is
//! partitioned into K groups of processes/assigns/signals
//! (`par/partition.rs`); each partition runs its own full `Simulator` over a
//! clone of `flat`, restricted to its own procs/assigns via the `PartCfg`
//! masks. Signals written by one partition and read by another are *boundary*
//! signals: the owner publishes every changed value at the per-delta lockstep
//! exchange (`par/driver.rs`), and readers apply it with
//! [`Simulator::apply_boundary`].
//!
//! Synchronization is a barrier after every delta round: all partitions run
//! to local quiescence at the current timestamp, exchange boundary values,
//! and repeat until the timestamp is globally quiescent; then all advance to
//! the same next event time. Event streams are merged per round in partition
//! order, so runs are deterministic; within a partition the order is the
//! usual FIFO. A cross-partition same-delta read-after-write resolves one
//! round later than serial — identical results for well-formed designs
//! (single writer per signal, no zero-delay cross-partition feedback).
//!
//! Designs that cannot be partitioned safely fall back to serial
//! ([`run_parallel`] returns `Err`): shared memories across partitions,
//! `$random`-style calls (shared RNG would diverge per partition),
//! class-object handles, or a single partition. Time reads (`$time`) are
//! safe under lockstep and do not block.

pub(crate) mod driver;

use self::driver::BoundaryPub;
pub(crate) mod partition;
pub(crate) mod primary;
mod spinbar;
pub(crate) mod split;

use crate::events::Observer;
use crate::sim::Simulator;
use hdl_ir::elab::Flat;
use hdl_ir::elab::FlatSigId;
use std::collections::HashMap;

impl Simulator {
    /// Detach all observers (used to move them onto the parallel driver,
    /// which forwards merged events to them).
    pub fn take_observers(&mut self) -> Vec<Box<dyn Observer>> {
        self.stmt_exec_watchers = false;
        self.signal_change_watchers = false;
        std::mem::take(&mut self.observers)
    }

    /// Re-attach observers after `take_observers`.
    pub fn set_observers(&mut self, obs: Vec<Box<dyn Observer>>) {
        for o in obs {
            self.add_observer(o);
        }
    }

    /// Install the partition this instance runs as (parallel mode).
    pub fn set_partition(&mut self, cfg: PartCfg) {
        self.part = Some(Box::new(cfg));
    }

    /// Whether `pid` belongs to this partition (serial mode: always true).
    pub(crate) fn owns_proc(&self, pid: u32) -> bool {
        self.part
            .as_ref()
            .is_none_or(|p| p.owns_proc.get(pid as usize).copied().unwrap_or(true))
    }

    /// Whether this partition owns `sig` (serial mode: always true). Watch
    /// hooks and change events fire only in the owner, so a boundary
    /// signal's change is reported exactly once globally.
    pub(crate) fn owns_sig(&self, sig: FlatSigId) -> bool {
        self.part.as_ref().is_none_or(|p| {
            p.owns_sig.get(sig as usize).copied().unwrap_or(true)
                || p.owns_split.get(sig as usize).copied().unwrap_or(false)
        })
    }

    /// Whether this partition owns element `a` of memory-backed `sig`
    /// (serial mode: always true). A whole-signal owner owns every element;
    /// a split signal owns element `a` when its bit window lies inside one
    /// of the partition's owned ranges. Mem layout: element 0 at the MSB
    /// end (matching `mem_flat` / `Value::concat`), so element `a` covers
    /// bits `[t-(a+1)*w, t-a*w-1]` of the `t`-bit flat image.
    pub(crate) fn owns_mem_elem(&self, sig: FlatSigId, a: usize) -> bool {
        let Some(p) = self.part.as_ref() else {
            return true;
        };
        if p.owns_sig.get(sig as usize).copied().unwrap_or(true) {
            return true;
        }
        let s = &self.flat.signals[sig as usize];
        let w = s.width.max(1) as u64;
        let t = w * s.mem.unwrap_or(0) as u64;
        let (elo, ehi) = (t - (a as u64 + 1) * w, t - (a as u64 + 1) * w + w - 1);
        p.split_by_sig.get(&{ sig }).is_some_and(|rs| {
            rs.iter()
                .any(|&(m, l)| (l as u64) <= elo && (m as u64) >= ehi)
        })
    }

    /// Drain the boundary-write outbox (parallel driver's lockstep point).
    /// The optional range is `Some((msb, lsb))` for element-granular
    /// publishes of split (per-element owned) signals.
    pub(crate) fn take_boundary_out(&mut self) -> Vec<BoundaryPub> {
        std::mem::take(&mut self.boundary_out)
    }

    /// How many partitions the last parallel run used (0 = serial run).
    pub fn parallel_partitions(&self) -> usize {
        self.par_parts
    }

    /// Suppress the "N rule(s) armed" probe reports (parallel partitions
    /// other than the primary arm their probes silently).
    pub fn set_probe_silent(&mut self, silent: bool) {
        self.probe_silent = silent;
    }

    pub(crate) fn set_parallel_partitions(&mut self, n: usize) {
        self.par_parts = n;
    }
}

/// Per-partition kernel configuration, installed with
/// [`Simulator::set_partition`].
#[derive(Clone)]
pub struct PartCfg {
    /// Partition index (0 = primary: emits TimeAdvance/Stop/Finish once).
    pub index: usize,
    /// Processes this partition owns (runs).
    pub owns_proc: Vec<bool>,
    /// Assigns this partition owns (fixpoint covers).
    pub owns_assign: Vec<bool>,
    /// Signals this partition owns (the only writer lives here).
    pub owns_sig: Vec<bool>,
    /// Owned signals that other partitions read — published at each exchange.
    pub owns_boundary: Vec<bool>,
    /// Split signals (per-element owned) this partition partly owns:
    /// `sig` → its owned contiguous bit ranges, MSB-first.
    pub split_by_sig: HashMap<u32, Vec<(u32, u32)>>,
    /// Whether this partition owns any element of a split signal. Split
    /// signals have no whole-signal owner, so watch hooks arm in every
    /// partition that owns an element (element writes fire them locally).
    pub owns_split: Vec<bool>,
}

/// Run `flat` on up to `jobs` partitions in lockstep and return the primary
/// (partition 0) simulator with the merged terminal state, ready for the
/// caller's post-run queries (exit code, final examines). `Err(observers)`
/// means the design is not safely parallelizable — the observers are handed
/// back and the caller runs the ordinary serial path. `setup` configures
/// each partition simulator (seed, limits, probes, interrupt flag); it
/// receives the partition index so e.g. only partition 0 arms progress.
pub fn run_parallel(
    flat: &Flat,
    jobs: usize,
    max_time_fs: u64,
    observers: Vec<Box<dyn Observer>>,
    setup: &(dyn Fn(&mut Simulator, usize) + Sync),
) -> Result<Simulator, Vec<Box<dyn Observer>>> {
    let Some(plan) = partition::partition(flat, jobs) else {
        return Err(observers);
    };
    if plan.parts.len() < 2 {
        return Err(observers);
    }
    Ok(driver::run(flat, plan, max_time_fs, observers, setup))
}
