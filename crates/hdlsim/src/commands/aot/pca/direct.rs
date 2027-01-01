//! Restricted volatile PCA support for direct RNG builtins.

use super::super::codegen::Codegen;
use super::super::expr;
use super::Entry;
use hdl_ir::elab::Flat;
use hdl_ir::{Expr, ProcKind, Stmt};
use std::fmt::Write as _;

pub(super) fn admit_flat(flat: &Flat) -> bool {
    let mut entries = Vec::new();
    for proc in &flat.procs {
        super::collect_entries(&proc.body, &mut entries);
    }
    admit(flat, &entries)
}

pub(super) fn admit(flat: &Flat, entries: &[Entry<'_>]) -> bool {
    if entries.is_empty()
        || !entries.iter().all(|entry| exact_rhs(entry.rhs))
        || !flat.assigns.is_empty()
        || flat.procs.len() != 1
    {
        return false;
    }
    let proc = &flat.procs[0];
    proc.kind == ProcKind::Initial && straight_line(&proc.body)
}

pub(super) fn exact_rhs(rhs: &Expr) -> bool {
    let Expr::Call { name, args, shapes } = rhs else {
        return false;
    };
    if !shapes.is_empty() {
        return false;
    }
    if expr::is_random_call(name, args) {
        return true;
    }
    expr::is_urandom_range_call(name, args)
        && urandom_bounds(args)
            .is_some_and(|(lo, hi)| hi >= lo || crate::commands::run_options().aot_4state)
}

fn urandom_bounds(args: &[Expr]) -> Option<(i64, i64)> {
    match args {
        [hi] => Some((0, literal_bound(hi)?)),
        [lo, hi] => Some((literal_bound(lo)?, literal_bound(hi)?)),
        _ => None,
    }
}

fn invalid_urandom_range(rhs: &Expr) -> bool {
    let Expr::Call { name, args, shapes } = rhs else {
        return false;
    };
    shapes.is_empty()
        && expr::is_urandom_range_call(name, args)
        && urandom_bounds(args).is_some_and(|(lo, hi)| hi < lo)
}

fn literal_bound(arg: &Expr) -> Option<i64> {
    let Expr::Lit(value) = arg else {
        return None;
    };
    if !value.is_known() || value.real {
        return None;
    }
    Some(value.to_u64()? as i64)
}

fn straight_line(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Block(stmts) => stmts.iter().all(straight_line),
        Stmt::Spanned { inner, .. } | Stmt::Delay { stmt: inner, .. } => straight_line(inner),
        Stmt::ProcContAssign {
            lhs: Expr::Sig(_),
            rhs,
        } => exact_rhs(rhs),
        Stmt::Deassign {
            lhs: Expr::Sig(_), ..
        }
        | Stmt::Null => true,
        Stmt::SysCall { name, args, shapes } => {
            shapes.is_empty()
                && allowed_syscall(name)
                && args
                    .iter()
                    .all(|arg| matches!(arg, Expr::Lit(_) | Expr::Sig(_)))
        }
        _ => false,
    }
}

fn allowed_syscall(name: &str) -> bool {
    ["display", "write", "finish"]
        .iter()
        .any(|allowed| name.eq_ignore_ascii_case(allowed))
}

impl Codegen<'_> {
    pub(in super::super) fn emit_direct_volatile_registration_x(
        &mut self,
        lhs: &Expr,
        rhs: &Expr,
        pad: &str,
    ) {
        if !self.pca.has_direct_volatile() || !self.aot_4state() || !invalid_urandom_range(rhs) {
            return;
        }
        let Expr::Sig(sid) = lhs else {
            return;
        };
        let width = self.sig_total_width(*sid);
        let x_mask = self.direct_volatile_x_mask(rhs, width);
        writeln!(self.out, "{pad}self.sig_x[{sid}] = {x_mask};")
            .expect("write to String is infallible");
    }

    fn direct_volatile_x_mask(&self, rhs: &Expr, width: usize) -> String {
        let ty = self.ty;
        if self.aot_4state() && invalid_urandom_range(rhs) {
            if width >= 128 {
                format!("{ty}::MAX")
            } else {
                format!("{}{ty}", (1u128 << width) - 1)
            }
        } else {
            format!("0{ty}")
        }
    }

    pub(in super::super) fn emit_direct_volatile_eval_entry(&mut self, entry: Entry<'_>) {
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
        let x_mask = self.direct_volatile_x_mask(entry.rhs, width);
        writeln!(self.out, "        if self.pca_active[{index}] {{")
            .expect("write to String is infallible");
        writeln!(self.out, "            let pca_value = {value};")
            .expect("write to String is infallible");
        let condition = if self.aot_4state() {
            format!("self.sig[{sid}] != pca_value || self.sig_x[{sid}] != ({x_mask})")
        } else {
            format!("self.sig[{sid}] != pca_value")
        };
        writeln!(self.out, "            if {condition} {{").expect("write to String is infallible");
        self.emit_direct_volatile_update(sid, &x_mask);
        writeln!(self.out, "            }}").expect("write to String is infallible");
        writeln!(self.out, "        }}").expect("write to String is infallible");
    }

    fn emit_direct_volatile_update(&mut self, sid: u32, x_mask: &str) {
        self.emit_edge_capture(sid, "                ");
        writeln!(
            self.out,
            "                self.sig_prev[{sid}] = self.sig[{sid}];"
        )
        .expect("write to String is infallible");
        self.emit_sig_prev_x_snapshot(sid, "                ");
        writeln!(self.out, "                self.sig[{sid}] = pca_value;")
            .expect("write to String is infallible");
        if self.aot_4state() {
            writeln!(self.out, "                self.sig_x[{sid}] = {x_mask};")
                .expect("write to String is infallible");
        }
        writeln!(self.out, "                changed = true;")
            .expect("write to String is infallible");
    }

    fn emit_direct_volatile_report_hint(&mut self, pad: &str) {
        let hint = crate::commands::internal_error_report_hint();
        writeln!(self.out, "{pad}        eprintln!({hint:?});")
            .expect("write to String is infallible");
    }

    pub(in super::super) fn emit_direct_volatile_assigns(&mut self, pad: &str) {
        writeln!(self.out, "{pad}loop {{").expect("write to String is infallible");
        writeln!(self.out, "{pad}    let mut any = false;").expect("write to String is infallible");
        writeln!(self.out, "{pad}    let mut settled = false;")
            .expect("write to String is infallible");
        writeln!(self.out, "{pad}    for _ in 0..10000 {{").expect("write to String is infallible");
        writeln!(
            self.out,
            "{pad}        if self.eval_assigns() {{ any = true; }} else {{ settled = true; break; }}"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "{pad}    }}").expect("write to String is infallible");
        writeln!(self.out, "{pad}    if !settled {{").expect("write to String is infallible");
        writeln!(
            self.out,
            "{pad}        println!(\"[error] error: combinational loop detected at t={{}} — continuous assignments never settle (a signal's value feeds back into its own RHS with no clock in between); simulation stopped\", Self::hdl_time(self.time));"
        )
        .expect("write to String is infallible");
        self.emit_direct_volatile_report_hint(pad);
        writeln!(self.out, "{pad}        self.exit_code = 1;")
            .expect("write to String is infallible");
        writeln!(self.out, "{pad}        return false;").expect("write to String is infallible");
        writeln!(self.out, "{pad}    }}").expect("write to String is infallible");
        writeln!(self.out, "{pad}    if !any {{ break; }}").expect("write to String is infallible");
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }
}
