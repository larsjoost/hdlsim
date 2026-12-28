`timescale 1ns/1ps
module red_signed_flag_count;
    reg [63:0] y;
    initial begin
        y = {((&$signed(4'b1111)) + 4'd0){1'b1}};
        if (y !== 64'h7fff) $display("FAIL red signed flag count y=%h", y);
        else $display("PASS red signed flag count");
        $finish;
    end
endmodule
