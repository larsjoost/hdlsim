library ieee;
use ieee.std_logic_1164.all;
use work.view04_pkg.all;

entity view04 is
  port (
    clk : in  std_logic;
    rst : in  std_logic;
    b   : inout bus_t
  );
end entity;

architecture rtl of view04 is
begin
  process(clk, rst)
  begin
    if rst = '1' then
      for i in 1 to 2 loop
        b.tx(i).ready <= '0';
        b.tx(i).valid <= '0';
        b.tx(i).data  <= (others => '0');
      end loop;
      b.rx.valid <= '0';
      b.rx.data  <= (others => '0');
      b.rx.ready <= '1';
    elsif rising_edge(clk) then
      b.tx(1).ready <= not b.tx(1).valid;
      b.tx(2).ready <= not b.tx(2).valid;
      if b.tx(1).valid = '1' and b.tx(2).valid = '1' then
        b.rx.valid <= '1';
        b.rx.data  <= b.tx(1).data xor b.tx(2).data;
        b.tx(1).ready <= '0';
        b.tx(2).ready <= '0';
      else
        b.rx.valid <= '0';
        b.tx(1).ready <= '1';
        b.tx(2).ready <= '1';
      end if;
      b.rx.ready <= '1';
    end if;
  end process;
end architecture;
