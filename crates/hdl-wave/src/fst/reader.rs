//! FST reader — parses an `.fst` file into a [`Flat`] (scopes + signals with
//! initial values) plus the event stream, ready to replay into any `WaveSink`.
//!
//! Child module of the FST format core ([`super`]); re-exported from there.
//! Block layout (see the parent's format summary): after the header, this
//! walks the remaining blocks collecting the gzip'd hierarchy, the geometry
//! table and the value-change blocks, then decodes each VC block (value-change
//! decoding lives in the child module [`vcblock`]).

use super::compress::{gzip_decompress, zlib_decompress};
use hdl_ir::elab::{Flat, FlatSig, Scope};
use hdl_ir::value::Value;
use hdl_ir::SigKind;
use hdl_sim::events::SimEvent;
use std::collections::BTreeMap;
use std::collections::HashMap;

mod vcblock;
use vcblock::read_vc_block;

/// FST var types we care about (GTKWave `fstVarType`).
const VT_REG: u8 = 5;
const VT_REAL: u8 = 3;
const VT_PORT: u8 = 18;

/// Cursor over the FST byte image: bounds-checked primitive reads.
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

/// Dotted path of scope `id` (empty for the anonymous root).
fn scope_path(scopes: &[Scope], id: u32) -> String {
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
}

/// One var entry: vartype u8 (the tag), dir u8, name cstr, len varint,
/// alias varint. `alias != 0` aliases an earlier handle, not a new signal.
fn read_var_entry(
    c: &mut Cur,
    tag: u8,
    scopes: &[Scope],
    scope: u32,
    next_handle: &mut u32,
) -> Result<HierVar, String> {
    let dir = c.u8()?;
    let name = c.cstr()?;
    let len = c.varint()?;
    let alias = c.varint()? as u32;
    let path = scope_path(scopes, scope);
    let full_name = if path.is_empty() {
        name
    } else {
        format!("{}.{}", path, name)
    };
    let handle = if alias == 0 {
        *next_handle += 1;
        *next_handle
    } else {
        alias
    };
    Ok(HierVar {
        full_name,
        scope,
        vartype: tag,
        dir,
        len,
        handle,
    })
}

/// Parse the (gunzipped) hierarchy section into scopes + vars.
fn parse_hier(data: &[u8]) -> Result<(Vec<Scope>, Vec<HierVar>), String> {
    let mut c = Cur::new(data);
    let mut scopes: Vec<Scope> = Vec::new();
    let mut vars: Vec<HierVar> = Vec::new();
    let mut stack: Vec<u32> = Vec::new();
    let mut next_handle = 0u32;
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
                let scope = stack.last().copied().unwrap_or(0);
                vars.push(read_var_entry(&mut c, t, &scopes, scope, &mut next_handle)?);
            }
            _ => return Err(format!("fst: unknown hier tag {}", tag)),
        }
    }
    Ok((scopes, vars))
}

/// Width/real lookups per handle, combining the geometry block and the
/// hierarchy entries (geom wins; a missing/zero entry falls back to the
/// hierarchy length, else 1).
struct Tables<'a> {
    geom_widths: &'a [usize],
    geom_reals: &'a [bool],
    by_handle: &'a [Option<&'a HierVar>],
}

impl Tables<'_> {
    /// Bit width for handle `h` (reals report 8: the raw f64 byte count).
    fn width(&self, h: usize) -> usize {
        self.geom_widths
            .get(h)
            .copied()
            .filter(|&w| w > 0)
            .or_else(|| {
                self.by_handle
                    .get(h)
                    .and_then(|v| v.map(|v| v.len as usize))
                    .filter(|&l| l > 0)
            })
            .unwrap_or(1)
            .max(1)
    }

    /// A handle is real if geom says zero-width or the hier var is VT_REAL.
    fn is_real(&self, h: usize) -> bool {
        self.geom_reals.get(h).copied().unwrap_or(false)
            || self
                .by_handle
                .get(h)
                .and_then(|v| v.map(|v| v.vartype == VT_REAL))
                .unwrap_or(false)
    }
}

