//! Delayed transport and inertial assignments with event-queue support.

use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::{Expr, SigId, Stmt};
use std::collections::BTreeSet;
use std::fmt::Write as _;

pub(super) fn check_stmt(flat: &Flat, lhs: &Expr, rhs: &Expr, delay: &Expr) -> Result<(), String> {
    if super::expr::const_eval(delay).is_some_and(|t| t > u128::from(u64::MAX)) {
        return Err("delayed assignment delay too large".into());
    }
    let Expr::Sig(sid) = lhs else {
        return Err("delayed assignment lhs".into());
    };
    let signal = flat
        .signals
        .get(*sid as usize)
        .ok_or_else(|| "delayed assignment signal id".to_string())?;
    if signal.mem.is_some() || super::wide::is_wide(flat, *sid) {
        return Err("delayed assignment on unsupported storage".into());
    }
    super::check::check_lhs(flat, lhs)?;
    super::check::check_expr(flat, rhs)?;
    super::check::check_expr(flat, delay)
}

pub(super) fn check_process(flat: &Flat, pid: usize, body: &Stmt) -> Result<(), String> {
    let mut targets = BTreeSet::new();
    walk_stmt(body, &mut |s| {
        if let Stmt::AssignDelayed {
            lhs: Expr::Sig(sid),
            ..
        } = s
        {
            targets.insert(*sid);
        }
    });
    for sid in targets {
        if multi_driver(flat, pid, sid) {
            return Err(format!(
                "delayed assignment on multi-driven signal '{}'",
                flat.signals[sid as usize].name
            ));
        }
    }
    Ok(())
}

fn multi_driver(flat: &Flat, pid: usize, sid: SigId) -> bool {
    for (other, proc) in flat.procs.iter().enumerate() {
        if other == pid {
            continue;
        }
        let mut driven = Vec::new();
        proc.body.collect_driven(&mut driven);
        if driven.contains(&sid) {
            return true;
        }
    }
    flat.assigns.iter().any(|a| {
        let mut driven = Vec::new();
        a.lhs.collect_driven(&mut driven);
        driven.contains(&sid)
    })
}

pub(super) fn has_delayed(flat: &Flat) -> bool {
    flat.procs.iter().any(|proc| has_delayed_stmt(&proc.body))
}

fn has_delayed_stmt(body: &Stmt) -> bool {
    let mut found = false;
    walk_stmt(body, &mut |s| {
        if let Stmt::AssignDelayed { delay, .. } = s {
            found |= super::expr::const_eval(delay).is_none_or(|t| t > 0);
        }
    });
    found
}

fn walk_stmt(s: &Stmt, f: &mut impl FnMut(&Stmt)) {
    f(s);
    match s {
        Stmt::Spanned { inner, .. } => walk_stmt(inner, f),
        Stmt::Block(ss) => {
            for s in ss {
                walk_stmt(s, f);
            }
        }
        Stmt::If { then, els, .. } => {
            walk_stmt(then, f);
            if let Some(e) = els {
                walk_stmt(e, f);
            }
        }
        Stmt::Case { items, default, .. } => {
            for (_, body) in items {
                walk_stmt(body, f);
            }
            if let Some(d) = default {
                walk_stmt(d, f);
            }
        }
        Stmt::Delay { stmt, .. } => walk_stmt(stmt, f),
        Stmt::Wait { body, .. } | Stmt::Repeat { body, .. } => walk_stmt(body, f),
        Stmt::For {
            init, step, body, ..
        } => {
            walk_stmt(init, f);
            walk_stmt(step, f);
            walk_stmt(body, f);
        }
        _ => {}
    }
}

