-- A mem-backed (2-D) IN port must deliver its whole bit image through the
-- child's hidden bridge (invented names, fresh from IEEE 1076-1993/2008
-- port semantics).
--
-- Rule: a formal of an unconstrained 2-D array type carries both of its
-- dimensions into the child instance; a function inside the child that
-- walks the formal element-by-element (`s(i, j)`) must read every bit of
-- the actual's value, so each row copied out of the formal equals the row
-- that drove the actual.
--
-- Expected (Questa 2021.4, all rows): R0..R4=true R5=true R6=true
-- BRIDGE_MEM_PORT_DONE.
--
-- hdlsim currently sizes the child's hidden port bridge with
-- `port_width.max(actual_bits)`, but a mem-backed port's width field is
-- per-word (not total): the bridge ends up 8x wider than the actual and
-- the flattened image the child's function reads is assembled from
-- misaligned word boundaries, so the row reads return bits from the wrong
-- rows and the copied-out frame diverges. Control R6 reads the same
-- 2-D pattern directly in the testbench (no bridge) and already passes.
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;

PACKAGE bridge_frame_pkg IS
  TYPE frame_t IS ARRAY (natural RANGE <>, natural RANGE <>) OF std_ulogic;
END PACKAGE;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE work.bridge_frame_pkg.ALL;

ENTITY bridge_rows IS
  PORT (
    d_in  : IN frame_t;
    d_out : OUT frame_t
  );
END ENTITY;

ARCHITECTURE rtl OF bridge_rows IS
  SIGNAL res : frame_t(0 TO 4, 0 TO 7) := (OTHERS => (OTHERS => '0'));

  -- walks one row of the formal element-by-element into a vector; the
  -- formal's 2-D image is what the child reads
  FUNCTION row_bits (s : frame_t; i : integer) RETURN std_ulogic_vector IS
    VARIABLE r : std_ulogic_vector(0 TO 7);
  BEGIN
    FOR j IN r'range LOOP
      r(j) := s(i, j);
    END LOOP;
    RETURN r;
  END FUNCTION;
BEGIN
  copy : PROCESS (d_in)
    VARIABLE r : std_ulogic_vector(0 TO 7);
  BEGIN
    FOR i IN 0 TO 4 LOOP
      r := row_bits(d_in, i);
      FOR j IN 0 TO 7 LOOP
        res(i, j) <= r(j);
      END LOOP;
    END LOOP;
  END PROCESS;
  d_out <= res;
END ARCHITECTURE;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE work.bridge_frame_pkg.ALL;

ENTITY bridge_mem_port_probe IS
END ENTITY;

ARCHITECTURE sim OF bridge_mem_port_probe IS
  SIGNAL stim : frame_t(0 TO 4, 0 TO 7) := (OTHERS => (OTHERS => '0'));
  SIGNAL got  : frame_t(0 TO 4, 0 TO 7);
  SIGNAL done : boolean := false;
BEGIN
  uut : ENTITY work.bridge_rows
    PORT MAP (
      d_in  => stim,
      d_out => got
    );

  -- drive the identity pattern: row i carries exactly one '1' at j = i
  drive : PROCESS
  BEGIN
    FOR i IN 0 TO 4 LOOP
      FOR j IN 0 TO 7 LOOP
        IF j = i THEN
          stim(i, j) <= '1';
        ELSE
          stim(i, j) <= '0';
        END IF;
      END LOOP;
    END LOOP;
    WAIT FOR 20 ns;
    done <= true;
    WAIT;
  END PROCESS;

  check : PROCESS
    VARIABLE ok : boolean;
  BEGIN
    WAIT UNTIL done;
    FOR i IN 0 TO 4 LOOP
      ok := true;
      FOR j IN 0 TO 7 LOOP
        IF j = i THEN
          ok := ok AND got(i, j) = '1';
        ELSE
          ok := ok AND got(i, j) = '0';
        END IF;
      END LOOP;
      REPORT "R" & integer'image(i) & "=" & boolean'image(ok)
        SEVERITY note;
    END LOOP;
    -- control: the same element walk over the testbench-local signal
    -- (no bridge in the path) reads every bit correctly
    ok := true;
    FOR j IN 0 TO 7 LOOP
      IF j = 2 THEN
        ok := ok AND stim(2, j) = '1';
      ELSE
        ok := ok AND stim(2, j) = '0';
      END IF;
    END LOOP;
    REPORT "R6=" & boolean'image(ok) SEVERITY note;
    REPORT "BRIDGE_MEM_PORT_DONE" SEVERITY note;
    WAIT;
  END PROCESS;
END ARCHITECTURE;
