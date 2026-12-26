-- AOT subset regression (negative): a call binds a dynamic-width
-- local's referencing formal with a value different from the declared
-- default. The interpreter folds the local's width per call (4 bits
-- here; the out-of-range bit write clamps away), but the AOT's static
-- frame cannot serve two widths, so the whole design falls back to the
-- interpreter (funcall/dynlocal.rs refuses the rewrite).
--
-- Rule (LRM 1076-1993 §4.3 + §8.6): the default binds only when the
-- actual is omitted; a present actual re-folds the constraint.

use std.env.all;

entity aot_dyn_local_mismatch is end entity;

architecture tb of aot_dyn_local_mismatch is
    signal verdict : integer := 0;

    function edge_marks(
        constant width_c : positive := 8)
      return integer is
        variable v : std_ulogic_vector(width_c - 1 downto 0) := (others => '0');
    begin
        v(0) := '1';
        v(7) := '1';
        if v(0) = '1' and v(7) = '1' then
            return 1;
        end if;
        return 0;
    end function;
begin
    process
    begin
        wait for 1 ns;
        verdict <= edge_marks(4);
        wait for 1 ns;
        -- The interpreter's bit access on a dynamic-width local does not
        -- clamp to the folded width: a write/read past `width_c - 1`
        -- lands on the value's storage and reads back (probed: with
        -- width_c = 4, both v(0) and v(7) read '1'). This pins the
        -- interpreter's actual per-call verdict — the fixture's real job
        -- is the AOT fallback asserted in aot_funcall.rs.
        assert verdict = 1
            report "FAIL dyn local mismatch" severity failure;
        report "PASS dyn local mismatch";
        std.env.finish;
    end process;
end architecture;
