//! Conservative `$readmemh`/`$readmemb` normalization.
//!
//! A supported call is the first statement of an initial process and loads
//! known, correctly sized radix digits into one otherwise single-driven memory.
//! Two-argument calls require exact-depth unique in-bounds words, optionally
//! located by `@` directives. Four-argument calls require a literal in-bounds
//! range and an exact window without directives. Other processes, continuous
//! assignments, functions, and sensitivities must not reference that memory.
//! The call becomes ordered literal word assignments. Unsupported calls remain
//! for capability checking and interpreter fallback. Embedded words make file
//! contents part of the generated source and therefore of the AOT cache key.

use hdl_ir::elab::Flat;
use hdl_ir::value::{V0, V1};
use hdl_ir::{Expr, ProcKind, SigId, Stmt, Value};
use std::collections::{BTreeMap, BTreeSet};

pub(super) type Drivers = (Vec<BTreeSet<SigId>>, BTreeSet<SigId>);

pub(super) fn normalize_flat(flat: &mut Flat, drivers: &Drivers) -> bool {
    let proof = Proof::new(flat, drivers);
    let replacements: Vec<Option<ReadSpec>> = (0..flat.procs.len())
        .map(|pid| first_stmt(&flat.procs[pid].body).and_then(|stmt| proof.spec(pid, stmt)))
        .collect();
    let mut changed = false;
    for (pid, replacement) in replacements.into_iter().enumerate() {
        let Some(replacement) = replacement else {
            continue;
        };
        if let Some(stmt) = first_stmt_mut(&mut flat.procs[pid].body) {
            *stmt = replacement.rewrite();
            changed = true;
        }
    }
    changed
}

struct Proof<'a> {
    flat: &'a Flat,
    drivers: &'a Drivers,
    refs: References,
    reads: BTreeMap<SigId, usize>,
    has_writemem: bool,
}

impl<'a> Proof<'a> {
    fn new(flat: &'a Flat, drivers: &'a Drivers) -> Self {
        let mut reads: BTreeMap<SigId, usize> = BTreeMap::new();
        let mut has_writemem = false;
        for proc in &flat.procs {
            super::memfile_data::walk_stmt(&proc.body, &mut |stmt| {
                let Stmt::SysCall { name, args, .. } = stmt else {
                    return;
                };
                if matches!(name.as_str(), "writememh" | "writememb") {
                    has_writemem = true;
                }
                if matches!(name.as_str(), "readmemh" | "readmemb") {
                    if let Some(Expr::Sig(sid)) = args.get(1) {
                        let count = reads.entry(*sid).or_insert(0);
                        *count = (*count).saturating_add(1);
                    }
                }
            });
        }
        Self {
            flat,
            drivers,
            refs: References::new(flat),
            reads,
            has_writemem,
        }
    }

    fn spec(&self, pid: usize, stmt: &Stmt) -> Option<ReadSpec> {
        if self.has_writemem || self.flat.procs.get(pid)?.kind != ProcKind::Initial {
            return None;
        }
        let CallSpec {
            fname,
            sid,
            binary,
            range,
        } = parse_call(stmt)?;
        let (depth, width) = self.memory_shape(pid, sid)?;
        let text = std::fs::read_to_string(fname).ok()?;
        let words = parse_words(&text, depth, width, binary, range)?;
        Some(ReadSpec { sid, width, words })
    }

    fn memory_shape(&self, pid: usize, sid: SigId) -> Option<(usize, usize)> {
        if self.reads.get(&sid) != Some(&1)
            || self.refs.shared(pid, sid)
            || self.drivers.1.contains(&sid)
            || self
                .drivers
                .0
                .iter()
                .enumerate()
                .any(|(other, driven)| other != pid && driven.contains(&sid))
        {
            return None;
        }
        let sig = self.flat.signals.get(sid as usize)?;
        if matches!(sig.kind, hdl_ir::SigKind::Input | hdl_ir::SigKind::Inout)
            || sig.res_fn.is_some()
            || !super::const_mem::is_rw_mem(self.flat, sid)
        {
            return None;
        }
        let depth = sig.mem?;
        let width = sig.width;
        if depth == 0 || width == 0 || width > 128 || width.checked_mul(depth)? > 128 {
            return None;
        }
        Some((depth, width))
    }
}