/// Accumulated per-file read state across VC blocks.
struct Accum {
    /// (time, new value) per handle, in block order.
    changes: Vec<Vec<(u64, Value)>>,
    /// Initial value per handle (later blocks overwrite earlier ones).
    inits: Vec<Option<Value>>,
    /// All blocks' times, concatenated.
    times: Vec<u64>,
}

/// Parsed FST file header (the fixed 329-byte block).
struct Header {
    /// Doubles (real values) are little-endian iff the file wrote the endian
    /// test word that way.
    double_le: bool,
    /// 1-based handle count (== number of signals).
    maxhandle: u64,
    /// Time unit exponent (femtoseconds = t * 10^(timescale+15)).
    timescale: i8,
}

fn read_header(c: &mut Cur) -> Result<Header, String> {
    if c.u8()? != 0 {
        return Err("not an FST file (first block is not a header)".to_string());
    }
    let hdr_len = c.u64be()?;
    if hdr_len != 329 {
        return Err(format!("unsupported FST header length {}", hdr_len));
    }
    let _start_time = c.u64be()?;
    let _end_time = c.u64be()?;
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
    Ok(Header {
        double_le,
        maxhandle,
        timescale,
    })
}

/// Geometry payload: per-signal widths in handle order; reals are encoded
/// as a zero-width varint.
fn read_geometry(payload: &[u8]) -> Result<(Vec<usize>, Vec<bool>), String> {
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
    Ok((widths, reals))
}

/// Slices of the interesting non-header blocks: the (gunzipped) hierarchy,
/// the geometry table and the value-change block extents.
struct Blocks {
    hier_raw: Vec<u8>,
    geom_widths: Vec<usize>,
    geom_reals: Vec<bool>,
    /// (payload start, seclen) per VC block (tags 1/5/8).
    vc_blocks: Vec<(usize, usize)>,
}

fn collect_blocks(bytes: &[u8], c: &mut Cur) -> Result<Blocks, String> {
    let mut hier_raw: Option<Vec<u8>> = None;
    let mut geom_widths: Option<Vec<usize>> = None;
    let mut geom_reals: Option<Vec<bool>> = None;
    let mut vc_blocks: Vec<(usize, usize)> = Vec::new();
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
                let (widths, reals) = read_geometry(payload)?;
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
    Ok(Blocks {
        hier_raw: hier_raw.unwrap_or_default(),
        geom_widths: geom_widths.unwrap_or_default(),
        geom_reals: geom_reals.unwrap_or_default(),
        vc_blocks,
    })
}

/// Distinct vars in handle order (handle = 1-based index into signals).
fn handle_index(vars: &[HierVar], nhandles: usize) -> Vec<Option<&HierVar>> {
    let mut by_handle: Vec<Option<&HierVar>> = vec![None; nhandles.max(1)];
    for v in vars {
        if v.handle >= 1
            && (v.handle as usize) <= by_handle.len()
            && by_handle[v.handle as usize - 1].is_none()
        {
            by_handle[v.handle as usize - 1] = Some(v);
        }
    }
    by_handle
}

/// Map an FST (var type, direction) pair to a signal kind.
fn kind_of(vartype: u8, dir: u8) -> SigKind {
    match (vartype, dir) {
        (VT_REAL, _) => SigKind::Real,
        (VT_REG, _) => SigKind::Reg,
        (VT_PORT, 1) => SigKind::Input,
        (VT_PORT, 2) => SigKind::Output,
        (VT_PORT, 3) => SigKind::Inout,
        _ => SigKind::Wire,
    }
}

