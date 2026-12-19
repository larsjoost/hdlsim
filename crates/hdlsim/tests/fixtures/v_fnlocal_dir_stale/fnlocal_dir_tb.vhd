-- A subprogram-local array keeps its own recorded index direction even when
-- an earlier-recorded object on the same lowered slot id was descending.
--
-- Rule (IEEE 1076-2008 5.2.1 / 7.2.1): the elements of an array object are
-- addressed by its OWN index range — an ascending range (0 to N-1) stores
-- element 'left first, so element k of an array of W-bit rows covers the
-- row's own bit window. The lowerer records each object's (low, ascending)
-- shape when the object is declared; a direction recorded for a DIFFERENT
-- object that happened to reuse the same slot id (here: an entity port)
-- must never address this object's elements.
--
-- Reference (Questa 2021.4, -2008):
--   R0=1 R1=2 R2=3 R3=4
--   V0=1
--   FNLOCAL_DIR_DONE
--
-- Regressed: the entity's descending vector port recorded (0, false) on
-- slot id 4; the function's ascending array local reused id 4 and the
-- stale direction survived its own shape recording, so every element
-- write mirrored — element i landed where element N-1-i belongs and both
-- the constant image and the runtime copy read reversed.

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;

ENTITY fnlocal_dir_tb IS
  PORT (
    p0 : IN std_ulogic;
    p1 : IN std_ulogic;
    p2 : IN std_ulogic;
    p3 : IN std_ulogic;
    a  : IN std_ulogic_vector(15 DOWNTO 0)
  );
END ENTITY;

ARCHITECTURE sim OF fnlocal_dir_tb IS

  TYPE row_t IS ARRAY (0 TO 3) OF std_ulogic_vector(0 TO 7);

  FUNCTION fill_rows RETURN row_t IS
    VARIABLE y_v : real;
    VARIABLE x_v : integer;
    VARIABLE q_v : std_ulogic_vector(0 TO 7);
    VARIABLE rows : row_t;
  BEGIN
    q_v := (OTHERS => '0');
    FOR i IN 0 TO 3 LOOP
      rows(i) := std_ulogic_vector(to_unsigned(i + 1, 8));
    END LOOP;
    RETURN rows;
  END FUNCTION;

  CONSTANT C_ROWS : row_t := fill_rows;

BEGIN

  main : PROCESS
    VARIABLE v : row_t;
  BEGIN
    v := fill_rows;
    REPORT "R0=" & integer'image(to_integer(unsigned(C_ROWS(0))));
    REPORT "R1=" & integer'image(to_integer(unsigned(C_ROWS(1))));
    REPORT "R2=" & integer'image(to_integer(unsigned(C_ROWS(2))));
    REPORT "R3=" & integer'image(to_integer(unsigned(C_ROWS(3))));
    REPORT "V0=" & integer'image(to_integer(unsigned(v(0))));
    REPORT "FNLOCAL_DIR_DONE";
    WAIT;
  END PROCESS;

END ARCHITECTURE;
