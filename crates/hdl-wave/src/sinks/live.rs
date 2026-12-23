//! Live wave window (`--live [--port N]`) — a built-in `std::net` HTTP server
//! streaming the simulation over Server-Sent Events while it runs.
//!
//! - `GET /` serves a self-contained HTML page (canvas traces + transcript +
//!   Stop button) — no external assets, works offline.
//! - `GET /events` is the SSE stream; each client replays from t=0 with its own
//!   cursor, so late-joining viewers see the full history.
//! - `POST /stop` asks the simulator to finish (via the shared stop flag).
//!
//! The [`LiveSink`] observer feeds a [`LiveBus`]; the server threads only read
//! from it, so the kernel is never blocked by a slow viewer.

use super::{bits_msb, json_str, WaveSink};
use hdl_ir::elab::Flat;
use hdl_ir::SigKind;
use hdl_sim::events::SimEvent;
use std::io::{Read, Write};

mod page;
use page::PAGE;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

struct Inner {
    /// SSE payloads (JSON, without the `data: ` prefix), in arrival order.
    events: Mutex<Vec<String>>,
    cond: Condvar,
    /// Signal table as JSON, written once when the sink is created.
    sigs: Mutex<String>,
    closed: AtomicBool,
    stop: Arc<AtomicBool>,
    /// Total events dropped by the history cap — reported to clients in
    /// bounded increments so they can label the reconstructed waves.
    dropped: std::sync::atomic::AtomicU64,
}

/// Shared bus between the simulator (producer) and the HTTP server (consumers).
#[derive(Clone)]
pub struct LiveBus {
    inner: Arc<Inner>,
}

impl LiveBus {
    pub fn new(flat: &Flat) -> LiveBus {
        let mut sigs = String::from("[");
        for (i, s) in flat.signals.iter().enumerate() {
            if i > 0 {
                sigs.push(',');
            }
            sigs.push_str(&format!(
                "{{\"id\":{},\"name\":{},\"w\":{},\"real\":{}}}",
                i,
                json_str(&s.name),
                s.width.max(1),
                s.kind == SigKind::Real
            ));
        }
        sigs.push(']');
        LiveBus {
            inner: Arc::new(Inner {
                events: Mutex::new(Vec::new()),
                cond: Condvar::new(),
                sigs: Mutex::new(sigs),
                closed: AtomicBool::new(false),
                stop: Arc::new(AtomicBool::new(false)),
                dropped: std::sync::atomic::AtomicU64::new(0),
            }),
        }
    }

    /// Set when the simulation has ended; SSE handlers drain and exit.
    pub fn close(&self) {
        self.inner.closed.store(true, Ordering::Relaxed);
        self.inner.cond.notify_all();
    }

    /// Shared stop flag — wire the same `Arc<AtomicBool>` into
    /// `Simulator::set_stop_flag` so the Stop button ends the run.
    pub fn stop_flag(&self) -> Arc<AtomicBool> {
        self.inner.stop.clone()
    }

    fn push(&self, payload: String) {
        const CAP: usize = 500_000;
        const TRUNC_EVERY: u64 = 100_000;
        let mut ev = self.inner.events.lock().unwrap_or_else(|e| e.into_inner());
        ev.push(payload);
        // Cap history so long sims do not grow memory without bound.
        if ev.len() > CAP {
            let drop = ev.len() - CAP;
            ev.drain(..drop);
            // Mark the trim so viewers know waves reconstructed after this
            // point begin at the first surviving event (a clock must not be
            // read as flat from t=0). Report at most one marker per 100k
            // dropped events — one per push would flood the stream.
            let prev = self
                .inner
                .dropped
                .fetch_add(drop as u64, std::sync::atomic::Ordering::Relaxed);
            let total = prev + drop as u64;
            if prev / TRUNC_EVERY != total / TRUNC_EVERY {
                ev.push(format!("{{\"e\":\"trunc\",\"n\":{total}}}"));
            }
        }
        drop(ev);
        self.inner.cond.notify_all();
    }
}

/// Observer that forwards sim events onto the live bus as JSON lines.
pub struct LiveSink {
    bus: LiveBus,
}

impl LiveSink {
    pub fn new(bus: LiveBus) -> LiveSink {
        LiveSink { bus }
    }
}

