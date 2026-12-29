-- A static call-graph cycle between two package-body functions whose
-- back edge is guarded false on every reachable path is legal VHDL:
-- both designators are declared in the package spec, so they are
-- mutually visible in the body, and no dynamic recursion occurs (the
-- entry call binds deep=false, so step_cost is never reached). The AOT
-- funcall subset must admit such a cycle instead of re-entering the
-- in-progress callee check and rejecting it.
--
-- Current wrong output (AOT): the capability walk rejects the guarded
-- back edge with "no resolvable callee 'total_cost' (ambiguous or
-- missing)" — the callee exists and is unambiguous; the recursion
-- guard misattributes the cause to ambiguity.

package cycle_pkg is
    function step_cost (deep : boolean; width : positive := 8) return natural;
    function total_cost (deep : boolean := false; width : positive := 8) return natural;
end package;

package body cycle_pkg is
    -- Only reached when deep: the back edge to total_cost below is
    -- statically present but dynamically unreachable from the tb.
    function step_cost (deep : boolean; width : positive := 8) return natural is
    begin
        if not deep then
            return total_cost(deep, width);
        end if;
        return 4;
    end function;

    function total_cost (deep : boolean := false; width : positive := 8) return natural is
        variable acc : natural;
    begin
        if deep then
            acc := step_cost(deep, width) + 2;
        else
            acc := width + 1;
        end if;
        return acc;
    end function;
end package body;

use std.env.all;
use work.cycle_pkg.all;

entity aot_cycle_dead_backedge is end entity;

architecture tb of aot_cycle_dead_backedge is
    signal cost_s    : natural;
    signal default_s : natural;
begin
    process
    begin
        wait for 1 ns;
        cost_s    <= total_cost(false, 8);
        default_s <= total_cost; -- omitted formals take declared defaults
        wait for 1 ns;
        assert cost_s = 9 report "FAIL cost" severity failure;
        assert default_s = 9 report "FAIL default" severity failure;
        report "PASS cycle dead backedge";
        std.env.finish;
    end process;
end architecture;
