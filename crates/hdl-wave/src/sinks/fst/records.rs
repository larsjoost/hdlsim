//! FST record encoding — how a trace's values become per-handle record data:
//! the initial-values bits array, one record chain per handle (time-index
//! delta + value chars, with the single-bit/packed-binary/raw-char encodings),
//! and the time index the deltas refer to.
//!
//! Child module of the FST sink ([`super`]).

use super::layout::Layout;
use crate::fst::put_varint;
use hdl_ir::elab::Flat;
use hdl_ir::value::{Value, V0, V1, VDASH, VH, VL, VU, VW, VX, VZ};
use hdl_sim::events::SimEvent;
use std::collections::BTreeMap;

/// One bit as an FST value char.
fn bit_char(b: u8) -> u8 {
    match b {
        V0 => b'0',
        V1 => b'1',
        VZ => b'z',
        VH => b'h',
        VU => b'u',
        VW => b'w',
        VL => b'l',
        VDASH => b'-',
        _ => b'x',
    }
}

/// Value as an MSB-first FST char string of exactly `w` chars.
fn fst_chars(v: &Value, w: usize) -> Vec<u8> {
    (0..w)
        .rev()
        .map(|i| bit_char(v.bits().get(i).copied().unwrap_or(VX)))
        .collect()
}

/// FST_RCV code for a non-0/1 single-bit char.
fn rcv_code(c: u8) -> u64 {
    match c {
        b'z' | b'Z' => 3,
        b'h' | b'H' => 5,
        b'u' | b'U' => 7,
        b'w' | b'W' => 9,
        b'l' | b'L' => 11,
        b'-' => 13,
        _ => 1, // x
    }
}

/// Timestamp of an event, if it participates in the time table.
fn event_time(ev: &SimEvent) -> Option<u64> {
    match ev {
        SimEvent::TimeAdvance { time_fs }
        | SimEvent::SignalChange { time_fs, .. }
        | SimEvent::Finish { time_fs }
        | SimEvent::Stop { time_fs } => Some(*time_fs),
        _ => None,
    }
}

/// Time table index per event time: sorted unique event times, insertion order.
pub(super) fn time_index(events: &[SimEvent]) -> BTreeMap<u64, usize> {
    let mut tindex: BTreeMap<u64, usize> = BTreeMap::new();
    for ev in events {
        if let Some(t) = event_time(ev) {
            if !tindex.contains_key(&t) {
                let idx = tindex.len();
                tindex.insert(t, idx);
            }
        }
    }
    tindex
}

/// Values at the section start time plus per-handle record chains
/// (time-index deltas relative to the handle's previous record; changes at
/// index 0 overwrite the initial value instead of emitting a record).
pub(super) fn collect(
    flat: &Flat,
    events: &[SimEvent],
    lay: &Layout,
    tindex: &BTreeMap<u64, usize>,
) -> (Vec<Value>, Vec<Vec<(usize, Value)>>) {
    let n = flat.signals.len();
    let mut cur: Vec<Value> = lay
        .order
        .iter()
        .map(|&i| {
            flat.signals[i]
                .init
                .clone()
                .unwrap_or_else(|| Value::x(flat.signals[i].width.max(1)))
        })
        .collect();
    let mut records: Vec<Vec<(usize, Value)>> = vec![Vec::new(); n];
    let mut prev_ti: Vec<usize> = vec![0; n];
    for ev in events {
        if let SimEvent::SignalChange {
            sig, new, time_fs, ..
        } = ev
        {
            let h = lay.handle_of[*sig as usize];
            let ti = tindex[time_fs];
            if ti == 0 {
                cur[h] = new.clone();
            } else {
                records[h].push((ti - prev_ti[h], new.clone()));
                prev_ti[h] = ti;
            }
        }
    }
    (cur, records)
}

/// Bits array: initial values, MSB-first chars per variable (reals as 8 raw
/// little-endian f64 bytes).
pub(super) fn encode_bits(cur: &[Value], lay: &Layout) -> Vec<u8> {
    let mut bits: Vec<u8> = Vec::new();
    for (h, val) in cur.iter().enumerate() {
        if lay.reals[h] {
            let f = val.to_f64().unwrap_or(f64::NAN);
            bits.extend_from_slice(&f.to_le_bytes());
        } else {
            bits.extend_from_slice(&fst_chars(val, lay.widths[h]));
        }
    }
    bits
}

/// Per-handle record chains. Real values are varint(tdelta<<1 | 1) + raw f64;
/// one-bit values use the short RCV forms; wider values use packed binary
/// when all chars are 0/1, raw chars otherwise.
pub(super) fn encode_records(records: &[Vec<(usize, Value)>], lay: &Layout) -> Vec<Vec<u8>> {
    let mut rec_bytes: Vec<Vec<u8>> = Vec::with_capacity(records.len());
    for (h, recs) in records.iter().enumerate() {
        let mut rb = Vec::new();
        for (td, val) in recs {
            if lay.reals[h] {
                let f = val.to_f64().unwrap_or(f64::NAN);
                put_varint(&mut rb, ((*td as u64) << 1) | 1);
                rb.extend_from_slice(&f.to_le_bytes());
                continue;
            }
            let chars = fst_chars(val, lay.widths[h]);
            if lay.widths[h] == 1 {
                let c = chars[0];
                let rcv = match c {
                    b'0' => (*td as u64) << 2,
                    b'1' => ((*td as u64) << 2) | 2,
                    _ => rcv_code(c) | ((*td as u64) << 4),
                };
                put_varint(&mut rb, rcv);
            } else if chars.iter().all(|&c| c == b'0' || c == b'1') {
                put_varint(&mut rb, (*td as u64) << 1);
                for j in 0..lay.widths[h].div_ceil(8) {
                    let mut acc = 0u8;
                    for k in 0..8 {
                        let ci = 8 * j + k;
                        if ci < lay.widths[h] && chars[ci] == b'1' {
                            acc |= 1 << (7 - k);
                        }
                    }
                    rb.push(acc);
                }
            } else {
                put_varint(&mut rb, ((*td as u64) << 1) | 1);
                rb.extend_from_slice(&chars);
            }
        }
        rec_bytes.push(rb);
    }
    rec_bytes
}
