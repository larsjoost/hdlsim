//! Named call associations: `f(formal => actual)`. The parser keeps the
//! argument tokens flat in both call forms (expression `Call` and call
//! statement), so a named association's formal identifier is not an
//! expression child — a plain expr-child scan silently drops it and binds
//! the actual positionally (`f(pc => 1)` lowered like `f(1)`). These
//! helpers detect named associations in the flat token run and reorder
//! the lowered actuals into the callee's formal order, filling omitted
//! formals from their interface defaults.

use super::*;

/// Per-argument formal names of a call's argument list, parallel to the
/// lowered arguments: `Some("pc")` for a named association, `None` for a
/// positional one.
pub(in crate::vhdl_lower) type NamedArgs = Vec<Option<String>>;

/// One top-level argument of a call, as scanned from the flat token run:
/// the optional formal of a named association and the actual's expression
/// nodes (one for a well-formed association).
struct CallArgChunk {
    formal: Option<String>,
    nodes: Vec<SyntaxNode>,
}

impl<'a> Lower<'a> {
    /// The call's named-association structure as flattened argument nodes
    /// plus each argument's formal name — `None` when the call carries no
    /// named association, or one whose actual is not a single expression
    /// node; callers fall back to their legacy positional scans then.
    /// Callee tokens (name, attribute) always precede the argument-list
    /// parenthesis and never enter a chunk.
    pub(in crate::vhdl_lower) fn named_call_args(
        &self,
        kids: &[SyntaxNode],
    ) -> Option<(Vec<SyntaxNode>, NamedArgs)> {
        let chunks = self.split_call_chunks(kids)?;
        let nodes: Vec<SyntaxNode> = chunks
            .iter()
            .flat_map(|c| c.nodes.iter().cloned())
            .collect();
        let named: NamedArgs = chunks
            .iter()
            .flat_map(|c| c.nodes.iter().map(move |_| c.formal.clone()))
            .collect();
        Some((nodes, named))
    }

    /// Split the call's token run into top-level argument chunks, `None`
    /// when there is no named association or a named association's actual
    /// is not a single expression node. A chunk starting with a name-like
    /// token followed by `=>` — one merged punct node (call-statement
    /// form) or the `=` `>` pair (expression form) — is a named
    /// association. Inner parentheses never surface here (nested calls,
    /// aggregates and parenthesized expressions are single CST nodes),
    /// but depth tracking keeps the split robust regardless.
    fn split_call_chunks(&self, kids: &[SyntaxNode]) -> Option<Vec<CallArgChunk>> {
        let mut chunks: Vec<CallArgChunk> = Vec::new();
        let mut cur: Option<CallArgChunk> = None;
        let mut depth = 0usize;
        let mut named = false;
        for i in 0..kids.len() {
            let k = &kids[i];
            let t = self.text(k);
            if k.kind() == SyntaxKind::Punct {
                Self::bump_call_punct(&t, &mut depth, &mut cur, &mut chunks);
                continue;
            }
            let Some(c) = cur.as_mut() else {
                continue; // callee tokens before the argument list
            };
            if c.nodes.is_empty()
                && depth == 1
                && is_name_like(k)
                && self.assoc_arrow_follows(kids, i)
            {
                c.formal = Some(t.to_ascii_lowercase());
                named = true;
                continue;
            }
            if is_expr_node(k.kind()) {
                c.nodes.push(k.clone());
            }
        }
        if let Some(c) = cur {
            chunks.push(c);
        }
        if !named {
            return None;
        }
        chunks
            .iter()
            .all(|c| c.formal.is_none() || c.nodes.len() == 1)
            .then_some(chunks)
    }

    /// Punct side of `split_call_chunks`: `(` at depth 0 opens the first
    /// argument chunk, `)` closes the nesting level, `,` at depth 1 ends
    /// one chunk and opens the next. Everything else (nested parens,
    /// operators inside a parenthesized actual) stays inside `cur`.
    fn bump_call_punct(
        t: &str,
        depth: &mut usize,
        cur: &mut Option<CallArgChunk>,
        chunks: &mut Vec<CallArgChunk>,
    ) {
        match t {
            "(" => {
                *depth += 1;
                if *depth == 1 {
                    *cur = Some(CallArgChunk {
                        formal: None,
                        nodes: Vec::new(),
                    });
                }
            }
            ")" => *depth = depth.saturating_sub(1),
            "," if *depth == 1 => {
                if let Some(c) = cur.take() {
                    chunks.push(c);
                }
                *cur = Some(CallArgChunk {
                    formal: None,
                    nodes: Vec::new(),
                });
            }
            _ => {}
        }
    }

