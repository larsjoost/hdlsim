//! Gate primitive instantiation and resolved-net lowering (IEEE 1364-2005
//! ch. 7): `and`/`or`/`xor`/`buf`/`not`/`bufif*`/`notif*`/`pullup`/`pulldown`/
//! `tran*` instances lower to plain continuous assigns (tri-state gates drive
//! `z` when disabled), and the drivers of a resolved net (`wand`/`wor`/`tri`/
//! `tri0`/`tri1`/`trireg`) declared in the module are merged into one
//! `$resolve_*` assign the kernel evaluates with net-resolution semantics.
//! Split out of `verilog_lower.rs` to keep it at its standards baseline.

use std::collections::HashMap;

use super::netres::{is_strength_text, NetKind};
use super::{real_children, Lower};
use crate::ir::{AssignIr, Conn, Expr, ModuleIr, SigId, SigKind};
use crate::value::{BinOp, UnOp, Value, V0, V1, VX, VZ};
use hdl_syntax::cst::SyntaxNode;
use hdl_syntax::kinds::SyntaxKind;

/// One parsed gate instance: an optional range plus lowered terminals.
pub(super) struct GateInstance {
    pub(super) range: Option<SyntaxNode>,
    pub(super) terms: Vec<Expr>,
}

impl<'a> Lower<'a> {
    /// The resolved-net type keyword of a declaration (`wand`, `tri1`, ...),
    /// or `None` for plain nets/registers and `supply0`/`supply1` (those
    /// lower to a constant driver at registration).
    pub(crate) fn decl_net_kind(&self, kids: &[SyntaxNode]) -> Option<NetKind> {
        for k in kids {
            if k.kind() == SyntaxKind::Name {
                break; // type keywords precede the declared names
            }
            if k.kind() == SyntaxKind::Ident {
                return match self.text(k).as_str() {
                    "tri" => Some(NetKind::Tri),
                    "tri0" => Some(NetKind::Tri0),
                    "tri1" => Some(NetKind::Tri1),
                    "trireg" => Some(NetKind::TriReg),
                    "wand" => Some(NetKind::Wand),
                    "wor" => Some(NetKind::Wor),
                    _ => None,
                };
            }
        }
        None
    }

    /// Lower one gate-primitive `Inst` node (gate keyword as first `Name`
    /// child, optional strength group, then one `(terminals)` group per
    /// instance) to continuous assigns — no `InstIr`, gates are not modules.
    pub(super) fn lower_gate_inst(
        &mut self,
        module: &mut ModuleIr,
        inst: &SyntaxNode,
        gate: &str,
        env: &HashMap<String, Value>,
    ) {
        let kids = real_children(inst);
        let delay = kids
            .iter()
            .find(|k| k.kind() == SyntaxKind::Delay)
            .map(|d| self.delay_fs(d, env))
            .unwrap_or(0);
        for gi in self.gate_instance_groups(&kids, inst, env) {
            self.gate_instance_assigns(
                module,
                inst,
                gate,
                &gi.terms,
                gi.range.as_ref(),
                delay,
                env,
            );
        }
    }

    /// Split a gate `Inst` node's children into per-instance groups: after
    /// the gate-keyword `Name` and an optional `(strength, ...)` group, each
    /// `[name] [range] (terminals)` is one instance.
    pub(super) fn gate_instance_groups(
        &mut self,
        kids: &[SyntaxNode],
        inst: &SyntaxNode,
        env: &HashMap<String, Value>,
    ) -> Vec<GateInstance> {
        let mut groups = Vec::new();
        let mut i = self.skip_strength_group(kids, 1); // past the gate-keyword Name
        if kids.get(i).is_some_and(|k| k.kind() == SyntaxKind::Delay) {
            i += 1; // shared `#delay` of the instantiation
        }
        loop {
            if kids.get(i).is_some_and(|k| k.kind() == SyntaxKind::Name) {
                i += 1; // instance name (unused: assigns carry no instance label)
            }
            let mut range = None;
            if kids.get(i).is_some_and(|k| k.kind() == SyntaxKind::Range) {
                range = Some(kids[i].clone());
                i += 1;
            }
            match self.gate_terminals(kids, &mut i, inst, env) {
                Some(terms) => groups.push(GateInstance { range, terms }),
                None => return groups,
            }
            if kids
                .get(i)
                .is_some_and(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ",")
            {
                i += 1;
                continue;
            }
            break;
        }
        groups
    }

