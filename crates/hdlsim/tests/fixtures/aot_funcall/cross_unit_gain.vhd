-- A function visible through a package use-clause reaches the flat table
-- under more than one name spelling: the declaring unit registers the
-- designator as written, while per-package visibility views register the
-- normalized `#<retty>`-suffixed form. A call must resolve to the one
-- subprogram across those duplicate entries, not reject them as an
-- ambiguous overload.

package gain_base_pkg is
    function gain_factor (width : positive) return real;
end package;

package body gain_base_pkg is
    function gain_factor (width : positive) return real is
        variable acc : real := 1.0;
    begin
        for i in 1 to width - 1 loop
            acc := acc * 1.1;
        end loop;
        return acc;
    end function;
end package body;

package gain_user_pkg is
    use work.gain_base_pkg.all;

    function scaled_gain (width : positive) return real;
end package;

package body gain_user_pkg is
    function scaled_gain (width : positive) return real is
    begin
        return gain_factor(width);
    end function;
end package body;

use std.env.all;
use work.gain_base_pkg.all;
use work.gain_user_pkg.all;

entity aot_cross_unit_gain is end entity;

architecture tb of aot_cross_unit_gain is
    signal direct_v  : real := 0.0;
    signal scaled_v  : real := 0.0;
begin
    process
    begin
        wait for 1 ns;
        direct_v <= gain_factor(5);
        scaled_v <= scaled_gain(5);
        wait for 1 ns;
        -- 4 factors of 1.1: 1.1**4 = 1.4641.
        assert direct_v > 1.46 and direct_v < 1.47
            report "FAIL direct gain" severity failure;
        assert scaled_v > 1.46 and scaled_v < 1.47
            report "FAIL scaled gain" severity failure;
        report "PASS cross unit gain";
        std.env.finish;
    end process;
end architecture;
