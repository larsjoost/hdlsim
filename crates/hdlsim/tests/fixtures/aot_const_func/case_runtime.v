`timescale 1ns/1ps
module aot_const_func_case_runtime;
    reg [3:0] a = 4'h0;
    reg [3:0] b = 4'h1;
    reg [3:0] c = 4'h4;
    function automatic [3:0] choose(input reg [3:0] value);
        case (value)
            4'h0: choose = 4'h1;
            4'h1, 4'h2: choose = 4'h2;
            default: choose = 4'h3;
        endcase
    endfunction
    function automatic [3:0] no_default(input reg [3:0] value);
        reg [3:0] tmp;
        begin
            tmp = 4'h0;
            case (value)
                4'h0: tmp = 4'h1;
            endcase
            no_default = tmp;
        end
    endfunction
    function automatic [3:0] assigned(input reg [3:0] value);
        reg [3:0] tmp;
        begin
            case (value)
                4'h0: tmp = 4'h1;
                default: tmp = 4'h2;
            endcase
            assigned = tmp;
        end
    endfunction
    function automatic [3:0] classify(input reg [3:0] value);
        reg [3:0] tmp;
        begin
            tmp = value & 4'h3;
            case (tmp)
                4'h0: tmp = 4'h1;
                4'h1: tmp = tmp | 4'h8;
                default: tmp = 4'hf;
            endcase
            classify = tmp;
        end
    endfunction
    initial begin
        $display("choose=%h%h%h no_default=%h%h assigned=%h%h class=%h%h", choose(a), choose(b), choose(c), no_default(a), no_default(b), assigned(a), assigned(b), classify(a), classify(b));
        $display("PASS const func case runtime");
        $finish;
    end
endmodule
