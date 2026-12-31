//! Capability checks and runtime emission for procedural continuous assignments.

use super::codegen::Codegen;
use super::pca_partial::{drives, partial_drive};
use hdl_ir::elab::Flat;
use hdl_ir::{Expr, ProcKind, Sens, SigId, SigKind, Stmt};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::fmt::Write as _;

#[derive(Clone, Copy)]
pub(super) struct Entry<'a> {
    sid: SigId,
    rhs: &'a Expr,
    active: Option<usize>,
}

pub(super) struct Pca<'a> {
    entries: Vec<Entry<'a>>,
    targets: BTreeSet<SigId>,
    cursor: Cell<usize>,
}

impl<'a> Pca<'a> {
    pub(super) fn new(flat: &'a Flat) -> Self {
        let mut entries = Vec::new();
        for proc in &flat.procs {
            collect_entries(&proc.body, &mut entries);
        }
        let mut dynamic = 0;
        for entry in &mut entries {
            if !constant_literal(entry.rhs) {
                entry.active = Some(dynamic);
                dynamic += 1;
            }
        }
        let targets = entries.iter().map(|entry| entry.sid).collect();
        Self {
            entries,
            targets,
            cursor: Cell::new(0),
        }
    }

    pub(super) fn has_dynamic(&self) -> bool {
        self.entries.iter().any(|entry| entry.active.is_some())
    }

    pub(super) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(super) fn has_target(&self, sid: SigId) -> bool {
        self.targets.contains(&sid)
    }

    fn dynamic_len(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.active.is_some())
            .count()
    }

    fn next(&self) -> Option<Entry<'a>> {
        let cursor = self.cursor.get();
        self.cursor.set(cursor + 1);
        self.entries.get(cursor).copied()
    }
}

pub(super) fn has_any_target(flat: &Flat, sid: SigId) -> bool {
    let mut found = false;
    for proc in &flat.procs {
        walk_stmt(&proc.body, &mut |stmt| {
            if let Stmt::ProcContAssign {
                lhs: Expr::Sig(target),
                ..
            } = stmt
            {
                if *target == sid {
                    found = true;
                }
            }
        });
    }
    found
}

pub(super) fn check_assign(flat: &Flat, lhs: &Expr, rhs: &Expr) -> Result<(), String> {
    let sid = simple_target(flat, lhs)?;
    if matches!(lhs, Expr::Idx { .. }) {
        super::check::check_lhs(flat, lhs)?;
        return super::check::check_expr(flat, rhs);
    }
    check_exclusive(flat, sid)?;
    if constant_literal(rhs) {
        return Ok(());
    }
    if !exact_expr(flat, rhs) {
        return Err("procedural continuous assignment RHS".into());
    }
    if !crate::commands::run_options().aot_4state {
        super::check::check_expr(flat, rhs)?;
    }
    check_independent(flat, sid, rhs)
}

pub(super) fn check_deassign(flat: &Flat, lhs: &Expr) -> Result<(), String> {
    let sid = simple_target(flat, lhs)?;
    if matches!(lhs, Expr::Idx { .. }) {
        return Ok(());
    }
    check_exclusive(flat, sid)
}

fn constant_literal(e: &Expr) -> bool {
    matches!(e, Expr::Lit(value) if value.is_known() && !value.real)
}

fn simple_target(flat: &Flat, lhs: &Expr) -> Result<SigId, String> {
    let sid = match lhs {
        Expr::Sig(sid) => *sid,
        Expr::Idx { e, .. } => match e.as_ref() {
            Expr::Sig(sid) => *sid,
            _ => return Err("procedural continuous assignment target".into()),
        },
        _ => return Err("procedural continuous assignment target".into()),
    };
    let signal = flat
        .signals
        .get(sid as usize)
        .ok_or_else(|| "procedural continuous assignment target".to_string())?;
    if signal.mem.is_some()
        || signal.res_fn.is_some()
        || signal.kind == SigKind::Real
        || super::wide::is_wide(flat, sid)
    {
        return Err("procedural continuous assignment target".into());
    }
    if let Expr::Idx { i, .. } = lhs {
        let Some(index) = super::expr::const_eval(i) else {
            return Err("procedural continuous assignment target".into());
        };
        if index >= signal.width.max(1) as u128 {
            return Err("procedural continuous assignment target".into());
        }
    }
    Ok(sid)
}

