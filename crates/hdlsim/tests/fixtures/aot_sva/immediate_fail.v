`timescale 1ns/1ps
module aot_sva_immediate_fail;
    reg [7:0] cnt = 0;
    initial begin
        cnt = 5;
        assert (cnt == 8'd6);
        $display("AFTER sva failure");
        #1 $display("PASS sva immediate fail");
        $finish;
    end
endmodule
