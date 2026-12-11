-- A real type conversion whose argument is a subprogram call must perform
-- a VALUE conversion (integer -> real), not a bit reinterpretation, when
-- evaluated as an elaboration-time constant expression.
--
-- Rule (LRM 1076-1993 §7.5, §7.4): a type conversion C(T, E) converts the
-- VALUE of E to the target type; a constant initialized with such a
-- conversion has the converted value for every subsequent use, including
-- downstream constant expressions that use it in arithmetic.
--
-- Prints REAL_CONV, CTRL_FACT0, RUNTIME, CODE_CONST, CODE_RT, then PASS.
library ieee;
use ieee.std_logic_1164.all;
library work;
use work.scale_pkg.all;

entity tb_conv_call_const is
end entity tb_conv_call_const;

architecture sim of tb_conv_call_const is
  -- elaboration-time constant expressions exercising the conversion
  constant CR   : real    := real(fact(1));
  constant CR0  : real    := real(fact(0));
  constant CE   : natural := scaled_code(100, 128);
begin
  main : process
    variable vr  : real    := 0.0;
    variable vre : natural := 0;
  begin
    vr  := real(fact(1));
    vre := scaled_code(100, 128);
    report "REAL_CONV=" & real'image(CR);
    report "CTRL_FACT0=" & real'image(CR0);
    report "RUNTIME=" & real'image(vr);
    report "CODE_CONST=" & integer'image(CE);
    report "CODE_RT=" & integer'image(vre);

    assert CR = 1.0
      report "real(fact(1)) as a constant must convert the call's value"
      severity error;
    assert CR = vr
      report "constant real(fact(1)) must equal the runtime conversion"
      severity error;
    assert CR0 = 1.0
      report "control: real(fact(0)) as a constant must convert the value"
      severity error;
    assert CE = 318
      report "constant scaled_code(100, 128) must equal 318"
      severity error;
    assert CE = vre
      report "constant and runtime evaluations of the same expression must agree"
      severity error;

    if CR = 1.0 and CR = vr and CR0 = 1.0 and CE = 318 and CE = vre then
      report "PASS";
    end if;
    report "DONE";
    wait;
  end process;
end architecture sim;
