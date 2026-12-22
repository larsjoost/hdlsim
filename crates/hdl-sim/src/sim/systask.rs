//! System task dispatch: `$display`/`$write`/`$monitor`, severity
//! report/assert tasks, `$finish`/`$stop`, array and class-object
//! statements, `$rand_solve`, the memory load/store entry points, and the
//! fallback to user procedures. Also the frame-slot-aware `store_value`/
//! `width_of_target` pair shared by the statement and textio paths.
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use super::stop;
use super::value_util::{string_of, uniform_step};
use super::{truthy, Simulator};
use crate::events::{MessageSeverity, SimEvent};
use crate::rand;
use hdl_ir::elab::FlatSigId;
use hdl_ir::fmt_time;
use hdl_ir::value::Value;
use hdl_ir::{Expr, ShapeBind, SigId};
use hdl_syntax::expect_invariant;

impl Simulator {
    /// Dispatch a system call (builtin task/procedure or user subprogram).
    /// `locals` is the subprogram frame when called from one: frame slots
    /// (`Expr::Sig(i)` with `i < locals.len()`) shadow real signals, matching
    /// `eval_expr`.
    pub(super) fn sys_call(
        &mut self,
        name: &str,
        args: &[Expr],
        shapes: &[ShapeBind],
        mut locals: Option<&mut Vec<Value>>,
    ) {
        use hdl_ir::internal_names::*;
        match name {
            // `arr = new[n]` — resize a dynamic array / queue.
            _ if name == FUNC_ARRAY_NEW => self.systask_array_new(args, locals.as_deref()),
            // Array method statement: `q.push_back(x)` — lowered to
            // `$array_push_back` with the array as args[0].
            m if m.starts_with(NS_ARRAY) && m != FUNC_ARRAY_NEW => {
                self.systask_array_method(m, args, locals.as_deref());
            }
            // SV class constructor: `c = new C(args)` — push an object word,
            // store its handle in `c`, run `C::new` if defined.
            m if m.starts_with(NS_NEW) => self.systask_new_object(m, args),
            // Void method call as a statement: `c.do(args);`
            m if m.starts_with(NS_CALLMETHOD) => {
                self.systask_call_method(m, args, locals.as_deref());
            }
            "display" | "write" => self.systask_display_write(name, args, locals.as_deref()),
            "monitor" => self.systask_monitor(args, locals.as_deref()),
            "assert" => self.systask_assert(args, locals.as_deref()),
            "report" => self.systask_report(args, locals.as_deref()),
            // Verilog `force`/`release` (IEEE 1364 §11.5/10.4): a driver
            // class that overrides all drivers until released.
            "force" | "release" => self.sys_force_release(name, args, locals.as_deref()),
            "sva_assert" => self.systask_sva_assert(args, locals.as_deref()),
            "error" | "fatal" => self.systask_error_fatal(name, args, locals.as_deref()),
            "warning" | "info" => self.systask_warning_info(name, args, locals.as_deref()),
            "finish" => {
                self.finished = true;
                self.note_stop(stop::StopReason::Finish(None));
            }
            _ if name == FUNC_ENV_FINISH => self.systask_env_finish(args, locals.as_deref()),
            "stop" => {
                self.stopped = true;
                self.note_stop(stop::StopReason::Stop);
            }
            "readmemh" | "readmemb" => self.systask_readmem(name, args, locals.as_deref()),
            "writememh" | "writememb" => self.systask_writemem(name, args, locals.as_deref()),
            "rand_solve" => self.systask_rand_solve(args, locals.as_deref()),
            // std.textio: `write(l, v)` appends the formatted value to the
            // line buffer (right-aligned: first char in the highest used
            // byte). The buffer may be a subprogram frame slot (a
            // procedure-local `variable l : line`) — those grow to fit,
            // matching VHDL's unconstrained line/string semantics.
            _ if name == FUNC_TEXTIO_WRITE => self.textio_write(args, &mut locals),

            // `writeline(f, l)` — print the line (stdout) or append to the file.
            _ if name == FUNC_TEXTIO_WRITELINE => self.textio_writeline(args, &mut locals),

            // `file_open([status,] f, path, mode)` — bind the path to the
            // file's marker (path-less declarations lower to a unique
            // `$file:…` constant) or to a literal-path declaration's path.
            // `write_mode` (file_open_kind 1) truncates, matching VHDL open
            // semantics; read/append keep existing content.
            _ if name == FUNC_TEXTIO_FILE_OPEN => self.textio_file_open(args, &mut locals),

            // `file_close(f)` — drop the binding; writes are flushed per
            // writeline, so there is no buffered handle to close.
            _ if name == FUNC_TEXTIO_FILE_CLOSE => self.textio_file_close(args, &mut locals),

            // `readline(f, l)` — read the next line of the file into `l`.
            _ if name == FUNC_TEXTIO_READLINE => self.textio_readline(args, &mut locals),

            // `read(l, v)` — parse the first whitespace-delimited token of the
            // line into `v` (decimal integer, or string for wide targets).
            // Both targets may be subprogram frame slots.
            _ if name == FUNC_TEXTIO_READ => self.textio_read(args, &mut locals),

            // `deallocate(l)` — TEXTIO line: set the accessed buffer empty
            // (null access). Subsequent writes append from scratch.
            "deallocate" => self.textio_deallocate(args, &mut locals),

            _ => self.systask_user_procedure(name, args, shapes, locals),
        }
    }

