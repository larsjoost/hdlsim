`timescale 1ns/1ps
module replicate_wrapped_count;
    reg [15:0] y0;
    reg [15:0] y1;
    reg [15:0] y2;
    initial begin
        y0 = { (4'd15 + 4'd2) { 1'b1 } };
        y1 = { (-4'd3) { 1'b1 } };
        y2 = { (~4'd0) { 1'b1 } };
        if (y0 !== 16'h0001) $display("FAIL replicate wrapped add y0=%h", y0);
        else if (y1 !== 16'h1fff) $display("FAIL replicate neg count y1=%h", y1);
        else if (y2 !== 16'h7fff) $display("FAIL replicate bnot count y2=%h", y2);
        else $display("PASS replicate wrapped count");
        $finish;
    end
endmodule
