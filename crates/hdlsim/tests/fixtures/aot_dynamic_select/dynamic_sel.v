`timescale 1ns/1ps
module dynamic_sel;
    reg [15:0] data = 16'hF5C3;
    reg [3:0] nib;
    reg [4:0] sum;
    reg [7:0] errors = 0;
    integer i;
    wire [3:0] concurrent_nib;
    assign concurrent_nib = data[i +: 4];
    initial begin
        i = 4;
        #1;
        nib = data[i +: 4];
        if (nib !== 4'hC) begin $display("FAIL dynamic sel first got=%h", nib); errors = errors + 1; end
        if (concurrent_nib !== 4'hC) begin $display("FAIL concurrent sel got=%h", concurrent_nib); errors = errors + 1; end
        i = 8;
        #1;
        nib = data[i +: 4];
        if (nib !== 4'h5) begin $display("FAIL dynamic sel second got=%h", nib); errors = errors + 1; end
        i = 12;
        #1;
        nib = data[i +: 4];
        sum = data[i +: 4] + 4'd1;
        if (nib !== 4'hF) begin $display("FAIL dynamic sel top got=%h", nib); errors = errors + 1; end
        if (sum !== 5'h00) begin $display("FAIL select arithmetic width got=%h", sum); errors = errors + 1; end
        i = 13;
        #1;
        nib = data[i +: 4];
        if (nib !== 4'h7) begin $display("FAIL clamped msb got=%h", nib); errors = errors + 1; end
        i = 16;
        #1;
        nib = data[i +: 4];
        if (nib !== 4'h1) begin $display("FAIL clamped lsb got=%h", nib); errors = errors + 1; end
        i = -1;
        #1;
        nib = data[i +: 4];
        if (nib !== 4'h0) begin $display("FAIL negative index got=%h", nib); errors = errors + 1; end
        if (errors == 0) $display("PASS dynamic sel");
        else $display("FAIL dynamic sel count=%0d", errors);
        $finish;
    end
endmodule
