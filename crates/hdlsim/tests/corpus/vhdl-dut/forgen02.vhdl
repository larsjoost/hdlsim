library ieee;
use ieee.std_logic_1164.all;

entity forgen02 is
  port (
    a : out std_logic_vector(7 downto 0)
  );
end entity;

architecture rtl of forgen02 is
begin
  a <= x"00";
end architecture;
