//! Delayed transport and inertial assignments with event-queue support.

use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::{Expr, Sens, SigId, Stmt};
use std::fmt::Write as _;

pub(super) fn check_stmt(flat: &Flat, lhs: &Expr, rhs: &Expr, delay: &Expr) -> Result<(), String> {
    if super::expr::const_eval(delay).is_some_and(|t| t > u128::from(u64::MAX)) {
        return Err("delayed assignment delay too large".into());
    }
    let sid = match lhs {
        Expr::Sig(sid) => *sid,
        Expr::Sel { e, .. } | Expr::Idx { e, .. } => match e.as_ref() {
            Expr::Sig(sid) => *sid,
            _ => return Err("delayed assignment lhs".into()),
        },
        _ => return Err("delayed assignment lhs".into()),
    };
    flat.signals
        .get(sid as usize)
        .ok_or_else(|| "delayed assignment signal id".to_string())?;
    if super::wide::is_wide(flat, sid) {
        return Err("delayed assignment on unsupported storage".into());
    }
    check_memory_target(flat, lhs, sid)?;
    super::check::check_lhs(flat, lhs)?;
    super::check::check_expr(flat, rhs)?;
    super::funcall::wide::check_narrow_expr(flat, delay)
}

fn check_memory_target(flat: &Flat, lhs: &Expr, sid: SigId) -> Result<(), String> {
    let supported = match lhs {
        Expr::Sig(_) => super::const_mem::is_rw_mem(flat, sid),
        Expr::Idx { .. } => {
            super::const_mem::is_rw_mem(flat, sid)
                && (memory_element_bounds(flat, lhs, sid).is_some()
                    || crate::commands::run_options().aot_4state)
        }
        _ => memory_element_bounds(flat, lhs, sid).is_some(),
    };
    if flat.signals[sid as usize].mem.is_some() && (!supported || memory_sensitive(flat, sid)) {
        return Err("delayed assignment on unsupported storage".into());
    }
    Ok(())
}

fn whole_memory_target(flat: &Flat, lhs: &Expr) -> Option<SigId> {
    let Expr::Sig(sid) = lhs else {
        return None;
    };
    super::const_mem::is_rw_mem(flat, *sid).then_some(*sid)
}

fn memory_element_bounds(flat: &Flat, lhs: &Expr, sid: SigId) -> Option<(u128, u128)> {
    if !super::const_mem::is_rw_mem(flat, sid) {
        return None;
    }
    let Expr::Idx { i, .. } = lhs else {
        return None;
    };
    let index = super::expr::const_eval(i)?;
    let signal = flat.signals.get(sid as usize)?;
    let depth = signal.mem?;
    if index >= depth as u128 {
        return None;
    }
    let elem_width = signal.width.max(1) as u128;
    let offset = (depth as u128 - 1 - index) * elem_width;
    Some((offset + elem_width - 1, offset))
}

fn memory_sensitive(flat: &Flat, sid: SigId) -> bool {
    flat.procs.iter().any(|proc| {
        let declared = match &proc.sens {
            Sens::All => true,
            Sens::List(edges) => edges.iter().any(|edge| edge.sig == sid),
        };
        if declared {
            return true;
        }
        let mut found = false;
        walk_stmt(&proc.body, &mut |s| {
            if let Stmt::Wait { sens, .. } | Stmt::WaitUntil { sens, .. } = s {
                found |= sens.iter().any(|edge| edge.sig == sid);
            }
        });
        found
    })
}

pub(super) fn check_process(flat: &Flat, pid: usize, body: &Stmt) -> Result<(), String> {
    let mut targets = Vec::new();
    walk_stmt(body, &mut |s| {
        if let Stmt::AssignDelayed { lhs, .. } = s {
            super::driven_bits::expr_driven_ranges(flat, lhs, &mut targets);
        }
    });
    for target in &targets {
        if multi_driver_overlap(flat, pid, target) {
            return Err(format!(
                "delayed assignment on multi-driven signal '{}'",
                flat.signals[target.0 as usize].name
            ));
        }
    }
    Ok(())
}

