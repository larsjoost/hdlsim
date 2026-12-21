entity report_long is
end entity;

architecture sim of report_long is
begin
  process
  begin
    report "this report message is longer than sixteen bytes" severity note;
    assert false
      report "this assertion message is also longer than sixteen bytes"
      severity note;
    std.env.finish;
  end process;
end architecture;
