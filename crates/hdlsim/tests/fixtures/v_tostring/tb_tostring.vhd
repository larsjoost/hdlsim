-- Probe: VHDL-2008 to_string / to_hstring on std_logic_vector.
library ieee;
use ieee.std_logic_1164.all;

entity tb_tostring is
end entity;

architecture a of tb_tostring is
  signal v : std_logic_vector(7 downto 0) := x"AB";
begin
  main : process
  begin
    report "BIN=" & to_string(v);
    report "HEX=" & to_hstring(v);
    wait;
  end process;
end architecture;
