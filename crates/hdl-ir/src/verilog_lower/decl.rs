//! Module/declaration lowering helpers: diagnostics/text accessors,
//! imports, ports, and declaration width/type/range resolution.

use super::*;

impl<'a> Lower<'a> {
    pub(super) fn err(&mut self, span: Span, msg: impl Into<String>) {
        self.diags.push(Diagnostic {
            code: "E0401",
            severity: Severity::Error,
            span: Some(span),
            message: msg.into(),
            help: None,
        });
    }

    /// Node text, trimmed: `bump` attaches leading trivia to the node being
    /// started, so node spans may include surrounding whitespace. The CST stays
    /// lossless; readers trim.
    pub(super) fn text(&self, n: &SyntaxNode) -> String {
        self.db.span_text(n.span()).trim().to_string()
    }

    pub(super) fn sig_id(&self, name: &str) -> Option<SigId> {
        self.local_scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(name).copied())
            .or_else(|| self.names.get(name).copied())
    }

    pub(super) fn alloc_statement_signal(&mut self, sig: SignalIr, name: &str) -> SigId {
        let id = if self.in_function {
            let id = self.fn_next_slot as SigId;
            self.fn_next_slot += 1;
            self.fn_extra_locals.push(sig);
            id
        } else {
            let id = (self.extra_base + self.extra_signals.len()) as SigId;
            self.extra_signals.push(sig);
            id
        };
        if let Some(scope) = self.local_scopes.last_mut() {
            scope.insert(name.to_string(), id);
        } else {
            self.names.insert(name.to_string(), id);
        }
        id
    }

    /// `import p::*;` / `import p::x;` — merge package scope into the module:
    /// constants, typedefs, and functions (renamed to `p::f`).
    pub(super) fn lower_import(
        &mut self,
        module: &mut ModuleIr,
        item: &SyntaxNode,
        env: &HashMap<String, Value>,
    ) {
        let _ = env;
        for name_node in real_children(item)
            .iter()
            .filter(|k| k.kind() == SyntaxKind::Name)
        {
            let text = self.text(name_node);
            let parts: Vec<&str> = text.split("::").collect();
            let (Some(pkg), item_name) = (parts.first(), parts.get(1)) else {
                continue;
            };
            let Some(p) = self.packages.get(*pkg).cloned() else {
                self.err(
                    name_node.span(),
                    format!("unknown package '{}' in import", pkg),
                );
                continue;
            };
            let star = item_name == Some(&"*");
            for param in &p.params {
                self.gconsts
                    .insert(format!("{}::{}", pkg, param.name), param.default.clone());
                // `*` imports every parameter unqualified; a named import
                // (`pkg::item`) aliases its own params unqualified — same
                // insertion either way.
                if star || Some(param.name.as_str()) == item_name.copied() {
                    self.gconsts
                        .insert(param.name.clone(), param.default.clone());
                }
            }
            for f in &p.functions {
                let qualified = format!("{}::{}", pkg, f.name);
                if star || Some(f.name.as_str()) == item_name.copied() {
                    let mut f2 = f.clone();
                    f2.name = qualified.clone();
                    module.functions.push(f2);
                }
            }
            // Typedefs and enum labels of the package.
            for (tname, td) in &self.types.clone() {
                if let Some(rest) = tname.strip_prefix(&format!("{}::", pkg)) {
                    if star || rest == *item_name.unwrap_or(&"") {
                        self.types.insert(rest.to_string(), td.clone());
                    }
                }
            }
            for (cname, cv) in &self.gconsts.clone() {
                if let Some(rest) = cname.strip_prefix(&format!("{}::", pkg)) {
                    if star || rest == *item_name.unwrap_or(&"") {
                        self.gconsts.insert(rest.to_string(), cv.clone());
                    }
                }
            }
        }
    }

    pub(super) fn lower_port(
        &mut self,
        module: &mut ModuleIr,
        p: &SyntaxNode,
        env: &HashMap<String, Value>,
    ) {
        let kids = real_children(p);
        let (dir, kind, width, name, tyname) = self.scan_port_header(&kids, env);
        if name.is_empty() {
            self.err(p.span(), "port without a name");
            return;
        }
        // A user type mark naming an SV interface (`count_if bus`): the
        // port expands into one Inout port + signal per interface member.
        if let Some(tn) = &tyname {
            if let Some(iface) = self.interfaces.get(tn).cloned() {
                self.lower_iface_port(module, &iface, &name);
                return;
            }
            self.missing_ifaces.push(tn.clone());
        }
        let id = module.signals.len() as SigId;
        module.signals.push(SignalIr {
            name: name.clone(),
            width,
            kind,
            init: None,
            mem: None,
            signed: false,
            origin: crate::ir::SignalOrigin::Normal,
            res_fn: None,
            dims: Vec::new(),
        });
        module.ports.push(PortIr { name, dir, sig: id });
    }

    /// Scan an ANSI port header: direction/type keywords in any subset, an
    /// optional user type mark (`count_if bus`), a `[range]`, then the port
    /// name. Returns `(dir, kind, width, name, user_type_mark)`.
    fn scan_port_header(
        &mut self,
        kids: &[SyntaxNode],
        env: &HashMap<String, Value>,
    ) -> (Dir, SigKind, usize, String, Option<String>) {
        let mut dir = Dir::In;
        let mut kind = SigKind::Wire;
        let mut width = 1usize;
        let mut name = String::new();
        let mut tyname: Option<String> = None;
        for k in kids {
            match k.kind() {
                SyntaxKind::Ident => {
                    let t = self.text(k);
                    match t.as_str() {
                        "input" => {
                            dir = Dir::In;
                            kind = SigKind::Input;
                        }
                        "output" => {
                            dir = Dir::Out;
                            kind = SigKind::Output;
                        }
                        "inout" => {
                            dir = Dir::Inout;
                            kind = SigKind::Inout;
                        }
                        "reg" => kind = SigKind::Reg,
                        "wire" | "logic" => kind = SigKind::Wire,
                        _ => {
                            tyname = Some(t.clone());
                            name = t;
                        }
                    }
                }
                SyntaxKind::Range => {
                    width = self.range_width(k, env);
                }
                SyntaxKind::Name => name = self.text(k),
                _ => {}
            }
        }
        (dir, kind, width, name, tyname)
    }

    /// An interface-typed port (`count_if bus`) expands into one Inout port
    /// and one signal per interface member signal, named `bus.member` — the
    /// child references its members as flat signals, and the parent's
    /// connection to a matching interface instance aliases the same nets.
    /// The port's interface type is recorded for the parent's conn expansion.
    fn lower_iface_port(&mut self, module: &mut ModuleIr, iface: &ModuleIr, port_name: &str) {
        for m in &iface.signals {
            let name = format!("{}.{}", port_name, m.name);
            let id = module.signals.len() as SigId;
            module.signals.push(SignalIr {
                name: name.clone(),
                width: m.width,
                kind: m.kind,
                init: None,
                mem: m.mem,
                signed: m.signed,
                origin: crate::ir::SignalOrigin::Normal,
                res_fn: m.res_fn.clone(),
                dims: Vec::new(),
            });
            // An interface member is accessible from both sides of the
            // port (the consumer may drive it, the parent may read it).
            module.ports.push(PortIr {
                name,
                dir: Dir::Inout,
                sig: id,
            });
        }
        self.port_ifaces
            .entry(module.name.clone())
            .or_default()
            .insert(port_name.to_ascii_lowercase(), iface.name.clone());
    }

    /// Width of a declaration: an explicit `[msb:lsb]` range wins, else the
    /// type keyword (`integer` = 32 bits, …), else 1.
    pub(super) fn decl_width(
        &mut self,
        kids: &[SyntaxNode],
        env: &HashMap<String, Value>,
    ) -> usize {
        // An inline `enum` type is the declaration's type: its width is the
        // base range's, defaulting to int (IEEE 1800-2017 6.19).
        if let Some(en) = kids.iter().find(|k| k.kind() == SyntaxKind::EnumType) {
            return self.enum_type_width(en, env);
        }
        let name_pos = kids.iter().position(|k| k.kind() == SyntaxKind::Name);
        // Packed dimensions multiply: `logic [A-1:0][B-1:0] x` is A*B wide.
        let packed: Vec<&SyntaxNode> = kids
            .iter()
            .enumerate()
            .filter(|(i, k)| k.kind() == SyntaxKind::Range && name_pos.is_none_or(|np| *i < np))
            .map(|(_, k)| k)
            .collect();
        if !packed.is_empty() {
            return packed.iter().map(|r| self.range_width(r, env)).product();
        }
        if let Some(t) = self.decl_type_name(kids) {
            if let Some(td) = self.types.get(&t) {
                return td.width;
            }
        }
        kids.iter()
            .filter(|k| k.kind() == SyntaxKind::Ident)
            .find_map(|k| type_kw_width(&self.text(k)))
            .unwrap_or(1)
    }

    /// Whether a declaration's type is signed: a user typedef's `signed`
    /// flag, or a signed type keyword (`integer i;` — IEEE 1800 §4.2.2).
    pub(super) fn decl_signed(&self, dk: &[SyntaxNode], tname: &Option<String>) -> bool {
        if let Some(t) = tname {
            if let Some(td) = self.types.get(t) {
                return td.signed;
            }
        }
        dk.iter()
            .any(|k| k.kind() == SyntaxKind::Ident && type_kw_signed(&self.text(k)))
    }

    /// The declared type name of a Decl node when it is a user type
    /// (`word_t w;` → `word_t`), else None.
    pub(super) fn decl_type_name(&self, kids: &[SyntaxNode]) -> Option<String> {
        // Skip modifiers (var/const/rand/...), then the first Ident that is a
        // known user type (a type keyword like `int` is not in `types`).
        for k in kids {
            if k.kind() == SyntaxKind::Ident {
                let t = self.text(k);
                if self.types.contains_key(&t) {
                    return Some(t);
                }
            }
            if k.kind() == SyntaxKind::Name {
                break;
            }
        }
        None
    }

    /// Memory depth of a dimension after a name: `[0:255]` → 256,
    /// `[]` / `[$]` (dynamic array / queue) → 0 (grows on demand),
    /// `[n]` (assoc) → 0 as well (sparse).
    pub(super) fn range_depth(&mut self, r: &SyntaxNode, env: &HashMap<String, Value>) -> usize {
        let kids = real_children(r);
        // Assoc-array key type (`aa[string]`) or queue `q[$]`: no depth.
        let nonpunct: Vec<&SyntaxNode> = kids
            .iter()
            .filter(|k| k.kind() != SyntaxKind::Punct)
            .collect();
        if nonpunct.len() == 1 && nonpunct[0].kind() == SyntaxKind::Name {
            return 0;
        }
        let exprs: Vec<Expr> = kids
            .into_iter()
            .filter(|c| is_expr_node(c.kind()))
            .map(|c| self.lower_expr(&c, env))
            .collect();
        if exprs.is_empty() {
            return 0; // `[]` or `[$]`
        }
        if exprs.len() == 1 {
            if let Some(v) = self.ce(&exprs[0], env).and_then(|v| v.to_u64()) {
                // `mem [255:0]` style single bound, or assoc `[string]` (non-const).
                return v as usize + 1;
            }
            return 0; // assoc array key type, e.g. `[string]`
        }
        if let (Some(a), Some(b)) = (self.ce(&exprs[0], env), self.ce(&exprs[1], env)) {
            if let (Some(a), Some(b)) = (a.to_u64(), b.to_u64()) {
                return (a as i64 - b as i64).unsigned_abs() as usize + 1;
            }
        }
        0
    }

    pub(super) fn range_width(&mut self, r: &SyntaxNode, env: &HashMap<String, Value>) -> usize {
        let exprs: Vec<Expr> = real_children(r)
            .into_iter()
            .filter(|c| is_expr_node(c.kind()))
            .map(|c| self.lower_expr(&c, env))
            .collect();
        if exprs.len() == 2 {
            if let (Some(a), Some(b)) = (self.ce(&exprs[0], env), self.ce(&exprs[1], env)) {
                if let (Some(a), Some(b)) = (a.to_i64(), b.to_i64()) {
                    // Bounds are signed int expressions (IEEE 1800-2017
                    // 7.4.2): vendor interfaces write `[W-1:0]` with W = 0,
                    // and the bound folds to −1, not 2^32−1. Questa pins
                    // `logic [-1:0]` as a 2-bit vector.
                    return a.abs_diff(b) as usize + 1;
                }
            }
        } else if exprs.len() == 1 {
            if let Some(v) = self.ce(&exprs[0], env) {
                if let Some(w) = v.to_u64() {
                    return w as usize;
                }
            }
        }
        self.err(r.span(), "cannot evaluate range bounds to constants");
        1
    }
}
