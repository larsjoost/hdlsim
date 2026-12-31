//! Guarded whole-signal `force`/`release` checks and emission.

use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::value::BinOp;
use hdl_ir::{Expr, ProcKind, SigId, Stmt};
use std::collections::BTreeSet;
use std::fmt::Write as _;

pub(super) fn collect_targets(flat: &Flat) -> Vec<SigId> {
    let mut targets = BTreeSet::new();
    for proc in &flat.procs {
        walk_stmt(&proc.body, &mut |stmt| {
            if let Stmt::SysCall { name, args, .. } = stmt {
                if is_force(name) {
                    if let Some(Expr::Sig(sid)) = args.first() {
                        targets.insert(*sid);
                    }
                }
            }
        });
    }
    targets.into_iter().collect()
}

pub(super) fn check_flat(flat: &Flat) -> Result<(), String> {
    if crate::commands::run_options().aot_4state {
        return Ok(());
    }
    let targets = collect_targets(flat);
    for proc in &flat.procs {
        let mut result = Ok(());
        walk_stmt(&proc.body, &mut |stmt| {
            if result.is_err() {
                return;
            }
            result = match stmt {
                Stmt::SysCall { name, args, .. } if is_force(name) => check_call(flat, name, args),
                Stmt::Assign { lhs, rhs, .. } => check_whole_write(lhs, rhs, &targets),
                Stmt::AssignDelayed { lhs, .. } => reject_target_write(lhs, &targets),
                Stmt::ProcContAssign { lhs, .. } | Stmt::Deassign { lhs } => {
                    check_overlay_write(flat, lhs, &targets)
                }
                _ => Ok(()),
            };
        });
        result?;
    }
    for assign in &flat.assigns {
        let mut sigs = Vec::new();
        super::lhs::lhs_sig_ids(&assign.lhs, &mut sigs);
        if sigs.iter().any(|sid| targets.contains(sid)) && !matches!(assign.lhs, Expr::Sig(_)) {
            return Err("force/release partial write".into());
        }
    }
    Ok(())
}

fn check_call(flat: &Flat, name: &str, args: &[Expr]) -> Result<(), String> {
    let expected = if name == "force" { 2 } else { 1 };
    if args.len() != expected {
        return Err("force/release arguments".into());
    }
    let Some(Expr::Sig(sid)) = args.first() else {
        return Err("force/release target".into());
    };
    let sig = flat
        .signals
        .get(*sid as usize)
        .ok_or_else(|| "force/release target".to_string())?;
    if sig.width == 0
        || sig.mem.is_some()
        || sig.res_fn.is_some()
        || matches!(sig.kind, hdl_ir::SigKind::Input | hdl_ir::SigKind::Inout)
        || super::wide::is_wide(flat, *sid)
    {
        return Err("force/release storage".into());
    }
    if super::pca::has_any_target(flat, *sid) && !supported_constant_net_overlay(flat, *sid) {
        return Err("force/release unsupported write".into());
    }
    if name == "force" {
        if contains_divrem(&args[1]) {
            return Err("force/release faulting expression".into());
        }
        if super::expr::expr_width(flat, &args[1]) != sig.width.max(1) {
            return Err("force/release width".into());
        }
    }
    Ok(())
}

fn check_whole_write(lhs: &Expr, rhs: &Expr, targets: &[SigId]) -> Result<(), String> {
    if !lhs_has_target(lhs, targets) {
        return Ok(());
    }
    match lhs {
        Expr::Sig(sid) if targets.contains(sid) && !contains_divrem(rhs) => Ok(()),
        Expr::Sig(sid) if targets.contains(sid) => Err("force/release faulting expression".into()),
        _ => Err("force/release partial write".into()),
    }
}

fn check_overlay_write(flat: &Flat, lhs: &Expr, targets: &[SigId]) -> Result<(), String> {
    if !lhs_has_target(lhs, targets) {
        return Ok(());
    }
    match lhs {
        Expr::Sig(sid) if targets.contains(sid) && supported_constant_net_overlay(flat, *sid) => {
            Ok(())
        }
        Expr::Sig(_) => Err("force/release unsupported write".into()),
        _ => Err("force/release partial write".into()),
    }
}

