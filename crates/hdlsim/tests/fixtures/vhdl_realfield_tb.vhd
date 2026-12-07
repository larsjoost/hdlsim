library ieee;
use ieee.std_logic_1164.all;

-- Regression: a real field of a folded record constant folds as a real
-- literal, not a bit-slice of the f64 pattern (the alpha_filter
-- golden-model garbage).
entity tb_realfield is
end entity;

architecture behav of tb_realfield is
  type parameters_t is record
    variance_db : real;
    alpha       : real;
    error_limit : real;
  end record;
  type parameter_array_t is array (natural range <>) of parameters_t;
  constant C_PARAMETER_ARRAY : parameter_array_t :=
    ((1.0, 0.022, 1.0e-6), (2.0, 0.05, 1.0e-6));
  constant C_TEST_SCENARIO : integer := 0;
  constant C_PARAMETERS : parameters_t := C_PARAMETER_ARRAY(C_TEST_SCENARIO);
  constant C_ALPHA : real := C_PARAMETERS.alpha;
  signal x  : real := 2.0;
  signal q  : real;
begin
  q <= C_ALPHA * x;

  process begin
    report "A=" & real'image(C_ALPHA);             -- plain-const use
    report "B=" & real'image(C_PARAMETERS.alpha);  -- chain route
    wait for 1 ns;
    report "M=" & real'image(q);                   -- fold feeds a real mul
    report "N=" & real'image(C_PARAMETER_ARRAY(1).alpha);  -- array element
    wait;
  end process;
end architecture;
