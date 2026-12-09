// Probe: mixed signedness comparison. `integer` is signed; `reg` is
// unsigned; if ANY operand is unsigned the comparison is unsigned, so
// i (-1) must NOT be < u (15) at 32-bit width.
// Expected: lt=1 mix=0
module tb_vint;
  integer i;
  reg [3:0] u;
  initial begin
    i = -1;
    if (i < 2) $display("lt=%0d", 1); else $display("lt=%0d", 0);
    u = 4'b1111;
    if (i < u) $display("mix=%0d", 1); else $display("mix=%0d", 0);
  end
endmodule
