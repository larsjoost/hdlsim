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
    let end = *times
        .last()
        .expect("the empty case is replaced with [0] above");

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
mod tests {
    use super::*;
    use crate::fst::read_fst;
    use hdl_ir::elab::{Flat, FlatSig, Scope};
    use hdl_ir::value::{Value, V0, V1, VX};
    use hdl_ir::SigKind;

    fn flat() -> Flat {
        Flat {
            signals: vec![
                FlatSig {
                    name: "tb.clk".to_string(),
                    width: 1,
                    kind: SigKind::Wire,
                    init: Some(Value::from_bit(V0)),
                    mem: None,
                    scope: 0,
                    signed: false,
                    real_ranges: Vec::new(),
                },
                FlatSig {
                    name: "tb.dut.q".to_string(),
                    width: 8,
                    kind: SigKind::Reg,
                    init: Some(Value::x(8)),
                    mem: None,
                    scope: 1,
                    signed: false,
                    real_ranges: Vec::new(),
                },
                FlatSig {
                    name: "tb.dut.busy".to_string(),
                    width: 1,
                    kind: SigKind::Output,
                    init: Some(Value::from_bit(V1)),
                    mem: None,
                    scope: 1,
                    signed: false,
                    real_ranges: Vec::new(),
                },
            ],
            procs: Vec::new(),
            assigns: Vec::new(),
            functions: Vec::new(),
            scopes: vec![
                Scope {
                    name: "tb".to_string(),
                    parent: None,
                },
                Scope {
                    name: "dut".to_string(),
                    parent: Some(0),
                },
            ],
            top_scope: 0,
        }
    }

    fn events() -> Vec<SimEvent> {
        vec![
            SimEvent::TimeAdvance { time_fs: 0 },
            SimEvent::SignalChange {
                sig: 0,
                old: Value::from_bit(V0),
                new: Value::from_bit(V1),
                time_fs: 5,
            },
            SimEvent::TimeAdvance { time_fs: 5 },
            SimEvent::SignalChange {
                sig: 1,
                old: Value::x(8),
                new: Value::from_u64(8, 0xA5),
                time_fs: 15,
            },
            SimEvent::SignalChange {
                sig: 2,
                old: Value::from_bit(V1),
                new: Value::from_bit(V0),
                time_fs: 15,
            },
            SimEvent::TimeAdvance { time_fs: 15 },
            SimEvent::SignalChange {
                sig: 1,
                old: Value::from_u64(8, 0xA5),
                new: Value::x(8),
                time_fs: 25,
            },
            SimEvent::TimeAdvance { time_fs: 25 },
            SimEvent::Finish { time_fs: 25 },
        ]
    }