    /// Skip an optional drive-strength group `(strong1, pull0)` starting at
    /// `i`: a `(` whose first inner token is a strength keyword.
    fn skip_strength_group(&self, kids: &[SyntaxNode], mut i: usize) -> usize {
        if kids
            .get(i)
            .is_some_and(|k| k.kind() == SyntaxKind::Punct && self.text(k) == "(")
            && kids
                .get(i + 1)
                .is_some_and(|k| k.kind() == SyntaxKind::Ident && is_strength_text(&self.text(k)))
        {
            i += 1;
            while i < kids.len()
                && !(kids[i].kind() == SyntaxKind::Punct && self.text(&kids[i]) == ")")
            {
                i += 1;
            }
            i += 1; // past `)`
        }
        i
    }

    /// Consume one `(terminals)` group starting at `i` (which must point at
    /// `(`); returns the lowered terminals, or None after reporting.
    fn gate_terminals(
        &mut self,
        kids: &[SyntaxNode],
        i: &mut usize,
        inst: &SyntaxNode,
        env: &HashMap<String, Value>,
    ) -> Option<Vec<Expr>> {
        if !(kids
            .get(*i)
            .is_some_and(|k| k.kind() == SyntaxKind::Punct && self.text(k) == "("))
        {
            self.err(inst.span(), "expected `(` of a gate instance");
            return None;
        }
        *i += 1;
        let mut terms = Vec::new();
        while *i < kids.len()
            && !(kids[*i].kind() == SyntaxKind::Punct && self.text(&kids[*i]) == ")")
        {
            if kids[*i].kind() == SyntaxKind::PortConn {
                match self.lower_conn(&kids[*i], env) {
                    Conn::Positional(e) => terms.push(e),
                    Conn::ByName(n) => match self.sig_id(&n) {
                        Some(id) => terms.push(Expr::Sig(id)),
                        None => self.err(kids[*i].span(), format!("unknown gate terminal '{n}'")),
                    },
                    _ => self.err(kids[*i].span(), "gate terminals are positional"),
                }
            }
            *i += 1;
        }
        *i += 1; // past `)`
        Some(terms)
    }

    /// Emit the continuous assigns for one gate instance. `range`
    /// (`and g[3:0] (...)`) unrolls per bit.
    #[allow(clippy::too_many_arguments)]
    fn gate_instance_assigns(
        &mut self,
        module: &mut ModuleIr,
        inst: &SyntaxNode,
        gate: &str,
        terms: &[Expr],
        range: Option<&SyntaxNode>,
        delay: u64,
        env: &HashMap<String, Value>,
    ) {
        if let Some(bits) = range.map(|r| self.range_indices(r, env)) {
            let Some(bits) = bits else { return };
            for b in bits {
                let idx = Expr::Lit(Value::from_u64(32, b as u64));
                let bterms: Vec<Expr> = terms
                    .iter()
                    .map(|t| Expr::Idx {
                        e: Box::new(t.clone()),
                        i: Box::new(idx.clone()),
                    })
                    .collect();
                self.gate_scalar_assigns(module, inst, gate, &bterms, delay);
            }
            return;
        }
        self.gate_scalar_assigns(module, inst, gate, terms, delay);
    }

