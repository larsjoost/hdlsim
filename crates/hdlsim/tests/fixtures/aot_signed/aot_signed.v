`timescale 1ns/1ps
module aot_signed;
    integer a;
    integer b;
    integer z;
    integer r;
    reg [7:0] errors = 0;
    reg [31:0] u;
    reg [31:0] add_a = 32'hFFFFFFFF;
    reg [31:0] add_b = 32'd1;
    reg [32:0] wide_add;
    reg [7:0] x = 8'hFF;
    reg [16:0] wide_mul;
    reg [15:0] wide_shift;
    reg signed [15:0] s16;
    reg [15:0] u16;
    reg [15:0] bits;

    initial begin
        a = -7;
        b = 3;
        z = 0;
        s16 = 16'hff80;
        u16 = 16'hff00;
        #1;
        r = a + b;  if (r !== -4)  begin $display("FAIL sadd got=%0d", r); errors = errors + 1; end
        r = a - b;  if (r !== -10) begin $display("FAIL ssub got=%0d", r); errors = errors + 1; end
        r = a * b;  if (r !== -21) begin $display("FAIL smul got=%0d", r); errors = errors + 1; end
        r = a / b;  if (r !== -2)  begin $display("FAIL sdiv got=%0d", r); errors = errors + 1; end
        r = a % b;  if (r !== 2)   begin $display("FAIL smod got=%0d", r); errors = errors + 1; end
        r = b / a;  if (r !== 0)   begin $display("FAIL sdiv2 got=%0d", r); errors = errors + 1; end
        r = b % a;  if (r !== -4)  begin $display("FAIL smod2 got=%0d", r); errors = errors + 1; end
        r = (a < b);   if (r !== 1) begin $display("FAIL slt got=%0d", r); errors = errors + 1; end
        r = (a > b);   if (r !== 0) begin $display("FAIL sgt got=%0d", r); errors = errors + 1; end
        r = (a <= -7); if (r !== 1) begin $display("FAIL sle got=%0d", r); errors = errors + 1; end
        r = (a == -7); if (r !== 1) begin $display("FAIL seq got=%0d", r); errors = errors + 1; end
        r = (a != -7); if (r !== 0) begin $display("FAIL sne got=%0d", r); errors = errors + 1; end
        r = (a + b) < 0; if (r !== 1) begin $display("FAIL compound add compare got=%0d", r); errors = errors + 1; end
        r = -(a + b);    if (r !== 4) begin $display("FAIL compound negate got=%0d", r); errors = errors + 1; end
        r = (a * b) < 0; if (r !== 1) begin $display("FAIL compound mul compare got=%0d", r); errors = errors + 1; end
        u = 32'hFFFFFFF9;
        r = (u < 32'd10); if (r !== 0) begin $display("FAIL unsigned compare got=%0d", r); errors = errors + 1; end
        r = (a < 10);     if (r !== 1) begin $display("FAIL signed compare got=%0d", r); errors = errors + 1; end
        r = (a + u);      if (r !== -14) begin $display("FAIL mixed compare got=%0d", r); errors = errors + 1; end
        r = (a && b); if (r !== 1) begin $display("FAIL signed logical and got=%0d", r); errors = errors + 1; end
        r = (a && z); if (r !== 0) begin $display("FAIL signed logical zero and got=%0d", r); errors = errors + 1; end
        r = (z || b); if (r !== 1) begin $display("FAIL signed logical or got=%0d", r); errors = errors + 1; end
        r = (z || z); if (r !== 0) begin $display("FAIL signed logical zero or got=%0d", r); errors = errors + 1; end
        r = (a && u); if (r !== 1) begin $display("FAIL mixed logical and got=%0d", r); errors = errors + 1; end
        r = (z || u); if (r !== 1) begin $display("FAIL mixed logical or got=%0d", r); errors = errors + 1; end
        r = (a & b); if (r !== 1) begin $display("FAIL signed bitwise and got=%0d", r); errors = errors + 1; end
        r = (a | b); if (r !== -5) begin $display("FAIL signed bitwise or got=%0d", r); errors = errors + 1; end
        r = (a ^ b); if (r !== -6) begin $display("FAIL signed bitwise xor got=%0d", r); errors = errors + 1; end
        r = (~(a & b)); if (r !== -2) begin $display("FAIL signed bitwise nand got=%0d", r); errors = errors + 1; end
        r = (~(a | b)); if (r !== 4) begin $display("FAIL signed bitwise nor got=%0d", r); errors = errors + 1; end
        r = (a ~^ b); if (r !== 5) begin $display("FAIL signed bitwise xnor got=%0d", r); errors = errors + 1; end
        bits = (s16 & u16); if (bits !== 16'hff00) begin $display("FAIL mixed bitwise and got=%h", bits); errors = errors + 1; end
        bits = (s16 | u16); if (bits !== 16'hff80) begin $display("FAIL mixed bitwise or got=%h", bits); errors = errors + 1; end
        bits = (s16 ^ u16); if (bits !== 16'h0080) begin $display("FAIL mixed bitwise xor got=%h", bits); errors = errors + 1; end
        bits = (~(s16 & u16)); if (bits !== 16'h00ff) begin $display("FAIL mixed bitwise nand got=%h", bits); errors = errors + 1; end
        bits = (~(s16 | u16)); if (bits !== 16'h007f) begin $display("FAIL mixed bitwise nor got=%h", bits); errors = errors + 1; end
        r = (a << b); if (r !== -56) begin $display("FAIL signed shl got=%0d", r); errors = errors + 1; end
        r = (a << 1); if (r !== -14) begin $display("FAIL signed shl one got=%0d", r); errors = errors + 1; end
        r = (a >> 1); if (r !== 32'h7ffffffc) begin $display("FAIL signed shr got=%h", r); errors = errors + 1; end
        r = (a >> b); if (r !== 32'h1fffffff) begin $display("FAIL signed shr b got=%h", r); errors = errors + 1; end
        r = (b << a); if (r !== 0) begin $display("FAIL signed amount shl got=%0d", r); errors = errors + 1; end
        r = (b >> a); if (r !== 0) begin $display("FAIL signed amount shr got=%0d", r); errors = errors + 1; end
        r = (z << b); if (r !== 0) begin $display("FAIL zero shl got=%0d", r); errors = errors + 1; end
        r = -a;   if (r !== 7)  begin $display("FAIL negate got=%0d", r); errors = errors + 1; end
        r = a * a; if (r !== 49) begin $display("FAIL square got=%0d", r); errors = errors + 1; end
        wide_add = add_a + add_b;
        wide_mul = x * x;
        wide_shift = x << 2;
        if (wide_add !== 33'h0) begin $display("FAIL add width got=%h", wide_add); errors = errors + 1; end
        if (wide_mul !== 17'h0FE01) begin $display("FAIL mul width got=%h", wide_mul); errors = errors + 1; end
        if (wide_shift !== 16'h00FC) begin $display("FAIL shift width got=%h", wide_shift); errors = errors + 1; end
        if (errors == 0) $display("PASS aot signed and width semantics");
        else $display("FAIL aot signed error count got=%0d", errors);
        $finish;
    end
endmodule
