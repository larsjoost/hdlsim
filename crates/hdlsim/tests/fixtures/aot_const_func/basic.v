`timescale 1ns/1ps
module aot_const_func_basic;
    function automatic identity(input reg value);
        identity = value;
    endfunction
    function automatic [3:0] id4(input reg [3:0] value);
        id4 = value;
    endfunction
    function automatic [3:0] add(input reg [3:0] a, input reg [3:0] b);
        add = a + b;
    endfunction
    function automatic [3:0] mix(input reg [3:0] a, input reg [3:0] b);
        mix = (a & b) | (a ^ b);
    endfunction
    initial begin
        $display("id=%b", identity(1'b1));
        $display("add=%h", add(4'h3, 4'h4));
        $display("mix=%h", mix(4'h6, 4'h3));
        $display("nested=%h", add(id4(4'h1), id4(4'h2)));
        $display("PASS const func basic");
        $finish;
    end
endmodule
