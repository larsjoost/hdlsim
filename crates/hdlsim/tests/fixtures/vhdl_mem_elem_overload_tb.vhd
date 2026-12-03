-- An index over a mem-backed array signal reads one whole row. Overload
-- resolution used `expr_width`'s bit-read fallback (width 1) for such an
-- actual, so an unconstrained-formal overload (formal width 1 is a
-- wildcard) absorbed the call and shadowed the exact-width overload:
-- `row / 2` reached the `signed` divide instead of the record divide.
-- The record overload is the only legal binding for the actual, and the
-- probe result distinguishes the two.
ENTITY tb_mem_elem_overload IS
END ENTITY tb_mem_elem_overload;

ARCHITECTURE sim OF tb_mem_elem_overload IS
  TYPE row_t IS RECORD
    data  : signed(0 TO 19);
    valid : boolean;
  END RECORD row_t;
  TYPE row_arr_t IS ARRAY (natural RANGE <>) OF row_t;

  -- Exact-width formal: the only legal binding for a row_t actual.
  FUNCTION pick (r : row_t) RETURN integer IS
  BEGIN
    RETURN 1;
  END FUNCTION pick;

  -- Wildcard formal: unconstrained signed (width 1 pre-resolution).
  FUNCTION pick (s : signed) RETURN integer IS
  BEGIN
    RETURN 2;
  END FUNCTION pick;

  SIGNAL arr  : row_arr_t(0 TO 1);
  SIGNAL r0   : integer := 0;
  SIGNAL done : boolean := false;
BEGIN
  arr(0).data  <= "00000000000000000001";
  arr(0).valid <= true;

  r0 <= pick(arr(0));

  PROCESS IS
  BEGIN
    WAIT FOR 5 ns;
    done <= true;
    IF (r0 = 1) THEN
      REPORT "PROBE PASS row overload";
    ELSE
      REPORT "PROBE FAIL r0=" & integer'image(r0) SEVERITY failure;
    END IF;
    WAIT;
  END PROCESS;
END ARCHITECTURE sim;
