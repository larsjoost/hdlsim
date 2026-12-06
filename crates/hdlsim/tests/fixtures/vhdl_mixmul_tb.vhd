-- Mixed signed x unsigned multiply must zero-extend the unsigned operand.
-- The binary evaluator routes to the signed path when EITHER operand is
-- signed; extending BOTH sides reinterprets a set-MSB unsigned value
-- (0b10000 in 5 bits -> -16) and negates the whole product. This is the
-- one-hot multiply-barrel factor shape: an ascending signed data vector
-- times an ascending unsigned one-hot factor.
library ieee;
use ieee.std_logic_1164.all;
use ieee.std_logic_arith.all;
use std.env.all;

entity tb_mixmul is
end entity;

architecture sim of tb_mixmul is
  signal a : signed(0 to 15) := x"0304";
  -- One-hot factor 2^4 in 5 bits: the MSB is set, so a sign-extended read
  -- turns it into -16 and the product into the negated value.
  signal f : unsigned(0 to 4) := "10000";
  signal q : signed(0 to 20) := (others => '0');
begin
  process (a, f)
  begin
    q <= a * f;
  end process;

  process
  begin
    wait for 2 ns;
    -- 0x0304 * 2^4 = 0x3040 = 12352
    assert conv_integer(q) = 12352
      report "mixed signed*unsigned product wrong"
      severity error;
    report "PASS: mixed signed x unsigned multiply";
    std.env.finish;
    wait;
  end process;
end architecture;
