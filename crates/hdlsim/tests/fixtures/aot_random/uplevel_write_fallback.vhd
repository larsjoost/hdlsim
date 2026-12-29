use std.env.all;

entity aot_uplevel_write_fallback is end entity;

architecture tb of aot_uplevel_write_fallback is
    signal gain_s : integer := 3;
    signal y : integer := 0;

    function scaled(v : integer) return integer is
    begin
        gain_s <= 5;
        return v * gain_s;
    end function;
begin
    process
    begin
        wait for 1 ns;
        y <= scaled(5);
        wait for 1 ns;
        report "PASS uplevel write fallback";
        std.env.finish;
    end process;
end architecture;
