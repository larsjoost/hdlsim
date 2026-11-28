//! FST (Fast Signal Trace) wave format — the native binary wave format of
//! GTKWave, readable by `hdlsim wave file.fst -o out.html` and every GTKWave
//! build. This module is the format core: byte primitives, checksums, zlib/gzip
//! containers (stored-block writers, full inflate reader) and [`read_fst`],
//! which parses an `.fst` file into a [`Flat`] + event list. The writer sink
//! lives in `sinks/fst.rs`.
//!
//! Format summary (verified against GTKWave's `fstapi.c`): a file is a
//! sequence of blocks, each `u8 tag + u64be length` where the length includes
//! the 8 length bytes but not the tag. Blocks: header (tag 0, length 329),
//! value-change data (tag 1), blackout (2), geometry (3), hierarchy (4, gzip),
//! skip (255). Multi-byte integers are big-endian, variable-length integers are
//! LEB128 varints, strings are NUL-terminated. Value changes are grouped in one
//! VC block per time section; within it, a bits array (initial values), one
//! record chain per variable, a position (chain) table and a time table.

use hdl_ir::elab::{Flat, FlatSig, Scope};
use hdl_ir::value::{Value, V0, V1, VDASH, VH, VL, VU, VW, VX, VZ};
use hdl_ir::SigKind;
use hdl_sim::events::SimEvent;
use std::collections::BTreeMap;

// ---- byte-level writers (shared with the sink) --------------------------------

/// Append an unsigned LEB128 varint.
pub(crate) fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

/// Append a big-endian u64.
pub(crate) fn put_u64be(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_be_bytes());
}

/// Append a NUL-terminated string.
pub(crate) fn put_cstr(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(s.as_bytes());
    out.push(0);
}

// ---- child modules --------------------------------------------------------------

// The DEFLATE engine (bit reader, Huffman tables, block decoders) and the
// zlib/gzip containers (stored-block writers + checksum-verifying readers)
// live in child modules; both are re-exported so the paths under `fst::`
// are unchanged.

mod compress;
mod inflate;
pub use compress::{adler32, crc32, gzip_decompress, gzip_store, zlib_decompress, zlib_store};
pub use inflate::inflate_raw;

// ---- FST reader -----------------------------------------------------------------

/// FST var types we care about (GTKWave `fstVarType`).
const VT_REG: u8 = 5;
const VT_REAL: u8 = 3;
const VT_PORT: u8 = 18;

/// FST value-change codes for non-0/1 single-bit values, indexed by `(rcv >> 1) & 7`.
const RCV_STR: &[u8; 8] = b"xzhuwl-?";

fn char_to_bit(c: u8) -> u8 {
    match c {
        b'0' => V0,
        b'1' => V1,
        b'z' | b'Z' => VZ,
        b'h' | b'H' => VH,
        b'u' | b'U' => VU,
        b'w' | b'W' => VW,
        b'l' | b'L' => VL,
        b'-' => VDASH,
        _ => VX,
    }
}

/// MSB-first FST value string (one char per bit) back to a `Value` (LSB-first bits).
fn value_from_chars(chars: &[u8]) -> Value {
    Value {
        bits: chars.iter().rev().map(|&c| char_to_bit(c)).collect(),
        real: false,
    }
}

struct Cur<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Cur<'a> {
    fn new(b: &'a [u8]) -> Self {
        Cur { b, p: 0 }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.p.checked_add(n).ok_or("fst: overflow")?;
        let s = self.b.get(self.p..end).ok_or("fst: truncated")?;
        self.p = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn u64be(&mut self) -> Result<u64, String> {
        Ok(u64::from_be_bytes(
            self.take(8)?.try_into().map_err(|_| "fst: bad u64")?,
        ))
    }
    fn varint(&mut self) -> Result<u64, String> {
        let mut v = 0u64;
        let mut shift = 0u32;
        loop {
            let b = self.u8()?;
            v |= ((b & 0x7f) as u64) << shift;
            if b & 0x80 == 0 {
                return Ok(v);
            }
            shift += 7;
            if shift > 63 {
                return Err("fst: varint overflow".to_string());
            }
        }
    }
    fn cstr(&mut self) -> Result<String, String> {
        let start = self.p;
        while self.p < self.b.len() && self.b[self.p] != 0 {
            self.p += 1;
        }
        if self.p >= self.b.len() {
            return Err("fst: unterminated string".to_string());
        }
        let s = String::from_utf8_lossy(&self.b[start..self.p]).into_owned();
        self.p += 1;
        Ok(s)
    }
}

