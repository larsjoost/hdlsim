//! Continuous assign support: static schedule (topological order) and
//! code emission for the assign fixpoint.
//!
//! Assigns are evaluated after the NBA region and before edge detection.
//! A topological order ensures each assign reads up-to-date values from
//! its predecessors — a single pass converges for acyclic graphs.
//! Cyclic graphs fall back to the interpreter.

use super::codegen::Codegen;
use super::lhs::{lhs_sig_id, lhs_sig_ids};
use hdl_ir::elab::Flat;
use hdl_ir::Expr;
use std::fmt::Write as _;

/// Compute a topological order for continuous assigns.
/// Returns `None` if the assign graph has a cycle or is unclassifiable.
pub fn compute_schedule(flat: &Flat) -> Option<Vec<usize>> {
    let n = flat.assigns.len();
    if n == 0 {
        return Some(Vec::new());
    }
    let (in_degree, edges) = build_assign_graph(flat)?;
    kahn_topological_sort(in_degree, edges)
}

/// Build the assign dependency graph: in-degree counts and successor edges.
fn build_assign_graph(flat: &Flat) -> Option<(Vec<u32>, Vec<Vec<usize>>)> {
    let n = flat.assigns.len();
    let n_sig = flat.signals.len();
    let mut writers: Vec<Vec<usize>> = vec![Vec::new(); n_sig];
    for (ai, a) in flat.assigns.iter().enumerate() {
        let mut target_sigs = Vec::new();
        lhs_sig_ids(&a.lhs, &mut target_sigs);
        if target_sigs.is_empty() {
            return None;
        }
        for sid in target_sigs {
            if (sid as usize) >= n_sig {
                return None;
            }
            writers[sid as usize].push(ai);
        }
    }
    let mut in_degree = vec![0u32; n];
    let mut edges: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (ai, a) in flat.assigns.iter().enumerate() {
        let mut inputs = Vec::new();
        collect_input_sigs(&a.rhs, &mut inputs);
        collect_lhs_input_sigs(&a.lhs, &mut inputs);
        inputs.sort_unstable();
        inputs.dedup();
        for s in inputs {
            if (s as usize) >= n_sig {
                continue;
            }
            for &w in &writers[s as usize] {
                if w == ai {
                    return None;
                }
                edges[w].push(ai);
                in_degree[ai] += 1;
            }
        }
    }
    Some((in_degree, edges))
}

/// Kahn's algorithm: topological sort. Returns `None` on cycle.
fn kahn_topological_sort(mut in_degree: Vec<u32>, edges: Vec<Vec<usize>>) -> Option<Vec<usize>> {
    let n = in_degree.len();
    let mut order = Vec::with_capacity(n);
    let mut queue: std::collections::VecDeque<usize> =
        (0..n).filter(|&ai| in_degree[ai] == 0).collect();
    while let Some(ai) = queue.pop_front() {
        order.push(ai);
        for &succ in &edges[ai] {
            in_degree[succ] -= 1;
            if in_degree[succ] == 0 {
                queue.push_back(succ);
            }
        }
    }
    if order.len() != n {
        return None;
    }
    Some(order)
}

/// Collect signal ids read by an expression (conservative: all Sig nodes).
fn collect_input_sigs(e: &Expr, out: &mut Vec<u32>) {
    e.collect_sigs(out);
}

fn collect_lhs_input_sigs(e: &Expr, out: &mut Vec<u32>) {
    match e {
        Expr::Sig(_) => {}
        Expr::Sel { e, msb, lsb } => {
            collect_input_sigs(msb, out);
            collect_input_sigs(lsb, out);
            collect_lhs_input_sigs(e, out);
        }
        Expr::Idx { e, i } => {
            collect_input_sigs(i, out);
            collect_lhs_input_sigs(e, out);
        }
        Expr::Concat(parts) => {
            for part in parts {
                collect_lhs_input_sigs(part, out);
            }
        }
        _ => {}
    }
}

