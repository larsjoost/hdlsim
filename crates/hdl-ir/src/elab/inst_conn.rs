//! Instance connection resolution: the `.name` shorthand / `.*`
//! wildcard expansion against the parent's visible signals (SV LRM
//! 23.3.2.4) and the formal-name/index matching helpers. Split out of
//! `inst.rs` to keep it at its standards baseline.

use super::inst_bind::{push_wildcard_conns, shorthand_conn};
use super::*;

impl Flat {
    /// Expand `.name` shorthand and `.*` wildcards in an instance's port
    /// connections against the parent's visible signals (SV LRM 23.3.2.4):
    /// explicit connections win, everything else binds to the same-named
    /// signal — an unmatched port is an error.
    // One signature listing the expansion inputs; a params struct would just
    // relocate the same fields (same rationale as `instantiate` above).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn resolve_conns(
        &mut self,
        design: &Design,
        child_id: usize,
        conns: &[Conn],
        map: &[FlatSigId],
        parent: &ModuleIr,
        child_prefix: &str,
        where_: &str,
    ) -> Result<Vec<Conn>, String> {
        let has = |c: &Conn| matches!(c, Conn::ByName(_) | Conn::Wildcard);
        if !conns.iter().any(has) {
            return Ok(conns
                .iter()
                .map(|c| match c {
                    Conn::Named(n, e) => Conn::Named(n.clone(), remap_expr(e, map)),
                    Conn::Positional(e) => Conn::Positional(remap_expr(e, map)),
                    // Excluded by the `any` guard above; pass through unchanged.
                    Conn::ByName(_) | Conn::Wildcard => c.clone(),
                })
                .collect());
        }
        // Parent in-scope signal names → flat ids (the parent's own ports
        // alias their incoming nets, so they are in scope too).
        let by_name: HashMap<&str, FlatSigId> = parent
            .signals
            .iter()
            .enumerate()
            .map(|(i, s)| (s.name.as_str(), map[i]))
            .collect();
        let child = &design.modules[child_id];
        let mut out: Vec<Conn> = Vec::new();
        for c in conns {
            match c {
                Conn::ByName(n) => out.push(shorthand_conn(n, &by_name, where_)?),
                Conn::Wildcard => {
                    push_wildcard_conns(child, conns, &by_name, child_prefix, where_, &mut out)?
                }
                Conn::Named(n, e) => out.push(Conn::Named(n.clone(), remap_expr(e, map))),
                Conn::Positional(e) => out.push(Conn::Positional(remap_expr(e, map))),
            }
        }
        Ok(out)
    }
}

/// Base name of a formal connection: strips any index/slice suffix
/// (`i_data(0)` → `i_data`) so it matches the port name.
pub(super) fn conn_base_name(n: &str) -> &str {
    let end = n.find('(').unwrap_or(n.len());
    &n[..end]
}

/// The index part of an indexed formal (`i_data(0)` → `Some("0")`).
pub(super) fn conn_index(n: &str) -> Option<&str> {
    let start = n.find('(')?;
    let end = n.rfind(')')?;
    if end > start + 1 {
        Some(&n[start + 1..end])
    } else {
        None
    }
}

pub(super) fn conn_for<'a>(conns: &'a [Conn], ports: &[PortIr], i: usize) -> Option<&'a Expr> {
    // Named connections match by name; positional fill in order.
    let mut positional = 0;
    for c in conns {
        match c {
            Conn::Named(n, e) => {
                if ports.get(i).is_some_and(|p| p.name == conn_base_name(n)) {
                    return Some(e);
                }
            }
            Conn::Positional(e) => {
                if positional == i {
                    return Some(e);
                }
                positional += 1;
            }
            // Shorthand/wildcard conns are expanded to Named before the child
            // is instantiated; treat any leftover as unconnected.
            Conn::ByName(_) | Conn::Wildcard => {}
        }
    }
    None
}

pub(super) fn port_dir_kind(d: Dir) -> SigKind {
    match d {
        Dir::In => SigKind::Input,
        Dir::Out => SigKind::Output,
        Dir::Inout => SigKind::Inout,
    }
}

/// Literal bound of a select/range bound expression, if constant. Field
/// splices lower to literal constants; anything dynamic falls back to the
/// bridge's X default.
pub(super) fn const_bound(e: &Expr) -> Option<usize> {
    let Expr::Lit(v) = e else { return None };
    usize::try_from(v.to_i64()?).ok()
}