struct HierVar {
    full_name: String,
    scope: u32,
    vartype: u8,
    dir: u8,
    len: u64,
    handle: u32, // 1-based; 0 = alias entry
}

/// Parse the (gunzipped) hierarchy section into scopes + vars.
fn parse_hier(data: &[u8]) -> Result<(Vec<Scope>, Vec<HierVar>), String> {
    let mut c = Cur::new(data);
    let mut scopes: Vec<Scope> = Vec::new();
    let mut vars: Vec<HierVar> = Vec::new();
    let mut stack: Vec<u32> = Vec::new();
    let mut next_handle = 0u32;
    let scope_name = |scopes: &Vec<Scope>, id: u32| -> String {
        // dotted path of scope id
        let mut parts: Vec<&str> = Vec::new();
        let mut cur = Some(id);
        while let Some(i) = cur {
            let s = &scopes[i as usize];
            if !s.name.is_empty() {
                parts.push(s.name.as_str());
            }
            cur = s.parent;
        }
        parts.reverse();
        parts.join(".")
    };
    while c.p < data.len() {
        let tag = c.u8()?;
        match tag {
            254 => {
                // FST_ST_VCD_SCOPE: scopetype u8, name cstr, component cstr
                let _styp = c.u8()?;
                let name = c.cstr()?;
                let _comp = c.cstr()?;
                let parent = stack.last().copied();
                let id = scopes.len() as u32;
                scopes.push(Scope { name, parent });
                stack.push(id);
            }
            255 => {
                // upscope
                stack.pop();
            }
            252 => {
                // attr begin: typ u8, subtype u8, name cstr, arg varint
                let _ = c.u8()?;
                let _ = c.u8()?;
                let _ = c.cstr()?;
                let _ = c.varint()?;
            }
            253 => {} // attr end
            t if t < 100 => {
                // var entry: vartype u8, dir u8, name cstr, len varint, alias varint
                let dir = c.u8()?;
                let name = c.cstr()?;
                let len = c.varint()?;
                let alias = c.varint()? as u32;
                let scope = stack.last().copied().unwrap_or(0);
                let path = scope_name(&scopes, scope);
                let full_name = if path.is_empty() {
                    name
                } else {
                    format!("{}.{}", path, name)
                };
                let handle = if alias == 0 {
                    next_handle += 1;
                    next_handle
                } else {
                    alias // aliases an earlier handle; not a new signal
                };
                vars.push(HierVar {
                    full_name,
                    scope,
                    vartype: t,
                    dir,
                    len,
                    handle,
                });
            }
            _ => return Err(format!("fst: unknown hier tag {}", tag)),
        }
    }
    Ok((scopes, vars))
}

/// One decoded value-change record: time-table index delta + value.
struct Rec {
    tdelta: u64,
    val: Value,
}