fn check_exclusive(flat: &Flat, sid: SigId) -> Result<(), String> {
    let partial_continuous = flat.assigns.iter().any(|assign| {
        drives(&assign.lhs, sid)
            && !matches!(&assign.lhs, Expr::Sig(s) if *s == sid)
            && !matches!(
                &assign.lhs,
                Expr::Sel { msb, lsb, .. }
                    if super::expr::const_eval(msb).is_some()
                        && super::expr::const_eval(lsb).is_some()
            )
    });
    if partial_continuous {
        return Err("procedural continuous assignment target".into());
    }
    let partial = flat.procs.iter().any(|proc| partial_drive(&proc.body, sid));
    if partial {
        return Err("procedural continuous assignment target".into());
    }
    Ok(())
}

fn exact_expr(flat: &Flat, e: &Expr) -> bool {
    let four_state = crate::commands::run_options().aot_4state;
    match e {
        Expr::Lit(value) => (four_state || value.is_known()) && !value.real,
        Expr::Real(_)
        | Expr::Hier(_)
        | Expr::Rising(_)
        | Expr::Falling(_)
        | Expr::Prev(_)
        | Expr::ToString { .. } => false,
        Expr::Call { name, args, shapes } => {
            if four_state
                && (super::expr::is_current_time_call(name, args)
                    || super::expr::is_random_call(name, args)
                    || super::expr::is_clog2_call(name, args)
                    || super::expr::is_urandom_range_call(name, args))
            {
                return shapes.is_empty() && args.iter().all(|a| exact_expr(flat, a));
            }
            let arg_real = |arg: &Expr| super::real::expr_is_real(flat, arg);
            let found = if four_state {
                super::funcall::lookup::resolve_call(flat, name, args, &arg_real).is_some()
            } else {
                super::funcall::find_function(flat, name, args, &arg_real).is_some()
            };
            shapes.is_empty() && found && args.iter().all(|arg| exact_expr(flat, arg))
        }
        Expr::Sig(sid) => non_real_signal(flat, *sid),
        Expr::SigAttr { sig, .. } => non_real_signal(flat, *sig),
        Expr::Un { e, .. }
        | Expr::Signed(e)
        | Expr::ToInt(e)
        | Expr::Resize { e, .. }
        | Expr::Stream { e, .. } => exact_expr(flat, e),
        Expr::Bin { l, r, .. } => exact_expr(flat, l) && exact_expr(flat, r),
        Expr::Cond { c, t, e } => exact_expr(flat, c) && exact_expr(flat, t) && exact_expr(flat, e),
        Expr::Concat(args) => args.iter().all(|e| exact_expr(flat, e)),
        Expr::Replicate { count, e } => exact_expr(flat, count) && exact_expr(flat, e),
        Expr::Sel { e, msb, lsb } => {
            exact_expr(flat, e) && exact_expr(flat, msb) && exact_expr(flat, lsb)
        }
        Expr::Idx { e, i } => exact_expr(flat, e) && exact_expr(flat, i),
    }
}

fn non_real_signal(flat: &Flat, sid: SigId) -> bool {
    flat.signals
        .get(sid as usize)
        .is_some_and(|signal| signal.kind != SigKind::Real)
}

fn check_independent(flat: &Flat, sid: SigId, rhs: &Expr) -> Result<(), String> {
    let pca = Pca::new(flat);
    let mut inputs = Vec::new();
    rhs.collect_sigs(&mut inputs);
    inputs.sort_unstable();
    inputs.dedup();
    let four_state = crate::commands::run_options().aot_4state;
    let externally_driven = !four_state
        && inputs.iter().any(|input| {
            flat.assigns
                .iter()
                .any(|assign| drives(&assign.lhs, *input))
                || pca.entries.iter().any(|entry| entry.sid == *input)
        });
    if externally_driven {
        return Err("procedural continuous assignment dependency".into());
    }
    let graph = dependency_graph(flat, &pca);
    let targets = inputs.into_iter().collect::<BTreeSet<_>>();
    if reaches(&graph, sid, &targets) {
        return Err("procedural continuous assignment dependency".into());
    }
    Ok(())
}

