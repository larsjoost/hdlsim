-- An index-constrained formal of an array-of-vector type must keep the
-- constrained (statically folded, MSB-end) element addressing: the
-- formal's index constraint must be seen as a constraint, not dropped.
-- The constraint lookup used to compare a cloned type-mark node against
-- the declaration's children by address, which never matched, so every
-- array-typed formal looked unconstrained — shape slots were allocated,
-- a mem-backed actual's image was element-reversed at the call
-- boundary, and the body read the elements in the wrong order.
PACKAGE p_constrained_formal IS
  TYPE n_t IS ARRAY (natural RANGE <>) OF std_ulogic_vector(3 DOWNTO 0);
  CONSTANT N : natural := 2;
  FUNCTION get_last (arr : n_t(0 TO N - 1)) RETURN natural;
END PACKAGE p_constrained_formal;

PACKAGE BODY p_constrained_formal IS
  FUNCTION get_last (arr : n_t(0 TO N - 1)) RETURN natural IS
  BEGIN
    FOR i IN N - 1 DOWNTO 0 LOOP
      IF (signed(arr(i)) /= -1) THEN
        RETURN i;
      END IF;
    END LOOP;
    RETURN 0;
  END FUNCTION get_last;
END PACKAGE BODY p_constrained_formal;

USE work.p_constrained_formal.all;

ENTITY tb_constrained_formal IS
END ENTITY tb_constrained_formal;

ARCHITECTURE sim OF tb_constrained_formal IS
  SIGNAL arr : n_t(0 TO 1);
  SIGNAL last : natural := 99;
BEGIN
  PROCESS BEGIN
    WAIT FOR 10 ns;
    arr(0) <= "0001";  --  1 (not -1)
    arr(1) <= "1111";  -- -1
    WAIT FOR 10 ns;
    last <= get_last(arr);
    WAIT FOR 10 ns;
    REPORT "last=" & integer'image(last);
    WAIT;
  END PROCESS;
END ARCHITECTURE sim;
