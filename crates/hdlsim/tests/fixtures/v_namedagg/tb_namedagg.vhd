-- Named-choice aggregates must address the chosen element (bugs 33/34).
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;

ENTITY tb_namedagg IS
END ENTITY tb_namedagg;

ARCHITECTURE sim OF tb_namedagg IS
  TYPE bits_t IS ARRAY (natural RANGE <>) OF std_ulogic;

  SIGNAL sd : std_logic_vector(3 DOWNTO 0);
  SIGNAL su : std_logic_vector(0 TO 3);
  SIGNAL bd : bits_t(3 DOWNTO 0);
BEGIN
  sd <= (2 => '1', OTHERS => '0');
  su <= (2 => '1', OTHERS => '0');
  bd <= (2 => '1', OTHERS => '0');

  main : PROCESS
    VARIABLE vd : bits_t(3 DOWNTO 0)           := (2 => '1', OTHERS => '0');
    VARIABLE vu : bits_t(0 TO 3)               := (2 => '1', OTHERS => '0');
    VARIABLE vs : std_logic_vector(3 DOWNTO 0) := (2 => '1', OTHERS => '0');
    -- Guards: positional and others-only initializers are correct today.
    VARIABLE vp : bits_t(3 DOWNTO 0)           := ('0', '1', '0', '0');
    VARIABLE vo : bits_t(3 DOWNTO 0)           := (OTHERS => '1');
  BEGIN
    WAIT FOR 1 ns;
    REPORT "V1 dn=(" & std_ulogic'image(vd(3)) & "," & std_ulogic'image(vd(2))
      & "," & std_ulogic'image(vd(1)) & "," & std_ulogic'image(vd(0)) & ")";
    REPORT "V2 to=(" & std_ulogic'image(vu(0)) & "," & std_ulogic'image(vu(1))
      & "," & std_ulogic'image(vu(2)) & "," & std_ulogic'image(vu(3)) & ")";
    REPORT "V3 slv=(" & std_ulogic'image(vs(3)) & "," & std_ulogic'image(vs(2))
      & "," & std_ulogic'image(vs(1)) & "," & std_ulogic'image(vs(0)) & ")";
    REPORT "G1 pos=(" & std_ulogic'image(vp(3)) & "," & std_ulogic'image(vp(2))
      & "," & std_ulogic'image(vp(1)) & "," & std_ulogic'image(vp(0)) & ")";
    REPORT "G2 oth=(" & std_ulogic'image(vo(3)) & "," & std_ulogic'image(vo(2))
      & "," & std_ulogic'image(vo(1)) & "," & std_ulogic'image(vo(0)) & ")";
    REPORT "S1 sd2=" & std_ulogic'image(sd(2)) & " su2=" & std_ulogic'image(su(2))
      & " bd2=" & std_ulogic'image(bd(2));
    WAIT;
  END PROCESS;
END ARCHITECTURE sim;
