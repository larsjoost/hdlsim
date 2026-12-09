-- Probe: an unconstrained array formal takes the actual's bounds, so a
-- slice actual keeps its non-default indices inside the subprogram.
-- Expected: L=3 R=7 LEN=5 (the slice's 3 to 7 range, not 0 to 4).
package slice_pkg is
  function ends(v : bit_vector) return integer;
end package;

package body slice_pkg is
  function ends(v : bit_vector) return integer is
  begin
    report "L=" & integer'image(v'left);
    report "R=" & integer'image(v'right);
    report "LEN=" & integer'image(v'length);
    return v'left + v'length;
  end function;
end package body;

use work.slice_pkg.ends;

entity tb_sliceformal is
end entity;

architecture sim of tb_sliceformal is
  signal s : bit_vector(7 downto 0) := B"1010_1010";
begin
  process
    variable n : integer;
  begin
    n := ends(s(7 downto 3));
    report "SUM=" & integer'image(n);
    wait;
  end process;
end architecture;
