//! Proven-known whole-vector operations for chunked wide signals.

use super::codegen::Codegen;
use super::lhs::lhs_sig_ids;
use super::wide::is_wide;
use hdl_ir::elab::Flat;
use hdl_ir::{Expr, SigId, Stmt};
use std::fmt::Write as _;

fn known_init(flat: &Flat, sid: SigId) -> bool {
    flat.signals
        .get(sid as usize)
        .and_then(|sig| sig.init.as_ref())
        .is_some_and(hdl_ir::Value::is_known)
}

fn whole_wide_sig(flat: &Flat, e: &Expr) -> Option<SigId> {
    let Expr::Sig(sid) = e else {
        return None;
    };
    flat.signals.get(*sid as usize)?;
    (is_wide(flat, *sid) && !super::const_mem::is_const_mem(flat, *sid) && known_init(flat, *sid))
        .then_some(*sid)
}

fn literal_bit(e: &Expr) -> Option<bool> {
    let Expr::Lit(value) = e else {
        return None;
    };
    if value.width() != 1 || !value.is_known() {
        return None;
    }
    Some(value.to_u64()? != 0)
}

fn resized_bit(e: &Expr) -> Option<bool> {
    let Expr::Resize {
        e,
        width: 1,
        signed: false,
    } = e
    else {
        return None;
    };
    literal_bit(e)
}

fn uniform_concat(parts: &[Expr]) -> Option<bool> {
    let mut bit = None;
    for part in parts {
        let next = resized_bit(part)?;
        if bit.is_some_and(|current| current != next) {
            return None;
        }
        bit = Some(next);
    }
    bit
}

fn repeat_shape(e: &Expr) -> Option<(usize, bool)> {
    match e {
        Expr::Replicate { count, e } => {
            let Expr::Lit(value) = &**count else {
                return None;
            };
            if value.width() > 64 || !value.is_known() {
                return None;
            }
            let count = usize::try_from(value.to_u64()?).ok()?;
            (count > 0).then_some((count, literal_bit(e)?))
        }
        Expr::Concat(parts) if !parts.is_empty() => Some((parts.len(), uniform_concat(parts)?)),
        _ => None,
    }
}

fn basic_replicate(flat: &Flat, lhs: &Expr, rhs: &Expr) -> Option<(SigId, usize, bool)> {
    let sid = whole_wide_sig(flat, lhs)?;
    let (width, bit) = repeat_shape(rhs)?;
    (super::const_mem::aot_sig_width(flat, sid) == width).then_some((sid, width, bit))
}

fn basic_copy(flat: &Flat, lhs: &Expr, rhs: &Expr) -> Option<(SigId, SigId)> {
    let dst = whole_wide_sig(flat, lhs)?;
    let src = whole_wide_sig(flat, rhs)?;
    (super::const_mem::aot_sig_width(flat, dst) == super::const_mem::aot_sig_width(flat, src))
        .then_some((dst, src))
}

fn targets(e: &Expr) -> Vec<SigId> {
    let mut result = Vec::new();
    lhs_sig_ids(e, &mut result);
    result
}

fn note_driver(driver: &mut Option<bool>, continuous: bool) -> bool {
    if driver.is_some_and(|current| current != continuous) {
        return false;
    }
    *driver = Some(continuous);
    true
}

fn assign_proof(
    flat: &Flat,
    sid: SigId,
    lhs: &Expr,
    rhs: &Expr,
    driver: &mut Option<bool>,
) -> bool {
    if !targets(lhs).contains(&sid) {
        return true;
    }
    note_driver(driver, false)
        && basic_replicate(flat, lhs, rhs).is_some_and(|(target, _, _)| target == sid)
}

fn unsupported_target(lhs: &Expr, sid: SigId) -> bool {
    !targets(lhs).contains(&sid)
}

fn compound_proof(
    flat: &Flat,
    sid: SigId,
    stmt: &Stmt,
    driver: &mut Option<bool>,
    visiting: &mut Vec<SigId>,
) -> bool {
    match stmt {
        Stmt::If { then, els, .. } => {
            stmt_proof(flat, sid, then, driver, visiting)
                && els
                    .as_deref()
                    .is_none_or(|e| stmt_proof(flat, sid, e, driver, visiting))
        }
        Stmt::Case { items, default, .. } => {
            items
                .iter()
                .all(|(_, body)| stmt_proof(flat, sid, body, driver, visiting))
                && default
                    .as_deref()
                    .is_none_or(|body| stmt_proof(flat, sid, body, driver, visiting))
        }
        Stmt::For {
            init, step, body, ..
        } => [init, step, body]
            .into_iter()
            .all(|s| stmt_proof(flat, sid, s, driver, visiting)),
        Stmt::Delay { stmt, .. }
        | Stmt::Wait { body: stmt, .. }
        | Stmt::Repeat { body: stmt, .. } => stmt_proof(flat, sid, stmt, driver, visiting),
        _ => true,
    }
}

