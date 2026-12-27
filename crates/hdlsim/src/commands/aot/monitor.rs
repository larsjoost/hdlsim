//! Runtime `$monitor` registration and settled-delta emission.

use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::{Expr, Stmt};
use std::cell::Cell;
use std::fmt::Write as _;

#[derive(Clone, Copy)]
pub(super) struct Entry<'a> {
    args: &'a [Expr],
    scope: &'a str,
}

pub(super) struct Monitors<'a> {
    entries: Vec<Entry<'a>>,
    cursor: Cell<usize>,
    failed: Cell<bool>,
}

impl<'a> Monitors<'a> {
    pub(super) fn new(flat: &'a Flat) -> Self {
        let mut entries = Vec::new();
        for proc in &flat.procs {
            walk_stmt(&proc.body, &mut |stmt| {
                if let Stmt::SysCall { name, args, .. } = stmt {
                    if name == "monitor" {
                        entries.push(Entry {
                            args,
                            scope: &proc.scope,
                        });
                    }
                }
            });
        }
        Self {
            entries,
            cursor: Cell::new(0),
            failed: Cell::new(false),
        }
    }

    pub(super) fn has_entries(&self) -> bool {
        !self.entries.is_empty()
    }

    fn next(&self) -> Option<(usize, Entry<'a>)> {
        let cursor = self.cursor.get();
        self.cursor.set(cursor + 1);
        self.entries
            .get(cursor)
            .copied()
            .map(|entry| (cursor, entry))
    }

    fn fail(&self) {
        self.failed.set(true);
    }

    pub(super) fn finish(&self) -> Result<(), String> {
        if !self.failed.get() && self.cursor.get() == self.entries.len() {
            Ok(())
        } else {
            Err("monitor statement traversal".into())
        }
    }
}

fn walk_stmt<'a>(stmt: &'a Stmt, f: &mut impl FnMut(&'a Stmt)) {
    f(stmt);
    match stmt {
        Stmt::Spanned { inner, .. } => walk_stmt(inner, f),
        Stmt::Block(stmts) => {
            for stmt in stmts {
                walk_stmt(stmt, f);
            }
        }
        Stmt::If { then, els, .. } => {
            walk_stmt(then, f);
            if let Some(stmt) = els {
                walk_stmt(stmt, f);
            }
        }
        Stmt::Case { items, default, .. } => {
            for (_, body) in items {
                walk_stmt(body, f);
            }
            if let Some(stmt) = default {
                walk_stmt(stmt, f);
            }
        }
        Stmt::Delay { stmt, .. }
        | Stmt::Wait { body: stmt, .. }
        | Stmt::Repeat { body: stmt, .. } => walk_stmt(stmt, f),
        Stmt::For {
            init, body, step, ..
        } => {
            walk_stmt(init, f);
            walk_stmt(body, f);
            walk_stmt(step, f);
        }
        _ => {}
    }
}

impl Codegen<'_> {
    pub(super) fn emit_monitor_fields(&mut self) {
        if self.monitors.has_entries() {
            writeln!(self.out, "    monitor_ids: Vec<usize>,")
                .expect("write to String is infallible");
            writeln!(self.out, "    monitor_last: Vec<Option<Vec<u128>>>,")
                .expect("write to String is infallible");
        }
    }

    pub(super) fn emit_monitor_ctor(&mut self) {
        if self.monitors.has_entries() {
            writeln!(self.out, "            monitor_ids: Vec::new(),")
                .expect("write to String is infallible");
            writeln!(self.out, "            monitor_last: Vec::new(),")
                .expect("write to String is infallible");
        }
    }

    pub(super) fn emit_monitor(&mut self, pad: &str) {
        let Some((id, entry)) = self.monitors.next() else {
            self.monitors.fail();
            return;
        };
        writeln!(self.out, "{pad}self.monitor_ids.push({id});")
            .expect("write to String is infallible");
        writeln!(self.out, "{pad}self.monitor_last.push(None);")
            .expect("write to String is infallible");
        self.emit_display_at(entry.args, false, true, pad, entry.scope);
    }

    pub(super) fn emit_monitor_check(&mut self) {
        if !self.monitors.has_entries() {
            return;
        }
        writeln!(self.out, "            if active.is_empty() {{")
            .expect("write to String is infallible");
        self.emit_monitor_check_active();
        writeln!(self.out, "            }}").expect("write to String is infallible");
    }

    fn emit_monitor_check_active(&mut self) {
        let entries = self.monitors.entries.clone();
        writeln!(
            self.out,
            "                for mi in 0..self.monitor_ids.len() {{"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "                    let id = self.monitor_ids[mi];"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "                    let values = match id {{")
            .expect("write to String is infallible");
        for (id, entry) in entries.iter().enumerate() {
            let values = self.monitor_values(entry.args);
            writeln!(self.out, "                        {id} => vec![{values}],")
                .expect("write to String is infallible");
        }
        writeln!(self.out, "                        _ => Vec::new(),")
            .expect("write to String is infallible");
        writeln!(self.out, "                    }};").expect("write to String is infallible");
        writeln!(
            self.out,
            "                    if self.monitor_last[mi].as_ref() != Some(&values) {{"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "                        self.monitor_last[mi] = Some(values);"
        )
        .expect("write to String is infallible");
        self.emit_monitor_displays(&entries);
        writeln!(self.out, "                    }}").expect("write to String is infallible");
        writeln!(self.out, "                }}").expect("write to String is infallible");
    }

    fn emit_monitor_displays(&mut self, entries: &[Entry<'_>]) {
        writeln!(self.out, "                        match id {{")
            .expect("write to String is infallible");
        for (id, entry) in entries.iter().enumerate() {
            writeln!(self.out, "                            {id} => {{")
                .expect("write to String is infallible");
            self.emit_display_at(
                entry.args,
                false,
                true,
                "                                ",
                "",
            );
            writeln!(self.out, "                            }}")
                .expect("write to String is infallible");
        }
        writeln!(self.out, "                            _ => {{}}")
            .expect("write to String is infallible");
        writeln!(self.out, "                        }}").expect("write to String is infallible");
    }

    fn monitor_values(&self, args: &[Expr]) -> String {
        let offset = super::fmt::format_parts(args)
            .map(|(_, offset)| offset)
            .unwrap_or(0);
        args.iter()
            .skip(offset)
            .map(|arg| format!("({}) as u128", self.gen_expr(arg)))
            .collect::<Vec<_>>()
            .join(", ")
    }
}
