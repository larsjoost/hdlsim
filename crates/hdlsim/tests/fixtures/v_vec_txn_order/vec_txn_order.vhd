-- vec_txn_order.vhd
--
-- Bug spec: transaction merge for same-delta mixed whole-vector and
-- element signal assignments.
--
-- Rule (IEEE 1076-1993/2008 8.4.1, projected waveforms): every signal
-- assignment in one process execution schedules a transaction on the
-- driver; a later transaction replaces the earlier one over the range it
-- covers. After the process suspends, the driver holds ONE transaction
-- per element — the LAST one scheduled for that element — and the signal
-- updates once with the surviving value. Intermediate scheduled values
-- are never visible, and a whole-vector transaction scheduled after an
-- element transaction overwrites every bit, including the element's.
--
-- Rows (checker at t=15ns, one delta after the stimulus at t=10ns):
--   R1 (RED):  pa <= "00"; pa(0) <= '1'; pa <= "00";
--              -> the final whole-vector transaction must win: pa = "00"
--   R2 (ctrl): pb <= "00"; pb(0) <= '1';
--              -> the element transaction is the last one: pb = "01"
--   R3 (ctrl): pc <= "00"; pc(0) <= '1'; pc(0) <= '0';
--              -> element-over-element override works: pc = "00"
--   R4 (RED):  pd(0) <= '1'; pd <= "10";
--              -> the whole-vector transaction after the element
--                 transaction must overwrite bit 0: pd = "10"
--
-- Reference (Questa 2021.4, same fixture): R1..R4 all "true", exit 0.
-- hdlsim (current, red): R1 "false" (pa settles "01"), R4 "false" (pd
-- settles "11"); R2/R3 "true". Trace side effect: hdlsim also makes the
-- superseded intermediate transactions observable as separate signal
-- events in the same delta (--watch shows a 1->0->1 flicker on pa), while
-- the standard's merged projected waveform updates the signal once.

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;

ENTITY vec_txn_order IS
END ENTITY vec_txn_order;

ARCHITECTURE probe OF vec_txn_order IS

  SIGNAL pa : std_ulogic_vector(1 DOWNTO 0) := "11";
  SIGNAL pb : std_ulogic_vector(1 DOWNTO 0) := "11";
  SIGNAL pc : std_ulogic_vector(1 DOWNTO 0) := "11";
  SIGNAL pd : std_ulogic_vector(1 DOWNTO 0) := "00";

BEGIN

  stimulus : PROCESS IS
  BEGIN
    WAIT FOR 10 ns;
    pa <= "00";
    pa(0) <= '1';
    pa <= "00";
    pb <= "00";
    pb(0) <= '1';
    pc <= "00";
    pc(0) <= '1';
    pc(0) <= '0';
    pd(0) <= '1';
    pd <= "10";
    WAIT FOR 10 ns;
    REPORT "VECTXN_STIM_DONE" SEVERITY note;
    WAIT;
  END PROCESS;

  checker : PROCESS IS
  BEGIN
    WAIT FOR 15 ns;
    IF pa = "00" THEN
      REPORT "R1: true" SEVERITY note;
    ELSE
      REPORT "R1: false" SEVERITY note;
    END IF;
    IF pb = "01" THEN
      REPORT "R2: true" SEVERITY note;
    ELSE
      REPORT "R2: false" SEVERITY note;
    END IF;
    IF pc = "00" THEN
      REPORT "R3: true" SEVERITY note;
    ELSE
      REPORT "R3: false" SEVERITY note;
    END IF;
    IF pd = "10" THEN
      REPORT "R4: true" SEVERITY note;
    ELSE
      REPORT "R4: false" SEVERITY note;
    END IF;
    REPORT "VECTXN_DONE" SEVERITY note;
    WAIT;
  END PROCESS;

END ARCHITECTURE probe;
