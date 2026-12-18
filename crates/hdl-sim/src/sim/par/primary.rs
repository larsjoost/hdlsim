//! Build the simulator returned to the caller after a parallel run: a fresh
//! kernel in the main thread with the final values and terminal state merged
//! from the partition result slots, plus the real observers for the final
//! examine flush.

use super::driver::{DriverState, PartResult};
use super::partition::Plan;
use super::split::flat_shape;
use crate::events::Observer;
use crate::sim::Simulator;
use hdl_ir::elab::Flat;
use hdl_syntax::expect_invariant;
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
        let res = expect_invariant!(
            slot.into_inner().unwrap_or_else(|e| e.into_inner()),
            "partition reported"
        );
        merge_part_result(&mut primary, flat, plan, p, res);
    }
    let (failures, first_failure_span, first_failure_scope, global_stop) = state.merge_summary();
    primary.failures += failures;
    if primary.first_failure_span.is_none() {
        primary.first_failure_span = first_failure_span;
    }
    if primary.first_failure_scope.is_none() {
        primary.first_failure_scope = first_failure_scope;
    }
    primary.stopped |= global_stop;
    if global_stop && primary.stop_cause.is_none() {
        primary.stop_cause = Some(super::super::stop::StopReason::EventQueueDrained);
    }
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
fn merge_part_result(
    primary: &mut Simulator,
    flat: &Flat,
    plan: &Plan,
    p: usize,
    mut res: PartResult,
) {
    merge_part_state(primary, flat, plan, p, &mut res);
    primary.finished |= res.finished;
    // Any partition may latch the tb's chosen exit status; the primary's
    // own (if it got one) wins.
    primary.finish_status = primary.finish_status.or(res.finish_status);
    primary.stopped |= res.stopped;
    primary.error_stopped |= res.error_stopped;
    if primary.interrupt_info.is_none() {
        primary.interrupt_info = res.interrupt_info;
    }
    // The stopping partition's stop cause: first one wins, like the
    // failure span.
    if primary.stop_cause.is_none() {
        primary.stop_cause = res.stop_reason;
    }
    // Failure tallying happens once, in the event pump (state.merge_summary
    // above): the wire event stream carries every TestFailed, so adding
    // res.failures here counted each foreign failure twice (734 vs 367 on
    // the fpga_main math wrapper). res.first_failure_span and
    // res.first_failure_scope stay as a fallback for a stream that missed
    // the tail.
    if primary.first_failure_span.is_none() {
        primary.first_failure_span = res.first_failure_span;
    }
    if primary.first_failure_scope.is_none() {
        primary.first_failure_scope = res.first_failure_scope.clone();
    }
}

/// The state half of `merge_part_result`: partition 0's image is the
/// primary wholesale (lockstep — every partition ends at the same
/// timestamp); the others merge their owned signals and splice their
/// split-signal element ranges.
fn merge_part_state(
    primary: &mut Simulator,
    flat: &Flat,
    plan: &Plan,
    p: usize,
    res: &mut PartResult,
) {
    if p == 0 {
        primary.time = res.time;
        primary.vals = std::mem::take(&mut res.vals);
        primary.prev = std::mem::take(&mut res.prev);
        primary.mems = std::mem::take(&mut res.mems);
    } else {
        for (s, owned) in plan.parts[p].owns_sig.iter().enumerate() {
            if *owned {
                primary.vals[s] = res.vals[s].clone();
                primary.prev[s] = res.prev[s].clone();
                if !res.mems[s].is_empty() {
                    primary.mems[s] = res.mems[s].clone();
                }
            }
        }
        splice_split_signals(primary, flat, plan, p, res);
    }
}

/// Split signals: splice each owned element range into the image, and its
/// mem words for mem-backed splits (element writes live in the words —
/// `vals` is stale there).
fn splice_split_signals(
    primary: &mut Simulator,
    flat: &Flat,
    plan: &Plan,
    p: usize,
    res: &PartResult,
) {
    for (&s, ranges) in &plan.parts[p].split_by_sig {
        let su = s as usize;
        let (w_elem, t) = flat_shape(flat, s);
        let img = res.vals[su].clone();
        for &(msb, lsb) in ranges {
            let part = img.slice(msb as usize, lsb as usize);
            primary.vals[su] = primary.vals[su].with_slice(msb as usize, lsb as usize, &part);
            primary.prev[su] = primary.prev[su].with_slice(
                msb as usize,
                lsb as usize,
                &res.prev[su].slice(msb as usize, lsb as usize),
            );
            if w_elem == 0 {
                continue;
            }
            // Element k sits at bits [t-1-k*w, t-(k+1)*w].
            let k = ((t - 1 - msb) / w_elem) as usize;
            if !res.mems[su].is_empty() && primary.mems[su].len() > k && res.mems[su].len() > k {
                primary.mems[su][k] = res.mems[su][k].clone();
            }
        }
    }
}
