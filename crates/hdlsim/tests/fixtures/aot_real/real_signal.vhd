use std.env.all;
entity aot_real_signal_vhdl is end entity;
architecture tb of aot_real_signal_vhdl is
    signal r : real := 1.5;
    signal expected : real := 3.0;
begin
    process
    begin
        r <= r + r;
        wait for 1 ns;
        assert r = expected report "FAIL real signal vhdl" severity failure;
        report "PASS real signal vhdl";
        finish;
    end process;
end architecture;
