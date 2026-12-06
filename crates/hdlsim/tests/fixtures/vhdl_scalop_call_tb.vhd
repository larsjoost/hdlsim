-- Scalar division over a scalar-returning call keeps the predefined
-- operator: a user "/"(real, real) overload visible in the same scope
-- must not hijack the division, because the call operand's return mark
-- is a scalar (real), not a record.
library ieee;
use ieee.std_logic_1164.all;

entity tb_scalop is
end entity;

architecture sim of tb_scalop is
  -- A user real-division overload that would return a wrong value if
  -- the lowering dispatched it for scalar operands.
  function "/" (l : real; r : real) return real is
  begin
    return 0.0;
  end function;

  function conv_real (i : integer) return real is
  begin
    return real(i);
  end function;

  signal q : real := 0.0;
begin
  main : process
  begin
    q <= 1.0 / conv_real(2);
    wait for 1 ns;
    assert q = 0.5
      report "q = " & real'image(q) & ", expected 0.5"
      severity error;
    report "PASS: scalar division over scalar-returning call" severity note;
    wait;
  end process;
end architecture;