    #[test]
    fn fst_roundtrip() {
        let f = flat();
        let evs = events();
        let mut buf: Vec<u8> = Vec::new();
        let mut sink = FstSink::new(&mut buf, &f);
        for ev in &evs {
            sink.on_event(ev, &f);
        }
        sink.finish(&f);

        let (flat2, events2) = read_fst(&buf).unwrap();
        assert_eq!(flat2.signals.len(), 3);
        // Handles follow hierarchy order: tb.clk (scope tb), then dut scope vars.
        assert_eq!(flat2.signals[0].name, "tb.clk");
        assert_eq!(flat2.signals[1].name, "tb.dut.q");
        assert_eq!(flat2.signals[2].name, "tb.dut.busy");
        assert_eq!(flat2.signals[1].width, 8);
        assert_eq!(flat2.scopes.len(), 2);
        assert_eq!(flat2.scopes[1].name, "dut");
        assert_eq!(flat2.scopes[1].parent, Some(0));
        // Initial values from the bits array.
        assert_eq!(flat2.signals[0].init.as_ref().unwrap().bit(0), V0);
        assert_eq!(flat2.signals[1].init.as_ref().unwrap().bit(0), VX);
        assert_eq!(flat2.signals[2].init.as_ref().unwrap().bit(0), V1);

        // Events: time advances at 5/15/25 + changes with right values/times.
        let changes: Vec<&SimEvent> = events2
            .iter()
            .filter(|e| matches!(e, SimEvent::SignalChange { .. }))
            .collect();
        assert_eq!(changes.len(), 4);
        match changes[0] {
            SimEvent::SignalChange {
                sig, new, time_fs, ..
            } => {
                assert_eq!(*sig, 0);
                assert_eq!(new.bit(0), V1);
                assert_eq!(*time_fs, 5);
            }
            e => panic!("{:?}", e),
        }
        match changes[1] {
            SimEvent::SignalChange {
                sig, new, time_fs, ..
            } => {
                assert_eq!(*sig, 1);
                assert_eq!(new.bits, Value::from_u64(8, 0xA5).bits);
                assert_eq!(*time_fs, 15);
            }
            e => panic!("{:?}", e),
        }
        match changes[2] {
            SimEvent::SignalChange {
                sig, new, time_fs, ..
            } => {
                assert_eq!(*sig, 2);
                assert_eq!(new.bit(0), V0);
                assert_eq!(*time_fs, 15);
            }
            e => panic!("{:?}", e),
        }
        match changes[3] {
            SimEvent::SignalChange {
                sig, new, time_fs, ..
            } => {
                assert_eq!(*sig, 1);
                assert_eq!(new.bit(0), VX);
                assert_eq!(*time_fs, 25);
            }
            e => panic!("{:?}", e),
        }
        let advances: Vec<u64> = events2
            .iter()
            .filter_map(|e| match e {
                SimEvent::TimeAdvance { time_fs } => Some(*time_fs),
                _ => None,
            })
            .collect();
        assert_eq!(advances, vec![0, 5, 15, 25]);
    }

    #[test]
    fn fst_real_signal_roundtrip() {
        use hdl_ir::SigKind;
        let mut f = flat();
        f.signals.push(FlatSig {
            name: "tb.v".to_string(),
            width: 64,
            kind: SigKind::Real,
            init: Some(Value::from_f64(1.5)),
            mem: None,
            scope: 0,
            signed: false,
            real_ranges: Vec::new(),
        });
        let vsig = 3u32; // flat index of tb.v
        let mut buf: Vec<u8> = Vec::new();
        let mut sink = FstSink::new(&mut buf, &f);
        for ev in [
            SimEvent::TimeAdvance { time_fs: 0 },
            SimEvent::SignalChange {
                sig: vsig,
                old: Value::from_f64(1.5),
                new: Value::from_f64(2.75),
                time_fs: 10,
            },
            SimEvent::SignalChange {
                sig: vsig,
                old: Value::from_f64(2.75),
                new: Value::from_f64(-0.5),
                time_fs: 20,
            },
        ] {
            sink.on_event(&ev, &f);
        }
        sink.finish(&f);

        let (flat2, events2) = read_fst(&buf).unwrap();
        assert_eq!(flat2.signals.len(), 4);
        let h = flat2
            .signals
            .iter()
            .position(|s| s.name == "tb.v")
            .expect("tb.v present");
        let v = &flat2.signals[h];
        assert_eq!(v.kind, SigKind::Real);
        assert_eq!(v.init.as_ref().unwrap().to_f64(), Some(1.5));
        let reals: Vec<f64> = events2
            .iter()
            .filter_map(|e| match e {
                SimEvent::SignalChange { sig, new, .. } if *sig as usize == h => new.to_f64(),
                _ => None,
            })
            .collect();
        assert_eq!(reals, vec![2.75, -0.5]);
    }

    #[test]
    fn fst_empty_trace_is_valid() {
        let f = flat();
        let mut buf: Vec<u8> = Vec::new();
        let sink = FstSink::new(&mut buf, &f);
        drop(sink);
        let mut sink = FstSink::new(&mut buf, &f);
        sink.finish(&f);
        let (flat2, events2) = read_fst(&buf).unwrap();
        assert_eq!(flat2.signals.len(), 3);
        // No changes; only the time-0 advance from the (single-entry) time table.
        assert!(events2
            .iter()
            .all(|e| matches!(e, SimEvent::TimeAdvance { time_fs: 0 })));
    }
}