/// Decode one variable's record chain. `real` selects the FST_VT_VCD_REAL
/// encoding: varint(tdelta<<1 | 1) + 8 raw f64 bytes (endianness `double_le`).
fn decode_records(
    data: &[u8],
    width: usize,
    real: bool,
    double_le: bool,
) -> Result<Vec<Rec>, String> {
    let mut c = Cur::new(data);
    let mut recs = Vec::new();
    while c.p < data.len() {
        let vli = c.varint()?;
        if real {
            if vli & 1 == 0 {
                return Err("fst: packed-binary real record unsupported".to_string());
            }
            let tdelta = vli >> 1;
            let b = c.take(8)?;
            let f = if double_le {
                f64::from_le_bytes(b.try_into().map_err(|_| "fst: bad real")?)
            } else {
                f64::from_be_bytes(b.try_into().map_err(|_| "fst: bad real")?)
            };
            recs.push(Rec {
                tdelta,
                val: Value::from_f64(f),
            });
            continue;
        }
        let tdelta = if width == 1 {
            if vli & 1 == 0 {
                vli >> 2
            } else {
                vli >> 4
            }
        } else {
            vli >> 1
        };
        let chars = if width == 1 {
            let ch = if vli & 1 == 0 {
                (((vli >> 1) & 1) as u8) | b'0'
            } else {
                RCV_STR[((vli >> 1) & 7) as usize]
            };
            vec![ch]
        } else if vli & 1 == 0 {
            // binary-packed: byte j holds chars 8j..8j+7, first char = bit 7
            let nbytes = width.div_ceil(8);
            let bytes = c.take(nbytes)?;
            (0..width)
                .map(|j| ((bytes[j / 8] >> (7 - (j % 8))) & 1) | b'0')
                .collect()
        } else {
            c.take(width)?.to_vec()
        };
        recs.push(Rec {
            tdelta,
            val: value_from_chars(&chars),
        });
    }
    Ok(recs)
}

