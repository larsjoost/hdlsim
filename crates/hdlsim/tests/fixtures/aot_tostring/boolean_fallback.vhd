use std.env.all;
entity aot_tostring_boolean_fallback is end entity;
architecture tb of aot_tostring_boolean_fallback is
    signal b : boolean := false;
begin
    process
    begin
        wait for 1 ns;
        b <= true;
        wait for 1 ns;
        assert boolean'image(b) = "true" report "FAIL boolean image" severity failure;
        report "bool=" & boolean'image(b);
        report "PASS tostring boolean fallback";
        finish;
    end process;
end architecture;
