`timescale 1ns/1ps
module aot_pca_write_resume;
    reg [7:0] a;
    reg [7:0] y;
    initial begin
        a = 8'h0f; y = 8'h00;
        assign y = a;
        #1 deassign y;
        y = 8'h55;
        #1;
        if (y !== 8'h55) $fatal("FAIL pca write resume");
        a = 8'haa;
        #1;
        if (y !== 8'h55) $fatal("FAIL pca write resume hold");
        $display("PASS pca write resume");
        $finish;
    end
endmodule