impl Codegen<'_> {
    pub(super) fn emit_event_types(&mut self) {
        let ty = self.ty;
        writeln!(self.out, "#[derive(Clone, Copy, PartialEq)]")
            .expect("write to String is infallible");
        if self.has_wait_until {
            writeln!(self.out, "#[repr(u8)]").expect("write to String is infallible");
            writeln!(self.out, "enum WaitState {{").expect("write to String is infallible");
            writeln!(self.out, "    Idle,").expect("write to String is infallible");
            writeln!(self.out, "    Parked,").expect("write to String is infallible");
            writeln!(self.out, "    Timeout,").expect("write to String is infallible");
            writeln!(self.out, "}}").expect("write to String is infallible");
        }
        writeln!(self.out, "enum Event {{").expect("write to String is infallible");
        writeln!(self.out, "    Resume(usize),").expect("write to String is infallible");
        if self.has_wait_until {
            writeln!(self.out, "    WaitTimeout {{ pid: usize, gen: u64 }},")
                .expect("write to String is infallible");
        }
        if self.has_delayed {
            writeln!(self.out, "    Assign(usize, {ty}),").expect("write to String is infallible");
        }
        writeln!(self.out, "}}").expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }

    pub(super) fn emit_delayed_assign(
        &mut self,
        lhs: &Expr,
        rhs: &Expr,
        delay: &Expr,
        transport: bool,
        pad: &str,
    ) {
        let Expr::Sig(sid) = lhs else {
            unreachable!("delayed assignment lhs rejected by check_caps")
        };
        let value = self.delayed_value(*sid, rhs);
        if let Some(t) = super::expr::const_eval(delay) {
            self.emit_constant_delayed(*sid, &value, t, transport, pad);
        } else {
            self.emit_dynamic_delayed(*sid, &value, delay, transport, pad);
        }
    }

    fn delayed_value(&self, sid: SigId, rhs: &Expr) -> String {
        let rhs_code = self.gen_expr(rhs);
        let width = self.sig_total_width(sid);
        if width < 128 {
            let mask = (1u128 << width) - 1;
            format!("({rhs_code}) & {mask}")
        } else {
            rhs_code
        }
    }

    fn emit_constant_delayed(
        &mut self,
        sid: SigId,
        value: &str,
        t: u128,
        transport: bool,
        pad: &str,
    ) {
        let reject = if transport { 0 } else { t };
        if t == 0 {
            writeln!(self.out, "{pad}self.sig_nba[{sid}] = Some({value});")
                .expect("write to String is infallible");
        } else {
            writeln!(
                self.out,
                "{pad}self.schedule_delayed({sid}, {value}, self.time + {t}, {reject});"
            )
            .expect("write to String is infallible");
        }
    }

    fn emit_dynamic_delayed(
        &mut self,
        sid: SigId,
        value: &str,
        delay: &Expr,
        transport: bool,
        pad: &str,
    ) {
        let delay_code = self.gen_expr(delay);
        let reject = if transport { "0" } else { "delayed_time" };
        writeln!(self.out, "{pad}{{").expect("write to String is infallible");
        writeln!(self.out, "{pad}    let delayed_value = {value};")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "{pad}    let delayed_time = ({delay_code}) as u64;"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "{pad}    if delayed_time == 0 {{")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "{pad}        self.sig_nba[{sid}] = Some(delayed_value);"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "{pad}    }} else {{").expect("write to String is infallible");
        writeln!(
            self.out,
            "{pad}        self.schedule_delayed({sid}, delayed_value, self.time + delayed_time, {reject});"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "{pad}    }}").expect("write to String is infallible");
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    pub(super) fn emit_delayed_helper(&mut self) {
        if !self.has_delayed {
            return;
        }
        let ty = self.ty;
        writeln!(self.out, "impl Sim {{").expect("write to String is infallible");
        writeln!(
            self.out,
            "    fn schedule_delayed(&mut self, sid: usize, value: {ty}, wake: u64, reject: u64) {{"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "        let start = wake.saturating_sub(reject);")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "        for (_t, events) in self.events.range_mut(start..) {{"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "            events.retain(|event| !matches!(event, Event::Assign(s, _) if *s == sid));"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "        }}").expect("write to String is infallible");
        writeln!(
            self.out,
            "        self.events.entry(wake).or_default().push(Event::Assign(sid, value));"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "    }}").expect("write to String is infallible");
        writeln!(self.out, "}}").expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }

    pub(super) fn emit_delayed_event(&mut self) {
        writeln!(
            self.out,
            "                                Event::Assign(sid, value) => {{"
        )
        .expect("write to String is infallible");
        self.emit_edge_capture_dynamic_if("value", "                                    ");
        writeln!(
            self.out,
            "                                    self.sig_prev[sid] = self.sig[sid];"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "                                    self.sig[sid] = value;"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "                                }}")
            .expect("write to String is infallible");
    }
}