    fn systask_array_new(&mut self, args: &[Expr], locals: Option<&Vec<Value>>) {
        if let (Some(Expr::Sig(sig)), Some(n)) = (args.first(), args.get(1)) {
            let n = self.eval_expr(n, locals).to_u64().unwrap_or(0) as usize;
            let sig = *sig as FlatSigId;
            let w = self.flat.signals[sig as usize].width;
            if self.mem_grow_ok(sig as usize, n.saturating_sub(1)) {
                self.mems[sig as usize].resize(n, Value::x(w.max(1)));
                self.vals[sig as usize] = Value::from_u64(32, n as u64);
                // Direct write bypassing set_sig — mark the worklist dirty
                // so assigns reading the queue/length re-evaluate.
                self.dirty_sigs.push(sig);
            }
        }
    }

    fn systask_array_method(&mut self, m: &str, args: &[Expr], locals: Option<&Vec<Value>>) {
        let method = &m[hdl_ir::internal_names::NS_ARRAY.len()..];
        if let Some(Expr::Sig(sig)) = args.first() {
            let sig = *sig as FlatSigId;
            if self.is_mem[sig as usize] {
                let w = self.flat.signals[sig as usize].width.max(1);
                let margs: Vec<Value> = args[1..]
                    .iter()
                    .map(|a| self.eval_expr(a, locals).resize(w))
                    .collect();
                match method {
                    "push_back" => {
                        if let Some(v) = margs.first() {
                            self.mems[sig as usize].push(v.clone());
                        }
                    }
                    "push_front" => {
                        if let Some(v) = margs.first() {
                            self.mems[sig as usize].insert(0, v.clone());
                        }
                    }
                    "pop_back" => {
                        self.mems[sig as usize].pop();
                    }
                    "pop_front" if !self.mems[sig as usize].is_empty() => {
                        self.mems[sig as usize].remove(0);
                    }
                    _ => {}
                }
                let n = self.mems[sig as usize].len();
                self.vals[sig as usize] = Value::from_u64(32, n as u64);
                // Direct write bypassing set_sig — mark the worklist dirty
                // so assigns reading the queue/length re-evaluate.
                self.dirty_sigs.push(sig);
            }
        }
    }

