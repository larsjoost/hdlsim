// Probe: $signed/$unsigned casts steer arithmetic signedness; a plain
// comparison of two 4-bit values 1001/0110 differs by signedness.
// Expected: u=1 s=0 (1001 unsigned > 0110; signed 1001=-7 < 6)
module tb_signed_cast;
  reg [3:0] p, q;
  initial begin
    p = 4'b1001;
    q = 4'b0110;
    $display("u=%0d", (p > q) ? 1 : 0);
    $display("s=%0d", ($signed(p) > $signed(q)) ? 1 : 0);
  end
endmodule
