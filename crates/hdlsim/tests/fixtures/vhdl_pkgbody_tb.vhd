-- Drives `scale_of` through a selective use clause (the merge path that
-- registered the spec's stub over the body). Only this file is passed on
-- the command line: the package spec and body resolve through the library
-- manager, which is where the stem short-circuit dropped the body.
library pkgbody_lib;
use pkgbody_lib.pkgbody_demo.rec_t;
use pkgbody_lib.pkgbody_demo.scale_of;

entity tb_pkgbody is
end entity;

architecture behavior of tb_pkgbody is
  signal r : integer;
begin
  process
    variable v : rec_t := (a => 2);
  begin
    r <= scale_of(v, true, 21);
    wait for 1 ns;
    report "r=" & integer'image(r);
    wait;
  end process;
end architecture;
