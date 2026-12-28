`timescale 1ns/1ps
module signed_delay;
    reg [7:0] y;
    initial begin
        y = 8'h00;
        y <= #(($signed(4'hf) - 6'd1)) 8'hff;
        #70;
        if (y !== 8'hff) $display("FAIL signed delay %h", y);
        else $display("PASS signed delay");
        $finish;
    end
endmodule