impl WaveSink for LiveSink {
    fn on_event(&mut self, ev: &SimEvent, flat: &Flat) {
        let line = match ev {
            SimEvent::TimeAdvance { time_fs } => format!("{{\"e\":\"t\",\"t\":{}}}", time_fs),
            SimEvent::SignalChange {
                sig, new, time_fs, ..
            } => {
                let real = flat
                    .signals
                    .get(*sig as usize)
                    .map(|s| s.kind == SigKind::Real)
                    .unwrap_or(false);
                let v = if real {
                    match new.to_f64() {
                        Some(f) => format!("{}", f),
                        None => "x".to_string(),
                    }
                } else {
                    bits_msb(new)
                };
                format!(
                    "{{\"e\":\"s\",\"t\":{},\"s\":{},\"v\":{}}}",
                    time_fs,
                    sig,
                    json_str(&v)
                )
            }
            SimEvent::Message { text, time_fs, .. } => format!(
                "{{\"e\":\"m\",\"t\":{},\"m\":{}}}",
                time_fs,
                json_str(text.trim_end())
            ),
            SimEvent::TestFailed { text, time_fs, .. } => format!(
                "{{\"e\":\"m\",\"t\":{},\"m\":{},\"fail\":true}}",
                time_fs,
                json_str(text.trim_end())
            ),
            SimEvent::Finish { time_fs } => format!("{{\"e\":\"f\",\"t\":{}}}", time_fs),
            SimEvent::Stop { time_fs } => format!("{{\"e\":\"x\",\"t\":{}}}", time_fs),
            SimEvent::StmtExec { .. } => return, // coverage-only, not a wave event
            SimEvent::Driver { .. } => return,   // surfaced via debug --driver
        };
        self.bus.push(line);
    }
}

/// Spawn the HTTP/SSE server on `127.0.0.1:port`. Returns the bound port and a
/// handle; call `bus.close()` when the simulation ends.
pub fn spawn_live_server(
    bus: LiveBus,
    port: u16,
) -> std::io::Result<(u16, std::thread::JoinHandle<()>)> {
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    let bound = listener.local_addr()?.port();
    listener.set_nonblocking(true)?;
    let bus2 = bus.clone();
    let handle = std::thread::spawn(move || serve(listener, bus2));
    Ok((bound, handle))
}

fn serve(listener: TcpListener, bus: LiveBus) {
    // Accept until the process exits; `bus.close()` only ends the SSE
    // streams (they drain remaining events), so the final waves stay
    // viewable in the browser after the simulation has finished.
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                let bus = bus.clone();
                std::thread::spawn(move || {
                    let _ = handle_conn(stream, bus);
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => break,
        }
    }
}

