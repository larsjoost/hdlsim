-- Multi-dimensional unconstrained array formals: a procedure writing
-- `m(row, col)` through an INOUT formal of an unconstrained 2-D array
-- type must (a) fold the multi-index access against the callee's bound
-- dimensions and (b) deliver the writes back in the mem's element order
-- (copy-back), and `m'range(2)` in the body must loop the actual's second
-- dimension.
PACKAGE p_multidim IS
  TYPE m_t IS ARRAY (integer RANGE <>, integer RANGE <>) OF std_ulogic;
  PROCEDURE fill_row(m : INOUT m_t; idx : integer; v : std_ulogic);
  FUNCTION row_sum(m : m_t; idx : integer) RETURN integer;
END PACKAGE p_multidim;

PACKAGE BODY p_multidim IS
  PROCEDURE fill_row(m : INOUT m_t; idx : integer; v : std_ulogic) IS
  BEGIN
    FOR j IN m'range(2) LOOP
      m(idx, j) := v;
    END LOOP;
  END PROCEDURE fill_row;

  FUNCTION row_sum(m : m_t; idx : integer) RETURN integer IS
    VARIABLE n : integer := 0;
  BEGIN
    FOR j IN m'range(2) LOOP
      IF m(idx, j) = '1' THEN
        n := n + 1;
      END IF;
    END LOOP;
    RETURN n;
  END FUNCTION row_sum;
END PACKAGE BODY p_multidim;

ENTITY tb_multidim_formal IS
END ENTITY tb_multidim_formal;

ARCHITECTURE sim OF tb_multidim_formal IS
  SIGNAL m : m_t(0 TO 1, 0 TO 3);
BEGIN
  PROCESS BEGIN
    -- Row 1 via the procedure (write + copy-back), row 0 via direct
    -- element writes: both paths must land in the declared element.
    p_multidim.fill_row(m, 1, '1');
    m(0, 0) <= '1';
    m(0, 2) <= '1';
    WAIT FOR 10 ns;
    ASSERT row_sum(m, 1) = 4
      REPORT "row 1 fill lost or shifted: got " & integer'image(row_sum(m, 1)) & " of 4"
      SEVERITY failure;
    ASSERT row_sum(m, 0) = 2
      REPORT "row 0 direct writes lost or shifted: got " & integer'image(row_sum(m, 0)) & " of 2"
      SEVERITY failure;
    REPORT "PROBE PASS rows=" & integer'image(row_sum(m, 0)) & "," & integer'image(row_sum(m, 1));
    WAIT;
  END PROCESS;
END ARCHITECTURE sim;
