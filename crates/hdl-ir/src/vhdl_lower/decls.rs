//! Object-declaration lowering: files and the shared declaration child modules (aliases, signals, constants, protected-method stubs).
//!
//! Extracted verbatim from vhdl_lower.rs (pure move, no logic changes).

use super::*;

mod alias;
mod const_runtime;
mod constant;
mod fn_constant;
mod prot;
mod signal;

impl<'a> Lower<'a> {
    /// `file f [, g] : text [open <mode> is "path"];` — bind each file name to
    /// its path as a string constant (`input`/`output` default to the
    /// stdin/stdout markers), so textio syscalls can find the file at runtime.
    pub(super) fn lower_file_decl(&mut self, d: &SyntaxNode) {
        let kids = real_children(d);
        let Some(colon) = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ":")
        else {
            return;
        };
        let names: Vec<String> = kids[..colon]
            .iter()
            .filter(|k| k.kind() == SyntaxKind::Name)
            .map(|k| self.kw(k))
            .collect();
        let path = kids[colon + 1..]
            .iter()
            .find(|k| k.kind() == SyntaxKind::Literal)
            .map(|k| self.text(k).trim_matches('"').to_string());
        for n in names {
            let p = match &path {
                Some(p) => p.clone(),
                None if n == "input" => "stdin".to_string(),
                None if n == "output" => "stdout".to_string(),
                // Path-less file: a unique marker constant, resolved at
                // runtime — `$textio_file_open` binds it to the actual path
                // (kernel-side map), writeline/readline consult the map.
                None => {
                    let marker = format!("$file:{}#{}", n, self.file_seq);
                    self.file_seq += 1;
                    marker
                }
            };
            Rc::make_mut(&mut self.consts).insert(n, string_value(&p));
        }
    }
}