fn read_request(stream: &mut TcpStream) -> Option<String> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    loop {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
                if buf.len() > 16 * 1024 {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    let text = String::from_utf8_lossy(&buf);
    let line = text.lines().next()?.to_string();
    Some(line)
}

fn respond(mut stream: TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        status,
        content_type,
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn handle_conn(mut stream: TcpStream, bus: LiveBus) -> std::io::Result<()> {
    let Some(req) = read_request(&mut stream) else {
        return Ok(());
    };
    let mut parts = req.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("/").split('?').next().unwrap_or("/");
    match (method, path) {
        ("GET", "/") => {
            respond(
                stream,
                "200 OK",
                "text/html; charset=utf-8",
                PAGE.as_bytes(),
            );
            Ok(())
        }
        ("GET", "/signals") => {
            let sigs = bus
                .inner
                .sigs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            respond(stream, "200 OK", "application/json", sigs.as_bytes());
            Ok(())
        }
        ("GET", "/events") => sse_stream(stream, bus),
        ("POST", "/stop") => {
            bus.inner.stop.store(true, Ordering::Relaxed);
            respond(stream, "200 OK", "text/plain", b"stopped");
            Ok(())
        }
        _ => {
            respond(stream, "404 Not Found", "text/plain", b"not found");
            Ok(())
        }
    }
}

/// SSE stream: replay history from the client's cursor, then follow live.
fn sse_stream(mut stream: TcpStream, bus: LiveBus) -> std::io::Result<()> {
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n";
    stream.write_all(head.as_bytes())?;
    let mut cursor = 0usize;
    loop {
        let (batch, closed) = {
            let ev = bus.inner.events.lock().unwrap_or_else(|e| e.into_inner());
            // Re-base cursor if history was trimmed.
            let base = ev.len().saturating_sub(500_000);
            if cursor < base {
                cursor = base;
            }
            let batch: Vec<String> = ev[cursor..].to_vec();
            let new_cursor = ev.len();
            let closed = bus.inner.closed.load(Ordering::Relaxed);
            drop(ev);
            cursor = new_cursor;
            (batch, closed)
        };
        for line in &batch {
            stream.write_all(format!("data: {}\n\n", line).as_bytes())?;
        }
        stream.flush()?;
        if closed && batch.is_empty() {
            return Ok(());
        }
        // Wait for more events (or shutdown) with a timeout so we stay responsive.
        let ev = bus.inner.events.lock().unwrap_or_else(|e| e.into_inner());
        let _ = bus
            .inner
            .cond
            .wait_timeout(ev, Duration::from_millis(250))
            .unwrap_or_else(|e| e.into_inner());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hdl_ir::elab::{FlatSig, Scope};
    use hdl_ir::ir::SigKind;
    use hdl_ir::Value;
    use std::collections::HashMap;

    fn flat1() -> Flat {
        Flat {
            elem_dims: HashMap::new(),
            index_enums: HashMap::new(),
            proc_dyn_locals: Vec::new(),
            signals: vec![FlatSig {
                name: "tb.clk".into(),
                width: 1,
                kind: SigKind::Wire,
                init: Some(Value::from_u64(1, 0)),
                mem: None,
                scope: 0,
                signed: false,
                real_ranges: Vec::new(),
                res_fn: None,
                dims: Vec::new(),
                is_vhdl: false,
                origin: hdl_ir::ir::SignalOrigin::Normal,
            }],
            procs: vec![],
            assigns: vec![],
            functions: vec![],
            scopes: vec![Scope {
                name: "tb".into(),
                parent: None,
            }],
            top_scope: 0,
            time_precision_fs: 1_000_000,
        }
    }

    #[test]
    fn live_sink_emits_json_events() {
        let flat = flat1();
        let bus = LiveBus::new(&flat);
        let mut sink = LiveSink::new(bus.clone());
        sink.on_event(
            &SimEvent::SignalChange {
                sig: 0,
                old: Value::from_u64(1, 0),
                new: Value::from_u64(1, 1),
                time_fs: 1_000_000,
            },
            &flat,
        );
        sink.on_event(
            &SimEvent::Message {
                text: "hi\n".into(),
                time_fs: 2_000_000,
                span: None,
                severity: None,
                scope: None,
            },
            &flat,
        );
        let ev = bus.inner.events.lock().unwrap();
        assert_eq!(ev.len(), 2);
        assert_eq!(ev[0], "{\"e\":\"s\",\"t\":1000000,\"s\":0,\"v\":\"1\"}");
        assert_eq!(ev[1], "{\"e\":\"m\",\"t\":2000000,\"m\":\"hi\"}");
    }

    #[test]
    fn live_bus_marks_trimmed_history() {
        let flat = flat1();
        let bus = LiveBus::new(&flat);
        // Cross the history cap by >100k events: the stream must carry a
        // trunc marker so viewers do not read the surviving waves as
        // "constant from t=0" (clocks would show a wrong phase/duty).
        for i in 0..600_005u64 {
            bus.push(format!("{{\"e\":\"t\",\"t\":{i}}}"));
        }
        let ev = bus.inner.events.lock().unwrap();
        assert_eq!(ev.len(), 500_000);
        assert!(!ev[0].contains("\"e\":\"trunc\""));
        // The marker is not necessarily last (later pushes append after it).
        assert!(
            ev.iter().any(|l| l.contains("\"e\":\"trunc\"")),
            "no trunc marker in {} events",
            ev.len()
        );
    }

    #[test]
    fn live_page_has_zoom_pan_and_scroll_sync() {
        for marker in [
            "zoomCenter(",
            "cv.onmousedown",
            "id=\"scroller\"",
            "'trunc'",
        ] {
            assert!(PAGE.contains(marker), "page missing {marker}");
        }
    }

    #[test]
    fn live_server_serves_page_and_events() {
        use std::io::{Read, Write};
        let flat = flat1();
        let bus = LiveBus::new(&flat);
        let (port, _handle) = spawn_live_server(bus.clone(), 0).unwrap();
        // push one event before connecting so /events has history
        bus.push("{\"e\":\"t\",\"t\":42}".to_string());
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).unwrap();
        let text = String::from_utf8_lossy(&buf);
        assert!(text.contains("200 OK"), "{}", &text[..100]);
        assert!(text.contains("hdlsim live"), "page missing");

        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(b"GET /events HTTP/1.1\r\nHost: x\r\n\r\n")
            .unwrap();
        s.set_read_timeout(Some(Duration::from_millis(500)))
            .unwrap();
        // SSE is a stream: keep reading until the history line shows up.
        let mut text = String::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while !text.contains("data: ") && std::time::Instant::now() < deadline {
            let mut buf = [0u8; 4096];
            match s.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => text.push_str(&String::from_utf8_lossy(&buf[..n])),
                Err(_) => {}
            }
        }
        assert!(
            text.contains("text/event-stream"),
            "{}",
            &text[..text.len().min(200)]
        );
        assert!(
            text.contains("data: {\"e\":\"t\",\"t\":42}"),
            "history missing: {}",
            &text[..text.len().min(300)]
        );
        bus.close();
    }
}
