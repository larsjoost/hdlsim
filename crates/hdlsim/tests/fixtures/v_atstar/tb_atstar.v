// always @* with a blocking assignment: the implicit sensitivity list
// contains only the signals READ (v), so the block must settle once per
// input change and never re-arm on its own assignment (r).
module tb_atstar;
  reg [3:0] v;
  reg r;

  always @* begin
    case (v)
      4'b1010: r = 1'b1;
      default: r = 1'b0;
    endcase
  end

  initial begin
    v = 4'b1010; #1 $display("r1=%0d", r);
    v = 4'b0110; #1 $display("r2=%0d", r);
  end
endmodule
