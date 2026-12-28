`timescale 1ns/1ps
module report_narrow_message;
    reg [19:0] m;
    initial begin
        m = 20'h4_4241;
        $report(m);
        $finish;
    end
endmodule
