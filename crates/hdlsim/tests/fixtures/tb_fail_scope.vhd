entity chk is
    port (n : in integer);
end entity;
architecture sim of chk is
begin
    process
    begin
        assert n < 10 report "FAIL: inside component instance" severity failure;
        wait;
    end process;
end architecture;

entity tb_fail_scope is
end entity;
architecture sim of tb_fail_scope is
    component chk
        port (n : in integer);
    end component;
begin
    u_chk: chk port map (n => 12);
    u_chk2: chk port map (n => 20);
end architecture;
