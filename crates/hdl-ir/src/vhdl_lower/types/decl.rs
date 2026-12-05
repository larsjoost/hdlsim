//! Type-declaration lowering: user type declarations — incomplete, access,
//! file, protected (VHDL-2008), record, enum, array, and range/physical
//! forms. Split out of `types.rs` to keep every function at its standards
//! baseline.

use super::*;
use crate::vhdl_lower::attrs::constraint_ranges;
use hdl_syntax::expect_invariant;

impl<'a> Lower<'a> {
    /// Lower one `type` declaration by form. Arm order matters: record is
    /// checked before enum (field constraints contain `(` too); range last.
    pub(in crate::vhdl_lower) fn lower_type_decl(&mut self, d: &SyntaxNode) {
        let kids = real_children(d);
        // kids[0] is the `type` keyword; the name is the next ident.
        let Some(name_node) = kids.iter().filter(|k| k.kind() == SyntaxKind::Ident).nth(1) else {
            return;
        };
        let name = self.kw(name_node);
        if self.lower_incomplete_type(&kids, &name) {
            return;
        }
        if self.lower_access_type(&kids, &name) {
            return;
        }
        if self.lower_file_type(&kids, &name) {
            return;
        }
        if self.lower_protected_type(&kids, &name) {
            return;
        }
        if self.lower_record_type(d, &kids, &name) {
            return;
        }
        if self.lower_enum_type(&kids, &name) {
            return;
        }
        if self.lower_array_type(d, &kids, &name) {
            return;
        }
        self.lower_range_type(&kids, &name);
    }

    /// Incomplete type `type t;` — completed later in a package body;
    /// register a placeholder so uses of the name resolve.
    fn lower_incomplete_type(&mut self, kids: &[SyntaxNode], name: &str) -> bool {
        if kids
            .iter()
            .any(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "is")
        {
            return false;
        }
        self.types.insert(name.to_string(), TypeInfo::Scalar);
        true
    }

