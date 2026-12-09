-- Probe: the '+' overload on a record must be dispatched when the
-- operands are call results, even though a same-name/same-arity
-- conversion in ANOTHER package makes the global registry
-- return-type-ambiguous (each call site itself is unambiguous: both
-- mk calls take the real-formal overload).
-- Expected: OKX=true OKY=true (vec (3.0, -3.0)).
package vec_pkg is
  type vec2 is record
    x, y : real;
  end record;
  function mk(v : real) return vec2;
  function "+"(l, r : vec2) return vec2;
end package;

package body vec_pkg is
  function mk(v : real) return vec2 is
  begin
    return (x => v, y => -v);
  end function;

  function "+"(l, r : vec2) return vec2 is
  begin
    return (x => l.x + r.x, y => l.y + r.y);
  end function;
end package body;

package mix_pkg is
  type pair is record
    a, b : real;
  end record;
  function mk(v : integer) return pair;
end package;

package body mix_pkg is
  function mk(v : integer) return pair is
  begin
    return (a => real(v), b => real(v));
  end function;
end package body;

use work.vec_pkg.all;
use work.mix_pkg.all;

entity tb_infixamb is
end entity;

architecture sim of tb_infixamb is
begin
  process
    variable m : vec2;
  begin
    m := mk(1.0) + mk(2.0);
    report "OKX=" & boolean'image(m.x = 3.0);
    report "OKY=" & boolean'image(m.y = -3.0);
    wait;
  end process;
end architecture;
