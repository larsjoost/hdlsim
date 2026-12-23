use ieee.std_logic_1164.all;
use std.env.all;
entity aot_delayed_target_stateless is end entity;
architecture tb of aot_delayed_target_stateless is
    signal a : std_logic := '0';
    signal s : std_logic_vector(3 downto 0) := "0000";
begin
    process(a)
        variable i : integer := 0;
    begin
        if a = '1' then
            s(i) <= transport '1' after 5 ns;
        else
            s(i) <= transport '0' after 5 ns;
        end if;
    end process;
    process
    begin
        wait for 1 ns;
        a <= '1';
        wait for 6 ns;
        assert s = "0001" report "FAIL stateless target rise" severity failure;
        a <= '0';
        wait for 6 ns;
        assert s = "0000" report "FAIL stateless target fall" severity failure;
        report "PASS delayed target stateless";
        finish;
    end process;
end architecture;
