-- Elaboration-folded conv_integer(signed) must be two's-complement (bug 28).
--
-- Rule (std_logic_arith): CONV_INTEGER(SIGNED(v)) returns the signed
-- two's-complement value of v, at elaboration time as at runtime. A
-- lookup-table initializer that indexes with signed arguments therefore
-- reads negative addresses for the upper half of the address space.
--
-- EXPECTED-RED bug spec (reference = Questa 2021.4 on the same fixture):
-- with entry(i) = integer(c * log10(1.0 + 10.0**(signed_arg(i)/c))) folded
-- into a signal initializer, entries 257/412/413 (signed args -255/-100/-99)
-- must be 0. hdlsim folds CONV_INTEGER(SIGNED(...)) as UNSIGNED in the
-- elaboration constant-folding path and produces 1/156/157 — the runtime
-- path is correct, only the fold drops the sign. This poisons every LUT
-- built from ascending-range addresses at elaboration time.

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.std_logic_arith.ALL;
USE ieee.math_real.ALL;

ENTITY tb_elabmem IS
END ENTITY tb_elabmem;

ARCHITECTURE sim OF tb_elabmem IS
  CONSTANT C_ADDR_WIDTH : positive := 9;
  CONSTANT C_SIZE : positive := 512;
  TYPE mem_t IS ARRAY (0 TO C_SIZE - 1) OF std_ulogic_vector(0 TO 7);

  FUNCTION get_memory RETURN mem_t IS
    CONSTANT c : real := 255.0 / 75.0;
    VARIABLE result_v : mem_t;
    VARIABLE arg_v : integer;
    VARIABLE addr_v : std_ulogic_vector(0 TO C_ADDR_WIDTH - 1);
  BEGIN
    FOR i IN 0 TO C_SIZE - 1 LOOP
      addr_v := std_ulogic_vector(conv_unsigned(i, C_ADDR_WIDTH));
      arg_v := conv_integer(signed(addr_v));
      result_v(i) := std_ulogic_vector(
        conv_unsigned(integer(c * log10(1.0 + 10.0 ** (real(arg_v)/c))), 8));
    END LOOP;
    RETURN result_v;
  END FUNCTION;

  SIGNAL mem_i : mem_t := get_memory;
BEGIN
  probe : PROCESS
  BEGIN
    REPORT "M255=" & to_string(mem_i(255));  -- 255
    REPORT "M257=" & to_string(mem_i(257));  -- 0 (arg -255)
    REPORT "M413=" & to_string(mem_i(413));  -- 0 (arg -99)
    REPORT "M412=" & to_string(mem_i(412));  -- 0 (arg -100)
    WAIT;
  END PROCESS;
END ARCHITECTURE sim;
