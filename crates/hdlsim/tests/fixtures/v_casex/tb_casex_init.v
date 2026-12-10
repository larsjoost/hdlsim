// Isolation B: casex evaluated once in an initial block (no always @*).
module tb_casex_init;
  reg [3:0] v;
  reg r;

  initial begin
    v = 4'b1010;
    casex (v)
      4'b1??0: r = 1'b1;
      default: r = 1'b0;
    endcase
    #1 $display("r1=%0d", r);
    v = 4'b1101;
    casex (v)
      4'b1??0: r = 1'b1;
      default: r = 1'b0;
    endcase
    #1 $display("r2=%0d", r);
  end
endmodule
