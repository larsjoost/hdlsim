use super::codegen::Codegen;
use super::lhs::{lhs_sig_id, lhs_sig_ids};
use hdl_ir::elab::Flat;
use hdl_ir::{Expr, Sens, SigId, Stmt};
use std::fmt::Write as _;

#[derive(Clone, Copy)]
struct WideTarget {
    sid: SigId,
    lsb: usize,
    width: usize,
    value: u128,
    delay: u128,
}

fn unsupported() -> String {
    "delayed assignment on unsupported storage".into()
}

fn unspan(mut stmt: &Stmt) -> &Stmt {
    loop {
        match stmt {
            Stmt::Spanned { inner, .. } => stmt = inner,
            _ => return stmt,
        }
    }
}

fn top_block(stmt: &Stmt) -> Option<&[Stmt]> {
    match unspan(stmt) {
        Stmt::Block(stmts) => Some(stmts),
        _ => None,
    }
}

fn wide_delay_count(flat: &Flat) -> usize {
    let mut count = 0;
    for proc in &flat.procs {
        super::delayed::walk_stmt(&proc.body, &mut |stmt| {
            if let Stmt::AssignDelayed { lhs, .. } = stmt {
                if lhs_sig_id(lhs).is_some_and(|sid| super::wide::is_wide(flat, sid)) {
                    count += 1;
                }
            }
        });
    }
    count
}

pub(super) fn has_wide(flat: &Flat) -> bool {
    wide_delay_count(flat) != 0
}

fn target_parts(flat: &Flat, lhs: &Expr) -> Option<(SigId, usize, usize)> {
    let (sid, msb, lsb) = match lhs {
        Expr::Idx { e, i } => {
            let Expr::Sig(sid) = e.as_ref() else {
                return None;
            };
            let index = super::expr::const_eval(i)?;
            (*sid, index, index)
        }
        Expr::Sel { e, msb, lsb } => {
            let Expr::Sig(sid) = e.as_ref() else {
                return None;
            };
            (
                *sid,
                super::expr::const_eval(msb)?,
                super::expr::const_eval(lsb)?,
            )
        }
        _ => return None,
    };
    let signal = flat.signals.get(sid as usize)?;
    if !super::wide::is_wide(flat, sid)
        || super::const_mem::is_const_mem(flat, sid)
        || signal.mem.is_some()
        || !signal.init.as_ref().is_some_and(hdl_ir::Value::is_known)
        || lsb > msb
        || msb >= signal.width as u128
    {
        return None;
    }
    let width = usize::try_from(msb - lsb + 1).ok()?;
    let lsb = usize::try_from(lsb).ok()?;
    (width <= 128).then_some((sid, lsb, width))
}

fn supported(
    flat: &Flat,
    lhs: &Expr,
    rhs: &Expr,
    delay: &Expr,
    transport: bool,
) -> Option<WideTarget> {
    let (sid, lsb, width) = target_parts(flat, lhs)?;
    let Expr::Lit(value) = rhs else {
        return None;
    };
    if value.width() != width || !value.is_known() {
        return None;
    }
    let delay = super::expr::const_eval(delay)?;
    if !transport || delay == 0 || delay > u128::from(u64::MAX) {
        return None;
    }
    Some(WideTarget {
        sid,
        lsb,
        width,
        value: super::codegen::value_to_u128(value),
        delay,
    })
}

pub(super) fn check_stmt(
    flat: &Flat,
    lhs: &Expr,
    rhs: &Expr,
    delay: &Expr,
    transport: bool,
) -> Result<(), String> {
    supported(flat, lhs, rhs, delay, transport)
        .map(|_| ())
        .ok_or_else(unsupported)
}

fn targets(lhs: &Expr, sid: SigId) -> bool {
    let mut sigs = Vec::new();
    lhs_sig_ids(lhs, &mut sigs);
    sigs.contains(&sid)
}

fn has_other_write(body: &Stmt, allowed: &Stmt, sid: SigId) -> bool {
    let mut found = false;
    super::delayed::walk_stmt(body, &mut |stmt| {
        let lhs = match stmt {
            Stmt::Assign { lhs, .. }
            | Stmt::ProcContAssign { lhs, .. }
            | Stmt::Deassign { lhs } => Some(lhs),
            Stmt::AssignDelayed { lhs, .. } => (!std::ptr::eq(stmt, allowed)).then_some(lhs),
            Stmt::SysCall { name, args, .. } if matches!(name.as_str(), "force" | "release") => {
                args.first()
            }
            _ => None,
        };
        if lhs.is_some_and(|lhs| targets(lhs, sid)) {
            found = true;
        }
    });
    found
}

