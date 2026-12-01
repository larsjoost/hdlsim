ENTITY real_sink IS
  PORT (a : IN real;
        q : OUT real);
END ENTITY real_sink;

ARCHITECTURE rtl OF real_sink IS
BEGIN
  q <= a;
END ARCHITECTURE rtl;

ENTITY tb_real_port_actual IS
END ENTITY tb_real_port_actual;

ARCHITECTURE sim OF tb_real_port_actual IS
  SIGNAL ra : real := 0.0;
  SIGNAL q  : real := 0.0;

  FUNCTION idr(x : real) RETURN real IS
  BEGIN
    RETURN x;
  END FUNCTION;
BEGIN

  u : ENTITY work.real_sink PORT MAP (a => idr(ra), q => q);

  PROCESS IS
  BEGIN
    WAIT FOR 1 ns;
    ra <= 3.25;
    WAIT FOR 10 ns;
    IF q = 3.25 THEN
      REPORT "PROBE PASS" SEVERITY note;
    ELSE
      REPORT "PROBE FAIL q=" & real'image(q) SEVERITY error;
    END IF;
    WAIT;
  END PROCESS;

END ARCHITECTURE;
