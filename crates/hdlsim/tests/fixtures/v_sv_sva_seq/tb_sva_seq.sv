// Bug-spec fixture v_sv_sva_seq: SVA property/sequence syntax beyond the
// inline `|->`/`|=>` forms already supported: a NAMED property declaration
// used by `assume property`, the sequence delay `##1`, sequence functions
// `$rose`/`$fell`/`$stable`/`$past` inside properties, and `cover property`
// (IEEE 1800-2017 16.x). Both properties HOLD in this scenario; the run must
// complete with no assertion failures. Ground truth (Questa 2021.4, see
// v_sv_sva_seq.rs): R1 busy=0, DONE, exit 0, no assertion failures.
module tb_sva_seq;

  reg clk  = 1'b0;
  reg rst  = 1'b1;
  reg busy = 1'b1;

  always #5 clk = ~clk;

  property p_reset_handshake;
    @(posedge clk) (($past(rst) == 1'b0) && (rst == 1'b1)) |-> ##1 $rose(busy);
  endproperty

  assume property (p_reset_handshake)
    else $error("reset handshake violated");

  assert property (@(posedge clk) $fell(busy) |-> ##1 !busy)
    else $error("busy fell without settling");

  cover property (@(posedge clk) $stable(busy));

  initial begin
    #12 rst  = 1'b0;
    #20 busy = 1'b0;
    #25 $display("R1 busy=%b", busy);
    #1  $display("DONE");
    $finish;
  end

endmodule
