-- Drives ABS over a record-returning conversion while a competing
-- same-name/same-arity conversion from a second package sits in the
-- function registry (the context entity, compiled alongside). The
-- operand's type must be pinned to the one candidate return mark that a
-- bodied unary taker of the operator accepts — vec2 — and the report
-- must show the record "abs" overload's value. Ambiguity used to leave
-- the operand typeless: the predefined operator folded the packed
-- record bits (a 64-bit field read as an integer).
library ieee;
use ieee.std_logic_1164.all;

use work.shape_pkg.all;

entity tb_unaryamb is
end entity;

architecture behavior of tb_unaryamb is
  signal ampl : real;
begin
  process
  begin
    ampl <= abs(to_vec(3.0, 4.0));
    wait for 1 ns;
    report "ampl=" & real'image(ampl);
    wait;
  end process;
end architecture;
