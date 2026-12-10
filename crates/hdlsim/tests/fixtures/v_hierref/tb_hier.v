// Probe: hierarchical reference — declare the instance before use; the
// tb reads and pokes the DUT's internal signal through the path.
module dut;
  reg [7:0] cnt;
  initial begin
    cnt = 0;
    #10 cnt = cnt + 1;
    #10 cnt = cnt + 1;
  end
endmodule

module tb_hier;
  dut d ();
  wire [7:0] seen;
  assign seen = d.cnt;

  initial begin
    #12 $display("s=%0d", seen);
    d.cnt = 8'd99;   // hierarchical poke
    #1 $display("p=%0d", d.cnt);
    #2 $finish;
  end
endmodule
