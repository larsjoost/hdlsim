-- Package for the conv-call-constant fixture: an integer function whose
-- loop executes, and a scaled-code function that uses the call's real
-- conversion inside a division (the downstream shape the defect corrupts).
library ieee;
use ieee.std_logic_1164.all;
use ieee.std_logic_arith.all;
library work;
use work.math_real.all;

package scale_pkg is
  function fact(n : natural) return natural;
  function scaled_code(idx : natural; size : natural) return natural;
end package scale_pkg;

package body scale_pkg is
  function fact(n : natural) return natural is
    variable r : natural := 1;
  begin
    for i in 1 to n loop
      r := r * i;
    end loop;
    return r;
  end function;

  function scaled_code(idx : natural; size : natural) return natural is
    variable x, y : real;
  begin
    x := real(idx) / real(size);
    y := 1.0 / (1.0 + x ** 2);
    return natural(y / real(fact(1)) * 512.0);
  end function;
end package body scale_pkg;
