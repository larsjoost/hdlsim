//! Physical-type lowering: `units` bodies (base and derived unit values)
//! and physical literal values (`1.5 cm`, `10 angstrom`). Split out of
//! `types.rs` to keep every function at its standards baseline.

use super::*;

impl<'a> Lower<'a> {
    /// Physical type body: `units base; name = value unit; ... end units;`
    /// The parser keeps the entries as flat children of the TypeDecl.
    /// Records each unit's value in the base unit in `phys_units`.
    pub(in crate::vhdl_lower) fn lower_phys_units(&mut self, kids: &[SyntaxNode]) {
        let Some(upos) = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Ident && self.kw(k) == "units")
        else {
            return;
        };
        let mut i = upos + 1;
        while i < kids.len() {
            let k = &kids[i];
            if k.kind() == SyntaxKind::Ident && self.kw(k) == "end" {
                break;
            }
            if k.kind() != SyntaxKind::Name {
                i += 1;
                continue;
            }
            let uname = self.text(k).to_ascii_lowercase();
            let is_derived = kids
                .get(i + 1)
                .is_some_and(|p| p.kind() == SyntaxKind::Punct && self.text(p) == "=");
            if !is_derived {
                // Base (primary) unit: value 1.
                self.phys_units.insert(uname, 1);
                i += 1;
                continue;
            }
            i = self.lower_derived_unit(kids, i, &uname);
        }
    }

    /// One derived unit entry `name = <value> [unit] ;` — the value may be a
    /// merged physical literal (`10 mm`), a number plus a separate unit name
    /// (`10 angstrom` for unit names outside the parser's built-in list), or
    /// a general expression. Returns the index after the entry's `;`.
    fn lower_derived_unit(&mut self, kids: &[SyntaxNode], mut i: usize, uname: &str) -> usize {
        let mut j = i + 2;
        let mut val: Option<u64> = None;
        if let Some(e) = kids.get(j) {
            match e.kind() {
                SyntaxKind::Literal => {
                    let t = self.text(e);
                    val = match t.split_once(char::is_whitespace) {
                        Some((num, unit)) => self.phys_lit_value(num, unit),
                        None => self
                            .parse_int_literal(t.trim())
                            .and_then(|v| v.to_u64())
                            .or_else(|| t.trim().parse::<f64>().ok().map(|f| f as u64)),
                    };
                    j += 1;
                }
                _ if is_expr_node(e.kind()) => {
                    if let Expr::Lit(v) = self.lower_expr(e, &self.consts.clone()) {
                        val = v.to_u64();
                    }
                    j += 1;
                }
                _ => {}
            }
        }
        // Separate unit name after a plain number: `nm = 10 angstrom;`
        if let Some(u) = kids.get(j).filter(|u| u.kind() == SyntaxKind::Name) {
            let un = self.text(u).to_ascii_lowercase();
            let base = self
                .phys_units
                .get(&un)
                .copied()
                .unwrap_or_else(|| time_unit_fs(&un));
            val = val.map(|v| v.saturating_mul(base));
        }
        self.phys_units.insert(uname.to_string(), val.unwrap_or(1));
        // Skip to the terminating `;` of this unit entry.
        while i < kids.len() && !(kids[i].kind() == SyntaxKind::Punct && self.text(&kids[i]) == ";")
        {
            i += 1;
        }
        i + 1
    }

    /// Value of a physical literal `num unit` in base units (the unit is
    /// either a user-declared physical unit or a built-in time/length/freq
    /// unit).
    pub(in crate::vhdl_lower) fn phys_lit_value(&mut self, num: &str, unit: &str) -> Option<u64> {
        let ul = unit.trim().to_ascii_lowercase();
        let base = self
            .phys_units
            .get(&ul)
            .copied()
            .unwrap_or_else(|| time_unit_fs(&ul));
        let n = self
            .parse_int_literal(num.trim())
            .and_then(|v| v.to_u64())
            .or_else(|| num.trim().parse::<f64>().ok().map(|f| f.max(0.0) as u64));
        n.map(|n| n.saturating_mul(base))
    }
}
