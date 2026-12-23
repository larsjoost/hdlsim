`timescale 1ns/1ps
module aot_force_pca_fallback;
    reg [3:0] q = 0;
    reg [3:0] d = 4'ha;
    initial begin
        force q = 4'hf;
        assign q = d;
        #1 $display("q=%h", q);
        deassign q;
        release q;
        $display("PASS force pca fallback");
        $finish;
    end
endmodule
