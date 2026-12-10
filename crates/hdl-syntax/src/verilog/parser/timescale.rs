//! `` `timescale `` argument parsing: time unit and precision in fs.

/// Parse a `` `timescale `` argument into the time unit in fs (default 1 ns).
pub fn timescale_to_fs(text: &str) -> u64 {
    let unit = text.split('/').next().unwrap_or(text).trim();
    let (num, u) = unit
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map(|i| (&unit[..i], &unit[i..]))
        .unwrap_or((unit, "ns"));
    let v: f64 = num.trim().parse().unwrap_or(1.0);
    // The directive's tokens carry spaces (`1 us / 1 ps`) — trim the unit.
    let mult: f64 = match u.trim() {
        "fs" => 1.0,
        "ps" => 1e3,
        "ns" => 1e6,
        "us" | "µs" => 1e9,
        "ms" => 1e12,
        "s" => 1e15,
        _ => 1e6,
    };
    (v * mult).max(1.0) as u64
}

/// Parse a `` `timescale `` argument's precision part (`1ns/1ps` → 1 ps in
/// fs). Without a `/`, the precision is the time unit itself (LRM default).
pub fn timescale_precision_fs(text: &str) -> u64 {
    match text.split_once('/') {
        Some((_, prec)) => timescale_to_fs(prec.trim()),
        None => timescale_to_fs(text),
    }
}
