// Bug-spec fixture 26: $display %t and %v (IEEE 1800 Table 13-7).
//
// Rule: %t prints the simulation time scaled to the module's timescale
// precision (1ns/1ps here -> 5ns prints as 5000); %v prints a wire's
// strength format (a strong 1 prints as St1).
//
// Reference simulator output:
//   T1=0
//   T2=5000 V1=St1
//
// Current hdlsim output:
//   T1=0
//   T2=5000000 V1=%vx   -- %t uses internal femtoseconds, ignoring the
//                       -- timescale precision; %v is unimplemented and the
//                       -- raw specifier leaks into the output

`timescale 1ns/1ps
module tb_dispfmt;
  reg a = 1'b1;
  wire b = a;
  initial begin
    $display("T1=%t", $time);
    #5 $display("T2=%t V1=%v", $time, b);
    #5 $finish;
  end
endmodule
