// Bug-spec fixture v_sv_partselect: indexed part-select with a COMPUTED
// base expression — `sel[(i*W)-1 -: W]` and `sel[i*W +: W]` (IEEE 1800-2017
// 11.5.1). The base may be any integral expression, not just a literal.
// Ground truth (Questa 2021.4, see v_sv_partselect.rs): R1 window=8921cdef,
// R2 nib=cb, DONE.
module tb_partselect;

  reg [31:0] window;
  integer    i;

  function [7:0] nib_pick(input [31:0] word, input integer idx);
    begin
      nib_pick = word[(idx*8)-1 -: 4] | (word[idx*8 +: 4] << 4);
    end
  endfunction

  initial begin
    window = 32'h89ABCDEF;
    i      = 3;
    window[(i*8)-1 -: 8] = 8'h21;  // replaces bits [23:16]
    $display("R1 window=%h", window);
    $display("R2 nib=%h", nib_pick(32'hFEDCBA98, 2));
    $display("DONE");
    $finish;
  end

endmodule
