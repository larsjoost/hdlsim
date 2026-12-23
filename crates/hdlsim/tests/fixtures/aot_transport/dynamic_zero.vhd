use ieee.std_logic_1164.all;
use std.env.all;
entity aot_delayed_dynamic_zero is end entity;
architecture tb of aot_delayed_dynamic_zero is
    signal s : std_logic_vector(3 downto 0) := "0000";
begin
    process
        variable i : integer := 0;
        variable d : time := 0 ns;
        variable b : std_logic := '1';
    begin
        s(i) <= transport b after d;
        i := 2;
        d := 5 ns;
        b := '0';
        wait for 1 ns;
        assert s = "0001" report "FAIL dynamic zero capture" severity failure;
        report "PASS delayed dynamic zero";
        finish;
    end process;
end architecture;
