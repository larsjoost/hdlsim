library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity aot_rw_mem_dynamic is
end entity;

architecture tb of aot_rw_mem_dynamic is
    type byte_arr_t is array (natural range <>) of unsigned(7 downto 0);
    signal mem : byte_arr_t(0 to 3) := (others => (others => '0'));
    signal widx : natural range 0 to 3 := 0;
    signal ridx : natural range 0 to 3 := 0;
    signal wdata : unsigned(7 downto 0) := x"00";
    signal rdata : unsigned(7 downto 0);
    signal clk : std_ulogic := '0';
begin
    clk <= not clk after 5 ns;
    rdata <= mem(ridx);

    process(clk)
    begin
        if rising_edge(clk) then
            mem(widx) <= wdata;
        end if;
    end process;

    process
    begin
        wait for 1 ns;
        widx <= 0; wdata <= x"11";
        wait for 10 ns;
        widx <= 1; wdata <= x"22";
        wait for 10 ns;
        widx <= 2; wdata <= x"33";
        wait for 10 ns;
        widx <= 3; wdata <= x"44";
        wait for 10 ns;

        ridx <= 0;
        wait for 1 ns;
        assert rdata = x"11" report "FAIL dyn elem 0" severity failure;
        ridx <= 1;
        wait for 1 ns;
        assert rdata = x"22" report "FAIL dyn elem 1" severity failure;
        ridx <= 2;
        wait for 1 ns;
        assert rdata = x"33" report "FAIL dyn elem 2" severity failure;
        ridx <= 3;
        wait for 1 ns;
        assert rdata = x"44" report "FAIL dyn elem 3" severity failure;

        report "PASS rw mem dynamic";
        finish;
    end process;
end architecture;
