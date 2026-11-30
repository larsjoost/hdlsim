-- Real exponentiation: `real ** integer` must evaluate as IEEE-754
-- exponentiation, not X — a function-local `2.0 ** k` poisons every
-- downstream real result (division chains turn X).
entity tb_real_exp_op is
end entity tb_real_exp_op;

architecture sim of tb_real_exp_op is
  function inv_scale (k : integer) return real is
    variable arg_v : real;
  begin
    arg_v := 5.0;
    return arg_v / (2.0 ** k);
  end function inv_scale;

  signal out_s : real;
begin

  out_s <= inv_scale(2);

  check : process
  begin
    wait for 1 ns;
    assert out_s = 1.25 report "real ** integer result" severity error;
    report "PASS: real exponentiation";
    wait;
  end process;
end architecture sim;
