use std.env.all;
entity aot_uplevel_write_nested is end entity;
architecture tb of aot_uplevel_write_nested is
    signal gain_s : integer := 3;
    signal y : integer := 0;
    signal z : integer := 0;
    function inner return integer is
    begin
        return gain_s;
    end function;
    function outer(v : integer) return integer is
    begin
        gain_s <= 5;
        return v + inner();
    end function;
    function inner_write return integer is
    begin
        gain_s <= 7;
        return gain_s;
    end function;
    function outer_isolated return integer is
    begin
        return inner_write() + gain_s;
    end function;
begin
    process
    begin
        wait for 1 ns;
        y <= outer(2);
        wait for 1 ns;
        assert y = 5 report "FAIL nested uplevel read" severity failure;
        assert gain_s = 3 report "FAIL nested uplevel flat write" severity failure;
        z <= outer_isolated();
        wait for 1 ns;
        assert z = 10 report "FAIL nested uplevel frame isolation" severity failure;
        assert gain_s = 3 report "FAIL nested uplevel isolated flat write" severity failure;
        report "PASS uplevel write nested";
        finish;
    end process;
end architecture;
