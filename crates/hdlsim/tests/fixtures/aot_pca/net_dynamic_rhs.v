`timescale 1ns/1ps
module aot_pca_net_dynamic_rhs;
    reg [7:0] a;
    reg [7:0] c;
    wire [7:0] y;
    assign y = a;
    initial begin
        a = 8'h11; c = 8'h55;
        assign y = c;
        #1;
        if (y !== 8'h55) $fatal("FAIL pca net dynamic drive");
        c = 8'h66;
        #1;
        if (y !== 8'h66) $fatal("FAIL pca net dynamic reevaluate");
        deassign y;
        #1;
        if (y !== 8'h66) $fatal("FAIL pca net dynamic hold");
        a = 8'h77;
        #1;
        if (y !== 8'h77) $fatal("FAIL pca net dynamic resume");
        $display("PASS pca net dynamic rhs");
        $finish;
    end
endmodule
