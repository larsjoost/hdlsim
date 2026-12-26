use std.env.all;
entity aot_case_range_mixed is
end entity;
architecture tb of aot_case_range_mixed is
begin
    process
        variable sel : integer;
    begin
        for i in 0 to 5 loop
            sel := i;
            case sel is
                when 0 | 2 =>
                    assert i = 0 or i = 2 report "FAIL mixed plain priority" severity failure;
                when 1 to 2 =>
                    assert i = 1 report "FAIL mixed range" severity failure;
                when 3 | 4 =>
                    assert i = 3 or i = 4 report "FAIL mixed plain multiple" severity failure;
                when others =>
                    assert i = 5 report "FAIL mixed default" severity failure;
            end case;
            wait for 1 ns;
        end loop;
        report "PASS case range mixed";
        finish;
    end process;
end architecture;
