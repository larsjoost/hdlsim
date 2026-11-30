// Gate primitives and resolved nets (IEEE 1364-2005 ch. 7): named, unnamed,
// and multi-instance gate instantiation with ranges, tri-state gates driving
// z, pullup/pulldown and supply nets, and wand/wor/tri multi-driver
// resolution.
module tb;
  reg [3:0] a, b;
  reg en;
  reg [7:0] d0, d1;
  wire [3:0] y, n, o, x;
  wire y2, z;
  wand [7:0] bus;
  tri1 t1;
  tri0 t0;
  supply0 gnd;
  supply1 vdd;
  wire [7:0] to1, to0, tn1, tn0;

  and g(y, a, b);                       // named, vector
  nand nn(n, a, b);
  or oo(o, a, b);
  xor xx(x, a, b);
  and (y2, a[0], b[0]), g2(z, a[3], b[3]);  // unnamed + multi-instance

  bufif1 b1(to1, d0, en);               // tri-state gates
  bufif0 b0(to0, d0, en);
  notif1 n1(tn1, d0, en);
  notif0 n0(tn0, d0, en);
  bufif1 p0(bus, d0, en);               // two drivers on a resolved net
  bufif1 p1(bus, d1, en);
  pullup (t1);
  initial begin
    a = 4'b1100; b = 4'b1010; en = 1'b1;
    d0 = 8'hF0; d1 = 8'h0F;
    #1;
    if (y !== 4'b1000) $error("FAIL and y=%b", y);
    else if (n !== 4'b0111) $error("FAIL nand n=%b", n);
    else if (o !== 4'b1110) $error("FAIL or o=%b", o);
    else if (x !== 4'b0110) $error("FAIL xor x=%b", x);
    else if (y2 !== 1'b0 || z !== 1'b1) $error("FAIL multi y2=%b z=%b", y2, z);
    else if (to1 !== 8'hF0 || to0 !== 8'hzz) $error("FAIL bufif to1=%h to0=%h", to1, to0);
    else if (tn1 !== 8'h0F || tn0 !== 8'hzz) $error("FAIL notif tn1=%h tn0=%h", tn1, tn0);
    else if (bus !== 8'h00) $error("FAIL wand bus=%h", bus);  // F0 & 0F
    else if (t1 !== 1'b1 || t0 !== 1'b0) $error("FAIL idle t1=%b t0=%b", t1, t0);
    else if (gnd !== 1'b0 || vdd !== 1'b1) $error("FAIL supply gnd=%b vdd=%b", gnd, vdd);
    en = 1'b0;
    #1;
    if (bus !== 8'hzz) $error("FAIL bus off bus=%b", bus);
    else if (to1 !== 8'hzz || tn1 !== 8'hzz) $error("FAIL off to1=%b tn1=%b", to1, tn1);
    else begin
      $display("PASS");
      $finish;
    end
    $fatal(1);
  end
endmodule
