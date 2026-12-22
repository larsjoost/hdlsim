module too_wide_logical_shift;
  reg [64:0] a;
  reg [64:0] b;
  reg [64:0] r;
  initial begin
    a = 65'h1;
    b = 65'h0;
    r = {a, b} << 1;
    if (r !== 65'h0) $display("FAIL too wide logical shift r=%h", r);
    else $display("PASS too wide logical shift fallback");
    $finish;
  end
endmodule
