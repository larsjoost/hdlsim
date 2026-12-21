-- EXPECTED-RED bug spec: a field assignment into an element of an
-- array-of-records VARIABLE at a RUNTIME index must take effect.
--
-- Rule (IEEE 1076-1993 8.5 / 1076-2008 10.5, variable assignment): the
-- target of a variable assignment may be an indexed element whose index
-- is any expression of the index subtype (not necessarily locally
-- static), and a selected field of such an element. The assignment
-- updates the variable immediately; the next read of the same location
-- returns the stored value.
--
-- Reference (Questa 2021.4, vcom + vsim -c "run 100ns; quit -f", fresh
-- dir): R1 runtime-index field write = 17, R2 static-index field write
-- = 18, R3 runtime-index whole-element write = 19, R4 whole variable
-- copy to signal readback = 17, R5 whole + subelement merge = {filled,
-- loc 0, span 1}, PASS marker, exit 0, 0 errors.
--
-- hdlsim today: R1 reads 0 — the field write into tbl_v(idx_v) is
-- dropped and the location keeps its default. R2 (static index) and R3
-- (whole-element write) pass, so the defect is specific to a field
-- select through a runtime index on a composite VARIABLE.
--
-- Downstream shape seen in vendor-style testbenches: a clocked
-- bookkeeping process maintains an allocation table variable with
-- tbl_v(idx).location := ptr updates, whole-copies it to a signal for
-- the checker; the checker then reads allocated = false for every
-- entry and reports a location mismatch on every frame.
library ieee;
use ieee.std_logic_1164.all;

entity arr_var_field_rt_idx_tb is
end entity arr_var_field_rt_idx_tb;

architecture sim of arr_var_field_rt_idx_tb is

  type cell_t is record
    filled : boolean;
    loc    : natural range 0 to 63;
    span   : natural range 0 to 63;
  end record;

  type table_t is array (0 to 3) of cell_t;

  constant c_zero : cell_t := (filled => false, loc => 0, span => 0);

  signal pub_s  : table_t := (others => c_zero);
  signal note_s : cell_t  := c_zero;
  signal done_s  : boolean := false;
  signal pfail_s : boolean := false;  -- probe-process findings (settled before check runs)

begin

  probe : process
    variable tbl_v : table_t := (others => c_zero);
    variable idx_v : natural range 0 to 3;
    variable one_v : cell_t;
  begin
    -- R1: field write through a runtime index
    idx_v := 2;
    tbl_v(idx_v).filled := true;
    tbl_v(idx_v).loc    := 17;
    tbl_v(idx_v).span   := 1;
    if not tbl_v(idx_v).filled or tbl_v(idx_v).loc /= 17 then
      pfail_s <= true;
      report "R1 runtime-index field write lost, loc=" &
             integer'image(tbl_v(idx_v).loc) severity error;
    else
      report "R1 runtime-index field write = " & integer'image(tbl_v(idx_v).loc);
    end if;

    -- R2: same write through a static index must keep working
    tbl_v(1).filled := true;
    tbl_v(1).loc    := 18;
    if not tbl_v(1).filled or tbl_v(1).loc /= 18 then
      pfail_s <= true;
      report "R2 static-index field write lost" severity error;
    else
      report "R2 static-index field write = " & integer'image(tbl_v(1).loc);
    end if;

    -- R3: whole-element write through a runtime index
    idx_v := 3;
    tbl_v(idx_v) := (filled => true, loc => 19, span => 3);
    if not tbl_v(idx_v).filled or tbl_v(idx_v).loc /= 19 then
      pfail_s <= true;
      report "R3 runtime-index whole-element write lost" severity error;
    else
      report "R3 runtime-index whole-element write = " & integer'image(tbl_v(idx_v).loc);
    end if;

    -- R4: whole copy of the variable to a signal, read back in checker
    pub_s <= tbl_v;

    -- R5: whole-record assign from a variable element, then a field
    -- assign of one subelement; the rest must survive (subelement
    -- driver merge)
    idx_v := 2;
    note_s <= tbl_v(idx_v);
    note_s.loc <= 0;
    one_v := tbl_v(idx_v);
    if not one_v.filled or one_v.loc /= 17 then
      pfail_s <= true;
      report "R5 source element lost before merge, loc=" &
             integer'image(one_v.loc) severity error;
    end if;

    wait for 1 ns;
    done_s <= true;
    wait;
  end process probe;

  check : process
    variable bad_v : boolean := false;  -- verdict: variables update immediately
  begin
    wait until done_s;
    -- R4 readback of the whole copy
    if not pub_s(2).filled or pub_s(2).loc /= 17 then
      bad_v := true;
      report "R4 whole variable copy to signal lost, loc=" &
             integer'image(pub_s(2).loc) severity error;
    else
      report "R4 whole variable copy to signal = " & integer'image(pub_s(2).loc);
    end if;
    -- R5 merge: filled/span from the whole assign, loc forced by the field assign
    if not note_s.filled or note_s.loc /= 0 or note_s.span /= 1 then
      bad_v := true;
      report "R5 whole + subelement merge broken, filled=" & boolean'image(note_s.filled) &
             ", loc=" & integer'image(note_s.loc) & ", span=" & integer'image(note_s.span)
        severity error;
    else
      report "R5 whole + subelement merge = " & integer'image(note_s.loc) &
             "/" & integer'image(note_s.span);
    end if;
    if pfail_s or bad_v then
      report "FAIL: vhdl array-of-records variable field stores" severity error;
    else
      report "PASS: vhdl array-of-records variable field stores";
    end if;
    wait;
  end process check;

end architecture sim;