impl Codegen<'_> {
    /// Emit the continuous assign evaluation function. Called from the
    /// run loop after NBA and before edge detection.
    pub fn emit_assigns(&mut self, schedule: &[usize]) {
        if schedule.is_empty() && !self.pca.has_dynamic() {
            return;
        }
        writeln!(self.out, "// Continuous assigns (static schedule)")
            .expect("write to String is infallible");
        writeln!(self.out, "impl Sim {{").expect("write to String is infallible");
        writeln!(self.out, "    #[inline(always)]").expect("write to String is infallible");
        writeln!(self.out, "    fn eval_assigns(&mut self) -> bool {{")
            .expect("write to String is infallible");
        writeln!(self.out, "        let mut changed = false;")
            .expect("write to String is infallible");
        for &ai in schedule {
            let guard = self
                .uplevel_guards
                .iter()
                .find(|guard| guard.ai == ai)
                .cloned();
            if let Some(guard) = &guard {
                super::uplevel_assign::emit_guard_start(self, guard);
            }
            let a = &self.flat.assigns[ai];
            if !self.emit_wide_cont_copy(&a.lhs, &a.rhs) {
                let rhs_code = self.gen_expr(&a.rhs);
                self.emit_cont_assign(ai, &a.lhs, &rhs_code);
            }
            if guard.is_some() {
                super::uplevel_assign::emit_guard_end(self);
            }
        }
        self.emit_pca_eval();
        writeln!(self.out, "        changed").expect("write to String is infallible");
        writeln!(self.out, "    }}").expect("write to String is infallible");
        writeln!(self.out, "}}").expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }

    /// Emit a continuous assign with change detection for any LHS type.
    /// Generates: compute new value, compare with current, update if changed.
    fn emit_cont_assign(&mut self, ai: usize, lhs: &Expr, rhs_code: &str) {
        if let Some(sid) = lhs_sig_id(lhs) {
            if self.wide_index(sid).is_some() {
                self.emit_cont_assign_wide(ai, lhs, rhs_code);
                return;
            }
        }
        match lhs {
            Expr::Sig(sid) => {
                let width = self.sig_total_width(*sid);
                let masked_rhs = if width < 128 {
                    let mask = (1u128 << width) - 1;
                    format!("({rhs_code}) & {mask}")
                } else {
                    rhs_code.to_string()
                };
                self.emit_cont_update(ai, *sid, &masked_rhs);
            }
            Expr::Sel { msb, lsb, .. } => self.emit_cont_assign_sel(ai, lhs, msb, lsb, rhs_code),
            Expr::Idx { i, .. } => self.emit_cont_assign_idx(lhs, i, rhs_code),
            Expr::Concat(parts) => self.emit_cont_assign_concat(ai, parts, rhs_code),
            _ => {}
        }
    }

    /// Emit a continuous assign targeting a wide (chunked) signal.
    /// Wide signals live in `self.wide[widx]` as `Vec<u64>` chunks, so
    /// change detection reads the affected bits via `wide_read` and
    /// updates via `wide_write` instead of the flat `self.sig[sid]` slot.
    fn emit_cont_assign_wide(&mut self, ai: usize, lhs: &Expr, rhs_code: &str) {
        match lhs {
            Expr::Sel { e, msb, lsb } => self.emit_cont_assign_wide_sel(e, msb, lsb, rhs_code),
            Expr::Idx { e, i } => self.emit_cont_assign_wide_idx(e, i, rhs_code),
            Expr::Concat(parts) => self.emit_cont_assign_concat(ai, parts, rhs_code),
            _ => {
                writeln!(self.out, "        // unsupported wide signal write")
                    .expect("write to String is infallible");
            }
        }
    }

    /// Continuous assign to a constant part-select of a wide signal:
    /// compare the affected bits via `wide_read`, write via `wide_write`.
    fn emit_cont_assign_wide_sel(&mut self, e: &Expr, msb: &Expr, lsb: &Expr, rhs_code: &str) {
        let ty = self.ty;
        let Expr::Sig(sid) = e else {
            return;
        };
        let Some(widx) = self.wide_index(*sid) else {
            return;
        };
        let (Some(m), Some(l)) = (self.const_eval(msb), self.const_eval(lsb)) else {
            return;
        };
        // Clamp like the kernel's clamp_slice_bounds: a dropped write
        // emits nothing, anything else collapses onto the in-range bits.
        let Some((l, width)) =
            super::lhs::clamp_sel_write(self.sig_total_width(*sid) as u128, m, l)
        else {
            return;
        };
        if width >= 128 {
            return;
        }
        let mask = (1u128 << width) - 1;
        writeln!(
            self.out,
            "        if self.wide_read({widx}, {l}, {width}) != (({rhs_code}) & {mask}{ty}) {{"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "            self.wide_write({widx}, {l}, {width}, {rhs_code});"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "            changed = true;").expect("write to String is infallible");
        writeln!(self.out, "        }}").expect("write to String is infallible");
    }

    /// Continuous assign to a constant bit-select of a wide signal.
    fn emit_cont_assign_wide_idx(&mut self, e: &Expr, i: &Expr, rhs_code: &str) {
        let ty = self.ty;
        let Expr::Sig(sid) = e else {
            return;
        };
        let Some(widx) = self.wide_index(*sid) else {
            return;
        };
        let Some(idx) = self.const_eval(i) else {
            return;
        };
        writeln!(
            self.out,
            "        if self.wide_read({widx}, {idx}, 1) != (({rhs_code}) & 1{ty}) {{"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "            self.wide_write({widx}, {idx}, 1, {rhs_code});"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "            changed = true;").expect("write to String is infallible");
        writeln!(self.out, "        }}").expect("write to String is infallible");
    }

    /// Emit the common "compare and update if changed" block.
    fn emit_cont_update(&mut self, ai: usize, sid: u32, new_val_code: &str) {
        if self.force_sigs.contains(&sid) || self.pca.has_target(sid) {
            self.emit_cont_update_forced(ai, sid, new_val_code);
            return;
        }
        self.emit_cont_update_plain(sid, new_val_code);
    }

    fn emit_cont_update_plain(&mut self, sid: u32, new_val_code: &str) {
        writeln!(self.out, "        if self.sig[{sid}] != {new_val_code} {{")
            .expect("write to String is infallible");
        self.emit_cont_write(sid, new_val_code, "            ");
        writeln!(self.out, "        }}").expect("write to String is infallible");
    }

    /// Whole-signal assign to a forced or procedurally-continuously-
    /// assigned net: the kernel re-evaluates the assign when its inputs
    /// change and writes only when the computed value changes, so a
    /// release or deassign keeps the overlaid value until the computed
    /// value changes again. Track the last computed value per assign;
    /// the force and PCA overlays still block the write itself.
    fn emit_cont_update_forced(&mut self, ai: usize, sid: u32, new_val_code: &str) {
        self.emit_cont_update_tracked(ai, sid, new_val_code, new_val_code);
    }

    fn emit_cont_update_partial(
        &mut self,
        ai: usize,
        sid: u32,
        tracked_code: &str,
        new_val_code: &str,
    ) {
        if !self.force_sigs.contains(&sid) && !self.pca.has_target(sid) {
            self.emit_cont_update_plain(sid, new_val_code);
            return;
        }
        self.emit_cont_update_tracked(ai, sid, tracked_code, new_val_code);
    }

    fn emit_cont_update_tracked(
        &mut self,
        ai: usize,
        sid: u32,
        tracked_code: &str,
        new_val_code: &str,
    ) {
        let mut guard = String::new();
        if !self.force_sigs.is_empty() {
            guard = format!("self.forced[{sid}].is_none()");
        }
        if !self.pca.is_empty() {
            if !guard.is_empty() {
                guard.push_str(" && ");
            }
            guard.push_str(&format!("!self.pca_on[{sid}]"));
        }
        writeln!(self.out, "        let assign_v{ai} = {tracked_code};")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "        if !self.assign_prev_valid[{ai}] || self.assign_prev[{ai}] != assign_v{ai} {{"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "            self.assign_prev_valid[{ai}] = true;")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "            self.assign_prev[{ai}] = assign_v{ai};"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "            if {guard} && self.sig[{sid}] != {new_val_code} {{"
        )
        .expect("write to String is infallible");
        self.emit_cont_write(sid, new_val_code, "                ");
        writeln!(self.out, "            }}").expect("write to String is infallible");
        writeln!(self.out, "        }}").expect("write to String is infallible");
    }

    fn emit_cont_write(&mut self, sid: u32, value: &str, pad: &str) {
        self.emit_edge_capture(sid, pad);
        writeln!(self.out, "{pad}self.sig_prev[{sid}] = self.sig[{sid}];")
            .expect("write to String is infallible");
        self.emit_sig_prev_x_snapshot(sid, pad);
        writeln!(self.out, "{pad}self.sig[{sid}] = {value};")
            .expect("write to String is infallible");
        if self.aot_4state() {
            writeln!(self.out, "{pad}self.sig_x[{sid}] = 0;")
                .expect("write to String is infallible");
        }
        writeln!(self.out, "{pad}changed = true;").expect("write to String is infallible");
    }

    fn emit_cont_assign_sel(
        &mut self,
        ai: usize,
        lhs: &Expr,
        msb: &Expr,
        lsb: &Expr,
        rhs_code: &str,
    ) {
        let ty = self.ty;
        let Some(sid) = lhs_sig_id(lhs) else {
            return;
        };
        if let Expr::Sel { e, .. } = lhs {
            if matches!(&**e, Expr::Sig(_))
                && (self.const_eval(msb).is_none() || self.const_eval(lsb).is_none())
            {
                self.emit_cont_assign_sel_dynamic(sid, msb, lsb, rhs_code);
                return;
            }
        }
        let Some(m) = self.const_eval(msb) else {
            return;
        };
        let Some(l) = self.const_eval(lsb) else {
            return;
        };
        // Clamp like the kernel's clamp_slice_bounds: a dropped write
        // emits nothing, anything else collapses onto the in-range bits
        // (a reversed range becomes one bit at the clamped msb).
        let Some((l, width)) = super::lhs::clamp_sel_write(self.sig_total_width(sid) as u128, m, l)
        else {
            return;
        };
        if width >= 128 {
            return;
        }
        let mask = (1u128 << width) - 1;
        let shifted_mask = mask << l;
        writeln!(
            self.out,
            "        let new_val: {ty} = (self.sig[{sid}] & !{shifted_mask}{ty}) | (({rhs_code} & {mask}{ty}) << {l});"
        )
        .expect("write to String is infallible");
        let tracked = format!("(new_val >> {l}) & {mask}{ty}");
        self.emit_cont_update_partial(ai, sid, &tracked, "new_val");
    }

    fn emit_cont_assign_sel_dynamic(&mut self, sid: u32, msb: &Expr, lsb: &Expr, rhs_code: &str) {
        self.uses_dynamic_sel_write.set(true);
        let width = self.sig_total_width(sid);
        let msb_code = self.gen_expr(msb);
        let lsb_code = self.gen_expr(lsb);
        writeln!(
            self.out,
            "        if let Some(new_val) = self.hdl_sel_write(self.sig[{sid}], {rhs_code}, {msb_code}, {lsb_code}, {width}) {{"
        )
        .expect("write to String is infallible");
        self.emit_cont_update_plain(sid, "new_val");
        writeln!(self.out, "        }}").expect("write to String is infallible");
    }

    fn emit_cont_assign_idx(&mut self, lhs: &Expr, i: &Expr, rhs_code: &str) {
        let ty = self.ty;
        let Some(sid) = lhs_sig_id(lhs) else {
            return;
        };
        if let Expr::Idx { e, .. } = lhs {
            if let Expr::Sig(base_sid) = &**e {
                if super::const_mem::is_rw_mem(self.flat, *base_sid) {
                    self.emit_cont_assign_mem_idx(*base_sid, i, rhs_code);
                    return;
                }
            }
        }
        if let Some(idx) = self.const_eval(i) {
            let bit_mask = 1u128 << idx;
            writeln!(
                self.out,
                "        let new_val: {ty} = (self.sig[{sid}] & !{bit_mask}{ty}) | (({rhs_code} & 1{ty}) << {idx});"
            )
            .expect("write to String is infallible");
        } else {
            let idx_code = self.gen_expr(i);
            writeln!(self.out, "        let idx_v: {ty} = {idx_code};")
                .expect("write to String is infallible");
            writeln!(
                self.out,
                "        let new_val: {ty} = (self.sig[{sid}] & !({ty}::from(1u8) << idx_v)) | (({rhs_code} & 1{ty}) << idx_v);"
            )
            .expect("write to String is infallible");
        }
        self.emit_cont_update_plain(sid, "new_val");
    }

    /// Continuous assign to a read-write memory element: RMW of the flat
    /// `self.sig[sid]` value at the element's bit offset.
    fn emit_cont_assign_mem_idx(&mut self, sid: u32, i: &Expr, rhs_code: &str) {
        match self.const_eval(i) {
            Some(idx) => self.emit_cont_assign_mem_idx_const(sid, idx as usize, rhs_code),
            None => self.emit_cont_assign_mem_idx_dynamic(sid, i, rhs_code),
        }
    }

    fn emit_cont_assign_mem_idx_const(&mut self, sid: u32, idx: usize, rhs_code: &str) {
        let ty = self.ty;
        let sig = &self.flat.signals[sid as usize];
        let elem_w = sig.width.max(1);
        let depth = sig.mem.unwrap_or(0).max(1);
        if idx >= depth {
            return;
        }
        let mask = super::const_mem::mem_elem_mask(ty, elem_w);
        let shift = (depth - 1 - idx) * elem_w;
        let shifted_mask: u128 = if elem_w >= 128 {
            u128::MAX
        } else {
            ((1u128 << elem_w) - 1) << shift
        };
        writeln!(
            self.out,
            "        let new_val: {ty} = (self.sig[{sid}] & !{shifted_mask}{ty}) | (({rhs_code} & {mask}) << {shift});"
        )
        .expect("write to String is infallible");
        self.emit_cont_update_plain(sid, "new_val");
    }

    fn emit_cont_assign_mem_idx_dynamic(&mut self, sid: u32, i: &Expr, rhs_code: &str) {
        let ty = self.ty;
        let sig = &self.flat.signals[sid as usize];
        let elem_w = sig.width.max(1);
        let depth = sig.mem.unwrap_or(0).max(1);
        let mask = super::const_mem::mem_elem_mask(ty, elem_w);
        let idx_code = self.gen_expr(i);
        writeln!(self.out, "        let midx: {ty} = {idx_code};")
            .expect("write to String is infallible");
        writeln!(self.out, "        if midx < {depth}{ty} {{")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "            let mshift: {ty} = ({depth}{ty} - 1 - midx) * {elem_w}{ty};"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "            let new_val: {ty} = (self.sig[{sid}] & !(({mask}) << mshift)) | (({rhs_code} & {mask}) << mshift);"
        )
        .expect("write to String is infallible");
        self.emit_cont_update_plain(sid, "new_val");
        writeln!(self.out, "        }}").expect("write to String is infallible");
    }

    fn emit_cont_assign_concat(&mut self, ai: usize, parts: &[Expr], rhs_code: &str) {
        let ty = self.ty;
        let widths: Vec<usize> = parts.iter().map(|p| self.expr_width(p)).collect();
        let total: usize = widths.iter().sum();
        let mut offset = total;
        writeln!(self.out, "        {{").expect("write to String is infallible");
        writeln!(self.out, "            let concat_val: {ty} = {rhs_code};")
            .expect("write to String is infallible");
        for (part, &w) in parts.iter().zip(widths.iter()) {
            offset -= w;
            let part_rhs = if offset == 0 {
                "concat_val".to_string()
            } else {
                format!("(concat_val >> {offset})")
            };
            let mask = if w >= 128 {
                format!("{}::MAX", ty)
            } else {
                format!("{}{ty}", (1u128 << w) - 1)
            };
            let masked_rhs = format!("({part_rhs} & {mask})");
            self.emit_cont_assign(ai, part, &masked_rhs);
        }
        writeln!(self.out, "        }}").expect("write to String is infallible");
    }
}
