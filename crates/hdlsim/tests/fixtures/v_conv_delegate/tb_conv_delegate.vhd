-- A one-argument type conversion actual must bind its overload by the
-- conversion's TARGET type mark (LRM 1076-1993 §7.3.5, §8.6): inside the
-- unsigned-formal overload's body the delegate call cvp(signed(d)) has a
-- signed-typed actual and must pick the signed-formal overload, not
-- re-enter the unsigned one.
--
-- This shape is a regression test for the conversion-type-mark whitelist:
-- `signed` conversions pass their operand through bit-identically, exactly
-- like std_ulogic_vector/unsigned, so a delegate through signed(d) must
-- resolve to the signed overload on both simulators (ground truth: Questa
-- 2021.4 reports 3.5 / 42 / 42 / -86 and exits clean).
library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

package pkg_cvp is
  type ph_t is record
    data  : std_ulogic_vector(7 downto 0);
    value : real;
  end record;
  function cvp(d : real) return ph_t;
  function cvp(d : std_ulogic_vector) return ph_t;
  function cvp(d : unsigned) return ph_t;
  function cvp(d : signed) return ph_t;
end package pkg_cvp;

package body pkg_cvp is
  function cvp(d : real) return ph_t is
    variable r : ph_t;
  begin
    r.data  := (others => '0');
    r.value := d;
    return r;
  end function;

  function cvp(d : std_ulogic_vector) return ph_t is
  begin
    return cvp(signed(d));
  end function;

  function cvp(d : unsigned) return ph_t is
  begin
    return cvp(signed(d));
  end function;

  function cvp(d : signed) return ph_t is
    variable r : ph_t;
  begin
    r.data  := (others => '0');
    r.value := real(to_integer(d));
    return r;
  end function;
end package body pkg_cvp;

library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
library work;
use work.pkg_cvp.all;

entity tb_conv_delegate is
end entity tb_conv_delegate;

architecture sim of tb_conv_delegate is
  constant c_u : unsigned(7 downto 0) := x"2A";
  constant c_s : signed(7 downto 0)   := to_signed(-86, 8);
  constant c_v : std_ulogic_vector(7 downto 0) := x"2A";
begin
  main : process
    variable v : ph_t;
  begin
    v := cvp(3.5);
    report "REAL_V=" & real'image(v.value);
    v := cvp(c_u);   -- unsigned constant actual
    report "UNS_V=" & real'image(v.value);
    v := cvp(c_v);   -- std_ulogic_vector constant actual
    report "SUV_V=" & real'image(v.value);
    v := cvp(c_s);   -- signed constant actual
    report "SGN_V=" & real'image(v.value);
    report "PASS";
    wait;
  end process;
end architecture sim;