fn dependency_graph(flat: &Flat, pca: &Pca<'_>) -> Vec<Vec<SigId>> {
    let mut graph = vec![Vec::new(); flat.signals.len()];
    for assign in &flat.assigns {
        let mut reads = Vec::new();
        assign.rhs.collect_sigs(&mut reads);
        assign.lhs.collect_lvalue_reads(&mut reads);
        let mut writes = Vec::new();
        assign.lhs.collect_driven(&mut writes);
        add_edges(&mut graph, &reads, &writes);
    }
    for proc in &flat.procs {
        let mut reads = Vec::new();
        process_reads(proc, &mut reads);
        let mut writes = Vec::new();
        proc.body.collect_written(&mut writes);
        add_edges(&mut graph, &reads, &writes);
    }
    for entry in pca.entries.iter().filter(|entry| entry.active.is_some()) {
        let mut reads = Vec::new();
        entry.rhs.collect_sigs(&mut reads);
        add_edges(&mut graph, &reads, &[entry.sid]);
    }
    graph
}

fn process_reads(proc: &hdl_ir::elab::FlatProc, out: &mut Vec<SigId>) {
    if proc.kind == ProcKind::Always {
        match &proc.sens {
            Sens::All => proc.body.collect_read_sigs(out),
            Sens::List(edges) => edge_reads(edges, out),
        }
    }
    walk_stmt(&proc.body, &mut |stmt| match stmt {
        Stmt::Wait { sens, .. } => edge_reads(sens, out),
        Stmt::WaitUntil {
            cond,
            sens,
            timeout,
        } => {
            edge_reads(sens, out);
            if let Some(cond) = cond {
                cond.collect_sigs(out);
            }
            if let Some(timeout) = timeout {
                timeout.collect_sigs(out);
            }
        }
        _ => {}
    });
}

fn edge_reads(edges: &[hdl_ir::Edge], out: &mut Vec<SigId>) {
    for edge in edges {
        out.push(edge.sig);
        if let Some(iff) = &edge.iff {
            iff.collect_sigs(out);
        }
    }
}

fn add_edges(graph: &mut [Vec<SigId>], reads: &[SigId], writes: &[SigId]) {
    for &read in reads {
        for &write in writes {
            if let Some(edges) = graph.get_mut(read as usize) {
                edges.push(write);
            }
        }
    }
}

fn reaches(graph: &[Vec<SigId>], start: SigId, targets: &BTreeSet<SigId>) -> bool {
    let mut stack = vec![start];
    let mut seen = BTreeSet::new();
    while let Some(current) = stack.pop() {
        if targets.contains(&current) {
            return true;
        }
        if !seen.insert(current) {
            continue;
        }
        if let Some(edges) = graph.get(current as usize) {
            stack.extend(edges.iter().copied());
        }
    }
    false
}

fn collect_entries<'a>(stmt: &'a Stmt, out: &mut Vec<Entry<'a>>) {
    walk_stmt(stmt, &mut |stmt| {
        if let Stmt::ProcContAssign {
            lhs: Expr::Sig(sid),
            rhs,
        } = stmt
        {
            out.push(Entry {
                sid: *sid,
                rhs,
                active: None,
            });
        }
    });
}

pub(super) fn walk_stmt<'a>(stmt: &'a Stmt, f: &mut impl FnMut(&'a Stmt)) {
    f(stmt);
    match stmt {
        Stmt::Spanned { inner, .. } => walk_stmt(inner, f),
        Stmt::Block(stmts) => {
            for stmt in stmts {
                walk_stmt(stmt, f);
            }
        }
        Stmt::If { then, els, .. } => {
            walk_stmt(then, f);
            if let Some(stmt) = els {
                walk_stmt(stmt, f);
            }
        }
        Stmt::Case { items, default, .. } => {
            for (_, body) in items {
                walk_stmt(body, f);
            }
            if let Some(stmt) = default {
                walk_stmt(stmt, f);
            }
        }
        Stmt::Delay { stmt, .. }
        | Stmt::Wait { body: stmt, .. }
        | Stmt::Repeat { body: stmt, .. } => walk_stmt(stmt, f),
        Stmt::For {
            init, body, step, ..
        } => {
            walk_stmt(init, f);
            walk_stmt(body, f);
            walk_stmt(step, f);
        }
        _ => {}
    }
}

