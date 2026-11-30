-- Concurrent aggregate assignment target: `(hi, lo) <= vec;` assigns the
-- value's bits left-to-right (element 0 of an ascending range sits at the
-- MSB) and stays sensitive to later changes of the source.
entity tb_agg_target is
end entity tb_agg_target;

architecture sim of tb_agg_target is
  signal src_s : bit_vector(0 to 1) := "10";
  signal hi_s  : bit;
  signal lo_s  : bit;
begin

  (hi_s, lo_s) <= src_s;

  check : process
  begin
    wait for 1 ns;
    assert hi_s = '1' report "agg t1 hi" severity error;
    assert lo_s = '0' report "agg t1 lo" severity error;
    src_s <= "01";
    wait for 1 ns;
    assert hi_s = '0' report "agg t2 hi" severity error;
    assert lo_s = '1' report "agg t2 lo" severity error;
    report "PASS: aggregate assignment target";
    wait;
  end process;
end architecture sim;
