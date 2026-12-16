library ieee;
use ieee.std_logic_1164.all;
use work.view03_pkg.all;

entity view03 is
  port (
    clk : in  std_logic;
    rst : in  std_logic;
    b   : inout bidir_t
  );
end entity;

architecture rtl of view03 is
begin
  process(clk, rst)
  begin
    if rst = '1' then
      b.tx.valid <= '0';
      b.tx.data  <= (others => '0');
      b.rx.ready <= '1';
    elsif rising_edge(clk) then
      if b.rx.valid = '1' then
        b.tx.valid <= '1';
        b.tx.data  <= (b.rx.data(0) & b.rx.data(1) & b.rx.data(2) & b.rx.data(3) &
                       b.rx.data(4) & b.rx.data(5) & b.rx.data(6) & b.rx.data(7));
      else
        b.tx.valid <= '0';
      end if;
      b.rx.ready <= '1';
    end if;
  end process;
end architecture;
