use std.env.all;

entity aot_report_func_basic is end entity;

architecture tb of aot_report_func_basic is
    function check_value(constant v : integer) return boolean is
    begin
        report "inside check_value" severity note;
        return v > 0;
    end function;
    signal verdict : boolean := false;
begin
    process
    begin
        wait for 1 ns;
        verdict <= check_value(42);
        wait for 1 ns;
        assert verdict = true report "FAIL report func" severity failure;
        report "PASS report func basic";
        std.env.finish;
    end process;
end architecture;
