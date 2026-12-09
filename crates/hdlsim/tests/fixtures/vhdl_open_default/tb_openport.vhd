-- Probe: unassociated ports keep their declared default values; an
-- explicit open association behaves the same (LRM 3.2.1.2 / 4.3.1.2).
-- Expected: Y=9 (3 * 3 with A defaulting to 3), Z=6 (2 * 3, B open)
entity tb_openport is
end entity;

architecture sim of tb_openport is
  component mul2
    generic (
      G : integer := 2
    );
    port (
      a, b : in  integer := 3;
      y    : out integer
    );
  end component;

  signal y, z : integer := 0;
begin
  u0 : mul2
    generic map (G => 1)
    port map (a => open, b => open, y => y);   -- defaults 3*3

  u1 : mul2
    generic map (G => 1)
    port map (a => 2, y => z);                 -- b default 3 -> 6

  process
  begin
    wait for 1 ns;
    report "Y=" & integer'image(y);
    report "Z=" & integer'image(z);
    wait;
  end process;
end architecture;

entity mul2 is
  generic (
    G : integer := 2
  );
  port (
    a, b : in  integer := 3;
    y    : out integer
  );
end entity;

architecture rtl of mul2 is
begin
  y <= G * a * b;
end architecture;
