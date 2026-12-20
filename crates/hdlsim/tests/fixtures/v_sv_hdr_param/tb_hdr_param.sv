// Regression fixture v_sv_hdr_param: module and interface header parameter
// lists WITHOUT the `parameter` keyword — `#(N = 8)` (IEEE 1800-2017 A.2.1.1
// module_declaration / A.1.3 interface_declaration; the optional
// parameter_port_list item is `param_assignment`). Vendor busdef code uses
// the bare form throughout. Ground truth (Questa 2021.4, see
// v_sv_hdr_param.rs): R1 q=a7a7, DONE.
//
// Previously hdlsim's lowerer skipped the first header param (the scan
// started after a leading keyword that is not there), so every bare-param
// range bound failed with E0401 `unknown identifier 'N'` / `AW` / `DW`.
interface fxt_bus #(DW = 16, AW = 5);
  logic [DW-1:0] wdata;
  logic [AW-1:0] waddr;
  modport master(output wdata, input waddr);
  modport slave(input wdata, output waddr);
endinterface

module fxt_dut #(N = 8)(input wire [N-1:0] d, output wire [N*2-1:0] q);
  assign q = {d, d};
endmodule

module fxt_wrap(fxt_bus.master b, input wire [7:0] d_in);
  fxt_dut #(.N(8)) u_dut(.d(d_in), .q(b.wdata[15:0]));
endmodule

module tb_fx_hdr_param;
  fxt_bus #(.DW(16), .AW(5)) u_b();
  logic [15:0] mon;
  logic [7:0]  din;
  fxt_wrap u_w(.b(u_b), .d_in(din));
  initial begin
    u_b.waddr = 5'h15;
    din       = 8'hA7;
    #1 mon = u_b.wdata;
    $display("R1 q=%h", mon);
    #1 $display("DONE");
    $finish;
  end
endmodule
