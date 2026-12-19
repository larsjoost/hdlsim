-- A mem-backed 2-D IN port whose actual is an element select of an
-- array-of-matrices must be bridge-sized per word, not per total.
-- (Invented names, fresh from IEEE 1076-1993/2008 port semantics.)
--
-- Rule: a formal of a 2-D array type associated with an element of an
-- array-of-matrices signal carries that element's value into the child —
-- every element an ordinary composite copy. A function inside the child
-- that walks the formal row by row must read every bit of the driving
-- element, so each row copied out of the formal equals the row that drove
-- the actual.
--
-- Expected (Questa 2021.4): E0..E4=true D0..D4=true BRIDGE_MEM_PORT_DONE.
--
-- hdlsim currently sizes the child's hidden port bridge with
-- `port_width.max(actual_bits)`, but a mem-backed port's width field is
-- per-word (not total): an element-select actual makes the bridge
-- word-size garbage and the flattened image the child's function reads is
-- assembled from misaligned word boundaries, so the row reads return bits
-- from the wrong rows (E0..E4 false). Control D0..D4 feeds the same child
-- from a plain 2-D signal — no element select in the actual — and passes.
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;

PACKAGE bridge_frame_pkg IS
  TYPE frame_t IS ARRAY (natural RANGE <>, natural RANGE <>) OF std_ulogic;
END PACKAGE;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE work.bridge_frame_pkg.ALL;

-- copies every row of the formal out element-by-element
ENTITY bridge_rows IS
  PORT (
    d_in  : IN  frame_t(0 TO 4, 0 TO 7);
    d_out : OUT frame_t(0 TO 4, 0 TO 7)
  );
END ENTITY;

ARCHITECTURE rtl OF bridge_rows IS
  -- walks one row of the formal element-by-element into a vector
  FUNCTION row_bits (s : frame_t; i : integer) RETURN std_ulogic_vector IS
    VARIABLE r : std_ulogic_vector(0 TO 7);
  BEGIN
    FOR j IN r'range LOOP
      r(j) := s(i, j);
    END LOOP;
    RETURN r;
  END FUNCTION;

  SIGNAL res : frame_t(0 TO 4, 0 TO 7) := (OTHERS => (OTHERS => '0'));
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

-- feeds one leaf from an element of an array-of-matrices (the defect
-- shape) and one leaf from a plain 2-D signal (the control)
ENTITY bridge_elem_feed IS
  PORT (
    a_in  : IN  frame_t(0 TO 4, 0 TO 7);
    e_out : OUT frame_t(0 TO 4, 0 TO 7);
    d_out : OUT frame_t(0 TO 4, 0 TO 7)
  );
END ENTITY;

ARCHITECTURE rtl OF bridge_elem_feed IS
  TYPE frames_t IS ARRAY (natural RANGE <>) OF frame_t(0 TO 4, 0 TO 7);
  SIGNAL frames_i : frames_t(0 TO 1);
BEGIN
  frames_i(0) <= a_in;

  uut_elem : ENTITY work.bridge_rows
    PORT MAP (d_in => frames_i(0), d_out => e_out);

  uut_direct : ENTITY work.bridge_rows
    PORT MAP (d_in => a_in, d_out => d_out);
END ARCHITECTURE;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE work.bridge_frame_pkg.ALL;

ENTITY bridge_elem_port_probe IS
END ENTITY;

ARCHITECTURE sim OF bridge_elem_port_probe IS
  SIGNAL stim  : frame_t(0 TO 4, 0 TO 7) := (OTHERS => (OTHERS => '0'));
  SIGNAL e_got : frame_t(0 TO 4, 0 TO 7);
  SIGNAL d_got : frame_t(0 TO 4, 0 TO 7);
  SIGNAL done  : boolean := false;
BEGIN
  uut : ENTITY work.bridge_elem_feed
    PORT MAP (a_in => stim, e_out => e_got, d_out => d_got);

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
          ok := ok AND e_got(i, j) = '1';
        ELSE
          ok := ok AND e_got(i, j) = '0';
        END IF;
      END LOOP;
      REPORT "E" & integer'image(i) & "=" & boolean'image(ok) SEVERITY note;
    END LOOP;
    FOR i IN 0 TO 4 LOOP
      ok := true;
      FOR j IN 0 TO 7 LOOP
        IF j = i THEN
          ok := ok AND d_got(i, j) = '1';
        ELSE
          ok := ok AND d_got(i, j) = '0';
        END IF;
      END LOOP;
      REPORT "D" & integer'image(i) & "=" & boolean'image(ok) SEVERITY note;
    END LOOP;
    REPORT "BRIDGE_MEM_PORT_DONE" SEVERITY note;
    WAIT;
  END PROCESS;
END ARCHITECTURE;