    /// Const-eval a gate instance range `[msb:lsb]` to its index set.
    pub(super) fn range_indices(
        &mut self,
        r: &SyntaxNode,
        env: &HashMap<String, Value>,
    ) -> Option<Vec<usize>> {
        let exprs: Vec<Expr> = real_children(r)
            .into_iter()
            .filter(|c| super::is_expr_node(c.kind()))
            .map(|c| self.lower_expr(&c, env))
            .collect();
        if exprs.len() != 2 {
            self.err(r.span(), "gate instance range must be `[msb:lsb]`");
            return None;
        }
        let (Some(a), Some(b)) = (self.ce(&exprs[0], env), self.ce(&exprs[1], env)) else {
            self.err(r.span(), "gate instance range must be constant");
            return None;
        };
        let (a, b) = (a.to_u64()?, b.to_u64()?);
        let (lo, hi) = (a.min(b) as usize, a.max(b) as usize);
        Some((lo..=hi).collect())
    }

    /// Dispatch one single-bit (or whole-signal, range-less) gate instance to
    /// its family lowering.
    fn gate_scalar_assigns(
        &mut self,
        module: &mut ModuleIr,
        inst: &SyntaxNode,
        gate: &str,
        terms: &[Expr],
        delay: u64,
    ) {
        match gate {
            "and" | "nand" | "or" | "nor" | "xor" | "xnor" => {
                self.gate_logic_assigns(module, inst, gate, terms, delay)
            }
            "buf" | "not" => self.gate_buf_not(module, inst, gate, terms, delay),
            "bufif0" | "bufif1" | "notif0" | "notif1" => {
                self.gate_tristate(module, inst, gate, terms, delay)
            }
            "pullup" | "pulldown" => self.gate_pull(inst, gate, terms),
            "tran" | "rtran" => self.gate_switch(module, inst, gate, terms, false, delay),
            "tranif0" | "tranif1" | "rtranif0" | "rtranif1" => {
                self.gate_switch(module, inst, gate, terms, true, delay)
            }
            _ => self.err(inst.span(), format!("unsupported gate '{gate}'")),
        }
    }

    /// `and`/`nand`/`or`/`nor`/`xor`/`xnor`: first terminal is the output, the
    /// rest are inputs folded with the gate's bitwise op (nand/nor/xnor invert).
    fn gate_logic_assigns(
        &mut self,
        module: &mut ModuleIr,
        inst: &SyntaxNode,
        gate: &str,
        terms: &[Expr],
        delay: u64,
    ) {
        if terms.len() < 2 {
            self.err(
                inst.span(),
                format!("{gate} gate needs an output and an input"),
            );
            return;
        }
        let op = match gate {
            "and" | "nand" => BinOp::BAnd,
            "or" | "nor" => BinOp::BOr,
            _ => BinOp::BXor,
        };
        let mut rhs = terms[1].clone();
        for t in &terms[2..] {
            rhs = Expr::Bin {
                op,
                l: Box::new(rhs),
                r: Box::new(t.clone()),
            };
        }
        if matches!(gate, "nand" | "nor" | "xnor") {
            rhs = Expr::Un {
                op: UnOp::BNot,
                e: Box::new(rhs),
            };
        }
        self.push_gate_assign(module, terms[0].clone(), rhs, delay);
    }

    /// `buf`/`not`: all terminals but the last are outputs; the last is input.
    fn gate_buf_not(
        &mut self,
        module: &mut ModuleIr,
        inst: &SyntaxNode,
        gate: &str,
        terms: &[Expr],
        delay: u64,
    ) {
        if terms.len() < 2 {
            self.err(
                inst.span(),
                format!("{gate} gate needs an output and an input"),
            );
            return;
        }
        let inp = &terms[terms.len() - 1];
        for o in &terms[..terms.len() - 1] {
            let rhs = if gate == "not" {
                Expr::Un {
                    op: UnOp::BNot,
                    e: Box::new(inp.clone()),
                }
            } else {
                inp.clone()
            };
            self.push_gate_assign(module, o.clone(), rhs, delay);
        }
    }

