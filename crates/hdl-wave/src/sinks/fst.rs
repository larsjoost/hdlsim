//! FST sink — writes `.fst` (GTKWave's Fast Signal Trace format) via
//! `run --fst out.fst`. Readable by GTKWave and by `hdlsim wave out.fst`.
//!
//! The whole timeline is buffered and emitted as a single value-change block
//! at `finish` (FST sections are self-delimiting and seekable, but building
//! them incrementally needs the same machinery; v1 trades memory for
//! simplicity). The file image is assembled from the handle [`layout`], the
//! [`records`] encodings and the [`blocks`] section builders.

use super::WaveSink;
use hdl_ir::elab::Flat;
use hdl_ir::expect_invariant;
use hdl_sim::events::SimEvent;
use std::io::Write;

mod blocks;
mod layout;
mod records;

/// Buffered `.fst` writer.
pub struct FstSink<W: Write> {
    w: W,
    events: Vec<SimEvent>,
}

impl<W: Write> FstSink<W> {
    pub fn new(w: W, _flat: &Flat) -> FstSink<W> {
        FstSink {
            w,
            events: Vec::new(),
        }
    }
}

impl<W: Write> WaveSink for FstSink<W> {
    fn on_event(&mut self, ev: &SimEvent, _flat: &Flat) {
        match ev {
            SimEvent::TimeAdvance { .. }
            | SimEvent::SignalChange { .. }
            | SimEvent::Finish { .. }
            | SimEvent::Stop { .. } => self.events.push(ev.clone()),
            _ => {} // messages/driver/proc events have no FST representation
        }
    }
    fn finish(&mut self, flat: &Flat) {
        let bytes = build_fst(flat, &self.events);
        let _ = self.w.write_all(&bytes);
        let _ = self.w.flush();
    }
}

/// Serialize the whole trace as an FST file image.
fn build_fst(flat: &Flat, events: &[SimEvent]) -> Vec<u8> {
    let n = flat.signals.len();
    let lay = layout::layout(flat);

    // Time table: sorted unique event times.
    let tindex = records::time_index(events);
    let times: Vec<u64> = tindex.keys().copied().collect();
    let times = if times.is_empty() { vec![0u64] } else { times };
    let start = times[0];
    let end = *expect_invariant!(times.last(), "the empty case is replaced with [0] above");

    // Record data: initial values + per-handle record chains.
    let (cur, recs) = records::collect(flat, events, &lay, &tindex);
    let bits = records::encode_bits(&cur, &lay);
    let rec_bytes = records::encode_records(&recs, &lay);

    // Blocks in file order: VC data, geometry, hierarchy, header first.
    let vc_block = blocks::build_vc_block(n, start, end, &bits, &rec_bytes, &times);
    let geom_block = blocks::build_geom_block(n, &lay);
    let (hier_block, hier_scopes) = blocks::build_hier_block(flat, &lay);
    let hdr = blocks::build_header(n, start, end, hier_scopes);

    let mut out = hdr;
    out.extend_from_slice(&vc_block);
    out.extend_from_slice(&geom_block);
    out.extend_from_slice(&hier_block);
    out
}

#[cfg(test)]
mod tests;
