-- Probe: unconstrained port adopts the actual's bounds; the architecture
-- uses vec'range — must be 3 downto 1, and reads back the right bits.
library ieee;
use ieee.std_logic_1164.all;

entity pass_through is
  port (
    din  : in  std_logic_vector;
    dout : out std_logic_vector
  );
end entity;

library ieee;
use ieee.std_logic_1164.all;
architecture rtl of pass_through is
begin
  g : for i in din'range generate
    dout(i) <= din(i);
  end generate;
end architecture;

entity tb_portrange is
end entity;

library ieee;
use ieee.std_logic_1164.all;
architecture a of tb_portrange is
  signal a3 : std_logic_vector(3 downto 1) := "101";
  signal y3 : std_logic_vector(3 downto 1);
begin
  u : entity work.pass_through port map (din => a3, dout => y3);
  main : process
  begin
    wait for 1 ns;
    report "L=" & integer'image(y3'low) & " H=" & integer'image(y3'high);
    report "V=" & std_logic'image(y3(3)) & std_logic'image(y3(2)) & std_logic'image(y3(1));
    wait;
  end process;
end architecture;
