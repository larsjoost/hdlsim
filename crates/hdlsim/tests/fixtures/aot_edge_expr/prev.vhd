library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;
entity aot_edge_prev is end entity;
architecture tb of aot_edge_prev is
    signal v : unsigned(3 downto 0) := x"0";
begin
    process(v)
        variable old : unsigned(3 downto 0);
    begin
        old := v'last_value;
        if v /= old then
            case old is
                when x"0" => assert v = x"5" report "FAIL first prev" severity failure;
                when x"5" => assert v = x"3" report "FAIL second prev" severity failure;
                when others => assert false report "FAIL unexpected prev" severity failure;
            end case;
        end if;
    end process;
    process
    begin
        wait for 1 ns;
        v <= x"5";
        wait for 1 ns;
        v <= x"3";
        wait for 1 ns;
        report "PASS edge prev";
        finish;
    end process;
end architecture;
