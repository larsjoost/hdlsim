library ieee;
use ieee.std_logic_1164.all;
use std.env.all;

entity aot_4state_fragment is end entity;

architecture tb of aot_4state_fragment is
    signal a : std_logic_vector(3 downto 0);
    signal b : std_logic_vector(3 downto 0);
    signal y : std_logic_vector(3 downto 0);
    signal z : std_logic_vector(3 downto 0);
begin
    process
    begin
        a <= "1010";
        b <= "0110";
        wait for 1 ns;
        y <= a and b;
        z <= not a or b;
        wait for 1 ns;
        assert y = "0010" report "FAIL y" severity failure;
        assert z = "0111" report "FAIL z" severity failure;
        report "PASS 4state fragment";
        finish;
    end process;
end architecture;
