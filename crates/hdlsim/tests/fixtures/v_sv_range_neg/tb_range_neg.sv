// Regression fixture v_sv_range_neg: a packed range bound is a SIGNED int
// expression (IEEE 1800-2017 7.4.2) — `logic [W-1:0]` with W = 0 folds to
// `[-1:0]`, which is a TWO-bit vector, not 2^32 bits and not zero-width.
// Vendor busdef interfaces declare exactly this for their zero-config
// user-width members. Ground truth (Questa 2021.4: R1 a=5a, R2 z=10,
// DONE — see v_sv_range_neg.rs).
//
// Previously hdlsim computed the width from the unsigned fold of `0-1`
// (2^32−1), so sim-init tried to allocate ~4096 MB per such member.
interface fxt_wide #(W = 0);
  logic [W-1:0] z;
  logic [7:0] a;
endinterface

module fxt_probe(fxt_wide w, output logic [1:0] o);
  initial w.z = 2'b10;
  assign o = w.z;
endmodule

module tb_fx_range_neg;
  fxt_wide u_i();
  logic [1:0] v;
  fxt_probe u_p(.w(u_i), .o(v));
  initial begin
    u_i.a = 8'h5A;
    #1 $display("R1 a=%h", u_i.a);
    #1 $display("R2 z=%b", v);
    #1 $display("DONE");
    $finish;
  end
endmodule
