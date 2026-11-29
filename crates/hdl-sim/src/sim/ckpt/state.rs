//! Checkpoint state codec: `save` serializes the full dynamic `Simulator`
//! state, `load` rebuilds a simulator from those bytes. The body is written
//! as fixed-order sections and read back in exactly the same order; each
//! `save_*`/`load_*` pair below is one section. Only dynamic state is
//! stored here — the static-design fingerprint and the enum tag codecs live
//! in the parent module. Split out of `ckpt.rs`.

use super::*;

pub(crate) fn save(sim: &Simulator, out: &mut Vec<u8>) {
    out.extend_from_slice(MAGIC);
    let mut w = W { buf: out };
    w.u32(FORMAT_VERSION);
    w.u64(fingerprint(&sim.flat));
    w.u32(sim.flat.signals.len() as u32);
    w.u32(sim.flat.procs.len() as u32);
    w.u64(sim.time);
    save_signal_state(&mut w, sim);
    save_proc_assigns(&mut w, sim);
    save_mems(&mut w, sim);
    save_run_queues(&mut w, sim);
    save_time_events(&mut w, sim);
    save_proc_state(&mut w, sim);
    save_status(&mut w, sim);
    save_monitors(&mut w, sim);
    save_driver_state(&mut w, sim);
}

/// Signal values: `vals`, `prev`, the delta epoch, and the per-signal
/// change counters.
fn save_signal_state(w: &mut W, sim: &Simulator) {
    w.u32(sim.vals.len() as u32);
    for v in &sim.vals {
        w.value(v);
    }
    w.u32(sim.prev.len() as u32);
    for v in &sim.prev {
        w.value(v);
    }
    w.u64(sim.delta_epoch);
    w.u32(sim.sig_evt.len() as u32);
    for e in &sim.sig_evt {
        w.u64(*e);
    }
}

/// Active procedural continuous assignments: (target, lhs, rhs).
fn save_proc_assigns(w: &mut W, sim: &Simulator) {
    w.u32(sim.proc_assigns.len() as u32);
    for (_, lhs, rhs) in &sim.proc_assigns {
        w_expr(w, lhs);
        w_expr(w, rhs);
    }
}

/// Memory words, per memory.
fn save_mems(w: &mut W, sim: &Simulator) {
    w.u32(sim.mems.len() as u32);
    for m in &sim.mems {
        w.u32(m.len() as u32);
        for v in m {
            w.value(v);
        }
    }
}

/// The delta-cycle queues: active process ids, then the NBA region.
fn save_run_queues(w: &mut W, sim: &Simulator) {
    w.u32(sim.active.len() as u32);
    for p in &sim.active {
        w.u32(*p);
    }
    w.u32(sim.nba.len() as u32);
    for (sig, v, drv) in &sim.nba {
        w.u32(*sig);
        w.value(v);
        w.bool(drv.is_some());
        if let Some(d) = drv {
            w.u32(*d);
        }
    }
    w.u32(sim.nba_exprs.len() as u32);
    for (lhs, v, drv) in &sim.nba_exprs {
        w_expr(w, lhs);
        w.value(v);
        w.bool(drv.is_some());
        if let Some(d) = drv {
            w.u32(*d);
        }
    }
}

/// The time wheel: (time, events at that time) entries.
fn save_time_events(w: &mut W, sim: &Simulator) {
    w.u32(sim.time_events.len() as u32);
    for (t, evs) in &sim.time_events {
        w.u64(*t);
        w.u32(evs.len() as u32);
        for e in evs {
            w_ev(w, e);
        }
    }
}

/// Call frames, then the parked processes: pid + the wait's edges (their
/// `cur_sens`).
fn save_proc_state(w: &mut W, sim: &Simulator) {
    w.u32(sim.proc_rt.len() as u32);
    for rt in &sim.proc_rt {
        w_proc_rt(w, rt);
    }
    let parked_list: Vec<(u32, &Vec<Edge>)> = (0..sim.parked.len())
        .filter(|&i| sim.parked[i])
        .map(|i| (i as u32, &sim.cur_sens[i]))
        .collect();
    w.u32(parked_list.len() as u32);
    for (pid, edges) in parked_list {
        w.u32(pid);
        w.u32(edges.len() as u32);
        for e in edges {
            w_edge(w, e);
        }
    }
}

/// Run status flags and the failure counter.
fn save_status(w: &mut W, sim: &Simulator) {
    w.bool(sim.finished);
    w.bool(sim.stopped);
    w.bool(sim.started);
    w.bool(sim.finish_notified);
    w.bool(sim.finish_status.is_some());
    if let Some(s) = sim.finish_status {
        w.u32(s as u32);
    }
    w.u64(sim.failures);
}

/// Monitor expressions and their last sampled values.
fn save_monitors(w: &mut W, sim: &Simulator) {
    w.u32(sim.monitor.len() as u32);
    for exprs in &sim.monitor {
        w.u32(exprs.len() as u32);
        for e in exprs {
            w_expr(w, e);
        }
    }
    w.u32(sim.monitor_last.len() as u32);
    for last in &sim.monitor_last {
        w.bool(last.is_some());
        if let Some(vs) = last {
            w.u32(vs.len() as u32);
            for v in vs {
                w.value(v);
            }
        }
    }
}