    fn systask_new_object(&mut self, m: &str, args: &[Expr]) {
        let cn = &m["$new::".len()..];
        let w = self
            .objmem
            .get(cn)
            .map(|ms| self.flat.signals[*ms as usize].width.max(1))
            .unwrap_or(64);
        let handle = {
            let mut objs = self.objs.borrow_mut();
            let words = objs.entry(cn.to_string()).or_default();
            words.push(Value::x(w));
            (words.len() - 1) as u64
        };
        if let Some(Expr::Sig(sig)) = args.first() {
            let sig = *sig as FlatSigId;
            let sw = self.flat.signals[sig as usize].width.max(1);
            self.vals[sig as usize] = Value::from_u64(64, handle).resize(sw);
            // Direct write bypassing set_sig — mark the worklist dirty.
            self.dirty_sigs.push(sig);
        }
        let fname = format!("{}::new", cn);
        if let Some(fi) = self.func_match(&fname, args.get(1..).unwrap_or(&[]), None) {
            let saved = self.cur_obj.replace(handle);
            self.run_func(fi, &args[1..], &[], None);
            self.cur_obj.set(saved);
        }
    }

    fn systask_call_method(&mut self, m: &str, args: &[Expr], locals: Option<&Vec<Value>>) {
        let rest = &m["$callmethod::".len()..]; // `C::m`
        if let Some(fi) = self.func_match(rest, args.get(1..).unwrap_or(&[]), locals) {
            let obj = args
                .first()
                .map(|a| self.eval_expr(a, locals).to_u64().unwrap_or(u64::MAX))
                .unwrap_or(u64::MAX);
            let saved = self.cur_obj.replace(obj);
            self.run_func(fi, &args[1..], &[], None);
            self.cur_obj.set(saved);
        }
    }

    fn systask_display_write(&mut self, name: &str, args: &[Expr], locals: Option<&Vec<Value>>) {
        let text = self.fmt_args(args, locals);
        let text = if name == "display" {
            format!("{}\n", text)
        } else {
            text
        };
        self.emit(SimEvent::Message {
            scope: None,
            text,
            time_fs: self.time,
            span: self.cur_span,
            severity: None,
        });
    }

    fn systask_monitor(&mut self, args: &[Expr], locals: Option<&Vec<Value>>) {
        self.monitor.push(args.to_vec());
        self.monitor_last.push(None);
        let text = self.fmt_args(&self.monitor[self.monitor.len() - 1].clone(), locals);
        self.emit(SimEvent::Message {
            scope: None,
            text: format!("{}\n", text),
            time_fs: self.time,
            span: self.cur_span,
            severity: None,
        });
    }

    fn systask_assert(&mut self, args: &[Expr], locals: Option<&Vec<Value>>) {
        self.assertions_evaluated += 1;
        // Fire only when definitely false; an X condition is unknown (no fire).
        let ok = args
            .first()
            .map(|a| self.eval_expr(a, locals).to_u64() != Some(0));
        if !ok.unwrap_or(true) {
            let msg = args
                .get(1)
                .map(|a| string_of(&self.eval_expr(a, locals)))
                .unwrap_or_default();
            let severity = args.get(2).and_then(|a| {
                MessageSeverity::from_name(
                    &string_of(&self.eval_expr(a, locals)).to_ascii_lowercase(),
                )
            });
            if severity == Some(MessageSeverity::Failure) {
                // Only severity failure is a failed test (LRM 10.2 with
                // the vendor verdict rule: Questa's exit code ignores
                // assert severity error).
                let text = format!("assertion failed at t={}: {}", fmt_time(self.time), msg);
                self.emit_severity_message(
                    format!("{text}\n"),
                    self.cur_span,
                    MessageSeverity::Failure,
                );
                self.fail(text);
                self.abort_on_severity_failure(format!("assertion failed: {msg}"));
            } else if severity == Some(MessageSeverity::Error) {
                // Error severity reports the assertion and lets the run
                // continue — the verdict is untouched.
                self.emit_severity_message(
                    format!("assertion failed at t={}: {}\n", fmt_time(self.time), msg),
                    self.cur_span,
                    MessageSeverity::Error,
                );
            } else {
                // Note/warning severity reports the message without
                // failing (LRM 10.2 severity levels) — `assert false
                // report "done" severity note` is a common
                // end-of-test marker.
                self.emit_severity_message(
                    format!("{}{}\n", if msg.is_empty() { "" } else { ": " }, msg),
                    self.cur_span,
                    severity.unwrap_or(MessageSeverity::Note),
                );
            }
        }
    }

