use std.env.all;
entity aot_case_range_fallback is
end entity;
architecture tb of aot_case_range_fallback is
begin
    process
        variable sel : integer := 0;
    begin
        wait for 1 ns;
        case sel is
            when 0 => report "PASS case range fallback";
            when 1 to 2 => report "FAIL case range fallback";
            when others => report "FAIL case range fallback default";
        end case;
        finish;
    end process;
end architecture;
