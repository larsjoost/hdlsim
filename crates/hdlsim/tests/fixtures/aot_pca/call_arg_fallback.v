`timescale 1ns/1ps
module aot_pca_call_arg_fallback;
    reg [1:0] y = 2'd0;
    reg [1:0] following = 2'd0;
    function [1:0] identity(input [1:0] value);
        identity = value;
    endfunction
    function [1:0] invert(input [1:0] value);
        invert = ~value;
    endfunction
    function [1:0] xor(input [1:0] value);
        xor = value ^ 2'b01;
    endfunction
    function [1:0] random1;
        begin
            random1 = $random;
        end
    endfunction
    function [1:0] random2;
        begin
            random2 = random1();
        end
    endfunction
    function [1:0] random3;
        begin
            random3 = ~random1();
        end
    endfunction
    function [1:0] random4;
        begin
            random4 = random1() ^ 2'b01;
        end
    endfunction
    initial begin
        #1 assign y = identity($random);
        $display("active=%b", y);
        #1 $display("value=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("following=%b", following);
        #1 deassign following;
        #1 assign y = random2();
        $display("callee_active=%b", y);
        #1 $display("callee=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("callee_following=%b", following);
        #1 deassign following;
        #1 assign y = invert($random);
        $display("invert_active=%b", y);
        #1 $display("invert=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("invert_following=%b", following);
        #1 deassign following;
        #1 assign y = random3();
        $display("invert_callee_active=%b", y);
        #1 $display("invert_callee=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("invert_callee_following=%b", following);
        #1 deassign following;
        #1 assign y = xor($random);
        $display("xor_active=%b", y);
        #1 $display("xor=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("xor_following=%b", following);
        #1 deassign following;
        #1 assign y = random4();
        $display("xor_callee_active=%b", y);
        #1 $display("xor_callee=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("xor_callee_following=%b", following);
        #1 deassign following;
        $display("PASS pca call argument fallback");
        $finish;
    end
endmodule