    fn systask_report(&mut self, args: &[Expr], locals: Option<&Vec<Value>>) {
        let msg = args
            .first()
            .map(|a| string_of(&self.eval_expr(a, locals)))
            .unwrap_or_default();
        let severity = args.get(1).and_then(|a| {
            MessageSeverity::from_name(&string_of(&self.eval_expr(a, locals)).to_ascii_lowercase())
        });
        self.emit_severity_message(
            format!("{}{}\n", if msg.is_empty() { "" } else { ": " }, msg),
            self.cur_span,
            severity.unwrap_or(MessageSeverity::Note),
        );
        if severity == Some(MessageSeverity::Failure) {
            // Only severity failure is a failed test — the same vendor
            // verdict rule as assert: severity error reports and continues.
            self.fail(format!("report severity failure: {msg}"));
            self.abort_on_severity_failure(format!("report: {msg}"));
        }
    }

    fn systask_sva_assert(&mut self, args: &[Expr], locals: Option<&Vec<Value>>) {
        self.assertions_evaluated += 1;
        // SVA-lite assertion check: a false condition is always a
        // failed test (unlike VHDL's severity-gated `assert` above).
        let ok = args
            .first()
            .map(|e| truthy(&self.eval_expr(e, locals)))
            .unwrap_or(false);
        if !ok {
            let text = match args.first() {
                Some(e) => format!("{:?}", e),
                None => String::new(),
            };
            self.emit(SimEvent::Message {
                scope: self.cur_scope(),
                text: format!("assertion failed at t={}: {}\n", fmt_time(self.time), text),
                time_fs: self.time,
                span: self.cur_span,
                severity: Some(MessageSeverity::Error),
            });
            self.fail(format!(
                "sva assertion failed at t={}: {}",
                fmt_time(self.time),
                text
            ));
        }
    }

    fn systask_error_fatal(&mut self, name: &str, args: &[Expr], locals: Option<&Vec<Value>>) {
        // Verilog $error / $fatal. Only $fatal is a failed test — the same
        // vendor verdict rule as VHDL assert severity error: $error reports
        // and the run continues.
        let text = self.fmt_args(args, locals);
        self.emit(SimEvent::Message {
            scope: self.cur_scope(),
            text: format!("{}: {}\n", name, text),
            time_fs: self.time,
            span: self.cur_span,
            severity: Some(MessageSeverity::Error),
        });
        if name == "fatal" {
            self.fail(format!("$fatal at t={}: {}", fmt_time(self.time), text));
            self.abort_on_severity_failure(format!("$fatal: {text}"));
        }
    }

    fn systask_warning_info(&mut self, name: &str, args: &[Expr], locals: Option<&Vec<Value>>) {
        let text = self.fmt_args(args, locals);
        self.emit(SimEvent::Message {
            scope: self.cur_scope(),
            text: format!("{}: {}\n", name, text),
            time_fs: self.time,
            span: self.cur_span,
            severity: Some(if name == "warning" {
                MessageSeverity::Warning
            } else {
                MessageSeverity::Note
            }),
        });
    }

    /// VHDL std.env.finish([status]): stop the simulation; the optional
    /// STATUS argument is reported via `finish_status()` so the CLI can use
    /// it as the process exit code.
    fn systask_env_finish(&mut self, args: &[Expr], locals: Option<&Vec<Value>>) {
        self.finished = true;
        if let Some(a) = args.first() {
            // 32-bit two's complement (VHDL integer) → i32.
            let raw = self.eval_expr(a, locals).to_u64().unwrap_or(0) as u32;
            self.finish_status = Some(raw as i32);
        }
        self.note_stop(stop::StopReason::Finish(self.finish_status));
    }

