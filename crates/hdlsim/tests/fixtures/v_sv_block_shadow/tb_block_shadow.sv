// Regression fixture v_sv_block_shadow: a block-local variable declared in
// a NAMED block is a fresh object of the block's scope and must SHADOW the
// module-scope signal of the same name (IEEE 1800-2017 6.21 scope rules,
// 13.3.1 named blocks; 1800-2017 6.21: "names declared in a block are local
// to that block"). The loop counter therefore runs 0..64 in 32-bit storage
// and the module-scope reg stays at its pre-loop value.
//
// Questa 2021.4 ground truth (see v_sv_block_shadow.rs):
//   SHAD busy=0 / busy=1 / busy=2  …  SHAD EXIT busy=64, SHAD MODULE busy=0
//   exit 0.
//
module fx_shad ();
  reg busy = 0;

  initial begin
    if (1) begin : init_blk
      integer busy;
      for (busy=0; busy<64; busy=busy+1) begin
        if (busy < 3) $display("SHAD busy=%0d", busy);
      end
      $display("SHAD EXIT busy=%0d", busy);
    end : init_blk
  end

  initial #1 begin
    $display("SHAD MODULE busy=%0d", busy);
    $finish;
  end
endmodule

module tb;
  fx_shad u();
  initial #2 $finish;
endmodule
