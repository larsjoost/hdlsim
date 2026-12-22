module signed_logical_amount;
  reg [15:0] a16;
  reg [15:0] r16;
  reg signed [3:0] sh4;
  reg signed [7:0] a8;
  reg [7:0] r8;
  reg [15:0] sh16;
  reg signed [64:0] sh65;
  reg [7:0] errors = 0;
  initial begin
    a16 = 16'h0001; sh4 = -1; #1; r16 = a16 << sh4;
    if (r16 !== 16'h8000) begin $display("FAIL signed narrow shl got=%h", r16); errors = errors + 1; end
    a16 = 16'h8000; #1; r16 = a16 >> sh4;
    if (r16 !== 16'h0001) begin $display("FAIL signed narrow shr got=%h", r16); errors = errors + 1; end
    a8 = 8'sd1; sh16 = 16'h0100; #1; r8 = a8 << sh16;
    if (r8 !== 8'h00) begin $display("FAIL signed left unsigned wide shl got=%h", r8); errors = errors + 1; end
    a8 = 8'sh80; #1; r8 = a8 >> sh16;
    if (r8 !== 8'h00) begin $display("FAIL signed left unsigned wide shr got=%h", r8); errors = errors + 1; end
    a16 = 16'h0001; sh65 = 65'h10000000000000000; #1; r16 = a16 << sh65;
    if (r16 !== 16'h0001) begin $display("FAIL signed wide shl got=%h", r16); errors = errors + 1; end
    r16 = a16 >> sh65;
    if (r16 !== 16'h0001) begin $display("FAIL signed wide shr got=%h", r16); errors = errors + 1; end
    if (errors == 0) $display("PASS signed logical amount");
    else $display("FAIL signed logical amount count=%0d", errors);
    $finish;
  end
endmodule
