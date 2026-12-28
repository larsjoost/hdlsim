//! Worklist dependence for continuous assigns, end to end: an assign whose
//! RHS calls a *pure* user function is indexed on its arguments (it updates
//! exactly when they change — no longer re-evaluated in every wavefront),
//! while an impure assign (`$random`) stays eager and still changes on every
//! delta. Procedural continuous assignments (`assign` inside a procedural
//! block) are driven from their dependence set and stop on `deassign`.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn run_src(tag: &str, src: &str) -> (bool, String) {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!(
        "hdlsim_worklist_{}_{}_{}",
        std::process::id(),
        tag,
        n
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let f: PathBuf = dir.join("t.v");
    std::fs::write(&f, src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_hdlsim"))
        .arg("--no-cache")
        .arg("run")
        .arg("--no-aot")
        .arg("--top")
        .arg("tb")
        .arg(&f)
        .arg("--max-time")
        .arg("1ms")
        .arg("--no-color")
        .output()
        .unwrap();
    (
        out.status.success(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

/// `dbl(x) = 5x` via a loop (kept as a real call, not inlined); `w` tracks
/// `a` through the indexed pure call, `r` keeps changing (eager `$random`),
/// `p` is a procedural continuous assignment that stops on `deassign`.
const SRC: &str = r#"`timescale 1ns/1ps
module tb;
  reg clk = 0;
  always #5 clk = ~clk;
  reg [31:0] a = 0;
  function [31:0] dbl(input [31:0] x);
    integer i; reg [31:0] t;
    begin
      t = x;
      for (i = 0; i < 4; i = i + 1) t = t + x;
      dbl = t;
    end
  endfunction
  wire [31:0] w;
  assign w = dbl(a);        // pure call in RHS — indexed on `a`
  wire [63:0] r;
  assign r = $time;         // time-dependent — eager, re-evaluated every wavefront
  wire [31:0] p;
  reg [63:0] r1, r2;
  initial begin
    assign p = a + 32'd100; // procedural continuous assignment
    #20 a = 32'd7;
    #20 a = 32'd9;
    #20 r1 = r;
    #20 r2 = r;
    if (w !== 32'd45) begin $display("FAIL w=%0d", w); $finish; end
    if (p !== 32'd109) begin $display("FAIL p=%0d", p); $finish; end
    if (r1 === r2 || r1 === 0) begin $display("FAIL time-assign r1=%0d r2=%0d", r1, r2); $finish; end
    deassign p;
    #20 a = 32'd11;
    #20 if (p !== 32'd109) begin $display("FAIL p-after-deassign=%0d", p); $finish; end
    if (w !== 32'd55) begin $display("FAIL w2=%0d", w); $finish; end
    $display("PASS");
    $finish;
  end
endmodule
"#;

#[test]
fn pure_call_indexed_impure_eager_pca_driven() {
    let (ok, out) = run_src("mixed", SRC);
    assert!(ok, "run should pass: {out}");
    assert!(out.contains("PASS"), "expected PASS: {out}");
    assert!(!out.contains("FAIL"), "unexpected FAIL: {out}");
}
