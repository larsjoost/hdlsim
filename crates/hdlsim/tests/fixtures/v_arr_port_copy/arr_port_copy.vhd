-- An array-of-records IN port must deliver every element's value
-- (invented names, fresh from IEEE 1076-1993/2008 port semantics).
--
-- Rule: a signal of an array-of-records type that is associated with an
-- IN port makes the port's value equal to the actual's value (each element
-- an ordinary composite copy). Reading the formal inside the consumer must
-- return exactly what the actual holds, for every element and every field.
--
-- Expected (Questa 2021.4, all rows): R1=true R2=true R3=true R4=true
-- R5=true R6=true R7=true R8=true R9=true ARR_PORT_COPY_DONE.
--
-- hdlsim currently loses the REAL type marker when copying an
-- array-of-records actual into the formal: the consumer's copy carries the
-- correct f64 bits (real'image prints the expected values) but a REAL
-- equality against them is false (R1-R5), while the same signal's
-- non-real fields (R9) and the actual itself (R8) are correct. Controls: a
-- scalar record through an IN port (R6) and an array-of-integer IN port
-- (R7) already deliver correctly.
--
-- Census context: a floating-point multistream max/min unit feeds a
-- compare tree whose elements arrive through an array-of-records port;
-- under hdlsim every element reads X at the compare, the zero-value guard
-- rejects each operand ("Float zero representation error") and the
-- testbench fails 247 checks, while the reference simulator passes the
-- same testbench with zero errors.
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;
USE ieee.math_real.ALL;

PACKAGE arr_port_pkg IS
  TYPE item_t IS RECORD
    v  : real;
    es : std_ulogic_vector(7 DOWNTO 0);
    ms : std_ulogic_vector(23 DOWNTO 0);
  END RECORD;
  TYPE item_array_t IS ARRAY (natural RANGE <>) OF item_t;
  TYPE idx_array_t IS ARRAY (natural RANGE <>) OF integer;
  CONSTANT C_ORDER : positive := 5;
  -- packs a real into the item record (v carried exactly, es/ms derived)
  FUNCTION pack_item (arg : real) RETURN item_t;
  -- elaboration-time reference for the mantissa field of 6.0 (0.75 * 2^3)
  CONSTANT C_MS_OF_6 : integer := 6291456;
END PACKAGE arr_port_pkg;

PACKAGE BODY arr_port_pkg IS
  FUNCTION pack_item (arg : real) RETURN item_t IS
    VARIABLE r : item_t;
    VARIABLE e : integer;
  BEGIN
    r.v := arg;
    IF arg = 0.0 THEN
      r.es := (OTHERS => '0');
      r.ms := (OTHERS => '0');
    ELSE
      e    := integer(ceil(log2(abs(arg))));
      r.es := std_ulogic_vector(to_unsigned(e + 128, 8));
      r.ms := std_ulogic_vector(
        to_unsigned(integer((abs(arg) / 2.0**e) * 8388608.0), 24));
    END IF;
    RETURN r;
  END FUNCTION pack_item;
END PACKAGE BODY arr_port_pkg;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;
USE ieee.math_real.ALL;
USE work.arr_port_pkg.ALL;

ENTITY arr_port_sink IS
  PORT (
    a : IN item_array_t;
    q : OUT item_array_t(0 TO C_ORDER - 1));
END ENTITY arr_port_sink;

ARCHITECTURE copy_arch OF arr_port_sink IS
BEGIN
  q <= a;
END ARCHITECTURE copy_arch;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;
USE ieee.math_real.ALL;
USE work.arr_port_pkg.ALL;

ENTITY scalar_port_sink IS
  PORT (
    r : IN item_t;
    q : OUT item_t);
END ENTITY scalar_port_sink;

ARCHITECTURE copy_arch OF scalar_port_sink IS
BEGIN
  q <= r;
END ARCHITECTURE copy_arch;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;
USE ieee.math_real.ALL;
USE work.arr_port_pkg.ALL;

ENTITY intarr_port_sink IS
  PORT (
    a : IN idx_array_t(0 TO C_ORDER - 1);
    q : OUT integer);
END ENTITY intarr_port_sink;

ARCHITECTURE copy_arch OF intarr_port_sink IS
BEGIN
  q <= a(2);
END ARCHITECTURE copy_arch;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;
USE ieee.math_real.ALL;
USE work.arr_port_pkg.ALL;

ENTITY arr_port_copy_probe IS
END ENTITY arr_port_copy_probe;

ARCHITECTURE sim OF arr_port_copy_probe IS
  SIGNAL data_r : real := 0.0;
  SIGNAL nd_i   : std_ulogic := '0';
  SIGNAL done_i : boolean := false;
  SIGNAL arr_i  : item_array_t(0 TO C_ORDER - 1);
  SIGNAL cp_i   : item_array_t(0 TO C_ORDER - 1);
  SIGNAL int_i  : idx_array_t(0 TO C_ORDER - 1);
  SIGNAL scal_i : item_t;
  SIGNAL cp_s   : item_t;
  SIGNAL cp_k   : integer;
BEGIN

  -- drive every element of the actual through a generate, as the design does
  gen_data : FOR i IN 0 TO C_ORDER - 1 GENERATE
    arr_i(i) <= pack_item(data_r + real(i));
  END GENERATE gen_data;

  gen_int : FOR i IN 0 TO C_ORDER - 1 GENERATE
    int_i(i) <= 2 + i;
  END GENERATE gen_int;

  scal_i <= pack_item(data_r);

  -- the consumers read the same data through IN ports
  arr_sink_1 : ENTITY work.arr_port_sink
    PORT MAP (a => arr_i, q => cp_i);

  scalar_sink_1 : ENTITY work.scalar_port_sink
    PORT MAP (r => scal_i, q => cp_s);

  intarr_sink_1 : ENTITY work.intarr_port_sink
    PORT MAP (a => int_i, q => cp_k);

  clk_gen : PROCESS IS
  BEGIN
    WHILE NOT done_i LOOP
      WAIT FOR 5 ns;
    END LOOP;
    WAIT;
  END PROCESS clk_gen;

  data_upd : PROCESS (nd_i) IS
  BEGIN
    IF nd_i = '1' THEN
      data_r <= data_r + 1.0;
    END IF;
  END PROCESS data_upd;

  stim : PROCESS IS
    VARIABLE ok_v : boolean;
  BEGIN
    nd_i <= '1';
    WAIT FOR 5 ns;
    nd_i <= '0';
    WAIT FOR 5 ns;
    nd_i <= '1';
    WAIT FOR 5 ns;
    nd_i <= '0';
    WAIT FOR 30 ns;
    -- settled: data_r = 2.0, arr_i(i) = pack_item(2.0 + i)

    -- R1..R5: every element must arrive through the array-of-records port
    FOR i IN 0 TO C_ORDER - 1 LOOP
      ok_v := cp_i(i).v = 2.0 + real(i);
      IF ok_v THEN
        REPORT "R" & integer'image(i + 1) & "=true" SEVERITY note;
      ELSE
        REPORT "R" & integer'image(i + 1) & "=false v=" &
          real'image(cp_i(i).v) & " (want " & real'image(2.0 + real(i)) &
          ")" SEVERITY note;
      END IF;
    END LOOP;

    -- R6: control — a scalar record through an IN port
    IF cp_s.v = 2.0 THEN
      REPORT "R6=true" SEVERITY note;
    ELSE
      REPORT "R6=false v=" & real'image(cp_s.v) &
        " (want 2.0)" SEVERITY note;
    END IF;

    -- R7: control — an array-of-integer IN port
    IF cp_k = 4 THEN
      REPORT "R7=true" SEVERITY note;
    ELSE
      REPORT "R7=false k=" & integer'image(cp_k) &
        " (want 4)" SEVERITY note;
    END IF;

    -- R8: control — the actual signal itself is populated
    IF arr_i(0).v = 2.0 THEN
      REPORT "R8=true" SEVERITY note;
    ELSE
      REPORT "R8=false v=" & real'image(arr_i(0).v) &
        " (want 2.0)" SEVERITY note;
    END IF;

    -- R9: a non-real field through the same array-of-records port
    IF to_integer(unsigned(cp_i(4).ms)) = C_MS_OF_6 THEN
      REPORT "R9=true" SEVERITY note;
    ELSE
      REPORT "R9=false ms-bitcount=" &
        integer'image(to_integer(unsigned(cp_i(4).ms))) &
        " (want " & integer'image(C_MS_OF_6) & ")" SEVERITY note;
    END IF;

    REPORT "ARR_PORT_COPY_DONE" SEVERITY note;
    done_i <= true;
    WAIT;
  END PROCESS stim;

END ARCHITECTURE sim;
