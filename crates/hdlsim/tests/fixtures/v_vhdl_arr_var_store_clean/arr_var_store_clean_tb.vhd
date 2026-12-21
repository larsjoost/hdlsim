-- CLEAN-PIN companion to the arr_var_field_rt_idx / arr_var_bookkeeping
-- bug specs: neighboring composite-store shapes that already behave per
-- LRM and MUST STAY GREEN when the runtime-index field-write defect is
-- fixed. If any row here goes red, the fix overreached.
--
-- Rule (IEEE 1076-1993 8.5 / 1076-2008 10.5): variable assignment into
-- a record variable's selected field, into a whole array element
-- (static or runtime index), whole-copy of an array-of-records variable
-- to a signal, literal record aggregates to signals, a subelement
-- assign merging with a preceding whole assign, and reads of
-- pre-initialized array-of-records signals all store and read back the
-- assigned value.
--
-- Reference (Questa 2021.4, vcom + vsim -c "run 100ns; quit -f", fresh
-- dir): every row reports its stored value, `PASS: vhdl composite
-- variable store neighbors`, exit 0, 0 errors.
--
-- hdlsim today: all rows pass.
library ieee;
use ieee.std_logic_1164.all;

entity arr_var_store_clean_tb is
end entity arr_var_store_clean_tb;

architecture sim of arr_var_store_clean_tb is

  type cell_t is record
    filled : boolean;
    loc    : natural range 0 to 63;
    span   : natural range 0 to 63;
  end record;

  type table_t is array (0 to 3) of cell_t;
  type nums_t is array (0 to 2) of natural;

  constant c_zero : cell_t := (filled => false, loc => 0, span => 0);

  signal pub_s   : table_t := (others => c_zero);
  signal one_s   : cell_t  := c_zero;
  signal lit_s   : cell_t  := c_zero;
  signal seed_s  : table_t := ((filled => true, loc => 11, span => 1),
                               (filled => true, loc => 22, span => 2),
                               c_zero, c_zero);
  signal nums_s  : nums_t := (0, 0, 0);
  signal done_s  : boolean := false;
  signal pfail_s : boolean := false;  -- probe-process findings (settled before check runs)

begin

  probe : process
    variable tbl_v : table_t := (others => c_zero);
    variable one_v : cell_t;
    variable idx_v : natural range 0 to 3;
    variable nums_v : nums_t;
  begin
    -- C1: field write into a plain record variable
    one_v := c_zero;
    one_v.filled := true;
    one_v.loc := 41;
    if not one_v.filled or one_v.loc /= 41 then
      pfail_s <= true;
      report "C1 record variable field write lost" severity error;
    else
      report "C1 record variable field write = " & integer'image(one_v.loc);
    end if;

    -- C2: static-index field write into an array-of-records variable
    tbl_v(1).filled := true;
    tbl_v(1).loc := 42;
    if not tbl_v(1).filled or tbl_v(1).loc /= 42 then
      pfail_s <= true;
      report "C2 static-index field write lost" severity error;
    else
      report "C2 static-index field write = " & integer'image(tbl_v(1).loc);
    end if;

    -- C3: whole-element write, runtime index
    idx_v := 2;
    tbl_v(idx_v) := (filled => true, loc => 43, span => 2);
    if not tbl_v(idx_v).filled or tbl_v(idx_v).loc /= 43 then
      pfail_s <= true;
      report "C3 runtime-index whole-element write lost" severity error;
    else
      report "C3 runtime-index whole-element write = " & integer'image(tbl_v(idx_v).loc);
    end if;

    -- C4: runtime-index whole-element read of a variable
    one_v := tbl_v(idx_v);
    if not one_v.filled or one_v.loc /= 43 then
      pfail_s <= true;
      report "C4 runtime-index element read lost" severity error;
    else
      report "C4 runtime-index element read = " & integer'image(one_v.loc);
    end if;

    -- C5: whole copy of an array-of-records variable to a signal
    pub_s <= tbl_v;

    -- C6: literal aggregate to a record signal
    lit_s <= (filled => true, loc => 44, span => 4);

    -- C7: scalar-element array variable -> signal
    nums_v := (4, 5, 6);
    nums_s <= nums_v;

    -- C8: whole + subelement merge on a literal store
    lit_s.span <= 9;

    wait for 1 ns;
    done_s <= true;
    wait;
  end process probe;

  check : process
    variable bad_v : boolean := false;  -- verdict: variables update immediately
  begin
    wait until done_s;
    -- C5 readback
    if not pub_s(1).filled or pub_s(1).loc /= 42 then
      bad_v := true;
      report "C5 whole variable copy to signal lost" severity error;
    else
      report "C5 whole variable copy to signal = " & integer'image(pub_s(1).loc);
    end if;
    -- C6/C8 readback: literal store with the span subelement overridden
    if not lit_s.filled or lit_s.loc /= 44 or lit_s.span /= 9 then
      bad_v := true;
      report "C6/C8 literal store or merge lost, loc=" & integer'image(lit_s.loc) &
             ", span=" & integer'image(lit_s.span) severity error;
    else
      report "C6/C8 literal store + merge = " & integer'image(lit_s.loc) &
             "/" & integer'image(lit_s.span);
    end if;
    -- C7 readback
    if nums_s /= (4, 5, 6) then
      bad_v := true;
      report "C7 array-of-scalar variable copy lost" severity error;
    else
      report "C7 array-of-scalar variable copy = 4,5,6";
    end if;
    -- C9: pre-initialized array-of-records signal read
    if not seed_s(0).filled or seed_s(0).loc /= 11 or
       not seed_s(1).filled or seed_s(1).loc /= 22 then
      bad_v := true;
      report "C9 pre-initialized table read lost" severity error;
    else
      report "C9 pre-initialized table read = 11,22";
    end if;
    if pfail_s or bad_v then
      report "FAIL: vhdl composite variable store neighbors" severity error;
    else
      report "PASS: vhdl composite variable store neighbors";
    end if;
    wait;
  end process check;

end architecture sim;
