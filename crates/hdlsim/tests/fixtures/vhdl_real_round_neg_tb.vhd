library ieee;
use ieee.std_logic_1164.all;

entity tb is
end entity;

architecture sim of tb is
  -- A negative real rounded through to_integer/integer(): the value is
  -- a floor of a log, the shape the design's float pack routines use to
  -- derive a binary exponent. integer(floor(-0.801)) must be -1.
  constant C_NEG : integer := integer(floor(-0.801));
  constant C_ZERO_FLOOR : integer := integer(floor(0.801));
begin
  process
  begin
    report "neg=" & integer'image(C_NEG);
    report "posfloor=" & integer'image(C_ZERO_FLOOR);
    assert C_NEG = -1 report "integer(floor(-0.801)) must be -1" severity error;
    assert C_ZERO_FLOOR = 0 report "integer(floor(0.801)) must be 0" severity error;
    wait;
  end process;
end architecture;
