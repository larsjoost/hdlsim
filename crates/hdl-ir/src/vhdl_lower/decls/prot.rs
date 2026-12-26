//! Protected-type method stubs: signature-only `FuncIr` registration so
//! `obj.method(...)` calls resolve at lower time. Split out of `decls.rs`
//! to keep every function at its standards baseline.

use super::*;

impl<'a> Lower<'a> {
    /// Register one protected-type method as a stub `FuncIr` (signature only,
    /// empty body) so calls `obj.method(...)` resolve at lower time.
    pub(in crate::vhdl_lower) fn protected_method_stub(&mut self, f: &SyntaxNode) {
        let kids = real_children(f);
        let mut name = String::new();
        let mut ret_mark: Option<SyntaxNode> = None;
        let mut param_decls: Vec<SyntaxNode> = Vec::new();
        let mut seen_return = false;
        let mut seen_begin = false;
        for k in &kids {
            match k.kind() {
                SyntaxKind::Ident if self.kw(k) == "return" => seen_return = true,
                SyntaxKind::Ident if self.kw(k) == "begin" => seen_begin = true,
                SyntaxKind::Name if !seen_return && name.is_empty() => name = self.text(k),
                SyntaxKind::Name if seen_return && !seen_begin && ret_mark.is_none() => {
                    ret_mark = Some(k.clone())
                }
                SyntaxKind::PortDecl if !seen_begin => param_decls.push(k.clone()),
                _ => {}
            }
        }
        if name.is_empty() {
            return;
        }
        let ret_width = ret_mark
            .as_ref()
            .map(|tm| self.resolve_type(tm, None, f.span()).0)
            .unwrap_or(32);
        let args = self.prot_method_args(&param_decls);
        self.register_func(FuncIr {
            name,
            ret_width: ret_width.max(1),
            ret_ty: String::new(),
            args,
            formal_enums: Vec::new(),
            arg_real_ranges: Vec::new(),
            local_real_ranges: Vec::new(),
            defaults: Vec::new(),
            modes: Vec::new(),
            classes: Vec::new(),
            locals: Vec::new(),
            dyn_locals: Vec::new(),
            uplevel: Vec::new(),
            body: Stmt::Null,
            hidden: Vec::new(),
        });
    }

    /// Stub argument signatures from the method's parameter declarations:
    /// each PortDecl's names share the resolved width of its type mark.
    fn prot_method_args(&mut self, param_decls: &[SyntaxNode]) -> Vec<(String, usize, String)> {
        let mut args: Vec<(String, usize, String)> = Vec::new();
        for pd in param_decls {
            let pk = real_children(pd);
            let colon = pk
                .iter()
                .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ":");
            let names: Vec<String> = pk[..colon.unwrap_or(pk.len())]
                .iter()
                .filter(|k| k.kind() == SyntaxKind::Name)
                .map(|k| self.text(k))
                .collect();
            let tmark = colon
                .and_then(|c| pk.get(c + 1))
                .filter(|k| k.kind() == SyntaxKind::Name);
            let w = tmark
                .map(|tm| self.resolve_type(tm, None, pd.span()).0)
                .unwrap_or(32);
            for n in names {
                args.push((
                    n,
                    w,
                    tmark
                        .as_ref()
                        .map(|tm| self.text(tm).to_ascii_lowercase())
                        .unwrap_or_default(),
                ));
            }
        }
        args
    }
}
