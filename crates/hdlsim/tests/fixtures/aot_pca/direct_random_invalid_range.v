`timescale 1ns/1ps
module aot_pca_direct_random_invalid_range;
    reg [31:0] a = 0;
    reg [31:0] active = 0;
    reg [64:0] wide = 0;
    reg [3:0] following = 0;
    function [31:0] identity(input [31:0] value);
        identity = value;
    endfunction
    function [31:0] invert(input [31:0] value);
        invert = ~value;
    endfunction
    function [31:0] random1;
        begin
            random1 = $urandom_range(1, 0);
        end
    endfunction
    function [31:0] random2;
        begin
            random2 = random1();
        end
    endfunction
    function [64:0] wide1;
        begin
            wide1 = $urandom_range(1, 0);
        end
    endfunction
    function [64:0] wide2;
        begin
            wide2 = wide1();
        end
    endfunction
    function [31:0] random3;
        begin
            random3 = ~random1();
        end
    endfunction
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
        #1 assign a = identity($urandom_range(1, 0));
        $display("identity_active=%h", a);
        #1 $display("identity=%h", a);
        #1 deassign a;
        #1 assign active = invert($urandom_range(1, 0));
        $display("invert_active=%h", active);
        #1 $display("invert=%h", active);
        #1 deassign active;
        #1 assign a = random2();
        $display("chain_active=%h", a);
        #1 $display("chain=%h", a);
        #1 deassign a;
        #1 assign wide = wide2();
        $display("wide_chain_active=%h", wide);
        #1 $display("wide_chain=%h", wide);
        #1 deassign wide;
        #1 assign active = random3();
        $display("not_active=%h", active);
        #1 $display("not=%h", active);
        #1 deassign active;
        #1 assign following = $urandom_range(15);
        #1 $display("following=%h", following);
        #1 deassign following;
        $display("PASS pca direct random invalid range");
        $finish;
    end
endmodule