impl Codegen<'_> {
    pub(super) fn emit_pca_fields(&mut self) {
        if self.pca.is_empty() {
            return;
        }
        let n_sig = self.flat.signals.len();
        writeln!(self.out, "    pca_on: [bool; {n_sig}],").expect("write to String is infallible");
        let count = self.pca.dynamic_len();
        if count > 0 {
            writeln!(self.out, "    pca_active: [bool; {count}],")
                .expect("write to String is infallible");
        }
    }

    pub(super) fn emit_pca_ctor(&mut self) {
        if self.pca.is_empty() {
            return;
        }
        let n_sig = self.flat.signals.len();
        writeln!(self.out, "            pca_on: [false; {n_sig}],")
            .expect("write to String is infallible");
        let count = self.pca.dynamic_len();
        if count > 0 {
            writeln!(self.out, "            pca_active: [false; {count}],")
                .expect("write to String is infallible");
        }
    }

    pub(super) fn emit_pca_assign(&mut self, lhs: &Expr, rhs: &Expr, pad: &str) {
        if matches!(lhs, Expr::Idx { .. }) {
            self.emit_assign(lhs, rhs, false, pad);
            self.emit_pca_target_error(pad);
            return;
        }
        let Expr::Sig(sid) = lhs else {
            return;
        };
        let entry = self.pca.next();
        debug_assert_eq!(entry.map(|entry| entry.sid), Some(*sid));
        self.emit_pca_clear(*sid, pad);
        self.emit_assign(lhs, rhs, false, pad);
        if let Some(index) = entry.and_then(|entry| entry.active) {
            writeln!(self.out, "{pad}self.pca_active[{index}] = true;")
                .expect("write to String is infallible");
        }
        writeln!(self.out, "{pad}self.pca_on[{sid}] = true;")
            .expect("write to String is infallible");
    }

    fn emit_pca_target_error(&mut self, pad: &str) {
        self.uses_sva = true;
        let loc = self.current_loc.clone();
        let format = format!(
            "{loc}[error] error: procedural continuous assignment target must be a simple variable at t={{}}"
        );
        writeln!(
            self.out,
            "{pad}println!({format:?}, Self::hdl_time(self.time));"
        )
        .expect("write to String is infallible");
    }

    pub(super) fn emit_pca_deassign(&mut self, lhs: &Expr, pad: &str) {
        if matches!(lhs, Expr::Idx { .. }) {
            return;
        }
        let Expr::Sig(sid) = lhs else {
            return;
        };
        self.emit_pca_clear(*sid, pad);
    }

    fn emit_pca_clear(&mut self, sid: SigId, pad: &str) {
        let indices = self
            .pca
            .entries
            .iter()
            .filter(|entry| entry.sid == sid)
            .filter_map(|entry| entry.active)
            .collect::<Vec<_>>();
        for index in indices {
            writeln!(self.out, "{pad}self.pca_active[{index}] = false;")
                .expect("write to String is infallible");
        }
        if !self.pca.is_empty() {
            writeln!(self.out, "{pad}self.pca_on[{sid}] = false;")
                .expect("write to String is infallible");
        }
    }

    pub(super) fn emit_pca_eval(&mut self) {
        let entries = self
            .pca
            .entries
            .iter()
            .filter(|entry| entry.active.is_some())
            .copied()
            .collect::<Vec<_>>();
        for entry in entries {
            self.emit_pca_eval_entry(entry);
        }
    }

    fn emit_pca_eval_entry(&mut self, entry: Entry<'_>) {
        let Some(index) = entry.active else {
            return;
        };
        let rhs = self.gen_expr(entry.rhs);
        let width = self.sig_total_width(entry.sid);
        let value = if width < 128 {
            let mask = (1u128 << width) - 1;
            format!("({rhs}) & {mask}")
        } else {
            rhs
        };
        let sid = entry.sid;
        let condition = if self.aot_4state() {
            let x_code = self.gen_expr_x_masked(entry.rhs, width);
            format!("self.pca_active[{index}] && (self.sig[{sid}] != {value} || self.sig_x[{sid}] != ({x_code}))")
        } else {
            format!("self.pca_active[{index}] && self.sig[{sid}] != {value}")
        };
        writeln!(self.out, "        if {condition} {{").expect("write to String is infallible");
        self.emit_edge_capture(sid, "            ");
        writeln!(
            self.out,
            "            self.sig_prev[{sid}] = self.sig[{sid}];"
        )
        .expect("write to String is infallible");
        self.emit_sig_prev_x_snapshot(sid, "            ");
        writeln!(self.out, "            self.sig[{sid}] = {value};")
            .expect("write to String is infallible");
        self.emit_sig_x_write(sid, entry.rhs, width, "            ");
        writeln!(self.out, "            changed = true;").expect("write to String is infallible");
        writeln!(self.out, "        }}").expect("write to String is infallible");
    }

    /// Blocking write to a procedural-continuous-assign target: the
    /// kernel drops the write while any assign on the target is active.
    pub(super) fn emit_pca_blocking(&mut self, sid: SigId, rhs: &str, x_code: &str, pad: &str) {
        writeln!(self.out, "{pad}let pca_rhs = {rhs};").expect("write to String is infallible");
        let condition = if self.aot_4state() {
            format!("!self.pca_on[{sid}] && (self.sig[{sid}] != pca_rhs || self.sig_x[{sid}] != {x_code})")
        } else {
            format!("!self.pca_on[{sid}] && self.sig[{sid}] != pca_rhs")
        };
        writeln!(self.out, "{pad}if {condition} {{").expect("write to String is infallible");
        let inner = format!("{pad}    ");
        self.emit_edge_capture(sid, &inner);
        writeln!(self.out, "{inner}self.sig_prev[{sid}] = self.sig[{sid}];")
            .expect("write to String is infallible");
        self.emit_sig_prev_x_snapshot(sid, &inner);
        writeln!(self.out, "{inner}self.sig[{sid}] = pca_rhs;")
            .expect("write to String is infallible");
        if self.aot_4state() {
            writeln!(self.out, "{inner}self.sig_x[{sid}] = {x_code};")
                .expect("write to String is infallible");
        }
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    /// NBA application to a procedural-continuous-assign target: the
    /// pending write is dropped while any assign on the target is active.
    pub(super) fn emit_pca_nba(&mut self, sid: SigId, pad: &str) {
        writeln!(
            self.out,
            "{pad}if let Some(v) = self.sig_nba[{sid}].take() {{"
        )
        .expect("write to String is infallible");
        if self.aot_4state() {
            writeln!(self.out, "{pad}    let _ = self.sig_nba_x[{sid}].take();")
                .expect("write to String is infallible");
        }
        let inner = format!("{pad}    ");
        writeln!(self.out, "{inner}if !self.pca_on[{sid}] {{")
            .expect("write to String is infallible");
        let write_pad = format!("{inner}    ");
        writeln!(self.out, "{write_pad}if self.sig[{sid}] != v {{")
            .expect("write to String is infallible");
        let body = format!("{write_pad}    ");
        self.emit_edge_capture(sid, &body);
        writeln!(self.out, "{body}self.sig_prev[{sid}] = self.sig[{sid}];")
            .expect("write to String is infallible");
        self.emit_sig_prev_x_snapshot(sid, &body);
        writeln!(self.out, "{body}self.sig[{sid}] = v;").expect("write to String is infallible");
        if self.aot_4state() {
            writeln!(self.out, "{body}self.sig_x[{sid}] = 0;")
                .expect("write to String is infallible");
        }
        writeln!(self.out, "{write_pad}}}").expect("write to String is infallible");
        writeln!(self.out, "{inner}}}").expect("write to String is infallible");
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }
}
