`timescale 1ns/1ps
module aot_pca_direct_random_invalid_range;
    reg [31:0] a = 0;
    reg [31:0] active = 0;
    reg [64:0] wide = 0;
    reg [3:0] following = 0;
    initial begin
        #1 assign a = $urandom_range(1, 0);
        #1 $display("a=%h", a);
        #1 deassign a;
        #1 assign active = $urandom_range(1, 0);
        $display("active=%h", active);
        deassign active;
        #1 assign wide = $urandom_range(1, 0);
        #1 $display("wide=%h", wide);
        #1 deassign wide;
        #1 assign following = $urandom_range(15);
        #1 $display("following=%h", following);
        #1 deassign following;
        $display("PASS pca direct random invalid range");
        $finish;
    end
endmodule
