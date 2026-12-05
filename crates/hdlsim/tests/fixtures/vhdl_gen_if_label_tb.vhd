library ieee;
use ieee.std_logic_1164.all;

-- Mimics the design's shape: an architecture that instantiates a
-- sub-entity whose port actual is a function call (lowering to a bridge
-- assign on the instance path), itself instantiated twice with the same
-- label — once at architecture level, once inside a taken if-generate.
entity inner is
  port ( x : in integer; y : out integer );
end entity;

architecture rtl of inner is
begin
  y <= x;
end architecture;

library ieee;
use ieee.std_logic_1164.all;

entity mid is
  port ( x : in integer; y : out integer );
end entity;

architecture rtl of mid is
  function f2(c : integer) return integer is
  begin
    return c + 1000;
  end function;

  signal inner_x : integer := 0;
begin
  u_inner : entity work.inner port map ( x => f2(x), y => y );
end architecture;

library ieee;
use ieee.std_logic_1164.all;

entity tb is
end entity;

architecture sim of tb is
  constant C_EN : boolean := true;

  function f1(c : integer) return integer is
  begin
    return c * 2;
  end function;

  signal drv : integer := 3;
  signal top_y : integer := 0;
  signal gen_y : integer := 0;
begin
  u_mid : entity work.mid port map ( x => f1(drv), y => top_y );

  gblk : if C_EN generate
    u_mid : entity work.mid port map ( x => f1(drv) + 100, y => gen_y );
  end generate;

  process
  begin
    wait for 1 ns;
    report "top=" & integer'image(top_y) & " gen=" & integer'image(gen_y);
    assert top_y = 1006 report "top-level instance collapsed with the generate branch" severity error;
    assert gen_y = 1106 report "generate-branch instance collapsed with the top level" severity error;
    wait;
  end process;
end architecture;
