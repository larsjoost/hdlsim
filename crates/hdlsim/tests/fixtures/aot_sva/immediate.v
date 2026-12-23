`timescale 1ns/1ps
module aot_sva_immediate;
    reg [7:0] cnt = 0;
    initial begin
        cnt = 5;
        assert (cnt == 8'd5);
        assert (cnt < 100) else $display("FAIL immediate else");
        $display("PASS sva immediate");
        $finish;
    end
endmodule
