//! Connection binding helpers split out of `inst.rs`: parameter
//! overrides, `.name` shorthand and `.*` wildcard expansion, and VHDL
//! configuration block bindings.

use super::*;

/// Parameter overrides as values where constant. Positional actuals (config
/// bindings can inject them after the pre-pass) bind to the child's
/// parameters in declaration order.
pub(super) fn bind_child_params(
    m: &ModuleIr,
    inst: &InstIr,
    map: &[FlatSigId],
    base: &HashMap<String, Value>,
) -> HashMap<String, Value> {
    let mut child_params = base.clone();
    let mut pos = 0usize;
    for (pname, pexpr) in &inst.param_overrides {
        if pname.is_none() {
            pos += 1; // every positional actual consumes a formal slot
        }
        let e = remap_expr(pexpr, map);
        if let Expr::Lit(v) = e {
            match pname {
                Some(n) => {
                    child_params.insert(n.clone(), v);
                }
                None => {
                    if let Some(p) = m.params.get(pos - 1) {
                        child_params.insert(p.name.clone(), v);
                    }
                }
            }
        }
    }
    child_params
}

/// `.name` shorthand → a Named conn to the same-named parent signal.
pub(super) fn shorthand_conn(
    n: &str,
    by_name: &HashMap<&str, FlatSigId>,
    where_: &str,
) -> Result<Conn, String> {
    let id = by_name.get(n).ok_or_else(|| {
        format!("{where_}: shorthand connection '.{n}' has no signal named '{n}'")
    })?;
    Ok(Conn::Named(n.to_string(), Expr::Sig(*id)))
}

/// `.*` → a Named conn for every port not already connected (explicitly by
/// name, or positionally); a port with no same-named signal in scope is an
/// error (SV LRM 23.3.2.4: "it shall be an error" without a matching name).
pub(super) fn push_wildcard_conns(
    child: &ModuleIr,
    conns: &[Conn],
    by_name: &HashMap<&str, FlatSigId>,
    child_prefix: &str,
    where_: &str,
    out: &mut Vec<Conn>,
) -> Result<(), String> {
    let explicit: std::collections::HashSet<&str> = conns
        .iter()
        .filter_map(|c| match c {
            Conn::Named(n, _) => Some(n.as_str()),
            _ => None,
        })
        .collect();
    let positional = conns
        .iter()
        .filter(|c| matches!(c, Conn::Positional(_)))
        .count();
    for (pi, port) in child.ports.iter().enumerate() {
        if pi < positional || explicit.contains(port.name.as_str()) {
            continue;
        }
        let id = by_name.get(port.name.as_str()).ok_or_else(|| {
            format!(
                "{where_}: wildcard connection '.*' on '{child_prefix}': \
                 port '{}' has no matching signal in scope",
                port.name
            )
        })?;
        out.push(Conn::Named(port.name.clone(), Expr::Sig(*id)));
    }
    Ok(())
}

/// Apply one block binding to a matched instance: rewrite the bound unit
/// (entity/architecture, generic map, port map), or point the instance at
/// another configuration.
fn apply_binding(inst: &mut InstIr, blk: &crate::vhdl_lower::BlockCfg) {
    use crate::vhdl_lower::Binding;
    match &blk.binding {
        Binding::Entity {
            name,
            arch,
            generic_map,
            port_map,
        } => {
            inst.module = match arch {
                Some(a) => format!("{name}/{a}"),
                None => name.clone(),
            };
            inst.param_overrides.extend(generic_map.clone());
            if !port_map.is_empty() {
                inst.conns = port_map.clone();
            }
        }
        Binding::Configuration { name } => {
            inst.config = Some(name.clone());
        }
    }
}

/// Apply a configuration's block bindings to an instance list: `for label :
/// comp use ...`, `for all : comp use ...`, `for others : comp use ...`.
pub(super) fn apply_config_blocks(
    cfg: &crate::vhdl_lower::ConfigIr,
    instances: &[InstIr],
) -> Vec<InstIr> {
    let mut out: Vec<InstIr> = instances.to_vec();
    let mut named_matched: Vec<usize> = Vec::new();
    for blk in &cfg.blocks {
        if blk.others {
            continue; // after the named blocks
        }
        for (i, inst) in out.iter_mut().enumerate() {
            // A generate-unrolled instance's name carries its generate path
            // (`lane_gen(0).u_lane`); a block spec's label matches the full
            // name or the bare instance label.
            let bare = inst.name.rsplit('.').next().unwrap_or(&inst.name);
            let hit = if blk.all {
                true
            } else {
                !blk.path.is_empty()
                    && (blk.path[0].eq_ignore_ascii_case(&inst.name)
                        || blk.path[0].eq_ignore_ascii_case(bare))
                    && (blk.path.len() == 1 || blk.path[1].eq_ignore_ascii_case(&inst.module))
            };
            if hit {
                named_matched.push(i);
                apply_binding(inst, blk);
            }
        }
    }
    for blk in &cfg.blocks {
        if !blk.others {
            continue;
        }
        for (i, inst) in out.iter_mut().enumerate() {
            if named_matched.contains(&i) {
                continue;
            }
            if blk.path.len() >= 2 && !blk.path[1].eq_ignore_ascii_case(&inst.module) {
                continue;
            }
            apply_binding(inst, blk);
        }
    }
    out
}
