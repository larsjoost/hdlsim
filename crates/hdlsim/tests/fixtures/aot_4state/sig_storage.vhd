library ieee;
use ieee.std_logic_1164.all;
use std.env.all;

entity aot_4state_sig_storage is end entity;

architecture tb of aot_4state_sig_storage is
    signal with_init : std_logic := '0';
    signal no_init : std_logic;
    signal vec_init : std_logic_vector(3 downto 0) := "0101";
    signal vec_no_init : std_logic_vector(3 downto 0);
begin
    process
    begin
        no_init <= '1';
        vec_no_init <= "1010";
        wait for 1 ns;
        assert no_init = '1' report "FAIL no_init" severity failure;
        assert vec_no_init = "1010" report "FAIL vec_no_init" severity failure;
        assert with_init = '0' report "FAIL with_init" severity failure;
        assert vec_init = "0101" report "FAIL vec_init" severity failure;
        report "PASS 4state sig storage";
        finish;
    end process;
end architecture;
