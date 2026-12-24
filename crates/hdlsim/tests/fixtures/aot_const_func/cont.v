`timescale 1ns/1ps
module aot_const_func_cont;
    function automatic [3:0] add(input reg [3:0] a, input reg [3:0] b);
        add = a + b;
    endfunction
    function automatic identity(input reg value);
        identity = value;
    endfunction
    wire [3:0] q = add(4'h3, 4'h4);
    reg [3:0] r = 0;
    initial begin
        r = add(4'h1, 4'h2);
        if (identity(1'b1)) begin
            #1 $display("q=%h r=%h", q, r);
            $display("PASS const func cont");
        end else begin
            $display("FAIL const func cont");
        end
        $finish;
    end
endmodule
