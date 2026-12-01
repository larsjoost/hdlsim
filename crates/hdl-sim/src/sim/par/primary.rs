//! Build the simulator returned to the caller after a parallel run: a fresh
//! kernel in the main thread with the final values and terminal state merged
//! from the partition result slots, plus the real observers for the final
//! examine flush.

use super::driver::{DriverState, PartResult};
use super::partition::Plan;
use crate::events::Observer;
use crate::sim::Simulator;
use hdl_ir::elab::Flat;
use std::sync::Mutex;

pub(super) fn build_primary(
    flat: &Flat,
    plan: &Plan,
    results: Vec<Mutex<Option<PartResult>>>,
    mut observers: Vec<Box<dyn Observer>>,
    state: DriverState,
) -> Simulator {
    let mut primary = Simulator::new(flat.clone());
    primary.started = true;
    primary.set_parallel_partitions(plan.parts.len());
    for (p, slot) in results.into_iter().enumerate() {
        let res = slot
            .into_inner()
            .unwrap_or_else(|e| e.into_inner())
            .expect("partition reported");
        merge_part_result(&mut primary, plan, p, res);
    }
    let (failures, first_failure_span, global_stop) = state.merge_summary();
    primary.failures += failures;
    if primary.first_failure_span.is_none() {
        primary.first_failure_span = first_failure_span;
    }
    primary.stopped |= global_stop;
    for o in observers.iter_mut() {
        o.on_finish();
    }
    primary.set_observers(std::mem::take(&mut observers));
    primary.examine_flush_final();
    primary
}

/// Merge one partition's result slot into the primary: partition 0's arrays
/// wholesale (it owns the top), foreign partitions' owned signals, and the
/// terminal flags (OR-merged; first failure span wins).
fn merge_part_result(primary: &mut Simulator, plan: &Plan, p: usize, res: PartResult) {
    let n_sig = primary.vals.len();
    if p == 0 {
        // Lockstep: every partition ends at the same timestamp.
        primary.time = res.time;
        primary.vals = res.vals;
        primary.prev = res.prev;
        primary.mems = res.mems;
    } else {
        let owns = &plan.parts[p].owns_sig;
        for s in 0..n_sig {
            if owns[s] {
                primary.vals[s] = res.vals[s].clone();
                primary.prev[s] = res.prev[s].clone();
                if !res.mems[s].is_empty() {
                    primary.mems[s] = res.mems[s].clone();
                }
            }
        }
    }
    primary.finished |= res.finished;
    primary.stopped |= res.stopped;
    primary.error_stopped |= res.error_stopped;
    if primary.interrupt_info.is_none() {
        primary.interrupt_info = res.interrupt_info;
    }
    primary.failures += res.failures;
    if primary.first_failure_span.is_none() {
        primary.first_failure_span = res.first_failure_span;
    }
}
