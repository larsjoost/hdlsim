use ieee.std_logic_1164.all;
use std.env.all;
entity aot_delayed_dynamic_bit is end entity;
architecture tb of aot_delayed_dynamic_bit is
    signal s : std_logic_vector(3 downto 0) := "0000";
begin
    process
        variable i : integer := 0;
        variable d : time := 5 ns;
        variable b : std_logic := '1';
    begin
        s(i) <= transport b after d;
        i := 2;
        d := 10 ns;
        b := '0';
        wait for 6 ns;
        assert s = "0001" report "FAIL dynamic bit capture" severity failure;
        report "PASS delayed dynamic bit";
        finish;
    end process;
end architecture;