fn stmt_proof(
    flat: &Flat,
    sid: SigId,
    stmt: &Stmt,
    driver: &mut Option<bool>,
    visiting: &mut Vec<SigId>,
) -> bool {
    match stmt {
        Stmt::Spanned { inner, .. } => stmt_proof(flat, sid, inner, driver, visiting),
        Stmt::Block(stmts) => stmts
            .iter()
            .all(|s| stmt_proof(flat, sid, s, driver, visiting)),
        Stmt::Assign { lhs, rhs, .. } => assign_proof(flat, sid, lhs, rhs, driver),
        Stmt::AssignDelayed { lhs, .. }
        | Stmt::ProcContAssign { lhs, .. }
        | Stmt::Deassign { lhs } => unsupported_target(lhs, sid),
        _ => compound_proof(flat, sid, stmt, driver, visiting),
    }
}

fn assigns_proof(
    flat: &Flat,
    sid: SigId,
    driver: &mut Option<bool>,
    visiting: &mut Vec<SigId>,
) -> bool {
    for assign in &flat.assigns {
        if !targets(&assign.lhs).contains(&sid) {
            continue;
        }
        if !note_driver(driver, true) {
            return false;
        }
        let Some((dst, src)) = basic_copy(flat, &assign.lhs, &assign.rhs) else {
            return false;
        };
        if dst != sid || !proven_known(flat, src, visiting) {
            return false;
        }
    }
    true
}

fn proven_known(flat: &Flat, sid: SigId, visiting: &mut Vec<SigId>) -> bool {
    if flat.signals.get(sid as usize).is_none()
        || visiting.contains(&sid)
        || !is_wide(flat, sid)
        || super::const_mem::is_const_mem(flat, sid)
        || !known_init(flat, sid)
    {
        return false;
    }
    visiting.push(sid);
    let mut driver = None;
    let mut ok = flat
        .procs
        .iter()
        .all(|p| stmt_proof(flat, sid, &p.body, &mut driver, visiting));
    if ok {
        ok = flat
            .functions
            .iter()
            .all(|f| stmt_proof(flat, sid, &f.body, &mut driver, visiting));
    }
    if ok {
        ok = assigns_proof(flat, sid, &mut driver, visiting);
    }
    visiting.pop();
    ok
}

pub(super) fn proven_known_signal(flat: &Flat, sid: SigId) -> bool {
    proven_known(flat, sid, &mut Vec::new())
}

/// Exact uniform known-bit write to an entire proven-known wide signal.
pub(super) fn whole_replicate(flat: &Flat, lhs: &Expr, rhs: &Expr) -> Option<(SigId, usize, bool)> {
    let result = basic_replicate(flat, lhs, rhs)?;
    proven_known(flat, result.0, &mut Vec::new()).then_some(result)
}

/// Exact equal-width copy between proven-known wide signals.
pub(super) fn whole_copy(flat: &Flat, lhs: &Expr, rhs: &Expr) -> Option<(SigId, SigId)> {
    let result = basic_copy(flat, lhs, rhs)?;
    proven_known(flat, result.0, &mut Vec::new()).then_some(result)
}

/// Check a procedural assign, admitting proven whole-vector replication.
pub(super) fn check_procedural_assign(
    flat: &Flat,
    lhs: &Expr,
    rhs: &Expr,
    nba: bool,
) -> Result<(), String> {
    if whole_replicate(flat, lhs, rhs).is_some() {
        return Ok(());
    }
    super::wide::check_nba(flat, lhs, nba)?;
    super::check::check_lhs(flat, lhs)?;
    super::check::check_expr(flat, rhs)
}

/// Check continuous assigns, admitting only proven whole-vector copies.
pub(super) fn check_continuous(flat: &Flat) -> Result<(), String> {
    for assign in &flat.assigns {
        if whole_copy(flat, &assign.lhs, &assign.rhs).is_some() {
            continue;
        }
        super::check::check_lhs(flat, &assign.lhs)?;
        super::check::check_expr(flat, &assign.rhs)
            .map_err(|r| super::locate::at_suffix(&assign.at, r))?;
    }
    Ok(())
}

/// Account for a procedural assignment without counting a proven wide RHS.
pub(super) fn max_assign_width(flat: &Flat, lhs: &Expr, rhs: &Expr, max: &mut usize) {
    super::expr::max_expr_width(flat, lhs, max);
    if whole_replicate(flat, lhs, rhs).is_none() {
        super::expr::max_expr_width(flat, rhs, max);
    }
}

