//! `type'val(x)` / `type'pos(x)` attribute-call folds: the generic
//! `$val`/`$pos` call emission (with the 'val target-width resize), the
//! resolvable-argument guard against the method-call fallback, and the
//! `enum'pos('c')` declaration-order fold. Split out of `attr_expr.rs`
//! to keep the module under the standards baseline.

use super::*;
use crate::vhdl_lower::sigmaps::enum_char_pos;

impl<'a> Lower<'a> {
    /// `type'val(x)` / `type'pos(x)` emit a `$val`/`$pos` call; 'val
    /// additionally resizes to the prefix type's width.
    pub(super) fn attr_val_pos_call(
        &mut self,
        e: &SyntaxNode,
        env: &HashMap<String, Value>,
        kids: &[SyntaxNode],
        ap: usize,
        ak: &[SyntaxNode],
        attr_name: &str,
    ) -> Option<Expr> {
        let arg = kids
            .iter()
            .enumerate()
            .find(|(i, k)| *i != ap && is_expr_node(k.kind()))
            .map(|(_, k)| k);
        let resolvable = match arg {
            Some(a) if a.kind() == SyntaxKind::Name => {
                // A dotted argument (`r.f.unit`): resolve the BASE object —
                // the whole dotted text is never a key. The arg then lowers
                // through the selected-name path (nested field Sels); a
                // miss here fell through to the method-call fallback,
                // emitting a bare call to the last segment (#127 family).
                let k = self
                    .kw(a)
                    .to_ascii_lowercase()
                    .split(['.', '('])
                    .next()
                    .unwrap_or("")
                    .to_string();
                env.contains_key(&k)
                    || self.consts.contains_key(&k)
                    || self.names.contains_key(&k)
                    || self.has_visible_fn(&k)
                    || self.sig_id(&k).is_some()
            }
            Some(_) => true,
            None => false,
        };
        let arg = arg?;
        if !resolvable {
            return None;
        }
        if attr_name == "pos" {
            if let Some(pos) = self.enum_pos_fold(ak, arg) {
                return Some(pos);
            }
        }
        let inner = Expr::Call {
            name: format!("${attr_name}"),
            args: vec![self.lower_expr(arg, env)],
            shapes: Vec::new(),
        };
        if attr_name == "val" {
            let prefix = ak.iter().find(|k| k.kind() == SyntaxKind::Name).cloned();
            if let Some(pn) = prefix {
                let (w, _, _, _) = self.resolve_type(&pn, None, e.span());
                return Some(Expr::Resize {
                    e: Box::new(inner),
                    width: w.max(1),
                    signed: false,
                });
            }
        }
        Some(inner)
    }

    /// `enum'pos('c')` folds to the literal's declaration-order position —
    /// the generic lowering turns the char into a std_logic metabit or 8-bit
    /// ASCII, which is not the enum's position (`std_ulogic'pos('0')` would
    /// print 0, the bit value). `None` keeps the generic `$pos` path.
    fn enum_pos_fold(&self, ak: &[SyntaxNode], arg: &SyntaxNode) -> Option<Expr> {
        let charlit = arg.kind() == SyntaxKind::CharLiteral || {
            let t = self.text(arg);
            t.len() == 3 && t.starts_with('\'') && t.ends_with('\'')
        };
        if !charlit {
            return None;
        }
        let pn = ak.iter().rfind(|k| k.kind() == SyntaxKind::Name)?;
        let tn = self
            .kw(pn)
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let Some(TypeInfo::Enum(lits)) = self.types.get(&tn).cloned() else {
            return None;
        };
        let pos = enum_char_pos(&lits, &self.text(arg))?;
        Some(Expr::Lit(Value::from_u64(32, pos as u64)))
    }
}