    fn systask_readmem(&mut self, name: &str, args: &[Expr], locals: Option<&Vec<Value>>) {
        if args.len() >= 2 {
            if let (Expr::Lit(fname), Expr::Sig(mem)) = (&args[0], &args[1]) {
                let fname = string_of(fname);
                let range = self.mem_task_range(args, locals);
                self.read_mem_file(mem, &fname, name == "readmemb", range);
            }
        }
    }

    fn systask_writemem(&mut self, name: &str, args: &[Expr], locals: Option<&Vec<Value>>) {
        if args.len() >= 2 {
            if let (Expr::Lit(fname), Expr::Sig(mem)) = (&args[0], &args[1]) {
                let fname = string_of(fname);
                let range = self.mem_task_range(args, locals);
                self.write_mem_file(mem, &fname, name == "writememb", range);
            }
        }
    }

    /// $rand_solve("spec", "name", lvalue, ...): solve the spec with
    /// the kernel RNG, then assign each binding to its lvalue.
    fn systask_rand_solve(&mut self, args: &[Expr], locals: Option<&Vec<Value>>) {
        let spec = args
            .first()
            .map(|a| string_of(&self.eval_expr(a, locals)))
            .unwrap_or_default();
        match self.rand_solve(&spec, rand::DEFAULT_SOLVE_ATTEMPTS) {
            Ok(bindings) => self.systask_rand_solve_bindings(args, locals, &bindings),
            Err(msg) => {
                self.emit(SimEvent::Message {
                    scope: self.cur_scope(),
                    text: format!(
                        "warning: $rand_solve at t={}: {}\n",
                        fmt_time(self.time),
                        msg
                    ),
                    time_fs: self.time,
                    span: self.cur_span,
                    severity: Some(MessageSeverity::Warning),
                });
            }
        }
    }

    /// Assign each resolved binding to its lvalue; unresolvable names and a
    /// dangling (spec, name, lvalue) tail are warnings.
    fn systask_rand_solve_bindings(
        &mut self,
        args: &[Expr],
        locals: Option<&Vec<Value>>,
        bindings: &[(String, i64)],
    ) {
        let mut i = 1;
        while i + 1 < args.len() {
            let name = string_of(&self.eval_expr(&args[i], locals));
            match bindings.iter().find(|(n, _)| *n == name) {
                Some((_, v)) => {
                    self.assign_to(&args[i + 1], Value::from_u64(32, *v as u32 as u64), None);
                }
                None => self.emit(SimEvent::Message {
                    scope: self.cur_scope(),
                    text: format!(
                        "warning: $rand_solve: '{}' is not in the spec at t={}\n",
                        name,
                        fmt_time(self.time)
                    ),
                    time_fs: self.time,
                    span: self.cur_span,
                    severity: Some(MessageSeverity::Warning),
                }),
            }
            i += 2;
        }
        if (args.len().saturating_sub(1)) % 2 != 0 {
            self.emit(SimEvent::Message {
                scope: self.cur_scope(),
                text: format!(
                    "warning: $rand_solve: dangling argument at t={}\n",
                    fmt_time(self.time)
                ),
                time_fs: self.time,
                span: self.cur_span,
                severity: Some(MessageSeverity::Warning),
            });
        }
    }

    /// User procedure / SV task called as a statement, if registered: run
    /// with full side effects (syscalls, signal assignment) — not the pure
    /// function path.
    fn systask_user_procedure(
        &mut self,
        name: &str,
        args: &[Expr],
        shapes: &[ShapeBind],
        locals: Option<&mut Vec<Value>>,
    ) {
        if let Some(fi) = self.func_match(name, args, locals.as_deref()) {
            self.run_procedure(fi, args, shapes, locals);
        } else if name.eq_ignore_ascii_case("uniform") {
            // IEEE math_real `uniform(seed1, seed2, x)` with no design
            // procedure shadowing it: the builtin combined LCG, executed
            // directly on the frame slots (the embedded math_real spec
            // declares no procedure bodies).
            self.systask_uniform(args, locals);
        } else {
            // An unresolved call statement: a VHDL procedure call or a
            // Verilog system task the simulator does not implement. Name
            // the construct and the fix — "unsupported system task" sent
            // debuggers looking at the wrong language for VHDL procedures.
            self.emit(SimEvent::Message {
                scope: self.cur_scope(),
                text: format!(
                    "warning: unresolved procedure call or system task '{}' at t={} — \
                     the procedure/task is not registered; check the name or inline the body",
                    name,
                    fmt_time(self.time)
                ),
                time_fs: self.time,
                span: self.cur_span,
                severity: Some(MessageSeverity::Warning),
            });
        }
    }

