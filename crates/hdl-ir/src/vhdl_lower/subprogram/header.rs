//! The CST-side subprogram header splitter: the bare name (operator-symbol
//! subprograms are quoted string literals wrapped in a Name node), return
//! type mark, declarative items, nested subprograms, and statement nodes —
//! plus the PortDecl interface splitter (`formal_parts`) and interface
//! defaults. Split out of `subprogram.rs` to keep the module at its size
//! baseline (pure move, no logic changes).

use super::*;

impl<'a> Lower<'a> {
    /// VHDL-2019 `return rv_t of elem_t`: register the return type mark as
    /// an alias of an array of the `of` element type, so the mark resolves
    /// when the formal loop reads it. A missing element type falls back to
    /// the unsigned-vector default.
    fn register_of_return_alias(
        &mut self,
        ret_mark: &Option<SyntaxNode>,
        of_mark: &Option<SyntaxNode>,
    ) {
        if let (Some(rm), Some(om)) = (ret_mark, of_mark) {
            let rn = self.kw(rm).to_ascii_lowercase();
            let on = self.kw(om).to_ascii_lowercase();
            let ti = self
                .types
                .get(&on)
                .cloned()
                .unwrap_or(TypeInfo::Vector { signed: false });
            self.types.insert(rn, ti);
        }
    }

    /// Split a subprogram's CST into its syntactic parts, registering a
    /// VHDL-2019 subprogram-generic clause if present. `None` for a
    /// nameless (malformed) subprogram.
    pub(super) fn split_subprogram_header(&mut self, f: &SyntaxNode) -> Option<SubprogramHeader> {
        let kids = real_children(f);
        let mut name = String::new();
        let mut ret_mark: Option<SyntaxNode> = None;
        let mut of_mark: Option<SyntaxNode> = None;
        let mut decl_nodes: Vec<SyntaxNode> = Vec::new();
        let mut nested_fns: Vec<SyntaxNode> = Vec::new();
        let mut stmt_nodes: Vec<SyntaxNode> = Vec::new();
        let mut seen_return = false;
        let mut seen_of = false;
        let mut seen_begin = false;
        for k in &kids {
            match k.kind() {
                SyntaxKind::Ident if self.kw(k) == "return" => seen_return = true,
                SyntaxKind::Ident if self.kw(k) == "of" && seen_return => seen_of = true,
                SyntaxKind::Ident if self.kw(k) == "begin" => seen_begin = true,
                // Operator-symbol subprogram (`FUNCTION "+" (...)`): the
                // parser wraps the quoted name in a Name node; strip the
                // quotes so uses and calls dispatch by the bare operator.
                SyntaxKind::Name if !seen_return && name.is_empty() => {
                    name = self.text(k).trim_matches('"').to_string();
                }
                // VHDL-2019 subprogram generic clause (`function f generic
                // (type T) parameter ...`): register its type formals so the
                // parameter list (`a : T`, `b : a'subtype`) resolves.
                SyntaxKind::GenericClause if !seen_begin => {
                    let _ = self.lower_generic_decls(k, &HashMap::new());
                }
                SyntaxKind::Name if seen_return && !seen_begin && ret_mark.is_none() => {
                    ret_mark = Some(k.clone())
                }
                // VHDL-2019 `return rv_t of std_logic_vector`: the `of` clause
                // names the element type; the return type mark is an alias of
                // an array of it (register before resolving the mark below).
                SyntaxKind::Name if seen_of && !seen_begin && of_mark.is_none() => {
                    of_mark = Some(k.clone())
                }
                // Declarative items in textual order: each may reference the
                // ones before it (params, types, constants, locals).
                _ if !seen_begin && is_decl_item(k.kind()) => decl_nodes.push(k.clone()),
                // Nested function declarations (`impure function f return t is
                // ...`) — lowered after the outer slot map is installed below,
                // so outer parameters/locals are visible via the names stack.
                SyntaxKind::Function if !seen_begin => nested_fns.push(k.clone()),
                _ if seen_begin && is_stmt_node(k.kind()) => stmt_nodes.push(k.clone()),
                _ => {}
            }
        }
        if name.is_empty() {
            return None;
        }
        self.register_of_return_alias(&ret_mark, &of_mark);
        Some(SubprogramHeader {
            name,
            ret_mark,
            decl_nodes,
            nested_fns,
            stmt_nodes,
        })
    }

