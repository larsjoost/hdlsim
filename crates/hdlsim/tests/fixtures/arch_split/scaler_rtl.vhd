-- Architecture whose entity lives in scaler_entity.vhd, which is NOT named
-- on the command line: the named file's directory is a search root, so the
-- pending architecture's entity must be found and compiled on demand (the
-- way elaboration-resolved instances are), not reported as unknown.
ARCHITECTURE rtl OF scaler IS
begin
end architecture;
