// Probe: two drivers on a net — one driving 1, the other z. The resolved
// value must be 1 (a single strong driver wins over z).
module tb_tri;
  reg a;
  reg en;
  wire y;

  assign y = a;        // driver 1: strong value
  assign y = en ? 1'bz : 1'bz;  // driver 2: z when en is anything (z)

  initial begin
    a = 1; en = 0;
    #1 $display("y=%b", y);
  end
endmodule
