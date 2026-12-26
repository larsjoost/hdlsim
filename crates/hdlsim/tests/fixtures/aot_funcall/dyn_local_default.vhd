-- AOT subset regression: a function with a dynamic-width local — a
-- local whose declared constraint references a defaulted constant
-- formal — called with the default omitted. The interpreter re-folds
-- the local's width on every call (`FuncIr::dyn_locals`); the AOT
-- frame is static, so the subset admits the shape only when the width
-- folds against the formals' declared defaults AND every call site
-- binds the referenced formals with the default value or an equal
-- literal (funcall/dynlocal.rs bakes the folded width into the slot).
--
-- Rule (LRM 1076-1993 §4.3 + §8.6): an interface constant formal with
-- a default expression may be omitted at the call; a local's
-- constraint is evaluated when the subprogram is invoked.

use std.env.all;

entity aot_dyn_local_default is end entity;

architecture tb of aot_dyn_local_default is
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

    -- Delegates with the default omitted (nested-call default binding).
    function edge_marks_delegated return integer is
    begin
        return edge_marks;
    end function;
begin
    process
    begin
        wait for 1 ns;
        verdict <= edge_marks + edge_marks_delegated;
        wait for 1 ns;
        assert verdict = 2
            report "FAIL dyn local default" severity failure;
        report "PASS dyn local default";
        std.env.finish;
    end process;
end architecture;
