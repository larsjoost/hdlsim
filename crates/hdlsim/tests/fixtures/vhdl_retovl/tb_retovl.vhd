-- Probe: two overloads that differ only in return type (legal per LRM 93
-- 2.3 / 10.5; the context selects the interpretation).
-- Expected: I=42 (integer overload), R=8 (real overload, scaled to integer).
package ret_pkg is
  function scale(x : integer) return integer;
  function scale(x : integer) return real;
end package;

package body ret_pkg is
  function scale(x : integer) return integer is
  begin
    return x * 2;
  end function;

  function scale(x : integer) return real is
  begin
    return 0.5 * real(x);
  end function;
end package body;

library work;

use work.ret_pkg.all;

entity tb_retovl is
end entity;

architecture sim of tb_retovl is
begin
  process
    variable i : integer;
    variable r : real;
  begin
    i := scale(21);
    r := scale(4);
    report "I=" & integer'image(i);
    report "R=" & integer'image(integer(r * 4.0));
    wait;
  end process;
end architecture;
