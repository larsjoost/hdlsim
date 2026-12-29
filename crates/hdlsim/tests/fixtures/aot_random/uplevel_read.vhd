use std.env.all;

entity aot_uplevel_read_basic is end entity;

architecture tb of aot_uplevel_read_basic is
    signal gain_s : integer := 3;
    signal y : integer := 0;

    function scaled(v : integer) return integer is
    begin
        return v * gain_s;
    end function;
begin
    process
    begin
        wait for 1 ns;
        y <= scaled(5);
        wait for 1 ns;
        assert y = 15 report "FAIL uplevel read" severity failure;
        report "PASS uplevel read basic";
        std.env.finish;
    end process;
end architecture;
