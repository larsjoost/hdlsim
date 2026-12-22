`timescale 1ns/1ps
module pow_constant_signed_mixed;
    reg [127:0] y;
    initial begin
        y = { ($signed(4'hf) ** 6'd2) { 2'b01 } };
        if (y !== 128'h1) $display("FAIL pow constant signed mixed y=%h", y);
        else $display("PASS pow constant signed mixed fallback");
        $finish;
    end
endmodule
