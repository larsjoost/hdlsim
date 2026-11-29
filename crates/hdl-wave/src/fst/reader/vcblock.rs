//! FST value-change block decoding: the time table, the position (chain)
//! table, the bits array of initial values and the per-handle record chains.
//!
//! Child module of the FST reader ([`super`]); [`read_vc_block`] is the entry
//! point the reader calls once per VC block, filling its [`Accum`].

use super::{Accum, Cur, Tables};
use crate::fst::compress::zlib_decompress;
use hdl_ir::value::{Value, V0, V1, VDASH, VH, VL, VU, VW, VX, VZ};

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

/// The leading part of one VC block: times/memory bookkeeping (ignored) and
/// the zlib'd bits array holding every handle's initial value.
struct VcBits {
    bits: Vec<u8>,
    frame_count: usize,
}

fn read_vc_bits(v: &mut Cur) -> Result<VcBits, String> {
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
    Ok(VcBits { bits, frame_count })
}

/// Time table at the very end of a VC block: absolute first time, then
/// deltas. Returns the decoded times and the offset of the (compressed)
/// time-table data — the chain table sits right before it.
fn read_time_table(bytes: &[u8], payload_end: usize) -> Result<(Vec<u64>, usize), String> {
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
    let mut times = Vec::with_capacity(t_count);
    let mut acc = 0u64;
    for _ in 0..t_count {
        acc += tc.varint()?;
        times.push(acc);
    }
    Ok((times, tdata_start))
}

/// Decode the delta-encoded chain entries into per-handle (position, length)
/// plus the index of the last non-zero position. Zero runs pad aliases,
/// odd values advance the position, `val == 0` is an alias escape (dynamic
/// alias sections; not produced by our writer).
fn decode_chain(chain_data: &[u8], cap: usize) -> Result<(Vec<u64>, Vec<u64>, usize), String> {
    let mut cc = Cur::new(chain_data);
    let mut chain: Vec<u64> = Vec::with_capacity(cap);
    let mut pval = 0u64;
    let mut prev_pos_idx = 0usize;
    let mut lengths: Vec<u64> = Vec::new();
    while cc.p < chain_data.len() {
        let val = cc.varint()?;
        if val == 0 {
            // alias escape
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
    Ok((chain, lengths, prev_pos_idx))
}

/// Position (chain) table just before the time table: per-handle record
/// positions (relative to the packtype byte) and lengths.
fn read_chain_table(
    bytes: &[u8],
    tdata_start: usize,
    vc_start: usize,
    vc_maxhandle: usize,
) -> Result<(Vec<u64>, Vec<u64>), String> {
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
    let (chain, mut lengths, last) = decode_chain(chain_data, vc_maxhandle + 1)?;
    // Sentinel: the records region ends where the position table begins.
    let records_end = chain_start as u64 - vc_start as u64;
    if !chain.is_empty() && last < chain.len() {
        lengths[last] = records_end - chain[last];
    }
    Ok((chain, lengths))
}

/// Initial values from the bits array, split per handle (real = 8 raw f64 bytes).
fn read_initial_values(
    bits: &[u8],
    frame_count: usize,
    double_le: bool,
    tables: &Tables,
    inits: &mut [Option<Value>],
) -> Result<(), String> {
    let mut bc = Cur::new(bits);
    for h in 0..frame_count {
        let slot = inits.get_mut(h);
        if tables.is_real(h) {
            if let (Ok(b), Some(slot)) = (bc.take(8), slot) {
                let f = if double_le {
                    f64::from_le_bytes(b.try_into().map_err(|_| "fst: bad real")?)
                } else {
                    f64::from_be_bytes(b.try_into().map_err(|_| "fst: bad real")?)
                };
                *slot = Some(Value::from_f64(f));
            }
        } else {
            let w = tables.width(h);
            if let (Ok(chars), Some(slot)) = (bc.take(w), slot) {
                *slot = Some(value_from_chars(chars));
            }
        }
    }
    Ok(())
}

/// Slice + (zlib-)decompress one handle's record data. `wrlen == 0` means
/// the records are stored uncompressed.
fn decompress_records(
    bytes: &[u8],
    vc_start: usize,
    packtype: u8,
    pos: u64,
    len: u64,
) -> Result<Vec<u8>, String> {
    let rstart = vc_start + pos as usize;
    let rdata = bytes
        .get(rstart..rstart + len as usize)
        .ok_or("fst: truncated value changes")?;
    let mut rc = Cur::new(rdata);
    let wrlen = rc.varint()?;
    let body = &rdata[rc.p..];
    if wrlen == 0 {
        return Ok(body.to_vec());
    }
    if packtype != b'Z' {
        return Err("fst: compressed records require packtype Z".to_string());
    }
    zlib_decompress(body)
}

/// One decoded value-change record: time-table index delta + value.
struct Rec {
    tdelta: u64,
    val: Value,
}

/// FST_VT_VCD_REAL encoding: varint(tdelta<<1 | 1) + 8 raw f64 bytes
/// (endianness `double_le`).
fn decode_real_record(c: &mut Cur, vli: u64, double_le: bool) -> Result<Rec, String> {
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
    Ok(Rec {
        tdelta,
        val: Value::from_f64(f),
    })
}

/// One record's value chars: the single-bit RCV encodings, packed binary
/// (byte j holds chars 8j..8j+7, first char = bit 7), or raw chars.
fn decode_char_data(c: &mut Cur, vli: u64, width: usize) -> Result<Vec<u8>, String> {
    if width == 1 {
        let ch = if vli & 1 == 0 {
            (((vli >> 1) & 1) as u8) | b'0'
        } else {
            RCV_STR[((vli >> 1) & 7) as usize]
        };
        return Ok(vec![ch]);
    }
    if vli & 1 == 0 {
        let nbytes = width.div_ceil(8);
        let bytes = c.take(nbytes)?;
        return Ok((0..width)
            .map(|j| ((bytes[j / 8] >> (7 - (j % 8))) & 1) | b'0')
            .collect());
    }
    Ok(c.take(width)?.to_vec())
}

/// Decode one variable's record chain.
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
            recs.push(decode_real_record(&mut c, vli, double_le)?);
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
        let chars = decode_char_data(&mut c, vli, width)?;
        recs.push(Rec {
            tdelta,
            val: value_from_chars(&chars),
        });
    }
    Ok(recs)
}

