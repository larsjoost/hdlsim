library ieee;
use ieee.std_logic_1164.all;

entity comp06 is
  port (
    v : in  std_logic_vector(7 downto 0);
    r : out std_logic_vector(7 downto 0)
  );
end entity;

architecture rtl of comp06 is
begin
  r <= x"0c" when v = x"0f" else
       x"70" when v = x"f0" else
       (others => '0');
end architecture;