#[derive(Default)]
struct References {
    bodies: Vec<BTreeSet<SigId>>,
    external: BTreeSet<SigId>,
    sensitive: BTreeSet<SigId>,
}

impl References {
    fn new(flat: &Flat) -> Self {
        let mut refs = Self::default();
        refs.collect_processes(flat);
        collect_external(flat, &mut refs.external, &mut refs.sensitive);
        refs
    }

    fn collect_processes(&mut self, flat: &Flat) {
        for proc in &flat.procs {
            let mut body = BTreeSet::new();
            super::memfile_data::walk_stmt(&proc.body, &mut |stmt| {
                collect_stmt_refs(stmt, &mut body, &mut self.sensitive);
            });
            collect_sens_refs(&proc.sens, &mut self.sensitive);
            if matches!(&proc.sens, hdl_ir::Sens::All) {
                self.sensitive.extend(body.iter().copied());
            }
            self.bodies.push(body);
        }
    }

    fn shared(&self, pid: usize, sid: SigId) -> bool {
        self.external.contains(&sid)
            || self.sensitive.contains(&sid)
            || self
                .bodies
                .iter()
                .enumerate()
                .any(|(other, refs)| other != pid && refs.contains(&sid))
    }
}

fn collect_external(flat: &Flat, external: &mut BTreeSet<SigId>, sensitive: &mut BTreeSet<SigId>) {
    for assign in &flat.assigns {
        collect_pair(&assign.lhs, &assign.rhs, external);
    }
    for func in &flat.functions {
        super::memfile_data::walk_stmt(func.body.as_ref(), &mut |stmt| {
            collect_stmt_refs(stmt, external, sensitive);
        });
        for &(_, sid) in &func.uplevel {
            external.insert(sid);
        }
        for (_, expr) in &func.dyn_locals {
            collect_expr_refs(expr, external);
        }
    }
    for (_, expr, init) in &flat.proc_dyn_locals {
        collect_expr_refs(expr, external);
        if let Some(expr) = init {
            collect_expr_refs(expr, external);
        }
    }
}

fn collect_sens_refs(sens: &hdl_ir::Sens, refs: &mut BTreeSet<SigId>) {
    if let hdl_ir::Sens::List(edges) = sens {
        collect_edge_refs(edges, refs);
    }
}

fn collect_edge_refs(edges: &[hdl_ir::Edge], refs: &mut BTreeSet<SigId>) {
    for edge in edges {
        refs.insert(edge.sig);
        if let Some(cond) = &edge.iff {
            collect_expr_refs(cond, refs);
        }
    }
}

fn collect_stmt_refs(stmt: &Stmt, refs: &mut BTreeSet<SigId>, sensitive: &mut BTreeSet<SigId>) {
    match stmt {
        Stmt::If { cond, .. } => collect_expr_refs(cond, refs),
        Stmt::Case { expr, items, .. } => collect_case_refs(expr, items, refs),
        Stmt::Assign { lhs, rhs, .. } | Stmt::ProcContAssign { lhs, rhs } => {
            collect_pair(lhs, rhs, refs);
        }
        Stmt::AssignDelayed {
            lhs, rhs, delay, ..
        } => {
            collect_pair(lhs, rhs, refs);
            collect_expr_refs(delay, refs);
        }
        Stmt::Wait { sens, .. } => collect_wait_refs(sens, refs, sensitive),
        Stmt::WaitUntil {
            cond,
            sens,
            timeout,
        } => collect_wait_until_refs(cond, sens, timeout, refs, sensitive),
        Stmt::SysCall { args, shapes, .. } => collect_args_refs(args, shapes, refs),
        Stmt::For { cond, .. } => collect_expr_refs(cond, refs),
        Stmt::Repeat { count, .. } => collect_expr_refs(count, refs),
        Stmt::ExprStmt(expr) => collect_expr_refs(expr, refs),
        Stmt::Return(expr) => collect_expr_refs(expr, refs),
        Stmt::Deassign { lhs } => collect_expr_refs(lhs, refs),
        _ => {}
    }
}

fn collect_case_refs(expr: &Expr, items: &[(Vec<Expr>, Stmt)], refs: &mut BTreeSet<SigId>) {
    collect_expr_refs(expr, refs);
    for (choices, _) in items {
        collect_many(choices, refs);
    }
}

