use ieee.std_logic_1164.all;
entity aot_case_arith_choice is
end entity;
architecture tb of aot_case_arith_choice is
    signal n : integer;
    signal y : integer;
begin
    n <= 4;
    process(n)
    begin
        case? n is
            when 2 + 2 => y <= 1;
            when others => y <= 2;
        end case?;
    end process;
    process
    begin
        wait for 1 ns;
        assert y = 1 report "FAIL case arith choice" severity failure;
        report "PASS case arith choice";
        finish;
    end process;
end architecture;