/// Build the Flat signals: one signal per handle, in handle order; unknown
/// handles get placeholder names (sigN) at the root scope.
fn build_signals(
    nhandles: usize,
    by_handle: &[Option<&HierVar>],
    tables: &Tables,
    inits: &[Option<Value>],
) -> Vec<FlatSig> {
    let mut signals = Vec::with_capacity(nhandles);
    for h in 0..nhandles {
        let (name, scope, kind) = match by_handle.get(h).copied().flatten() {
            Some(v) => (v.full_name.clone(), v.scope, kind_of(v.vartype, v.dir)),
            None => (format!("sig{}", h + 1), 0, SigKind::Wire),
        };
        signals.push(FlatSig {
            name,
            width: tables.width(h),
            kind,
            init: inits.get(h).cloned().flatten(),
            mem: None,
            scope,
            signed: false,
            origin: hdl_ir::ir::SignalOrigin::Normal,
            real_ranges: Vec::new(),
            dims: Vec::new(),
            res_fn: None,
            // Wave files don't carry the source language; display-only
            // reconstruction never assigns, so the default is fine.
            is_vhdl: false,
        });
    }
    signals
}

/// Convert a time-table time to femtoseconds according to the file's timescale.
fn to_fs(timescale: i8, t: u64) -> u64 {
    let e = timescale as i32 + 15;
    if e >= 0 {
        t * 10u64.pow(e as u32)
    } else {
        t / 10u64.pow((-e) as u32)
    }
}

/// Build the event stream: one time advance per time-table entry followed by
/// that time's changes, with running values tracked through time.
fn build_events(
    times: &[u64],
    changes: &[Vec<(u64, Value)>],
    signals: &[FlatSig],
    timescale: i8,
) -> Vec<SimEvent> {
    let mut events = Vec::new();
    let mut per_time: BTreeMap<u64, Vec<(u32, Value)>> = BTreeMap::new();
    for (h, chs) in changes.iter().enumerate() {
        for (t, new) in chs {
            per_time
                .entry(*t)
                .or_default()
                .push((h as u32, new.clone()));
        }
    }
    let mut running: Vec<Value> = signals
        .iter()
        .map(|s| s.init.clone().unwrap_or_else(|| Value::x(s.width)))
        .collect();
    for &t in times {
        events.push(SimEvent::TimeAdvance {
            time_fs: to_fs(timescale, t),
        });
        if let Some(chs) = per_time.get(&t) {
            for (sig, new) in chs {
                let old = running[*sig as usize].clone();
                events.push(SimEvent::SignalChange {
                    sig: *sig,
                    old,
                    new: new.clone(),
                    time_fs: to_fs(timescale, t),
                });
                running[*sig as usize] = new.clone();
            }
        }
    }
    events
}

/// Read an `.fst` file into a [`Flat`] (scopes + signals with initial values)
/// plus the event stream, ready to replay into any `WaveSink`.
pub fn read_fst(bytes: &[u8]) -> Result<(Flat, Vec<SimEvent>), String> {
    let mut c = Cur::new(bytes);
    let hdr = read_header(&mut c)?;
    let blocks = collect_blocks(bytes, &mut c)?;

    let (mut scopes, hier_vars) = parse_hier(&blocks.hier_raw)?;
    if scopes.is_empty() {
        scopes.push(Scope {
            name: String::new(),
            parent: None,
        });
    }

    let nhandles = hdr.maxhandle as usize;
    let by_handle = handle_index(&hier_vars, nhandles);
    let tables = Tables {
        geom_widths: &blocks.geom_widths,
        geom_reals: &blocks.geom_reals,
        by_handle: &by_handle,
    };

    let mut acc = Accum {
        changes: vec![Vec::new(); nhandles.max(1)],
        inits: vec![None; nhandles.max(1)],
        times: Vec::new(),
    };
    for &(pstart, seclen) in &blocks.vc_blocks {
        read_vc_block(bytes, pstart, seclen, hdr.double_le, &tables, &mut acc)?;
    }

    let signals = build_signals(nhandles.max(1), &by_handle, &tables, &acc.inits);
    let events = build_events(&acc.times, &acc.changes, &signals, hdr.timescale);

    let flat = Flat {
        signals,
        procs: Vec::new(),
        assigns: Vec::new(),
        functions: Vec::new(),
        scopes,
        top_scope: 0,
        time_precision_fs: 1_000_000,
        elem_dims: HashMap::new(),
        index_enums: HashMap::new(),
        proc_dyn_locals: Vec::new(),
    };
    Ok((flat, events))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fst::put_varint;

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