fn multi_driver_overlap(flat: &Flat, pid: usize, target: &(SigId, u32, u32)) -> bool {
    for (other, proc) in flat.procs.iter().enumerate() {
        if other == pid {
            continue;
        }
        let mut driven = Vec::new();
        super::driven_bits::stmt_driven_ranges(flat, &proc.body, &mut driven);
        if driven
            .iter()
            .any(|d| super::driven_bits::ranges_overlap(target, d))
        {
            return true;
        }
    }
    flat.assigns.iter().any(|a| {
        let mut driven = Vec::new();
        super::driven_bits::expr_driven_ranges(flat, &a.lhs, &mut driven);
        driven
            .iter()
            .any(|d| super::driven_bits::ranges_overlap(target, d))
    })
}

pub(super) fn has_delayed(flat: &Flat) -> bool {
    flat.procs.iter().any(|proc| has_delayed_stmt(&proc.body))
}

fn has_delayed_target(flat: &Flat) -> bool {
    flat.procs.iter().any(|proc| {
        let mut found = false;
        walk_stmt(&proc.body, &mut |s| {
            if let Stmt::AssignDelayed { lhs, delay, .. } = s {
                let future = super::expr::const_eval(delay).is_none_or(|t| t > 0);
                found |= future
                    && (!matches!(lhs, Expr::Sig(_)) || whole_memory_target(flat, lhs).is_some());
            }
        });
        found
    })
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

pub(super) fn walk_stmt(s: &Stmt, f: &mut impl FnMut(&Stmt)) {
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
        if has_delayed_target(self.flat) {
            writeln!(
                self.out,
                "    AssignTarget(usize, {ty}, {ty}, {ty}, usize),"
            )
            .expect("write to String is infallible");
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
        if !matches!(lhs, Expr::Sig(_)) || whole_memory_target(self.flat, lhs).is_some() {
            self.emit_target_delayed(lhs, rhs, delay, pad);
            return;
        }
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

    fn delayed_target_parts(&self, lhs: &Expr) -> (SigId, String, Option<String>, usize) {
        match lhs {
            Expr::Sig(sid) if whole_memory_target(self.flat, lhs).is_some() => {
                let ty = self.ty;
                let width = self.sig_total_width(*sid);
                let msb = width.saturating_sub(1);
                (*sid, format!("{msb}{ty}"), Some(format!("0{ty}")), width)
            }
            Expr::Idx { e, i } => {
                let Expr::Sig(sid) = e.as_ref() else {
                    unreachable!("delayed target root rejected by check_caps")
                };
                if let Some((msb, lsb)) = memory_element_bounds(self.flat, lhs, *sid) {
                    let ty = self.ty;
                    return (
                        *sid,
                        format!("{msb}{ty}"),
                        Some(format!("{lsb}{ty}")),
                        self.sig_total_width(*sid),
                    );
                }
                if !super::const_mem::is_rw_mem(self.flat, *sid) {
                    return (*sid, self.gen_expr(i), None, self.sig_total_width(*sid));
                }
                let sig = &self.flat.signals[*sid as usize];
                let depth = sig.mem.unwrap_or(1).max(1);
                let elem_w = sig.width.max(1);
                let ty = self.ty;
                let idx = self.gen_expr(i);
                let offset = format!("(({depth}{ty} - 1 - ({idx})) * {elem_w}{ty})");
                let msb = format!("({offset} + {elem_w}{ty} - 1{ty})");
                (*sid, msb, Some(offset), self.sig_total_width(*sid))
            }
            Expr::Sel { e, msb, lsb } => {
                let Expr::Sig(sid) = e.as_ref() else {
                    unreachable!("delayed target root rejected by check_caps")
                };
                (
                    *sid,
                    self.gen_expr(msb),
                    Some(self.gen_expr(lsb)),
                    self.sig_total_width(*sid),
                )
            }
            _ => unreachable!("delayed target rejected by check_caps"),
        }
    }

    fn emit_target_delayed(&mut self, lhs: &Expr, rhs: &Expr, delay: &Expr, pad: &str) {
        let (sid, msb, lsb, width) = self.delayed_target_parts(lhs);
        let value = self.gen_expr(rhs);
        self.uses_dynamic_sel_write.set(true);
        let inner = format!("{pad}    ");
        writeln!(self.out, "{pad}{{").expect("write to String is infallible");
        writeln!(self.out, "{inner}let delayed_value = {value};")
            .expect("write to String is infallible");
        match super::expr::const_eval(delay) {
            Some(0) => {
                self.emit_target_bounds(&msb, lsb.as_deref(), &inner);
                self.emit_target_nba(sid, width, &inner);
            }
            Some(t) => {
                self.emit_target_bounds(&msb, lsb.as_deref(), &inner);
                self.emit_target_event(sid, width, &format!("self.time + {t}"), &inner);
            }
            None => self.emit_dynamic_target_tail(&msb, lsb.as_deref(), delay, sid, width, &inner),
        }
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    fn emit_dynamic_target_tail(
        &mut self,
        msb: &str,
        lsb: Option<&str>,
        delay: &Expr,
        sid: SigId,
        width: usize,
        pad: &str,
    ) {
        let delay_code = self.gen_expr(delay);
        let branch = format!("{pad}    ");
        writeln!(self.out, "{pad}let delayed_time = ({delay_code}) as u64;")
            .expect("write to String is infallible");
        self.emit_target_bounds(msb, lsb, pad);
        writeln!(self.out, "{pad}if delayed_time == 0 {{").expect("write to String is infallible");
        self.emit_target_nba(sid, width, &branch);
        writeln!(self.out, "{pad}}} else {{").expect("write to String is infallible");
        self.emit_target_event(sid, width, "self.time + delayed_time", &branch);
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    fn emit_target_bounds(&mut self, msb: &str, lsb: Option<&str>, pad: &str) {
        let lsb = lsb.unwrap_or("delayed_msb");
        writeln!(self.out, "{pad}let delayed_msb = {msb};").expect("write to String is infallible");
        writeln!(self.out, "{pad}let delayed_lsb = {lsb};").expect("write to String is infallible");
    }

    fn emit_target_nba(&mut self, sid: SigId, width: usize, pad: &str) {
        let inner = format!("{pad}    ");
        writeln!(
            self.out,
            "{pad}if let Some(new_val) = self.hdl_sel_write(self.sig_nba[{sid}].unwrap_or(self.sig[{sid}]), delayed_value, delayed_msb, delayed_lsb, {width}) {{"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "{inner}self.sig_nba[{sid}] = Some(new_val);")
            .expect("write to String is infallible");
        if self.aot_4state() {
            writeln!(self.out, "{inner}self.sig_nba_x[{sid}] = Some(0);")
                .expect("write to String is infallible");
        }
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    fn emit_target_event(&mut self, sid: SigId, width: usize, wake: &str, pad: &str) {
        writeln!(
            self.out,
            "{pad}self.events.entry({wake}).or_default().push(Event::AssignTarget({sid}, delayed_msb, delayed_lsb, delayed_value, {width}));"
        )
        .expect("write to String is infallible");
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
            if self.aot_4state() {
                writeln!(self.out, "{pad}self.sig_nba_x[{sid}] = Some(0);")
                    .expect("write to String is infallible");
            }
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
        if self.aot_4state() {
            writeln!(self.out, "{pad}        self.sig_nba_x[{sid}] = Some(0);")
                .expect("write to String is infallible");
        }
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
            "                                    self.sig[sid] = value;"
        )
        .expect("write to String is infallible");
        if self.aot_4state() {
            writeln!(
                self.out,
                "                                    self.sig_x[sid] = 0;"
            )
            .expect("write to String is infallible");
        }
        writeln!(self.out, "                                }}")
            .expect("write to String is infallible");
        self.emit_delayed_target_event();
    }

    fn emit_delayed_target_event(&mut self) {
        if !has_delayed_target(self.flat) {
            return;
        }
        self.uses_dynamic_sel_write.set(true);
        writeln!(
            self.out,
            "                                Event::AssignTarget(sid, msb, lsb, value, width) => {{"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "                                    if let Some(new_val) = self.hdl_sel_write(self.sig[sid], value, msb, lsb, width) {{"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "                                        if self.sig[sid] != new_val {{"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "                                            self.sig[sid] = new_val;"
        )
        .expect("write to String is infallible");
        if self.aot_4state() {
            writeln!(
                self.out,
                "                                            self.sig_x[sid] = 0;"
            )
            .expect("write to String is infallible");
        }
        writeln!(self.out, "                                        }}")
            .expect("write to String is infallible");
        writeln!(self.out, "                                    }}")
            .expect("write to String is infallible");
        writeln!(self.out, "                                }}")
            .expect("write to String is infallible");
    }
}
