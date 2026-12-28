//! Lockstep parallel simulation (`--jobs N`, default = all cores), end to
//! end: the same design must produce the same results and messages with
//! `--jobs 1` (serial) and with the default parallel run (the only allowed
//! difference is the `N partitions` suffix on the stopped line and timings).
//! Designs with `$random` fall back to serial automatically.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn run_src(tag: &str, src: &str, jobs: Option<usize>) -> (bool, String) {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!(
        "hdlsim_parallel_{}_{}_{}",
        std::process::id(),
        tag,
        n
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let f: PathBuf = dir.join("t.v");
    std::fs::write(&f, src).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_hdlsim"));
    cmd.arg("--no-cache")
        .arg("run")
        .arg("--no-aot")
        .arg("--top")
        .arg("tb")
        .arg(&f)
        .arg("--max-time")
        .arg("1ms")
        .arg("--no-color");
    if let Some(j) = jobs {
        cmd.arg("--jobs").arg(j.to_string());
    }
    let out = cmd.output().unwrap();
    (
        out.status.success(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

/// Strip run-to-run variance: the `, N partitions` suffix on the stopped
/// line, phase timings, and rss numbers.
fn normalize(out: &str) -> String {
    out.lines()
        .map(|l| {
            let mut l = l.to_string();
            if l.contains("partitions") {
                // "... processes, K partitions) <tail>" -> "... processes) <tail>":
                // the ledger appends its reason after the suffix, so only the
                // ", K partitions" span itself is removed.
                let b = l.as_bytes();
                if let Some(end) = l.find(" partitions") {
                    let mut start = end;
                    while start > 0 && b[start - 1].is_ascii_digit() {
                        start -= 1;
                    }
                    if start >= 2 && &l[start - 2..start] == ", " {
                        l = format!("{}{}", &l[..start - 2], &l[end + " partitions".len()..]);
                    }
                }
            }
            if l.contains("hdlsim: ") {
                l = replace_timer(&l);
                l = collapse_digits(&l);
            }
            l
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Collapse every run of digits to a single `#` (counts, rss, times).
fn collapse_digits(s: &str) -> String {
    let mut out = String::new();
    let mut in_num = false;
    for c in s.chars() {
        if c.is_ascii_digit() {
            if !in_num {
                out.push('#');
            }
            in_num = true;
        } else {
            out.push(c);
            in_num = false;
        }
    }
    out
}

/// Replace `<digits>.<digits>s` timings with `Xs`.
fn replace_timer(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            let num = &s[start..i];
            if i < bytes.len() && bytes[i] == b's' && num.contains('.') {
                out.push_str("Xs");
                i += 1;
                continue;
            }
            out.push_str(num);
        } else {
            out.push(bytes[i] as char);
            i += 1;
        }
    }
    out
}

const SRC: &str = r#"
`timescale 1ns/1ps
module cnt #(parameter integer SEED = 1) (input wire clk, output wire [31:0] q);
  reg [31:0] c = SEED;
  wire [31:0] w;
  function [31:0] step(input [31:0] x);
    integer i; reg [31:0] t;
    begin t = x; for (i = 0; i < 4; i = i + 1) t = t + (x << i) ^ (x >> i); step = t; end
  endfunction
  assign w = step(c);
  assign q = c;
  always @(posedge clk) c <= w;
endmodule
module tb;
  reg clk = 0;
  always #5 clk = ~clk;
  wire [31:0] q0, q1, q2, q3, q4, q5, q6, q7;
  cnt #(.SEED(1)) u0 (.clk(clk), .q(q0));
  cnt #(.SEED(2)) u1 (.clk(clk), .q(q1));
  cnt #(.SEED(3)) u2 (.clk(clk), .q(q2));
  cnt #(.SEED(4)) u3 (.clk(clk), .q(q3));
  cnt #(.SEED(5)) u4 (.clk(clk), .q(q4));
  cnt #(.SEED(6)) u5 (.clk(clk), .q(q5));
  cnt #(.SEED(7)) u6 (.clk(clk), .q(q6));
  cnt #(.SEED(8)) u7 (.clk(clk), .q(q7));
  integer i;
  initial begin
    for (i = 0; i < 500; i = i + 1) @(posedge clk);
    $display("RESULT %0d %0d %0d %0d %0d %0d %0d %0d t=%0t",
             q0, q1, q2, q3, q4, q5, q6, q7, $time);
    $finish;
  end
endmodule
"#;

#[test]
fn parallel_matches_serial_results() {
    let (ok1, out1) = run_src("serial", SRC, Some(1));
    assert!(ok1, "serial run failed: {out1}");
    assert!(out1.contains("RESULT"), "no RESULT line: {out1}");
    let (okp, outp) = run_src("par", SRC, None);
    assert!(okp, "parallel run failed: {outp}");
    assert!(
        outp.contains("partitions)"),
        "expected a parallel run (partitions suffix): {outp}"
    );
    let n1 = normalize(&out1);
    let np = normalize(&outp);
    if n1 != np {
        std::fs::write("/tmp/parfail_s.txt", &n1).unwrap();
        std::fs::write("/tmp/parfail_p.txt", &np).unwrap();
    }
    assert_eq!(n1, np, "serial and parallel outputs differ");
}

#[test]
fn explicit_jobs_match_serial() {
    let (ok1, out1) = run_src("j1", SRC, Some(1));
    let (ok4, out4) = run_src("j4", SRC, Some(4));
    assert!(ok1 && ok4);
    let a = normalize(&out1);
    let b = normalize(&out4);
    if a != b {
        std::fs::write("/tmp/parfail_j1.txt", &a).unwrap();
        std::fs::write("/tmp/parfail_j4.txt", &b).unwrap();
    }
    assert_eq!(a, b);
}

const RAND_SRC: &str = r#"
`timescale 1ns/1ps
module tb;
  reg clk = 0;
  always #5 clk = ~clk;
  reg [31:0] r;
  integer i;
  initial begin
    for (i = 0; i < 10; i = i + 1) begin
      @(posedge clk);
      r = $random;
      $display("r=%0d t=%0t", r, $time);
    end
    $finish;
  end
endmodule
"#;

#[test]
fn random_design_falls_back_to_serial() {
    let (okp, outp) = run_src("rand", RAND_SRC, None);
    assert!(okp, "run failed: {outp}");
    assert!(
        !outp.contains("partitions"),
        "$random design must fall back to serial: {outp}"
    );
    assert!(outp.contains("r="), "no output: {outp}");
}