    /// Access type `type p is access t;` — opaque handle placeholder
    /// (`.all` deref is handled at the use site); remember the designated
    /// type so `p.field` on an access-to-record resolves as implicit `.all`.
    fn lower_access_type(&mut self, kids: &[SyntaxNode], name: &str) -> bool {
        let access_pos = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "access");
        let Some(ap) = access_pos else {
            return false;
        };
        if let Some(tm) = kids[ap + 1..].iter().find(|k| k.kind() == SyntaxKind::Name) {
            let inner = self.kw(tm);
            self.access_inner.insert(name.to_string(), inner.clone());
            // If the designated type is already known, adopt its
            // TypeInfo so `p.field` on an access-to-record lowers as an
            // implicit `.all` field select at the use site.
            if let Some(ti) = self.types.get(&inner).cloned() {
                self.types.insert(name.to_string(), ti);
                return true;
            }
        }
        self.types.insert(name.to_string(), TypeInfo::Scalar);
        true
    }

    /// File type `type f is file of elem;` — opaque handle placeholder.
    fn lower_file_type(&mut self, kids: &[SyntaxNode], name: &str) -> bool {
        if !kids
            .iter()
            .any(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "file")
        {
            return false;
        }
        self.types.insert(name.to_string(), TypeInfo::Scalar);
        true
    }

    /// Protected type (VHDL-2008): `type t is protected ... end protected;`
    /// declares the methods; `type t is protected body ... end protected
    /// body;` holds the state variables and method bodies. Objects are
    /// 64-bit handles (same object model as SV classes); state lives in the
    /// object word, methods lower as `t::m` functions.
    fn lower_protected_type(&mut self, kids: &[SyntaxNode], name: &str) -> bool {
        if !kids
            .iter()
            .any(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "protected")
        {
            return false;
        }
        let is_body = kids
            .iter()
            .any(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "body");
        self.types.insert(name.to_string(), TypeInfo::Handle);
        let mut pt = self.prot_types.remove(name).unwrap_or_default();
        let init_decls = self.protected_state_fields(kids, is_body, &mut pt);
        // Register before lowering initializers/methods: they reference
        // the fields (bare names resolve to `$getf::t::field@lsb,w($this)`).
        self.prot_types.insert(name.to_string(), pt.clone());
        {
            let saved = self.prot_body_ctx.replace(name.to_string());
            for (n, ie) in init_decls {
                let ex = self.lower_expr(&ie, &self.consts.clone());
                pt.inits.push((n, ex));
            }
            self.prot_body_ctx = saved;
        }
        // Second pass: methods (stubs in the header, real bodies in the
        // protected body, lowered with the protected context so bare
        // state-var references resolve to `$getf::t::field@lsb,w($this)`).
        self.protected_methods(kids, is_body, name, &mut pt);
        self.protected_ctor(name, pt);
        true
    }

    /// First protected-body pass: inner type decls and state variables, so
    /// the type is registered (with its fields) before any initializer or
    /// method body is lowered (a state-variable initializer may reference an
    /// earlier field of the same type). Assigns lsb offsets — the first
    /// declared field is the MSB of the word — and returns the
    /// `(field, initializer)` pairs for the constructor.
    fn protected_state_fields(
        &mut self,
        kids: &[SyntaxNode],
        is_body: bool,
        pt: &mut ProtType,
    ) -> Vec<(String, SyntaxNode)> {
        let mut init_decls: Vec<(String, SyntaxNode)> = Vec::new();
        for k in kids {
            match k.kind() {
                SyntaxKind::TypeDecl => self.lower_type_decl(k),
                // Body-local subtype (`subtype t_data_buffer is
                // std_logic_vector(N-1 downto 0);`) — must be registered
                // before the state variables that use it.
                SyntaxKind::SubtypeDecl => self.lower_subtype_decl(k),
                SyntaxKind::VariableDecl if is_body => {
                    let vk = real_children(k);
                    let colon = vk
                        .iter()
                        .position(|c| c.kind() == SyntaxKind::Punct && self.text(c) == ":");
                    if let Some(c) = colon {
                        let names: Vec<String> = vk[..c]
                            .iter()
                            .filter(|c| c.kind() == SyntaxKind::Name)
                            .map(|c| self.kw(c))
                            .collect();
                        let tmark = vk[c + 1..].iter().find(|c| c.kind() == SyntaxKind::Name);
                        let constraint = vk[c + 1..].iter().find(|c| c.kind() == SyntaxKind::Range);
                        let init = vk[c + 1..]
                            .iter()
                            .find(|c| is_expr_node(c.kind()) && c.kind() != SyntaxKind::Name);
                        let (w, signed, _, _) = match tmark {
                            Some(tm) => self.resolve_type(tm, constraint, k.span()),
                            None => (32, false, None, false),
                        };
                        for n in names {
                            pt.fields.push((n.clone(), w.max(1), 0, signed));
                            // Field initializer (for the `t::new` ctor).
                            if let Some(ie) = init {
                                init_decls.push((n, ie.clone()));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        // Assign lsb offsets: first declared field is the MSB of the word.
        let total: usize = pt.fields.iter().map(|f| f.1).sum::<usize>().max(1);
        let mut run = 0usize;
        for f in pt.fields.iter_mut() {
            f.2 = total - run - f.1;
            run += f.1;
        }
        init_decls
    }

    /// Second protected pass: method stubs in the header, real bodies in the
    /// protected body (lowered with the protected context), and the method
    /// list for field-select resolution.
    fn protected_methods(
        &mut self,
        kids: &[SyntaxNode],
        is_body: bool,
        name: &str,
        pt: &mut ProtType,
    ) {
        for k in kids {
            if k.kind() != SyntaxKind::Function {
                continue;
            }
            let mname = self.protected_method_name(k);
            if mname.is_empty() {
                continue;
            }
            if is_body {
                let saved = self.prot_body_ctx.replace(name.to_string());
                let fi = self.lower_function_node(k);
                self.prot_body_ctx = saved;
                if let Some(mut fi) = fi {
                    fi.name = format!("{}::{}", name, fi.name);
                    self.register_func(fi.clone());
                    self.pending_funcs.push(fi);
                }
            } else {
                self.protected_method_stub(k);
            }
            if !pt.methods.contains(&mname) {
                pt.methods.push(mname);
            }
        }
    }

    /// Method name: the first Name child before `return`/`begin`.
    fn protected_method_name(&self, k: &SyntaxNode) -> String {
        let mut seen = false;
        let mut mn = String::new();
        for c in real_children(k) {
            match c.kind() {
                SyntaxKind::Ident if matches!(self.kw(&c).as_str(), "return" | "begin") => {
                    seen = true
                }
                SyntaxKind::Name if !seen && mn.is_empty() => mn = self.text(&c),
                _ => {}
            }
        }
        mn.to_ascii_lowercase()
    }

    /// Constructor: `t::new` runs after `$new::t` allocates the object;
    /// it writes each state variable's initializer into the word.
    fn protected_ctor(&mut self, name: &str, pt: ProtType) {
        let mut ctor_stmts: Vec<Stmt> = Vec::new();
        for (fn_, w, lsb, _) in &pt.fields {
            if let Some((_, ex)) = pt.inits.iter().find(|(n, _)| n == fn_) {
                ctor_stmts.push(Stmt::SysCall {
                    name: format!("$setf::{}::{}@{},{}", name, fn_, lsb, w),
                    args: vec![
                        Expr::Call {
                            name: "$this".into(),
                            args: vec![],
                            shapes: Vec::new(),
                        },
                        ex.clone(),
                    ],
                    shapes: Vec::new(),
                });
            }
        }
        let ctor = FuncIr {
            name: format!("{}::new", name),
            ret_width: 1,
            ret_ty: String::new(),
            args: Vec::new(),
            arg_real_ranges: Vec::new(),
            local_real_ranges: Vec::new(),
            defaults: Vec::new(),
            modes: Vec::new(),
            locals: Vec::new(),
            dyn_locals: Vec::new(),
            body: Stmt::Block(ctor_stmts),
            hidden: Vec::new(),
        };
        self.register_func(ctor.clone());
        self.pending_funcs.push(ctor);
        self.prot_types.insert(name.to_string(), pt);
    }

    /// Record type `type t is record f : typ [constraint]; ... end record;`
    /// (checked before enum: field constraints contain `(` too).
    fn lower_record_type(&mut self, d: &SyntaxNode, kids: &[SyntaxNode], name: &str) -> bool {
        if !kids
            .iter()
            .any(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "record")
        {
            return false;
        }
        // Fields: `name [, name...] : type [constraint];` — comma-separated
        // field names share one type mark.
        let mut fields: Vec<(String, usize, bool)> = Vec::new();
        let mut field_asc: Vec<Option<bool>> = Vec::new();
        let mut i = 0;
        while i < kids.len() {
            if kids[i].kind() == SyntaxKind::Name {
                let (names, j) = self.record_field_names(kids, i);
                if kids
                    .get(j)
                    .is_some_and(|p| p.kind() == SyntaxKind::Punct && self.text(p) == ":")
                {
                    if let Some(tm) = kids.get(j + 1).filter(|k| k.kind() == SyntaxKind::Name) {
                        let constraint = kids.get(j + 2).filter(|k| k.kind() == SyntaxKind::Range);
                        let (w, signed) = self.record_field_width(tm, constraint, d.span());
                        let fty = self.kw(tm);
                        let multi_elem =
                            matches!(self.types.get(&fty), Some(TypeInfo::Array { .. }))
                                || self.array_elem_width(&fty).is_some();
                        // Direction: an inline constraint wins; a subtype-
                        // typed field falls back to the subtype's recorded
                        // direction (`register_subtype_type` carries it —
                        // in `TypeInfo::Array.asc` for array subtypes, in
                        // `type_asc` for vector subtypes like `unsigned`).
                        let asc = constraint
                            .and_then(|c| self.constraint_ascending(c))
                            .or_else(|| match self.types.get(&fty) {
                                Some(TypeInfo::Array { asc, .. }) => *asc,
                                _ => None,
                            })
                            .or_else(|| self.type_asc.get(&fty).copied());
                        for n in names {
                            self.rec_field_ty
                                .insert((name.to_string(), n.clone()), fty.clone());
                            // Field of a multi-bit-element array type with
                            // a decl constraint: record the effective dims
                            // so chain indexes flatten and field slices
                            // remap with the right low bound (an
                            // unconstrained array type has none, and a
                            // string subtype's range is lost when the
                            // field resolves to the bare type). A subtype
                            // field without an inline constraint seeds
                            // from the subtype's own dims.
                            if multi_elem {
                                let dims = match constraint {
                                    Some(c) => {
                                        let lo = self
                                            .range_bound_low(c, asc.unwrap_or(true))
                                            .unwrap_or(0);
                                        let cnt = self.constraint_width(c).max(1);
                                        Some(vec![(lo, cnt)])
                                    }
                                    None => match self.types.get(&fty) {
                                        Some(TypeInfo::Array { dims, .. }) if !dims.is_empty() => {
                                            Some(dims.clone())
                                        }
                                        _ => self.type_dims.get(&fty).cloned(),
                                    },
                                };
                                if let Some(d) = dims {
                                    self.rec_field_dims.insert((name.to_string(), n.clone()), d);
                                }
                            }
                            fields.push((n, w, signed));
                            field_asc.push(asc);
                        }
                        i = j + 2;
                        continue;
                    }
                }
            }
            i += 1;
        }
        if !fields.is_empty() {
            self.types
                .insert(name.to_string(), TypeInfo::Record { fields, field_asc });
        }
        true
    }

    /// The comma-separated field names starting at `i`; returns them with
    /// the index just past the group (before the `:`).
    fn record_field_names(&self, kids: &[SyntaxNode], i: usize) -> (Vec<String>, usize) {
        let mut j = i;
        let mut names: Vec<String> = Vec::new();
        while j < kids.len() && kids[j].kind() == SyntaxKind::Name {
            names.push(self.text(&kids[j]).to_ascii_lowercase());
            j += 1;
            if kids
                .get(j)
                .is_some_and(|p| p.kind() == SyntaxKind::Punct && self.text(p) == ",")
            {
                j += 1;
            } else {
                break;
            }
        }
        (names, j)
    }

    /// Width and signedness of one record-field group (comma-separated names
    /// share the type mark): resolve the type mark, then size an
    /// unconstrained array type mark by its decl-site constraint
    /// (`leaves : leaf_vec_t(0 to 3)`) — resolve_type returns the element
    /// width for arrays, but a record field's flat slice must cover every
    /// element the constraint adds (constrained subtypes carry their sizes
    /// in dims and need no extra factor).
    fn record_field_width(
        &mut self,
        tm: &SyntaxNode,
        constraint: Option<&SyntaxNode>,
        span: Span,
    ) -> (usize, bool) {
        let (w, signed, _, _) = self.resolve_type(tm, constraint, span);
        let ftn = self.kw(tm);
        let w = match self.types.get(&ftn) {
            Some(TypeInfo::Array { dims, .. }) if dims.is_empty() && constraint.is_some() => {
                w.max(1)
                    * self
                        .constraint_width(expect_invariant!(
                            constraint,
                            "match guard checked constraint.is_some()"
                        ))
                        .max(1)
            }
            _ => w,
        };
        (w.max(1), signed)
    }

    /// Enum type `type t is (a, b, c);` — literals register as 32-bit consts
    /// (char-literal labels register too, never as bare names, so they cannot
    /// shadow same-named signals: e.g. a signal `u` vs std_ulogic's 'U').
    fn lower_enum_type(&mut self, kids: &[SyntaxNode], name: &str) -> bool {
        let enum_kids: Vec<&SyntaxNode> = kids
            .iter()
            .skip_while(|k| !(k.kind() == SyntaxKind::Punct && self.text(k) == "("))
            .filter(|k| k.kind() == SyntaxKind::Ident || k.kind() == SyntaxKind::CharLiteral)
            .collect();
        let enum_lits: Vec<String> = enum_kids
            .iter()
            .map(|k| self.text(k).trim_matches('\'').to_ascii_lowercase())
            .collect();
        if enum_lits.is_empty() {
            return false;
        }
        for (i, k) in enum_kids.iter().enumerate() {
            // Char-literal labels ('U', '0', ...) lex as CharLiteral, never
            // as bare names — registering them as consts would shadow
            // same-named signals (e.g. a signal `u` vs std_ulogic's 'U').
            if k.kind() == SyntaxKind::Ident {
                Rc::make_mut(&mut self.consts)
                    .insert(enum_lits[i].clone(), Value::from_u64(32, i as u64));
            }
        }
        // std_ulogic is modeled as a 1-bit metabit scalar everywhere else
        // (`register_builtin_scalar_types` pre-registers it; signal
        // registration, element widths, and the sim's metavalues all treat
        // it as 1 bit). Letting this MVL9 enum declaration override the
        // builtin with a 4-bit enum encoding made the stdlib's own
        // functions see 4-bit formals — `to_bitvector`'s `for i in s'range`
        // computed `s'length / 4` and never ran. The literals still
        // register as consts above, so `'U`-style references keep working.
        if name == "std_ulogic" {
            return true;
        }
        self.types
            .insert(name.to_string(), TypeInfo::Enum(enum_lits));
        true
    }

    /// Array type `type t is array (range) of elem;`.
    /// An array type declaration's index dims: unconstrained (`natural
    /// range <>`) reports no dims, since the object's constraint or the
    /// folded value sizes it — `constraint_dims` would report a (0, 1)
    /// unknown-sentinel dim, which materialized constants would take as a
    /// real 1-element constraint. The declaration's index-range count is
    /// kept as `decl_ndims` — subprogram formals of the type allocate one
    /// hidden (lo, n) slot pair per dimension.
    fn array_index_dims(&mut self, range: Option<&SyntaxNode>) -> (bool, usize, Vec<(i64, usize)>) {
        let unconstrained = range.map(|r| self.text(r).contains("<>")).unwrap_or(true);
        let ndims = range
            .map(|r| constraint_ranges(r).len())
            .filter(|&n| n > 0)
            .unwrap_or(1);
        let dims = if unconstrained {
            Vec::new()
        } else {
            range.map(|r| self.constraint_dims(r)).unwrap_or_default()
        };
        (unconstrained, ndims, dims)
    }

    fn lower_array_type(&mut self, d: &SyntaxNode, kids: &[SyntaxNode], name: &str) -> bool {
        if !kids
            .iter()
            .any(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "array")
        {
            return false;
        }
        let range = kids.iter().find(|k| k.kind() == SyntaxKind::Range);
        let (ew, elem_name) = self.array_elem_mark_width(d, kids);
        // An unconstrained index (`array (natural range <>) of ...`) has
        // no dims: the object's constraint or the folded value sizes it
        // (see `array_index_dims`).
        let (_, decl_ndims, dims) = self.array_index_dims(range);
        let depth = if dims.is_empty() {
            range.map(|r| self.constraint_width(r)).unwrap_or(1).max(1)
        } else {
            dims.iter().map(|d| d.1).product::<usize>().max(1)
        };
        // A single concrete range records its direction for element/slice
        // addressing on objects declared without a constraint of their own;
        // multi-dimensional and unconstrained index constraints keep `None`.
        let asc = if dims.len() == 1 {
            range.and_then(|r| self.constraint_ascending(r))
        } else {
            None
        };
        let ndims = if dims.is_empty() {
            decl_ndims
        } else {
            dims.len()
        };
        self.types.insert(
            name.to_string(),
            TypeInfo::Array {
                elem: ew,
                depth,
                dims,
                ndims,
                elem_name,
                asc,
            },
        );
        true
    }

    /// Resolve an array type's element: the element mark (the last `Name`
    /// child), its optional inline constraint (`... of
    /// std_logic_vector(31 downto 0)`), and the resolved element width —
    /// which a constrained element mark widens by the constraint's element
    /// count (`of ph_arr_t(0 TO 2)`: 75 × 3 = 225). Without the widening a
    /// two-dimensional array-of-arrays collapses each row to one element
    /// and every second-dim read misses the storage.
    fn array_elem_mark_width(
        &mut self,
        d: &SyntaxNode,
        kids: &[SyntaxNode],
    ) -> (usize, Option<String>) {
        let elem_pos = kids.iter().rposition(|k| k.kind() == SyntaxKind::Name);
        let elem = elem_pos.map(|i| kids[i].clone());
        let elem_constraint = elem_pos.and_then(|i| {
            kids.iter()
                .skip(i + 1)
                .find(|k| k.kind() == SyntaxKind::Range)
        });
        let elem_name = elem.as_ref().map(|e| self.text(e).to_ascii_lowercase());
        let (ew, _, edepth, _) = match elem {
            Some(e) => self.resolve_type(&e, elem_constraint, d.span()),
            None => (8, false, None, false),
        };
        let ew = match (elem_constraint.is_some(), edepth) {
            (true, Some(n)) => ew * n.max(1),
            _ => ew,
        };
        (ew, elem_name)
    }

    /// Range type `type t is range 0 to 10;` → integer; the ieee fixed/float
    /// types (`type ufixed is range <>;`) map to real. With a `units` body
    /// this is a physical type — record the unit values so literals
    /// (`1.5 cm`) and bare unit names (`mm`) lower to base-unit integers.
    fn lower_range_type(&mut self, kids: &[SyntaxNode], name: &str) -> bool {
        if !kids
            .iter()
            .any(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "range")
        {
            return false;
        }
        let has_units = kids
            .iter()
            .any(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "units");
        if matches!(name, "ufixed" | "sfixed" | "float") {
            self.types.insert(name.to_string(), TypeInfo::Real);
        } else if has_units {
            // A physical type: same 64-bit base-unit representation as
            // `time` (see TypeInfo::Physical).
            self.types.insert(name.to_string(), TypeInfo::Physical);
        } else {
            self.types
                .insert(name.to_string(), TypeInfo::Integer { signed: false });
        }
        if has_units {
            self.lower_phys_units(kids);
        }
        true
    }
}
