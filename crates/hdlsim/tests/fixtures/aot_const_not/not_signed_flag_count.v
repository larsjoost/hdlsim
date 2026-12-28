`timescale 1ns/1ps
module not_signed_flag_count;
    reg [63:0] y;
    initial begin
        y = {($signed(!($signed(4'd0))) + 4'd0){1'b1}};
        if (y !== 64'h7fff) $display("FAIL not signed flag count y=%h", y);
        else $display("PASS not signed flag count");
        $finish;
    end
endmodule
