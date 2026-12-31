`timescale 1ns/1ps
module aot_pca_chain;
    reg y = 1'b0;
    reg z = 1'b0;
    reg d = 1'b0;
    initial begin
        d = 1'b1;
        #1 assign y = d;
        assign z = y;
        #1 if (z !== 1'b1) $fatal("FAIL pca chain initial y=%b z=%b", y, z);
        d = 1'b0;
        #1 if (z !== 1'b0) $fatal("FAIL pca chain follow y=%b z=%b", y, z);
        deassign y;
        d = 1'b1;
        #1 if (y !== 1'b0 || z !== 1'b0) $fatal("FAIL pca chain hold y=%b z=%b", y, z);
        deassign z;
        $display("PASS pca chain");
        $finish;
    end
endmodule
