entity report_levels is
end entity;

architecture sim of report_levels is
begin
  process
  begin
    report "note message" severity note;
    report "default message";
    report "warning message" severity warning;
    report "error message" severity error;
    std.env.finish;
  end process;
end architecture;
