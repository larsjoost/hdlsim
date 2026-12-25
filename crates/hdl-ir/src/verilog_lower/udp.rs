//! User-defined primitives (UDPs, IEEE 1364-2005 ch. 9): parsing the
//! `primitive … table … endtable endprimitive` declaration into a table the
//! instantiation lowering evaluates — combinational UDPs become one
//! continuous assign (a Cond chain over the table entries), sequential UDPs
//! become an `always` process over an internal state bit plus a continuous
//! assign of the state to the output terminal.
//! Split out of `verilog_lower.rs` to keep it at its standards baseline.

use std::collections::HashMap;

use super::{is_expr_node, real_children, Lower};
use crate::ir::{
    AssignIr, Edge, EdgeKind, Expr, ModuleIr, ProcKind, ProcessIr, Sens, SigId, SigKind, SignalIr,
    Stmt,
};
use crate::value::{BinOp, Value, V0, V1, VX, VZ};
use hdl_syntax::cst::SyntaxNode;
use hdl_syntax::kinds::SyntaxKind;

/// One parsed UDP: port structure plus the table.
#[derive(Clone, Debug)]
pub(crate) struct UdpDef {
    /// Input port names (the port list's first name is the output).
    pub inputs: Vec<String>,
    /// Sequential UDP: the output is a `reg` with a table state field.
    pub sequential: bool,
    pub init: Option<Value>,
    pub entries: Vec<UdpEntry>,
}

/// One table row: input symbols, optional current-state symbol
/// (sequential), and the output symbol.
#[derive(Clone, Debug)]
pub(crate) struct UdpEntry {
    pub inputs: Vec<UdpSym>,
    pub state: Option<UdpSym>,
    pub output: UdpSym,
}

/// A UDP table symbol: level, wildcard, or edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UdpSym {
    V0,
    V1,
    X,
    Z,
    /// `?` — matches anything.
    Any,
    /// `b` — matches 0 or 1.
    B,
    /// `-` — no change (sequential tables).
    Dash,
    /// Edge `(ab)`, e.g. `(01)` rising.
    Edge(char, char),
}

impl UdpSym {
    fn from_token_text(t: &str) -> Option<UdpSym> {
        Some(match t {
            "0" => UdpSym::V0,
            "1" => UdpSym::V1,
            "x" => UdpSym::X,
            "z" => UdpSym::Z,
            "b" => UdpSym::B,
            "l" => UdpSym::V0,
            "h" => UdpSym::V1,
            _ => return None,
        })
    }

    fn bit(self) -> u8 {
        match self {
            UdpSym::V0 => V0,
            UdpSym::V1 => V1,
            UdpSym::X => VX,
            UdpSym::Z => VZ,
            _ => VX,
        }
    }

    fn ch(self) -> char {
        match self {
            UdpSym::V0 => '0',
            UdpSym::V1 => '1',
            UdpSym::X => 'x',
            UdpSym::Z => 'z',
            UdpSym::Any => '?',
            UdpSym::B => 'b',
            UdpSym::Dash => '-',
            UdpSym::Edge(a, b) => {
                let _ = b;
                a
            }
        }
    }
}