/// Read an `.fst` file into a [`Flat`] (scopes + signals with initial values)
/// plus the event stream, ready to replay into any `WaveSink`.
pub fn read_fst(bytes: &[u8]) -> Result<(Flat, Vec<SimEvent>), String> {
    let mut c = Cur::new(bytes);
    if c.u8()? != 0 {
        return Err("not an FST file (first block is not a header)".to_string());
    }
    let hdr_len = c.u64be()?;
    if hdr_len != 329 {
        return Err(format!("unsupported FST header length {}", hdr_len));
    }
    let _start_time = c.u64be()?;
    let end_time = c.u64be()?;
    // Endian test: the 8 bytes of the f64 constant e = 2.718... in native
    // order; we read doubles little-endian iff the file wrote them so.
    let endian = c.take(8)?;
    let double_le = endian == std::f64::consts::E.to_le_bytes();
    let double_be = endian == std::f64::consts::E.to_be_bytes();
    if !double_le && !double_be {
        return Err("fst: bad endian test word".to_string());
    }
    let _mem = c.u64be()?;
    let _num_scopes = c.u64be()?;
    let _num_hier_vars = c.u64be()?;
    let maxhandle = c.u64be()?;
    let _num_vc = c.u64be()?;
    let timescale = c.u8()? as i8;
    let _version = c.take(128)?;
    let _date = c.take(119)?;
    let _filetype = c.u8()?;
    let _timezero = c.u64be()?;

    // Walk the remaining blocks; collect hier, geom and VC payload slices.
    let mut hier_raw: Option<Vec<u8>> = None;
    let mut geom_widths: Option<Vec<usize>> = None;
    let mut geom_reals: Option<Vec<bool>> = None;
    let mut vc_blocks: Vec<(usize, usize)> = Vec::new(); // (payload start, seclen)
    while c.p < bytes.len() {
        let tag = c.u8()?;
        let seclen = c.u64be()? as usize;
        if seclen < 8 {
            return Err("fst: block length < 8".to_string());
        }
        let payload_start = c.p;
        let payload = c.take(seclen - 8)?;
        match tag {
            3 => {
                // geometry: u64 uclen, u64 count, data (zlib if clen != uclen)
                let mut g = Cur::new(payload);
                let uclen = g.u64be()? as usize;
                let count = g.u64be()? as usize;
                let data = g.take(payload.len() - 16)?;
                let raw = if data.len() != uclen {
                    zlib_decompress(data)?
                } else {
                    data.to_vec()
                };
                let mut gc = Cur::new(&raw);
                let mut widths = Vec::with_capacity(count);
                let mut reals = Vec::with_capacity(count);
                for _ in 0..count {
                    let v = gc.varint()?;
                    reals.push(v == 0); // geom encodes reals as zero width
                    widths.push(if v == 0 {
                        8 // real: 8 raw f64 bytes
                    } else if v == 0xFFFF_FFFF {
                        0
                    } else {
                        v as usize
                    });
                }
                geom_widths = Some(widths);
                geom_reals = Some(reals);
            }
            4 => {
                // hierarchy: u64 uclen, gzip data
                let mut h = Cur::new(payload);
                let _uclen = h.u64be()?;
                let gz = h.take(payload.len() - 8)?;
                hier_raw = Some(gzip_decompress(gz)?);
            }
            1 | 5 | 8 => {
                vc_blocks.push((payload_start, seclen));
            }
            _ => {} // blackout, skip, unknown: ignored
        }
    }

    let (mut scopes, hier_vars) = parse_hier(&hier_raw.unwrap_or_default())?;
    if scopes.is_empty() {
        scopes.push(Scope {
            name: String::new(),
            parent: None,
        });
    }

    // Distinct vars in handle order (handle = 1-based index into signals).
    let nhandles = maxhandle as usize;
    let mut by_handle: Vec<Option<&HierVar>> = vec![None; nhandles.max(1)];
    for v in &hier_vars {
        if v.handle >= 1
            && (v.handle as usize) <= by_handle.len()
            && by_handle[v.handle as usize - 1].is_none()
        {
            by_handle[v.handle as usize - 1] = Some(v);
        }
    }
    let width_of = |h: usize| -> usize {
        geom_widths
            .as_ref()
            .and_then(|w| w.get(h))
            .copied()
            .filter(|&w| w > 0)
            .or_else(|| {
                by_handle
                    .get(h)
                    .and_then(|v| v.map(|v| v.len as usize))
                    .filter(|&l| l > 0)
            })
            .unwrap_or(1)
            .max(1)
    };
    // A handle is real if geom says zero-width or the hier var is VT_REAL.
    let real_of = |h: usize| -> bool {
        geom_reals
            .as_ref()
            .and_then(|r| r.get(h))
            .copied()
            .unwrap_or(false)
            || by_handle
                .get(h)
                .and_then(|v| v.map(|v| v.vartype == VT_REAL))
                .unwrap_or(false)
    };

    // Events + per-handle changes from the VC blocks.
    let mut changes: Vec<Vec<(u64, Value)>> = vec![Vec::new(); nhandles.max(1)]; // (time, new)
    let mut inits: Vec<Option<Value>> = vec![None; nhandles.max(1)];
    let mut times: Vec<u64> = Vec::new();

    for &(pstart, seclen) in &vc_blocks {
        let mut v = Cur {
            b: bytes,
            p: pstart,
        };
        let payload_end = pstart + seclen - 8;
        let _beg_tim = v.u64be()?;
        let _end_tim = v.u64be()?;
        let _memreq = v.u64be()?;
        let uclen = v.varint()? as usize;
        let clen = v.varint()? as usize;
        let frame_count = v.varint()? as usize;
        let bits_raw = v.take(clen)?;
        let bits = if uclen != clen {
            zlib_decompress(bits_raw)?
        } else {
            bits_raw.to_vec()
        };
        // Time table lives at the very end of the block.
        let tsec = payload_end
            .checked_sub(24)
            .ok_or("fst: VC block too small")?;
        let mut t = Cur { b: bytes, p: tsec };
        let t_uclen = t.u64be()? as usize;
        let t_clen = t.u64be()? as usize;
        let t_count = t.u64be()? as usize;
        let tdata_start = tsec
            .checked_sub(t_clen)
            .ok_or("fst: bad time table offset")?;
        let tdata = bytes
            .get(tdata_start..tsec)
            .ok_or("fst: truncated time table")?;
        let traw = if t_uclen != t_clen {
            zlib_decompress(tdata)?
        } else {
            tdata.to_vec()
        };
        let mut tc = Cur::new(&traw);
        let mut blk_times = Vec::with_capacity(t_count);
        let mut acc = 0u64;
        for _ in 0..t_count {
            acc += tc.varint()?;
            blk_times.push(acc);
        }
        times.extend_from_slice(&blk_times);

        // Position (chain) table sits just before the pos_len u64.
        let indx_pntr = tdata_start
            .checked_sub(8)
            .ok_or("fst: bad chain table offset")?;
        let mut ic = Cur {
            b: bytes,
            p: indx_pntr,
        };
        let chain_len = ic.u64be()? as usize;
        let chain_start = indx_pntr
            .checked_sub(chain_len)
            .ok_or("fst: bad chain table length")?;
        let chain_data = bytes
            .get(chain_start..indx_pntr)
            .ok_or("fst: truncated chain table")?;
        let mut cc = Cur::new(chain_data);
        let vc_maxhandle = v.varint()? as usize;
        let packtype = v.u8()?;
        let vc_start = v.p - 1; // absolute offset of the packtype byte
        if packtype != b'Z' && packtype != b' ' {
            return Err(format!("fst: unsupported packtype '{}'", packtype as char));
        }
        // Decode the chain table into per-handle (position, length).
        let mut chain: Vec<u64> = Vec::with_capacity(vc_maxhandle + 1);
        let mut pval = 0u64;
        let mut prev_pos_idx = 0usize;
        let mut lengths: Vec<u64> = Vec::new();
        while cc.p < chain_data.len() {
            let val = cc.varint()?;
            if val == 0 {
                // alias escape (dynamic alias sections); not produced by our writer
                let _alias = cc.varint()?;
                chain.push(0);
                lengths.push(0);
            } else if val & 1 == 1 {
                pval += val >> 1;
                if !chain.is_empty() && prev_pos_idx < chain.len() {
                    lengths[prev_pos_idx] = pval - chain[prev_pos_idx];
                }
                chain.push(pval);
                prev_pos_idx = chain.len() - 1;
                lengths.push(0);
            } else {
                let zeros = (val >> 1) as usize;
                for _ in 0..zeros {
                    chain.push(0);
                    lengths.push(0);
                }
            }
        }
        // Sentinel: the records region ends where the position table begins;
        // chain positions are relative to the packtype byte (vc_start).
        let records_end = chain_start as u64 - vc_start as u64;
        if !chain.is_empty() && prev_pos_idx < chain.len() {
            lengths[prev_pos_idx] = records_end - chain[prev_pos_idx];
        }

        // Initial values from the bits array, split per handle (real = 8 raw
        // f64 bytes).
        let mut bc = Cur::new(&bits);
        for h in 0..frame_count {
            let slot = inits.get_mut(h);
            if real_of(h) {
                if let (Ok(b), Some(slot)) = (bc.take(8), slot) {
                    let f = if double_le {
                        f64::from_le_bytes(b.try_into().map_err(|_| "fst: bad real")?)
                    } else {
                        f64::from_be_bytes(b.try_into().map_err(|_| "fst: bad real")?)
                    };
                    *slot = Some(Value::from_f64(f));
                }
            } else {
                let w = width_of(h);
                if let (Ok(chars), Some(slot)) = (bc.take(w), slot) {
                    *slot = Some(value_from_chars(chars));
                }
            }
        }

        // Decode each handle's record chain.
        for (h, (&pos, &len)) in chain.iter().zip(lengths.iter()).enumerate() {
            if pos == 0 || h >= changes.len() {
                continue;
            }
            let rstart = vc_start + pos as usize;
            let rdata = bytes
                .get(rstart..rstart + len as usize)
                .ok_or("fst: truncated value changes")?;
            let mut rc = Cur::new(rdata);
            let wrlen = rc.varint()?;
            let body = &rdata[rc.p..];
            let recs_raw = if wrlen == 0 {
                body.to_vec()
            } else {
                if packtype != b'Z' {
                    return Err("fst: compressed records require packtype Z".to_string());
                }
                zlib_decompress(body)?
            };
            let w = width_of(h);
            let recs = decode_records(&recs_raw, w, real_of(h), double_le)?;
            let mut ti = 0u64;
            for rec in recs {
                ti += rec.tdelta;
                let time = blk_times
                    .get(ti as usize)
                    .ok_or("fst: record time index out of range")?;
                changes[h].push((*time, rec.val));
            }
        }
    }

    // Convert times to femtoseconds according to the file's timescale.
    let to_fs = |t: u64| -> u64 {
        let e = timescale as i32 + 15;
        if e >= 0 {
            t * 10u64.pow(e as u32)
        } else {
            t / 10u64.pow((-e) as u32)
        }
    };

    // Build the Flat: one signal per handle, in handle order.
    let mut signals = Vec::with_capacity(nhandles.max(1));
    for h in 0..nhandles.max(1) {
        let v = by_handle.get(h).copied().flatten();
        let w = width_of(h);
        let (name, scope, kind) = match v {
            Some(v) => {
                let kind = match (v.vartype, v.dir) {
                    (VT_REAL, _) => SigKind::Real,
                    (VT_REG, _) => SigKind::Reg,
                    (VT_PORT, 1) => SigKind::Input,
                    (VT_PORT, 2) => SigKind::Output,
                    (VT_PORT, 3) => SigKind::Inout,
                    _ => SigKind::Wire,
                };
                (v.full_name.clone(), v.scope, kind)
            }
            None => (format!("sig{}", h + 1), 0, SigKind::Wire),
        };
        signals.push(FlatSig {
            name,
            width: w,
            kind,
            init: inits.get(h).cloned().flatten(),
            mem: None,
            scope,
            signed: false,
            real_ranges: Vec::new(),
        });
    }

    // Build the event stream: time advances + changes, ordered by time.
    let mut events = Vec::new();
    let mut per_time: BTreeMap<u64, Vec<(u32, Value)>> = BTreeMap::new();
    let mut running: Vec<Value> = signals
        .iter()
        .map(|s| s.init.clone().unwrap_or_else(|| Value::x(s.width)))
        .collect();
    for (h, chs) in changes.iter().enumerate() {
        for (t, new) in chs {
            per_time
                .entry(*t)
                .or_default()
                .push((h as u32, new.clone()));
        }
    }
    for &t in &times {
        events.push(SimEvent::TimeAdvance { time_fs: to_fs(t) });
        if let Some(chs) = per_time.get(&t) {
            for (sig, new) in chs {
                let old = running[*sig as usize].clone();
                events.push(SimEvent::SignalChange {
                    sig: *sig,
                    old,
                    new: new.clone(),
                    time_fs: to_fs(t),
                });
                running[*sig as usize] = new.clone();
            }
        }
    }
    let _ = end_time;

    let flat = Flat {
        signals,
        procs: Vec::new(),
        assigns: Vec::new(),
        functions: Vec::new(),
        scopes,
        top_scope: 0,
    };
    Ok((flat, events))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varint_roundtrip() {
        for v in [0u64, 1, 127, 128, 300, 16384, u32::MAX as u64, u64::MAX] {
            let mut out = Vec::new();
            put_varint(&mut out, v);
            let mut c = Cur::new(&out);
            assert_eq!(c.varint().unwrap(), v);
            assert_eq!(c.p, out.len());
        }
    }

    #[test]
    fn read_fst_rejects_garbage() {
        assert!(read_fst(b"").is_err());
        assert!(read_fst(b"NOPE nope nope").is_err());
        assert!(read_fst(&[0u8; 40]).is_err());
    }
}
