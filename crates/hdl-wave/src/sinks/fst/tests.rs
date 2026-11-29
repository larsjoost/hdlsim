//! Tests for the FST sink: encode a small trace, read it back through
//! [`crate::fst::read_fst`] and check the round trip (structure, initial
//! values, event stream, reals, empty trace).
//!
//! Child module of the FST sink ([`super`]).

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

/// Encode `evs` for `f` through a fresh [`FstSink`] and return the bytes.
fn run(f: &Flat, evs: &[SimEvent]) -> Vec<u8> {
    let mut buf: Vec<u8> = Vec::new();
    let mut sink = FstSink::new(&mut buf, f);
    for ev in evs {
        sink.on_event(ev, f);
    }
    sink.finish(f);
    buf
}

/// (sig, new value, time) of a signal-change event.
fn change(e: &SimEvent) -> (u32, &Value, u64) {
    match e {
        SimEvent::SignalChange {
            sig, new, time_fs, ..
        } => (*sig, new, *time_fs),
        other => panic!("not a signal change: {other:?}"),
    }
}

#[test]
fn fst_roundtrip_signals() {
    let f = flat();
    let buf = run(&f, &events());

    let (flat2, _) = read_fst(&buf).unwrap();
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
}

#[test]
fn fst_roundtrip_events() {
    let f = flat();
    let buf = run(&f, &events());

    let (_, events2) = read_fst(&buf).unwrap();
    let changes: Vec<&SimEvent> = events2
        .iter()
        .filter(|e| matches!(e, SimEvent::SignalChange { .. }))
        .collect();
    assert_eq!(changes.len(), 4);
    let (sig, new, t) = change(changes[0]);
    assert_eq!((sig, t), (0, 5));
    assert_eq!(new.bit(0), V1);
    let (sig, new, t) = change(changes[1]);
    assert_eq!((sig, t), (1, 15));
    assert_eq!(new.bits(), Value::from_u64(8, 0xA5).bits());
    let (sig, new, t) = change(changes[2]);
    assert_eq!((sig, t), (2, 15));
    assert_eq!(new.bit(0), V0);
    let (sig, new, t) = change(changes[3]);
    assert_eq!((sig, t), (1, 25));
    assert_eq!(new.bit(0), VX);
    let advances: Vec<u64> = events2
        .iter()
        .filter_map(|e| match e {
            SimEvent::TimeAdvance { time_fs } => Some(*time_fs),
            _ => None,
        })
        .collect();
    assert_eq!(advances, vec![0, 5, 15, 25]);
}

/// The roundtrip flat with an extra 64-bit real `tb.v` at flat index 3.
fn real_flat() -> Flat {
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
    f
}

#[test]
fn fst_real_signal_roundtrip() {
    use hdl_ir::SigKind;
    let f = real_flat();
    let vsig = 3u32; // flat index of tb.v
    let buf = run(
        &f,
        &[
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
        ],
    );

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
