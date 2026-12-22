module logical_shift_amount;
  reg [15:0] a;
  reg [15:0] r;
  reg [64:0] sh65;
  reg [127:0] sh128;
  reg [7:0] errors = 0;
  initial begin
    a = 16'h0001; sh65 = 65'h10000000000000000; #1; r = a << sh65;
    if (r !== 16'h0001) begin $display("FAIL shl wide zero low64 got=%h", r); errors = errors + 1; end
    r = a >> sh65;
    if (r !== 16'h0001) begin $display("FAIL shr wide zero low64 got=%h", r); errors = errors + 1; end
    a = 16'h8000; sh65 = 65'h10000000000000001; #1; r = a << sh65;
    if (r !== 16'h0000) begin $display("FAIL shl wide one low64 got=%h", r); errors = errors + 1; end
    r = a >> sh65;
    if (r !== 16'h4000) begin $display("FAIL shr wide one low64 got=%h", r); errors = errors + 1; end
    a = 16'h0001; sh128 = 128'h80000000000000000000000000000000; #1; r = a << sh128;
    if (r !== 16'h0001) begin $display("FAIL shl wider zero low64 got=%h", r); errors = errors + 1; end
    r = a >> sh128;
    if (r !== 16'h0001) begin $display("FAIL shr wider zero low64 got=%h", r); errors = errors + 1; end
    a = 16'h8000; sh128 = 128'h80000000000000000000000000000001; #1; r = a << sh128;
    if (r !== 16'h0000) begin $display("FAIL shl wider one low64 got=%h", r); errors = errors + 1; end
    r = a >> sh128;
    if (r !== 16'h4000) begin $display("FAIL shr wider one low64 got=%h", r); errors = errors + 1; end
    if (errors == 0) $display("PASS logical shift amount");
    else $display("FAIL logical shift amount count=%0d", errors);
    $finish;
  end
endmodule