/// Kernel odds and ends: delta guard, RNG state, the running process, and
/// the last-driver table.
fn save_driver_state(w: &mut W, sim: &Simulator) {
    w.u32(sim.delta_guard);
    w.u64(sim.rng.get());
    w.bool(sim.cur_proc.is_some());
    if let Some(p) = sim.cur_proc {
        w.u32(p);
    }
    w.u32(sim.last_driver.len() as u32);
    for d in &sim.last_driver {
        w.bool(d.is_some());
        if let Some((p, t)) = d {
            w.u32(*p);
            w.u64(*t);
        }
    }
}

fn w_proc_rt(w: &mut W, rt: &ProcRt) {
    w.u32(rt.frames.len() as u32);
    for f in &rt.frames {
        w_frame(w, f);
    }
}

pub(crate) fn load(flat: Flat, bytes: &[u8]) -> Result<Simulator, String> {
    if bytes.get(..8) != Some(MAGIC) {
        return Err("not an hdlsim checkpoint (bad magic)".to_string());
    }
    let mut r = R { buf: bytes, pos: 8 };
    let version = r.u32()?;
    if version != FORMAT_VERSION {
        return Err(format!("unsupported checkpoint version {}", version));
    }
    let fp = r.u64()?;
    if fp != fingerprint(&flat) {
        return Err(
            "checkpoint does not match this design (signal/process fingerprint differs)"
                .to_string(),
        );
    }
    let n_sig = r.u32()? as usize;
    let n_proc = r.u32()? as usize;
    if n_sig != flat.signals.len() || n_proc != flat.procs.len() {
        return Err("checkpoint design shape differs".to_string());
    }
    // Refuse runaway allocations with the top-allocator report instead of
    // aborting inside the first big `vec![…]`.
    Simulator::alloc_report(&flat)?;
    let mut sim = Simulator::new(flat);
    // Restored values bypass `set_sig`, so the first fixpoint after a
    // restore must evaluate every assign (the worklist index rebuilds
    // lazily — it is derived from `flat`, never checkpointed).
    sim.assigns_ever_settled = false;
    sim.time = r.u64()?;
    load_signal_state(&mut r, &mut sim)?;
    load_proc_assigns(&mut r, &mut sim)?;
    load_mems(&mut r, &mut sim)?;
    load_run_queues(&mut r, &mut sim)?;
    load_time_events(&mut r, &mut sim)?;
    load_proc_state(&mut r, &mut sim)?;
    load_status(&mut r, &mut sim)?;
    load_monitors(&mut r, &mut sim)?;
    load_driver_state(&mut r, &mut sim)?;
    if r.pos != bytes.len() {
        return Err("trailing bytes in checkpoint".to_string());
    }
    Ok(sim)
}

fn load_signal_state(r: &mut R, sim: &mut Simulator) -> Result<(), String> {
    let n = r.u32()? as usize;
    if n != sim.vals.len() {
        return Err("signal count mismatch".to_string());
    }
    sim.vals.clear();
    for _ in 0..n {
        sim.vals.push(r.value()?);
    }
    let n = r.u32()? as usize;
    if n != sim.prev.len() {
        return Err("prev count mismatch".to_string());
    }
    sim.prev.clear();
    for _ in 0..n {
        sim.prev.push(r.value()?);
    }
    sim.delta_epoch = r.u64()?;
    let n = r.u32()? as usize;
    if n != sim.sig_evt.len() {
        return Err("sig_evt count mismatch".to_string());
    }
    sim.sig_evt.clear();
    for _ in 0..n {
        sim.sig_evt.push(r.u64()?);
    }
    Ok(())
}

fn load_proc_assigns(r: &mut R, sim: &mut Simulator) -> Result<(), String> {
    let n = r.u32()? as usize;
    if n > (1 << 16) {
        return Err("too many proc assigns".to_string());
    }
    sim.proc_assigns.clear();
    for _ in 0..n {
        let lhs = r_expr(r)?;
        let rhs = r_expr(r)?;
        let sig =
            crate::sim::lhs_sig(&lhs).ok_or("proc assign target must be a simple variable")?;
        sim.proc_assigns.push((sig, lhs, rhs));
    }
    Ok(())
}

fn load_mems(r: &mut R, sim: &mut Simulator) -> Result<(), String> {
    let n = r.u32()? as usize;
    if n != sim.mems.len() {
        return Err("mem count mismatch".to_string());
    }
    sim.mems.clear();
    for _ in 0..n {
        let m = r.u32()? as usize;
        if m > (1 << 24) {
            return Err("memory too large".to_string());
        }
        let mut mem = Vec::with_capacity(m);
        for _ in 0..m {
            mem.push(r.value()?);
        }
        sim.mems.push(mem);
    }
    Ok(())
}

