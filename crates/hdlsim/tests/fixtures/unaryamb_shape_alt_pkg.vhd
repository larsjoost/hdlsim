-- The competing overload: a same-name/same-arity conversion whose return
-- type is a DIFFERENT record (an slv payload instead of a real pair, and
-- a different width so the runtime's width arbitration can never confuse
-- the two at the conversion call itself). Its presence in the function
-- registry makes the testbench's conversion call return-type-ambiguous,
-- which used to drop the ABS operand's type entirely: the predefined
-- absolute-value operator then folded the packed record bits (the low
-- 64-bit field read as an integer) instead of dispatching to the
-- record-taking "abs" overload.
library ieee;
use ieee.std_logic_1164.all;

package shape_alt_pkg is
  type alt_vec is record
    bits : std_ulogic_vector(47 downto 0);
  end record;

  function to_vec (
    constant re : real;
    constant im : integer)
    return alt_vec;
end package;

package body shape_alt_pkg is
  function to_vec (
    constant re : real;
    constant im : integer)
    return alt_vec is
  begin
    return (bits => (others => '0'));
  end function;
end package body;
