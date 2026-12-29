library ieee;
use ieee.std_logic_1164.all;

entity aot_image_report is end entity;

architecture tb of aot_image_report is
    type state_t is (idle, running, done);
    signal state : state_t := idle;
    signal flag : boolean := false;
    signal sl : std_logic := '1';
begin
    process
        variable n : integer := 42;
        variable neg : integer := -7;
    begin
        -- integer'image: signed decimal
        report "count=" & integer'image(n);
        report "neg=" & integer'image(neg);
        report "zero=" & integer'image(0);

        -- boolean'image
        report "flag=" & boolean'image(flag);

        -- std_logic'image (wrapped in quotes by the lower)
        report "sl=" & std_logic'image(sl);

        -- enum'image
        report "state=" & state_t'image(state);

        -- plain integer'image without concat
        report integer'image(n);

        -- longer literal concat (exercises the max_syscall_width skip)
        report "expected 10, got " & integer'image(n);

        -- assert with 'image message (condition true, does not fire)
        assert n = 42 report "bad=" & integer'image(n) severity error;

        report "PASS image report";
        wait;
    end process;
end architecture;