impl<'a> Lower<'a> {
    /// Register one `primitive … endprimitive` declaration.
    pub(super) fn lower_udp_decl(&mut self, u: &SyntaxNode, env: &HashMap<String, Value>) {
        let kids = real_children(u);
        // Children: `primitive` Ident, Name(udp), port-list Names, Decls,
        // then the raw table tokens.
        let name_pos = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Name)
            .unwrap_or(0);
        let name = self.text(&kids[name_pos]);
        let mut def = UdpDef {
            inputs: Vec::new(),
            sequential: false,
            init: None,
            entries: Vec::new(),
        };
        // The port-list Names come before the first Decl; the first is the
        // output, the rest the inputs.
        let mut port_names: Vec<String> = Vec::new();
        let mut table_start = None;
        for (i, k) in kids.iter().enumerate().skip(name_pos + 1) {
            match k.kind() {
                SyntaxKind::Name if table_start.is_none() => port_names.push(self.text(k)),
                SyntaxKind::Decl => self.udp_port_decl(k, &mut def, env),
                SyntaxKind::Ident if self.text(k) == "table" => {
                    table_start = Some(i + 1);
                    break;
                }
                _ => {}
            }
        }
        if let Some(start) = table_start {
            def.entries = self.udp_table_entries(&kids[start..]);
        }
        // The port list is authoritative for the input names.
        if port_names.len() > 1 {
            def.inputs = port_names[1..].to_vec();
        }
        self.udps.insert(name, def);
    }

    /// One `Decl` inside a UDP: `output o;` / `input a, b;` / `reg q;` /
    /// `initial q = v;`.
    fn udp_port_decl(&mut self, d: &SyntaxNode, def: &mut UdpDef, env: &HashMap<String, Value>) {
        let dk = real_children(d);
        let kw = dk
            .iter()
            .find(|k| k.kind() == SyntaxKind::Ident)
            .map(|k| self.text(k))
            .unwrap_or_default();
        match kw.as_str() {
            // `output o;` — the name is already in the port list.
            "input" => {
                for k in &dk {
                    if k.kind() == SyntaxKind::Name {
                        def.inputs.push(self.text(k));
                    }
                }
            }
            "reg" => def.sequential = true,
            "initial" => {
                // The value is the first expression after the `=` punct (the
                // declared name before it is also an expr-shaped node).
                let eq = dk
                    .iter()
                    .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == "=");
                if let Some(eq) = eq {
                    if let Some(e) = dk[eq + 1..].iter().find(|k| is_expr_node(k.kind())) {
                        let ex = self.lower_expr(e, env);
                        def.init = self.ce(&ex, env);
                    }
                }
            }
            _ => {}
        }
    }

    /// Parse the raw table tokens (between `table` and `endtable`) into
    /// entries: symbol groups separated by `:` and terminated by `;`.
    fn udp_table_entries(&self, toks: &[SyntaxNode]) -> Vec<UdpEntry> {
        let mut entries = Vec::new();
        let mut fields: Vec<Vec<UdpSym>> = Vec::new();
        let mut cur: Vec<UdpSym> = Vec::new();
        let mut i = 0;
        while i < toks.len() {
            let k = &toks[i];
            if k.kind() == SyntaxKind::Ident && self.text(k) == "endtable" {
                break;
            }
            if k.kind() == SyntaxKind::Punct && self.text(k) == ":" {
                fields.push(std::mem::take(&mut cur));
            } else if k.kind() == SyntaxKind::Punct && self.text(k) == ";" {
                fields.push(std::mem::take(&mut cur));
                if let Some(e) = self.udp_entry_from_fields(&fields) {
                    entries.push(e);
                }
                fields.clear();
            } else if k.kind() == SyntaxKind::Punct && self.text(k) == "(" {
                // Edge symbol `(ab)`: symbols up to `)`. The lexer emits `01`
                // as one IntLiteral, so split multi-char literals into chars.
                let mut chars = Vec::new();
                i += 1;
                while i < toks.len()
                    && !(toks[i].kind() == SyntaxKind::Punct && self.text(&toks[i]) == ")")
                {
                    if toks[i].kind() == SyntaxKind::IntLiteral {
                        chars.extend(self.text(&toks[i]).chars());
                    } else if let Some(s) = self.udp_sym_token(&toks[i]) {
                        chars.push(s.ch());
                    }
                    i += 1;
                }
                if chars.len() == 2 {
                    cur.push(UdpSym::Edge(chars[0], chars[1]));
                }
            } else if let Some(s) = self.udp_sym_token(k) {
                cur.push(s);
            }
            i += 1;
        }
        entries
    }

    /// One symbol token → `UdpSym` (`0 1 x z b l h`, `?`, `-`).
    fn udp_sym_token(&self, k: &SyntaxNode) -> Option<UdpSym> {
        match k.kind() {
            SyntaxKind::IntLiteral | SyntaxKind::Ident => UdpSym::from_token_text(&self.text(k)),
            SyntaxKind::Punct => match self.text(k).as_str() {
                "?" => Some(UdpSym::Any),
                "-" => Some(UdpSym::Dash),
                _ => None,
            },
            _ => None,
        }
    }

    /// Split one entry's fields into inputs/state/output. Combinational
    /// entries have `[inputs…, output]`; sequential `[inputs…, state, output]`.
    fn udp_entry_from_fields(&self, fields: &[Vec<UdpSym>]) -> Option<UdpEntry> {
        if fields.len() == 2 {
            let output = fields[1].first().copied()?;
            Some(UdpEntry {
                inputs: fields[0].clone(),
                state: None,
                output,
            })
        } else if fields.len() == 3 {
            let state = fields[1].first().copied();
            let output = fields[2].first().copied()?;
            Some(UdpEntry {
                inputs: fields[0].clone(),
                state,
                output,
            })
        } else {
            None
        }
    }

    /// Lower a whole UDP instantiation statement: split the shared gate
    /// grammar into per-instance groups, then lower each group.
    pub(super) fn lower_udp_inst_stmt(
        &mut self,
        module: &mut ModuleIr,
        inst: &SyntaxNode,
        name: &str,
        env: &HashMap<String, Value>,
    ) {
        let Some(def) = self.udps.get(name).cloned() else {
            return;
        };
        let kids = real_children(inst);
        let delay = kids
            .iter()
            .find(|k| k.kind() == SyntaxKind::Delay)
            .map(|d| self.delay_fs(d, env))
            .unwrap_or(0);
        for gi in self.gate_instance_groups(&kids, inst, env) {
            self.lower_udp_inst(
                module,
                name,
                &def,
                &gi.terms,
                gi.range.as_ref(),
                inst.span(),
                delay,
                env,
            );
        }
    }

    /// Lower one UDP instance group (`udp_name [range] (out, in…);`) to
    /// assigns (+ a process for sequential UDPs).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn lower_udp_inst(
        &mut self,
        module: &mut ModuleIr,
        name: &str,
        def: &UdpDef,
        terms: &[Expr],
        range: Option<&SyntaxNode>,
        span: hdl_syntax::source::Span,
        delay: u64,
        env: &HashMap<String, Value>,
    ) {
        let terms = terms.to_vec();
        if terms.len() < 1 + def.inputs.len() {
            self.err(
                span,
                format!("udp '{name}' needs {} terminals", 1 + def.inputs.len()),
            );
            return;
        }
        let Some(bits) = self.udp_bits(range, &terms, module, env) else {
            return;
        };
        for b in bits {
            let bterms = bit_terms(&terms, b);
            if def.sequential {
                self.lower_udp_seq(module, name, def, &bterms, b);
            } else {
                self.lower_udp_comb(module, def, &bterms, delay);
            }
        }
    }

    /// The bit indices of one UDP instance: an explicit range unrolls per
    /// bit; a range-less instance over a multi-bit output terminal unrolls
    /// over its width, like a gate.
    fn udp_bits(
        &mut self,
        range: Option<&SyntaxNode>,
        terms: &[Expr],
        module: &ModuleIr,
        env: &HashMap<String, Value>,
    ) -> Option<Vec<Option<usize>>> {
        match range {
            Some(r) => self
                .range_indices(r, env)
                .map(|v| v.into_iter().map(Some).collect()),
            None => {
                let w = match &terms[0] {
                    Expr::Sig(id) => module.signals[*id as usize].width,
                    _ => 1,
                };
                Some(if w > 1 {
                    (0..w).map(Some).collect()
                } else {
                    vec![None]
                })
            }
        }
    }

    /// Combinational UDP: one continuous assign, a Cond chain over entries.
    fn lower_udp_comb(&mut self, module: &mut ModuleIr, def: &UdpDef, terms: &[Expr], delay: u64) {
        let inputs = &terms[1..];
        let mut acc = Expr::Lit(Value::from_bit(VX));
        for e in def.entries.iter().rev() {
            acc = Expr::Cond {
                c: Box::new(self.entry_cond(e, inputs, None)),
                t: Box::new(Expr::Lit(Value::from_bit(e.output.bit()))),
                e: Box::new(acc),
            };
        }
        let lhs = terms[0].clone();
        self.push_cont_assign(module, lhs, acc, delay, None);
    }

    /// Sequential UDP: an internal state bit (init from the UDP's `initial`),
    /// a continuous assign of the state to the output, and an `always`
    /// process evaluating the table on any input change.
    fn lower_udp_seq(
        &mut self,
        module: &mut ModuleIr,
        name: &str,
        def: &UdpDef,
        terms: &[Expr],
        bit: Option<usize>,
    ) {
        let state = self.udp_state_sig(name, bit, def.init.clone());
        module.assigns.push(AssignIr {
            lhs: terms[0].clone(),
            rhs: state.clone(),
            at: None,
        });
        let inputs = &terms[1..];
        let mut body = Stmt::Null;
        for e in def.entries.iter().rev() {
            // `-` (no change) matches: keep the state, assign nothing.
            let then = if e.output == UdpSym::Dash {
                Stmt::Null
            } else {
                Stmt::Assign {
                    lhs: state.clone(),
                    rhs: Expr::Lit(Value::from_bit(e.output.bit())),
                    nba: false,
                }
            };
            body = Stmt::If {
                cond: self.entry_cond(e, inputs, Some(&state)),
                then: Box::new(then),
                els: Some(Box::new(body)),
            };
        }
        let sens = Sens::List(
            inputs
                .iter()
                .filter_map(sens_sig)
                .map(|sig| Edge {
                    sig,
                    kind: EdgeKind::Any,
                    iff: None,
                })
                .collect(),
        );
        module.processes.push(ProcessIr {
            kind: ProcKind::Always,
            sens,
            body,
            label: String::new(),
            origin: format!("udp {name}"),
            gen_scope: self.gen_path.join("."),
            initial: false,
        });
    }

    /// Allocate the internal 1-bit state signal of a sequential UDP
    /// instance (per-bit name for range instances), returning its expr.
    fn udp_state_sig(&mut self, name: &str, bit: Option<usize>, init: Option<Value>) -> Expr {
        let state_name = match bit {
            Some(b) => format!("{}{name}_{b}_state", crate::internal_names::UDP_PREFIX),
            None => format!("{}{name}_state", crate::internal_names::UDP_PREFIX),
        };
        let state_id = (self.extra_base + self.extra_signals.len()) as SigId;
        self.extra_signals.push(SignalIr {
            name: state_name.clone(),
            width: 1,
            kind: SigKind::Wire,
            init,
            mem: None,
            signed: false,
            origin: crate::ir::SignalOrigin::Hidden,
            res_fn: None,
            dims: Vec::new(),
        });
        self.names.insert(state_name, state_id);
        Expr::Sig(state_id)
    }

    /// The match condition of one table entry: AND of the input-symbol
    /// matches, plus the current-state symbol for sequential UDPs.
    fn entry_cond(&self, e: &UdpEntry, inputs: &[Expr], state: Option<&Expr>) -> Expr {
        let mut cond = Expr::Lit(Value::from_u64(1, 1));
        for (sym, t) in e.inputs.iter().zip(inputs.iter()) {
            cond = Expr::Bin {
                op: BinOp::LogAnd,
                l: Box::new(cond),
                r: Box::new(self.sym_match(*sym, t)),
            };
        }
        if let (Some(s), Some(st)) = (e.state, state) {
            cond = Expr::Bin {
                op: BinOp::LogAnd,
                l: Box::new(cond),
                r: Box::new(self.sym_match(s, st)),
            };
        }
        cond
    }

    /// One table-symbol match against a (1-bit) terminal expression.
    fn sym_match(&self, sym: UdpSym, t: &Expr) -> Expr {
        let t1 = Expr::Resize {
            e: Box::new(t.clone()),
            width: 1,
            signed: false,
        };
        match sym {
            UdpSym::Any | UdpSym::Dash => Expr::Lit(Value::from_u64(1, 1)),
            UdpSym::B => Expr::Bin {
                op: BinOp::LogOr,
                l: Box::new(eq_bit(&t1, V0)),
                r: Box::new(eq_bit(&t1, V1)),
            },
            UdpSym::Edge(a, b) => {
                // Edge probes need a bare signal (kernel eval_edge/eval_prev);
                // on a non-signal terminal fall back to a level match.
                let sig = sens_sig(t).map(Expr::Sig);
                match (a, b) {
                    ('0', '1') => sig
                        .map(|s| Expr::Rising(Box::new(s)))
                        .unwrap_or_else(|| eq_bit(&t1, V1)),
                    ('1', '0') => sig
                        .map(|s| Expr::Falling(Box::new(s)))
                        .unwrap_or_else(|| eq_bit(&t1, V0)),
                    (a, b) => match sig {
                        Some(s) => Expr::Bin {
                            op: BinOp::LogAnd,
                            l: Box::new(Expr::Bin {
                                op: BinOp::EqStrict,
                                l: Box::new(Expr::Prev(Box::new(s.clone()))),
                                r: Box::new(Expr::Lit(Value::from_bit(sym_char_bit(a)))),
                            }),
                            r: Box::new(Expr::Bin {
                                op: BinOp::EqStrict,
                                l: Box::new(s),
                                r: Box::new(Expr::Lit(Value::from_bit(sym_char_bit(b)))),
                            }),
                        },
                        None => eq_bit(&t1, sym_char_bit(b)),
                    },
                }
            }
            s => eq_bit(&t1, s.bit()),
        }
    }
}

/// `t === bit` as a strict 1-bit compare.
fn eq_bit(t: &Expr, b: u8) -> Expr {
    Expr::Bin {
        op: BinOp::EqStrict,
        l: Box::new(t.clone()),
        r: Box::new(Expr::Lit(Value::from_bit(b))),
    }
}

/// The base signal of an expression for the sensitivity list.
fn sens_sig(e: &Expr) -> Option<SigId> {
    match e {
        Expr::Sig(s) => Some(*s),
        Expr::Idx { e, .. } | Expr::Sel { e, .. } => sens_sig(e),
        _ => None,
    }
}

fn sym_char_bit(c: char) -> u8 {
    match c {
        '1' => V1,
        'x' => VX,
        'z' => VZ,
        _ => V0,
    }
}

/// One terminal list unrolled to bit `b` (`None` = whole signal).
fn bit_terms(terms: &[Expr], b: Option<usize>) -> Vec<Expr> {
    match b {
        Some(bit) => terms
            .iter()
            .map(|t| Expr::Idx {
                e: Box::new(t.clone()),
                i: Box::new(Expr::Lit(Value::from_u64(32, bit as u64))),
            })
            .collect(),
        None => terms.to_vec(),
    }
}