fn collect_wait_refs(
    sens: &[hdl_ir::Edge],
    refs: &mut BTreeSet<SigId>,
    sensitive: &mut BTreeSet<SigId>,
) {
    collect_edge_refs(sens, refs);
    collect_edge_refs(sens, sensitive);
}

fn collect_wait_until_refs(
    cond: &Option<Expr>,
    sens: &[hdl_ir::Edge],
    timeout: &Option<Expr>,
    refs: &mut BTreeSet<SigId>,
    sensitive: &mut BTreeSet<SigId>,
) {
    if let Some(cond) = cond {
        collect_expr_refs(cond, refs);
    }
    collect_wait_refs(sens, refs, sensitive);
    if let Some(timeout) = timeout {
        collect_expr_refs(timeout, refs);
    }
}

fn collect_args_refs(args: &[Expr], shapes: &[hdl_ir::ShapeBind], refs: &mut BTreeSet<SigId>) {
    collect_many(args, refs);
    for shape in shapes {
        collect_pair(&shape.lo, &shape.asc, refs);
        for (lo, size) in &shape.dims {
            collect_pair(lo, size, refs);
        }
    }
}

fn collect_expr_refs(expr: &Expr, refs: &mut BTreeSet<SigId>) {
    match expr {
        Expr::Sig(sid) | Expr::SigAttr { sig: sid, .. } => {
            refs.insert(*sid);
        }
        Expr::Un { e, .. }
        | Expr::Stream { e, .. }
        | Expr::Resize { e, .. }
        | Expr::ToString { e, .. }
        | Expr::Rising(e)
        | Expr::Falling(e)
        | Expr::Prev(e)
        | Expr::ToInt(e)
        | Expr::Signed(e) => collect_expr_refs(e, refs),
        Expr::Bin { l, r, .. } => collect_pair(l, r, refs),
        Expr::Cond { c, t, e } => {
            collect_pair(c, t, refs);
            collect_expr_refs(e, refs);
        }
        Expr::Call { args, shapes, .. } => collect_args_refs(args, shapes, refs),
        Expr::Concat(parts) => collect_many(parts, refs),
        Expr::Replicate { count, e } | Expr::Idx { e, i: count } => collect_pair(count, e, refs),
        Expr::Sel { e, msb, lsb } => {
            collect_pair(msb, lsb, refs);
            collect_expr_refs(e, refs);
        }
        Expr::Lit(_) | Expr::Real(_) | Expr::Hier(_) => {}
    }
}

fn collect_pair(lhs: &Expr, rhs: &Expr, refs: &mut BTreeSet<SigId>) {
    collect_expr_refs(lhs, refs);
    collect_expr_refs(rhs, refs);
}

fn collect_many(exprs: &[Expr], refs: &mut BTreeSet<SigId>) {
    for expr in exprs {
        collect_expr_refs(expr, refs);
    }
}

struct CallSpec {
    fname: String,
    sid: SigId,
    binary: bool,
    range: Option<(u64, u64)>,
}

struct ReadWord {
    index: usize,
    value: u128,
}

struct ReadSpec {
    sid: SigId,
    width: usize,
    words: Vec<ReadWord>,
}

impl ReadSpec {
    fn rewrite(self) -> Stmt {
        Stmt::Block(
            self.words
                .iter()
                .map(|word| word_assign(self.sid, self.width, word.index, word.value))
                .collect(),
        )
    }
}

fn parse_call(stmt: &Stmt) -> Option<CallSpec> {
    let Stmt::SysCall { name, args, shapes } = stmt else {
        return None;
    };
    if !shapes.is_empty() || !matches!(args.len(), 2 | 4) {
        return None;
    }
    let binary = match name.as_str() {
        "readmemh" => false,
        "readmemb" => true,
        _ => return None,
    };
    let Expr::Lit(value) = &args[0] else {
        return None;
    };
    if value.real || !value.is_known() {
        return None;
    }
    let Expr::Sig(sid) = &args[1] else {
        return None;
    };
    let range = match args.len() {
        2 => None,
        4 => Some((literal_index(&args[2])?, literal_index(&args[3])?)),
        _ => return None,
    };
    Some(CallSpec {
        fname: super::fmt::string_of(value),
        sid: *sid,
        binary,
        range,
    })
}

