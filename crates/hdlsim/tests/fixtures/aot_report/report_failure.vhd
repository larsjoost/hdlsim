entity report_failure is
end entity;

architecture sim of report_failure is
begin
  process
  begin
    report "failure message" severity failure;
    report "unreachable" severity note;
  end process;
end architecture;
