library ieee;
use ieee.std_logic_1164.all;

entity ent2 is
  port (
    clk           : in  std_logic;
    write_enable  : in  std_logic;
    active_way    : in  natural range 0 to 3;
    write_address : in  natural range 0 to 255;
    input         : in  std_logic;
    read_address  : in  natural range 0 to 255;
    outputs       : out std_logic
  );
end entity;

architecture rtl of ent2 is
  type mem_t is array(0 to 255) of std_logic;
  signal mem : mem_t := (others => '0');
begin
  process(clk)
  begin
    if rising_edge(clk) then
      if write_enable = '1' then
        mem(write_address) <= input;
      end if;
    end if;
  end process;
  outputs <= mem(read_address);
end architecture;
