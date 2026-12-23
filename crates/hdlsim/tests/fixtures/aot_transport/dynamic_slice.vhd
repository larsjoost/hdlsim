use ieee.std_logic_1164.all;
use std.env.all;
entity aot_delayed_dynamic_slice is end entity;
architecture tb of aot_delayed_dynamic_slice is
    signal s : std_logic_vector(3 downto 0) := "0000";
begin
    process
        variable hi : integer := 1;
        variable lo : integer := 0;
        variable d : time := 5 ns;
        variable v : std_logic_vector(1 downto 0) := "10";
    begin
        s(hi downto lo) <= transport v after d;
        hi := 3;
        lo := 2;
        d := 10 ns;
        v := "01";
        wait for 6 ns;
        assert s = "0010" report "FAIL dynamic slice capture" severity failure;
        report "PASS delayed dynamic slice";
        finish;
    end process;
end architecture;
