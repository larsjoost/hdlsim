use std.env.all;
entity aot_tostring_enum_fallback is end entity;
architecture tb of aot_tostring_enum_fallback is
    type state_t is (idle, run);
    signal s : state_t := idle;
begin
    process
    begin
        wait for 1 ns;
        s <= run;
        wait for 1 ns;
        assert state_t'image(s) = "run" report "FAIL enum image" severity failure;
        report "state=" & state_t'image(s);
        report "PASS tostring enum fallback";
        finish;
    end process;
end architecture;
