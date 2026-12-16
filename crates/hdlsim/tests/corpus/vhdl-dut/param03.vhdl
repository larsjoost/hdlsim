library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity param03 is
  port (
    add : in  std_logic_vector(3 downto 0);
    res : out std_logic_vector(3 downto 0)
  );
end entity;

architecture rtl of param03 is
begin
  res <= std_logic_vector(unsigned(add) + 11);
end architecture;
