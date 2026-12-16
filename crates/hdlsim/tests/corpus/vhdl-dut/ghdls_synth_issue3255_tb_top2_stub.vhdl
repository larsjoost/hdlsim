library ieee;
use ieee.std_logic_1164.all;

entity top2 is
  port (
    led : out std_logic
  );
end entity;

architecture rtl of top2 is
begin
  led <= '1';
end architecture;
