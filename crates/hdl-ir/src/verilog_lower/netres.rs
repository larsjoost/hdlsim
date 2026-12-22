//! Resolved-net and drive-strength state (IEEE 1364-2005 ch. 7): the
//! `NetKind` of `wand`/`wor`/`tri`/`tri0`/`tri1`/`trireg` declarations, pull
//! drivers, switch nets, per-signal net delays (`wire #5 w;`), the gate
//! keyword table, and strength keywords. Split out of `gate.rs` to keep it
//! under the module-size standard.

use std::collections::{HashMap, HashSet};

use crate::ir::SigId;
use crate::value::{V0, V1, VZ};

/// A resolved net type declared in a module (`wand`, `wor`, `tri`, ...).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum NetKind {
    Tri,
    Tri0,
    Tri1,
    /// `trireg` — charge storage is not modeled; resolves like `tri`.
    TriReg,
    Wand,
    Wor,
}

impl NetKind {
    /// The `$resolve_*` system-function suffix implementing this net's
    /// resolution; `tri0`/`tri1`/`trireg` resolve as `tri` (their pull value
    /// is the merge default, not the function).
    pub(crate) fn resolve_fn(self) -> &'static str {
        match self {
            NetKind::Wand => crate::internal_names::FUNC_RESOLVE_WAND,
            NetKind::Wor => crate::internal_names::FUNC_RESOLVE_WOR,
            _ => crate::internal_names::FUNC_RESOLVE_TRI,
        }
    }

    /// The value a bit reads when no driver holds it: `tri0` pulls to 0,
    /// `tri1` to 1, everything else is high-impedance.
    pub(crate) fn idle_bit(self) -> u8 {
        match self {
            NetKind::Tri0 => V0,
            NetKind::Tri1 => V1,
            _ => VZ,
        }
    }
}

/// Per-module gate/resolved-net state, owned by `Lower` as one field so the
/// parent file does not grow: resolved-net declarations, `pullup`/`pulldown`
/// targets, and `tran`/`tranif` endpoints (which opt out of the merge).
#[derive(Default)]
pub(crate) struct NetState {
    pub resolved_nets: HashMap<SigId, NetKind>,
    pub pull_drivers: Vec<(SigId, u8)>,
    pub switch_nets: HashSet<SigId>,
    /// Net delay in fs from the declaration (`wire #5 w;`), applied to every
    /// continuous assign driving that signal.
    pub delays: HashMap<SigId, u64>,
}

impl NetState {
    pub fn clear(&mut self) {
        self.resolved_nets.clear();
        self.pull_drivers.clear();
        self.switch_nets.clear();
        self.delays.clear();
    }
}

/// Is `name` a gate primitive keyword (IEEE 1364-2005 §7)?
pub(crate) fn is_gate(name: &str) -> bool {
    matches!(
        name,
        "and"
            | "nand"
            | "or"
            | "nor"
            | "xor"
            | "xnor"
            | "buf"
            | "not"
            | "bufif0"
            | "bufif1"
            | "notif0"
            | "notif1"
            | "tran"
            | "tranif0"
            | "tranif1"
            | "rtran"
            | "rtranif0"
            | "rtranif1"
            | "pullup"
            | "pulldown"
    )
}

/// Drive-strength keyword of a gate/declaration strength list.
pub(crate) fn is_strength_text(t: &str) -> bool {
    matches!(
        t,
        "strong0" | "strong1" | "pull0" | "pull1" | "weak0" | "weak1" | "highz0" | "highz1"
    )
}