    /// Execute the builtin `uniform(seed1, seed2, x)` in process context:
    /// steps the combined LCG (see `uniform_step`) and writes the new
    /// seeds and the returned real back. The targets live in the
    /// subprogram frame when called from a procedure, else as flat
    /// signals (process-level variables are hoisted signals) —
    /// `store_value` covers both. A malformed call is skipped silently —
    /// the design's own checks surface the missing value.
    fn systask_uniform(&mut self, args: &[Expr], mut locals: Option<&mut Vec<Value>>) {
        if args.len() != 3 {
            return;
        }
        let s1 = self
            .eval_expr(&args[0], locals.as_deref())
            .to_u64()
            .unwrap_or(1) as i64;
        let s2 = self
            .eval_expr(&args[1], locals.as_deref())
            .to_u64()
            .unwrap_or(1) as i64;
        let (s1, s2, x) = uniform_step(s1, s2);
        let w1 = self.eval_expr(&args[0], locals.as_deref()).width().max(1);
        let w2 = self.eval_expr(&args[1], locals.as_deref()).width().max(1);
        self.store_value(
            &args[0],
            Value::from_u64(w1, s1.max(0) as u64),
            locals.as_deref_mut(),
        );
        self.store_value(
            &args[1],
            Value::from_u64(w2, s2.max(0) as u64),
            locals.as_deref_mut(),
        );
        self.store_value(&args[2], Value::from_f64(x), locals);
    }

    /// Store into a statement target: a subprogram frame slot when the
    /// `Expr::Sig` id indexes the frame, otherwise the real signal.
    pub(super) fn store_value(&mut self, e: &Expr, v: Value, locals: Option<&mut Vec<Value>>) {
        let Expr::Sig(s) = e else {
            return;
        };
        let i = *s as usize;
        if let Some(l) = locals {
            if i < l.len() {
                // Frame slots hold unconstrained values (string/line/file
                // paths): grow to fit instead of truncating to the declared
                // slot width.
                let w = l[i].width().max(v.width()).max(1);
                l[i] = v.resize(w);
                return;
            }
        }
        if let Some(sig) = self.flat.signals.get(i) {
            self.vals[i] = v.resize(sig.width.max(1));
            // Direct signal write bypassing set_sig (textio/read targets) —
            // mark the worklist dirty so assigns reading it re-evaluate.
            self.dirty_sigs.push(i as SigId);
        }
    }

    /// Width of a statement target: frame slot or real signal.
    pub(super) fn width_of_target(&self, e: &Expr, locals: Option<&Vec<Value>>) -> Option<usize> {
        let Expr::Sig(s) = e else {
            return None;
        };
        let i = *s as usize;
        if i < locals.map_or(0, Vec::len) {
            Some(
                expect_invariant!(
                    locals,
                    "the branch condition implies locals is Some and i in bounds"
                )[i]
                    .width(),
            )
        } else {
            Some(self.flat.signals.get(i)?.width)
        }
    }

    pub(super) fn check_monitors(&mut self) {
        for i in 0..self.monitor.len() {
            let args = self.monitor[i].clone();
            let vals: Vec<Value> = args.iter().map(|a| self.eval_expr(a, None)).collect();
            if self.monitor_last[i].as_ref() != Some(&vals) {
                self.monitor_last[i] = Some(vals);
                let text = self.fmt_args(&args, None);
                self.emit(SimEvent::Message {
                    scope: None,
                    text: format!("{}\n", text),
                    time_fs: self.time,
                    span: self.cur_span,
                    severity: None,
                });
            }
        }
    }
}
