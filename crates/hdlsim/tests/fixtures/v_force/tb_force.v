// Probe: force/release overrides a procedural assignment, then release
// lets the process drive again.
module tb_force;
  reg a;

  initial begin
    a = 0;
    #5 a = 1;
    #5 force a = 1'b0;
    #5 $display("f=%b", a);   // forced: 0
    #5 release a;
    #5 $display("r=%b", a);   // released: back to the process driver (1)
    #5 $finish;
  end
endmodule
