use ieee.std_logic_1164.all;
use std.env.all;
entity aot_case_wild_vhdl is
end entity;
architecture tb of aot_case_wild_vhdl is
begin
    process
        variable sel : std_logic_vector(3 downto 0);
        variable expected : integer;
    begin
        for i in 0 to 2 loop
            case i is
                when 0 => sel := "1000"; expected := 1;
                when 1 => sel := "0100"; expected := 2;
                when others => sel := "0010"; expected := 3;
            end case;
            wait for 1 ns;
            case? sel is
                when "1---" => assert expected = 1 report "FAIL vhdl wild first" severity failure;
                when "01--" => assert expected = 2 report "FAIL vhdl wild second" severity failure;
                when others => assert expected = 3 report "FAIL vhdl wild default" severity failure;
            end case?;
        end loop;
        report "PASS case wild vhdl";
        finish;
    end process;
end architecture;
