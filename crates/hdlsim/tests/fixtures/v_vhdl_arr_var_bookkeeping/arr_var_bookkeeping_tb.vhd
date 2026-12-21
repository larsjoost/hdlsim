-- EXPECTED-RED bug spec: a clocked bookkeeping process that maintains an
-- array-of-records table VARIABLE with runtime-index field writes, then
-- whole-copies it to a SIGNAL for another process, must publish every
-- entry.
--
-- Rule (IEEE 1076-1993 8.5 / 1076-2008 10.5): variable assignments into
-- an indexed element's selected field take effect immediately, so the
-- whole-variable copy to the signal observes them (1076-1993 8.4 /
-- 1076-2008 10.4 signal assignment). A checker process reading
-- tbl_s(idx).filled after the copy must see the stored entry.
--
-- Reference (Questa 2021.4, vcom -2008 + vsim -c "run 100ns; quit -f",
-- fresh dir): 8 frames allocated, every frame verified, `PASS: vhdl
-- array-of-records table bookkeeping`, exit 0, 0 errors.
--
-- hdlsim today: the runtime-index field writes are dropped, the table
-- signal reads all-default, and every frame reports "entry not
-- retained" — the checker's expectations fall back to the running
-- pointer, exactly the vendor-testbench failure shape.
library ieee;
use ieee.std_logic_1164.all;

entity arr_var_bookkeeping_tb is
end entity arr_var_bookkeeping_tb;

library std;
use std.env.all;

architecture sim of arr_var_bookkeeping_tb is

  type cell_t is record
    filled : boolean;
    loc    : natural range 0 to 255;
    span   : natural range 0 to 255;
  end record;

  type table_t is array (0 to 7) of cell_t;

  constant c_zero : cell_t := (filled => false, loc => 0, span => 0);

  signal clk_s   : std_ulogic := '0';
  signal tbl_s   : table_t := (others => c_zero);
  signal ptr_s   : natural range 0 to 255 := 10;
  signal frame_s : natural range 0 to 15 := 0;
  signal checked_s : boolean := false;

begin

  clk_s <= not clk_s after 5 ns;

  writer : process (clk_s)
    variable tbl_v : table_t := (others => c_zero);
    variable size_v : natural;
  begin
    if rising_edge(clk_s) then
      if frame_s < 8 then
        tbl_v := tbl_s;                          -- whole read of the table signal
        size_v := frame_s + 1;
        tbl_v(frame_s).filled := true;           -- runtime-index field writes
        tbl_v(frame_s).loc    := ptr_s;
        tbl_v(frame_s).span   := size_v;
        tbl_s <= tbl_v;                          -- whole write back
        ptr_s <= ptr_s + size_v;                 -- scalar control
        frame_s <= frame_s + 1;
      end if;
    end if;
  end process writer;

  checker : process (clk_s)
    variable bad_v : boolean := false;  -- verdict: variables update immediately
    variable expect_v : natural := 10;
  begin
    if rising_edge(clk_s) then
      if frame_s >= 8 and not checked_s then
        checked_s <= true;
        for k in table_t'range loop
          if not tbl_s(k).filled then
            report "entry not retained, k=" & integer'image(k) severity error;
            bad_v := true;
          end if;
          if tbl_s(k).loc /= expect_v then
            report "loc mismatch, k=" & integer'image(k) &
                   ", read=" & integer'image(tbl_s(k).loc) &
                   ", expected=" & integer'image(expect_v) severity error;
            bad_v := true;
          end if;
          if tbl_s(k).span /= k + 1 then
            report "span mismatch, k=" & integer'image(k) severity error;
            bad_v := true;
          end if;
          expect_v := expect_v + (k + 1);
        end loop;
        if bad_v then
          report "FAIL: vhdl array-of-records table bookkeeping" severity error;
          finish(1);
        else
          report "PASS: vhdl array-of-records table bookkeeping";
          finish(0);
        end if;
      end if;
    end if;
  end process checker;

end architecture sim;
