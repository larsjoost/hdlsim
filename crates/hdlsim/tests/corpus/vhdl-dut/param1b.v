module param1b #(parameter v = 1) (
  input  [3:0] x,
  output [3:0] r
);
  assign r = x + v;
endmodule
