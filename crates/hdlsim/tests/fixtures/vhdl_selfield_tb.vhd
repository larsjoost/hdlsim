library selfield_lib;
use selfield_lib.selfield_pkg.rec_t;
use selfield_lib.selfield_pkg.vec_t;
use selfield_lib.selfield_pkg.wrap;

entity tb_selfield is
end entity;

architecture behavior of tb_selfield is
  signal n : integer;
begin
  process
    variable v : rec_t := (a => x"0F", b => x"30");
  begin
    n <= wrap(v);
    wait for 1 ns;
    report "n=" & integer'image(n);
    wait;
  end process;
end architecture;
