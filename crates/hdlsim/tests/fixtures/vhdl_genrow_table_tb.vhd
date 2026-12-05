-- Regression fixture: named-choice constant tables over an unconstrained
-- index subtype fold from their choice extent, and a CONST'range index
-- constraint resolves against the constant's recorded shape. Pre-fix, the
-- 2-D named table folded to all zeros (the generic path dropped named
-- rows without a textual decl constraint), the row select addressed with
-- a 0-based low bound (row `4` of a `2 to N` table read row `4 - 2 + 2`
-- of the packed flat value), and `CONST'range` in a signal constraint
-- resolved to width 1 (every write past bit 0 dropped).
library ieee;
use ieee.std_logic_1164.all;

entity genrow_table_tb is
end entity;

architecture sim of genrow_table_tb is
  constant CELL_N : positive := 4;
  type cell_t is array (0 to CELL_N - 1) of natural;
  subtype row_idx_t is integer range 2 to integer'high;
  type table_t is array (row_idx_t range <>) of cell_t;
  constant TABLE : table_t := (
    2 => (0, 0, 2, 1),
    3 => (0, 0, 3, 2),
    4 => (0, 0, 8, 3),
    5 => (0, 0, 5, 3)
  );
  -- 1-D named table over an unconstrained type: bounds come from the
  -- choices (2 to 6), `others` fills the gaps.
  type n_arr_t is array (integer range <>) of natural;
  constant SPARSE : n_arr_t := (2 => 4, 6 => 9, others => 0);
  -- Row select into a constant (the generate's per-instance shape).
  constant ROW4 : cell_t := TABLE(4);
  constant ROW5 : cell_t := TABLE(5);
  signal taps : std_ulogic_vector(ROW4'range);
  signal q : std_ulogic_vector(7 downto 0) := "10000011";
begin
  gen : for i in ROW4'range generate
    process (q)
      constant tap : natural := ROW4(i);
    begin
      if (tap = 0) then
        taps(i) <= '0';
      else
        taps(i) <= q(tap - 1);
      end if;
    end process;
  end generate;
  main : process
  begin
    wait for 1 ns;
    report "ROW=" & natural'image(ROW4(2)) & "," & natural'image(ROW5(3))
      & " SPARSE=" & natural'image(SPARSE(2)) & "," & natural'image(SPARSE(6))
      & "," & natural'image(SPARSE(4));
    report "TAPS=" & to_string(taps);
    wait;
  end process;
end architecture;
