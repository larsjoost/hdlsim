use ieee.std_logic_1164.all;
use std.env.all;
entity aot_delayed_clamp is end entity;
architecture tb of aot_delayed_clamp is
    signal s : std_logic_vector(3 downto 0) := "0000";
begin
    process
        variable hi : integer := 6;
        variable lo : integer := 2;
        variable v : std_logic_vector(3 downto 0) := "1111";
    begin
        s(hi downto lo) <= transport v after 5 ns;
        wait for 6 ns;
        assert s = "1100" report "FAIL delayed partial clamp" severity failure;
        hi := 6;
        lo := 6;
        s(hi downto lo) <= transport v after 5 ns;
        wait for 6 ns;
        assert s = "1100" report "FAIL delayed out of range drop" severity failure;
        hi := -1;
        lo := -1;
        s(hi downto lo) <= transport v after 5 ns;
        wait for 6 ns;
        assert s = "1100" report "FAIL delayed negative drop" severity failure;
        report "PASS delayed clamp";
        finish;
    end process;
end architecture;
