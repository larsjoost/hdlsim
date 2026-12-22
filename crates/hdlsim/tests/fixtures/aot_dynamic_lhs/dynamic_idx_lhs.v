`timescale 1ns/1ps
module dynamic_idx_lhs;
    reg [15:0] data = 16'h0000;
    integer i;
    reg [7:0] errors = 0;
    initial begin
        i = 4; #1; data[i] = 1'b1;
        if (data !== 16'h0010) begin $display("FAIL dynamic idx in data=%h", data); errors = errors + 1; end
        i = 16; #1; data[i] = 1'b1;
        if (data !== 16'h0010) begin $display("FAIL dynamic idx out data=%h", data); errors = errors + 1; end
        i = -1; #1; data[i] = 1'b1;
        if (data !== 16'h0010) begin $display("FAIL dynamic idx neg data=%h", data); errors = errors + 1; end
        i = 5; #1; data[i] <= 1'b1; #1;
        if (data !== 16'h0030) begin $display("FAIL dynamic idx nba in data=%h", data); errors = errors + 1; end
        i = 16; #1; data[i] <= 1'b1; #1;
        if (data !== 16'h0030) begin $display("FAIL dynamic idx nba out data=%h", data); errors = errors + 1; end
        i = -1; #1; data[i] <= 1'b1; #1;
        if (data !== 16'h0030) begin $display("FAIL dynamic idx nba neg data=%h", data); errors = errors + 1; end
        if (errors == 0) $display("PASS dynamic idx lhs");
        else $display("FAIL dynamic idx lhs count=%0d", errors);
        $finish;
    end
endmodule