    /// `bufif0`/`bufif1`/`notif0`/`notif1`: `(output, input, control)` —
    /// control 1/0 enables (inverting for notif*), unknown control drives x,
    /// disabled drives z.
    fn gate_tristate(
        &mut self,
        module: &mut ModuleIr,
        inst: &SyntaxNode,
        gate: &str,
        terms: &[Expr],
        delay: u64,
    ) {
        if terms.len() != 3 {
            self.err(inst.span(), format!("{gate} gate needs 3 terminals"));
            return;
        }
        let w = self.target_width(module, &terms[0]);
        let en1 = gate.ends_with('1');
        let mut val = terms[1].clone();
        if gate.starts_with("notif") {
            val = Expr::Un {
                op: UnOp::BNot,
                e: Box::new(val),
            };
        }
        let rhs = Expr::Cond {
            c: Box::new(self.ctrl_is(&terms[2], en1)),
            t: Box::new(val),
            e: Box::new(Expr::Cond {
                c: Box::new(self.ctrl_is(&terms[2], !en1)),
                t: Box::new(Expr::Lit(Value::from_bits(vec![VZ; w]))),
                e: Box::new(Expr::Lit(Value::from_bits(vec![VX; w]))),
            }),
        };
        self.push_gate_assign(module, terms[0].clone(), rhs, delay);
    }

    /// `ctrl === level` as a strict 1-bit compare.
    fn ctrl_is(&self, ctrl: &Expr, level: bool) -> Expr {
        Expr::Bin {
            op: BinOp::EqStrict,
            l: Box::new(ctrl.clone()),
            r: Box::new(Expr::Lit(Value::from_u64(1, level as u64))),
        }
    }

    /// `pullup`/`pulldown`: record the pull driver for the resolved-net merge.
    fn gate_pull(&mut self, inst: &SyntaxNode, gate: &str, terms: &[Expr]) {
        if terms.len() != 1 {
            self.err(inst.span(), format!("{gate} gate needs 1 terminal"));
            return;
        }
        match &terms[0] {
            Expr::Sig(id) => self
                .netres
                .pull_drivers
                .push((*id, if gate == "pullup" { V1 } else { V0 })),
            _ => self.err(inst.span(), "pullup/pulldown target must be a whole net"),
        }
    }

    /// `tran`/`rtran` (always on) and `tranif0`/`tranif1`/`rtranif*` (gated):
    /// mutual assigns between the two terminals; the endpoints opt out of
    /// resolved-net merging (a resolution cycle would read x), so the assign
    /// worklist converges them as plain last-write-wins.
    fn gate_switch(
        &mut self,
        module: &mut ModuleIr,
        inst: &SyntaxNode,
        gate: &str,
        terms: &[Expr],
        gated: bool,
        delay: u64,
    ) {
        let n = if gated { 3 } else { 2 };
        if terms.len() != n {
            self.err(inst.span(), format!("{gate} switch needs {n} terminals"));
            return;
        }
        let en1 = gate.ends_with('1');
        let (rhs0, rhs1) = if gated {
            let on = self.ctrl_is(&terms[2], en1);
            let w0 = self.target_width(module, &terms[0]);
            let w1 = self.target_width(module, &terms[1]);
            (
                Expr::Cond {
                    c: Box::new(on.clone()),
                    t: Box::new(terms[1].clone()),
                    e: Box::new(Expr::Lit(Value::from_bits(vec![VZ; w0]))),
                },
                Expr::Cond {
                    c: Box::new(on),
                    t: Box::new(terms[0].clone()),
                    e: Box::new(Expr::Lit(Value::from_bits(vec![VZ; w1]))),
                },
            )
        } else {
            (terms[1].clone(), terms[0].clone())
        };
        if let Expr::Sig(id) = &terms[0] {
            self.netres.switch_nets.insert(*id);
        }
        if let Expr::Sig(id) = &terms[1] {
            self.netres.switch_nets.insert(*id);
        }
        self.push_gate_assign(module, terms[0].clone(), rhs0, delay);
        self.push_gate_assign(module, terms[1].clone(), rhs1, delay);
    }

    fn push_gate_assign(&mut self, module: &mut ModuleIr, lhs: Expr, rhs: Expr, delay: u64) {
        // Gate primitives resolve to kernel call assigns synthesized from the
        // gate's semantics, not one source-level assignment statement.
        self.push_cont_assign(module, lhs, rhs, delay, None);
    }