    /// Split one PortDecl interface into its formals' names, type mark, and
    /// optional range constraint, plus the formals' mode (`in`/`out`/`inout`)
    /// and object class (`signal`/`variable`/`constant`, LRM 1076 §4.3).
    pub(super) fn formal_parts(
        &self,
        pd: &SyntaxNode,
    ) -> (
        Vec<String>,
        Option<SyntaxNode>,
        Option<SyntaxNode>,
        ArgMode,
        FormalClass,
    ) {
        let pk = real_children(pd);
        let colon = pk
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ":");
        // Mode keyword between the colon and the type mark (`variable x :
        // inout integer` — LRM 1076 §6.5.2); the class marker before the
        // colon is not a mode. Absent or unknown → `in`.
        let mode = colon
            .and_then(|c| self.iface_type_mark(&pk[c + 1..]))
            .and_then(|tm| pk.iter().position(|k| std::ptr::eq(k, tm)))
            .and_then(|tp| {
                pk[colon.unwrap_or(0) + 1..tp]
                    .iter()
                    .find(|k| k.kind() == SyntaxKind::Ident)
                    .map(|k| self.kw(k))
            })
            .map_or(ArgMode::In, |w| match w.as_str() {
                "inout" => ArgMode::Inout,
                "out" => ArgMode::Out,
                _ => ArgMode::In,
            });
        // Class marker before the colon (`signal s : out matrix_t`): the
        // last Ident there. Unmarked → the LRM default: `constant` for `in`
        // mode, `variable` for `out`/`inout`.
        let class = colon
            .map(|c| &pk[..c])
            .and_then(|pre| {
                pre.iter()
                    .rev()
                    .find(|k| k.kind() == SyntaxKind::Ident)
                    .map(|k| self.kw(k))
            })
            .map_or_else(
                || default_class(mode),
                |w| match w.as_str() {
                    "signal" => FormalClass::Signal,
                    "constant" => FormalClass::Constant,
                    "variable" => FormalClass::Variable,
                    _ => default_class(mode),
                },
            );
        let names: Vec<String> = pk[..colon.unwrap_or(pk.len())]
            .iter()
            .filter(|k| k.kind() == SyntaxKind::Name)
            .map(|k| self.text(k))
            .collect();
        // Type mark is the first Name after `:` — a mode keyword
        // (`inout`, `out`, …) or a `view V of` prefix may sit between.
        let tmark = colon.and_then(|c| self.iface_type_mark(&pk[c + 1..]).cloned());
        // The constraint is the node right after the type mark. Locate it
        // through the un-cloned borrow: `std::ptr::eq` compares SyntaxNode
        // struct addresses, and a cloned local would never match a slice
        // element (which silently dropped every index constraint, making
        // constrained formals look shape-bound).
        let constraint = colon
            .and_then(|c| self.iface_type_mark(&pk[c + 1..]))
            .and_then(|tm| pk.iter().position(|k| std::ptr::eq(k, tm)))
            .and_then(|i| pk.get(i + 1))
            .filter(|k| k.kind() == SyntaxKind::Range)
            .cloned();
        (names, tmark, constraint, mode, class)
    }

    /// Interface default (`a, b : natural := 3`): const-eval now and record
    /// one entry per formal of this decl — a call may omit the
    /// corresponding actual. Defaults are static expressions; one
    /// referencing a formal, a later declaration, or a name from a
    /// package hdlsim does not have (ieee.fixed_pkg formal styles) stays
    /// unrecorded (an omitted actual then reads X, as before this feature).
    /// Lower leniently: a diagnostic here would fail files that never omit
    /// these actuals. `:=` lexes as the `=` punct (same as declaration
    /// initializers).
    pub(super) fn iface_default(&mut self, pk: &[SyntaxNode], w: usize) -> Option<Value> {
        pk.iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == "=")
            .and_then(|eq| {
                pk[eq + 1..]
                    .iter()
                    .find(|k| is_expr_node(k.kind()))
                    .cloned()
            })
            .map(|e| {
                self.suppress_err += 1;
                let ex = self.lower_expr(&e, &self.consts.clone());
                self.suppress_err -= 1;
                ex
            })
            .and_then(|ex| self.ce(&ex))
            .map(|v| v.resize(w.max(1)))
    }
}

/// The LRM default object class for an unmarked interface formal:
/// `constant` for `in` mode, `variable` for `out`/`inout` (LRM 1076 §4.3).
fn default_class(mode: ArgMode) -> FormalClass {
    if mode == ArgMode::In {
        FormalClass::Constant
    } else {
        FormalClass::Variable
    }
}

/// One subprogram's syntactic parts, split from the CST: the bare name, the
/// return type mark, declarative items in textual order, nested function
/// declarations, and the statement nodes after `begin`.
pub(super) struct SubprogramHeader {
    pub(super) name: String,
    pub(super) ret_mark: Option<SyntaxNode>,
    pub(super) decl_nodes: Vec<SyntaxNode>,
    pub(super) nested_fns: Vec<SyntaxNode>,
    pub(super) stmt_nodes: Vec<SyntaxNode>,
}
