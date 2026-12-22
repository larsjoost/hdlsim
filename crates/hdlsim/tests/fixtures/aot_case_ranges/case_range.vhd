use std.env.all;
entity aot_case_range is
end entity;
architecture tb of aot_case_range is
begin
    process
        variable sel : integer;
        variable expected : integer;
    begin
        for i in 0 to 4 loop
            case i is
                when 0 => sel := -4; expected := 1;
                when 1 => sel := -2; expected := 4;
                when 2 => sel := 0; expected := 2;
                when 3 => sel := 3; expected := 3;
                when others => sel := 5; expected := 4;
            end case;
            wait for 1 ns;
            case sel is
                when -5 to -3 => assert expected = 1 report "FAIL range negative" severity failure;
                when -2 to 1 => assert expected = 99 report "FAIL range mixed unexpected" severity failure;
                when 0 to 1 => assert expected = 2 report "FAIL range positive" severity failure;
                when 4 downto 2 => assert expected = 3 report "FAIL range descending" severity failure;
                when others => assert expected = 4 report "FAIL range default" severity failure;
            end case;
        end loop;
        report "PASS case range";
        finish;
    end process;
end architecture;
