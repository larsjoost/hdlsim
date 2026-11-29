-- A time-typed SIGNAL or VARIABLE must store the full 64-bit femtosecond
-- magnitude of `now`: assigned values past 2^32 fs (~4.3 us) used to
-- truncate to 32 bits. Time constants in wait expressions were already
-- 64-bit (see vhdl_time_width_tb.vhd) — only object storage was narrow.
entity tb_time_storage_64bit is
end entity;

architecture sim of tb_time_storage_64bit is
  signal stamp : time := 0 fs;
begin

  main : process
    variable last : time := 0 fs;
  begin
    wait for 5 us;                      -- past the 32-bit fs ceiling
    stamp <= now;
    last := now;
    wait for 1 us;
    if now - stamp /= 1 us then
      report "FAIL: time signal truncated" severity error;
    elsif now - last /= 1 us then
      report "FAIL: time variable truncated" severity error;
    else
      report "PASS: time objects keep 64-bit fs";
    end if;
    wait;
  end process;

end architecture;