/// Process one value-change block: decode its time table, chain table,
/// initial values and per-handle records into `acc`.
pub(super) fn read_vc_block(
    bytes: &[u8],
    pstart: usize,
    seclen: usize,
    double_le: bool,
    tables: &Tables,
    acc: &mut Accum,
) -> Result<(), String> {
    let payload_end = pstart + seclen - 8;
    let mut v = Cur {
        b: bytes,
        p: pstart,
    };
    let head = read_vc_bits(&mut v)?;
    let (blk_times, tdata_start) = read_time_table(bytes, payload_end)?;
    acc.times.extend_from_slice(&blk_times);
    let vc_maxhandle = v.varint()? as usize;
    let packtype = v.u8()?;
    let vc_start = v.p - 1; // absolute offset of the packtype byte
    if packtype != b'Z' && packtype != b' ' {
        return Err(format!("fst: unsupported packtype '{}'", packtype as char));
    }
    let (chain, lengths) = read_chain_table(bytes, tdata_start, vc_start, vc_maxhandle)?;
    read_initial_values(
        &head.bits,
        head.frame_count,
        double_le,
        tables,
        &mut acc.inits,
    )?;
    // Decode each handle's record chain.
    for (h, (&pos, &len)) in chain.iter().zip(lengths.iter()).enumerate() {
        if pos == 0 || h >= acc.changes.len() {
            continue;
        }
        let recs_raw = decompress_records(bytes, vc_start, packtype, pos, len)?;
        let recs = decode_records(&recs_raw, tables.width(h), tables.is_real(h), double_le)?;
        let mut ti = 0u64;
        for rec in recs {
            ti += rec.tdelta;
            let time = blk_times
                .get(ti as usize)
                .ok_or("fst: record time index out of range")?;
            acc.changes[h].push((*time, rec.val));
        }
    }
    Ok(())
}
