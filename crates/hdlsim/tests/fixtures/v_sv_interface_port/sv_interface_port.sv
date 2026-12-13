// A SystemVerilog interface and an interface-typed port are legal SV.
//
// Rule (IEEE 1800-2017 §25): an `interface ... endinterface` block declares
// an interface; a module port may be typed by that interface name, and the
// instantiation connects it with the implicit port name. A testbench can
// read signals inside the connected interface instance through the port.
//
// EXPECTED-RED bug spec (reference = Questa 2021.4 vlog: compiles clean,
// prints the two rows, exit 0): hdlsim currently rejects the `interface`
// declaration itself, so the whole fixture fails to compile.

interface count_if;
  logic req;
  logic ack;
endinterface

module consumer (count_if bus);
  always @(*) bus.ack = bus.req;
endmodule

module sv_interface_port_tb;
  count_if bus_i();
  consumer u_con (.bus(bus_i));

  initial begin
    bus_i.req = 1'b1;
    #1;
    if (bus_i.ack !== 1'b1) begin
      $display("IF_PORT_FAIL ack=%b", bus_i.ack);
      $finish(1);
    end
    $display("IF_PORT_OK ack=%b", bus_i.ack);
    $display("SV_INTERFACE_PORT_DONE");
    $finish(0);
  end
endmodule
