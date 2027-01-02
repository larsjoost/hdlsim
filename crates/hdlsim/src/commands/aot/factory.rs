//! Code generator construction and run-loop selection.

use super::clockdetect::{detect_clock, ClockInfo};
use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::SigId;

/// Whether any continuous assign targets a forced or procedurally-
/// continuously-assigned signal and needs last-computed tracking so an
/// overlay release keeps the overlaid value.
fn needs_assign_prev(flat: &Flat, force_sigs: &[SigId], pca: &super::pca::Pca<'_>) -> bool {
    flat.assigns.iter().any(|assign| {
        let mut driven = Vec::new();
        assign.lhs.collect_driven(&mut driven);
        driven
            .iter()
            .any(|sid| force_sigs.contains(sid) || pca.has_target(*sid))
    })
}

fn has_dynamic_events(
    pca: &super::pca::Pca<'_>,
    monitors: &super::monitor::Monitors<'_>,
    force_sigs: &[SigId],
) -> bool {
    pca.has_dynamic() || monitors.has_entries() || !force_sigs.is_empty()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build<'a>(
    flat: &'a Flat,
    schedule: Vec<usize>,
    ty: &'static str,
    max_wait_edges: usize,
    has_wait_until: bool,
    has_delayed: bool,
    wait_iff: bool,
    db: &'a hdl_syntax::source::SourceDb,
) -> Codegen<'a> {
    let pca = super::pca::Pca::new(flat);
    let monitors = super::monitor::Monitors::new(flat);
    let force_sigs = super::force::collect_targets(flat);
    let dynamic_event = has_dynamic_events(&pca, &monitors, &force_sigs);
    let force_event = wait_iff || has_delayed || dynamic_event;
    let (edge_sigs, clock) = edge_history_and_clock(flat, force_event);
    Codegen {
        flat,
        out: String::new(),
        assign_schedule: schedule,
        ty,
        max_wait_edges,
        has_wait_until,
        has_delayed,
        edge_sigs,
        assign_prev: needs_assign_prev(flat, &force_sigs, &pca),
        uplevel_guards: super::uplevel_assign::collect(flat),
        force_sigs,
        has_wait_iff: wait_iff,
        wait_conds: Vec::new(),
        clock,
        pca,
        monitors,
        current_scope: String::new(),
        db,
        rng_seed: super::rng::initial_seed(None),
        max_time_fs: u64::MAX,
        current_loc: String::new(),
        loop_labels: Vec::new(),
        loop_counter: 0,
        uses_divrem: std::cell::Cell::new(false),
        uses_display_helpers: std::cell::Cell::new(false),
        uses_string: std::cell::Cell::new(false),
        uses_sel_string: std::cell::Cell::new(false),
        uses_image: std::cell::Cell::new(false),
        uses_radix: std::cell::Cell::new(false),
        uses_dynamic_sel: std::cell::Cell::new(false),
        uses_dynamic_sel_write: std::cell::Cell::new(false),
        uses_stream: std::cell::Cell::new(false),
        uses_rng: std::cell::Cell::new(false),
        uses_wide_const_idx: std::cell::Cell::new(false),
        uses_real: std::cell::Cell::new(false),
        uses_readmem_helper: std::cell::Cell::new(false),
        uses_sva: false,
        const_mems: super::const_mem::collect_const_mems(flat),
        wide_sigs: super::wide::collect_wide(flat),
        func_slot_names: None,
        func_slot_widths: None,
        func_call_index: None,
    }
}

fn edge_history_and_clock(flat: &Flat, force_event_loop: bool) -> (Vec<SigId>, Option<ClockInfo>) {
    let edge_sigs = super::edge::collect_signals(flat);
    let clock = detect_clock_checked(flat, force_event_loop || !edge_sigs.is_empty());
    (edge_sigs, clock)
}

fn detect_clock_checked(flat: &Flat, wait_iff: bool) -> Option<ClockInfo> {
    let edge_iff = wait_iff
        || flat.procs.iter().any(|proc| match &proc.sens {
            hdl_ir::Sens::List(edges) => edges.iter().any(|e| e.iff.is_some()),
            _ => false,
        });
    if edge_iff {
        None
    } else {
        detect_clock(flat)
    }
}
