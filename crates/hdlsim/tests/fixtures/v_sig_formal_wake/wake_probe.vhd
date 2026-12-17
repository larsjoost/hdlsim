-- A signal-class procedure formal's writes are driver updates on the
-- associated actual (LRM 4.2.1 / 15.9): a reader sensitive to the
-- actual must observe the write in the delta cycle even when the
-- write lands mid-drain (t=0) while the reader is still queued for
-- its initial run. The reader therefore sees two beats: the t=0
-- write ('1' everywhere) and the 10 ns write ('0' everywhere).
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE std.env.ALL;

ENTITY wake_probe IS
END ENTITY;

ARCHITECTURE sim OF wake_probe IS
  TYPE nib_t IS ARRAY (0 TO 3) OF std_ulogic;
  TYPE row2_t IS ARRAY (0 TO 1, 0 TO 3) OF std_ulogic;

  SIGNAL word : nib_t;
  SIGNAL grid : row2_t;
  SIGNAL sel  : std_ulogic := '0';

  -- A signal-class parameter: every element write inside is a driver
  -- update on the associated actual, at the actual's own index map.
  PROCEDURE set_word (
    SIGNAL w : OUT nib_t;
    v        : IN  std_ulogic) IS
  BEGIN
    FOR i IN w'RANGE LOOP
      w(i) <= v;
    END LOOP;
  END PROCEDURE;

  -- The 2-D shape: whole-row writes through a signal-class formal.
  PROCEDURE set_row (
    SIGNAL g : OUT row2_t;
    r        : IN  natural;
    v        : IN  std_ulogic) IS
  BEGIN
    FOR c IN g'RANGE(2) LOOP
      g(r, c) <= v;
    END LOOP;
  END PROCEDURE;
BEGIN
  -- Declared BEFORE the reader: this process's t=0 writes land while
  -- the reader is still queued for its initial run.
  stim : PROCESS
  BEGIN
    set_word(word, '1');
    set_row(grid, 0, '1');
    set_row(grid, 1, '1');
    WAIT FOR 10 ns;
    sel <= '1';
    set_word(word, '0');
    set_row(grid, 0, '0');
    set_row(grid, 1, '0');
    WAIT;
  END PROCESS;

  -- Declared AFTER the stimulus: sensitive to the written signals, it
  -- must re-fire once per value change — two data beats.
  check : PROCESS (word, grid)
    VARIABLE seen1 : natural := 0;
    VARIABLE seen0 : natural := 0;
  BEGIN
    IF word = "1111" AND grid(0, 2) = '1' AND grid(1, 0) = '1' THEN
      seen1 := seen1 + 1;
      REPORT "AT0 all-ones seen=" & natural'image(seen1);
    ELSIF word = "0000" AND grid(0, 2) = '0' AND grid(1, 0) = '0' THEN
      seen0 := seen0 + 1;
      REPORT "AT10 all-zeros seen=" & natural'image(seen0);
      IF seen1 = 0 THEN
        REPORT "the t=0 write never woke the reader" SEVERITY failure;
      ELSIF sel = '1' THEN
        REPORT "PASSED";
        std.env.finish(0);
      END IF;
    END IF;
  END PROCESS;
END ARCHITECTURE;