fn check_barrier(stmt: Option<&Stmt>, target: WideTarget) -> Result<(), String> {
    let Some(Stmt::Delay { time_fs, stmt }) = stmt.map(unspan) else {
        return Err(unsupported());
    };
    if u128::from(*time_fs) <= target.delay || !matches!(unspan(stmt), Stmt::Null) {
        return Err(unsupported());
    }
    Ok(())
}

pub(super) fn check_flat(flat: &Flat) -> Result<(), String> {
    let delay_count = wide_delay_count(flat);
    if delay_count == 0 {
        return Ok(());
    }
    if delay_count != 1 || flat.procs.len() != 1 || !flat.assigns.is_empty() {
        return Err(unsupported());
    }
    let proc = &flat.procs[0];
    if !matches!(&proc.sens, Sens::List(edges) if edges.is_empty()) {
        return Err(unsupported());
    }
    let stmts = top_block(&proc.body).ok_or_else(unsupported)?;
    if stmts.len() < 2 {
        return Err(unsupported());
    }
    let first = unspan(&stmts[0]);
    let Stmt::AssignDelayed {
        lhs,
        rhs,
        delay,
        transport,
    } = first
    else {
        return Err(unsupported());
    };
    let target = supported(flat, lhs, rhs, delay, *transport).ok_or_else(unsupported)?;
    check_barrier(stmts.get(1), target)?;
    if super::edge::collect_signals(flat).contains(&target.sid)
        || flat
            .functions
            .iter()
            .any(|function| function.uplevel.iter().any(|(_, real)| *real == target.sid))
        || has_other_write(&proc.body, first, target.sid)
    {
        return Err(unsupported());
    }
    Ok(())
}

impl Codegen<'_> {
    pub(super) fn emit_delayed_wide_type(&mut self) {
        if !has_wide(self.flat) {
            return;
        }
        let ty = self.ty;
        writeln!(self.out, "    AssignWide(usize, usize, usize, {ty}),")
            .expect("write to String is infallible");
    }

    pub(super) fn emit_delayed_wide_assign(
        &mut self,
        lhs: &Expr,
        rhs: &Expr,
        delay: &Expr,
        transport: bool,
        pad: &str,
    ) -> bool {
        let Some(target) = supported(self.flat, lhs, rhs, delay, transport) else {
            return false;
        };
        let Some(widx) = self.wide_index(target.sid) else {
            return false;
        };
        writeln!(
            self.out,
            "{pad}self.events.entry(self.time + {}).or_default().push(Event::AssignWide({widx}, {}, {}, {}));",
            target.delay,
            target.lsb,
            target.width,
            target.value
        )
        .expect("write to String is infallible");
        true
    }

    pub(super) fn emit_delayed_wide_event(&mut self) {
        if !has_wide(self.flat) {
            return;
        }
        writeln!(
            self.out,
            "                                Event::AssignWide(widx, lsb, width, value) => {{"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "                                    self.wide_write(widx, lsb, width, value);"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "                                }}")
            .expect("write to String is infallible");
    }
}

#[cfg(test)]
mod tests {
    use super::has_other_write;
    use hdl_ir::{Expr, Stmt, Value};

    fn delayed() -> Stmt {
        Stmt::AssignDelayed {
            lhs: Expr::Sig(0),
            rhs: Expr::Lit(Value::from_u64(1, 1)),
            delay: Expr::Lit(Value::from_u64(64, 5)),
            transport: true,
        }
    }

    #[test]
    fn allowed_delayed_write_is_exempt() {
        let body = Stmt::Block(vec![delayed()]);
        let Stmt::Block(stmts) = &body else {
            unreachable!()
        };
        assert!(!has_other_write(&body, &stmts[0], 0));
    }

    #[test]
    fn force_counts_as_another_write() {
        let force = Stmt::SysCall {
            name: "force".into(),
            args: vec![Expr::Sig(0), Expr::Lit(Value::from_u64(1, 1))],
            shapes: Vec::new(),
        };
        let body = Stmt::Block(vec![delayed(), force]);
        let Stmt::Block(stmts) = &body else {
            unreachable!()
        };
        assert!(has_other_write(&body, &stmts[0], 0));
    }
}
