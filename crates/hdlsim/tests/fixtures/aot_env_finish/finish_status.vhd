use std.env.all;
entity aot_env_finish is
end entity;
architecture tb of aot_env_finish is
begin
    process
    begin
        wait for 1 ns;
        report "PASS env finish status";
        finish(3);
    end process;
end architecture;

use std.env.all;
entity aot_env_finish_dynamic is
end entity;
architecture tb of aot_env_finish_dynamic is
begin
    process
        variable status : integer := 3;
    begin
        wait for 1 ns;
        report "PASS env finish dynamic";
        finish(status);
    end process;
end architecture;

use std.env.all;
entity aot_env_finish_negative is
end entity;
architecture tb of aot_env_finish_negative is
begin
    process
    begin
        wait for 1 ns;
        report "PASS env finish negative";
        finish(-1);
    end process;
end architecture;

use std.env.all;
entity aot_env_finish_default is
end entity;
architecture tb of aot_env_finish_default is
begin
    process
    begin
        wait for 1 ns;
        report "PASS env finish default";
        finish;
    end process;
end architecture;
