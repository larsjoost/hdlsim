//! The std.textio system tasks: `write`/`writeline`, `file_open`/`file_close`,
//! `readline`/`read`, and `deallocate` — the line buffer is a bit-vector
//! value (byte-packed), and targets may be subprogram frame slots.
//!
//! Child module of `sim` so it can read the kernel's private fields, the
//! same pattern as `sim/ckpt.rs`.

use super::value_util::{pack_str_value, string_of};
use super::Simulator;
use crate::events::{MessageSeverity, SimEvent};
use hdl_ir::value::{Value, V0, V1};
use hdl_ir::Expr;

/// Type of a sys_call `locals` argument: frame slots when the caller is a
/// subprogram, `None` at process level. The arms both read (`as_deref`)
/// and write (`as_deref_mut`) the slots.
type Locals<'l> = Option<&'l mut Vec<Value>>;

impl Simulator {
    /// std.textio: `write(l, v)` appends the formatted value to the
    /// line buffer (right-aligned: first char in the highest used
    /// byte). The buffer may be a subprogram frame slot (a
    /// procedure-local `variable l : line`) — those grow to fit,
    /// matching VHDL's unconstrained line/string semantics.
    pub(super) fn textio_write(&mut self, args: &[Expr], locals: &mut Locals<'_>) {
        if let (Some(target), Some(_)) = (args.first(), args.get(1)) {
            let text = self.write_value_text(args, locals.as_deref());
            let is_slot = matches!(target, Expr::Sig(s) if (*s as usize)
                < locals.as_deref().map_or(0, Vec::len));
            let (w, add) = if is_slot {
                // Dynamic line: always take the full text.
                (usize::MAX, text.len())
            } else {
                let w = self
                    .width_of_target(target, locals.as_deref())
                    .unwrap_or(1)
                    .max(1);
                (w, text.len().min(w / 8))
            };
            if add == 0 {
                return;
            }
            let shift = add * 8;
            let old_v = self.eval_expr(target, locals.as_deref());
            let old = old_v.bits();
            // Freshly declared lines hold X bits — treat those as
            // empty so the appended text is not prefixed with X bytes.
            let buf_w = if is_slot {
                old.len().max(shift).max(8)
            } else {
                w
            };
            let mut nb = vec![V0; buf_w];
            for i in 0..old.len() {
                if i + shift < buf_w && (old[i] == V0 || old[i] == V1) {
                    nb[i + shift] = old[i];
                }
            }
            for (bi, &b) in text.as_bytes()[..add].iter().enumerate() {
                for j in 0..8 {
                    nb[(add - 1 - bi) * 8 + j] = if (b >> j) & 1 == 1 { V1 } else { V0 };
                }
            }
            self.store_value(target, Value::from_bits(nb), locals.as_deref_mut());
        }
    }

    /// Format the VALUE argument of a `write` call per LRM 16.4.1:
    /// args = [line, value, justified, field, unit?] (bound by the lowerer).
    /// `justified` is a SIDE literal (LEFT=0, RIGHT=1); `field` pads the
    /// value to that width — right-justified by default, left when JUSTIFIED
    /// is LEFT; `unit` scales a TIME value ("5 ns" for `5 ns, unit => ns`).
    fn write_value_text(&self, args: &[Expr], locals: Option<&Vec<Value>>) -> String {
        let justified_left = args
            .get(2)
            .map(|e| self.eval_expr(e, locals).to_u64() == Some(0))
            .unwrap_or(false);
        let field = args
            .get(3)
            .map(|e| self.eval_expr(e, locals).to_u64().unwrap_or(0))
            .unwrap_or(0) as usize;
        let unit = args
            .get(4)
            .map(|e| self.eval_expr(e, locals).to_u64().unwrap_or(0))
            .unwrap_or(0);
        let v = self.eval_expr(&args[1], locals);
        let mut text = if v.width() == 64 && !v.real && unit > 0 {
            // TIME value written with `unit => ns`: print the value scaled
            // to that unit, not raw femtoseconds.
            let fs = v.to_u64().unwrap_or(0);
            let mut num = if fs % unit == 0 {
                (fs / unit).to_string()
            } else {
                format!("{}", fs as f64 / unit as f64)
            };
            while num.contains('.') && num.ends_with('0') {
                num.pop();
            }
            if num.ends_with('.') {
                num.pop();
            }
            format!("{} {}", num, time_unit_name(unit))
        } else {
            self.fmt_text_value(&v)
        };
        if field > text.len() {
            let pad = " ".repeat(field - text.len());
            if justified_left {
                text.push_str(&pad);
            } else {
                text = format!("{pad}{text}");
            }
        }
        text
    }

