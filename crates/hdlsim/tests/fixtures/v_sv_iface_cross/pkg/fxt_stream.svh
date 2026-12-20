`ifndef FXT_STREAM_SVH
`define FXT_STREAM_SVH

// Regression fixture v_sv_iface_cross: an SV interface defined in a
// separate `.svh` file from its users (IEEE 1800-2017 25.x; the vendor XPM
// xpm_fifo.sv uses busdef interfaces shipped exactly this way). Bare
// parameter names (`#(DW = 16)`) and modport direction groups included.
// Ground truth (Questa 2021.4, see v_sv_iface_cross.rs): R1 q=c0de, DONE.
//
// Previously the interface templates were per-file state: a user file
// compiled after the interface file saw no template, every member access
// failed with E0401, and `.svh` files were not even recognized.
interface fxt_stream #(DW = 16);
  logic [DW-1:0] tdata;
  logic          tvalid;
  logic          tready;
  modport src(output tdata, tvalid, input tready);
  modport snk(input tdata, tvalid, output tready);
endinterface

`endif