#[derive(Default)]
struct OverlayScan {
    found: bool,
    forced: bool,
    force_seen: bool,
    supported: bool,
    pid: Option<usize>,
}

impl OverlayScan {
    fn new() -> Self {
        Self {
            supported: true,
            ..Self::default()
        }
    }

    fn observe(&mut self, pid: usize, stmt: &Stmt, sid: SigId) {
        match stmt {
            Stmt::ProcContAssign { lhs, rhs }
                if lhs_has_target(lhs, std::slice::from_ref(&sid)) =>
            {
                self.found = true;
                self.observe_overlay(pid, lhs);
                self.supported &= super::pca::constant_literal(rhs);
            }
            Stmt::Deassign { lhs } if lhs_has_target(lhs, std::slice::from_ref(&sid)) => {
                self.observe_overlay(pid, lhs);
            }
            Stmt::SysCall { name, args, .. }
                if is_force(name)
                    && matches!(args.first(), Some(Expr::Sig(target)) if *target == sid) =>
            {
                self.forced = true;
                self.supported &= self.pid.is_none_or(|owner| owner == pid);
                self.force_seen = true;
            }
            _ => {}
        }
    }

    fn observe_nested(&mut self, pid: usize, stmt: &Stmt, sid: SigId, straight: bool) {
        if overlay_statement(stmt, sid) {
            self.supported &= straight;
            self.observe(pid, stmt, sid);
        }
    }

    fn observe_overlay(&mut self, pid: usize, lhs: &Expr) {
        self.supported &= !self.force_seen
            && self.pid.is_none_or(|owner| owner == pid)
            && matches!(lhs, Expr::Sig(_));
        self.pid = Some(pid);
    }

    fn is_supported(&self) -> bool {
        self.found && self.forced && self.supported && self.pid.is_some()
    }
}

fn supported_constant_net_overlay(flat: &Flat, sid: SigId) -> bool {
    if !flat
        .assigns
        .iter()
        .any(|assign| matches!(&assign.lhs, Expr::Sig(target) if *target == sid))
    {
        return false;
    }
    let mut scan = OverlayScan::new();
    for (pid, proc) in flat.procs.iter().enumerate() {
        let straight = proc.kind == ProcKind::Initial;
        scan_overlay_stmt(&mut scan, pid, &proc.body, sid, straight);
    }
    scan.is_supported()
}

fn overlay_statement(stmt: &Stmt, sid: SigId) -> bool {
    match stmt {
        Stmt::ProcContAssign { lhs, .. } | Stmt::Deassign { lhs } => {
            lhs_has_target(lhs, std::slice::from_ref(&sid))
        }
        Stmt::SysCall { name, args, .. } => {
            is_force(name) && matches!(args.first(), Some(Expr::Sig(target)) if *target == sid)
        }
        _ => false,
    }
}

fn scan_overlay_stmt(scan: &mut OverlayScan, pid: usize, stmt: &Stmt, sid: SigId, straight: bool) {
    scan.observe_nested(pid, stmt, sid, straight);
    match stmt {
        Stmt::Spanned { inner, .. } => scan_overlay_stmt(scan, pid, inner, sid, straight),
        Stmt::Block(stmts) => {
            for stmt in stmts {
                scan_overlay_stmt(scan, pid, stmt, sid, straight);
            }
        }
        Stmt::Delay { stmt, .. } | Stmt::Wait { body: stmt, .. } => {
            scan_overlay_stmt(scan, pid, stmt, sid, straight);
        }
        Stmt::If { then, els, .. } => {
            scan_overlay_stmt(scan, pid, then, sid, false);
            if let Some(stmt) = els {
                scan_overlay_stmt(scan, pid, stmt, sid, false);
            }
        }
        Stmt::Case { items, default, .. } => {
            for (_, body) in items {
                scan_overlay_stmt(scan, pid, body, sid, false);
            }
            if let Some(stmt) = default {
                scan_overlay_stmt(scan, pid, stmt, sid, false);
            }
        }
        Stmt::For {
            init, body, step, ..
        } => {
            scan_overlay_stmt(scan, pid, init, sid, false);
            scan_overlay_stmt(scan, pid, body, sid, false);
            scan_overlay_stmt(scan, pid, step, sid, false);
        }
        Stmt::Repeat { body, .. } => scan_overlay_stmt(scan, pid, body, sid, false),
        _ => {}
    }
}

