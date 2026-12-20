// Bug-spec fixture v_sv_port_attr: `(* ... *)` attributes attached to
// individual ANSI module ports (IEEE 1800-2017 5.12; the attribute precedes
// the port's direction, as vendor IP annotates bus interfaces). Module-level
// attributes already parse (see the parser unit test); PORT-level placement
// is the gap. Ground truth (Questa 2021.4, see v_sv_port_attr.rs):
// R1 taps=1111, DONE.
(* vendor_meta = "TRUE", keep_flag = "TRUE" *)
module attr_dut
#(parameter WIDTH = 4) (
  (* bus_meta = "vendor.com:iface:bus:1.0 BUS" *)
  input  wire             en,
  (* count_meta = "slots" *)
  output wire [WIDTH-1:0] taps
);
  assign taps = {WIDTH{1'b0}} | ({WIDTH{en}});
endmodule

module tb_port_attr;

  reg en = 1'b1;
  wire [3:0] taps;

  attr_dut #(.WIDTH(4)) u_dut (.en(en), .taps(taps));

  initial begin
    #1 $display("R1 taps=%b", taps);
    #1 $display("DONE");
    $finish;
  end

endmodule
