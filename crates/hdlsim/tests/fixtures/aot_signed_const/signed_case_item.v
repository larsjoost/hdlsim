`timescale 1ns/1ps
module signed_case_item;
    reg [7:0] k;
    reg [3:0] y;
    initial begin
        k = 8'd62;
        case (k)
            ($signed(4'hf) - 6'd1): y = 4'h5;
            default: y = 4'h0;
        endcase
        if (y !== 4'h5) $display("FAIL signed case item %h", y);
        else $display("PASS signed case item");
        $finish;
    end
endmodule
