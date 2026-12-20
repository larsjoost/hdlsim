// Regression fixture v_sv_fn_localparam: a `localparam` declared INSIDE a
// function body must be in scope for the FOLLOWING local declarations'
// ranges and the body's loop bounds (IEEE 1800-2017 6.20.2 / 13.4 —
// function_item_declaration includes local_parameter_declaration). Vendor
// XPM helpers declare loop strides this way. Ground truth (Questa 2021.4,
// see v_sv_fn_localparam.rs): R1 q=b4, DONE.
//
// Previously hdlsim dropped function-body ParamDecl nodes entirely, so
// `NR`/`TRIM` were unknown identifiers and the loops/ranges failed with
// E0401.
module fx_fnloc #(
  parameter WIDTH = 8
)(
  input  wire [WIDTH-1:0] d,
  output wire [WIDTH-1:0] q
);
  function automatic [WIDTH-1:0] rev_bits(input [WIDTH-1:0] x);
    localparam integer NR = 2;
    reg [WIDTH-1:0] acc;
    integer i;
    reg [NR-1:0] pair;
    begin
      acc = {WIDTH{1'b0}};
      for (i = 0; i < WIDTH/NR; i = i + 1) begin
        pair = x[i*NR +: NR];
        acc[(WIDTH/NR-1-i)*NR +: NR] = {pair[0], pair[1]};
      end
      rev_bits = acc;
    end
  endfunction

  // A module-body localparam after the function: same scope rules.
  localparam integer TRIM = 2;
  wire [WIDTH-1:0] cut;
  assign cut = d >> TRIM;
  assign q = rev_bits(cut);
endmodule

module tb_fx_fnloc;
  localparam W = 8;
  logic [W-1:0] d, q;
  fx_fnloc #(.WIDTH(W)) u_dut(.d(d), .q(q));
  initial begin
    d = 8'hB4;
    #1 $display("R1 q=%h", q);
    #1 $display("DONE");
    $finish;
  end
endmodule