    /// Does the token run carry `=>` right after position `i` — as one
    /// merged punct node (call-statement form) or the `=` `>` pair
    /// (expression form)?
    fn assoc_arrow_follows(&self, kids: &[SyntaxNode], i: usize) -> bool {
        match kids.get(i + 1) {
            Some(n) if self.text(n) == "=>" => true,
            Some(n) if self.text(n) == "=" => kids.get(i + 2).is_some_and(|m| self.text(m) == ">"),
            _ => false,
        }
    }

    /// Reorder named call actuals into the callee's formal order. The
    /// overload candidates for `fname` come from `funcs`, falling back to
    /// the design-wide `funcs_ce` table (a use clause may name one function
    /// of a package without merging its body siblings — same two-level
    /// lookup as const-eval); a candidate binds when every named formal
    /// matches one of its parameter names, each positional actual takes
    /// its same-index formal (LRM 1076 §10.5.2), and every omitted formal
    /// has an interface default. Returns the full-arity actuals in formal
    /// order with their argument nodes — `None` for a default-filled gap,
    /// which never yields a shape bind (only signal/slice actuals do).
    /// `None` keeps the caller's positional lowering: unknown callee,
    /// unmatched formal, or a gap with no default.
    pub(in crate::vhdl_lower) fn order_named_call_args(
        &self,
        fname: &str,
        args: &[Expr],
        arg_nodes: &[SyntaxNode],
        named: &NamedArgs,
    ) -> Option<(Vec<Expr>, Vec<Option<SyntaxNode>>)> {
        if named.len() != args.len() || !named.iter().any(Option::is_some) {
            return None;
        }
        self.func_cands(fname)
            .map(|(_, c)| c.as_slice())
            .unwrap_or(&[])
            .iter()
            .find_map(|c| Self::bind_named_to_formals(c, args, arg_nodes, named))
            .or_else(|| {
                self.funcs_ce
                    .get(fname)
                    .into_iter()
                    .flatten()
                    .find_map(|c| Self::bind_named_to_formals(c, args, arg_nodes, named))
            })
    }

    /// Bind one overload candidate's formals: named associations by formal
    /// name, positionals by index, gaps from the interface defaults.
    fn bind_named_to_formals(
        c: &FuncIr,
        args: &[Expr],
        arg_nodes: &[SyntaxNode],
        named: &NamedArgs,
    ) -> Option<(Vec<Expr>, Vec<Option<SyntaxNode>>)> {
        if args.len() > c.args.len() {
            return None;
        }
        let mut bound: Vec<Option<usize>> = vec![None; c.args.len()];
        for (j, f) in named.iter().enumerate() {
            let Some(f) = f else { continue };
            let p = c.args.iter().position(|a| a.0.eq_ignore_ascii_case(f))?;
            if bound[p].is_some() {
                return None; // duplicate association for the formal
            }
            bound[p] = Some(j);
        }
        for (j, f) in named.iter().enumerate() {
            if f.is_none() {
                if bound[j].is_some() {
                    return None; // named formal inside the positional prefix
                }
                bound[j] = Some(j);
            }
        }
        let mut out_args = Vec::with_capacity(c.args.len());
        let mut out_nodes = Vec::with_capacity(c.args.len());
        for (p, j) in bound.iter().enumerate() {
            match j {
                Some(j) => {
                    out_args.push(args[*j].clone());
                    out_nodes.push(arg_nodes.get(*j).cloned());
                }
                None => {
                    let d = c.defaults.get(p).and_then(|d| d.as_ref())?;
                    out_args.push(Expr::Lit(d.clone()));
                    out_nodes.push(None);
                }
            }
        }
        Some((out_args, out_nodes))
    }
}

/// A name-like token that can start a named association's formal: plain
/// identifiers in call arguments (operator-symbol formals only occur in
/// instantiation/port maps, which have their own association nodes).
fn is_name_like(k: &SyntaxNode) -> bool {
    matches!(k.kind(), SyntaxKind::Ident | SyntaxKind::Name)
}