fn literal_index(expr: &Expr) -> Option<u64> {
    let Expr::Lit(value) = expr else {
        return None;
    };
    if value.real || !value.is_known() {
        return None;
    }
    value.to_u64()
}

fn parse_words(
    text: &str,
    depth: usize,
    width: usize,
    binary: bool,
    range: Option<(u64, u64)>,
) -> Option<Vec<ReadWord>> {
    match range {
        Some((start, finish)) => parse_range_words(text, depth, width, binary, start, finish),
        None => parse_full_words(text, depth, width, binary),
    }
}

fn parse_range_words(
    text: &str,
    depth: usize,
    width: usize,
    binary: bool,
    start: u64,
    finish: u64,
) -> Option<Vec<ReadWord>> {
    let depth = u64::try_from(depth).ok()?;
    if start > finish || finish >= depth {
        return None;
    }
    let count = finish.checked_sub(start)?.checked_add(1)?;
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if u64::try_from(tokens.len()).ok()? != count {
        return None;
    }
    tokens
        .iter()
        .enumerate()
        .map(|(offset, token)| {
            let address = start.checked_add(u64::try_from(offset).ok()?)?;
            Some(ReadWord {
                index: usize::try_from(address).ok()?,
                value: parse_word(token, width, binary)?,
            })
        })
        .collect()
}

fn parse_full_words(text: &str, depth: usize, width: usize, binary: bool) -> Option<Vec<ReadWord>> {
    let mut address = 0u64;
    let mut seen = BTreeSet::new();
    let mut words = Vec::new();
    for token in text.split_whitespace() {
        if let Some(digits) = token.strip_prefix('@') {
            address = parse_address(digits, depth)?;
            continue;
        }
        let index = usize::try_from(address).ok()?;
        if index >= depth || !seen.insert(index) {
            return None;
        }
        words.push(ReadWord {
            index,
            value: parse_word(token, width, binary)?,
        });
        address = address.checked_add(1)?;
    }
    if words.len() != depth {
        return None;
    }
    Some(words)
}

fn parse_address(text: &str, depth: usize) -> Option<u64> {
    let digits = text.replace('_', "");
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let address = u64::from_str_radix(&digits, 16).ok()?;
    if address >= u64::try_from(depth).ok()? {
        return None;
    }
    Some(address)
}

fn parse_word(token: &str, width: usize, binary: bool) -> Option<u128> {
    let digits = token.replace('_', "");
    let radix = if binary { 2 } else { 16 };
    let expected = if binary { width } else { width.div_ceil(4) };
    if digits.len() != expected || !digits.chars().all(|c| c.is_digit(radix)) {
        return None;
    }
    let value = u128::from_str_radix(&digits, radix).ok()?;
    if width < 128 && value >= (1u128 << width) {
        return None;
    }
    Some(value)
}

fn word_assign(sid: SigId, width: usize, index: usize, word: u128) -> Stmt {
    let lhs = Expr::Idx {
        e: Box::new(Expr::Sig(sid)),
        i: Box::new(Expr::Lit(Value::from_u64(32, index as u64))),
    };
    let rhs = Expr::Lit(value_literal(width, word));
    Stmt::Assign {
        lhs,
        rhs,
        nba: false,
    }
}

fn value_literal(width: usize, word: u128) -> Value {
    let bits = (0..width)
        .map(|bit| if (word >> bit) & 1 == 1 { V1 } else { V0 })
        .collect();
    Value::from_bits(bits)
}

fn first_stmt(stmt: &Stmt) -> Option<&Stmt> {
    match stmt {
        Stmt::Spanned { inner, .. } => first_stmt(inner),
        Stmt::Block(stmts) => stmts.first().and_then(|stmt| first_stmt(stmt)),
        _ => Some(stmt),
    }
}

fn first_stmt_mut(stmt: &mut Stmt) -> Option<&mut Stmt> {
    match stmt {
        Stmt::Spanned { inner, .. } => first_stmt_mut(inner),
        Stmt::Block(stmts) => stmts.first_mut().and_then(|stmt| first_stmt_mut(stmt)),
        _ => Some(stmt),
    }
}