fn contains_divrem(expr: &Expr) -> bool {
    match expr {
        Expr::Bin { op, l, r } => {
            matches!(op, BinOp::Div | BinOp::Mod | BinOp::Rem)
                || contains_divrem(l)
                || contains_divrem(r)
        }
        Expr::Un { e, .. }
        | Expr::Signed(e)
        | Expr::ToInt(e)
        | Expr::Resize { e, .. }
        | Expr::Stream { e, .. }
        | Expr::Rising(e)
        | Expr::Falling(e)
        | Expr::Prev(e)
        | Expr::ToString { e, .. } => contains_divrem(e),
        Expr::Cond { c, t, e } => contains_divrem(c) || contains_divrem(t) || contains_divrem(e),
        Expr::Call { args, .. } | Expr::Concat(args) => args.iter().any(contains_divrem),
        Expr::Sel { e, msb, lsb } => {
            contains_divrem(e) || contains_divrem(msb) || contains_divrem(lsb)
        }
        Expr::Idx { e, i } | Expr::Replicate { count: i, e } => {
            contains_divrem(e) || contains_divrem(i)
        }
        _ => false,
    }
}

fn reject_target_write(lhs: &Expr, targets: &[SigId]) -> Result<(), String> {
    if lhs_has_target(lhs, targets) {
        Err("force/release unsupported write".into())
    } else {
        Ok(())
    }
}

fn lhs_has_target(lhs: &Expr, targets: &[SigId]) -> bool {
    let mut signals = Vec::new();
    super::lhs::lhs_sig_ids(lhs, &mut signals);
    signals.iter().any(|sid| targets.contains(sid))
}

fn is_force(name: &str) -> bool {
    matches!(name, "force" | "release")
}

