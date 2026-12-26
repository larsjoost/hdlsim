use std.env.all;
entity aot_case_range_meta_fallback is
end entity;
architecture tb of aot_case_range_meta_fallback is
begin
    process
        variable sel : std_ulogic := 'X';
    begin
        wait for 1 ns;
        case sel is
            when '0' to '1' =>
                report "FAIL case range meta fallback range";
            when 'X' =>
                report "PASS case range meta fallback";
            when others =>
                report "FAIL case range meta fallback default";
        end case;
        finish;
    end process;
end architecture;
