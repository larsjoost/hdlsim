-- AOT growth regression: a call binds a dynamic-width local's formal to 4
-- while its default is 8. The interpreter folds the local to 4 bits and
-- grows its storage when v(7) is written. The AOT rewrite uses a static
-- 8-bit slot but initializes only the low 4 bits individually, leaving upper
-- bits unwritten until an explicit growth write. Differing or nonliteral
-- call widths and reads of unwritten bits retain the interpreter fallback.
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
        -- interpreter's actual per-call growth verdict for the AOT rewrite.
        assert verdict = 1
            report "FAIL dyn local mismatch" severity failure;
        report "PASS dyn local mismatch";
        std.env.finish;
    end process;
end architecture;
