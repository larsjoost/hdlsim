`timescale 1ns/1ps
module wide_arithmetic_shift;
  reg [64:0] a65;
  reg [64:0] r65;
  reg [127:0] a128;
  reg [127:0] r128;
  reg [7:0] b;
  reg [7:0] errors = 0;
  initial begin
    a65 = 65'h10000000000000000; b = 0; #1; r65 = a65 >>> b;
    if (r65 !== 65'h10000000000000000) begin $display("FAIL sar65 zero"); errors = errors + 1; end
    b = 1; #1; r65 = a65 >>> b;
    if (r65 !== 65'h18000000000000000) begin $display("FAIL sar65 one"); errors = errors + 1; end
    b = 63; #1; r65 = a65 >>> b;
    if (r65 !== 65'h1fffffffffffffffe) begin $display("FAIL sar65 63"); errors = errors + 1; end
    b = 64; #1; r65 = a65 >>> b;
    if (r65 !== 65'h1ffffffffffffffff) begin $display("FAIL sar65 64"); errors = errors + 1; end
    b = 65; #1; r65 = a65 >>> b;
    if (r65 !== 65'h1ffffffffffffffff) begin $display("FAIL sar65 65"); errors = errors + 1; end
    b = 255; #1; r65 = a65 >>> b;
    if (r65 !== 65'h1ffffffffffffffff) begin $display("FAIL sar65 255"); errors = errors + 1; end
    a65 = 65'h0ffffffffffffffff; b = 1; #1; r65 = a65 >>> b;
    if (r65 !== 65'h07fffffffffffffff) begin $display("FAIL sar65 positive one"); errors = errors + 1; end
    b = 63; #1; r65 = a65 >>> b;
    if (r65 !== 65'h00000000000000001) begin $display("FAIL sar65 positive 63"); errors = errors + 1; end
    b = 64; #1; r65 = a65 >>> b;
    if (r65 !== 65'h00000000000000000) begin $display("FAIL sar65 positive 64"); errors = errors + 1; end
    a128 = 128'h80000000000000000000000000000000; b = 1; #1; r128 = a128 >>> b;
    if (r128 !== 128'hc0000000000000000000000000000000) begin $display("FAIL sar128 one"); errors = errors + 1; end
    b = 64; #1; r128 = a128 >>> b;
    if (r128 !== 128'hffffffffffffffff8000000000000000) begin $display("FAIL sar128 64"); errors = errors + 1; end
    b = 126; #1; r128 = a128 >>> b;
    if (r128 !== 128'hfffffffffffffffffffffffffffffffe) begin $display("FAIL sar128 126"); errors = errors + 1; end
    b = 127; #1; r128 = a128 >>> b;
    if (r128 !== 128'hffffffffffffffffffffffffffffffff) begin $display("FAIL sar128 127"); errors = errors + 1; end
    b = 128; #1; r128 = a128 >>> b;
    if (r128 !== 128'hffffffffffffffffffffffffffffffff) begin $display("FAIL sar128 128"); errors = errors + 1; end
    b = 255; #1; r128 = a128 >>> b;
    if (r128 !== 128'hffffffffffffffffffffffffffffffff) begin $display("FAIL sar128 255"); errors = errors + 1; end
    a128 = 128'h7fffffffffffffffffffffffffffffff; b = 1; #1; r128 = a128 >>> b;
    if (r128 !== 128'h3fffffffffffffffffffffffffffffff) begin $display("FAIL sar128 positive one"); errors = errors + 1; end
    b = 126; #1; r128 = a128 >>> b;
    if (r128 !== 128'h00000000000000000000000000000001) begin $display("FAIL sar128 positive 126"); errors = errors + 1; end
    b = 127; #1; r128 = a128 >>> b;
    if (r128 !== 128'h00000000000000000000000000000000) begin $display("FAIL sar128 positive 127"); errors = errors + 1; end
    if (errors == 0) $display("PASS wide arithmetic shift");
    else $display("FAIL wide arithmetic shift count=%0d", errors);
    $finish;
  end
endmodule