    /// Declared width of an assign target when it is a plain signal.
    fn target_width(&self, module: &ModuleIr, lhs: &Expr) -> usize {
        match lhs {
            Expr::Sig(id) => module
                .signals
                .get(*id as usize)
                .map(|s| s.width)
                .unwrap_or(1)
                .max(1),
            _ => 1,
        }
    }

    /// Merge every continuous assign driving a resolved net (`wand`/`wor`/
    /// `tri`/...) into one `$resolve_*` call, with the pull/idle value as the
    /// last argument. Runs once per module after all items are lowered.
    /// Drivers that write only a slice/bit of the net are left as plain
    /// assigns (rare); drivers arriving through instance ports are not
    /// visible here and keep last-write-wins semantics.
    pub(super) fn merge_resolved_nets(&mut self, module: &mut ModuleIr) {
        let mut entries: Vec<(SigId, NetKind)> = self
            .netres
            .resolved_nets
            .iter()
            .map(|(k, v)| (*k, *v))
            .collect();
        // Implicit resolved nets: a plain `wire` driven by more than one
        // whole-signal continuous assign resolves like `tri` (IEEE 1364
        // §5.4/§7.1 — multiple drivers on an implicit net).
        let mut wire_drivers: HashMap<SigId, usize> = HashMap::new();
        for a in &module.assigns {
            if let Expr::Sig(s) = &a.lhs {
                if matches!(
                    module.signals.get(*s as usize).map(|x| x.kind),
                    Some(SigKind::Wire)
                ) {
                    *wire_drivers.entry(*s).or_insert(0) += 1;
                }
            }
        }
        for (sig, n) in wire_drivers {
            if n > 1
                && !self.netres.resolved_nets.contains_key(&sig)
                && !self.netres.switch_nets.contains(&sig)
            {
                entries.push((sig, NetKind::Tri));
            }
        }
        if entries.is_empty() {
            return;
        }
        entries.sort_unstable();
        for (sig, kind) in entries {
            if self.netres.switch_nets.contains(&sig) {
                continue; // tran/tranif endpoints keep plain last-write-wins
            }
            self.merge_one_net(module, sig, kind);
        }
    }

    /// Replace all whole-signal assigns to `sig` with one `$resolve_*`
    /// assign: driver RHSs become the call arguments, the pull/idle bit the
    /// last one.
    fn merge_one_net(&mut self, module: &mut ModuleIr, sig: SigId, kind: NetKind) {
        let w = module
            .signals
            .get(sig as usize)
            .map(|s| s.width)
            .unwrap_or(1)
            .max(1);
        let mut drivers: Vec<usize> = Vec::new();
        for (i, a) in module.assigns.iter().enumerate() {
            if matches!(&a.lhs, Expr::Sig(s) if *s == sig) {
                drivers.push(i);
            }
        }
        let idle = self.idle_bit_for(sig, kind, w);
        let mut args: Vec<Expr> = drivers
            .iter()
            .map(|i| module.assigns[*i].rhs.clone())
            .collect();
        args.push(Expr::Lit(Value::from_bits(vec![idle; w])));
        for i in drivers.iter().rev() {
            module.assigns.remove(*i);
        }
        module.assigns.push(AssignIr {
            lhs: Expr::Sig(sig),
            rhs: Expr::Call {
                name: kind.resolve_fn().to_string(),
                args,
                shapes: Vec::new(),
            },
            at: None,
        });
    }

    /// The value a bit of `sig` reads when no driver holds it: pull
    /// conflict pulls to x, a single pull decides, otherwise the net type's
    /// idle value applies.
    fn idle_bit_for(&self, sig: SigId, kind: NetKind, w: usize) -> u8 {
        let _ = w;
        let pulls: Vec<u8> = self
            .netres
            .pull_drivers
            .iter()
            .filter(|(s, _)| *s == sig)
            .map(|(_, b)| *b)
            .collect();
        if pulls.contains(&V1) && pulls.contains(&V0) {
            VX
        } else if pulls.contains(&V1) {
            V1
        } else if pulls.contains(&V0) {
            V0
        } else {
            kind.idle_bit()
        }
    }
}
