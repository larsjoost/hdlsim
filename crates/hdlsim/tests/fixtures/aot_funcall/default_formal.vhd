-- AOT subset regression: a function whose second formal carries an
-- interface default, called both with the default omitted and with it
-- passed. The interpreter binds omitted trailing actuals from the
-- formals' recorded defaults (`FuncIr::defaults`, resized to the slot);
-- the AOT call site seeds the default bits masked to the same width.
--
-- Rule (LRM 1076-1993 §4.3): an interface constant formal with a
-- default expression may be omitted at the call; the subprogram then
-- sees the default value.

use std.env.all;

entity aot_default_formal is end entity;

architecture tb of aot_default_formal is
    signal sum_i : integer := 0;

    -- Two formals, the second defaulted: a 1-actual call resolves to it
    -- only through the defaults tier of overload resolution.
    function scaled(
        arg    : integer;
        constant factor : integer := 4)
      return integer is
    begin
        return arg * factor;
    end function;

    -- Delegates with the default omitted (nested-call default binding).
    function scaled_delegated(arg : integer) return integer is
    begin
        return scaled(arg);
    end function;
begin
    process
    begin
        wait for 1 ns;
        sum_i <= scaled(3) + scaled(3, 10) + scaled_delegated(5);
        wait for 1 ns;
        assert sum_i = 62
            report "FAIL default formal" severity failure;
        report "PASS default formal";
        std.env.finish;
    end process;
end architecture;