fn load_run_queues(r: &mut R, sim: &mut Simulator) -> Result<(), String> {
    let n = r.u32()? as usize;
    if n > (1 << 24) {
        return Err("active queue too large".to_string());
    }
    sim.active.clear();
    for _ in 0..n {
        let p = r.u32()?;
        sim.active.push_back(p);
        sim.in_active[p as usize] = true;
    }
    let n = r.u32()? as usize;
    if n > (1 << 24) {
        return Err("nba too large".to_string());
    }
    sim.nba.clear();
    for _ in 0..n {
        let sig = r.u32()?;
        let v = r.value()?;
        let drv = if r.bool()? { Some(r.u32()?) } else { None };
        sim.nba.push((sig, v, drv));
    }
    let n = r.u32()? as usize;
    if n > (1 << 24) {
        return Err("nba_exprs too large".to_string());
    }
    sim.nba_exprs.clear();
    for _ in 0..n {
        let lhs = r_expr(r)?;
        let v = r.value()?;
        let drv = if r.bool()? { Some(r.u32()?) } else { None };
        sim.nba_exprs.push((lhs, v, drv));
    }
    Ok(())
}

fn load_time_events(r: &mut R, sim: &mut Simulator) -> Result<(), String> {
    let n = r.u32()? as usize;
    if n > (1 << 24) {
        return Err("time_events too large".to_string());
    }
    sim.time_events.clear();
    for _ in 0..n {
        let t = r.u64()?;
        let m = r.u32()? as usize;
        if m > (1 << 24) {
            return Err("too many events".to_string());
        }
        let mut evs = Vec::with_capacity(m);
        for _ in 0..m {
            evs.push(r_ev(r)?);
        }
        sim.time_events.insert(t, evs);
    }
    Ok(())
}

/// Call frames, then the parked processes (pid + the wait's edges).
fn load_proc_state(r: &mut R, sim: &mut Simulator) -> Result<(), String> {
    let n = r.u32()? as usize;
    if n != sim.proc_rt.len() {
        return Err("proc count mismatch".to_string());
    }
    sim.proc_rt.clear();
    for _ in 0..n {
        let m = r.u32()? as usize;
        if m > (1 << 20) {
            return Err("too many frames".to_string());
        }
        let mut frames = Vec::with_capacity(m);
        for _ in 0..m {
            frames.push(r_frame(r, sim.stmt_lists.len() as u32)?);
        }
        sim.proc_rt.push(ProcRt { frames });
    }
    let n = r.u32()? as usize;
    if n > (1 << 24) {
        return Err("waiting too large".to_string());
    }
    for _ in 0..n {
        let pid = r.u32()?;
        let m = r.u32()? as usize;
        if m > (1 << 16) {
            return Err("too many edges".to_string());
        }
        let mut edges = Vec::with_capacity(m);
        for _ in 0..m {
            edges.push(r_edge(r)?);
        }
        // Re-park: swaps the process's `sens_index` entries to the wait's
        // edges, exactly as the original park did.
        sim.park(pid, edges);
    }
    Ok(())
}

fn load_status(r: &mut R, sim: &mut Simulator) -> Result<(), String> {
    sim.finished = r.bool()?;
    sim.stopped = r.bool()?;
    sim.started = r.bool()?;
    sim.finish_notified = r.bool()?;
    sim.finish_status = if r.bool()? {
        Some(r.u32()? as i32)
    } else {
        None
    };
    sim.failures = r.u64()?;
    Ok(())
}

fn load_monitors(r: &mut R, sim: &mut Simulator) -> Result<(), String> {
    let n = r.u32()? as usize;
    if n > (1 << 24) {
        return Err("monitor too large".to_string());
    }
    sim.monitor.clear();
    for _ in 0..n {
        let m = r.u32()? as usize;
        if m > (1 << 20) {
            return Err("too many monitor exprs".to_string());
        }
        let mut exprs = Vec::with_capacity(m);
        for _ in 0..m {
            exprs.push(r_expr(r)?);
        }
        sim.monitor.push(exprs);
    }
    let n = r.u32()? as usize;
    if n > (1 << 24) {
        return Err("monitor_last too large".to_string());
    }
    sim.monitor_last.clear();
    for _ in 0..n {
        if r.bool()? {
            let m = r.u32()? as usize;
            if m > (1 << 20) {
                return Err("too many monitor values".to_string());
            }
            let mut vs = Vec::with_capacity(m);
            for _ in 0..m {
                vs.push(r.value()?);
            }
            sim.monitor_last.push(Some(vs));
        } else {
            sim.monitor_last.push(None);
        }
    }
    Ok(())
}

fn load_driver_state(r: &mut R, sim: &mut Simulator) -> Result<(), String> {
    sim.delta_guard = r.u32()?;
    sim.rng.set(r.u64()?);
    sim.cur_proc = if r.bool()? { Some(r.u32()?) } else { None };
    let n = r.u32()? as usize;
    if n != sim.last_driver.len() {
        return Err("last_driver count mismatch".to_string());
    }
    sim.last_driver.clear();
    for _ in 0..n {
        if r.bool()? {
            let p = r.u32()?;
            let t = r.u64()?;
            sim.last_driver.push(Some((p, t)));
        } else {
            sim.last_driver.push(None);
        }
    }
    Ok(())
}
