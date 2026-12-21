`timescale 1ns/1ps
module arithmetic_shift;
    integer a;
    integer b;
    integer r;
    reg [31:0] u;
    reg [64:0] wide;
    reg [7:0] errors = 0;
    initial begin
        a = -7;
        b = 3;
        u = 32'hfffffff9;
        wide = 0;
        #1;
        r = (a >>> 1); if (r !== -4) begin $display("FAIL signed sar one got=%0d", r); errors = errors + 1; end
        r = (a >>> b); if (r !== -1) begin $display("FAIL signed sar b got=%0d", r); errors = errors + 1; end
        r = (a >>> 31); if (r !== -1) begin $display("FAIL signed sar 31 got=%0d", r); errors = errors + 1; end
        r = (a >>> 32); if (r !== -1) begin $display("FAIL signed sar 32 got=%0d", r); errors = errors + 1; end
        r = (a >>> 64); if (r !== -7) begin $display("FAIL signed sar 64 got=%0d", r); errors = errors + 1; end
        r = (a >>> 128); if (r !== -7) begin $display("FAIL signed sar 128 got=%0d", r); errors = errors + 1; end
        r = (b >>> 1); if (r !== 1) begin $display("FAIL positive sar got=%0d", r); errors = errors + 1; end
        r = (b >>> 32); if (r !== 0) begin $display("FAIL positive sar 32 got=%0d", r); errors = errors + 1; end
        r = (b >>> 64); if (r !== 3) begin $display("FAIL positive sar 64 got=%0d", r); errors = errors + 1; end
        r = (b >>> a); if (r !== 0) begin $display("FAIL positive huge amount got=%0d", r); errors = errors + 1; end
        r = (a >>> a); if (r !== -1) begin $display("FAIL negative huge amount got=%0d", r); errors = errors + 1; end
        r = (u >>> 1); if (r !== 32'hfffffffc) begin $display("FAIL unsigned sar got=%h", r); errors = errors + 1; end
        r = (u >>> 31); if (r !== 32'hffffffff) begin $display("FAIL unsigned sar 31 got=%h", r); errors = errors + 1; end
        r = (u >>> 32); if (r !== 32'hffffffff) begin $display("FAIL unsigned sar 32 got=%h", r); errors = errors + 1; end
        r = (u >>> 64); if (r !== 32'hfffffff9) begin $display("FAIL unsigned sar 64 got=%h", r); errors = errors + 1; end
        if (errors == 0) $display("PASS arithmetic shift");
        else $display("FAIL arithmetic shift count=%0d", errors);
        $finish;
    end
endmodule
