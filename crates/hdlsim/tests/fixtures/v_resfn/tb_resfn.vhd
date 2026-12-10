-- Bug-spec fixture 25: user-written resolution functions.
--
-- Rule (LRM 1076-2008 14./resolution): a resolved subtype's resolution
-- function receives the array of ALL current driver values and its result
-- is the resolved signal value. The last driver's transaction must not
-- bypass the function.
--
-- Fixture: wired-OR over an enum (IV_1 if any driver is IV_1, else IV_0 if
-- any is IV_0, else IV_X) — deterministic regardless of driver order.
--
-- Reference simulator output:
--   R1=iv_1   (drivers: IV_1 and IV_0 -> any IV_1 -> IV_1)
--   S1=iv_1   (drivers: IV_1 and IV_X -> any IV_1 -> IV_1)
--
-- Current hdlsim output:
--   R1=iv_0   -- the last driver's value, the function result not used
--   S1=iv_x

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE std.textio.ALL;

PACKAGE resolvp IS
  TYPE ival_t IS (IV_X, IV_0, IV_1);
  TYPE ival_vec_t IS ARRAY (natural RANGE <>) OF ival_t;
  FUNCTION or_drive (v : ival_vec_t) RETURN ival_t;
  SUBTYPE r_ival_t IS or_drive ival_t;
END PACKAGE resolvp;

PACKAGE BODY resolvp IS
  FUNCTION or_drive (v : ival_vec_t) RETURN ival_t IS
    VARIABLE r : ival_t := IV_X;
  BEGIN
    FOR i IN v'range LOOP
      IF v(i) = IV_1 THEN
        RETURN IV_1;
      ELSIF v(i) = IV_0 THEN
        r := IV_0;
      END IF;
    END LOOP;
    RETURN r;
  END FUNCTION or_drive;
END PACKAGE BODY resolvp;

USE work.resolvp.ALL;

ENTITY tb_resfn IS
END ENTITY tb_resfn;

ARCHITECTURE sim OF tb_resfn IS
  SIGNAL w : r_ival_t := IV_X;
  SIGNAL s : r_ival_t;
BEGIN
  drv1 : w <= IV_1;
  drv2 : PROCESS
  BEGIN
    WAIT FOR 1 ns;
    w <= IV_0;
    WAIT FOR 1 ns;
    REPORT "R1=" & ival_t'image(w);
    WAIT;
  END PROCESS;
  drv3 : s <= IV_1;
  drv4 : s <= IV_X;
  chk : PROCESS
  BEGIN
    WAIT FOR 3 ns;
    REPORT "S1=" & ival_t'image(s);
    WAIT;
  END PROCESS;
END ARCHITECTURE sim;