    /// `writeline(f, l)` — print the line (stdout) or append to the file.
    pub(super) fn textio_writeline(&mut self, args: &[Expr], locals: &mut Locals<'_>) {
        let mut path = args
            .first()
            .map(|a| string_of(&self.eval_expr(a, locals.as_deref())))
            .unwrap_or_else(|| "stdout".to_string());
        if let Some(p) = self.open_files.get(&path) {
            path = p.clone();
        }
        let text = match args.get(1) {
            Some(e) => string_of(&self.eval_expr(e, locals.as_deref())),
            None => String::new(),
        };
        if path == "stdout" || path.is_empty() {
            self.emit(SimEvent::Message {
                scope: None,
                text: format!("{}\n", text),
                time_fs: self.time,
                span: self.cur_span,
                severity: None,
            });
        } else {
            self.writeline_to_file(&path, &text);
        }
        // WRITELINE leaves the line null (std.textio: `L: inout
        // LINE` is consumed by the write). Without the reset the
        // next `write(l, …)` appends to the printed content and a
        // `l.all /= to_string(x)` guard sees the whole history.
        if let Some(e) = args.get(1) {
            self.store_value(e, Value::from_bits(Vec::new()), locals.as_deref_mut());
        }
    }

    /// Append the line to a textio file; an unwritable path is an error
    /// message at the current time.
    fn writeline_to_file(&mut self, path: &str, text: &str) {
        use std::io::Write;
        match std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            Ok(mut f) => {
                let _ = f.write_all(format!("{}\n", text).as_bytes());
            }
            Err(_) => self.emit(SimEvent::Message {
                scope: self.cur_scope(),
                text: format!(
                    "error: cannot write textio file '{}' at t={}\n",
                    path, self.time
                ),
                time_fs: self.time,
                span: self.cur_span,
                severity: Some(MessageSeverity::Error),
            }),
        }
    }

    /// `file_open([status,] f, path, mode)` — bind the path to the
    /// file's marker (path-less declarations lower to a unique
    /// `$file:…` constant) or to a literal-path declaration's path.
    /// `write_mode` (file_open_kind 1) truncates, matching VHDL open
    /// semantics; read/append keep existing content.
    pub(super) fn textio_file_open(&mut self, args: &[Expr], locals: &mut Locals<'_>) {
        let mut it = args.iter();
        let status = if args.len() >= 4 { it.next() } else { None };
        if let (Some(ftarget), Some(p)) = (it.next(), it.next()) {
            let fkey = string_of(&self.eval_expr(ftarget, locals.as_deref()));
            let path = string_of(&self.eval_expr(p, locals.as_deref()));
            let mode = match it.next() {
                Some(m) => self.eval_expr(m, locals.as_deref()).to_u64(),
                None => None,
            };
            if mode == Some(1) {
                let _ = std::fs::File::create(&path);
            }
            if !fkey.is_empty() {
                self.open_files.insert(fkey, path);
            }
            if let Some(st) = status {
                // file_open_status: open_ok = 0.
                self.store_value(st, Value::from_u64(32, 0), locals.as_deref_mut());
            }
        }
    }

    /// `file_close(f)` — drop the binding; writes are flushed per
    /// writeline, so there is no buffered handle to close.
    pub(super) fn textio_file_close(&mut self, args: &[Expr], locals: &mut Locals<'_>) {
        if let Some(ftarget) = args.first() {
            let fkey = string_of(&self.eval_expr(ftarget, locals.as_deref()));
            self.open_files.remove(&fkey);
        }
    }

    /// `readline(f, l)` — read the next line of the file into `l`.
    pub(super) fn textio_readline(&mut self, args: &[Expr], locals: &mut Locals<'_>) {
        let mut path = args
            .first()
            .map(|a| string_of(&self.eval_expr(a, locals.as_deref())))
            .unwrap_or_else(|| "stdin".to_string());
        if let Some(p) = self.open_files.get(&path) {
            path = p.clone();
        }
        let line = self.textio_read_line(&path);
        if let (Some(target), Some(text)) = (args.get(1), line) {
            let w = match target {
                Expr::Sig(sig) => {
                    let i = *sig as usize;
                    if i < locals.as_deref().map_or(0, Vec::len) {
                        locals.as_deref().map(|l| l[i].width()).unwrap_or(1)
                    } else {
                        self.flat.signals[i].width
                    }
                }
                _ => 1,
            }
            .max(1);
            self.store_value(
                target,
                pack_str_value(&text).resize(w),
                locals.as_deref_mut(),
            );
        }
    }

    /// `read(l, v)` — parse the first whitespace-delimited token of the
    /// line into `v` (decimal integer, or string for wide targets).
    /// Both targets may be subprogram frame slots.
    pub(super) fn textio_read(&mut self, args: &[Expr], locals: &mut Locals<'_>) {
        if let (Some(ltarget), Some(vtarget)) = (args.first(), args.get(1)) {
            if matches!(ltarget, Expr::Sig(_)) && matches!(vtarget, Expr::Sig(_)) {
                let content = string_of(&self.eval_expr(ltarget, locals.as_deref()));
                let vw_pre = self
                    .width_of_target(vtarget, locals.as_deref())
                    .unwrap_or(1)
                    .max(1);
                // String reads consume exactly the target's length in
                // characters as-is (no whitespace skipping, std.textio);
                // numeric reads take the first whitespace-delimited token.
                // A string target is byte-multiple and wider than 32 (integer).
                let is_str = vw_pre % 8 == 0 && vw_pre > 32;
                let (tok, rest) = if is_str {
                    let n = (vw_pre / 8).min(content.len());
                    (content[..n].to_string(), content[n..].to_string())
                } else {
                    match content.find(char::is_whitespace) {
                        Some(i) => (content[..i].to_string(), content[i..].to_string()),
                        None => (content.clone(), String::new()),
                    }
                };
                let lw = self
                    .width_of_target(ltarget, locals.as_deref())
                    .unwrap_or(1)
                    .max(1);
                self.store_value(
                    ltarget,
                    pack_str_value(&rest).resize(lw),
                    locals.as_deref_mut(),
                );
                let vw = self
                    .width_of_target(vtarget, locals.as_deref())
                    .unwrap_or(1)
                    .max(1);
                let v = match tok.parse::<u64>() {
                    Ok(n) => Value::from_u64(vw, n),
                    Err(_) => match tok.parse::<i64>() {
                        Ok(n) => Value::from_u64(vw, n as u64),
                        // Not a number: read it as a string into a
                        // byte-multiple target.
                        Err(_) if vw % 8 == 0 => pack_str_value(&tok).resize(vw),
                        Err(_) => Value::x(vw),
                    },
                };
                self.store_value(vtarget, v, locals.as_deref_mut());
            }
        }
    }

    /// `deallocate(l)` — TEXTIO line: set the accessed buffer empty
    /// (null access). Subsequent writes append from scratch.
    pub(super) fn textio_deallocate(&mut self, args: &[Expr], locals: &mut Locals<'_>) {
        if let Some(target) = args.first() {
            self.store_value(target, Value::from_bits(Vec::new()), locals.as_deref_mut());
        }
    }

    /// Read the next line of a textio file (`stdin` marker → process stdin),
    /// advancing the stored read position. None at end of file.
    pub(super) fn textio_read_line(&self, path: &str) -> Option<String> {
        if path == "stdin" {
            use std::io::BufRead;
            let mut lock = std::io::stdin().lock();
            let mut s = String::new();
            let n = lock.read_line(&mut s).ok()?;
            if n == 0 {
                return None;
            }
            return Some(s.trim_end_matches(['\n', '\r']).to_string());
        }
        let mut pos = self.textio_pos.borrow_mut();
        let n = pos.entry(path.to_string()).or_insert(0);
        let text = std::fs::read_to_string(path).ok()?;
        let line = text.lines().nth(*n).map(|l| l.to_string());
        if line.is_some() {
            *n += 1;
        }
        line
    }

    /// Format a value for textio `write(l, v)`: byte-multiple all-printable →
    /// the string itself; ≤32 bits → decimal; wider → hex.
    fn fmt_text_value(&self, v: &Value) -> String {
        let w = v.width();
        // std.textio write(real): a real-marked 64-bit value (the
        // scalar-real rule) spells its number, never the f64's hex bits
        // (`0x4059000000000000` for 100.0).
        if v.real && w == 64 {
            return match v.to_f64() {
                Some(f) => format!("{}", f),
                None => "x".to_string(),
            };
        }
        if w > 0 && w % 8 == 0 && w <= 8 * 1024 {
            let bytes: Vec<u8> = v
                .bits()
                .chunks(8)
                .rev()
                .map(|c| {
                    let mut b = 0u8;
                    for (j, &x) in c.iter().enumerate() {
                        if x == V1 {
                            b |= 1 << j;
                        }
                    }
                    b
                })
                .collect();
            // Oversized return slots zero-pad on the MSB side: strip the
            // leading NUL bytes so a padded string renders as its text
            // (`to_string(v)` landing in a 64-bit slot prints "1234", not
            // hex of 0x31323334). All-NUL stays non-text so integer 0
            // still prints "0".
            let payload = match bytes.iter().position(|&b| b != 0) {
                Some(i) => &bytes[i..],
                None => &bytes[bytes.len()..],
            };
            if !payload.is_empty() && payload.iter().all(|&b| b.is_ascii_graphic() || b == b' ') {
                return String::from_utf8_lossy(payload).into_owned();
            }
        }
        // VHDL integers are 32-bit two's complement: TEXTIO `write(l, -122)`
        // spells "-122", not the unsigned bit pattern.
        match v.to_u64() {
            Some(n) if w == 32 && n > i32::MAX as u64 => (n as u32 as i32).to_string(),
            Some(n) if w <= 32 => n.to_string(),
            Some(n) => format!("0x{:x}", n),
            None => "X".to_string(),
        }
    }
}

/// Name of a TIME unit given in femtoseconds (`unit => ns` arrives as
/// 1_000_000): the LRM 16.4.1 unit label for the scaled write.
fn time_unit_name(fs: u64) -> &'static str {
    match fs {
        1 => "fs",
        1_000 => "ps",
        1_000_000 => "ns",
        1_000_000_000 => "us",
        1_000_000_000_000 => "ms",
        1_000_000_000_000_000 => "s",
        _ => "fs",
    }
}