impl Codegen<'_> {
    pub(super) fn emit_force_fields(&mut self, n_sig: usize) {
        if self.force_sigs.is_empty() {
            return;
        }
        let ty = self.ty;
        writeln!(self.out, "    forced: [Option<{ty}>; {n_sig}],")
            .expect("write to String is infallible");
    }

    pub(super) fn emit_force_ctor(&mut self, n_sig: usize) {
        if self.force_sigs.is_empty() {
            return;
        }
        writeln!(self.out, "            forced: [None; {n_sig}],")
            .expect("write to String is infallible");
    }

    pub(super) fn emit_assign_prev_field(&mut self) {
        if !self.assign_prev {
            return;
        }
        let ty = self.ty;
        let n = self.flat.assigns.len();
        writeln!(self.out, "    assign_prev: [{ty}; {n}],").expect("write to String is infallible");
        writeln!(self.out, "    assign_prev_valid: [bool; {n}],")
            .expect("write to String is infallible");
    }

    pub(super) fn emit_assign_prev_ctor(&mut self) {
        if !self.assign_prev {
            return;
        }
        let n = self.flat.assigns.len();
        writeln!(self.out, "            assign_prev: [0; {n}],")
            .expect("write to String is infallible");
        writeln!(self.out, "            assign_prev_valid: [false; {n}],")
            .expect("write to String is infallible");
    }

    pub(super) fn emit_force_release(&mut self, name: &str, args: &[Expr], pad: &str) {
        let sid = match args.first() {
            Some(Expr::Sig(sid)) => *sid,
            _ => unreachable!("force target validated by check_caps"),
        };
        if name == "release" {
            writeln!(self.out, "{pad}self.forced[{sid}] = None;")
                .expect("write to String is infallible");
            return;
        }
        let rhs = args.get(1).expect("force RHS validated by check_caps");
        let rhs = self.gen_expr(rhs);
        let value = self.force_rhs(sid, &rhs);
        writeln!(self.out, "{pad}let force_value = {value};")
            .expect("write to String is infallible");
        writeln!(self.out, "{pad}self.forced[{sid}] = Some(force_value);")
            .expect("write to String is infallible");
        self.emit_force_write(sid, "force_value", pad);
    }

    pub(super) fn emit_forced_blocking(&mut self, sid: SigId, rhs: &str, pad: &str) {
        writeln!(self.out, "{pad}let forced_rhs = {rhs};").expect("write to String is infallible");
        writeln!(self.out, "{pad}if self.forced[{sid}].is_none() {{")
            .expect("write to String is infallible");
        let inner = format!("{pad}    ");
        self.emit_force_write(sid, "forced_rhs", &inner);
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    pub(super) fn emit_forced_nba(&mut self, sid: SigId, pad: &str) {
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
        writeln!(self.out, "{inner}if self.forced[{sid}].is_none() {{")
            .expect("write to String is infallible");
        let write_pad = format!("{inner}    ");
        self.emit_force_write(sid, "v", &write_pad);
        writeln!(self.out, "{inner}}}").expect("write to String is infallible");
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    fn emit_force_write(&mut self, sid: SigId, value: &str, pad: &str) {
        writeln!(self.out, "{pad}if self.sig[{sid}] != {value} {{")
            .expect("write to String is infallible");
        let inner = format!("{pad}    ");
        self.emit_edge_capture(sid, &inner);
        writeln!(self.out, "{inner}self.sig_prev[{sid}] = self.sig[{sid}];")
            .expect("write to String is infallible");
        self.emit_sig_prev_x_snapshot(sid, &inner);
        writeln!(self.out, "{inner}self.sig[{sid}] = {value};")
            .expect("write to String is infallible");
        if self.aot_4state() {
            writeln!(self.out, "{inner}self.sig_x[{sid}] = 0;")
                .expect("write to String is infallible");
        }
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    fn force_rhs(&self, sid: SigId, rhs: &str) -> String {
        let width = self.sig_total_width(sid);
        if width >= 128 {
            return rhs.to_string();
        }
        let mask = (1u128 << width) - 1;
        format!("({rhs}) & {mask}{}", self.ty)
    }
}

fn walk_stmt<'a>(stmt: &'a Stmt, f: &mut impl FnMut(&'a Stmt)) {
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

#[cfg(test)]
mod tests {
    use super::OverlayScan;
    use hdl_ir::{Expr, Stmt, Value};

    fn literal() -> Expr {
        Expr::Lit(Value::from_u64(8, 0xaa))
    }

    fn pca(lhs: Expr, rhs: Expr) -> Stmt {
        Stmt::ProcContAssign { lhs, rhs }
    }

    fn force() -> Stmt {
        Stmt::SysCall {
            name: "force".into(),
            args: vec![Expr::Sig(1), literal()],
            shapes: Vec::new(),
        }
    }

    #[test]
    fn accepts_constant_overlay_before_force() {
        let mut scan = OverlayScan::new();
        scan.observe(0, &pca(Expr::Sig(1), literal()), 1);
        scan.observe(0, &Stmt::Deassign { lhs: Expr::Sig(1) }, 1);
        scan.observe(0, &force(), 1);
        assert!(scan.is_supported());
    }

    #[test]
    fn rejects_overlay_after_force() {
        let mut scan = OverlayScan::new();
        scan.observe(0, &force(), 1);
        scan.observe(0, &pca(Expr::Sig(1), literal()), 1);
        assert!(!scan.is_supported());
    }

    #[test]
    fn rejects_dynamic_overlay() {
        let mut scan = OverlayScan::new();
        scan.observe(0, &pca(Expr::Sig(1), Expr::Sig(2)), 1);
        scan.observe(0, &force(), 1);
        assert!(!scan.is_supported());
    }

    #[test]
    fn rejects_partial_overlay() {
        let lhs = Expr::Idx {
            e: Box::new(Expr::Sig(1)),
            i: Box::new(literal()),
        };
        let mut scan = OverlayScan::new();
        scan.observe(0, &pca(lhs, literal()), 1);
        scan.observe(0, &force(), 1);
        assert!(!scan.is_supported());
    }

    #[test]
    fn rejects_control_flow_overlay() {
        let mut scan = OverlayScan::new();
        scan.observe_nested(0, &pca(Expr::Sig(1), literal()), 1, false);
        scan.observe(0, &force(), 1);
        assert!(!scan.is_supported());
    }

    #[test]
    fn rejects_cross_process_overlay() {
        let mut scan = OverlayScan::new();
        scan.observe(0, &pca(Expr::Sig(1), literal()), 1);
        scan.observe(1, &force(), 1);
        assert!(!scan.is_supported());
    }
}
