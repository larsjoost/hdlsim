//! X-mask propagation through fixed-width concatenations.

use super::codegen::Codegen;
use hdl_ir::Expr;

impl Codegen<'_> {
    /// Assemble per-part X masks in the same little-endian bit order as values.
    pub(super) fn concat_fragment_x(&self, parts: &[Expr]) -> Option<String> {
        let mut offset = 0usize;
        let mut code = format!("0{}", self.ty);
        for part in parts.iter().rev() {
            let width = self.expr_width(part);
            if width == 0 || width > 128 - offset {
                return None;
            }
            let mask = self.fragment_x(part)?;
            code = format!("({code} | (({mask}) << {offset}))");
            offset += width;
        }
        Some(code)
    }
}