impl Codegen<'_> {
    /// Emit a proven whole-vector replication, staging NBAs separately.
    pub(super) fn emit_wide_whole_assign(
        &mut self,
        lhs: &Expr,
        rhs: &Expr,
        nba: bool,
        pad: &str,
    ) -> bool {
        let Some((sid, width, bit)) = whole_replicate(self.flat, lhs, rhs) else {
            return false;
        };
        let Some(widx) = self.wide_index(sid) else {
            return false;
        };
        let field = if nba { "wide_nba" } else { "wide" };
        let value = if nba {
            format!("Some(Self::wide_replicate_value({width}, {bit}))")
        } else {
            format!("Self::wide_replicate_value({width}, {bit})")
        };
        writeln!(self.out, "{pad}self.{field}[{widx}] = {value};")
            .expect("write to String is infallible");
        true
    }

    /// Emit an exact whole-vector continuous copy without flat RHS codegen.
    pub(super) fn emit_wide_cont_copy(&mut self, lhs: &Expr, rhs: &Expr) -> bool {
        let Some((dst, src)) = whole_copy(self.flat, lhs, rhs) else {
            return false;
        };
        let (Some(dst), Some(src)) = (self.wide_index(dst), self.wide_index(src)) else {
            return false;
        };
        writeln!(
            self.out,
            "        if self.wide[{dst}] != self.wide[{src}] {{"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "            self.wide[{dst}] = self.wide[{src}].clone();"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "            changed = true;").expect("write to String is infallible");
        writeln!(self.out, "        }}").expect("write to String is infallible");
        true
    }

    /// Commit all staged wide NBAs before continuous-assign evaluation.
    pub(super) fn emit_wide_nba_commit(&mut self) {
        for widx in 0..self.wide_sigs.len() {
            let sid = self.wide_sigs[widx].sid;
            writeln!(
                self.out,
                "            if let Some(value) = self.wide_nba[{widx}].take() {{"
            )
            .expect("write to String is infallible");
            self.emit_wide_event_capture(widx, sid, "                ");
            writeln!(self.out, "                self.wide[{widx}] = value;")
                .expect("write to String is infallible");
            writeln!(self.out, "            }}").expect("write to String is infallible");
        }
    }

    /// Emit the known-bit vector constructor used by whole replication.
    pub(super) fn emit_wide_replicate_helper(&mut self) {
        writeln!(
            self.out,
            "    fn wide_replicate_value(width: usize, bit: bool) -> Vec<u64> {{"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "        let mut words = vec![if bit {{ u64::MAX }} else {{ 0 }}; width.div_ceil(64)];"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "        if width % 64 != 0 {{").expect("write to String is infallible");
        writeln!(self.out, "            let last = words.len() - 1;")
            .expect("write to String is infallible");
        writeln!(
            self.out,
            "            words[last] &= (1u64 << (width % 64)) - 1;"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "        }}").expect("write to String is infallible");
        writeln!(self.out, "        words").expect("write to String is infallible");
        writeln!(self.out, "    }}").expect("write to String is infallible");
    }
}

#[cfg(test)]
mod tests {
    use super::repeat_shape;
    use hdl_ir::{Expr, Value};

    fn lit(width: usize, value: u64) -> Expr {
        Expr::Lit(Value::from_u64(width, value))
    }

    fn resized(value: u64) -> Expr {
        Expr::Resize {
            e: Box::new(lit(1, value)),
            width: 1,
            signed: false,
        }
    }

    #[test]
    fn recognizes_only_uniform_known_repetition() {
        let replicate = Expr::Replicate {
            count: Box::new(lit(32, 4)),
            e: Box::new(lit(1, 1)),
        };
        assert_eq!(repeat_shape(&replicate), Some((4, true)));
        let concat = Expr::Concat(vec![resized(0), resized(0)]);
        assert_eq!(repeat_shape(&concat), Some((2, false)));
        let mixed = Expr::Concat(vec![resized(0), resized(1)]);
        assert_eq!(repeat_shape(&mixed), None);
        let unknown = Expr::Replicate {
            count: Box::new(lit(32, 4)),
            e: Box::new(Expr::Lit(Value::x(1))),
        };
        assert_eq!(repeat_shape(&unknown), None);
        let dynamic = Expr::Replicate {
            count: Box::new(Expr::Sig(0)),
            e: Box::new(lit(1, 1)),
        };
        assert_eq!(repeat_shape(&dynamic), None);
    }
}
