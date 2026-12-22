module wide_logical_shift;
  reg [64:0] a65;
  reg [64:0] r65;
  reg [127:0] a128;
  reg [127:0] r128;
  reg [7:0] sh;
  reg [7:0] errors = 0;
  initial begin
    a65 = 65'h10000000000000000; sh = 1; #1; r65 = a65 >> sh;
    if (r65 !== 65'h08000000000000000) begin $display("FAIL shr65 one got=%h", r65); errors = errors + 1; end
    sh = 63; #1; r65 = a65 >> sh;
    if (r65 !== 65'h2) begin $display("FAIL shr65 63 got=%h", r65); errors = errors + 1; end
    sh = 64; #1; r65 = a65 >> sh;
    if (r65 !== 65'h1) begin $display("FAIL shr65 64 got=%h", r65); errors = errors + 1; end
    sh = 65; #1; r65 = a65 >> sh;
    if (r65 !== 65'h0) begin $display("FAIL shr65 65 got=%h", r65); errors = errors + 1; end
    a65 = 65'h1; sh = 1; #1; r65 = a65 << sh;
    if (r65 !== 65'h2) begin $display("FAIL shl65 one got=%h", r65); errors = errors + 1; end
    sh = 63; #1; r65 = a65 << sh;
    if (r65 !== 65'h08000000000000000) begin $display("FAIL shl65 63 got=%h", r65); errors = errors + 1; end
    sh = 64; #1; r65 = a65 << sh;
    if (r65 !== 65'h10000000000000000) begin $display("FAIL shl65 64 got=%h", r65); errors = errors + 1; end
    sh = 65; #1; r65 = a65 << sh;
    if (r65 !== 65'h0) begin $display("FAIL shl65 65 got=%h", r65); errors = errors + 1; end
    a128 = 128'h80000000000000000000000000000000; sh = 1; #1; r128 = a128 >> sh;
    if (r128 !== 128'h40000000000000000000000000000000) begin $display("FAIL shr128 one got=%h", r128); errors = errors + 1; end
    sh = 64; #1; r128 = a128 >> sh;
    if (r128 !== 128'h00000000000000008000000000000000) begin $display("FAIL shr128 64 got=%h", r128); errors = errors + 1; end
    sh = 127; #1; r128 = a128 >> sh;
    if (r128 !== 128'h1) begin $display("FAIL shr128 127 got=%h", r128); errors = errors + 1; end
    sh = 128; #1; r128 = a128 >> sh;
    if (r128 !== 128'h0) begin $display("FAIL shr128 128 got=%h", r128); errors = errors + 1; end
    a128 = 128'h1; sh = 64; #1; r128 = a128 << sh;
    if (r128 !== 128'h00000000000000010000000000000000) begin $display("FAIL shl128 64 got=%h", r128); errors = errors + 1; end
    sh = 127; #1; r128 = a128 << sh;
    if (r128 !== 128'h80000000000000000000000000000000) begin $display("FAIL shl128 127 got=%h", r128); errors = errors + 1; end
    sh = 128; #1; r128 = a128 << sh;
    if (r128 !== 128'h0) begin $display("FAIL shl128 128 got=%h", r128); errors = errors + 1; end
    sh = 255; #1; r128 = a128 << sh;
    if (r128 !== 128'h0) begin $display("FAIL shl128 255 got=%h", r128); errors = errors + 1; end
    if (errors == 0) $display("PASS wide logical shift");
    else $display("FAIL wide logical shift count=%0d", errors);
    $finish;
  end
endmodule
