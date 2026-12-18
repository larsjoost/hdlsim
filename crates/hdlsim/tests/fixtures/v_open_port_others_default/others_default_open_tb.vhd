-- An OPEN input port's default value expression must carry the port's own
-- declared width (LRM 1076 6.5.2/5.3.2.2: the default value of an interface
-- object is evaluated for the formal's subtype, so `(OTHERS => '0')` on a
-- (0 TO 0) port is the 1-bit '0'). hdlsim lowers the OTHERS-aggregate
-- standalone to a 31-bit value; the substituted default then widens every
-- consuming expression: the concat `tag_in & init` becomes 32 bits with the
-- init bit at index 31 instead of index 1, and the downstream 2-bit port
-- association silently truncates it away — the tag pipeline loses the init
-- flag forever.
--
-- Reference (Questa 2021.4, -2008): run passes silently, prints
--   open-others-default: captured 01
-- Regressed (hdlsim, default lowered at 31 bits, 2-bit association truncates):
--   the capture assert fires: captured 00
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;

ENTITY tag_stage IS
  PORT (
    clk    : IN  std_ulogic;
    tag_in : IN  std_ulogic_vector(0 TO 1);
    q      : OUT std_ulogic_vector(0 TO 1));
END ENTITY tag_stage;

ARCHITECTURE rtl OF tag_stage IS
  SIGNAL tag_1_i : std_ulogic_vector(0 TO 1);
BEGIN
  PROCESS (clk) IS
  BEGIN
    IF rising_edge(clk) THEN
      tag_1_i <= tag_in;
    END IF;
  END PROCESS;

  q <= tag_1_i;
END ARCHITECTURE rtl;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;

ENTITY tag_catcher IS
  PORT (
    clk    : IN  std_ulogic;
    init   : IN  std_ulogic;
    tag_in : IN  std_ulogic_vector(0 TO 0) := (OTHERS => '0');
    q      : OUT std_ulogic_vector(0 TO 1));
END ENTITY tag_catcher;

ARCHITECTURE rtl OF tag_catcher IS
BEGIN
  catch_b : BLOCK IS
    SIGNAL tag_in_i : std_ulogic_vector(0 TO 1);
  BEGIN
    tag_in_i <= tag_in & init;

    u_stage : ENTITY work.tag_stage
      PORT MAP (clk => clk, tag_in => tag_in_i, q => q);
  END BLOCK catch_b;
END ARCHITECTURE rtl;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;

ENTITY others_default_open_tb IS
END ENTITY others_default_open_tb;

ARCHITECTURE sim OF others_default_open_tb IS
  SIGNAL clk_i  : std_ulogic;
  SIGNAL init_i : std_ulogic;
  SIGNAL q_o    : std_ulogic_vector(0 TO 1);
BEGIN
  u_catch : ENTITY work.tag_catcher
    PORT MAP (clk => clk_i, init => init_i, tag_in => open, q => q_o);

  PROCESS IS
  BEGIN
    clk_i <= '0';
    WAIT FOR 5 ns;
    clk_i <= '1';
    WAIT FOR 5 ns;
  END PROCESS;

  PROCESS IS
  BEGIN
    init_i <= '0';
    WAIT UNTIL rising_edge(clk_i);      -- 5 ns: init rises after this edge
    init_i <= '1';
    WAIT UNTIL rising_edge(clk_i);      -- 15 ns: edge still samples init='1'
    init_i <= '0';
    WAIT FOR 5 ns;                      -- 20 ns: capture from 15 ns is visible
    ASSERT q_o = "01"
      REPORT "open-others-default: captured " & to_string(q_o) & ", expected 01"
      SEVERITY failure;
    REPORT "open-others-default: captured " & to_string(q_o);
    std.env.finish;                     -- the clock loops forever: end the tb
  END PROCESS;
END ARCHITECTURE sim;
