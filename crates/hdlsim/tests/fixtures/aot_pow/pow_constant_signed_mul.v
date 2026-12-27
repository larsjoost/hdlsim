`timescale 1ns/1ps
module pow_constant_signed_mul;
    reg [15:0] y0;
    reg [15:0] y1;
    reg [15:0] y2;
    initial begin
        y0 = { (4'd2 ** (($signed(4'd3) * $signed(4'd2)) / 4'd2)) { 1'b1 } };
        y1 = { ($signed(9'd2) ** ($signed(4'd3) * $signed(4'd2))) { 1'b1 } };
        y2 = { ((($signed(4'hfe) * $signed(4'd2)) / 4'd2) ** 4'd2) { 1'b1 } };
        if (y0 !== 16'h00ff) $display("FAIL signed mul div count y0=%h", y0);
        else if (y1 !== 16'hffff) $display("FAIL signed mul exponent y1=%h", y1);
        else if (y2 !== 16'h000f) $display("FAIL signed mul div base y2=%h", y2);
        else $display("PASS pow constant signed mul");
        $finish;
    end
endmodule
